//! foot, under a Wayland compositor (headless sway on CI), read back with `pipe-visible`.
//!
//! The driver's `foot.ini` binds `pipe-visible` to Ctrl+Shift+F12, piping the visible text into a
//! file, and presses that with `wtype`. Keys go through `wtype` too. The readback is text only.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use termelon_vt::{Key, Mods, WidthRules};

use crate::driver::{
    Driver, Error, Launch, Readback, Reports, WorkDir, clean_command, remove_old, run, work_dir,
};
use crate::drivers::x11;
use crate::keys;
use crate::readback::ansi_screen;

/// How long foot may take to write the screen.
const PIPE_TIMEOUT: Duration = Duration::from_secs(5);

/// How long a press of the readback's binding gets before it's pressed again.
const REPRESS: Duration = Duration::from_secs(1);

/// foot in a process of its own.
#[derive(Debug)]
pub struct Foot {
    dir: WorkDir,
    child: Option<Child>,
    size: Option<(u16, u16)>,
}

impl Foot {
    /// A driver for the `foot` and `wtype` on the `PATH`.
    ///
    /// # Errors
    ///
    /// When its work directory can't be made.
    pub fn new() -> Result<Foot, Error> {
        Ok(Foot {
            dir: work_dir("foot")?,
            child: None,
            size: None,
        })
    }

    fn screen_file(&self) -> PathBuf {
        self.dir.join("screen.txt")
    }
}

/// The configuration: `pipe-visible` on Ctrl+Shift+F12, saving the screen in `screen_file`. Each
/// press writes to a file of its own beside it, named for the shell's process id, and renames that
/// into place, so the driver finds a whole screen or none, even while a second press writes.
pub fn config(screen_file: &Path) -> String {
    let path = screen_file.display();
    format!(
        "[key-bindings]\npipe-visible=[sh -c \"cat > '{path}.part'$$ && mv -f '{path}.part'$$ '{path}'\"] \
         Control+Shift+F12\n"
    )
}

/// The command line that starts foot at a size.
pub fn start_command(launch: &Launch, config_file: &Path) -> Command {
    let mut command = clean_command("foot");
    for (key, value) in &launch.env {
        command.env(key, value);
    }
    command.arg("--config").arg(config_file);
    command.arg(format!(
        "--window-size-chars={}x{}",
        launch.cols, launch.rows
    ));
    command
        .arg("--working-directory")
        .arg(&launch.cwd)
        .args(&launch.command);
    command
}

/// The `wtype` arguments that press a key with its modifiers.
pub fn wtype_args(key: Key, mods: Mods) -> Option<Vec<String>> {
    // wtype's keymap has one level per key, so a key with Shift goes as the keysym a keyboard's
    // second level gives, as it reaches foot from a real keyboard.
    let name = match key {
        Key::Char(c) if mods.contains(Mods::SHIFT) && c.is_alphabetic() => {
            keys::x_keysym(Key::Char(c.to_uppercase().next().unwrap_or(c)))?
        }
        Key::Tab if mods.contains(Mods::SHIFT) => "ISO_Left_Tab".to_owned(),
        _ => keys::x_keysym(key)?,
    };
    let held: Vec<&str> = keys::modifier_names(mods)
        .into_iter()
        .map(|m| if m == "super" { "logo" } else { m })
        .collect();
    let mut args = Vec::new();
    for m in &held {
        args.extend(["-M".to_owned(), (*m).to_owned()]);
    }
    args.extend(["-k".to_owned(), name]);
    for m in held.iter().rev() {
        args.extend(["-m".to_owned(), (*m).to_owned()]);
    }
    Some(args)
}

/// Rebuilds the screen from `pipe-visible`'s text, one line per row.
///
/// # Errors
///
/// Never in practice, since the text holds no sequences.
pub fn parse(text: &str, cols: u16, rows: u16) -> Result<Readback, Error> {
    let clean: String = text
        .chars()
        .map(|c| if c != '\n' && c.is_control() { ' ' } else { c })
        .collect();
    let screen = ansi_screen(
        clean.as_bytes(),
        cols,
        rows,
        WidthRules {
            joins_emoji: true,
            ..WidthRules::default()
        },
    )?;
    Ok(Readback {
        raw: Vec::new(),
        screen,
        reports: Reports {
            wide_text: true,
            ..Reports::default()
        },
    })
}

fn wtype(args: &[String]) -> Result<(), Error> {
    let mut command = clean_command("wtype");
    command.args(args);
    run(&mut command).map(drop)
}

impl Driver for Foot {
    fn name(&self) -> &'static str {
        "foot"
    }

    fn version(&self) -> Result<String, Error> {
        let mut command = clean_command("foot");
        command.arg("--version");
        Ok(String::from_utf8_lossy(&run(&mut command)?)
            .trim()
            .to_owned())
    }

    fn start(&mut self, launch: &Launch) -> Result<(), Error> {
        self.stop()?;
        if std::env::var_os("WAYLAND_DISPLAY").is_none() {
            return Err(Error::Missing(
                "a Wayland display (WAYLAND_DISPLAY, such as headless sway's)".to_owned(),
            ));
        }
        let config_file = self.dir.join("foot.ini");
        std::fs::write(&config_file, config(&self.screen_file()))
            .map_err(|error| Error::Io("foot.ini".to_owned(), error))?;
        let mut child = x11::spawn(start_command(launch, &config_file), &self.dir)?;
        self.size = Some((launch.cols, launch.rows));
        // foot has no way to say it's up, so the first readback waits for the window.
        let ready = x11::wait_until(&mut child, &self.dir, || {
            self.read_once(Duration::from_millis(500)).map(drop)
        });
        self.child = Some(child);
        ready
    }

    fn send_bytes(&mut self, _bytes: &[u8]) -> Result<(), Error> {
        Err(Error::Unsupported("take raw bytes as input"))
    }

    fn send_keys(&mut self, keys: &[(Key, Mods)]) -> Result<(), Error> {
        for &(key, mods) in keys {
            wtype(&wtype_args(key, mods).ok_or(Error::Unsupported("send that key"))?)?;
        }
        Ok(())
    }

    fn read(&mut self) -> Result<Readback, Error> {
        self.read_once(PIPE_TIMEOUT)
    }

    fn screenshot(&mut self, _path: &Path) -> Result<bool, Error> {
        Ok(false)
    }

    fn stop(&mut self) -> Result<(), Error> {
        self.size = None;
        x11::kill(&mut self.child);
        Ok(())
    }
}

impl Foot {
    fn read_once(&self, timeout: Duration) -> Result<Readback, Error> {
        let (cols, rows) = self
            .size
            .ok_or(Error::Missing("a running foot".to_owned()))?;
        let path = self.screen_file();
        remove_old(&path)?;
        let deadline = Instant::now() + timeout;
        // A key right after wtype's new keymap can be lost, so the binding is pressed again while
        // nothing comes.
        let mut pressed: Option<Instant> = None;
        loop {
            if pressed.is_none_or(|at| at.elapsed() >= REPRESS) {
                wtype(&wtype_args(Key::F(12), Mods::CTRL | Mods::SHIFT).unwrap_or_default())?;
                pressed = Some(Instant::now());
            }
            // The binding renames the file into place once it's whole.
            if let Ok(text) = std::fs::read_to_string(&path) {
                return Ok(parse(&text, cols, rows)?.with_raw("txt", text));
            }
            if Instant::now() >= deadline {
                return Err(Error::Parse("foot piped no screen".to_owned()));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Foot {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::Write as _;
    use std::process::{Child, Stdio};

    use super::*;

    /// Starts the binding's command as foot does, with the screen coming on its input.
    #[expect(
        clippy::unwrap_used,
        reason = "a helper of tests, which fail on an error"
    )]
    fn pipe(screen_file: &Path) -> Child {
        let config = config(screen_file);
        let (_, rest) = config.split_once("[sh -c \"").unwrap();
        let (script, _) = rest.split_once("\"]").unwrap();
        Command::new("sh")
            .args(["-c", script])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap()
    }

    #[test]
    fn the_screen_file_shows_only_whole_screens() {
        let dir = work_dir("foot-test").unwrap();
        let path = dir.join("screen.txt");
        // A slow press, and a second press while it writes.
        let mut slow = pipe(&path);
        let mut slow_input = slow.stdin.take().unwrap();
        slow_input.write_all(b"slow first half, ").unwrap();
        let mut quick = pipe(&path);
        let mut seen = Vec::new();
        let deadline = Instant::now() + Duration::from_millis(300);
        let mut quick_input = quick.stdin.take();
        while Instant::now() < deadline {
            if let Some(mut input) = quick_input.take() {
                input.write_all(b"quick\n").unwrap();
            }
            seen.extend(std::fs::read_to_string(&path).ok());
            std::thread::sleep(Duration::from_millis(1));
        }
        slow_input.write_all(b"and the rest\n").unwrap();
        drop(slow_input);
        while slow.try_wait().unwrap().is_none() {
            seen.extend(std::fs::read_to_string(&path).ok());
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(quick.wait().unwrap().success());
        seen.extend(std::fs::read_to_string(&path).ok());
        let whole = ["quick\n", "slow first half, and the rest\n"];
        assert!(
            seen.iter().all(|text| whole.contains(&text.as_str())),
            "{seen:?}"
        );
        assert_eq!(seen.last().map(String::as_str), Some(whole[1]));
    }
}
