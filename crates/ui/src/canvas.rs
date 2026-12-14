//! The pixels of one surface, kept from frame to frame so that a frame
//! redraws only what changed (issue #11).
//!
//! The toolkit records what a screen draws as layers of shapes and text.
//! The canvas keeps the layers of the last frame, compares them with the
//! new ones, and redraws only the rectangles where they differ. A frame in
//! which nothing changed draws nothing at all. This is how the toolkit's
//! own software renderer does it for desktop windows.

use iced_core::{Color, Rectangle, Size};
use iced_graphics::{Viewport, damage};
use iced_tiny_skia::Layer;

use crate::runtime::Renderer;

/// What a frame changed, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Changed {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

/// The last frame of one surface.
pub struct Canvas {
    /// Size in physical pixels.
    size: (u32, u32),
    scale: u32,
    /// Premultiplied pixels, four bytes each in the order Wayland's
    /// `argb8888` wants them: blue, green, red, alpha.
    pixels: Vec<u8>,
    clip_mask: tiny_skia::Mask,
    /// What the last frame drew, or `None` before the first frame and
    /// after a resize: then everything is drawn.
    layers: Option<Vec<Layer>>,
    background: Color,
}

impl Canvas {
    /// An empty canvas: the first frame draws everything.
    pub fn new() -> Self {
        Self {
            size: (0, 0),
            scale: 1,
            pixels: Vec::new(),
            clip_mask: tiny_skia::Mask::new(1, 1).expect("a 1x1 mask can be made"),
            layers: None,
            background: Color::TRANSPARENT,
        }
    }

    /// Draws what the renderer holds, the screen just laid out and drawn,
    /// over the last frame, redrawing only where it differs.
    ///
    /// `size` is in logical pixels. Returns the rectangles that changed,
    /// empty if nothing did.
    pub fn draw(
        &mut self,
        renderer: &mut Renderer,
        size: (u32, u32),
        scale: u32,
        background: Color,
    ) -> Vec<Changed> {
        let physical = (size.0 * scale, size.1 * scale);
        if physical.0 == 0 || physical.1 == 0 {
            return Vec::new();
        }
        if physical != self.size || scale != self.scale {
            self.size = physical;
            self.scale = scale;
            self.pixels = vec![0; physical.0 as usize * physical.1 as usize * 4];
            self.clip_mask =
                tiny_skia::Mask::new(physical.0, physical.1).expect("the size is not zero");
            self.layers = None;
        }

        let whole = Rectangle::with_size(Size::new(size.0 as f32, size.1 as f32));
        let current = renderer.layers();
        let changed = match &self.layers {
            Some(last) if self.background == background => {
                damage::diff(last, current, |layer| vec![layer.bounds], Layer::damage)
            }
            _ => vec![whole],
        };
        if changed.is_empty() {
            return Vec::new();
        }
        let changed = damage::group(changed, whole);
        self.layers = Some(current.to_vec());
        self.background = background;

        let viewport =
            Viewport::with_physical_size(Size::new(physical.0, physical.1), scale as f32);
        let mut pixmap = tiny_skia::PixmapMut::from_bytes(&mut self.pixels, physical.0, physical.1)
            .expect("the buffer has the canvas's size");
        renderer.draw(
            &mut pixmap,
            &mut self.clip_mask,
            &viewport,
            &changed,
            background,
        );

        changed
            .iter()
            .filter_map(|rectangle| self.in_pixels(*rectangle))
            .collect()
    }

    /// The pixels of the last frame.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// A changed rectangle in logical pixels, as whole physical pixels
    /// inside the canvas, rounded outwards.
    fn in_pixels(&self, rectangle: Rectangle) -> Option<Changed> {
        let scale = self.scale as f32;
        let left = (rectangle.x * scale).floor().max(0.0) as u32;
        let top = (rectangle.y * scale).floor().max(0.0) as u32;
        let right = ((rectangle.x + rectangle.width) * scale).ceil().max(0.0) as u32;
        let bottom = ((rectangle.y + rectangle.height) * scale).ceil().max(0.0) as u32;
        let right = right.min(self.size.0);
        let bottom = bottom.min(self.size.1);
        (right > left && bottom > top).then_some(Changed {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        })
    }
}

impl Default for Canvas {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use iced_core::{Length, mouse, theme::Base};
    use iced_runtime::{UserInterface, user_interface::Cache};
    use iced_widget::{column, container, text};

    use super::*;
    use crate::runtime::{self, Element, render, renderer, theme};

    const SIZE: (u32, u32) = (200, 300);

    fn screen<'a>(lines: &[&'a str]) -> Element<'a, ()> {
        container(column(lines.iter().map(|line| text(*line).into())).spacing(20))
            .padding(10)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    /// Lays out and draws a screen as the runtime does: the widgets'
    /// state, laid out text included, is kept from frame to frame.
    fn frame(
        canvas: &mut Canvas,
        cache: &mut Cache,
        renderer: &mut Renderer,
        element: Element<'_, ()>,
    ) -> Vec<Changed> {
        let mut interface = UserInterface::build(
            element,
            Size::new(SIZE.0 as f32, SIZE.1 as f32),
            std::mem::take(cache),
            renderer,
        );
        runtime::draw(
            &mut interface,
            renderer,
            &theme(),
            mouse::Cursor::Unavailable,
        );
        let changed = canvas.draw(renderer, SIZE, 1, theme().base().background_color);
        *cache = interface.into_cache();
        changed
    }

    fn area(changed: &[Changed]) -> u32 {
        changed
            .iter()
            .map(|rectangle| rectangle.width * rectangle.height)
            .sum()
    }

    /// The canvas's pixels in the RGBA order `render` gives.
    fn as_rgba(canvas: &Canvas) -> Vec<u8> {
        canvas
            .pixels()
            .chunks_exact(4)
            .flat_map(|pixel| [pixel[2], pixel[1], pixel[0], pixel[3]])
            .collect()
    }

    #[test]
    fn the_first_frame_draws_everything() {
        let mut renderer = renderer();
        let mut canvas = Canvas::new();
        let mut cache = Cache::default();
        let changed = frame(&mut canvas, &mut cache, &mut renderer, screen(&["12:00"]));
        assert_eq!(area(&changed), SIZE.0 * SIZE.1);
    }

    #[test]
    fn a_frame_that_changes_nothing_draws_nothing() {
        let mut renderer = renderer();
        let mut canvas = Canvas::new();
        let mut cache = Cache::default();
        frame(
            &mut canvas,
            &mut cache,
            &mut renderer,
            screen(&["12:00", "Battery 80%"]),
        );
        let changed = frame(
            &mut canvas,
            &mut cache,
            &mut renderer,
            screen(&["12:00", "Battery 80%"]),
        );
        assert_eq!(changed, Vec::new());
    }

    #[test]
    fn a_changed_line_redraws_only_around_it_and_looks_like_a_full_frame() {
        let mut renderer = renderer();
        let mut canvas = Canvas::new();
        let mut cache = Cache::default();
        let before = ["12:00", "Battery 80%", "Wi-Fi", "Home"];
        let after = ["12:01", "Battery 80%", "Wi-Fi", "Home"];
        frame(&mut canvas, &mut cache, &mut renderer, screen(&before));
        let changed = frame(&mut canvas, &mut cache, &mut renderer, screen(&after));

        assert!(!changed.is_empty());
        assert!(
            area(&changed) * 4 < SIZE.0 * SIZE.1,
            "{changed:?} is more than a quarter of the screen"
        );
        // Every change is in the top line.
        assert!(
            changed.iter().all(|rectangle| rectangle.y < 60),
            "{changed:?}"
        );

        let full = render(&mut renderer, &theme(), screen(&after), SIZE, 1);
        assert!(
            as_rgba(&canvas) == full,
            "the redrawn frame differs from a full one"
        );
    }

    #[test]
    fn a_new_size_draws_everything_again() {
        let mut renderer = renderer();
        let mut canvas = Canvas::new();
        let mut cache = Cache::default();
        frame(&mut canvas, &mut cache, &mut renderer, screen(&["12:00"]));
        let mut interface = UserInterface::build(
            screen(&["12:00"]),
            Size::new(100.0, 100.0),
            Cache::default(),
            &mut renderer,
        );
        runtime::draw(
            &mut interface,
            &mut renderer,
            &theme(),
            mouse::Cursor::Unavailable,
        );
        let changed = canvas.draw(
            &mut renderer,
            (100, 100),
            2,
            theme().base().background_color,
        );
        drop(interface);
        assert_eq!(
            changed,
            vec![Changed {
                x: 0,
                y: 0,
                width: 200,
                height: 200
            }]
        );
    }
}
