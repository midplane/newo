<img src="assets/icon.svg" width="64" height="64" alt="">

# newo

newo is a net worth tracker for a household in India. It records what the family owns and what it
owes, for each account, over time. It then shows one number: the value of the household today.

Website: [newo.money](https://newo.money) · Contact: [hello@newo.money](mailto:hello@newo.money)

newo is a desktop app for macOS and a command line tool. The two use the same database on your
computer. Your data does not go to a server. [PRIVACY.md](PRIVACY.md) tells where newo keeps
each item.

<picture><source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/home-dark.png"><img src="assets/screenshots/home-light.png" alt="The accounts of a household, with the net worth at the top"></picture>

## What newo does

- Keeps the accounts of all members of the household: bank accounts, fixed deposits, PPF, EPF,
  NPS, mutual funds, shares, gold, property, loans and cards.
- Records a balance for each account on a date. It keeps all balances as a ledger, so you can
  cancel all changes and see all corrections.
- Adds up the household by asset class, by liquidity, by person and by account type.
- Shows net worth over time.
- Reads statements, for example the CDSL e-CAS, and keeps the PDF files. An import must agree with
  the totals of the statement, or newo refuses it.
- Keeps health, term life and motor insurance policies, and tells you when a policy is due for
  renewal. Policies do not count in net worth.
- Makes a backup each day, and can copy the backups to a second folder.
- Exports all data as CSV files. Your data is never locked in.

newo is fast to use with the keyboard. In the app, push `?` to see all keys. To look around a
made-up household before you add your own, push `o`.

<table>
<tr>
<td width="33%"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/class-dark.png"><img src="assets/screenshots/class-light.png" alt="The assets of the household by asset class"></picture></td>
<td width="33%"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/trend-dark.png"><img src="assets/screenshots/trend-light.png" alt="Net worth over 18 months"></picture></td>
<td width="33%"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/cover-dark.png"><img src="assets/screenshots/cover-light.png" alt="Health, term life and motor policies, and the cover of each person"></picture></td>
</tr>
<tr>
<td>The assets by asset class</td>
<td>Net worth over time</td>
<td>Insurance cover</td>
</tr>
</table>

The screenshots show a sample household. The names and amounts are not real.

## Light on your Mac

newo is a native app. It is written in Rust on [Rune](https://github.com/anomalyco/rune) and draws
with Metal. It does not contain a browser engine.

| Measure | newo 0.2.0 |
| --- | --- |
| Download (the app and the `newo` command) | 25 MB |
| The app on disk | 54 MB. The Electron apps on the same Mac use 591 to 872 MB. |
| From launch to window | 120 ms |
| Memory with the window open | 28 to 51 MB |
| CPU when idle | 0.0% |
| The `newo` command | 4 MB on disk. `newo summary` takes 10 ms and 9 MB of memory. |

These values are from an Apple M4 with 16 GB of memory and macOS 27. The household has 15
accounts, 280 balances and 5 policies. The launch time is the median of five launches, after the
first launch. Memory is the footprint that Activity Monitor shows.

## Who should use newo

- A household in India that wants to know its net worth and how it changes.
- A person who updates the balances one time each month or each quarter, and who now uses a
  spreadsheet for this.
- A person who wants the data on their own computer, not in a cloud service.

## Who should not use newo

- A person who wants to track expenses or make a budget. newo records balances, not transactions.
- A person who wants to know the gain on investments. newo records the value of an account, not
  the money that went into it.
- A person who wants live prices or automatic bank sync.
- A person who does not use a Mac. The desktop app is for macOS only.

## Install

newo needs a Mac with Apple silicon and macOS 13 or later. Install it with
[Homebrew](https://brew.sh):

```sh
brew install --cask midplane/tap/newo
```

This installs the app in Applications, the `newo` command, and Poppler, which newo uses to read
statements.

The app does not have an Apple signature. Thus macOS stops it the first time that you open it:

1. Open newo. macOS shows a warning. Click **Done**.
2. Open **System Settings** > **Privacy & Security**.
3. Find the message about newo and click **Open Anyway**.

Do the same steps if macOS stops the `newo` command.

To update newo, run `brew upgrade --cask newo`. Quit the app before you update it. The app and the
command use one database. If a newer version changes the database, an older version does not open
it.

The data is in `~/Library/Application Support/newo/newo.db`. To use a different file, set
`NEWO_DB`. When you uninstall newo, Homebrew does not remove your data.

### Install from the source

You need [Rust](https://rustup.rs) and Poppler (`brew install poppler`).

```sh
git clone https://github.com/midplane/newo.git
cd newo
./install.sh
```

After you get new changes, run `./install.sh` again.

## Develop

The repository is a Cargo workspace with three crates:

| Crate | Function |
| --- | --- |
| `crates/core` (`newo-core`) | The runtime. All rules about the data are here. |
| `crates/desktop` (`newo-desktop`) | The desktop app, on [Rune](https://github.com/anomalyco/rune). |
| `crates/cli` (`newo-cli`) | The command line tool. Add `--json` to a command to get output for programs. |

The app and the command line tool only read input and show output. The core decides what is
valid.

Run the app with sample data. newo saves nothing:

```sh
NEWO_DB=:memory: cargo run -p newo-desktop -- --scene sample
```

Make a picture of a screen without a window:

```sh
cargo build -p newo-desktop
NEWO_DB=:memory: ./target/debug/newo-desktop --scene sample --snap out.png --settle
```

Use the command line tool on a test file:

```sh
cargo run -p newo-cli -- --db /tmp/scratch.db summary
```

Before you commit, run `cargo clippy`. Use `NEWO_DB=:memory:` or a test file for all checks.
This prevents changes to your real data.

To make a release:

1. Increase the version in `Cargo.toml`.
2. Add a section for the version to [CHANGELOG.md](CHANGELOG.md).
3. Commit and push to `main`.
4. Run `./release.sh`.

The script pushes a version tag. GitHub Actions then builds the app and the command, publishes the
release, and updates `Casks/newo.rb` in
[midplane/homebrew-tap](https://github.com/midplane/homebrew-tap).

Before you start work, read [CONTRIBUTING.md](CONTRIBUTING.md). [CLAUDE.md](CLAUDE.md) gives the
layout of the code. AI agents use [the newo skill](.claude/skills/newo/SKILL.md) to operate the
command line tool.

## Security

Report security problems privately. See [SECURITY.md](SECURITY.md).

## License

newo is available with the [MIT License](LICENSE). Copyright (c) 2026 Nikhil Bafna.

## Credits

The interface uses the [Hind](https://github.com/itfoundry/hind) typeface by Indian Type Foundry,
with the SIL Open Font License (`crates/desktop/assets/fonts/OFL.txt`).
