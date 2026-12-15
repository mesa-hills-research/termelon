//! A Rust terminal emulator for testing terminal programs. Feed it a program's output to see what
//! a terminal would display. The selected profile determines how the emulator answers queries and
//! encodes keystrokes.
//!
//! ```
//! use termelon_vt::{Emulator, Event, Profile};
//!
//! let mut term = Emulator::with_profile(Profile::kitty(), 40, 10);
//! term.feed(b"\x1b[?25l\x1b[3;1H\x1b[38;2;216;222;233mready\x1b[0m\x1b[?25h").unwrap();
//! assert_eq!(term.row_text(2).as_deref(), Some("ready"));
//!
//! assert!(!term.events().iter().any(|e| matches!(e, Event::Drawn { cursor_visible: true, .. })));
//!
//! // Expect kitty's keyboard flags and primary device attributes.
//! term.feed(b"\x1b[?u\x1b[c").unwrap();
//! assert_eq!(term.take_output(), b"\x1b[?0u\x1b[?62;c");
//! ```
//!
//! # What it models
//!
//! The parser follows Paul Williams' VT500 state machine. No input can make it panic or exceed
//! its fixed bounds.
//!
//! The main and alternate screens are grids of cells. Each grapheme cluster has a width and a
//! style. Styles include named, indexed, and RGB colours, all SGR attributes, underline styles
//! and colour, and OSC 8 hyperlinks.
//!
//! The emulator tracks cursor position, visibility, and shape. It supports xterm's pending wrap,
//! autowrap, origin mode, scroll regions, line insertion and deletion, the title stack, and OSC
//! 52 clipboard writes.
//!
//! Input and display modes include mouse reports (9, 1000, 1002, 1003, and 1006), focus (1004),
//! bracketed paste (2004), synchronized updates (2026), grapheme clusters (2027), and kitty
//! keyboard flags.
//!
//! # Strict mode
//!
//! Strict mode is on by default. Unknown sequences, invalid UTF-8, and sequences that exceed the
//! parser's bounds cause [`Emulator::feed`] to fail. The emulator skips the offending input and
//! records its bytes. If the emulator recognises a sequence but the selected terminal ignores it,
//! the emulator ignores it without an error.
//!
//! # Events
//!
//! [`Emulator::events`] reports events in byte order. For every character drawn, it records the
//! cursor's position and visibility. It also records cursor moves and visibility changes, the
//! start and end of synchronized updates, mode changes, titles, and bells.
//!
//! # Widths
//!
//! The emulator groups incoming text into grapheme clusters and measures them with the profile's
//! [`WidthRules`]. When a character extends the previous cluster, the emulator updates that cell
//! and measures it again. Sending one scalar at a time gives the same result as sending the whole
//! cluster. Mode 2027 measures clusters as if `joins_emoji` were on.
//!
//! # Quirks
//!
//! Use [`Profile::with_quirk`] to simulate differences between terminals. Some ignore `CSI ? 7 l`
//! or leave half of an overwritten wide character on screen. Run a drawing test with each entry
//! in [`Quirk::ALL`] to check that the output looks right in every case.
//!
//! # Where terminals differ
//!
//! The emulator generally follows xterm where terminals disagree. Tests compare its screen with
//! `alacritty_terminal` after replaying the same random streams. Separate tests cover these
//! differences:
//!
//! - SGR 21 selects a double underline as in xterm and kitty. Alacritty turns off bold.
//! - LF, IND, NEL, and RI end a pending wrap. Alacritty keeps it, so the next character wraps
//!   again.
//! - At a pending wrap, EL 0 and ED 0 erase the last column and end the wrap. Alacritty's EL 0
//!   erases nothing and ED 0 keeps the wrap pending.
//! - HT at a pending wrap stays in the last column. Alacritty wraps.
//! - CUU, CUD, CNL, and CPL stop at the scroll region's margins. Alacritty moves to the screen
//!   edge.
//! - Resetting origin mode moves the cursor home. In origin mode, Alacritty adds the top of the
//!   region again for CHA and relative moves.
//! - ED 1 from the second row also erases the first row. Alacritty leaves it intact.
//! - IL and DL move the cursor to the first column as on DEC terminals. Alacritty leaves it in
//!   place.
//! - Erasing part of a wide character blanks all of it. Alacritty leaves the other half.
//! - An emoji ZWJ sequence or flag occupies one cell with the width of the cluster. Alacritty
//!   gives each emoji a separate cell. The text and cursor position agree.
//! - The halfwidth katakana sound marks U+FF9E and U+FF9F each take one cell. Alacritty uses
//!   unicode-width and gives them zero width.
//! - A combining mark at the left edge without a preceding character is dropped. Alacritty adds
//!   it to the cell under the cursor.
//! - With autowrap off, a wide character moves left until it fits as in kitty. Alacritty drops
//!   it.
//! - A scroll region that starts past the screen is ignored. Alacritty sets an empty region.
//! - Resetting mode 9, 1000, 1002, or 1003 disables mouse reports as in xterm. Alacritty resets
//!   only the specified mode.
//!
//! # Images
//!
//! [`Emulator::to_svg`] renders the screen as an SVG image. Use [`SvgAnimation`] to turn
//! successive screens into a looping animation for documentation. Both draw block elements, box
//! drawing characters, and braille as shapes so they stay sharp regardless of the viewer's font.
//!
//! # The styled-text format, version 1
//!
//! [`Emulator::styled`] writes one record per line. Use a text diff to compare the screen with
//! output from other tools that support this format.
//!
//! ```text
//! size 80 24
//! cursor 2 23 visible bar
//! text 0 "  ⣷ Working…"
//! style 0 2 3 fg=#7f8ea3
//! style 0 4 13 fg=#d8dee9 bold
//! text 1 ""
//! ```
//!
//! - `size` gives the column and row counts.
//! - `cursor` gives the column and row followed by `visible` and a shape (`block`, `underline`,
//!   `bar`, or `default`) or `hidden` without a shape.
//! - Each row has one `text` line in screen order. The text is a JSON string without continuation
//!   cells or trailing spaces. `serde_json` escapes `"`, `\`, and the C0 controls. Everything
//!   else stays in UTF-8.
//! - Each `text` line is followed by one `style` line per run of cells with the same output
//!   attributes. The fields are the row, start column, exclusive end column, and attributes.
//!   Columns count cells. Runs in the default style have no `style` line. A run can extend past
//!   the trimmed text if, for example, the background is coloured.
//! - Attributes appear in the following order. First come `fg=`, `bg=`, and `ul=` (underline
//!   colour). Next comes `underline` or `underline=double|curly|dotted|dashed`. The remaining
//!   attributes are `bold`, `dim`, `italic`, `blink`, `rapid-blink`, `reverse`, `hidden`,
//!   `strike`, `overline`, and `link=<url>`.
//! - Colours use `#rrggbb`, `idx:N`, or ratatui's names for palette entries 0 to 15. In order,
//!   the names are `black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `gray`,
//!   `dark-gray`, `light-red`, `light-green`, `light-yellow`, `light-blue`, `light-magenta`,
//!   `light-cyan`, and `white`.
//! - Links with different IDs but the same address appear in one run if the other attributes
//!   match.
//! - Every line ends with `\n` including the last one.

mod ambiguous;
mod emulator;
mod event;
mod grid;
mod input;
mod parser;
mod profile;
mod style;
mod width;

pub use emulator::{Cursor, CursorShape, Emulator, SvgAnimation};
pub use event::{ClipboardWrite, Event, FeedError, Pos, UnknownSequence};
pub use grid::Cell;
pub use input::{Key, KeyKind, Mods, Mouse, MouseButton, MouseKind};
pub use profile::{KeyEncoding, Profile, Quirk, Quirks};
pub use style::{Color, Hyperlink, Style, Underline};
pub use width::WidthRules;
