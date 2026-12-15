# Why this is safe

The workspace denies `unsafe_code` except in the library modules `sys/macos.rs` and
`sys/windows/console.rs` and the harness's Windows driver in `tools/harness/src/windows.rs`. Each
unsafe block contains one unsafe operation.

Every unsafe block, `unsafe impl`, `unsafe extern` block, and unsafe attribute needs a comment
directly above it. Start the comment with `// SAFETY: [id]` and explain why the operation is
safe. Use lowercase letters, digits, and hyphens in the ID. Each `##` heading in this file names
an ID (for example, `## win-read-input`). Blocks that make the same call for the same reason may
share an entry.

`crates/termelon/tests/unsafe_inventory.rs` lists every `unsafe` in the workspace. The test fails
if it finds one in any other file, a missing `SAFETY` comment, an ID without an entry, or an entry
without a reference in the code.

Each entry explains the call's argument requirements and how the code meets them. It also
describes what happens on failure and what must stay true if the code changes.

On Windows, `console.rs` only calls the console API and copies the results into plain structs.
Safe code selects modes, runs the reader loop, and decodes records. Tests run this code against an
in-memory console on every system.

## macos-select

The reader thread calls `wait` in `crates/termelon/src/sys/macos.rs` because `poll` doesn't work
on `/dev/tty` on macOS.

`rustix::event::select` is unsafe because it can't check that every descriptor in its sets is
open. Closing a descriptor during the call or reusing a closed descriptor before it could make
`select` watch the wrong file. The remaining requirements are enforced by rustix's types or
checked by the code. Each set must hold `nfds` descriptors and the timeout must be valid for
`select`.

- All descriptors in the single set come from `fds`. Each `BorrowedFd` keeps its descriptor open
  until `select` returns.
- `nfds` is one more than the highest descriptor. Sizing the set with `fd_set_num_elements` for
  that `nfds` leaves room for every descriptor. Like `_DARWIN_UNLIMITED_SELECT`, rustix accepts
  sets of any size, so descriptors above 1024 work too.
- `timespec` caps the timeout at one day, well within the range `select` accepts.

If `select` fails, `wait` returns the error. The reader retries on `EINTR`. Any other error ends
the reader and closes the event stream.

Keep every descriptor borrowed throughout the call and size each set from the highest descriptor.
Never add an unborrowed raw descriptor to a set.

## win-console-mode

`mode` and `set_mode` in `crates/termelon/src/sys/windows/console.rs` read and set the console's
input and output modes.

Both `GetConsoleMode` and `SetConsoleMode` require an open console handle. The caller must borrow
it from a `File` that outlives the call. `GetConsoleMode` also requires space for the result. It
writes through `&raw mut` to a local `u32` that lives through the call.

A failed call returns the system error. An unsupported mode causes the call to fail without
changing the mode.

## win-screen-buffer-info

`window` in `crates/termelon/src/sys/windows/console.rs` reads the window rectangle.

`GetConsoleScreenBufferInfo` needs an open screen buffer handle and space for a
`CONSOLE_SCREEN_BUFFER_INFO`. The code borrows the handle from a `File` for the call. It
initializes a local structure with `Default` and passes it through `&raw mut`. Keep the exact
type the API expects so the size stays correct.

If the call fails, it returns the system error and the reader keeps the previous rectangle.

## win-pending-input

`pending` in `crates/termelon/src/sys/windows/console.rs` counts queued input records.

`GetNumberOfConsoleInputEvents` needs an open input handle and space for a `u32`. The code
borrows the handle from a `File` for the call. The function writes the count to a local variable
through `&raw mut`. A failed call returns the system error and ends the reader.

## win-read-input

`read_records` in `crates/termelon/src/sys/windows/console.rs` reads console input records.

`ReadConsoleInputW` writes up to `nLength` records into the buffer and reports how many it wrote.
It waits if the input is empty.

- The buffer is a local array of `READ_RECORDS` records. Keep `nLength` equal to the array length
  so the call can't write past the end.
- The call writes the count to a local `u32` through `&raw mut`. The reader takes only that many
  records, up to the length of the array.
- The handle is borrowed from a `File` for the call.
- The reader avoids waiting by calling `ReadConsoleInputW` only after
  `GetNumberOfConsoleInputEvents` reports queued records.

A failed call returns the system error, ends the reader, and closes the event stream.

## win-record-union

`copy_record` in `crates/termelon/src/sys/windows/console.rs` reads the union in an
`INPUT_RECORD`.

Only read the field selected by `EventType`. Keep each read in the corresponding match arm:

- `KEY_EVENT` selects `KeyEvent`.
- `MOUSE_EVENT` selects `MouseEvent`.
- `FOCUS_EVENT` selects `FocusEvent`.

Window size and menu records require no field reads. The `uChar` union in a key record stores two
integer fields at the same address. Either read is defined. `ReadConsoleInputW` fills
`UnicodeChar`.

## win-create-event

`WakeEvent::new` in `crates/termelon/src/sys/windows/console.rs` creates the event that wakes the
reader.

`CreateEventW` accepts null pointers for both the optional security attributes and the optional
name. The code passes null for both. The call returns a new handle or null. On a null result
`WakeEvent::new` returns the system error.

## win-own-event

`WakeEvent::new` in `crates/termelon/src/sys/windows/console.rs` takes ownership of the new event
handle.

`OwnedHandle::from_raw_handle` requires exclusive ownership because `OwnedHandle` closes the
handle on drop. The code checks that the handle just returned by `CreateEventW` is non-null.
Nothing else has seen it.

## win-set-event

`WakeEvent::wake` in `crates/termelon/src/sys/windows/console.rs` signals the event.

`SetEvent` needs an open event handle. The `WakeEvent` borrowed through `self` owns the handle
and keeps it open for the call. Failure is ignored because the reader can also exit on its own
when the program stops it.

## win-wait

`wait` in `crates/termelon/src/sys/windows/console.rs` waits for console input or the wake event.

`WaitForMultipleObjects` reads `nCount` handles from the array. All handles must stay open and
`nCount` must be at most 64.

- The array holds `N` handles. Here `N` is 2. Keep each `BorrowedHandle` borrowed for the full
  call so none can close before it returns.
- A finite timeout is capped below `INFINITE`. A wait without a timeout uses `INFINITE`.

`WAIT_FAILED` returns the system error. An abandoned wait is also an error and can occur only
with mutexes. Either error ends the reader.

## win-write-console

`write_units` in `crates/termelon/src/sys/windows/console.rs` writes to the screen.

`WriteConsoleW` reads `nNumberOfCharsToWrite` UTF-16 units from the buffer and reports how many
it wrote. It requires a null reserved pointer.

- Keep the input count equal to the length of the slice so the function reads only that slice.
- The function writes the output count to a local `u32` through `&raw mut`.
- The reserved pointer is null. The handle is borrowed from a `File` for the call.

A failed call returns the system error and causes the writer to fail.

## win-ctrl-handler

`restore_on_console_events` calls `set_ctrl_handler` in
`crates/termelon/src/sys/windows/console.rs` to install the handler once.

`SetConsoleCtrlHandler` stores a function pointer. For each console control event the system
calls the function on a system thread. The handler must remain valid for the life of the process
and be safe to call from any thread.

`on_console_event` is a plain library function. It never waits indefinitely for a lock. It tries
to acquire the handle's lock for 50 ms. The handler returns false so the system ends the process
as it would without a handler.

If registration fails, `set_ctrl_handler` returns the system error.

## win-write-input

Tests use `testing::write_input` in `crates/termelon/src/sys/windows/console.rs` to type into a
real console.

`WriteConsoleInputW` reads `nLength` records from the buffer and reports how many it wrote.
`nLength` is the length of the vector of records. Each record is fully initialized and its union
contains the field selected by its event type. The count is a local `u32` and the handle is
borrowed from a `File`.

## win-read-output

Tests use `testing::read_text` in `crates/termelon/src/sys/windows/console.rs` to read back the
screen of a real console.

`ReadConsoleOutputCharacterW` writes up to `nLength` UTF-16 units into a vector of that length.
It writes the number of units read to a local `u32`. The code reads back only that many units and
borrows the handle from a `File`.

## win-code-page

A test uses `testing::code_pages` in `crates/termelon/src/sys/windows/console.rs` to check that
the library leaves a real console's code pages unchanged.

`GetConsoleCP` and `GetConsoleOutputCP` take no arguments and read the process's console. If
either returns zero, `testing::code_pages` returns the system error.

## harness-free-console

The harness's console helper calls `attach_console` in `tools/harness/src/windows.rs` to attach
to a program's console. It first calls `FreeConsole` to detach from its own console.

`FreeConsole` takes no arguments. The helper starts without a console, so a failure to detach is
harmless. The helper ignores the result.

## harness-attach-console

`attach_console` in `tools/harness/src/windows.rs` passes a process ID to `AttachConsole` for
validation. If the process no longer exists or has no console, the call fails and the helper gets
the system error. It retries for ten seconds before giving up.

## harness-buffer-info

`info` in `tools/harness/src/windows.rs` reads the window, size, and cursor of a screen buffer.

`GetConsoleScreenBufferInfo` requires an open screen buffer handle and space for a
`CONSOLE_SCREEN_BUFFER_INFO`. The caller borrows the handle from a `File` for the call. It
initializes a local structure of the required type with `Default` and passes it through
`&raw mut`. A failed call returns the system error.

## harness-console-size

`set_console_size` in `tools/harness/src/windows.rs` sets a new console to the size requested by
the driver.

`SetConsoleWindowInfo` reads a `SMALL_RECT`. `SetConsoleScreenBufferSize` takes a `COORD` by
value. Both calls require an open screen buffer handle borrowed from a `File`. Each rectangle is
a local variable that lives through the call. If the console rejects a size, the failed call
returns the system error without changing the size.

## harness-read-output

`read_window` in `tools/harness/src/windows.rs` reads the cells in a console window.

`ReadConsoleOutputW` writes the cells in a region to a buffer of the specified dimensions. It
also writes back the region it read.

- The buffer is a vector of `cols` times `rows` cells. Keep the buffer length consistent with the
  `cols` by `rows` size passed to the function so all writes fit.
- The region is the window rectangle read from the console just before the call. It measures
  `cols` by `rows`. If the window changes in the meantime, the function clips the region to the
  buffer size.
- The function writes the region to a local variable through `&raw mut`. The caller borrows the
  handle from a `File`.

A failed call returns the system error.

## harness-char-union

`read_window` in `tools/harness/src/windows.rs` reads the `Char` union in `CHAR_INFO`.

Both integer fields occupy the same address, so either read is defined. `ReadConsoleOutputW`
fills `UnicodeChar`.

## harness-cursor-info

`read_window` in `tools/harness/src/windows.rs` calls `GetConsoleCursorInfo` to read the cursor
state.

The call requires an open screen buffer handle and space for a `CONSOLE_CURSOR_INFO`. The caller
borrows the handle from a `File` for the call and passes a local structure of the required type
through `&raw mut`. A failed call returns the system error.

## harness-write-input

`write_input` in `tools/harness/src/windows.rs` sends key records to a console.

`WriteConsoleInputW` reads `nLength` records from a vector of that length and reports how many it
wrote. Each record is fully initialized. Its union holds the `KeyEvent` selected by its event
type. The count is a local `u32` and the handle is borrowed from a `File`.

## harness-send-input

`send` in `tools/harness/src/windows.rs` presses keys in the Windows Terminal window.

`SendInput` reads `cInputs` structures of `cbSize` bytes each. The input slice has `cInputs`
elements and `cbSize` is the size of `INPUT`. Each element is a fully initialized keyboard input.
Its union contains the `ki` field selected by its type. If `SendInput` sends fewer inputs than
requested, `send` returns the system error.

## harness-find-window

`press_in_window` in `tools/harness/src/windows.rs` finds the Windows Terminal window.

`FindWindowW` reads a NUL-terminated UTF-16 class name and an optional window name. The class
name is a vector ending in 0 that lives through the call. A null window name matches any window.
The driver reports a failure if `FindWindowW` returns a null handle because it found no window.

## harness-foreground

`press_in_window` in `tools/harness/src/windows.rs` checks and sets the foreground window.

`GetForegroundWindow` takes no arguments. `SetForegroundWindow` takes the handle just returned by
`FindWindowW`. If the window has since closed, the call fails without changing anything. The
driver detects that the window isn't in front and reports it.
