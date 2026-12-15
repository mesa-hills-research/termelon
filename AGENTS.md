# Notes for coding agents

Termelon is a terminal UI framework written in pure Rust. See `README.md` for an overview and `docs/`
for how it works.

- Explain each new dependency in a `Cargo.toml` comment. The build must not require a C or C++
  toolchain or system headers.
- Use `unsafe` only in `crates/termelon/src/sys/macos.rs`, `crates/termelon/src/sys/windows/console.rs`,
  and the harness's Windows driver. Limit each block to one unsafe operation. Give it a
  `// SAFETY: [id]` comment and a matching entry in `docs/why-this-is-safe.md`. The inventory test
  checks the file paths, comments, and entries.
- Each lint in the workspace `Cargo.toml` is deliberate and has a reason. Fix the code rather than
  disabling the lint. If an exception is appropriate, use `#[expect(lint, reason = "...")]` at the
  narrowest possible scope.
- Only the writer thread writes to the terminal. The library never prints, never panics on input or
  system errors, and never ends the process.
- Test each change in behaviour. Check output changes against the `termelon-vt` emulator. It fails on
  any sequence it doesn't recognize.
- Keep `termelon-vt` independent of `termelon` so it can check the library's output.
- Use made-up paths and names in tests, fixtures, examples, and docs. Don't use names or paths from
  real machines or people.
- Describe the behaviour in a plain sentence in the commit subject. Commit messages are public, so
  explain what changed and why for any user of the project.
- Use the fewest plain words that keep the meaning in docs, comments, and error messages. Join clauses
  with a period or a comma, not a colon or a semicolon. Write error messages as lowercase phrases so
  callers can use them in sentences of their own.
