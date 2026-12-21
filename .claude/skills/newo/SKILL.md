---
name: newo
description: Read and update the household's net worth data in newo — members, accounts (with type-specific details like IFSC or UAN), dated balances, imported statements such as the CDSL e-CAS, and insurance policies (health, term life, motor) — through the `newo` CLI. Use when asked about net worth, an account's balance or history, insurance cover or renewals, to add/edit accounts, members, balances or policies, to import a statement, or to update balances from Fold.
---

# newo: household accounts and balances

newo tracks what an Indian household owns and owes, account by account, over time. The data is
one SQLite file; the `newo` CLI is the way to read and change it. Never edit the database with
SQL directly: the CLI enforces the rules below.

## Running it

```sh
newo <command> --json            # installed: ./install.sh
cargo run -q -p newo-cli -- <command> --json   # from the repo without installing
```

- Always pass `--json` and read stdout. Success exits 0. Failure exits 1 and prints
  `{"error": {"message": "...", "field": "ifsc" | null}}`; the message says how to fix it.
- The database is `$NEWO_DB`, else the user's real one in the platform data directory. Use
  `--db /tmp/scratch.db` (or `NEWO_DB=:memory:`) to try things without touching real data.
- Discover before writing: `newo types --json` lists every account type and the detail keys it
  takes; `newo members list --json` lists who can own accounts.

## Rules that matter

- **Amounts are always positive.** Type `1,23,456.50`, `123456` or `₹ 1,23,456`; at most two
  decimals. Whether money is owed comes from the account's type (`credit_card`, `home_loan`, … are
  liabilities), never from a minus sign.
- **Balances are dated snapshots; the newest date is the one that counts.** Recording a balance
  with an older date adds history and does *not* change net worth — the response says
  `"is_current": false`. Recording the same date again replaces that day's balance (the old one stays in the ledger). Dates are
  `YYYY-MM-DD` and can't be in the future; `--as-of` defaults to today.
- **A balance is only what the account is worth.** newo doesn't track invested amounts (cost
  basis) or gains; for market-linked accounts record the market value.
- Every account keeps at least one balance; the last one can't be deleted.
- **Closing, not deleting.** Accounts are never deleted. `accounts close` takes a day (default
  today) on or after the latest balance: the account counts through that day and not after, and
  keeps its history. Closed accounts drop out of `summary` and `accounts list` (add `--closed`)
  and refuse balances dated after closing; `accounts reopen` undoes it. Every account has
  `"closed_on"` (`null` while open).
- Details are optional and checked per type (IFSC, UAN, PRAN, demat ID, card last 4 digits, dates).
  Only the last 4 digits of a card are ever stored. Never ask for or store passwords, PINs, CVVs
  or full card numbers. The one exception is a statement's password, which `import` keeps in the
  macOS keychain itself: pass it with `--password-file` and never print it.
- **Policies protect; they don't count.** Health, term life and motor policies never change net
  worth. A policy with a surrender value (endowment, ULIP, money-back) is an account instead,
  `other_asset` with its surrender value as the balance.
- An `<account>` argument is an id (`7`), a name when unique (`"PPF"`), or `Owner/Name`
  (`"Asha/PPF"`). A name shared by several accounts is refused with the options listed.

## Commands

| Command | Does |
| --- | --- |
| `summary` | Net worth, assets, liabilities, and every account with its latest balance |
| `summary --over-time` | Net worth on each day a balance was recorded, oldest first, with the change since the day before |
| `allocation` | Assets by asset class (equity, debt, hybrid, real estate, gold, cash, other), by liquidity (within a week, within a year, over a year), and each member's net worth, with shares and the accounts in each |
| `types` | Account types: `type`, `label`, `classification`, its usual `asset_class` and `liquidity`, `asset_class_choices` and `liquidity_choices` (empty when the type settles it), `details[{key,label,example}]` |
| `members list` / `members add <name>` | The household's members (people or an HUF) |
| `accounts list [--closed]` | Every open account (and closed ones with `--closed`) with latest balance and details. `due` is true when it is time for a new balance |
| `accounts list --due` | Only those: over a month old for banks, cards, funds, shares, EPF, NPS and loans, over a quarter for the rest. Start here when asked what needs updating |
| `accounts show <account>` | One account plus its full `balances` history |
| `accounts add --type T --owner M --name N --balance A [--as-of D] [--asset-class C] [--liquidity L] [--detail key=value]...` | New account with its opening balance |
| `accounts edit <account> [--type T] [--owner M] [--name N] [--asset-class C] [--liquidity L] [--detail key=value]...` | Change anything but balances; `--detail key=` clears a detail, `--asset-class default` goes back to the type's usual |
| `accounts close <account> [--as-of D]` / `accounts reopen <account>` | Close an account on a day, or reopen it |
| `balances list <account> [--all]` | Every dated balance, newest first. `--all` gives the ledger instead: `{account, entries}`, each entry a balance with `standing` (`counts`, `replaced`, `deleted`, `undone`), `standing_since`, `recorded_at` (`null`: before newo kept track) and `provider` (`null`: typed in) |
| `balances record <account> <amount> [--as-of D]` | Add (or replace that day's) balance |
| `balances edit <account> --as-of D [--amount A] [--to D2]` | Correct the balance on D, or move it to D2; what isn't given stays. Returns `{edited, is_current, account}` |
| `balances delete <account> --as-of D` | Remove one dated balance |
| `undo` | The last change to any balance that can be undone: `{last: {id, did, description, at}}`, or `null` |
| `undo <id>` | Undo it: what it replaced or deleted counts again. Refused if something changed since. Returns `{undone, pdf_left_behind}` |
| `import` | The statements newo reads, how to get each, and what opens it |
| `import <file> [--password-file F]` | Read a statement and show what importing it would record; writes nothing |
| `import <file> --apply [--password-file F]` | Record its balances and keep the file in the documents folder |
| `links` / `link <key> <account>` / `link <key> --skip` / `unlink <key>` | Where each demat account or holding on statements goes |
| `documents` | Imported statements, newest first, with where each file is kept |
| `undo-import <id>` | Undo an import (id from `documents`): its balances stop counting, any they replaced count again, and newo's PDF moves to the Trash. Returns `{removed, pdf_left_behind}` |
| `policies list [--ended]` | Policies held (and ended ones with `--ended`) and each member's health and life cover: `{policies: [...], cover: [{member, health, life}]}` |
| `policies add --kind K --name N --covers M[,M] --sum-insured A [--premium A] [--renews-on D] [--insurer I] [--number X] [--vehicle V] [--nominee P] [--employer]` | Add a policy. `K` is `health`, `term` or `motor`. Only health covers several members; motor needs `--vehicle`; `--employer` is for health cover through a job; `--nominee` is for term |
| `policies edit <id> [same flags]` | Change a policy; what isn't given stays, an empty value clears it. `--employer yes` or `no` |
| `policies renew <id>` | It was renewed, or the year's premium paid: `renews_on` moves a year on |
| `policies end <id>` / `policies reinstate <id>` | Mark a policy as no longer held (it is kept), or hold it again |
| `backups list` | Backups, newest first: `[{file, day, before_restore, net_worth, accounts, problem}]` |
| `backups restore <file>` | Replace everything with that backup; the data as it was is kept as a backup too. Returns `{restored, net_worth, saved_before, missing_pdfs}` |
| `backups folder [<folder>] [--off]` | Show, choose or stop the second folder that backups and statement PDFs are copied to |
| `export [<folder>]` | Write `members.csv`, `accounts.csv`, `balances.csv`, `net_worth.csv` and `policies.csv` into a new folder `newo export YYYY-MM-DD` inside `<folder>` (default: the current folder). Amounts are rupees with two decimals, always positive, beside `kind`. Returns `{folder, files}` |

Every command that changes something also updates that day's backup, in `backups` beside the
database and in the second folder if there is one. If that fails the change still stands, and a
`warning:` on stderr says why; pass it on to the user.

## JSON shapes

```json
{
  "id": 1,
  "name": "HDFC Savings",
  "owner": { "id": 1, "name": "Asha" },
  "type": "savings",
  "type_label": "Savings account",
  "classification": "asset",
  "asset_class": "cash",
  "liquidity": "week",
  "closed_on": null,
  "balance": {
    "as_of": "2026-12-17", "amount": "412350.00", "display": "₹4,12,350"
  },
  "details": { "bank": "HDFC Bank", "ifsc": "HDFC0001234" }
}
```

`amount` is an exact decimal string in rupees; do arithmetic on it, show `display` to people.
An account's `amount` is always positive, as entered — a credit card owing ₹38,420 is
`"38420.00"` with `"classification": "liability"`. `summary` returns
`{net_worth, assets, liabilities, accounts: [account]}`, each money value as `{amount, display}`;
only `net_worth` can be negative. `summary --over-time`
returns `[{as_of, net_worth, assets, liabilities, change}]`, oldest
first; on each day an account counts with its latest balance on or before it, from its first
balance through the day it closed. `change` is `null` on the first day. The last entry's `net_worth` is
always today's.

`allocation` returns `{assets, net_worth, classes: [{class, label, amount, share_percent,
accounts: [{account, id, amount}]}], liquidity: [{within, label, amount, share_percent,
accounts}], members: [{member, net_worth, assets, liabilities,
share_percent, accounts}]}`, largest first. A class's share is of total assets; a member's is of
household net worth (it can pass 100% when another member's is negative). Liabilities belong to
no class. The class comes from the account type; mutual funds (default equity) and NPS (default
hybrid) take `--asset-class equity`, `debt` or `hybrid` to say what they mostly hold.
`liquidity` is how soon an asset could be money in the bank, soonest first: `week`, `year` or
`longer`. It comes from the type too. Shares in a private company belong in `employee_stock`
(`year`), not `stocks` (`week`). An `other_asset` counts as `longer` unless given
`--liquidity week` or `year`. An account's own `asset_class` and `liquidity` are what count for it
(`null` for liabilities).

A policy is `{id, kind, name, insurer, number, covers: [member], vehicle, sum_insured, premium,
renews_on, renewal, days, employer, nominee, ended_on}`. `sum_insured` is the most it pays: sum
insured for health, cover for term, IDV for motor. `premium` is a year's. `renews_on` is when it
runs out unless renewed, or for term the next premium; `null` when nothing falls due. `renewal`
is `overdue` (by `days`), `soon` (within 30 days, in `days`), `later`, or `ended`. In `cover`, a
floater's whole sum insured counts for each member on it.

`import <file>` returns `{provider: {key, name}, holder, as_of, accounts: [{name, id, key, total,
holdings: [{isin, name, units, value, caution, key, linked_by, to}]}], entries: [{account: {id,
account}, balance, holdings, previous, problem}], unlinked, already_imported, ready, blocker}`.
`to` is `{id, account}`, `"skip"`, or `null` (not linked). `caution` is the statement's warning
about a value, such as one taken at face value. With `--apply` it adds `imported` (a document:
`{id, provider, holder, statement_date, file, original_name, imported_on, balances,
total}`, the total being what those balances add up to) and
`password_remembered`. `documents` returns a list of documents.

## Statements

A statement (only the CDSL e-CAS so far) lists every demat account under a PAN and what each
holds on the statement's day. Each holding's value goes to a newo account through a link:
`demat:<id>` sends a whole demat account, `demat:<id>/<ISIN>` one holding (it wins over the
account's), and `--skip` leaves either out. Holdings to one account add up to its balance on the
statement's day, recorded like any balance: it replaces one on that day. An import is refused while any holding is unlinked, when a balance breaks an
account's rules, or when that statement was imported before. What is read is checked against
the statement's own totals; a statement that doesn't add up is refused whole.

The file is copied to `documents/<year>/<provider>/` next to the database. A locked statement is
opened with `--password-file` (`-` reads stdin) the first time; after an import its password is
in the keychain, and later statements for that holder open without it. Reading needs Poppler's
`pdftotext` (`brew install poppler`).

## Updating from Fold

Fold (fold.money) tracks bank accounts, cards, NPS and investments from live feeds. newo doesn't
talk to it: when its MCP tools (`mcp__fold__*`) are available, read balances there and record them
here through the CLI. If they aren't, ask the user to connect Fold; never ask for its login.

1. **Read from both.** `accounts list --json` here; in Fold, only its read tools (`list_*`,
   `get_*`). Never create, change or delete anything in Fold.

   | newo account | Fold tool | Amount |
   | --- | --- | --- |
   | Savings, current | `list_bank_accounts` | `balance` |
   | Credit card | `list_credit_cards` | `outstanding` (what is owed, so positive here too) |
   | NPS | `get_nps` | the account's `total_value` |
   | EPF, PPF | `get_epf`, `get_ppf` | `total_balance`, `current_balance` |
   | Fixed deposit | `list_fixed_deposits` | `principal_amount`; it leaves out interest so far, so say so |
   | Mutual funds | `list_mf_holdings` | the sum of `current_value` over that account's funds |

2. **Match** banks and cards by institution and last 4 digits, and by holder: Fold is one
   person's. Never guess a match. A card with new digits may be a reissue; ask, then rename it
   and set `card_last4`.
3. **Leave out** what isn't connected (`"connected": false`, where 0 means unknown), accounts that are
   closed or pending, null balances, and add-on cards (their dues are on the parent card).
   Leave demat accounts to the e-CAS import: Fold lacks SGBs and G-secs, values some unlisted
   shares at 0, and its stocks total doesn't match its own holdings.
4. **Date** them all today, so one update is one point on the net worth chart. If Fold last
   refreshed an account more than 3 days ago (`last_refreshed_at`, `last_synced_at`,
   `last_fetched_at`), use that day in India instead, and say so. Mutual funds carry no date.
   Round to 2 decimals.
5. **Show the user** newo's balance, Fold's and the difference for each account, and what Fold
   doesn't cover. Point out large jumps, and any day that already has a different balance, since
   recording replaces it. Record with `balances record` only once they agree.

## Typical jobs

- **Import a statement:** `import <file> --json` (with `--password-file` the first time). If
  `unlinked` > 0, show the user the demat accounts and holdings with their keys and ask where each
  goes; link a demat account to the account that holds most of it, then the exceptions by
  holding, and `--skip` what newo tracks another way (ESOP shares valued at face value, say).
  Preview again, show the user `entries`, and `--apply` only once they agree.

- **Monthly update from statements:** `summary --json` to see what exists, then
  `balances record <account> <amount> --as-of <statement date>` for each. If a
  response has `"is_current": false`, tell the user a newer balance already exists.
- **Add an account the user describes:** check `types --json` for the right type and its detail
  keys, `members list --json` for the owner (add the member first if missing, after confirming
  the name with the user), then `accounts add`.
- **A fund is in the wrong asset class:** `accounts edit <account> --asset-class debt`
  (or `equity`, `hybrid`; `default` returns it to the type's usual).
- **How net worth has moved:** `summary --over-time --json`; compare `net_worth` between two
  `as_of` days, or read `change` for the step from the previous recorded day.
- **Fix a wrong entry:** `balances list <account>`, then `balances edit <account> --as-of <day>`
  with the corrected `--amount` or `--to` day. Moving onto a day that already has a
  balance is refused; edit that one instead.

- **Something was recorded, edited, deleted or imported by mistake:** `undo --json` shows the last
  change; if it is the one, confirm with the user and `undo <id>`. Repeat to go further back.
- **A statement was imported with the wrong links:** fix the links, `undo-import <id>`, then import
  the file again. Balances the import had replaced count again; one edited since stays. Refused when
  it would leave an account with no balance.
- **Insurance:** `policies list --json`, and tell the user about any `overdue` or `soon`. When a
  policy is renewed for a year, `policies renew <id>`; otherwise `policies edit <id> --renews-on
  <new day>` (and `--premium` if it changed).
  A policy that lapsed or was sold with its vehicle: `policies end <id>`.
- **An account was closed, or added by mistake:** `accounts close <account> --as-of <day>`
  (confirm the day with the user); `accounts reopen` if it was closed in error.

Balance changes can be undone, but still confirm with the user before `balances delete`, `undo-import` and
`backups restore`, before choosing a `backups folder` (backups aren't encrypted), and before changing an
account's type when it would flip asset ↔ liability.
