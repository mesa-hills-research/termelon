<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/mesa-hills-research/termelon/main/assets/readme-header-dark.svg">
    <img src="https://raw.githubusercontent.com/mesa-hills-research/termelon/main/assets/readme-header-light.svg" alt="Termelon" width="400">
  </picture>
</h1>

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="https://raw.githubusercontent.com/mesa-hills-research/termelon/main/docs/images/agent-demo-still.svg">
  <img src="https://raw.githubusercontent.com/mesa-hills-research/termelon/main/docs/images/agent-demo.svg" alt="Termelon draws a coding agent's screen below its mascot. A face winks over a slice of melon. The user sends a request and the reply streams in. Three tools run and a diff shows the edit made by one of them.">
</picture>

`cargo run --example agent_demo` plays this demo from a checkout.

Termelon is a pure Rust library for building full-screen terminal interfaces.

A program might count two cells for a family emoji that takes up six on screen, or send true colour
to a terminal that can display only 256 colours. In one round trip Termelon detects what the
terminal supports. It measures text the way the terminal does and falls back to supported output
when a feature is missing.

- terminal setup and raw mode
- input handling for the kitty keyboard protocol, Windows key records, SGR mouse, bracketed paste,
  and focus events
- a buffer of 16-byte cells with support for grapheme clusters, wide characters, true colour,
  underline styles, and hyperlinks
- a dedicated writer thread that sends the changes since the last frame in one synchronized update
  so drawing never waits for a slow terminal
- text, basic layout, widgets, and a feed view that keeps your place in long, live lists
- an emulated terminal for golden tests of what appears on screen

Termelon has no C dependencies. It uses unsafe code only for operating system calls that require it.
[Why this is safe](https://github.com/mesa-hills-research/termelon/blob/main/docs/why-this-is-safe.md)
explains each call.

## Add it

```sh
cargo add termelon
```

To test a program against an emulated terminal, enable `testing` on the dev-dependency:

```sh
cargo add --dev termelon --features testing
```

## Example

```rust
use std::time::Duration;

use termelon::widgets::{Block, Paragraph};
use termelon::{Drawn, Event, KeyCode, KeyEventKind, Options, Terminal};

fn main() -> Result<(), termelon::Error> {
    let mut terminal = Terminal::open(Options::default())?;
    let mut events = terminal.events();
    let mut presses = 0;
    loop {
        let drawn = terminal.draw(|frame| {
            let text = format!("Space pressed {presses} times. Press q to quit.");
            let block = Block::bordered().title(" Termelon ");
            frame.render_widget(Paragraph::new(text).block(block), frame.area());
        })?;
        // Retry soon if the writer is still sending the previous frame.
        let wait = if matches!(drawn, Drawn::Held) {
            Duration::from_millis(10)
        } else {
            Duration::from_secs(60)
        };
        match events.next_timeout(wait)? {
            Some(Event::Key(key)) if key.kind != KeyEventKind::Release => match key.code {
                KeyCode::Char('q') => break,
                KeyCode::Char(' ') => presses += 1,
                _ => {}
            },
            _ => {}
        }
    }
    terminal.close()
}
```

[`examples/todo.rs`](https://github.com/mesa-hills-research/termelon/blob/main/crates/termelon/examples/todo.rs)
is a larger program. Run it from a checkout with `cargo run --example todo`.

## Against ratatui and crossterm

The benchmark replayed frames from a terminal coding agent through Termelon's output layer and
through ratatui 0.30 with crossterm 0.29.

| Workload | Measure | Termelon | ratatui + crossterm |
|---|---|---|---|
| Idle, 200×60 (only a spinner, a shimmer, and a timer change) | Diff and encode time | 5.3 µs | 79.7 µs |
| | Bytes per frame | 158.5 | 220.1 |
| | Allocations per frame | 0 | 2.1 |
| Streaming, 120×40 (one new word per frame in a reply) | Diff and encode time | 2.6 µs | 32.4 µs |
| | Bytes per frame | 632.0 | 1,361.6 |
| | Allocations per frame | 0 | 3.3 |
| Full redraw, 300×100 (after a resize) | Diff and encode time | 177.9 µs | 554.3 µs |
| | Bytes per frame | 6,579.0 | 35,889.3 |
| | Allocations per frame | 0 | 26.3 |

The table shows median time and mean bytes and allocations per frame. Each stack replayed 99 idle
frames, 299 streaming frames, and 6 full redraws. The stacks took turns over 10 rounds on one core
of a Ryzen 7 9800X3D. The benchmark (`tools/bench`) ran in release mode with rustc 1.97.1. The
recordings are kept outside the repository.

The timings exclude filling the buffer and handing the frame to the writer thread. In the same run,
Termelon took 1.3 to 1.5 times as long as ratatui to fill the buffer.

The recorded screens paint a background on every cell. A full redraw takes very few bytes when the
terminal erases with the current background. Neither tmux nor GNU screen does, so Termelon writes
about 96% as many bytes as ratatui for a recorded full redraw on those terminals. See
[RESULTS.md](https://github.com/mesa-hills-research/termelon/blob/main/tools/bench/RESULTS.md) for
the full results, hardware, and command.

## Platforms and Rust version

Termelon is tested on Linux, macOS, and Windows (conhost and Windows Terminal). The tests also
run on Rust 1.89, the minimum supported version. For FreeBSD only the build is checked.

The [terminal tests](https://github.com/mesa-hills-research/termelon/blob/main/docs/real-terminals.md)
compare screens from real terminals with the emulator's output.

## Docs

- [How it works](https://github.com/mesa-hills-research/termelon/blob/main/docs/how-it-works.md)
- [Capability detection and fallbacks](https://github.com/mesa-hills-research/termelon/blob/main/docs/capabilities.md)
- [Feeds that keep the reader's place in long, live lists](https://github.com/mesa-hills-research/termelon/blob/main/docs/feed.md)
- [Testing with the test terminal and golden files](https://github.com/mesa-hills-research/termelon/blob/main/docs/testing.md)
- [Porting from ratatui and crossterm](https://github.com/mesa-hills-research/termelon/blob/main/docs/porting-from-ratatui.md)
- [Internals and private interfaces between components](https://github.com/mesa-hills-research/termelon/blob/main/docs/internals.md)
- [Changelog](https://github.com/mesa-hills-research/termelon/blob/main/CHANGELOG.md)

The test terminal uses the `termelon-vt` emulator. This separate crate has no dependency on
`termelon`.

## License

MIT or Apache-2.0, at your option.
