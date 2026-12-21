# Contributing

Thank you for your help. Read this page before you start work. It tells you how this project
works, and it can prevent work that we cannot accept.

## Talk first

Open an issue before you write code. Tell us what you want to change and why. We add one feature
or one statement provider at a time, and we agree on it before the work starts. We do not accept
abstractions or layers "for later", or dependencies that the change does not need.

## Rules of the project

- **Keyboard first.** All flows must be fast without a mouse. Each key is in the tables in
  `crates/desktop/src/ui/keys.rs`. These tables also make the hint bar and the `?` list.
- **The core decides.** All rules about the data are in `crates/core`. The desktop app and the
  command line tool only read input and show output.
- **Money is exact.** `Inr` holds paise as `i64`. Do not use floating point numbers for money.
- **Migrations are append-only.** Add a schema change to the end of `MIGRATIONS` in
  `crates/core/src/store.rs`. Do not change a migration after a release.
- **No tests.** The project does not use test code. Do not add tests. To check your work, build
  the app, run `cargo clippy`, and look at the screens (see below).
- **The look.** Peacock teal shows focus, the caret and the primary button only. Do not add
  gradients, glows, coloured stripes or decorative text. Check each changed screen in light and
  dark.
- **The command line and the skill.** When you change a command, also change
  `.claude/skills/newo/SKILL.md`.

[CLAUDE.md](CLAUDE.md) gives the full layout of the code.

## Build and check

You need Rust and Poppler (`brew install poppler`).

```sh
cargo clippy --workspace -- -D warnings
NEWO_DB=:memory: cargo run -p newo-desktop -- --scene sample
```

To make a picture of a screen without a window, use a script of keys:

```sh
cargo build -p newo-desktop
echo '[{"type":"key","name":"2"}]' > /tmp/keys.json
NEWO_DB=:memory: ./target/debug/newo-desktop --scene sample --script /tmp/keys.json --at 1.0 --snap out.png --theme dark
```

**Caution:** Always set `NEWO_DB=:memory:`, or use `--db` with a test file. If you do not, newo
uses your real data.

## Add a statement provider

A provider is a company that sends statements, for example CAMS, KFintech or NSDL.

1. Open an issue with the template "Read a new statement". Tell us the provider and the layout of
   its statement.
2. Add one file for the format, for example `crates/core/src/cams.rs`. Use `cdsl.rs` as the model.
   The file gives a `recognise` function and a `read` function.
3. Add a `Provider` in `crates/core/src/statement.rs`, and add it to `PROVIDERS`.
4. The totals that you read must agree with the totals in the statement. If they do not agree,
   refuse the import.

**Caution:** Statements contain a PAN, an address and holdings. Do not commit a real statement, a
part of a real statement, or values from one. Do not attach one to an issue or a pull request.

## Commits

Write a short title, then one or two sentences that tell why. One change for each commit.
