# termelon-vt

`termelon-vt` is a terminal emulator for testing the output of terminal programs in Rust.

Feed it the bytes your program writes to see what would appear on screen. The emulator answers queries
and encodes keystrokes according to the terminal profile you choose. It returns an error on any
sequence it doesn't recognize so tests fail on unsupported output. Its only dependencies are
`unicode-width` and `unicode-segmentation`.

```sh
cargo add --dev termelon-vt
```

```rust
use termelon_vt::{Emulator, Event, Profile};

let mut term = Emulator::with_profile(Profile::kitty(), 40, 10);
term.feed(b"\x1b[?25l\x1b[3;1H\x1b[38;2;216;222;233mready\x1b[0m\x1b[?25h").unwrap();
assert_eq!(term.row_text(2).as_deref(), Some("ready"));

assert!(!term.events().iter().any(|e| matches!(e, Event::Drawn { cursor_visible: true, .. })));

// Expect kitty's keyboard flags and primary device attributes.
term.feed(b"\x1b[?u\x1b[c").unwrap();
assert_eq!(term.take_output(), b"\x1b[?0u\x1b[?62;c");
```

The [documentation](https://docs.rs/termelon-vt) describes what the emulator models and how the
styled-text format makes screens readable in a diff. It covers the profiles for xterm, kitty, Konsole,
Windows Terminal, tmux, and the Linux console.

The [Termelon](https://github.com/mesa-hills-research/termelon) terminal UI library uses this emulator
for its test terminal and its own tests.

## License

MIT or Apache-2.0, at your option.
