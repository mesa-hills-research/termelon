# Testing

`termelon::testing::TestTerminal` runs in memory. It uses the same buffers, diff, and encoder as
`Terminal` and sends the output bytes to the `termelon-vt` emulator. Your tests can check what a
terminal would actually display, including the cursor, rather than just the contents of the
buffer. Golden files store the screen's plain or styled text alongside the test.

Enable the `testing` feature to use this module:

```toml
[dev-dependencies]
termelon = { version = "0.2", features = ["testing"] }
```

## A test

Pass your drawing function to `TestTerminal::draw` through a closure:

```rust
use termelon::layout::{Position, Rect};
use termelon::testing::{TestTerminal, golden};
use termelon::text::Line;
use termelon::{CursorShape, Frame};

fn draw(frame: &mut Frame<'_>, prompt: &str) {
    let row = Rect::new(0, frame.area().height - 1, frame.area().width, 1);
    frame.render_widget(Line::from(format!("› {prompt}")), row);
    frame.set_cursor_position((2 + prompt.len() as u16, row.y));
}

#[test]
fn the_prompt_shows_on_the_last_row() {
    let mut term = TestTerminal::new(40, 10);
    term.draw(|frame| draw(frame, "ask")).unwrap();
    let cursor = term.cursor().unwrap();
    assert_eq!(cursor.position, Position::new(5, 9));
    assert_eq!(cursor.shape, CursorShape::Default);
    golden::assert_text("tests/goldens/prompt.txt", &term.screen().text());
    golden::assert_styled("tests/goldens/prompt.styled", &term.screen().styled());
}
```

On success `TestTerminal::draw` returns a `CompletedFrame` so you can also inspect the buffer.
This is the same type you get in `Drawn::Written` from `Terminal::draw`. The call fails if a
frame emits a sequence the emulator doesn't recognize. No frame should do that.

## The screen

`term.screen()` reads back what the terminal shows.

| Method | Result |
|---|---|
| `text()` | Rows joined with `\n` after trimming trailing spaces and omitting continuation cells of wide characters |
| `rows()` | One string per row with the same trimming and omissions |
| `styled()` | The screen in the styled-text format described below |
| `to_html()` | An HTML fragment with colours and attributes for viewing in a browser |
| `to_svg()` | An SVG image of the screen for documentation. Use `vt::SvgAnimation` to animate a sequence of screens. |
| `cursor()` | The cursor's position, shape, and blink setting, or `None` if hidden |
| `cell(x, y)` | The text, width, and style of a cell as displayed by the terminal |

The screen shows the colours the terminal received. On a 256-colour terminal an RGB colour
becomes the nearest available palette match. The encoder can also replace a styled space with a
plain one if they look the same. A bold space with no background is one example.

Use `term.emulator()` to inspect state and events that aren't on screen. You can check the active
modes, title, OSC 52 writes, and event log. The log records each character drawn and whether the
cursor was visible at the time.

## Styled text

The styled-text format puts each record on a separate line to make diffs easy to read. After the
size and cursor, each row has a `text` line followed by one `style` line per run of cells sharing
a non-default style. Each `style` line lists the row, start and end columns, and attributes.

```text
size 12 2
cursor 0 1 hidden
text 0 "╭ build ─╮"
style 0 0 10 fg=#7f8ea3
text 1 "failed: 2"
style 1 0 7 fg=red bold
```

See the `termelon-vt` documentation for the full specification of version 1.

## Goldens

`golden::assert_text(path, &text)` and `golden::assert_styled(path, &styled)` compare the output
with the file at `path`. Paths are relative to the package directory where `cargo test` runs the
tests. A mismatch fails the test and shows a diff. Lines marked `-` come from the golden file and
lines marked `+` show the actual output.

```text
the text differs from the golden tests/goldens/prompt.txt, whose lines are marked - and the test's +.
Run the test with UPDATE_GOLDENS=1 to accept it.
@@ line 8 @@
  
  
- › ask
+ › ask again
```

Run `UPDATE_GOLDENS=1 cargo test` to write each test's output to its golden file instead of
failing on a difference. This creates any missing files and directories. Review the diff before
committing the golden files.

## Terminals and capabilities

`TestTerminal` emulates xterm by default. Pass a profile to `with_profile` to choose a different
terminal. A profile determines how the emulator measures characters, which modes it supports, and
how it answers queries.

`termelon::testing::vt` re-exports the `termelon-vt` profiles. Choose from `xterm`, `kitty`,
`konsole`, `windows_terminal`, `tmux_3_4`, `linux_console`, and `silent`.

The startup probe detects the emulated terminal's capabilities just as `Terminal::open` would.
Use `with_caps` to supply them instead. Pass `Options` to `with_options` to configure setup.

```rust
use termelon::caps::{Capabilities, ColorDepth};
use termelon::testing::{TestTerminal, vt};

let mut caps = Capabilities::default();
caps.colors = ColorDepth::Ansi16;
let term = TestTerminal::new(80, 24).with_profile(vt::Profile::kitty()).with_caps(caps);
```

Frames use the width profile from the terminal's capabilities. Your own measurements inside the
draw closure use it too, including calls to `Line::width` and `text::width`. For measurements
outside the closure, use `text::with_width_profile`.

A program shouldn't rely on quirks that vary between terminals. Some terminals ignore the
autowrap switch or leave half a wide character after an overwrite. Add each quirk in
`vt::Quirk::ALL` to a profile in turn and draw the screen to check that it still looks right:

```rust
for quirk in vt::Quirk::ALL {
    let mut term = TestTerminal::new(40, 10).with_profile(vt::Profile::xterm().with_quirk(quirk));
    term.draw(|frame| draw(frame, "ask")).unwrap();
    assert_eq!(term.screen().rows()[9], "› ask", "{quirk:?}");
}
```

## Partial frames, resizes, and clears

`draw_regions(&regions, ...)` draws a partial frame just like `Terminal::draw_regions`. Before
the first frame, after `resize(width, height)`, and after `clear()`, it returns
`Drawn::FullFrameDue` without calling the closure. The next `draw` redraws the entire screen.

## Bytes

`take_output()` returns the bytes a terminal would have received since the last call. The first
frame starts with the setup commands to enter the alternate screen and enable the requested
modes. To check the bytes of a later frame, call `take_output()` once before drawing it:

```rust
let mut term = TestTerminal::new(20, 2);
term.draw(|frame| frame.render_widget("ready", frame.area())).unwrap();
term.take_output();
term.draw(|frame| frame.render_widget("ready", frame.area())).unwrap();
assert!(term.take_output().is_empty(), "an unchanged frame writes nothing");
```
