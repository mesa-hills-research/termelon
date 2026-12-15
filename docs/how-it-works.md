# How it works

Termelon manages the terminal from open to close. Your program draws frames into a cell buffer
and reads events. Two dedicated threads handle terminal input and output.

## Crates

| Crate | Holds |
|---|---|
| `crates/termelon` | The library |
| `crates/termelon-vt` | A terminal emulator for testing what appears on screen. It checks the library's output independently because it doesn't depend on `termelon`. |
| `tools/probe` | Measures real terminals and draws test scenes inside them |
| `tools/harness` | Starts real terminals with the probe, drives them, and reads back their screens |
| `tools/bench` | Workloads that compare the output layer with ratatui and crossterm |

The tools aren't published, so ratatui and crossterm never enter a user's dependency tree.

## Modules

| Module | Holds |
|---|---|
| `terminal` | `Terminal`, `Options`, `Events`, `draw`, out-of-band commands, close, and restore |
| `frame` | `Frame`, the cursor request, and partial frames |
| `buffer` | `Cell`, `Buffer`, the cluster table, and the extras table |
| `style` | `Color`, `Modifier`, `UnderlineStyle`, and `Style` |
| `text` | `Span`, `Line`, `Text`, grapheme iteration, widths, and wrapping |
| `layout` | `Position`, `Size`, `Rect`, `Layout`, and `Constraint` |
| `widgets` | `Widget`, `Block`, `BorderSet`, `Clear`, `Paragraph`, and `FeedView` |
| `feed` | Scrolling and placement for `FeedView` and other renderers |
| `output` | The diff, the encoder, and the writer thread |
| `event` | `Event` and its types, the tokenizer, and decoders |
| `caps` | `Capabilities`, the startup probe, environment rules, and the table of known terminals |
| `sys` | Private platform code in `unix`, `macos`, and `windows` |
| `testing` | `TestTerminal`, screen text, styled text, and golden files |

## Threads

Your program controls the event loop. `Terminal::open` starts two threads and returns a
`Terminal` for drawing. Call `terminal.events()` to get an `Events` handle for reading input.

```
 program thread                         reader thread                      writer thread
 Terminal::draw ── diff, encode ──► packet ──────────────────────────────► write_all(tty)
 Events::next ◄── queue ◄── decode ◄── read ◄── wait(tty, signal pipe, wake pipe)
 the probe ── queries ──► writer         replies ──► reply slot
```

On Unix the reader thread waits for terminal input, a signal pipe, and a wake pipe. It uses `poll`
on Linux and the BSDs and `select` on macOS because `poll` doesn't work on `/dev/tty` there. On
Windows it waits for console input and a wake event with `WaitForMultipleObjects`. It decodes the
input and queues the events.

Use `Events` to read the queue. `next_timeout` blocks and `try_next` doesn't. `batch` returns all
queued events. `next` returns a future that works on any executor. The queue keeps the waker for
each pending poll so tasks needn't wait for another wakeup when an event arrives.

The reader stores the terminal size in an atomic. `Terminal::size` reads it without a system
call. `draw` also queries the system once per frame because only the terminal's foreground
process group receives SIGWINCH.

`draw` renders, diffs, and encodes on the program's thread. This work uses only the CPU. It passes
the bytes to the writer thread to write the packets in order. If the terminal stops reading, only
the writer blocks.

## Frames

If the writer is still busy with an earlier frame, `Terminal::draw(|frame| ...)` returns
`Drawn::Held` without calling the closure. `Terminal::written()` completes when the writer is
idle again. The next frame includes every change since the last frame the terminal accepted, so a
slow terminal gets the current frame instead of a backlog.

When the writer is idle, `draw` resets the back buffer and runs the closure. It compares the
result with the front buffer. That buffer represents what the terminal will show once the writer
has sent all pending packets. `draw` encodes the changes in one packet, swaps the buffers, and
returns `Drawn::Written`.

A resize, a resume, or a call to `Terminal::clear()` forces a full redraw. `Held` leaves the flag
set until a full frame reaches the writer. A full redraw clears the screen with `CSI 2 J` and
writes the nonblank cells. If the terminal supports erasing with the pen's background (`bce`),
Termelon clears the screen to the background colour most spaces share. It then writes only cells
that differ from that background. Drawing never queries the cursor position.

Use `Terminal::draw_regions(&[Rect], ...)` to draw a partial frame. The closure draws into the
front buffer. Termelon clips writes to the regions and compares only those regions and any cells
affected by a wide character crossing a boundary. It writes the changes so the cost of animation
scales with the area that moves.

`testing::TestTerminal` follows the same steps with the same buffers and encoder. It sends the
bytes to `termelon-vt` instead of the writer so tests see what a terminal would display.

## Cells and widths

A `Cell` occupies 16 bytes and implements `Copy`. It stores a single character inline as UTF-8 so
the encoder can copy most symbols straight to the output. For longer grapheme clusters it stores
a tag and an index into the buffer's cluster table. Each buffer has a separate table for rare
data such as underline colours and hyperlinks.

The trailing cells of a wide character have a continuation tag. The buffer keeps every wide
character together with all its continuation cells. A continuation cell always has a leading
cell.

The buffer's `WidthProfile` determines a cluster's width once at write time. `Terminal::open`
sets the process profile to match the terminal. `text::width_profile` returns that profile.
`text::width`, the text types' `width` methods, and `Buffer::empty` all use it. Tests can set a
profile for the current thread with `text::with_width_profile`.

Termelon marks cells whose widths vary between terminals. Examples include emoji sequences and
emoji too new for many terminals' width tables. The encoder writes spaces over the cluster's
cells, then writes the cluster. Next it rewrites any neighbouring cells the widest rendering of
the cluster would cover. It positions each cell using absolute coordinates. A terminal that
disagrees about the width can leave blanks within the cluster but won't misplace surrounding text.

If the widest possible rendering won't fit before the right edge, the encoder leaves the cluster
blank. Otherwise a terminal could push the cluster back over the preceding cells.

East Asian ambiguous characters follow the width profile without a mark. These include
box-drawing characters and the Greek and Cyrillic alphabets. Every terminal measured draws them
narrow unless configured for East Asian text. Resynchronizing the cursor after each would make
these characters take several times longer to write.

## Output

The diff compares rows as slices and finds runs of changed cells. It treats each wide character
as a unit. If resending the cells between two runs costs less than moving the cursor, it merges
the runs.

The encoder uses the shortest cursor moves and the fewest SGR parameters needed to change the
current pen. It maps colours to the terminal's colour depth. An empty SGR would reset everything,
so the encoder never sends one. Termelon disables autowrap while it controls the screen to
prevent writes in the last column from scrolling it.

For trailing spaces with the default background the encoder uses `CSI K`. It does the same for
other background colours if the terminal erases with the pen's background (`bce`). Otherwise it
writes those spaces explicitly so the result looks the same on both kinds of terminal.

The writer sends a frame's packet in one write:

```
CSI ? 2026 h                      begin the synchronized update, unless the terminal lacks it
CSI ? 25 l                        hide the cursor, if it was visible
<runs: moves, SGR changes, OSC 8, text>
SGR 0, and OSC 8 ; ; ST if a link is open
CSI row ; col H                   the cursor's place
CSI n SP q                        its shape, if it changed
CSI ? 25 h                        show it, if the frame has one
CSI ? 2026 l                      end the synchronized update
```

If no cells change and no redraw is due, the encoder sends only cursor updates. If the cursor
also stays the same, it sends nothing.

Widgets report row movement with `Buffer::note_scroll`. For example, `FeedView` reports a scroll.
If `Capabilities::scroll_regions` is `Yes`, the encoder compares the runs the diff would write
with and without scrolling. It scrolls only if that saves bytes, so an incorrect hint costs no
extra bytes.

To scroll, the encoder sets a scroll region over the rows and deletes or inserts lines at the top
(`CSI n M` or `CSI n L`). It writes just the new rows and any cells outside the widget that need
updating within the region. After setting the region and again after resetting it, the encoder
positions the cursor explicitly rather than assuming it moved home.

Closing or dropping the `Terminal` restores the terminal. The panic hook installed by
`Options::panic_hook` also restores it on panic. With `Options::restore_on_signals` enabled,
Termelon restores it on a signal that ends the program.

Termelon builds a reset packet at open based on the modes it enabled. It updates the packet if
the program later enables mouse reports or sets the background. Turning a mode off leaves it in
the reset packet because closing drops queued writes that haven't started. Turning a mode off
twice has no further effect.

The reset ends any synchronized update and restores the original background if the program set
one. It pops the kitty keyboard flags, disables active reports, resets the pen, and enables
autowrap. It then resets the scroll region, leaves the alternate screen, shows the cursor, and
restores the title.

A stop (SIGTSTP) sends the same reset. Resuming sends the setup again. If the writer stalls
mid-write, `RestoreHandle::restore_now` sends CAN, ST, and the reset once from a separate thread.
The writer stops within its current 4 KiB chunk.

`Terminal::set_background` changes the colour of cells with the default background and the margin
many terminals leave around them. The margin is a few pixels wide in VTE and 8 pixels in Windows
Terminal's default profile. If your program paints a background on every cell, set the terminal
background to the same colour so the margin matches. Termelon sends the command only if the
terminal reported its background at open.

Termelon restores the background it found at open. This can be the terminal default or a colour
set with `OSC 11` by a shell theme. To tell them apart, the first call that sets a colour resets
the background (`OSC 111`), queries it (`OSC 11 ; ?`), sets the new colour, and sends DA1. A
single write keeps the reset invisible. The program waits one round trip for the reply.

- If the reply matches the colour reported at open, Termelon treats that colour as the default.
  To restore it, Termelon sends the original colour for terminals without `OSC 111` support and
  then sends `OSC 111`. A profile that changed in the meantime will show its new default. An
  explicit setting identical to the default is indistinguishable and gets restored as the default
  too.
- Until the reply arrives, or if it's missing or different, Termelon restores the colour with
  `OSC 11` alone. This preserves an explicit override.

Once a program sets the background, the reset packet keeps restoring it even after
`set_background(None)` has restored it. Closing can discard a pending write. Restoring the colour
twice has no further effect.

A process killed by SIGKILL can't restore the colour, screen, or modes. The terminal keeps the
colour until you reset it with `printf '\e]111\a'`. A later program that sets the background sees
the previous colour as an override and preserves it.

Some terminals accept a colour without displaying it. Ptyxis 50 draws its own background behind
VTE's cells, so the margin retains the profile colour.

## Input

The tokenizer follows the VT500 parser design. It converts bytes into tokens within fixed limits.
The decoders convert text, controls, escape sequences, strings, and pastes into events.

A lone ESC at the end of the available input becomes an Esc key if no further byte arrives within
`Options::escape_timeout`. The default is 20 ms or 100 ms under the kitty keyboard protocol. On
Windows the decoder converts console input records into the same events.

Replies to the library's queries go to the probe's reply slot rather than the event queue.
Termelon discards replies if nothing is waiting for them.

## Capabilities

Before delivering any events to the program, the startup probe sends a batch of queries ending
with DA1 (`CSI c`). Every terminal tested answers DA1. Terminals reply in order, so the probe can
treat any query still unanswered at that point as unsupported. This takes one round trip. On
Windows the probe waits up to 200 ms longer (see [Windows consoles](#windows-consoles)). If the
terminal doesn't reply at all, the probe waits up to `Options::probe_timeout`.

Termelon uses environment variables and a table of known terminals and versions for features it
can't query. Replies take precedence over environment variables. Use `TERMELON_CAPS` to override
individual fields.

When support is unknown, Termelon sends private modes because terminals ignore modes they don't
recognize. It avoids OSC and DCS strings because terminals that can't parse them might print
them.

## Windows consoles

On Windows a program runs either in a conhost window or in a pseudoconsole (ConPTY) connected to
a terminal such as Windows Terminal. The pseudoconsole runs the system's conhost or an
`OpenConsole.exe` bundled with the terminal.

The following observations come from console tests on Windows Server 2022 (conhost 10.0.20348)
and 2025 (10.0.26100). The tests used Windows Terminal 1.23 and 1.25 and the pseudoconsole from
Windows Terminal 1.25.

A console puts query replies into its input as key records for each UTF-16 unit. None of the
records have a virtual key, scan code, or modifiers, even for ESC. Server 2022's conhost sends a
press and a release for each character of its own replies. The other consoles send only a press.
Replies generated by the console itself arrive this way in both records mode and virtual terminal
input mode. The source of the reply depends on the console and the query.

| Query | conhost 2022 | conhost 2025 | system pseudoconsole 2022 | system pseudoconsole 2025 | Windows Terminal's pseudoconsole |
|---|---|---|---|---|---|
| DA1, DA2, and cursor report | itself | itself | itself | itself | the terminal |
| DECRQM, `CSI 18 t` | nobody | itself | the terminal | itself | the terminal |
| kitty `CSI ? u` | nobody | nobody | the terminal | the terminal | the terminal |
| XTVERSION | nobody | nobody | the terminal (it drops the reply) | the terminal | the terminal |
| OSC 11 | nobody | nobody | the terminal (it drops the reply) | nobody | the terminal |

conhost replies to DA1 with `CSI ? 1 ; 0 c` on Server 2022 and
`CSI ? 61 ; 1 ; 6 ; 7 ; 21 ; 22 ; 23 ; 24 ; 28 ; 32 ; 42 c` on Server 2025. On Server 2025 it
answers DECRQM for mode 2026 with "not recognised". This hides the terminal's synchronized output
support behind the system pseudoconsole.

A pseudoconsole that answers DA1 itself does so immediately. The terminal's replies to forwarded
queries arrive later, so the probe waits for a quiet interval after DA1 on Windows. Windows
Terminal answers the kitty query with flags 0 starting in 1.25. Version 1.23 doesn't answer it.
Neither version answers XTVERSION.

In records mode a pseudoconsole converts the terminal's bytes into input records:

- Known key sequences become key records. Examples include Up, F5, Ctrl+C, and Alt+x. Sequences in
  win32-input-mode become the records they encode. Windows Terminal uses this mode, so its keys
  arrive intact.
- Windows Terminal's pseudoconsole passes unknown sequences such as kitty's `CSI 13 ; 2 u` and
  late replies as characters without a key. The system pseudoconsole drops them except that
  Server 2025 converts the end of an XTVERSION reply into `Alt+\`.
- Under Windows Terminal a cursor report arrives as F3 because `CSI 1 ; 1 R` is also the sequence
  for F3.
- A paste loses its bracketed-paste markers and arrives as typed keys.
- A lone ESC arrives as Esc on Server 2022. The pseudoconsoles in Server 2025 and Windows
  Terminal hold it.
- If the keyboard layout has no key for a character (for example, an emoji), the system
  pseudoconsole sends one Alt code per UTF-16 unit. It holds Alt while pressing keypad digits and
  sends the character on release. This also happens in virtual terminal input mode. Windows
  Terminal's pseudoconsole passes the character directly.
- SGR mouse reports become mouse records and focus reports become focus records. Server 2022's
  pseudoconsole drops focus records.

In virtual terminal input mode the terminal's bytes pass as characters without a key. There are
three exceptions:

- The system pseudoconsoles drop OSC strings. Server 2022 also drops DCS strings.
- The Server 2025 and Windows Terminal pseudoconsoles drop focus reports.
- The system pseudoconsole sends Alt codes as described above.

The tests didn't measure Windows Terminal's kitty keys and releases under the protocol's flags,
so Termelon uses records mode after the probe.

In records mode `ReadConsoleInputW` returns key records exactly as `WriteConsoleInputW` wrote
them. In virtual terminal input mode the console converts key presses to characters and loses the
modifiers. Up becomes `ESC [ A` and Shift+Enter becomes a carriage return. conhost passes
releases unchanged and Windows Terminal drops them.

Both conhost and Windows Terminal send focus records when their windows gain focus. A conhost
window with mouse input enabled also reports pointer movement over the window.
`ReadConsoleOutputCharacterW` returns a wide character once for its two cells. It returns U+FFFD
for characters outside the BMP.

Windows Terminal's pseudoconsole passes output through byte for byte. This includes synchronized
output, RGB colour, curly underlines, links, and kitty flag pushes. Server 2025 rewrites `CSI 0 m`
as `CSI m` and adds an `id` to each link. Server 2022 draws its own copy of the screen. It loses
curly underlines and separates a link's text from its sequence.

At startup every pseudoconsole queries its terminal for the cursor position. Server 2025 and
Windows Terminal also enable focus reports and win32-input-mode.

On both runner images the default console is conhost without a window. `conhost.exe PROGRAM`
opens a conhost window even on Server 2025. The portable build of Windows Terminal runs on Server
2022.

If you start a conhost window with `CREATE_NEW_CONSOLE`, any process that attaches with
`AttachConsole` can send key records with `WriteConsoleInputW` and read cells with
`ReadConsoleOutputW`. On the alternate screen `GetConsoleCursorInfo` always reports a visible
cursor regardless of the program's setting.

Windows Terminal's `exportBuffer` action writes the visible screen text to a file. Once the
window is in front, `SendInput` can press the key bound to this action. The `--size` option sets
the window to the exact dimensions requested in cells. Both work on both images with Windows
Terminal 1.23 installed and 1.25 portable.

[Internals](internals.md) lists the private interfaces between these parts.
