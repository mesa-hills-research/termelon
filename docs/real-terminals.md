# Testing in real terminals

`tools/harness` starts a real terminal running `tools/probe`. Once the scene appears, the harness
reads back the screen and compares it cell by cell with the same frame in `termelon-vt` under
that terminal's profile. It compares text in Unicode's composed form and checks colours,
attributes, and the cursor when the terminal reports them.

The probe opens the terminal with Termelon to detect capabilities and measure character widths.
It waits for the size requested by the harness and draws the scene in a frame with a marker on
the last row. It saves a capability report and every byte Termelon wrote to the terminal from the
initial setup and queries through the frame itself. It saves both after drawing the frame and
again when the harness presses `q` to quit.

```sh
cargo build -p harness -p probe
target/debug/harness smoke tmux
target/debug/harness run tmux --probe target/debug/probe --out harness-out
```

`smoke` starts the terminal with `echo` and reads back the result. This distinguishes a broken
setup from a failure in the program under test.

`run` runs all scenes listed by the probe at 80 by 24. Use `--scene` to select scenes and
`--size` to change the dimensions. The `scroll` scene draws a feed, scrolls down three rows, and
scrolls back up one row. Terminals marked as supporting scroll regions scroll a region twice. The
results of this scene determine the `scroll_regions` entries in the capability table.

For each scene the harness saves:

- the probe's output bytes and capability report
- the raw screen data from the terminal
- a JSON report listing the differences
- both screens in styled-text format and an HTML page showing them side by side
- a screenshot if a display is available

The harness also checks the terminal name, version, and detected capabilities (including widths)
against the expected report for that version in `tools/harness/expected`. It lists each change
and exits with status 1 if a screen differs or an answer has changed.

## The terminals

`.github/workflows/terminals.yml` runs a job per terminal and runner on GitHub's hosted runners.

| Terminal | Runner and version | Read back with | Compares | Keys |
|---|---|---|---|---|
| tmux | ubuntu-24.04 (3.4), ubuntu-26.04 (3.6), and macos-26 (3.8) | `capture-pane -p -e -N` | text, colours, attributes, and cursor | `send-keys` |
| GNU screen | ubuntu-26.04 (4.9.1), macos-26 (5.0.2), in a tmux pane | `hardcopy` | Latin-1 text | the pane's `send-keys` |
| kitty | ubuntu-24.04 (0.32.2), ubuntu-26.04 (0.45.0) | `kitten @ get-text --ansi --add-cursor` | text, colours, attributes, and cursor | `kitten @ send-key` |
| xterm | ubuntu-24.04 (390) | the `CSI 10 i` XHTML dump | text, RGB colours, bold, italic, underline, and strike | xdotool |
| WezTerm | ubuntu-24.04 (20240203) | `wezterm cli get-text --escapes` | text, colours, attributes, and cursor | xdotool |
| xterm.js | ubuntu-24.04 (`@xterm/headless` 6.0.0) | a Node.js script that reads the buffer | text, colours, attributes, links, and cursor | No keys. Mouse through its mouse service. |
| VTE | ubuntu-24.04 (0.76.0) | `get_text_format(HTML)` in `tools/harness/vte` | text, RGB colours, and attributes | GTK key, button, and scroll events |
| Alacritty | ubuntu-24.04 (0.13.2) | `grid.json` from `--ref-test` on window close | text, colours, attributes, and links | xdotool |
| Konsole | ubuntu-26.04 (25.12.3) | D-Bus `getAllDisplayedText` | text | xdotool |
| foot | ubuntu-26.04 (1.25.0) under headless sway | a key binding for `pipe-visible` | text | none |
| Ghostty | macos-26 (1.3.1) | the `write_screen_file` action | text | none |
| Linux console | ubuntu-24.04 (kernel 7.0), console 12 | `/dev/vcsu12` for text and `/dev/vcsa12` for the cursor | text, cursor | none |
| Windows Terminal | windows-2025 (1.23), windows-2022 (the portable build of 1.25) | a key binding for `exportBuffer` in the driver settings | text | none |
| conhost | windows-2022, windows-2025 | `ReadConsoleOutputW` in a helper attached to the program's console | text | none |

The harness skips details missing from the terminal's screen data. Each driver's `parse` method
specifies what to omit.

- kitty omits dotted and dashed underlines and reports the first sixteen palette entries as named
  colours.
- WezTerm's `get-text` omits overlines and underline colour. It also drops curly, dotted, and
  dashed underlines. It uses `CSI K` for trailing blanks with the last background still set.
- xterm's dump represents each space as U+00A0 and each blinking cell as white on red.
- The Linux console stores one code point per cell. The second cell of a wide character contains
  U+200B.

On Windows the harness builds a helper called `harness-console` alongside the harness itself. One
instance starts the program in a new console of the requested size. A second attaches to that
console and types with `WriteConsoleInputW`. On conhost it also reads the window.

For Windows Terminal, the driver brings the window to the front and uses `SendInput` to press the
key bound to `exportBuffer`. It sends other keys the same way. The driver writes the Windows
Terminal settings it needs and restores the previous settings when it finishes. Screenshots on
Windows use .NET's `CopyFromScreen`.

Alacritty reports the screen only when its window closes, so reading the screen ends the program.
The driver gives the program time to draw and reads the screen once. By then the probe has saved
its output bytes and report.

GNU screen runs in a tmux pane of the requested size because a detached screen stays at 80 by 24.
The Linux job uses Ubuntu 26.04 because tmux 3.6 sends keystrokes as a terminal would. In tmux
3.4, `send-keys` drops Ctrl+Enter and Ctrl+1 and types the name of Shift+Enter.

## Keys and mouse

`keys` starts the probe with `probe --keys MODE`. The probe enables the mode, displays a marker,
and saves every byte it reads. The harness sends a fixed sequence of key and mouse events through
the terminal's own encoder. It sends a `/` after each event and compares the bytes with those
from `termelon-vt` under the same terminal profile.

The modes are `legacy`, `disambiguate` (flag 1 of the kitty keyboard protocol), and
`modify-other-keys` (xterm level 2). Keyboard modes don't affect mouse events, so the harness
checks those only in legacy mode.

```sh
target/debug/harness keys tmux --probe target/debug/probe --out harness-out
```

Drivers skip keys their tools can't send the way a keyboard would.

- tmux has no name for Ctrl+Backspace. Versions before 3.5 type the name of Shift+Enter when they
  can't encode it.
- Ctrl+A is GNU screen's command key.
- kitty's `send-key` omits the text of a key, so it sends shifted characters and é incorrectly.
- Under Xvfb, Konsole treats function keys from xdotool as if Alt were held down.
- foot skips key checks. Its input tool `wtype` has one level per key and sometimes loses the
  first key after a keymap change.
- Ghostty also skips key checks. On macOS, System Events types é as a different key and the
  system intercepts Ctrl+Left and Ctrl+F5.
- The harness can't type into the Linux console because the kernel has `dev.tty.legacy_tiocsti`
  disabled.

Each combination of terminal, version, and mode has a fixture in
`crates/termelon/tests/fixtures/input`. It contains one line per event with the bytes in hex.
`keys` reports each difference from the fixture.

The decoder tests decode every fixture. The adjacent `decoded.txt` lists events that decode as a
different event. For example, most of these terminals send Ctrl+1 as `1`.

## A new terminal version

A missing expected report or fixture for a new version only produces a notice. The `run` and
`keys` commands save their results under `expected` and `fixtures` in the output directory. For a
new version on a runner, copy these files from the run artifact into `tools/harness/expected` and
`crates/termelon/tests/fixtures/input`. Then write the `decoded.txt` files:

```sh
UPDATE_GOLDENS=1 cargo test -p termelon --lib real_terminals_bytes_decode
```

If you run the terminal locally, use `--update` to write the files in place.

The tests in `tools/harness/tests/samples.rs` check parser changes without running a terminal.
They use screen data recorded on the runners in `tools/harness/tests/samples/recorded`. Each
recording sits alongside the bytes the probe wrote.

## Which jobs are required

Every push to main runs the tmux and xterm.js jobs and kitty's smoke test. The full set runs
nightly, on demand, and on pull requests labelled `terminals`.

A job becomes required after passing three consecutive runs with the expected reports and
fixtures in place. All Linux and macOS jobs except the Linux console have passed that threshold.
Required jobs run without `continue-on-error`, so any failure fails the run.

| Job | Required |
|---|---|
| tmux, on each runner | yes |
| GNU screen, on each runner | yes |
| kitty, on each runner | yes |
| xterm | yes |
| xterm.js | yes |
| VTE | yes |
| WezTerm | yes |
| Alacritty | yes |
| Konsole | yes |
| foot | yes |
| Ghostty | yes |
| Windows Terminal, on each runner | yes |
| conhost, on each runner | yes |
| Linux console | no, it's an experiment |

## Setting up a runner

The workflow in `.github/workflows/terminals.yml` handles this setup on GitHub's runners. To set up
a local runner:

- Under X, start Xvfb first and set `DISPLAY`.
- For foot, run headless sway with floating windows so foot keeps the size it requests. Set
  `WAYLAND_DISPLAY`.
- Start Konsole in a D-Bus session (`dbus-run-session`).
- Install `libxkbcommon-x11-0` for Alacritty and `libegl1` for WezTerm. Their packages don't
  install these libraries.
- On macOS, Ghostty needs Accessibility permission for `osascript`. GitHub's macOS runners grant
  it.
- The Linux console needs passwordless `sudo` for `openvt` and the `/dev/vcs*` devices.

The harness takes screenshots with ImageMagick's `import` if installed and with `screencapture`
on macOS. Screenshots are for visual inspection and never affect a result.

The harness tests run tmux and screen when installed. On every system they check driver parsers
against recorded screen data:

```sh
cargo test -p harness
```
