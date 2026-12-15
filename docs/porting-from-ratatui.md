# Porting from ratatui and crossterm

Termelon replaces both ratatui and crossterm. It keeps ratatui's names, fields, and builders for
text, styles, layouts, and widgets. Most drawing code needs only new imports. Terminal setup, event
handling, and tests need more changes.

```toml
[dependencies]
termelon = "0.2"

[dev-dependencies]
termelon = { version = "0.2", features = ["testing"] }
```

## Imports

| ratatui and crossterm | termelon |
|---|---|
| `ratatui::text::{Span, Line, Text}` | `termelon::text::{Span, Line, Text}` |
| `ratatui::style::{Style, Color, Modifier}` | `termelon::style::{Style, Color, Modifier}` |
| `ratatui::layout::{Rect, Position, Size, Layout, Constraint, Alignment}` | `termelon::layout::{...}` (same names) |
| `ratatui::buffer::Buffer` | `termelon::buffer::Buffer` |
| `ratatui::widgets::{Widget, Block, Borders, Clear, Paragraph, Wrap, Padding}` | `termelon::widgets::{...}` (same names) |
| `ratatui::symbols::border::{Set, PLAIN, ROUNDED, ...}` | `termelon::widgets::BorderSet` with `BorderSet::PLAIN`, `ROUNDED`, `THICK`, `DOUBLE`, and `ASCII` |
| `ratatui::{Terminal, Frame}` | `termelon::{Terminal, Frame}` |
| `crossterm::event::{Event, KeyEvent, KeyCode, KeyModifiers, KeyEventKind, MouseEvent, MouseEventKind}` | `termelon::event::{...}` (same names) |
| `ratatui::backend::TestBackend` | `termelon::testing::TestTerminal` |

You can also import common types from the crate root with `use termelon::{Line, Span, Style}`, for
example.

## The terminal

`Terminal::open` sets up the backend, raw mode, the alternate screen, mouse capture, bracketed
paste, focus reports, and kitty keyboard flags in one call. Closing or dropping the terminal
restores the previous state. The panic hook also restores it on panic.

```rust
use termelon::{Drawn, Options, Terminal};

termelon::install_panic_hook();
let mut terminal = Terminal::open(Options::default())?;
match terminal.draw(|frame| ui(frame, &app))? {
    Drawn::Written(done) => { /* done.buffer(), done.cursor(), done.stats() */ }
    Drawn::Held => { /* drawn with the next event, or after terminal.written().await */ }
    _ => {}
}
terminal.close()?;
```

| ratatui and crossterm | termelon |
|---|---|
| `enable_raw_mode`, `EnterAlternateScreen`, `EnableMouseCapture`, `EnableBracketedPaste`, `EnableFocusChange`, `PushKeyboardEnhancementFlags` | `Terminal::open(options)`. Use `Options` to configure mouse mode, paste, focus, and keyboard. |
| `disable_raw_mode`, `LeaveAlternateScreen`, and the rest | Call `terminal.close()` or drop the terminal. |
| `Terminal::new(CrosstermBackend::new(stdout()))` | No separate setup. The terminal has a dedicated writer thread. |
| `terminal.draw(...)?` returns the completed frame | `terminal.draw(...)?` returns `Drawn`. If the terminal hasn't taken the last frame yet, it returns `Held` without drawing the new frame. |
| `terminal.clear()` | `terminal.clear()` schedules a full redraw on the next frame without querying the terminal. |
| `terminal.size()` | `terminal.size()` returns the size without a system call. |
| `execute!(stdout, SetTitle(..))` | `terminal.set_title(..)` |
| An OSC 52 write of your own | `terminal.copy_to_clipboard(..)` |
| A BEL of your own | `terminal.bell()` |
| Printing after the program ends | `terminal.close_with_tail(bytes)` |

Don't write to standard output or standard error while the terminal is open. Its writer thread
owns the screen. If `draw` returns `Held`, the next frame includes all changes since the last
frame the terminal accepted. A slow terminal gets the current frame instead of a backlog.

Termelon also provides `terminal.draw_regions(&regions, ...)` for partial redraws. Use it to
redraw a few rectangles over the last frame (for example, to update a spinner). It writes only the
changes in those regions.

## Frames and buffers

`Frame` supports ratatui's `area()`, `render_widget(widget, area)`, `buffer_mut()`, and
`set_cursor_position(pos)`. To choose the cursor shape, use
`set_cursor(Some(Cursor { position, shape, blinking }))`. The cursor stays hidden on any frame that
doesn't set it.

A cell needs the buffer to look up the text of a grapheme cluster, so Termelon uses accessors
instead of indexing.

| ratatui | termelon |
|---|---|
| `buf[(x, y)].symbol()` | `buf.symbol((x, y))`, or `buf.cell((x, y))?.symbol()` |
| `buf[(x, y)].fg`, `.bg`, `.modifier` | `buf.cell((x, y))?.fg()`, `.bg()`, `.modifier()` |
| `buf[(x, y)].set_symbol(s).set_style(style)` | `buf.cell_mut((x, y))?.set_symbol(s).set_style(style)` |
| `buf.area` | `buf.area()` |
| `buf.set_string`, `set_stringn`, `set_span`, `set_line`, `set_style` | The same |

Outside the buffer, `cell` and `cell_mut` return `None` and `symbol` returns an empty string. None
of them panic. The continuation cells of a wide character also have empty symbols, so joining the
symbols in a row gives the text as it appears on screen.

If you overwrite part of a wide character, Termelon replaces the rest with spaces. In ratatui this
leaves half a character that the terminal won't display.

## Text and widths

`Span`, `Line`, and `Text` have the same constructors and fields as in ratatui (`content`, `style`,
`spans`, `lines`, `alignment`).

Instead of ratatui's `unicode-width` measurement, `width()` uses the terminal's width profile.
`Terminal::open` sets this profile for the process so wrapping and alignment match the cells on
screen. If the terminal displays the parts of an emoji sequence separately, the width reflects
that. Control characters take no cells.

`text::wrap` splits a line into rows at word boundaries just as a wrapped paragraph does.

## Widgets

`Block`, `Borders`, `Clear`, `Paragraph`, `Wrap`, and `Padding` use ratatui's builders and match
its output cell for cell with one deliberate exception. If a wide character would cross the right
edge of a wrapped paragraph, Termelon moves it to the next row. Ratatui lets it overflow by one
cell.

Termelon omits `BorderType` and `border_type`. Replace `border_type(BorderType::Rounded)` with
`border_set(BorderSet::ROUNDED)`.

Termelon doesn't include List, Table, Tabs, Gauge, Scrollbar, Sparkline, Chart, Canvas, or the
stateful widgets. To port a custom widget, implement `Widget`. Its `render(self, area, buf)`
method has the same signature as in ratatui.

## Events

Each call to `terminal.events()` returns an `Events` handle to the same queue.

| crossterm | termelon |
|---|---|
| `event::poll(timeout)` and `event::read()` | `events.next_timeout(timeout)` returns `Ok(None)` on timeout. |
| `event::read()` in a loop until `poll` reports an empty queue | `events.batch()` returns all queued events. |
| `EventStream` | `events.next().await` works on any executor. The `stream` feature adds `Stream`. |
| `Event::Resize(w, h)` | `Event::Resize(Size)` |
| `Event::Key(KeyEvent { code, modifiers, kind, .. })` | The same fields |

Keep any filters for `KeyEventKind::Release`. The Windows console reports key releases as it does
in crossterm. Terminals that support the kitty protocol also report releases when requested
through `Options::keyboard`.

As in crossterm, typing a capital A gives `Char('A')` with `SHIFT`, Shift+Tab gives `BackTab`, and
Ctrl+J is distinct from Enter. `Event::Paste` contains the entire paste and uses `\n` for line
breaks.

On Unix the program receives `Event::Resumed` when it resumes after `terminal.suspend()`. The next
frame redraws the whole screen. On Windows `suspend()` returns an I/O error of kind `Unsupported`.

## Tests

Use `TestTerminal` instead of passing a `TestBackend` to `Terminal::new`. It sends the real
encoder's output to a terminal emulator so your tests see what a terminal would display.

| ratatui | termelon |
|---|---|
| `Terminal::new(TestBackend::new(80, 24))` | `TestTerminal::new(80, 24)` |
| `terminal.draw(...)` | `term.draw(...)` never holds a frame. |
| `terminal.backend().buffer()` | Use `term.screen()` for the visible screen or get the buffer from the `CompletedFrame` returned by `draw`. |
| `terminal.backend().assert_buffer_lines([...])` | `assert_eq!(term.screen().rows(), [...])` or `golden::assert_text` |
| `terminal.get_cursor_position()` | `term.cursor()` includes the shape and returns `None` if the cursor is hidden. |
| `backend.resize(w, h)` | `term.resize(w, h)` |

See [Testing](testing.md) for golden files, styled text, terminal profiles, and output bytes.
