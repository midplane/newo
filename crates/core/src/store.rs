//! The local SQLite file that holds the household's members, accounts and their ledger.

use std::fmt;
use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime};
use rusqlite::backup::Backup;
use rusqlite::{Connection, DatabaseName, ErrorCode, OpenFlags, OptionalExtension, Row, params};

use crate::account_type::AccountType;
use crate::contents::Kept;
use crate::household::{Account, AssetClass, Balance, Document, Holding, Liquidity, Member};
use crate::ledger::{Entry, Standing};
use crate::money::Inr;
use crate::policy::{Policy, PolicyInput, PolicyKind};
use crate::units::Units;

/// Each entry upgrades the schema by one version (`PRAGMA user_version`). Append only; never edit
/// a migration that has shipped. Migrations run with foreign keys off, so tables can be rebuilt.
const MIGRATIONS: &[&str] = &[
    "
    CREATE TABLE account (
        id    INTEGER PRIMARY KEY,
        name  TEXT NOT NULL CHECK (name <> ''),
        owner TEXT NOT NULL CHECK (owner <> ''),
        kind  TEXT NOT NULL CHECK (kind IN ('asset', 'liability')),
        UNIQUE (owner, name)
    );
    CREATE TABLE balance (
        account_id INTEGER NOT NULL REFERENCES account (id),
        as_of      TEXT    NOT NULL,  -- YYYY-MM-DD
        paise      INTEGER NOT NULL CHECK (paise >= 0),
        PRIMARY KEY (account_id, as_of)
    );
    ",
    // Owners become a list of members; an account gets a type (which decides asset or
    // liability) and type-specific details. Existing accounts become 'Other asset/liability'.
    "
    CREATE TABLE member (
        id   INTEGER PRIMARY KEY,
        name TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (name <> '')
    );
    INSERT OR IGNORE INTO member (name) SELECT DISTINCT owner FROM account ORDER BY owner;

    CREATE TABLE account_v2 (
        id        INTEGER PRIMARY KEY,
        name      TEXT    NOT NULL CHECK (name <> ''),
        member_id INTEGER NOT NULL REFERENCES member (id),
        type      TEXT    NOT NULL,
        UNIQUE (member_id, name)
    );
    INSERT INTO account_v2 (id, name, member_id, type)
        SELECT a.id, a.name, m.id,
               CASE a.kind WHEN 'liability' THEN 'other_liability' ELSE 'other_asset' END
          FROM account a JOIN member m ON m.name = a.owner COLLATE NOCASE;
    DROP TABLE account;
    ALTER TABLE account_v2 RENAME TO account;

    CREATE TABLE account_detail (
        account_id INTEGER NOT NULL REFERENCES account (id),
        field      TEXT    NOT NULL,
        value      TEXT    NOT NULL CHECK (value <> ''),
        PRIMARY KEY (account_id, field)
    );
    ",
    // Standard accounting terms: a loan given is a loan receivable; deposits have a maturity
    // date and loans a due date.
    "
    UPDATE account SET type = 'loan_receivable' WHERE type = 'money_lent';
    UPDATE account_detail SET field = 'maturity_date' WHERE field = 'matures_on';
    UPDATE account_detail SET field = 'due_date' WHERE field = 'due_on';
    ",
    // The invested amount (cost basis) alongside a balance's market value, for market-linked
    // accounts. NULL: not known, or the type doesn't track it.
    "
    ALTER TABLE balance ADD COLUMN invested_paise INTEGER CHECK (invested_paise >= 0);
    ",
    // Closing an account: YYYY-MM-DD, or NULL while it is open.
    "
    ALTER TABLE account ADD COLUMN closed_on TEXT;
    ",
    // Statements imported from providers, kept as files next to the database; the balances
    // each one recorded; and which account each demat account or holding on a statement goes to.
    "
    CREATE TABLE document (
        id             INTEGER PRIMARY KEY,
        provider       TEXT NOT NULL,
        holder         TEXT NOT NULL,
        statement_date TEXT NOT NULL,         -- YYYY-MM-DD: the day its balances are from
        file           TEXT NOT NULL UNIQUE,  -- relative to the documents folder
        original_name  TEXT NOT NULL,
        imported_on    TEXT NOT NULL,
        UNIQUE (provider, holder, statement_date)
    );
    ALTER TABLE balance ADD COLUMN document_id INTEGER REFERENCES document (id);
    CREATE TABLE statement_link (
        key        TEXT PRIMARY KEY,                   -- demat:<id> or demat:<id>/<ISIN>
        account_id INTEGER REFERENCES account (id)     -- NULL: left out of imports
    );
    ",
    // Balances are what an account is worth, nothing more: invested amounts are no longer kept.
    "
    ALTER TABLE balance DROP COLUMN invested_paise;
    ",
    // Choices about newo itself, such as the second folder backups go to.
    "
    CREATE TABLE setting (
        key   TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
    ",
    // The ledger: balances are added and voided, never overwritten. An entry stands unless what
    // added it was undone, or something not undone voided it; the latest one standing on a day is
    // that day's balance, which is what the `balance` view gives. Documents belong to the action
    // that imported them, so the same statement can be there twice, once undone.
    "
    CREATE TABLE action (
        id        INTEGER PRIMARY KEY,
        kind      TEXT NOT NULL,  -- open, record, edit, delete, import; earlier: from before the ledger
        at        TEXT NOT NULL,  -- UTC, as datetime('now') gives it
        undone_at TEXT
    );
    INSERT INTO action (id, kind, at) VALUES (1, 'earlier', datetime('now'));
    INSERT INTO action (id, kind, at) SELECT id + 1, 'import', datetime(imported_on) FROM document;

    CREATE TABLE document_v2 (
        id             INTEGER PRIMARY KEY,
        provider       TEXT NOT NULL,
        holder         TEXT NOT NULL,
        statement_date TEXT NOT NULL,  -- YYYY-MM-DD: the day its balances are from
        file           TEXT NOT NULL,  -- relative to the documents folder
        original_name  TEXT NOT NULL,
        imported_on    TEXT NOT NULL,
        action_id      INTEGER NOT NULL REFERENCES action (id)
    );
    INSERT INTO document_v2
        SELECT id, provider, holder, statement_date, file, original_name, imported_on, id + 1 FROM document;
    DROP TABLE document;
    ALTER TABLE document_v2 RENAME TO document;

    CREATE TABLE entry (
        id          INTEGER PRIMARY KEY,
        account_id  INTEGER NOT NULL REFERENCES account (id),
        as_of       TEXT    NOT NULL,  -- YYYY-MM-DD
        paise       INTEGER NOT NULL CHECK (paise >= 0),
        document_id INTEGER REFERENCES document (id),
        action_id   INTEGER NOT NULL REFERENCES action (id),
        voided_by   INTEGER REFERENCES action (id)
    );
    INSERT INTO entry (account_id, as_of, paise, document_id, action_id)
        SELECT account_id, as_of, paise, document_id, COALESCE(document_id + 1, 1) FROM balance ORDER BY as_of, account_id;
    DROP TABLE balance;
    CREATE INDEX entry_by_day ON entry (account_id, as_of);

    CREATE VIEW standing AS
        SELECT e.id, e.account_id, e.as_of, e.paise, e.document_id
          FROM entry e
          JOIN action a ON a.id = e.action_id
          LEFT JOIN action v ON v.id = e.voided_by
         WHERE a.undone_at IS NULL AND (v.id IS NULL OR v.undone_at IS NOT NULL);
    -- With MAX(id), SQLite takes the other columns from that same row.
    CREATE VIEW balance AS
        SELECT account_id, as_of, paise, document_id, MAX(id) AS entry_id FROM standing GROUP BY account_id, as_of;
    ",
    // What an account's asset class and liquidity are when its type's usual ones are wrong. They
    // decide totals, so they are no longer among the details, which only describe. NULL: the usual.
    "
    ALTER TABLE account ADD COLUMN asset_class TEXT;
    ALTER TABLE account ADD COLUMN liquidity TEXT;
    UPDATE account SET
        asset_class = (SELECT lower(value) FROM account_detail WHERE account_id = account.id AND field = 'asset_class'),
        liquidity   = (SELECT value        FROM account_detail WHERE account_id = account.id AND field = 'liquidity');
    DELETE FROM account_detail WHERE field IN ('asset_class', 'liquidity');
    ",
    // Every holding on an imported statement, and the account its value went into. Statements
    // imported before this get theirs when they are next opened, from their PDFs.
    "
    CREATE TABLE position (
        document_id INTEGER NOT NULL REFERENCES document (id),
        demat_id    TEXT    NOT NULL,
        demat_name  TEXT    NOT NULL,
        isin        TEXT    NOT NULL,
        name        TEXT    NOT NULL,
        units       INTEGER NOT NULL,                -- millionths
        paise       INTEGER NOT NULL,
        caution     TEXT,
        account_id  INTEGER REFERENCES account (id)  -- NULL: left out of the import
    );
    CREATE INDEX position_by_document ON position (document_id);
    ",
    // Insurance policies, and the members each one covers. Amounts in paise; days YYYY-MM-DD.
    "
    CREATE TABLE policy (
        id          INTEGER PRIMARY KEY,
        kind        TEXT    NOT NULL,                 -- health, term, motor
        name        TEXT    NOT NULL CHECK (name <> ''),
        insurer     TEXT,
        number      TEXT,
        vehicle     TEXT,
        sum_insured INTEGER NOT NULL CHECK (sum_insured > 0),
        premium     INTEGER CHECK (premium > 0),      -- a year
        renews_on   TEXT,
        employer    INTEGER NOT NULL DEFAULT 0,
        nominee     TEXT,
        ended_on    TEXT
    );
    CREATE TABLE policy_cover (
        policy_id INTEGER NOT NULL REFERENCES policy (id),
        member_id INTEGER NOT NULL REFERENCES member (id),
        PRIMARY KEY (policy_id, member_id)
    );
    ",
];

pub struct Store {
    db: Connection,
    /// A backup took the place of everything in it.
    replaced: bool,
}

#[derive(Debug)]
pub enum Error {
    /// The owner already has an account by that name.
    DuplicateAccount,
    /// The household already has a member by that name.
    DuplicateMember,
    /// An account must keep at least one balance.
    LastBalance,
    /// Undoing this would leave the named account without a balance.
    WouldEmpty(String),
    /// Undoing this would bring back a balance from after the named account was closed.
    AfterClosing(String),
    /// A file that can't be taken for a copy of newo's database, and why.
    Foreign(&'static str),
    Db(rusqlite::Error),
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Error {
        Error::Db(e)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::DuplicateAccount => f.write_str("This member already has an account with that name."),
            Error::DuplicateMember => f.write_str("There is already a member with that name."),
            Error::LastBalance => f.write_str("This is the account's only balance, so it stays."),
            Error::WouldEmpty(account) => write!(f, "That would leave {account} without a balance."),
            Error::AfterClosing(account) => write!(f, "That would give {account} a balance from after it was closed."),
            Error::Foreign(why) => f.write_str(why),
            Error::Db(e) => write!(f, "{e}"),
        }
    }
}

/// What a new or edited account is: everything but its balances.
pub struct AccountInput<'a> {
    pub name: &'a str,
    pub member_id: i64,
    pub account_type: AccountType,
    pub chosen_class: Option<AssetClass>,
    pub chosen_liquidity: Option<Liquidity>,
    /// `(field key, value)` for the type's details; empty values are not stored.
    pub details: Vec<(&'static str, String)>,
}

impl Store {
    /// Opens (creating if needed) the database at `path`; `":memory:"` gives a throwaway one.
    pub fn open(path: impl AsRef<Path>) -> Result<Store, Error> {
        let db = Connection::open(path)?;
        Store::ready(db)
    }

    /// The database at `path` copied into memory and brought up to date there. The file is only
    /// read; one that isn't newo's is refused.
    pub fn open_copy(path: &Path) -> Result<Store, Error> {
        let file = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let version: usize = file.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let accounts = "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'account')";
        if version == 0 || !file.query_row(accounts, [], |r| r.get::<_, bool>(0))? {
            return Err(Error::Foreign("it isn't a newo database"));
        }
        let mut db = Connection::open_in_memory()?;
        copy(&file, &mut db)?;
        Store::ready(db)
    }

    fn ready(db: Connection) -> Result<Store, Error> {
        let mut store = Store { db, replaced: false };
        store.migrate()?;
        store.db.pragma_update(None, "foreign_keys", true)?;
        Ok(store)
    }

    /// Writes a copy of the whole database to `path`.
    pub fn copy_to(&self, path: &Path) -> Result<(), Error> {
        Ok(self.db.backup(DatabaseName::Main, path, None)?)
    }

    /// Replaces everything in this database with what `other` holds, in one step.
    pub fn replace_with(&mut self, other: &Store) -> Result<(), Error> {
        copy(&other.db, &mut self.db)?;
        self.replaced = true;
        Ok(())
    }

    /// Whether this connection has written anything.
    pub fn has_changed(&self) -> Result<bool, Error> {
        let rows: i64 = self.db.query_row("SELECT total_changes()", [], |r| r.get(0))?;
        Ok(self.replaced || rows > 0)
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>, Error> {
        Ok(self.db.query_row("SELECT value FROM setting WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    /// Replaces every setting with the ones `other` has.
    pub fn take_settings(&mut self, other: &Store) -> Result<(), Error> {
        let mut stmt = other.db.prepare("SELECT key, value FROM setting")?;
        let settings: Vec<(String, String)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM setting", [])?;
        for (key, value) in settings {
            tx.execute("INSERT INTO setting (key, value) VALUES (?1, ?2)", [key, value])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Saves a setting, or (None) clears it.
    pub fn set_setting(&mut self, key: &str, value: Option<&str>) -> Result<(), Error> {
        match value {
            Some(v) => self.db.execute(
                "INSERT INTO setting (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                [key, v],
            )?,
            None => self.db.execute("DELETE FROM setting WHERE key = ?1", [key])?,
        };
        Ok(())
    }

    fn migrate(&mut self) -> Result<(), Error> {
        let version: usize = self.db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > MIGRATIONS.len() {
            return Err(Error::Foreign("it comes from a newer version of newo"));
        }
        // Must be set outside a transaction; rebuilding a table needs it off.
        self.db.pragma_update(None, "foreign_keys", false)?;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            let tx = self.db.transaction()?;
            tx.execute_batch(sql)?;
            let broken: Option<String> =
                tx.query_row("PRAGMA foreign_key_check", [], |r| r.get(0)).ok();
            if let Some(table) = broken {
                panic!("migration {} left rows in {table} pointing at nothing", i + 1);
            }
            tx.pragma_update(None, "user_version", i + 1)?;
            tx.commit()?;
        }
        Ok(())
    }

    pub fn members(&self) -> Result<Vec<Member>, Error> {
        let mut stmt = self.db.prepare("SELECT id, name FROM member ORDER BY name")?;
        let rows = stmt.query_map([], |r| Ok(Member { id: r.get(0)?, name: r.get(1)? }))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn add_member(&mut self, name: &str) -> Result<i64, Error> {
        match self.db.execute("INSERT INTO member (name) VALUES (?1)", [name.trim()]) {
            Err(e) if is_constraint(&e) => Err(Error::DuplicateMember),
            other => {
                other?;
                Ok(self.db.last_insert_rowid())
            }
        }
    }

    /// Adds an account together with its first balance, so no account is ever without one.
    pub fn add_account(&mut self, input: &AccountInput, opening: Balance) -> Result<i64, Error> {
        let tx = self.db.transaction()?;
        let inserted = tx.execute(
            "INSERT INTO account (name, member_id, type, asset_class, liquidity) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                input.name,
                input.member_id,
                input.account_type.key(),
                input.chosen_class.map(AssetClass::key),
                input.chosen_liquidity.map(Liquidity::key)
            ],
        );
        match inserted {
            Err(e) if is_constraint(&e) => return Err(Error::DuplicateAccount),
            other => other?,
        };
        let id = tx.last_insert_rowid();
        write_details(&tx, id, &input.details)?;
        let action = begin(&tx, "open")?;
        insert_entry(&tx, action, id, opening, None)?;
        tx.commit()?;
        Ok(id)
    }

    /// Replaces an account's name, owner, type and details. Its balances are untouched.
    pub fn update_account(&mut self, id: i64, input: &AccountInput) -> Result<(), Error> {
        let tx = self.db.transaction()?;
        let updated = tx.execute(
            "UPDATE account SET name = ?2, member_id = ?3, type = ?4, asset_class = ?5, liquidity = ?6 WHERE id = ?1",
            params![
                id,
                input.name,
                input.member_id,
                input.account_type.key(),
                input.chosen_class.map(AssetClass::key),
                input.chosen_liquidity.map(Liquidity::key)
            ],
        );
        match updated {
            Err(e) if is_constraint(&e) => return Err(Error::DuplicateAccount),
            other => other?,
        };
        tx.execute("DELETE FROM account_detail WHERE account_id = ?1", [id])?;
        write_details(&tx, id, &input.details)?;
        tx.commit()?;
        Ok(())
    }

    /// The account's stored details as `(field key, value)`.
    pub fn details(&self, account_id: i64) -> Result<Vec<(String, String)>, Error> {
        let mut stmt = self.db.prepare("SELECT field, value FROM account_detail WHERE account_id = ?1")?;
        let rows = stmt.query_map([account_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Records what an account was worth on a day, in place of any balance on it.
    pub fn record_balance(&mut self, account_id: i64, balance: Balance) -> Result<(), Error> {
        let tx = self.db.transaction()?;
        let action = begin(&tx, "record")?;
        insert_entry(&tx, action, account_id, balance, None)?;
        tx.commit()?;
        Ok(())
    }

    /// Swaps the balance on `was` for `balance`, which may be on another day, in one step.
    pub fn replace_balance(&mut self, account_id: i64, was: NaiveDate, balance: Balance) -> Result<(), Error> {
        let tx = self.db.transaction()?;
        let action = begin(&tx, "edit")?;
        void(&tx, action, account_id, was)?;
        insert_entry(&tx, action, account_id, balance, None)?;
        tx.commit()?;
        Ok(())
    }

    /// Every balance recorded for an account, newest first.
    pub fn balances(&self, account_id: i64) -> Result<Vec<Balance>, Error> {
        let mut stmt = self.db.prepare(
            "SELECT as_of, paise FROM balance WHERE account_id = ?1 ORDER BY as_of DESC",
        )?;
        let rows = stmt.query_map([account_id], |r| balance_at(r, 0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Every balance of every account, oldest first, with the account it belongs to.
    pub fn all_balances(&self) -> Result<Vec<(i64, Balance)>, Error> {
        let mut stmt = self.db.prepare("SELECT account_id, as_of, paise FROM balance ORDER BY as_of")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, balance_at(r, 1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Removes one dated balance, unless it is the account's last.
    pub fn delete_balance(&mut self, account_id: i64, as_of: NaiveDate) -> Result<(), Error> {
        let tx = self.db.transaction()?;
        let count: i64 =
            tx.query_row("SELECT COUNT(*) FROM balance WHERE account_id = ?1", [account_id], |r| r.get(0))?;
        if count <= 1 {
            return Err(Error::LastBalance);
        }
        let action = begin(&tx, "delete")?;
        void(&tx, action, account_id, as_of)?;
        tx.commit()?;
        Ok(())
    }

    /// Closes an account on a day (`Some`), or reopens it (`None`).
    pub fn set_closed(&mut self, account_id: i64, on: Option<NaiveDate>) -> Result<(), Error> {
        self.db.execute("UPDATE account SET closed_on = ?2 WHERE id = ?1", params![account_id, on.map(day_text)])?;
        Ok(())
    }

    /// Every account, open or closed, with its most recent balance, grouped by owner, then by name.
    pub fn holdings(&self) -> Result<Vec<Holding>, Error> {
        let mut stmt = self.db.prepare(
            "SELECT a.id, a.name, m.id, m.name, a.type, b.as_of, b.paise, a.closed_on, a.asset_class, a.liquidity
               FROM account a
               JOIN member m ON m.id = a.member_id
               JOIN balance b ON b.account_id = a.id
                AND b.as_of = (SELECT MAX(as_of) FROM balance WHERE account_id = a.id)
              ORDER BY m.name COLLATE NOCASE, a.name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| {
            let account_type: String = r.get(4)?;
            Ok(Holding {
                account: Account {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    owner: Member { id: r.get(2)?, name: r.get(3)? },
                    account_type: AccountType::from_key(&account_type)
                        .unwrap_or_else(|| panic!("unknown account type {account_type:?} in the database")),
                    chosen_class: r.get::<_, Option<String>>(8)?.and_then(|k| AssetClass::from_key(&k)),
                    chosen_liquidity: r.get::<_, Option<String>>(9)?.and_then(|k| Liquidity::from_key(&k)),
                    closed_on: r.get::<_, Option<String>>(7)?.map(|d| parse_day(&d)),
                },
                latest: balance_at(r, 5)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Every policy with the members it covers, held ones first, by kind, then by name.
    pub fn policies(&self) -> Result<Vec<Policy>, Error> {
        let mut stmt = self.db.prepare(
            "SELECT id, kind, name, insurer, number, vehicle, sum_insured, premium, renews_on, employer, nominee, ended_on
               FROM policy",
        )?;
        let rows = stmt.query_map([], |r| {
            let kind: String = r.get(1)?;
            Ok(Policy {
                id: r.get(0)?,
                kind: PolicyKind::from_key(&kind).unwrap_or_else(|| panic!("unknown policy kind {kind:?} in the database")),
                name: r.get(2)?,
                insurer: r.get(3)?,
                number: r.get(4)?,
                covers: Vec::new(),
                vehicle: r.get(5)?,
                sum_insured: Inr::from_paise(r.get(6)?),
                premium: r.get::<_, Option<i64>>(7)?.map(Inr::from_paise),
                renews_on: r.get::<_, Option<String>>(8)?.map(|d| parse_day(&d)),
                employer: r.get(9)?,
                nominee: r.get(10)?,
                ended_on: r.get::<_, Option<String>>(11)?.map(|d| parse_day(&d)),
            })
        })?;
        let mut policies: Vec<Policy> = rows.collect::<Result<_, _>>()?;
        let mut stmt = self.db.prepare(
            "SELECT c.policy_id, m.id, m.name FROM policy_cover c JOIN member m ON m.id = c.member_id ORDER BY m.name COLLATE NOCASE",
        )?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, Member { id: r.get(1)?, name: r.get(2)? })))? {
            let (policy, member) = row?;
            if let Some(p) = policies.iter_mut().find(|p| p.id == policy) {
                p.covers.push(member);
            }
        }
        policies.sort_by_key(|p| (!p.is_held(), p.kind, p.name.to_lowercase()));
        Ok(policies)
    }

    pub fn add_policy(&mut self, p: &PolicyInput) -> Result<i64, Error> {
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO policy (kind, name, insurer, number, vehicle, sum_insured, premium, renews_on, employer, nominee)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            rusqlite::params_from_iter(policy_params(p)),
        )?;
        let id = tx.last_insert_rowid();
        write_covers(&tx, id, &p.covers)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn update_policy(&mut self, id: i64, p: &PolicyInput) -> Result<(), Error> {
        let tx = self.db.transaction()?;
        tx.execute(
            "UPDATE policy SET kind = ?1, name = ?2, insurer = ?3, number = ?4, vehicle = ?5, sum_insured = ?6,
                    premium = ?7, renews_on = ?8, employer = ?9, nominee = ?10
              WHERE id = ?11",
            rusqlite::params_from_iter(policy_params(p).into_iter().chain([rusqlite::types::Value::Integer(id)])),
        )?;
        tx.execute("DELETE FROM policy_cover WHERE policy_id = ?1", [id])?;
        write_covers(&tx, id, &p.covers)?;
        tx.commit()?;
        Ok(())
    }

    pub fn set_policy_renews_on(&mut self, id: i64, on: NaiveDate) -> Result<(), Error> {
        self.db.execute("UPDATE policy SET renews_on = ?2 WHERE id = ?1", params![id, day_text(on)])?;
        Ok(())
    }

    pub fn set_policy_ended(&mut self, id: i64, on: Option<NaiveDate>) -> Result<(), Error> {
        self.db.execute("UPDATE policy SET ended_on = ?2 WHERE id = ?1", params![id, on.map(day_text)])?;
        Ok(())
    }

    /// Every link from a statement key to an account (None: left out), by key.
    pub fn links(&self) -> Result<Vec<(String, Option<i64>)>, Error> {
        let mut stmt = self.db.prepare("SELECT key, account_id FROM statement_link ORDER BY key")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn set_link(&mut self, key: &str, account_id: Option<i64>) -> Result<(), Error> {
        self.db.execute(
            "INSERT INTO statement_link (key, account_id) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET account_id = excluded.account_id",
            params![key, account_id],
        )?;
        Ok(())
    }

    /// Forgets a link; false if there was none.
    pub fn remove_link(&mut self, key: &str) -> Result<bool, Error> {
        Ok(self.db.execute("DELETE FROM statement_link WHERE key = ?1", [key])? > 0)
    }

    /// Every statement whose import stands, newest statement first.
    pub fn documents(&self) -> Result<Vec<Document>, Error> {
        let mut stmt = self.db.prepare(
            "SELECT d.id, d.provider, d.holder, d.statement_date, d.file, d.original_name, d.imported_on, d.action_id,
                    (SELECT COUNT(*) FROM balance b WHERE b.document_id = d.id),
                    (SELECT COALESCE(SUM(b.paise), 0) FROM balance b WHERE b.document_id = d.id)
               FROM document d JOIN action a ON a.id = d.action_id
              WHERE a.undone_at IS NULL
              ORDER BY d.statement_date DESC, d.id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Document {
                id: r.get(0)?,
                provider: r.get(1)?,
                holder: r.get(2)?,
                statement_date: parse_day(&r.get::<_, String>(3)?),
                file: r.get::<_, String>(4)?.into(),
                original_name: r.get(5)?,
                imported_on: parse_day(&r.get::<_, String>(6)?),
                action_id: r.get(7)?,
                balances: r.get(8)?,
                total: Inr::from_paise(r.get(9)?),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Records a statement, what it held and the balances it gives, in one step. `file` is relative to the
    /// documents folder. Returns the ids of the document and of the action that imported it.
    pub fn import(&mut self, doc: &Document, balances: &[(i64, Balance)], kept: &[Kept]) -> Result<(i64, i64), Error> {
        let tx = self.db.transaction()?;
        let action = begin(&tx, "import")?;
        tx.execute(
            "INSERT INTO document (provider, holder, statement_date, file, original_name, imported_on, action_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                doc.provider,
                doc.holder,
                day_text(doc.statement_date),
                doc.file.to_string_lossy(),
                doc.original_name,
                day_text(doc.imported_on),
                action
            ],
        )?;
        let id = tx.last_insert_rowid();
        for (account_id, b) in balances {
            insert_entry(&tx, action, *account_id, *b, Some(id))?;
        }
        insert_positions(&tx, id, kept)?;
        tx.commit()?;
        Ok((id, action))
    }

    /// What an imported statement held, in its own order.
    pub fn positions(&self, document_id: i64) -> Result<Vec<Kept>, Error> {
        let mut stmt = self.db.prepare(
            "SELECT demat_id, demat_name, isin, name, units, paise, caution, account_id
               FROM position WHERE document_id = ?1 ORDER BY rowid",
        )?;
        let rows = stmt.query_map([document_id], |r| {
            Ok(Kept {
                demat_id: r.get(0)?,
                demat_name: r.get(1)?,
                isin: r.get(2)?,
                name: r.get(3)?,
                units: Units::from_millionths(r.get(4)?),
                value: Inr::from_paise(r.get(5)?),
                caution: r.get(6)?,
                account: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn keep_positions(&mut self, document_id: i64, kept: &[Kept]) -> Result<(), Error> {
        let tx = self.db.transaction()?;
        insert_positions(&tx, document_id, kept)?;
        tx.commit()?;
        Ok(())
    }

    /// Every entry of an account, newest day first, the latest on a day first.
    pub fn ledger(&self, account_id: i64) -> Result<Vec<Entry>, Error> {
        let mut stmt = self.db.prepare(
            "SELECT e.as_of, e.paise, d.provider, a.kind, a.at, a.undone_at, v.at, v.undone_at, v.kind,
                    e.id IN (SELECT entry_id FROM balance WHERE account_id = ?1)
               FROM entry e
               JOIN action a ON a.id = e.action_id
               LEFT JOIN action v ON v.id = e.voided_by
               LEFT JOIN document d ON d.id = e.document_id
              WHERE e.account_id = ?1
              ORDER BY e.as_of DESC, e.id DESC",
        )?;
        let rows = stmt.query_map([account_id], |r| {
            let kind: String = r.get(3)?;
            let voided: Option<String> = r.get(6)?;
            let standing = match (r.get::<_, Option<String>>(5)?, voided) {
                _ if r.get(9)? => Standing::Counts,
                (Some(undone), _) => Standing::Undone(parse_time(&undone)),
                (None, Some(at)) if r.get::<_, Option<String>>(7)?.is_none() && r.get::<_, String>(8)? == "delete" => {
                    Standing::Deleted(parse_time(&at))
                }
                _ => Standing::Replaced,
            };
            Ok(Entry {
                balance: balance_at(r, 0)?,
                provider: r.get(2)?,
                recorded_at: if kind == "earlier" { None } else { Some(parse_time(&r.get::<_, String>(4)?)) },
                standing,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The last action that can be undone and hasn't been: its id, when, and its kind.
    pub fn last_action(&self) -> Result<Option<(i64, DateTime<Local>, String)>, Error> {
        let last = self.db.query_row(
            "SELECT id, at, kind FROM action
              WHERE undone_at IS NULL AND kind NOT IN ('earlier', 'open') ORDER BY id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, parse_time(&r.get::<_, String>(1)?), r.get(2)?)),
        );
        Ok(last.optional()?)
    }

    /// The entries an action added, and the ones it voided, latest first.
    pub fn touched(&self, action: i64) -> Result<(Touched, Touched), Error> {
        let by = |column: &str| -> Result<Touched, Error> {
            let sql = format!("SELECT account_id, as_of, paise FROM entry WHERE {column} = ?1 ORDER BY id DESC");
            let mut stmt = self.db.prepare(&sql)?;
            let rows = stmt.query_map([action], |r| Ok((r.get(0)?, balance_at(r, 1)?)))?;
            Ok(rows.collect::<Result<_, _>>()?)
        };
        Ok((by("action_id")?, by("voided_by")?))
    }

    /// What counted on the same day before the one entry `action` added.
    pub fn replaced_by(&self, action: i64) -> Result<Option<Inr>, Error> {
        let paise = self.db.query_row(
            "SELECT s.paise FROM standing s JOIN entry e
                 ON e.account_id = s.account_id AND e.as_of = s.as_of AND s.id < e.id
              WHERE e.action_id = ?1 ORDER BY s.id DESC LIMIT 1",
            [action],
            |r| r.get(0),
        );
        Ok(paise.optional()?.map(Inr::from_paise))
    }

    /// Marks an action undone: what it added no longer counts, and what it voided does again.
    /// Refused if that would break an account's rules.
    pub fn undo(&mut self, action: i64) -> Result<(), Error> {
        let tx = self.db.transaction()?;
        tx.execute("UPDATE action SET undone_at = datetime('now') WHERE id = ?1 AND undone_at IS NULL", [action])?;
        let name = |sql: &str| tx.query_row(sql, [], |r| r.get::<_, String>(0)).optional();
        if let Some(account) = name("SELECT name FROM account WHERE id NOT IN (SELECT account_id FROM balance) ORDER BY name")? {
            return Err(Error::WouldEmpty(account));
        }
        let late = "SELECT a.name FROM account a JOIN balance b ON b.account_id = a.id AND b.as_of > a.closed_on ORDER BY a.name";
        if let Some(account) = name(late)? {
            return Err(Error::AfterClosing(account));
        }
        tx.commit()?;
        Ok(())
    }
}

/// Entries, each with the account it belongs to.
type Touched = Vec<(i64, Balance)>;

fn begin(db: &Connection, kind: &str) -> Result<i64, Error> {
    db.execute("INSERT INTO action (kind, at) VALUES (?1, datetime('now'))", [kind])?;
    Ok(db.last_insert_rowid())
}

/// Takes an account's balance on a day out of the count, with anything it had replaced.
fn void(db: &Connection, action: i64, account_id: i64, as_of: NaiveDate) -> Result<(), Error> {
    db.execute(
        "UPDATE entry SET voided_by = ?1
          WHERE id IN (SELECT id FROM standing WHERE account_id = ?2 AND as_of = ?3)",
        params![action, account_id, day_text(as_of)],
    )?;
    Ok(())
}

fn copy(from: &Connection, to: &mut Connection) -> Result<(), Error> {
    Ok(Backup::new(from, to)?.run_to_completion(i32::MAX, Duration::from_millis(50), None)?)
}

fn is_constraint(e: &rusqlite::Error) -> bool {
    matches!(e, rusqlite::Error::SqliteFailure(f, _) if f.code == ErrorCode::ConstraintViolation)
}

fn write_details(db: &Connection, account_id: i64, details: &[(&'static str, String)]) -> Result<(), Error> {
    for (field, value) in details.iter().filter(|(_, v)| !v.is_empty()) {
        db.execute(
            "INSERT INTO account_detail (account_id, field, value) VALUES (?1, ?2, ?3)",
            params![account_id, field, value],
        )?;
    }
    Ok(())
}

/// Adds an entry, which counts over any other on its day. `document`: the statement it came from;
/// None for one entered by hand.
fn insert_entry(db: &Connection, action: i64, account_id: i64, b: Balance, document: Option<i64>) -> Result<(), Error> {
    db.execute(
        "INSERT INTO entry (account_id, as_of, paise, document_id, action_id) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![account_id, day_text(b.as_of), b.amount.paise(), document, action],
    )?;
    Ok(())
}

fn insert_positions(db: &Connection, document_id: i64, kept: &[Kept]) -> Result<(), Error> {
    let mut stmt = db.prepare(
        "INSERT INTO position (document_id, demat_id, demat_name, isin, name, units, paise, caution, account_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )?;
    for k in kept {
        stmt.execute(params![
            document_id,
            k.demat_id,
            k.demat_name,
            k.isin,
            k.name,
            k.units.millionths(),
            k.value.paise(),
            k.caution,
            k.account
        ])?;
    }
    Ok(())
}

/// A balance from its `as_of` and `paise` columns, the first of which is at `i`.
/// A policy's columns, in the order `add_policy` and `update_policy` write them.
fn policy_params(p: &PolicyInput) -> Vec<rusqlite::types::Value> {
    use rusqlite::types::Value;
    let text = |s: &Option<String>| s.clone().map_or(Value::Null, Value::Text);
    vec![
        Value::Text(p.kind.key().to_owned()),
        Value::Text(p.name.clone()),
        text(&p.insurer),
        text(&p.number),
        text(&p.vehicle),
        Value::Integer(p.sum_insured.paise()),
        p.premium.map_or(Value::Null, |a| Value::Integer(a.paise())),
        p.renews_on.map_or(Value::Null, |d| Value::Text(day_text(d))),
        Value::Integer(p.employer.into()),
        text(&p.nominee),
    ]
}

fn write_covers(db: &Connection, policy_id: i64, members: &[i64]) -> Result<(), Error> {
    for m in members {
        db.execute("INSERT INTO policy_cover (policy_id, member_id) VALUES (?1, ?2)", [policy_id, *m])?;
    }
    Ok(())
}

fn balance_at(r: &Row, i: usize) -> rusqlite::Result<Balance> {
    Ok(Balance { as_of: parse_day(&r.get::<_, String>(i)?), amount: Inr::from_paise(r.get(i + 1)?) })
}

/// A time as SQLite's `datetime('now')` writes it, in UTC.
fn parse_time(s: &str) -> DateTime<Local> {
    let utc = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").expect("times are only written by datetime()");
    utc.and_utc().with_timezone(&Local)
}

fn day_text(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

fn parse_day(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").expect("balances are only written as YYYY-MM-DD")
}
