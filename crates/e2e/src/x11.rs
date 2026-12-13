//! The X server the compositor runs on: finding its window, reading what it
//! shows and sending it input, as a person at the desktop would.
//!
//! Input goes through the XTEST extension, so the compositor gets it from
//! the X server exactly like real key presses and clicks.

use x11rb::{
    connection::Connection,
    protocol::{
        xproto::{
            AtomEnum, BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, ConnectionExt as _, ImageFormat,
            InputFocus, KEY_PRESS_EVENT, KEY_RELEASE_EVENT, MOTION_NOTIFY_EVENT, Window,
        },
        xtest::ConnectionExt as _,
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

/// Keysyms used by the tests, from `X11/keysymdef.h`.
pub mod keysym {
    /// Enter.
    pub const RETURN: u32 = 0xff0d;
    /// Backspace.
    pub const BACKSPACE: u32 = 0xff08;
    /// The left Control key.
    pub const CONTROL: u32 = 0xffe3;
    /// The left Alt key.
    pub const ALT: u32 = 0xffe9;
    /// A lower-case letter or a digit is its own ASCII code.
    pub const fn ascii(c: u8) -> u32 {
        c as u32
    }
}

/// A picture of the compositor's window, one RGB triple per pixel.
pub struct Picture {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    pixels: Vec<[u8; 3]>,
}

impl Picture {
    /// The colour at a point.
    pub fn at(&self, x: u32, y: u32) -> [u8; 3] {
        self.pixels[(y * self.width + x) as usize]
    }

    /// Every pixel in a rectangle, with its position.
    pub fn region(
        &self,
        x: std::ops::Range<u32>,
        y: std::ops::Range<u32>,
    ) -> impl Iterator<Item = (u32, u32, [u8; 3])> + '_ {
        let x = x.start..x.end.min(self.width);
        let y = y.start..y.end.min(self.height);
        y.flat_map(move |py| x.clone().map(move |px| (px, py, self.at(px, py))))
    }

    /// The picture as a binary PPM file, which most image viewers open.
    pub fn to_ppm(&self) -> Vec<u8> {
        let mut file = format!("P6\n{} {}\n255\n", self.width, self.height).into_bytes();
        file.extend(self.pixels.iter().flatten());
        file
    }

    /// Every pixel, with its position.
    pub fn all(&self) -> impl Iterator<Item = (u32, u32, [u8; 3])> + '_ {
        self.region(0..self.width, 0..self.height)
    }
}

/// A connection to the X server and the compositor's window on it.
pub struct Desktop {
    conn: RustConnection,
    root: Window,
    window: Option<Window>,
    keycodes: Vec<(u32, u8)>,
}

impl Desktop {
    /// Connects to the X server named by `DISPLAY`.
    pub fn connect() -> Result<Self, String> {
        let (conn, screen) =
            x11rb::connect(None).map_err(|e| format!("cannot reach the X server: {e}"))?;
        let root = conn.setup().roots[screen].root;
        conn.xtest_get_version(2, 2)
            .map_err(|e| e.to_string())?
            .reply()
            .map_err(|e| format!("the X server has no XTEST extension: {e}"))?;
        let keycodes = keycodes(&conn)?;
        Ok(Self {
            conn,
            root,
            window: None,
            keycodes,
        })
    }

    /// Looks for the compositor's window, named after the product.
    pub fn find_window(&mut self) -> Result<bool, String> {
        self.window = None;
        let tree = self
            .conn
            .query_tree(self.root)
            .map_err(|e| e.to_string())?
            .reply()
            .map_err(|e| e.to_string())?;
        for child in tree.children {
            let name = self
                .conn
                .get_property(false, child, AtomEnum::WM_NAME, AtomEnum::ANY, 0, 256)
                .map_err(|e| e.to_string())?
                .reply()
                .map_err(|e| e.to_string())?
                .value;
            if name == branding::PRODUCT_NAME.as_bytes() {
                self.window = Some(child);
                // Keys go to the compositor however the pointer moves.
                self.conn
                    .set_input_focus(InputFocus::PARENT, child, x11rb::CURRENT_TIME)
                    .map_err(|e| e.to_string())?;
                self.conn.flush().map_err(|e| e.to_string())?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn window(&self) -> Result<Window, String> {
        self.window
            .ok_or_else(|| "the compositor's window is not open".to_owned())
    }

    /// What the compositor's window shows right now.
    pub fn picture(&self) -> Result<Picture, String> {
        let window = self.window()?;
        let geometry = self
            .conn
            .get_geometry(window)
            .map_err(|e| e.to_string())?
            .reply()
            .map_err(|e| e.to_string())?;
        let (width, height) = (u32::from(geometry.width), u32::from(geometry.height));
        let image = self
            .conn
            .get_image(
                ImageFormat::Z_PIXMAP,
                window,
                0,
                0,
                geometry.width,
                geometry.height,
                !0,
            )
            .map_err(|e| e.to_string())?
            .reply()
            .map_err(|e| format!("cannot read the window: {e}"))?;
        // A 24-bit window comes as 32 bits a pixel, blue first.
        if image.data.len() != (width * height * 4) as usize {
            return Err(format!(
                "unexpected picture format: {} bytes for {width}x{height}",
                image.data.len()
            ));
        }
        let pixels = image
            .data
            .chunks_exact(4)
            .map(|p| [p[2], p[1], p[0]])
            .collect();
        Ok(Picture {
            width,
            height,
            pixels,
        })
    }

    /// Clicks with the left button at a point of the compositor's window.
    pub fn click(&self, x: u32, y: u32) -> Result<(), String> {
        let window = self.window()?;
        let at = self
            .conn
            .translate_coordinates(window, self.root, 0, 0)
            .map_err(|e| e.to_string())?
            .reply()
            .map_err(|e| e.to_string())?;
        let (x, y) = (at.dst_x + x as i16, at.dst_y + y as i16);
        self.fake(MOTION_NOTIFY_EVENT, 0, x, y)?;
        pause();
        self.fake(BUTTON_PRESS_EVENT, 1, 0, 0)?;
        pause();
        self.fake(BUTTON_RELEASE_EVENT, 1, 0, 0)?;
        pause();
        Ok(())
    }

    /// Presses and releases the keys, holding each earlier one: a chord such
    /// as Control+Alt+Backspace, or one key alone.
    pub fn chord(&self, keysyms: &[u32]) -> Result<(), String> {
        let codes = keysyms
            .iter()
            .map(|sym| self.keycode(*sym))
            .collect::<Result<Vec<_>, _>>()?;
        for code in &codes {
            self.fake(KEY_PRESS_EVENT, *code, 0, 0)?;
            pause();
        }
        for code in codes.iter().rev() {
            self.fake(KEY_RELEASE_EVENT, *code, 0, 0)?;
            pause();
        }
        Ok(())
    }

    /// Types lower-case letters and digits, one key at a time.
    pub fn type_text(&self, text: &str) -> Result<(), String> {
        for byte in text.bytes() {
            self.chord(&[keysym::ascii(byte)])?;
        }
        Ok(())
    }

    fn keycode(&self, sym: u32) -> Result<u8, String> {
        self.keycodes
            .iter()
            .find(|(s, _)| *s == sym)
            .map(|(_, code)| *code)
            .ok_or_else(|| format!("no key on this keyboard makes keysym {sym:#x}"))
    }

    fn fake(&self, kind: u8, detail: u8, x: i16, y: i16) -> Result<(), String> {
        self.conn
            .xtest_fake_input(kind, detail, x11rb::CURRENT_TIME, self.root, x, y, 0)
            .map_err(|e| e.to_string())?;
        self.conn.flush().map_err(|e| e.to_string())?;
        self.conn.sync().map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// Gives the compositor time to see one event before the next.
fn pause() {
    std::thread::sleep(std::time::Duration::from_millis(40));
}

/// Every keysym the keyboard can make without modifiers, with its keycode.
fn keycodes(conn: &RustConnection) -> Result<Vec<(u32, u8)>, String> {
    let setup = conn.setup();
    let (first, last) = (setup.min_keycode, setup.max_keycode);
    let mapping = conn
        .get_keyboard_mapping(first, last - first + 1)
        .map_err(|e| e.to_string())?
        .reply()
        .map_err(|e| e.to_string())?;
    let per = usize::from(mapping.keysyms_per_keycode).max(1);
    Ok(mapping
        .keysyms
        .chunks(per)
        .zip(first..=last)
        .filter_map(|(syms, code)| syms.first().filter(|s| **s != 0).map(|s| (*s, code)))
        .collect())
}
