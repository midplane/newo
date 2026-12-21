# newo

A household net worth tracker for India: what we own and owe, per account, over time. Not an
expense tracker. Native desktop app in Rust on [Rune](https://github.com/anomalyco/rune).

## How we build

- **Slow bake.** One feature or one data provider per step, agreed before it is built. No
  speculative abstractions, no "for later" layers, no dependency that the current step doesn't need.
- **Keyboard first.** Every flow must be fast without the mouse: single-key shortcuts while
  browsing, `Enter` saves, `Esc` cancels. The hint bar shows the current screen's main keys and
  `?` lists every key; both come from the tables in `ui/keys.rs` that also
  run the keys, so a new key goes there.
- **No tests.** Don't write test code. Check work by building, running `cargo clippy`, and
  driving the app headlessly (below) and looking at the result.
- **Money is exact.** `Inr` holds paise as `i64`; display uses lakh/crore grouping (₹1,23,45,678).
  Balances are entered as positive numbers; an account's kind (asset/liability) sets the sign.

## Layout

A Cargo workspace. `newo-core` is the runtime: every rule about the data lives there. The desktop
app and the CLI are interfaces over it (a web app could be another); they parse input and show
output, and never decide what is valid.

- `crates/core` (`newo-core`) — the runtime. `Newo` is its API; `Error` carries the offending
  field so any interface can point at it.
  - `money.rs` — `Inr`: parsing what people type, Indian formatting. `units.rs` — units of a security.
  - `account_type.rs` — account types: one table (`TYPES`) with a row per type, and the details
    each takes (with validation).
  - `household.rs` — members, accounts, dated balances, net worth. No IO.
  - `ledger.rs` — balances are never overwritten or erased: an action adds entries or voids them,
    and undoing it marks it undone. The latest entry standing on a day is that day's balance.
  - `store.rs` — SQLite (`rusqlite`, bundled). Read balances from the `balance` view; write them
    only through an action. Schema changes are appended to `MIGRATIONS`,
    never edited once shipped.
  - `statement.rs` — providers (who sends statements, how to get one, what opens it) and reading
    a PDF's words and positions through Poppler's `pdftotext`, the only place that knows about it.
    One file per provider's format: `cdsl.rs` (CDSL e-CAS). What is read must match the
    statement's own totals, or the import is refused.
  - `contents.rs` — what an imported statement held beside the one before it, from the positions
    kept at import (with the account each went to, so later link changes don't rewrite the past).
  - `policy.rs` — insurance policies (health, term life, motor): who each covers, when it renews, and each
    person's cover. They protect; they never count toward net worth.
  - `settings.rs` — how the app behaves on this computer; restoring a backup leaves them alone.
  - `backup.rs` — daily copies beside the database and in a second folder, what is kept, restoring.
  - `export.rs` — everything as CSV files, so the data is never locked in.
  - `keychain.rs` — statement passwords in the macOS keychain, via `/usr/bin/security`.
- `crates/desktop` (`newo-desktop`) — the Rune app. Reloads when another process writes the database.
  - `ui.rs` — the frame: `State`, the `Mode` on show, `refresh`, `z` (undo), and drawing around a screen.
  - `ui/keys.rs` — every key of every screen with the code it runs; also the hint bar and `?`.
  - `ui/search.rs` — `⌘K` over any screen. A key gets into it with `.named(..)` in `keys.rs`.
  - `ui/list.rs` — `List` (rows and the highlighted one), `list_row`, and `confirm` (press twice).
  - `ui/form.rs` — the one open form: its fields, saving it, and the form widgets.
  - One file per screen, with its state, what its keys do and how it looks: `accounts`, `history`,
    `trend`, `allocation` (the summary tabs), `cover`, `members`, `import` (statements and review), `statement`, `settings`, `backups` (the
    watcher thread in `ui.rs` makes them). `chart.rs` is shared by two of them.
  - `ui/privacy.rs` — hiding amounts: use its `text`, never `rune::text`.
  - `brand.rs` — the look (theme, fonts, icon, small mark); `sample.rs` — the made-up household (`o`, and the `sample` scene).
  - `assets/fonts` — Hind (SIL OFL) and "Hind Figures", its digits made tabular by
    `make-figures.py`. `assets/icon.png` is rendered from the repo's `assets/icon.svg`, and so is `icon.icns` (128 px
    and up only: macOS puts smaller ones on a grey plate). The Mac app's name, id and icon are in
    `Cargo.toml`, for Rune's bundler.
- `crates/cli` (binary `newo`) — commands for people, scripts and agents; `--json` everywhere.
- `.claude/skills/newo/SKILL.md` — how agents use the CLI. Keep it in step with the CLI.
- `site/` — newo.money: one static page in the app's look, no build step and no tracking. Its
  screenshots are copies of `assets/screenshots`; the hero plays frames from `assets/hero.py`
  (`site/story.js` times them, so keep the two in step).

## Running

```sh
./install.sh                                # the app in /Applications and the `newo` command, together
./release.sh                                # tags the version; .github/workflows/release.yml builds, releases, bumps the cask
cargo run -p newo-desktop                   # real data: <data dir>/newo/newo.db
NEWO_DB=:memory: cargo run -p newo-desktop -- --scene sample   # made-up household, nothing saved
NEWO_DB=:memory: ./target/debug/newo-desktop --scene sample --snap out.png --settle   # headless PNG
NEWO_DB=:memory: ./target/debug/newo-desktop --scene sample --script flow.json --at 1.0 --snap out.png
./target/debug/newo --db /tmp/scratch.db summary   # CLI against a throwaway file
```

Always set `NEWO_DB=:memory:` (or `--db` a scratch file) for headless and CLI checks so they never
touch the real database. Imports keep files beside the database, so check them with a scratch file.

## Look

Peacock teal on neutral surfaces, Hind throughout, dark and light following the system. Teal
only marks focus, the caret and the primary button (and the mark's own tile); selection is a neutral fill; liabilities are
red. No gradients, glows, coloured stripes or decorative copy. Check both `--theme dark` and
`--theme light` when changing a screen.

## Rune

Pre-release. Every Rune crate is pinned to the same `dev` rev in `Cargo.toml`; bump deliberately
and all together. UI components come from `rune-kit` (`default-features = false`) on
`Kit::neutral`.
