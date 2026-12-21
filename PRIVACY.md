# Privacy

newo keeps your data on your computer. It does not send data to a server.

## What newo does not do

- newo does not connect to the internet. The code has no network calls.
- newo does not collect analytics, crash reports or usage data.
- newo does not connect to your bank, your broker or a data aggregator.

## Where newo keeps your data

| Data | Location |
| --- | --- |
| Members, accounts, balances, policies and settings | One SQLite file: `~/Library/Application Support/newo/newo.db` |
| Imported statements (PDF files) | `documents/<year>/<provider>/`, near the database |
| Backups | `backups/`, near the database |
| Statement passwords | The macOS keychain, below the service name `newo` |
| A second copy of backups and statements | The folder that you select in Settings, if you select one |
| Exports | A new folder in `~/Downloads`, or the folder that you give to `newo export` |

To use a different database file, set `NEWO_DB`.

## Statements

Statements such as the CDSL e-CAS contain your PAN, your address and your holdings. newo reads a
statement on your computer with Poppler's `pdftotext`. It keeps a copy of the PDF near the database.
When you cancel an import, newo moves its copy of the PDF to the Trash.

## Backups

**Caution:** Backups are not encrypted. A person who can open the backup folder can read your data.
If you select a folder that syncs, such as iCloud Drive, the sync service keeps a copy of your
backups and statements. Statement passwords stay in the keychain. They are not in the backups.

## Remove your data

Uninstalling newo does not remove your data. To remove it, delete the folder
`~/Library/Application Support/newo`, the second backup folder if you selected one, and the
keychain items with the service name `newo` (use Keychain Access).
