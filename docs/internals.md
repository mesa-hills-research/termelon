# Internals

This guide describes the crate-private interfaces for decoding input, handling Windows input
records, encoding output, reading and writing, and using the Windows console. See [How it
works](how-it-works.md) for an overview and each module's rustdoc for details.

## The decoder

The reader thread owns a decoder from `event::decode`. It's a pure state machine that processes
bytes and Windows records without doing I/O.

```rust
pub(crate) struct DecoderOptions {
    pub(crate) erase: u8,        // termios VERASE, 0x7f or 0x08
    pub(crate) max_paste: usize, // 64 MiB by default
    pub(crate) all_keys: bool,   // include standalone modifier and lock keys on Windows (kitty flag 8)
}

pub(crate) struct Decoder { /* the tokenizer's state and the outstanding queries */ }

impl Decoder {
    pub(crate) fn new(options: DecoderOptions) -> Self;
    pub(crate) fn feed(&mut self, bytes: &[u8], out: &mut Vec<Decoded>);
    pub(crate) fn has_pending(&self) -> bool;
    pub(crate) fn flush_pending(&mut self, out: &mut Vec<Decoded>);
    pub(crate) fn has_held(&self) -> bool;
    pub(crate) fn flush_held(&mut self, out: &mut Vec<Decoded>);
    pub(crate) fn expect(&mut self, query: Query);
    pub(crate) fn cancel_expected(&mut self);
    pub(crate) fn decode_records(&mut self, records: &[InputRecord], out: &mut Vec<Decoded>);
}
```

`new` takes the terminal's Backspace byte. As in crossterm, `0x7f` always means Backspace and
`0x08` means Backspace if `VERASE` is `0x08` or Ctrl+H otherwise. The decoder can distinguish
Ctrl+Backspace only under the kitty keyboard protocol and on Windows.

`feed` decodes as much input as possible and saves incomplete sequences for the next call. A
sequence split across reads decodes just like one delivered in a single read. `decode_records`
converts Windows console records into the same events as `feed` produces from bytes.

The reader uses two timeouts for incomplete input:

- `has_pending` tells the reader whether to wait for the escape timeout. It returns true for a
  trailing ESC or sequence introducer (`ESC [`, `ESC O`, `ESC ]`, `ESC P`, `ESC _`, `ESC [ M`, and
  its bytes). These could be keys typed with Alt or the start of a sequence. When no more input
  is ready, the reader calls `flush_pending` to decode them as keys. A lone ESC becomes Esc and
  `ESC [` becomes Alt+[. Nothing remains pending.
- `has_held` reports whether the decoder still holds any input. After about a second of silence
  with input held, the reader calls `flush_held`. This prevents a truncated reply or stray
  `ESC ]` from swallowing later keystrokes. `flush_held` decodes pending keys, delivers any paste
  as it stands, and drops any incomplete sequence, string, or character.

A longer sequence prefix such as `ESC [ 1 ;`, a string, a paste, or a partial UTF-8 character can
remain incomplete only across a split read. The decoder holds them through `flush_pending`
without counting them as pending.

The decoder splits a paste longer than `max_paste` into ordered `Event::Paste` events of about
that size. Each contains only whole characters. This bounds the memory used for a paste.

`expect` records one outstanding query. Each matching reply consumes one, and DA1 clears them all
because terminals answer in order. Only cursor reports need this tracking. In the legacy encoding
`CSI r ; c R` can also mean a modified F3. Call `cancel_expected` to clear all outstanding
queries when the probe stops waiting.

```rust
pub(crate) enum Decoded {
    Event(Event),
    Reply(Reply),
}

pub(crate) enum Query {
    CursorPosition, // CSI 6 n
}

pub(crate) enum Reply {
    Da1 { attributes: Vec<u16> },                              // CSI ? a ; b ... c
    Da2 { kind: u16, version: u32 },                           // CSI > kind ; version ; ... c
    ModeReport { mode: u16, private: bool, value: ModeValue }, // DECRPM, CSI ? mode ; value $ y
    CursorPosition { row: u16, column: u16 },                  // CSI row ; column R, while expected
    KittyKeyboard(u8),                                         // CSI ? flags u
    XtVersion(String),                                         // DCS > | text ST
    XtGetTcap { name: String, value: Option<String> },         // DCS 1 + r name = value ST
    Color { which: ColorSlot, rgb: Rgb },                      // OSC 10 or 11 ; rgb:r/g/b
    TerminalSize { rows: u16, columns: u16 },                  // CSI 8 ; rows ; columns t
}

pub(crate) enum ModeValue { NotRecognized, Set, Reset, PermanentlySet, PermanentlyReset }

pub(crate) enum ColorSlot { Foreground, Background } // OSC 10, OSC 11
```

`CursorPosition` uses zero-based coordinates like the rest of the library. `XtGetTcap` contains
the name and value decoded from hex. The value is absent if the terminal doesn't recognize the
name. `Color` scales each channel to 8 bits regardless of how many hex digits the terminal sends.

Mode 2031 theme reports (`CSI ? 997 ; 1 n` and `; 2 n`) can arrive without a query, so the
decoder delivers them as `Event::ColorScheme`.

## Windows input records

`event::records` builds on every system so the decoder tests can run anywhere. The unsafe code in
`sys/windows/console.rs` only copies fields from each `INPUT_RECORD` into these types. The reader
drops menu records.

```rust
pub(crate) enum InputRecord {
    Key(KeyRecord),
    Mouse(MouseRecord),
    WindowSize(WindowSizeRecord),
    Focus(FocusRecord),
}

pub(crate) struct KeyRecord {
    pub(crate) key_down: bool,
    pub(crate) repeat: u16,
    pub(crate) virtual_key: u16,
    pub(crate) scan_code: u16,
    pub(crate) unicode: u16, // one UTF-16 unit, so a surrogate pair takes two records
    pub(crate) control_state: u32,
}

pub(crate) struct MouseRecord {
    pub(crate) column: u16, // the reader converts this to a window-relative column
    pub(crate) row: u16,
    pub(crate) button_state: u32,
    pub(crate) control_state: u32,
    pub(crate) event_flags: u32,
}

pub(crate) struct WindowSizeRecord {
    pub(crate) size: Size, // the reader queries the window size instead of using the buffer size
}

pub(crate) struct FocusRecord {
    pub(crate) focused: bool,
}
```

A key record with repeat count n produces n events. AltGr arrives as Ctrl+Alt with a printable
character and decodes as that character. A `WindowSizeRecord` produces `Event::Resize`.

By default the decoder follows crossterm and drops isolated presses and releases of modifier and
lock keys. It also drops the middle key on the keypad. With `all_keys` enabled the decoder
reports their key codes. When you hold Alt and type digits on the keypad, the resulting character
arrives on Alt release.

## The encoder

The diff and the encoder in `output::encode` work on two buffers of the same area.

```rust
pub(crate) struct Encoder { /* pen and cursor state (position, shape, and visibility) */ }

impl Encoder {
    pub(crate) fn new() -> Self;
    pub(crate) fn encode(
        &mut self,
        prev: &Buffer,
        next: &Buffer,
        cursor: Option<&Cursor>,
        caps: &Capabilities,
        out: &mut Vec<u8>,
    ) -> FrameStats;
    pub(crate) fn encode_regions(
        &mut self,
        before: &Buffer,
        after: &Buffer,
        regions: &[Rect],
        cursor: Option<&Cursor>,
        caps: &Capabilities,
        out: &mut Vec<u8>,
    ) -> FrameStats;
    pub(crate) fn redraw(&mut self);
    pub(crate) fn set_scroll_detection(&mut self, on: bool);
}

pub struct FrameStats {
    pub cells: usize, // cells written
    pub bytes: usize, // bytes appended to out
}
```

`encode` appends a packet to `out` to update the terminal from `prev` to `next`. It positions the
cursor as requested or hides it if `cursor` is `None`. If nothing changed, the encoder appends
nothing and the caller sends no packet. The encoder tracks the cursor's position, shape, and
visibility separately from the two buffers. It derives link IDs from the URLs so the same link
keeps its ID across rows and frames.

For a partial frame, `encode_regions` compares `before` and `after` inside `regions`. The rest of
`before` needn't contain valid screen data. `Buffer::set_clip` restricts writes to `after` to
those regions with two exceptions for wide characters:

- A character starting inside a region is written in full.
- Overwriting part of a character that starts outside a region breaks up that character.

The buffer records any cells changed outside the regions. `encode_regions` writes those cells too
and includes wide characters that cross a region boundary in either buffer.

`redraw` forces a full redraw on the next `encode`. The encoder ignores `prev`, clears the screen,
and writes all nonblank cells. It also resends the cursor state and pen settings.

When `Capabilities::scroll_regions` is `Yes`, the encoder considers scrolling rows a widget
reports as moved through `Buffer::note_scroll`. For each row it compares the cost of the runs
from `diff_row` with and without scrolling. It scrolls only if that saves bytes over a plain
diff.

`set_scroll_detection` enables a search for moved rows when more than half the rows in a frame
have changed. If scrolling saves bytes, the encoder sets the scroll region with `DECSTBM` and
deletes or inserts lines at the top with `CSI n M` or `CSI n L`. Every VT102 descendant supports
this, including the Linux console. The terminal scrolls the rows itself and the encoder writes
only the remaining changes. `Terminal` leaves detection off. The benchmark enables it through the
`unstable-encoder` feature.

`Cursor` specifies the frame's cursor `position`, `shape`, and `blinking` setting. The program
receives `FrameStats` in `CompletedFrame`.

## The writer

In `output::writer` one thread owns the output handle. On Unix it's `/dev/tty` or standard
output. On Windows it's the console output handle. A single mutex protects the packet queue. The
writer releases it before writing. Clones of a `Writer` share the queue and thread. Dropping the
last clone ends the thread.

```rust
pub(crate) struct Writer { /* queue shared with the writer thread */ }

impl Writer {
    pub(crate) fn spawn(out: impl Write + Send + 'static, reset: Vec<u8>) -> io::Result<Self>;
    pub(crate) fn is_idle(&self) -> bool;
    pub(crate) fn send(&self, packet: Vec<u8>) -> Result<(), Failure>;
    pub(crate) fn spare_buffer(&self) -> Vec<u8>;
    pub(crate) fn written(&self) -> Written<'_>; // a Future<Output = ()>
    pub(crate) fn busy_since(&self) -> Option<Instant>;
    pub(crate) fn set_reset(&self, reset: Vec<u8>);
    pub(crate) fn ticket(&self) -> Ticket;
    pub(crate) fn close(&self, tail: &[u8]) -> (Ticket, bool);
    pub(crate) fn wait(&self, ticket: Ticket, timeout: Duration) -> Finish; // Written, Failed, or TimedOut
    pub(crate) fn takeover(&self) -> Takeover;
    pub(crate) fn failure(&self) -> Option<Failure>; // Gone(io::ErrorKind) or Died
}
```

- `spawn` takes the output handle and reset packet. `set_reset` replaces the packet once the
  probe determines which features to enable.
- `is_idle` determines whether `draw` returns `Drawn::Held`. When the writer becomes idle,
  `written` completes and wakes every waiting task on any executor.
- `send` queues frames, out-of-band commands, and probe queries in order. It fails after a writer
  failure and discards packets after `close`.
- `spare_buffer` returns the empty buffer of a packet already written. The next frame can reuse
  it without allocating.
- `busy_since` returns the start time of the current write for the program's watchdog.
- `ticket` covers everything sent so far. `wait` returns `Finish::Written`, `Finish::Failed`, or
  `Finish::TimedOut` for that ticket.
- `close` discards packets the writer hasn't started, then queues the reset and the program's
  `tail`. It reports whether this call ended output. Its ticket counts as written only after the
  writer writes the reset.
- `takeover` returns a handle for sending CAN, ST, and the reset from a separate thread if the
  writer stalls or dies. A record outside the writer's lock prevents duplicate resets.
  `RestoreHandle` (`Clone + Send + Sync`) keeps this handle for `restore_now(timeout)`.
- `failure` records a failed write or the end of the writer thread. The terminal then ends the
  event stream.

## The reader

`sys::unix`, `sys::macos`, and `sys::windows` expose a common reader interface. The reader passes
results to the program thread through `Shared`.

```rust
pub(crate) struct Shared {
    pub(crate) events: EventQueue, // Mutex<VecDeque<Event>>, Condvar, pending Wakers, and closed flag
    pub(crate) replies: ReplySlot, // Mutex and Condvar, open only while the probe waits
    size: AtomicU32,               // width << 16 | height, through size() and set_size()
    redraw: AtomicBool,            // through request_redraw() and take_redraw()
}

pub(crate) struct Reader { /* the thread's handle and its wake pipe or event */ }

impl Reader {
    pub(crate) fn spawn(
        input: OwnedFd,
        decoder: impl Decode, // Decoder methods include feed, has_pending, flush_pending, and expect
        shared: Arc<Shared>,
        escape_timeout: Duration,
        signals: Signals,     // pipes for SIGWINCH, SIGCONT, SIGTSTP, and termination signals
        hooks: Hooks,         // handlers for SIGCONT, SIGTSTP, and termination signals
    ) -> io::Result<Self>;
    pub(crate) fn expect(&self, query: Query);
    pub(crate) fn cancel_expected(&self);
    pub(crate) fn set_escape_timeout(&self, timeout: Duration);
    pub(crate) fn park(&self) -> bool;
    pub(crate) fn unpark(&self);
    pub(crate) fn wait_for_stop(&self, since: u64, start: Duration) -> bool;
    pub(crate) fn stop(self);
}
```

On Unix, `restore::screen::Screen` coordinates the reader and writer. `Screen::open_with` puts
the terminal in raw mode and starts both threads. `enable` sends the setup commands selected from
the probe results. `Screen` also handles closing and suspending the terminal. `release` and
`reacquire` let another program use it temporarily. A writer failure ends the event stream.

On each iteration the reader does the following:

1. Wait for input, a signal, or a wakeup. On Unix each pipe keeps a writer open because a pipe
   without a writer is always ready. The wait has no timeout unless the decoder is waiting for
   more input. A pending sequence uses the escape timeout.
2. Read up to 4 KiB of input or up to 64 records on Windows. Apply any queued `expect` and
   `cancel_expected` requests and any new escape timeout before decoding.
3. Queue events, notify the condition variable, and wake every stored waker. Send replies to the
   reply slot if open and discard them otherwise.
4. If the reader got no input, check the timeouts regardless of what woke it. Call
   `flush_pending` after the escape timeout and `flush_held` after a second of silence with input
   held.
5. Handle signals and window size changes as described below.
6. Close the queue when input ends or fails or the reader thread exits. This ends the `Events`
   stream.

SIGWINCH or a window size record updates the stored size, requests a full redraw, and queues
`Event::Resize`. An ending signal calls `end` to restore the terminal and let the signal
terminate the program.

On SIGTSTP the reader calls the `stop` hook to restore the terminal and stop the process with
SIGSTOP. When the process resumes, the hook takes control of the terminal again. On a SIGCONT
that arrives without a SIGTSTP, the reader calls `resume` to resend the reset and setup and apply
raw mode. Both paths queue `Event::Resumed` and request a full redraw.

`expect`, `cancel_expected`, and `set_escape_timeout` apply to all input read after the call
regardless of when the reader thread runs. Calling `expect` before writing the query is enough.

`park` and `unpark` pause and restart the reader while another program uses the terminal. A
suspend sends SIGTSTP to the process group and calls `wait_for_stop` to wait for the reader to
handle it. `stop` ends the reader thread at close.

## The console on Windows

In `sys::windows` only `console.rs` calls the console API and uses unsafe code. Two traits let
tests run the rest of the module against an in-memory console on any system. `Console` provides
the modes, window, writer handle, and reader input. `Input` lets the reader wait for input, read
it, and check whether more is ready.

```rust
pub(crate) type Screen = ScreenOn<WinConsole>; // CONIN$ and CONOUT$, opened with OpenOptions

impl<C: Console> ScreenOn<C> {
    pub(crate) fn open<D: Decode>(console: C, decoder: impl FnOnce(u8) -> D, escape_timeout: Duration)
        -> io::Result<Self>;                 // Unsupported without virtual terminal processing
    pub(crate) fn enable(&self, enabled: &Enabled) -> io::Result<()>;
    pub(crate) fn set_enabled(&self, enabled: &Enabled);
    pub(crate) fn set_input(&self, mode: InputMode) -> io::Result<()>; // Records or Vt
    pub(crate) fn restore_on_console_events(&self) -> io::Result<()>;
    // writer, shared, window_size, restore_handle, draw_here, expect, cancel_expected,
    // set_escape_timeout, suspend, and close as on Unix. Here suspend returns Unsupported.
}
```

`open` saves the console's input and output modes. It disables line editing, echo, and processed
input so keys arrive individually and Ctrl+C arrives as a key. Output interprets escape sequences
without making a line feed also return the cursor to the start of the line. Closing restores the
original modes exactly. The writer converts each UTF-8 packet to UTF-16 and calls
`WriteConsoleW`, so the code pages never change.

When mouse input is on, `set_enabled` enables mouse records and disables Quick Edit. Otherwise it
leaves Quick Edit as it was so users can still select text. The console sends focus records
regardless of the settings. Termelon converts them to events only if focus reports are on.

The reader waits on console input and a wake event with `WaitForMultipleObjects`. It reads up to
64 records with `ReadConsoleInputW` and converts mouse coordinates to window coordinates. On a
window size record it reads the window size rather than the buffer size.

`InputMode::Records` decodes keys as key records. In `InputMode::Vt` each key-down record carries
a character from the terminal's byte stream, so replies, the kitty protocol, and bracketed paste
decode as on Unix. An Alt release can carry a character too. A pseudoconsole sends an Alt code
for a character the keyboard layout can't produce.

`Terminal` probes in `Vt` so the decoder recognizes console replies. It then switches to
`Records`. If the probe gets no answer, it stays in `Vt` for another 200 ms. After a DA1 reply it
waits for 50 ms without another reply, up to 200 ms in all. The system pseudoconsole answers DA1
itself but forwards some queries to the terminal. Those replies arrive after DA1.

Even in `Records`, the reader passes records that carry terminal output rather than typed keys to
the byte decoder throughout the session. This includes records without a virtual key, an ESC
key-down followed by more character records in the same read, and any records that arrive while
the byte decoder holds a sequence. The decoder discards late replies instead of treating them as
keystrokes. Keys typed during the probe still decode as keys.

Termelon pushes kitty keyboard flags only in `Vt`. In a pseudoconsole the push reaches the
terminal and would make it send keys a records client can't handle. On Windows `caps.keyboard` is
`ConsoleRecords`.

`restore_on_console_events` calls `SetConsoleCtrlHandler` to install a handler once. It restores
the console before Windows terminates the process on window close, Ctrl+Break, logoff, or
shutdown.

On Windows `tests/conpty.rs` uses portable-pty to run programs on a pseudoconsole with the
emulator on the terminal side. Copy `conpty.dll` and `OpenConsole.exe` beside the test binary to
use Windows Terminal's pseudoconsole instead of the system's.

Tests that need a real console window live in `sys/windows/tests.rs`. Run them with `--ignored`.
Two tests record the console and pseudoconsole responses to each query, typed key, and sequence of
terminal bytes. They record each read and how the reader decoded it.

`.github/workflows/windows-console.yml` runs the tests on Windows Server 2022 and 2025 in the
runner's console, a conhost window, and Windows Terminal. It covers both pseudoconsoles and saves
the test output.
