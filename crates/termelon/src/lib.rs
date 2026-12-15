//! A terminal UI library for Rust. Termelon manages terminal modes, including raw mode, and
//! decodes input. It provides a cell buffer, text, and widgets for drawing. It detects terminal
//! capabilities, falls back when a feature is missing, and sends the changes in one synchronized
//! write per frame.
//!
//! This program fills the screen with a box, counts presses of Space, and quits on `q`.
//!
//! ```no_run
//! use std::time::Duration;
//!
//! use termelon::widgets::{Block, Paragraph};
//! use termelon::{Drawn, Event, KeyCode, KeyEventKind, Options, Terminal};
//!
//! fn main() -> Result<(), termelon::Error> {
//!     let mut terminal = Terminal::open(Options::default())?;
//!     let mut events = terminal.events();
//!     let mut presses = 0;
//!     loop {
//!         let drawn = terminal.draw(|frame| {
//!             let text = format!("Space pressed {presses} times. Press q to quit.");
//!             let block = Block::bordered().title(" Termelon ");
//!             frame.render_widget(Paragraph::new(text).block(block), frame.area());
//!         })?;
//!         // Retry soon if the writer is still sending the previous frame.
//!         let wait = if matches!(drawn, Drawn::Held) {
//!             Duration::from_millis(10)
//!         } else {
//!             Duration::from_secs(60)
//!         };
//!         match events.next_timeout(wait)? {
//!             Some(Event::Key(key)) if key.kind != KeyEventKind::Release => match key.code {
//!                 KeyCode::Char('q') => break,
//!                 KeyCode::Char(' ') => presses += 1,
//!                 _ => {}
//!             },
//!             _ => {}
//!         }
//!     }
//!     terminal.close()
//! }
//! ```
//!
//! | Module | Holds |
//! |---|---|
//! | [`buffer`] | The [`Buffer`] a frame draws into |
//! | [`text`] | [`Span`], [`Line`], [`Text`], and text widths in cells |
//! | [`style`] | [`Color`], [`Modifier`], [`UnderlineStyle`], and [`Style`] |
//! | [`layout`] | [`Position`], [`Size`], [`Rect`], and [`Layout`] by [`Constraint`]s |
//! | [`widgets`] | The [`Widget`] trait, [`Clear`], [`Block`], [`Paragraph`], and [`FeedView`] |
//! | [`feed`] | [`Feed`](feed::Feed) for scrolling long, live lists in [`FeedView`] |
//! | [`event`] | [`Event`] and its key and mouse types |
//! | [`caps`] | Terminal [`Capabilities`] |
//! | [`frame`] | The [`Frame`] passed to the drawing closure |
//! | [`terminal`] | `Terminal` on Unix and Windows, its [`Options`], and its [`Events`] |
//! | `testing` | In-memory `TestTerminal` and golden files (requires the `testing` feature) |
//!
//! Set the frame's [`Cursor`] while drawing. A [`CompletedFrame`] includes [`FrameStats`].
//!
//! The types used most are also at the crate's root. The
//! [repository](https://github.com/mesa-hills-research/termelon/tree/main/docs) has guides to how
//! the library works, capabilities and their fallbacks, testing, and porting from ratatui and
//! crossterm.
//!
//! # Features
//!
//! | Feature | Adds |
//! |---|---|
//! | `testing` | The `testing` module. It depends on `termelon-vt`, the emulator |
//! | `stream` | `futures_core::Stream` for [`Events`] |

pub mod buffer;
pub mod caps;
pub mod event;
pub mod feed;
mod flags;
pub mod frame;
pub mod layout;
mod output;
mod restore;
pub mod style;
mod sys;
pub mod terminal;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod text;
#[cfg(feature = "unstable-encoder")]
#[doc(hidden)]
pub mod unstable;
pub mod widgets;

pub use buffer::Buffer;
pub use caps::{Capabilities, WidthProfile};
pub use event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent, MouseEventKind};
pub use frame::Frame;
pub use layout::{Alignment, Constraint, Layout, Position, Rect, Size};
pub use output::{CompletedFrame, Cursor, CursorShape, FrameStats};
pub use restore::{RestoreHandle, install_panic_hook, is_writer_thread};
pub use style::{Color, Modifier, Style, UnderlineStyle};
pub use terminal::{Drawn, Error, Events, KeyboardRequest, MouseMode, Options, Result};
#[cfg(any(unix, windows))]
pub use terminal::{Terminal, terminal_size};
pub use text::{Line, Span, Text};
pub use widgets::{
    Block, BorderSet, Borders, Clear, FeedRows, FeedView, Padding, Paragraph, Widget, Wrap,
};
