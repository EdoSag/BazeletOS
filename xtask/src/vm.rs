//! `cargo xtask vm`: BazeletOS as an operating system, in a virtual
//! machine.
//!
//! Nura's tool `pmbootstrap` does the work. This command copies our two
//! packages into the local package tree, builds them from this checkout,
//! builds an image for the QEMU device and boots it. The base stays
//! Nura's, untouched: we only add files next to it (ADR 0002, ADR 0012).
//!
//! Not run against a real `pmbootstrap` yet, see `packaging/nura/README.md`.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

/// The tool that builds Nura images.
const PMBOOTSTRAP: &str = "pmbootstrap";
/// Our packages, in `packaging/nura/` here and under `main/` in the
/// package tree, where `pmbootstrap` looks for user interfaces.
const PACKAGES: [&str; 2] = ["bazeletos", "postmarketos-ui-bazeletos"];
/// The name `pmbootstrap` knows the user interface by.
const UI: &str = "bazeletos";
/// The device that runs in QEMU on a PC. `BAZELETOS_DEVICE` overrides it.
const DEVICE: &str = "qemu-amd64";
/// Room for the system, with some to spare.
const IMAGE_SIZE: &str = "4G";

/// One call of `pmbootstrap`.
type Step = Vec<String>;

/// The `pmbootstrap` calls that build the packages and the image and boot
/// it, in order. Every call names `tree`, the package tree our packages
/// were copied into, so that it is the one `pmbootstrap` reads even when
/// it is not the one it is set up with.
fn steps(tree: &Path, repository: &Path, device: &str, qemu: &[String]) -> Vec<Step> {
    let step = |words: &[&str]| {
        let mut step = vec![format!("--aports={}", tree.display())];
        step.extend(words.iter().map(|word| (*word).to_owned()));
        step
    };
    let mut boot = step(&["qemu", "--image-size", IMAGE_SIZE]);
    boot.extend(qemu.iter().cloned());
    vec![
        step(&["config", "device", device]),
        step(&["config", "ui", UI]),
        step(&[
            "build",
            "--force",
            &format!("--src={}", repository.display()),
            PACKAGES[0],
        ]),
        step(&["build", "--force", PACKAGES[1]]),
        step(&["install"]),
        boot,
    ]
}

/// Where the local package tree is: what `BAZELETOS_PMAPORTS` says, else
/// what `pmbootstrap config aports` printed, else the usual place under
/// the home folder. Only folders that exist count.
fn package_tree(
    from_env: Option<PathBuf>,
    from_tool: Option<&str>,
    home: Option<PathBuf>,
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let from_tool = from_tool
        .and_then(|output| output.lines().rev().find(|line| !line.trim().is_empty()))
        .map(|line| PathBuf::from(line.trim()));
    let usual = home.map(|home| home.join(".local/var/pmbootstrap/cache_git/pmaports"));
    [from_env, from_tool, usual]
        .into_iter()
        .flatten()
        .find(|path| path.is_absolute() && exists(path))
}

/// Copies a folder's files, replacing what was copied before. Our package
/// folders hold plain files only.
fn copy_package(from: &Path, to: &Path) -> std::io::Result<()> {
    if to.exists() {
        fs::remove_dir_all(to)?;
    }
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            fs::copy(entry.path(), to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

fn pmbootstrap(args: &[String]) -> bool {
    println!("$ {PMBOOTSTRAP} {}", args.join(" "));
    match Command::new(PMBOOTSTRAP).args(args).status() {
        Ok(status) => status.success(),
        Err(error) => {
            eprintln!("could not start {PMBOOTSTRAP}: {error}");
            false
        }
    }
}

/// Builds the image and boots it. `qemu` is passed on to `pmbootstrap qemu`.
pub fn run(qemu: &[String]) -> bool {
    // xtask lives one folder below the top of the repository.
    let Some(repository) = Path::new(env!("CARGO_MANIFEST_DIR")).parent() else {
        eprintln!("could not find the repository");
        return false;
    };

    let asked = Command::new(PMBOOTSTRAP)
        .args(["config", "aports"])
        .output();
    let from_tool = match &asked {
        Ok(output) if output.status.success() => String::from_utf8(output.stdout.clone()).ok(),
        Ok(_) => None,
        Err(_) => {
            eprintln!(
                "{PMBOOTSTRAP} is not installed. Install it from your distribution \
                 (pacman -S pmbootstrap, apt install pmbootstrap), then run \
                 `pmbootstrap init` once and choose the edge channel."
            );
            return false;
        }
    };
    let Some(tree) = package_tree(
        env::var_os("BAZELETOS_PMAPORTS").map(PathBuf::from),
        from_tool.as_deref(),
        env::var_os("HOME").map(PathBuf::from),
        |path| path.join("main").is_dir(),
    ) else {
        eprintln!(
            "could not find the Nura package tree. Run `pmbootstrap init` once \
             (choose the edge channel), or set BAZELETOS_PMAPORTS to its folder."
        );
        return false;
    };

    for package in PACKAGES {
        let from = repository.join("packaging/nura").join(package);
        let to = tree.join("main").join(package);
        println!("copying {} to {}", from.display(), to.display());
        if let Err(error) = copy_package(&from, &to) {
            eprintln!("could not copy {package}: {error}");
            return false;
        }
    }

    let device = env::var("BAZELETOS_DEVICE").unwrap_or_else(|_| DEVICE.to_owned());
    steps(&tree, repository, &device, qemu)
        .iter()
        .all(|step| pmbootstrap(step))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_steps_build_our_packages_then_the_image_then_boot() {
        let steps = steps(
            Path::new("/pmaports"),
            Path::new("/src/bazeletos"),
            "qemu-amd64",
            &["--no-kvm".to_owned()],
        );
        let lines: Vec<String> = steps.iter().map(|step| step.join(" ")).collect();
        assert_eq!(
            lines,
            [
                "--aports=/pmaports config device qemu-amd64",
                "--aports=/pmaports config ui bazeletos",
                "--aports=/pmaports build --force --src=/src/bazeletos bazeletos",
                "--aports=/pmaports build --force postmarketos-ui-bazeletos",
                "--aports=/pmaports install",
                "--aports=/pmaports qemu --image-size 4G --no-kvm",
            ]
        );
    }

    #[test]
    fn the_package_tree_is_found_in_order() {
        let all = |_: &Path| true;
        let tree = |env: Option<&str>, tool: Option<&str>, exists: &dyn Fn(&Path) -> bool| {
            package_tree(
                env.map(PathBuf::from),
                tool,
                Some(PathBuf::from("/home/u")),
                exists,
            )
        };
        assert_eq!(
            tree(Some("/a"), Some("/b\n"), &all),
            Some(PathBuf::from("/a"))
        );
        assert_eq!(
            tree(None, Some("some notice\n/b\n\n"), &all),
            Some(PathBuf::from("/b"))
        );
        assert_eq!(
            tree(None, None, &all),
            Some(PathBuf::from(
                "/home/u/.local/var/pmbootstrap/cache_git/pmaports"
            ))
        );
        // Folders that do not exist, and relative paths, are skipped.
        assert_eq!(
            tree(Some("/a"), Some("/b"), &|path| path == Path::new("/b")),
            Some(PathBuf::from("/b"))
        );
        assert_eq!(tree(Some("relative"), None, &|_| false), None);
    }

    #[test]
    fn a_package_is_copied_and_replaced() {
        let dir = env::temp_dir().join(format!("xtask-vm-test-{}", std::process::id()));
        let (from, to) = (dir.join("from"), dir.join("to"));
        fs::create_dir_all(&from).unwrap();
        fs::create_dir_all(&to).unwrap();
        fs::write(from.join("APKBUILD"), "new").unwrap();
        fs::write(to.join("stale"), "old").unwrap();

        copy_package(&from, &to).unwrap();

        assert_eq!(fs::read_to_string(to.join("APKBUILD")).unwrap(), "new");
        assert!(!to.join("stale").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn our_packages_are_in_the_repository() {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        for package in PACKAGES {
            let apkbuild = repository
                .join("packaging/nura")
                .join(package)
                .join("APKBUILD");
            let text = fs::read_to_string(&apkbuild).unwrap();
            assert!(text.contains(&format!("pkgname={package}\n")));
        }
    }
}
