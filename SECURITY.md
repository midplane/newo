# Security

newo keeps the financial records of a household. Please report security problems privately.

## Report a problem

Use [GitHub private vulnerability reporting](https://github.com/midplane/newo/security/advisories/new),
or send an email to [security@newo.money](mailto:security@newo.money). Do not open a public issue
for a security problem.

Give:

- The version of newo (`brew info --cask newo`, or the version in `Cargo.toml`).
- The steps that show the problem.
- What an attacker can do with it.

Do not attach real statements or real data. Use made-up values.

You get a reply in 7 days.

## Scope

These are in scope:

- Data that newo writes to a location that other users or apps can read without reason.
- A statement PDF that makes newo run code or write files outside its folders.
- Statement passwords that go outside the macOS keychain.

These are not in scope:

- Backups that are not encrypted. This is a known limit; see [PRIVACY.md](PRIVACY.md).
- The app has no Apple signature. This is a known limit; see the [README](README.md#install).
