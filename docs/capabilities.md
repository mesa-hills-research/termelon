# Capabilities

`Terminal::open` detects what the terminal supports before the first frame. Termelon uses the
resulting `Capabilities` to choose what to send. Call `terminal.capabilities()` to adapt your
interface too. For example, offer another shortcut if the terminal sends Shift+Enter and Enter as
the same key. Use ASCII borders if the font lacks box-drawing characters.

## What it holds

Most fields use `Support` and can be `Yes`, `No`, or `Unknown`.

| Field | Meaning |
|---|---|
| `probe` | `Complete` or `TimedOut` after a probe, or `NotRun` when the program supplied the capabilities |
| `terminal` | Terminal name and version (for example, `kitty` and `0.32.2`) |
| `multiplexer` | Name and version of tmux or GNU screen if the program runs inside one |
| `colors` | `TrueColor`, `Ansi256`, `Ansi16`, or `None` |
| `width_profile` | How the terminal measures emoji sequences, emoji with VS16, and East Asian ambiguous characters |
| `keyboard` | The kitty keyboard protocol and its flags, xterm's modifyOtherKeys, Windows console key records, or legacy encodings |
| `alternate_screen` | Alternate screen support. The Linux console lacks it. |
| `synchronized_output` | Synchronized updates (mode 2026) |
| `grapheme_clustering` | Grapheme clustering (mode 2027) |
| `hyperlinks` | OSC 8 hyperlinks |
| `underline_styles`, `underline_color` | Curly, dotted, and other underlines (`SGR 4:n`), and their colour (`SGR 58`) |
| `focus_events`, `bracketed_paste`, `mouse` | Focus reports (1004), bracketed paste (2004), SGR mouse reports (1006) |
| `clipboard_write` | Copying with OSC 52 |
| `cursor_shape` | Cursor shapes (`CSI n SP q`) |
| `bce` | Background colour erase. The encoder can erase a run of spaces in the current background colour instead of writing them. |
| `scroll_regions` | Support for scrolling a region of rows. The encoder can move the rows a widget reports as scrolled instead of rewriting them. Only terminals checked in the terminal matrix get `Yes` by default. |
| `title`, `title_stack` | Setting the window title and saving it on xterm's title stack |
| `background` | The background colour that `Terminal::set_background` restores. Use it to choose a light or dark theme. |
| `glyphs` | `Full` or `Limited`. With `Limited`, the font may lack box drawing and braille. |

## How it's found

Termelon uses three sources in order of precedence. A reply from the terminal takes priority over
an environment variable because only the program answering the probe can reliably identify itself.
A `Support` field stays `Unknown` if none of the sources provides an answer.

### The startup probe

At startup Termelon sends a single batch of queries:

- kitty keyboard flags (`CSI ? u`)
- support for modes 2026, 2027, 1004, 2004, and 1006 (DECRQM)
- terminal name and version (XTVERSION and DA2)
- background colour (OSC 11)
- true colour (XTGETTCAP)
- primary device attributes (DA1)

Terminals answer in order and all answer DA1. When the DA1 reply arrives, Termelon treats any
earlier query still unanswered as unsupported. The probe takes one round trip. The Linux console
gets only DA1 because it prints the text after an unrecognized `ESC ]`.

If the terminal doesn't answer, Termelon waits 500 ms by default or 1.5 s over SSH. Set
`Options::probe_timeout` to change the timeout. Termelon discards late replies rather than
treating them as keystrokes.

### The environment

Termelon checks `TERM`, `COLORTERM` (`truecolor` or `24bit`), `NO_COLOR`, `TMUX`, and `STY`. It
also checks terminal-specific variables (`KITTY_WINDOW_ID`, `ALACRITTY_WINDOW_ID`,
`WEZTERM_EXECUTABLE`, `WT_SESSION`, `KONSOLE_VERSION`, `VTE_VERSION`, `XTERM_VERSION`) before
falling back to `TERM_PROGRAM` and `TERM_PROGRAM_VERSION`.

On Windows, Termelon assumes true colour because all supported consoles have virtual terminal
processing. `COLORTERM` and `TERM` can only increase the detected colour depth. A nonempty
`NO_COLOR` disables colour regardless of the detected depth.

### The table of known terminals

For features the probe can't query, Termelon looks up the terminal by name and version. The table
covers xterm, VTE (including GNOME Terminal), Konsole, kitty, Alacritty, WezTerm, foot, Windows
Terminal, Terminal.app, iTerm2, tmux, GNU screen, and the Linux console. Inside a multiplexer,
Termelon uses the multiplexer's entry because the multiplexer parses the program's output.

### Widths

If the terminal supports grapheme clustering, Termelon enables mode 2027. The width profile then
treats an emoji sequence as one cluster.

Set `Options::width_probes` to measure the width profile in a second round trip. Termelon writes
an emoji ZWJ sequence, a heart with VS16, and an ambiguous character. It requests a cursor report
after each and clears them all in the same synchronized update.

## Setting them by hand

To skip the probe and supply your own capabilities, use `Options::capabilities`. This is useful
for tests and for terminals the probe misidentifies.

To override detected fields, set `TERMELON_CAPS` to a comma-separated list of `field=value` pairs.
Termelon ignores unknown fields and values.

```sh
TERMELON_CAPS="colors=256,hyperlinks=no,keyboard=kitty:1,terminal=kitty 0.32.2" my-program
```

| Field | Values |
|---|---|
| Any `Support` field (for example, `hyperlinks` or `synchronized_output`) | `yes`, `no`, or `unknown` |
| `colors` | `truecolor`, `256`, `16`, or `none` |
| `keyboard` | `legacy`, `modify-other-keys`, `kitty`, or `kitty:<flags>` |
| `terminal` | A name optionally followed by a space and a version |
| `multiplexer` | `tmux` or `screen` with an optional version, or `none` |
| `joins_emoji`, `vs16_widens`, and `ambiguous_wide` | `yes`, `no` |
| `background` | `#rrggbb`, `none` |
| `glyphs` | `full`, `limited` |

## Fallbacks

When support is unknown, Termelon sends private modes (`CSI ? n h`) because terminals ignore
unrecognized modes. It sends OSC and DCS strings only when support is known. A terminal that can't
parse these strings might print them.

| Missing | What happens |
|---|---|
| True colour | Termelon matches RGB by perceptual distance. On a 256-colour terminal it searches entries 16 to 255 of xterm's palette. On a 16-colour terminal it chooses a named colour. |
| Colour (`NO_COLOR`) | Termelon omits colour but still sends bold, reverse, and other attributes. |
| Underline styles | A single underline |
| Underline colour | The text's colour |
| Hyperlinks | The text without the link. The program can show the address itself |
| The window title, the title stack, OSC 52 | Nothing is sent |
| The kitty keyboard protocol | Termelon uses xterm's modifyOtherKeys on terminals known to support it. Otherwise it uses legacy encodings that send Shift+Enter as Enter. |
| Synchronized output | Each frame still takes one write. |
| The alternate screen | Termelon clears the screen on open and close so nothing remains. |
| Focus reports, bracketed paste, mouse reports | Termelon leaves unsupported modes off. Without bracketed paste, pasted text arrives as keystrokes. |
| Cursor shapes | The terminal uses its own cursor. Termelon sends no shape until a frame requests one. |
| Box drawing and braille | When `glyphs` is `Limited`, choose `BorderSet::ASCII` and a spinner the font supports. |

## In tests

`testing::TestTerminal` probes the emulator just as it would a real terminal. A test using the
kitty profile gets kitty's capabilities. Use `with_caps` to supply different capabilities. See
[Testing](testing.md).
