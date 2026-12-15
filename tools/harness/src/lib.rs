//! Runs the probe in real terminals and reads back their screens.
//!
//! Each [`Driver`] starts a terminal with the requested size, command, and clean environment. It
//! sends raw bytes and can simulate keystrokes or mouse events where supported. The driver reads
//! back the screen, takes a screenshot if a display is available, and stops the terminal.
//! [`Driver::wait_for`] normally polls every 100 ms for a marker instead of waiting a fixed time.
//!
//! [`compare()`] compares the readback with the screen `termelon-vt` computes from the program's
//! output bytes. It checks text and any colours, attributes, and cursor information the terminal
//! reports.
//!
//! | Terminal | Started with | Keys | Read back with |
//! |---|---|---|---|
//! | tmux | `new-session -d -x -y` on a server of its own | `send-keys` | `capture-pane -p -e -N`, and the cursor from `display-message` |
//! | GNU screen | screen attached in a tmux pane of the size | the pane's `send-keys`, bytes with `stuff` | `hardcopy`, text only |
//! | kitty | `--listen-on` with remote control, under X | `kitten @ send-key`, bytes with `send-text` | `kitten @ get-text --ansi --add-cursor` |
//! | xterm | `-geometry` and a bitmap font, under X | xdotool | the `CSI 10 i` XHTML dump |
//! | WezTerm | `start --always-new-process`, under X | xdotool, bytes with `cli send-text` | `cli get-text --escapes` and `cli list` |
//! | xterm.js | `@xterm/headless` on `node-pty`, by a node script | bytes, and mouse events through its mouse service | the buffer, as SGR rows |
//! | VTE | a `Vte.Terminal` in an offscreen GTK window, by a Python script | GTK key and mouse events, bytes with `feed_child` | `get_text_format(HTML)` |
//! | Alacritty | `--ref-test`, under X | xdotool | `grid.json`, as the window closes |
//! | Konsole | `--separate --nofork`, under X | xdotool, bytes with D-Bus `sendText` | D-Bus `getAllDisplayedText` |
//! | foot | `--window-size-chars`, under Wayland | wtype | `pipe-visible` on a key binding |
//! | Ghostty | the app's binary with flags, on macOS | System Events | `write_screen_file:copy` on a key binding |
//! | Linux console | `openvt` on a virtual console | none | text from `/dev/vcsuN` and cursor from `/dev/vcsaN` |
//! | Windows Terminal | `--size` and the harness's settings | `SendInput`, bytes with `WriteConsoleInputW` | the `exportBuffer` action on a key binding |
//! | conhost | `CREATE_NEW_CONSOLE`, sized by `harness-console` | `WriteConsoleInputW` | `ReadConsoleOutputW` through `AttachConsole` |

pub mod compare;
pub mod driver;
pub mod drivers;
pub mod expected;
pub mod input;
pub mod json;
pub mod keys;
pub mod readback;
pub mod run;
pub mod script;
#[cfg(windows)]
pub mod windows;

pub use compare::{Mismatch, compare};
pub use driver::{Attributes, Colors, Driver, Error, Launch, Readback, Reports};
