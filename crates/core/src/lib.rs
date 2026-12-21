//! The newo runtime: a household's members, their accounts and what each account was worth over
//! time, with every rule about them. Interfaces (the desktop app, the CLI, anything later) only
//! turn input into calls on [`Newo`] and render what comes back; none of them re-validate.

pub mod account_type;
mod backup;
mod cdsl;
mod contents;
mod export;
pub mod household;
mod keychain;
mod ledger;
mod policy;
mod settings;
pub mod money;
pub mod statement;
mod store;
mod units;

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{Local, NaiveDate};

pub use account_type::{AccountType, Detail};
pub use backup::{Backup, Held, Restored};
pub use contents::{Change, Contained, Contents, Position};
pub use export::Exported;
pub use household::{
    Account, Allocation, AssetClass, Balance, Document, Group, Holding, Kind, Liquidity, Member, NetWorth, share, share_label,
};
pub use ledger::{Action, Did, Entry, Standing, Undone};
pub use money::Inr;
pub use policy::{Cover, Policy, PolicyDraft, PolicyKind, RENEWAL_NOTICE, Renewal};
pub use settings::{Appearance, Settings};
pub use statement::{PROVIDERS, Provider, Security, Statement, StatementAccount};
pub use units::Units;

use contents::Kept;
use statement::ReadError;
use store::{AccountInput, Store};

/// Why something was refused. `Invalid` names the input it is about (`"name"`, `"owner"`,
/// `"type"`, `"amount"`, `"as_of"`, or a detail key such as `"ifsc"`) so an interface can point at it.
#[derive(Debug)]
pub enum Error {
    Invalid { field: Option<&'static str>, message: String },
    NotFound(String),
    Storage(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    fn invalid(field: &'static str, message: impl Into<String>) -> Error {
        Error::Invalid { field: Some(field), message: message.into() }
    }

    fn refused(message: impl Into<String>) -> Error {
        Error::Invalid { field: None, message: message.into() }
    }

    /// The input this error is about, if it is about one.
    pub fn field(&self) -> Option<&'static str> {
        match self {
            Error::Invalid { field, .. } => *field,
            _ => None,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Invalid { message, .. } | Error::NotFound(message) => f.write_str(message),
            Error::Storage(e) => write!(f, "The database refused: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<store::Error> for Error {
    fn from(e: store::Error) -> Error {
        match e {
            store::Error::DuplicateAccount => Error::invalid("name", "This member already has an account with that name."),
            store::Error::DuplicateMember => Error::invalid("name", "There is already a member with that name."),
            store::Error::LastBalance => Error::refused("This is the account's only balance, so it stays."),
            store::Error::WouldEmpty(account) => Error::refused(format!(
                "That would leave {account} without a balance. Record another for it first, then undo this."
            )),
            store::Error::AfterClosing(_) => Error::refused(format!("{e} Reopen it first, then undo this.")),
            store::Error::Foreign(why) => Error::refused(why),
            store::Error::Db(e) => Error::Storage(e.to_string()),
        }
    }
}

/// An account as someone means it to be: everything but its balances.
pub struct AccountDraft<'a> {
    pub name: &'a str,
    pub owner: i64,
    pub account_type: AccountType,
    /// The class it is in, or None for its type's usual one. Only some types leave it open
    /// ([`AccountType::asset_classes`]).
    pub asset_class: Option<AssetClass>,
    /// How soon it would be cash, or None for its type's usual answer. Only some types leave it
    /// open ([`AccountType::liquidities`]).
    pub liquidity: Option<Liquidity>,
    /// `(detail key, value as typed)`. Blank values leave the detail unset.
    pub details: &'a [(&'a str, &'a str)],
}

/// A statement that has been opened and read, ready to plan or import.
pub struct Opened {
    pub statement: Statement,
    path: PathBuf,
    /// The password it was opened with when one was given, to remember once it is imported.
    given_password: Option<String>,
}

/// What importing a statement would record, worked out before anything is written.
pub struct ImportPlan {
    /// For each account on the statement, for each of its holdings: where it goes.
    pub routes: Vec<Vec<Route>>,
    /// One balance per newo account the statement adds up to, in the order they first appear.
    pub entries: Vec<Recording>,
    /// The same statement, if it was imported before.
    pub already: Option<Document>,
}

/// Where a holding on a statement goes, and the link that sends it there.
pub struct Route {
    pub to: Destination,
    /// The key of the link that decided it: the holding's own, or else its demat account's.
    pub by: Option<String>,
}

pub enum Destination {
    /// Into this account's balance, with the other holdings that go there.
    Account(Holding),
    /// Left out: a link says so.
    Skip,
    /// Nothing says where it goes yet.
    Unlinked,
}

/// A balance an import would record.
pub struct Recording {
    pub account: Holding,
    pub balance: Balance,
    /// How many holdings add up to it.
    pub holdings: usize,
    /// The account's balance on or before the statement's day, which this one follows or replaces.
    pub previous: Option<Balance>,
    /// Why this balance can't be recorded, if it can't.
    pub problem: Option<String>,
}

impl ImportPlan {
    /// How many holdings have nowhere to go yet.
    pub fn unlinked(&self) -> usize {
        self.routes.iter().flatten().filter(|r| matches!(r.to, Destination::Unlinked)).count()
    }

    /// Why the statement can't be imported as things stand, if it can't.
    pub fn blocker(&self) -> Option<String> {
        if let Some(d) = &self.already {
            return Some(format!("This statement was already imported on {}.", d.imported_on));
        }
        match self.unlinked() {
            0 => {}
            1 => return Some("One holding isn't linked to an account yet.".into()),
            n => return Some(format!("{n} holdings aren't linked to an account yet.")),
        }
        self.entries
            .iter()
            .find_map(|e| e.problem.as_ref().map(|p| format!("{}/{}: {p}", e.account.account.owner.name, e.account.account.name)))
    }
}

/// What an import did.
pub struct Imported {
    /// The statement as kept, with its absolute path.
    pub document: Document,
    pub entries: Vec<Recording>,
    /// Whether a password that was given got saved to the keychain; None when none was given.
    pub remembered: Option<std::result::Result<(), String>>,
}

/// A link from a demat account or one holding on statements to a newo account.
pub struct Link {
    /// `demat:<id>` or `demat:<id>/<ISIN>`.
    pub key: String,
    /// None: left out of imports.
    pub account: Option<Holding>,
}

/// An open household database.
pub struct Newo {
    store: Store,
    path: PathBuf,
}

impl Newo {
    /// `NEWO_DB` when set (`:memory:` for a throwaway database), otherwise `newo.db` in the
    /// platform's data directory (`~/Library/Application Support/newo` on macOS).
    pub fn default_path() -> PathBuf {
        if let Some(path) = std::env::var_os("NEWO_DB") {
            return PathBuf::from(path);
        }
        dirs::data_dir().expect("this platform has no data directory").join("newo").join("newo.db")
    }

    /// Opens the database at `path`, creating it (and its directory) on first use.
    pub fn open(path: impl Into<PathBuf>) -> Result<Newo> {
        let path = path.into();
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| Error::Storage(format!("creating {}: {e}", dir.display())))?;
        }
        let store = Store::open(&path).map_err(|e| match e {
            store::Error::Foreign(why) => Error::refused(format!("{} can't be opened: {why}.", path.display())),
            e => Error::Storage(format!("{} can't be opened: {e}", path.display())),
        })?;
        Ok(Newo { store, path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn today() -> NaiveDate {
        Local::now().date_naive()
    }

    pub fn members(&self) -> Result<Vec<Member>> {
        Ok(self.store.members()?)
    }

    /// A member by id or by name, ignoring case.
    pub fn member(&self, query: &str) -> Result<Member> {
        let query = query.trim();
        let members = self.members()?;
        members
            .iter()
            .find(|m| query.parse() == Ok(m.id) || m.name.eq_ignore_ascii_case(query))
            .cloned()
            .ok_or_else(|| {
                let names: Vec<&str> = members.iter().map(|m| m.name.as_str()).collect();
                Error::NotFound(format!("No member called {query:?}. Members: {}.", list_or_none(&names)))
            })
    }

    pub fn add_member(&mut self, name: &str) -> Result<Member> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::invalid("name", "Enter a name."));
        }
        let id = self.store.add_member(name)?;
        Ok(Member { id, name: name.to_owned() })
    }

    /// Every open account with its latest balance, grouped by owner, then by name.
    pub fn holdings(&self) -> Result<Vec<Holding>> {
        Ok(self.store.holdings()?.into_iter().filter(|h| h.account.is_open()).collect())
    }

    /// Every account, closed ones included, in the same order.
    pub fn all_holdings(&self) -> Result<Vec<Holding>> {
        Ok(self.store.holdings()?)
    }

    pub fn net_worth(&self) -> Result<NetWorth> {
        Ok(NetWorth::of(&self.holdings()?))
    }

    /// The open accounts grouped by asset class, by liquidity, by member and by type.
    pub fn allocation(&self) -> Result<Allocation> {
        let holdings = self.holdings()?;
        let mut classes: Vec<Group<AssetClass>> = Vec::new();
        let mut liquidity: Vec<Group<Liquidity>> = Vec::new();
        let mut members: Vec<Group<Member>> = Vec::new();
        let mut types: Vec<Group<AccountType>> = Vec::new();
        for h in &holdings {
            if let Some(class) = h.account.asset_class() {
                add_to(&mut classes, class, h);
            }
            if let Some(soon) = h.account.liquidity() {
                add_to(&mut liquidity, soon, h);
            }
            add_to(&mut members, h.account.owner.clone(), h);
            add_to(&mut types, h.account.account_type, h);
        }
        classes.sort_by_key(|g| std::cmp::Reverse(g.totals.total()));
        liquidity.sort_by_key(|g| g.of);
        members.sort_by_key(|g| std::cmp::Reverse(g.totals.total()));
        types.sort_by_key(|g| (g.of.kind() == Kind::Liability, std::cmp::Reverse(g.totals.assets + g.totals.liabilities)));
        Ok(Allocation { classes, liquidity, members, types, net_worth: NetWorth::of(&holdings) })
    }

    /// The household's net worth on each day a balance was recorded, oldest first. On a day, an
    /// account counts with its latest balance on or before it, from its first balance through the
    /// day it closed. A closing shows on the next recorded day; if none has come yet, the series
    /// ends with today, so its last point is always today's net worth.
    pub fn net_worth_over_time(&self) -> Result<Vec<(NaiveDate, NetWorth)>> {
        let accounts = self.all_holdings()?;
        let mut balances: HashMap<i64, Vec<Balance>> = HashMap::new();
        for (id, b) in self.store.all_balances()? {
            balances.entry(id).or_default().push(b);
        }
        let today = Newo::today();
        let mut days: Vec<NaiveDate> = balances.values().flatten().map(|b| b.as_of).collect();
        days.sort();
        days.dedup();
        let last = days.last().copied();
        if accounts.iter().any(|h| h.account.closed_on.is_some_and(|c| last.is_some_and(|l| c >= l) && c < today)) {
            days.push(today);
        }
        Ok(days
            .into_iter()
            .map(|day| {
                let counted = accounts.iter().filter(|h| h.account.closed_on.is_none_or(|c| day <= c)).filter_map(|h| {
                    let latest = balances.get(&h.account.id)?.iter().take_while(|b| b.as_of <= day).last()?;
                    Some((h.account.kind(), *latest))
                });
                (day, NetWorth::sum(counted))
            })
            .collect())
    }

    /// An account, open or closed, by id, by name when only one account has it, or as `Owner/Name`.
    pub fn account(&self, query: &str) -> Result<Holding> {
        let query = query.trim();
        let holdings = self.all_holdings()?;
        if let Ok(id) = query.parse::<i64>() {
            return holdings
                .into_iter()
                .find(|h| h.account.id == id)
                .ok_or_else(|| Error::NotFound(format!("No account with id {id}.")));
        }
        let (owner, name) = match query.split_once('/') {
            Some((owner, name)) => (Some(owner.trim()), name.trim()),
            None => (None, query),
        };
        let mut found: Vec<Holding> = holdings
            .into_iter()
            .filter(|h| h.account.name.eq_ignore_ascii_case(name))
            .filter(|h| owner.is_none_or(|o| h.account.owner.name.eq_ignore_ascii_case(o)))
            .collect();
        match found.len() {
            1 => Ok(found.remove(0)),
            0 => Err(Error::NotFound(format!("No account called {query:?}."))),
            _ => {
                let options: Vec<String> =
                    found.iter().map(|h| format!("{}/{}", h.account.owner.name, h.account.name)).collect();
                Err(Error::refused(format!("{query:?} matches more than one account: {}.", options.join(", "))))
            }
        }
    }

    /// The account's details, in the order its type lists them.
    pub fn details(&self, account: &Account) -> Result<Vec<(Detail, String)>> {
        let stored = self.store.details(account.id)?;
        Ok(account
            .account_type
            .fields()
            .iter()
            .filter_map(|d| stored.iter().find(|(k, _)| k == d.key).map(|(_, v)| (*d, v.clone())))
            .collect())
    }

    /// Adds an account with its first balance, so no account is ever without one.
    pub fn add_account(&mut self, draft: &AccountDraft, opening: Balance) -> Result<i64> {
        let input = check_draft(draft)?;
        Ok(self.store.add_account(&input, opening)?)
    }

    /// Replaces an account's name, owner, type and details. Balances stay as they are.
    pub fn update_account(&mut self, id: i64, draft: &AccountDraft) -> Result<()> {
        let input = check_draft(draft)?;
        Ok(self.store.update_account(id, &input)?)
    }

    /// Every balance recorded for an account, newest first. The first one is what counts.
    pub fn balances(&self, account_id: i64) -> Result<Vec<Balance>> {
        Ok(self.store.balances(account_id)?)
    }

    /// Records what an account was worth on a day; the same day again replaces it.
    pub fn record_balance(&mut self, account_id: i64, balance: Balance) -> Result<()> {
        self.check_balance(account_id, &balance)?;
        Ok(self.store.record_balance(account_id, balance)?)
    }

    /// Changes the balance recorded on `was`: its amount, or its day. Moving it onto a day that
    /// already has a balance is refused rather than replacing that one. The same rules as
    /// [`Newo::record_balance`] apply.
    pub fn edit_balance(&mut self, account_id: i64, was: NaiveDate, balance: Balance) -> Result<()> {
        let balances = self.balances(account_id)?;
        if !balances.iter().any(|b| b.as_of == was) {
            return Err(Error::NotFound(format!("No balance recorded on {was}.")));
        }
        if balance.as_of != was && balances.iter().any(|b| b.as_of == balance.as_of) {
            return Err(Error::invalid(
                "as_of",
                format!("There is already a balance on {}. Edit that one, or pick another day.", balance.as_of),
            ));
        }
        if balances.contains(&balance) {
            return Ok(());
        }
        self.check_balance(account_id, &balance)?;
        Ok(self.store.replace_balance(account_id, was, balance)?)
    }

    /// Whether `balance` can be recorded for the account: not after the account was closed.
    fn check_balance(&self, account_id: i64, balance: &Balance) -> Result<()> {
        let account = self.account(&account_id.to_string())?.account;
        if let Some(closed) = account.closed_on.filter(|c| balance.as_of > *c) {
            return Err(Error::invalid(
                "as_of",
                format!("{} was closed on {closed}. Reopen it to record a balance after that.", account.name),
            ));
        }
        Ok(())
    }

    /// Closes an account on a day: it counts through that day and not after, and keeps its
    /// history. The day can't be in the future or before the account's latest balance.
    pub fn close_account(&mut self, account_id: i64, on: NaiveDate) -> Result<()> {
        let h = self.account(&account_id.to_string())?;
        if let Some(closed) = h.account.closed_on {
            return Err(Error::refused(format!("{} is already closed, since {closed}.", h.account.name)));
        }
        if on > Self::today() {
            return Err(Error::invalid("as_of", "An account can't be closed in the future."));
        }
        if on < h.latest.as_of {
            return Err(Error::invalid(
                "as_of",
                format!("Its latest balance is from {}, so close it on or after that day.", h.latest.as_of),
            ));
        }
        Ok(self.store.set_closed(account_id, Some(on))?)
    }

    /// Reopens a closed account; it counts again from its latest balance.
    pub fn reopen_account(&mut self, account_id: i64) -> Result<()> {
        let h = self.account(&account_id.to_string())?;
        if h.account.is_open() {
            return Err(Error::refused(format!("{} is open.", h.account.name)));
        }
        Ok(self.store.set_closed(account_id, None)?)
    }

    /// Where imported statements are kept: `documents` next to the database. None in memory.
    pub fn documents_dir(&self) -> Option<PathBuf> {
        (!self.in_memory()).then(|| self.path.with_file_name("documents"))
    }

    /// Every imported statement, newest first, with its absolute path.
    pub fn documents(&self) -> Result<Vec<Document>> {
        let dir = self.documents_dir().unwrap_or_default();
        Ok(self.store.documents()?.into_iter().map(|d| Document { file: dir.join(&d.file), ..d }).collect())
    }

    fn document(&self, id: i64) -> Result<Document> {
        self.documents()?.into_iter().find(|d| d.id == id).ok_or_else(|| Error::NotFound(format!("There is no statement {id}.")))
    }

    /// Opens and reads a statement. Without a password, a locked one is tried with the passwords
    /// remembered for the holders of statements imported before.
    pub fn open_statement(&self, path: &Path, password: Option<&str>) -> Result<Opened> {
        let opened = |statement, given: Option<&str>| Opened { statement, path: path.to_owned(), given_password: given.map(str::to_owned) };
        if let Some(p) = password.filter(|p| !p.is_empty()) {
            return statement::read(path, Some(p)).map(|s| opened(s, Some(p))).map_err(read_error);
        }
        match statement::read(path, None) {
            Err(ReadError::Locked) => {}
            other => return other.map(|s| opened(s, None)).map_err(read_error),
        }
        let mut tried = Vec::new();
        for d in self.store.documents()? {
            let account = keychain_account(&d.provider, &d.holder);
            if tried.contains(&account) {
                continue;
            }
            if let Some(p) = keychain::find(&account) {
                match statement::read(path, Some(&p)) {
                    Ok(s) => return Ok(opened(s, None)),
                    Err(ReadError::WrongPassword) => {}
                    Err(e) => return Err(read_error(e)),
                }
            }
            tried.push(account);
        }
        Err(read_error(ReadError::Locked))
    }

    /// Works out what importing `opened` would record, without writing anything.
    pub fn plan_import(&self, opened: &Opened) -> Result<ImportPlan> {
        let s = &opened.statement;
        let links: HashMap<String, Option<i64>> = self.store.links()?.into_iter().collect();
        let accounts = self.all_holdings()?;
        let account = |id: i64| accounts.iter().find(|h| h.account.id == id).cloned().expect("links point at accounts");
        let mut routes = Vec::new();
        let mut sums: Vec<(i64, Inr, usize)> = Vec::new();
        for a in &s.accounts {
            let mut row = Vec::new();
            for security in &a.holdings {
                let decided = [a.holding_key(security), a.key()].into_iter().find_map(|k| links.get(&k).map(|l| (k, *l)));
                let to = match decided {
                    None => Destination::Unlinked,
                    Some((_, None)) => Destination::Skip,
                    Some((_, Some(id))) => {
                        match sums.iter_mut().find(|(i, _, _)| *i == id) {
                            Some((_, sum, n)) => {
                                *sum = *sum + security.value;
                                *n += 1;
                            }
                            None => sums.push((id, security.value, 1)),
                        }
                        Destination::Account(account(id))
                    }
                };
                row.push(Route { to, by: decided.map(|(k, _)| k) });
            }
            routes.push(row);
        }
        let mut entries = Vec::new();
        for (id, amount, holdings) in sums {
            let balance = Balance { as_of: s.as_of, amount };
            let problem = self.check_balance(id, &balance).err().map(|e| e.to_string());
            let previous = self.balances(id)?.into_iter().find(|b| b.as_of <= s.as_of);
            entries.push(Recording { account: account(id), balance, holdings, previous, problem });
        }
        let already = self
            .documents()?
            .into_iter()
            .find(|d| d.provider == s.provider.key && d.holder == s.holder && d.statement_date == s.as_of);
        Ok(ImportPlan { routes, entries, already })
    }

    /// What an imported statement held and where each holding went, beside the same holder's
    /// statement before it. Both come from what was kept at import. Statements imported before
    /// newo kept that are read once more from their PDFs, which may need the password.
    pub fn contents(&mut self, id: i64, password: Option<&str>) -> Result<Contents> {
        let d = self.document(id)?;
        self.keep_positions(&d, password)?;
        let before = self
            .documents()?
            .into_iter()
            .filter(|b| b.provider == d.provider && b.holder == d.holder && b.statement_date < d.statement_date)
            .max_by_key(|b| b.statement_date);
        let before = match before {
            None => None,
            Some(b) => Some(match self.keep_positions(&b, password) {
                Ok(()) => Ok((b.statement_date, self.store.positions(b.id)?)),
                Err(e) => Err(e.to_string()),
            }),
        };
        let now = self.store.positions(id)?;
        let accounts = self.all_holdings()?;
        let account = |id: i64| accounts.iter().find(|h| h.account.id == id).cloned().expect("positions point at accounts");
        Ok(contents::contents(d, now, before, account))
    }

    /// What each holder's newest statement held, as kept at import, with nothing to compare with.
    /// One whose holdings aren't kept yet is left out.
    pub fn latest_contents(&self) -> Result<Vec<Contents>> {
        let accounts = self.all_holdings()?;
        let account = |id: i64| accounts.iter().find(|h| h.account.id == id).cloned().expect("positions point at accounts");
        let mut seen = Vec::new();
        let mut latest = Vec::new();
        // Newest first.
        for d in self.documents()? {
            let of = (d.provider.clone(), d.holder.clone());
            if seen.contains(&of) {
                continue;
            }
            seen.push(of);
            let kept = self.store.positions(d.id)?;
            if !kept.is_empty() {
                latest.push(contents::contents(d, kept, None, account));
            }
        }
        Ok(latest)
    }

    /// Reads an imported statement's positions from its PDF, if they weren't kept when it was
    /// imported. They go where the links send them now. A password that is given and opens it is
    /// remembered.
    fn keep_positions(&mut self, d: &Document, password: Option<&str>) -> Result<()> {
        if !self.store.positions(d.id)?.is_empty() {
            return Ok(());
        }
        let opened = self.open_statement(&d.file, password)?;
        let plan = self.plan_import(&opened)?;
        if plan.unlinked() > 0 {
            // Kept as they are now, they would read as left out for good.
            return Err(Error::refused(match plan.unlinked() {
                1 => "One of its holdings is no longer linked to an account. Link it again, then open this.".into(),
                n => format!("{n} of its holdings are no longer linked to an account. Link them again, then open this."),
            }));
        }
        self.store.keep_positions(d.id, &positions(&opened.statement, &plan.routes))?;
        if let Some(p) = &opened.given_password {
            // If the keychain won't have it, it is only asked for again next time.
            let label = format!("newo: {} password for {}", opened.statement.provider.name, d.holder);
            let _ = keychain::save(&keychain_account(&d.provider, &d.holder), &label, p);
        }
        Ok(())
    }

    /// Imports a statement: keeps a copy of the file in the documents folder, records its
    /// positions and the balances they add up to (each replacing any balance on that day), and
    /// remembers a password that was given in the keychain. Refused while
    /// [`ImportPlan::blocker`] says so.
    pub fn import(&mut self, opened: &Opened) -> Result<Imported> {
        let plan = self.plan_import(opened)?;
        if let Some(why) = plan.blocker() {
            return Err(Error::refused(why));
        }
        let dir = self.documents_dir().ok_or_else(|| {
            Error::refused("This database is in memory, so there is nowhere to keep the statement. Import into a database file.")
        })?;
        let s = &opened.statement;
        let holder = s.holder.replace(['/', ':'], "-");
        let file = PathBuf::from(s.as_of.format("%Y").to_string())
            .join(s.provider.key)
            .join(format!("{} {} {holder}.pdf", s.as_of, s.provider.name));
        let kept = dir.join(&file);
        let stored = (|| {
            std::fs::create_dir_all(kept.parent().expect("a file in a folder"))?;
            std::fs::copy(&opened.path, &kept)
        })();
        stored.map_err(|e| Error::Storage(format!("keeping the statement at {}: {e}", kept.display())))?;
        let document = Document {
            id: 0,
            action_id: 0,
            provider: s.provider.key.to_owned(),
            holder: s.holder.clone(),
            statement_date: s.as_of,
            file,
            original_name: opened.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            imported_on: Newo::today(),
            balances: plan.entries.len(),
            total: plan.entries.iter().map(|e| e.balance.amount).sum(),
        };
        let balances: Vec<(i64, Balance)> = plan.entries.iter().map(|e| (e.account.account.id, e.balance)).collect();
        let (id, action_id) = match self.store.import(&document, &balances, &positions(s, &plan.routes)) {
            Ok(ids) => ids,
            Err(e) => {
                let _ = std::fs::remove_file(&kept);
                return Err(e.into());
            }
        };
        let remembered = opened.given_password.as_deref().map(|p| {
            let label = format!("newo: {} password for {}", s.provider.name, s.holder);
            keychain::save(&keychain_account(s.provider.key, &s.holder), &label, p)
        });
        Ok(Imported { document: Document { id, action_id, file: kept, ..document }, entries: plan.entries, remembered })
    }

    /// Every link, by key.
    pub fn links(&self) -> Result<Vec<Link>> {
        let accounts = self.all_holdings()?;
        Ok(self
            .store
            .links()?
            .into_iter()
            .map(|(key, id)| Link { key, account: id.and_then(|id| accounts.iter().find(|h| h.account.id == id).cloned()) })
            .collect())
    }

    /// Sends a demat account (`demat:<id>`) or one holding (`demat:<id>/<ISIN>`) on statements
    /// to an asset account, or (None) leaves it out of imports. A holding's link wins over its
    /// account's.
    pub fn link(&mut self, key: &str, account_id: Option<i64>) -> Result<()> {
        let key = key.trim();
        let well_formed = key.strip_prefix("demat:").is_some_and(|rest| {
            let (id, isin) = match rest.split_once('/') {
                Some((id, isin)) => (id, Some(isin)),
                None => (rest, None),
            };
            !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric()) && isin.is_none_or(cdsl::is_isin)
        });
        if !well_formed {
            return Err(Error::invalid(
                "key",
                format!("{key:?} isn't a link key. They look like demat:<account id> or demat:<account id>/<ISIN>, as `newo import` shows them."),
            ));
        }
        if let Some(id) = account_id {
            let h = self.account(&id.to_string())?;
            if h.account.kind() == Kind::Liability {
                return Err(Error::invalid("account", format!("{} is a liability; statements only hold assets.", h.account.name)));
            }
        }
        Ok(self.store.set_link(key, account_id)?)
    }

    /// Forgets a link, so what it covered is unlinked again.
    pub fn unlink(&mut self, key: &str) -> Result<()> {
        if self.store.remove_link(key.trim())? {
            Ok(())
        } else {
            Err(Error::NotFound(format!("There is no link for {:?}.", key.trim())))
        }
    }

    /// Deletes one dated balance, with any it had replaced, unless it is the account's only one.
    pub fn delete_balance(&mut self, account_id: i64, as_of: NaiveDate) -> Result<()> {
        if !self.balances(account_id)?.iter().any(|b| b.as_of == as_of) {
            return Err(Error::NotFound(format!("No balance recorded on {as_of}.")));
        }
        Ok(self.store.delete_balance(account_id, as_of)?)
    }
}

/// A statement's holdings with the account each goes to, to keep.
fn positions(s: &Statement, routes: &[Vec<Route>]) -> Vec<Kept> {
    let holdings = s.accounts.iter().zip(routes).flat_map(|(a, routes)| a.holdings.iter().zip(routes).map(move |(h, r)| (a, h, r)));
    holdings
        .map(|(a, h, r)| Kept {
            demat_id: a.id.clone(),
            demat_name: a.name.clone(),
            isin: h.isin.clone(),
            name: h.name.clone(),
            units: h.units,
            value: h.value,
            caution: h.caution.map(str::to_owned),
            account: match &r.to {
                Destination::Account(to) => Some(to.account.id),
                Destination::Skip | Destination::Unlinked => None,
            },
        })
        .collect()
}

fn move_to_trash(file: &Path) -> std::result::Result<(), String> {
    if !file.exists() {
        return Ok(());
    }
    let out = std::process::Command::new("/usr/bin/trash").arg(file).output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_owned()) }
}

/// The keychain entry for a provider's statements for one holder.
fn keychain_account(provider: &str, holder: &str) -> String {
    format!("{provider}:{holder}")
}

fn read_error(e: ReadError) -> Error {
    let hints: Vec<String> = PROVIDERS.iter().map(|p| format!("A {} opens with {}.", p.name, p.password_hint)).collect();
    match e {
        ReadError::Locked => Error::invalid("password", format!("This statement is locked. {}", hints.join(" "))),
        ReadError::WrongPassword => {
            Error::invalid("password", format!("That password doesn't open this statement. {}", hints.join(" ")))
        }
        ReadError::Other(why) => Error::refused(why),
    }
}

/// Puts `h` into the group for `of`, starting one if needed, keeping accounts largest first.
fn add_to<T: PartialEq>(groups: &mut Vec<Group<T>>, of: T, h: &Holding) {
    let i = match groups.iter().position(|g| g.of == of) {
        Some(i) => i,
        None => {
            groups.push(Group { of, holdings: Vec::new(), totals: NetWorth::default() });
            groups.len() - 1
        }
    };
    let g = &mut groups[i];
    g.holdings.push(h.clone());
    g.holdings.sort_by_key(|h| std::cmp::Reverse(h.latest.amount));
    g.totals = NetWorth::of(&g.holdings);
}

/// A balance from what was typed: an amount like `1,23,456.50` and a day like `2026-12-01`,
/// which can't be in the future.
pub fn balance(amount: &str, as_of: &str) -> Result<Balance> {
    let amount = Inr::parse(amount).map_err(|e| Error::invalid("amount", e.to_string()))?;
    let as_of = parse_day(as_of)?;
    if as_of > Newo::today() {
        return Err(Error::invalid("as_of", "A balance can't be from the future."));
    }
    Ok(Balance { as_of, amount })
}

/// A day written as `YYYY-MM-DD`.
pub fn parse_day(text: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").map_err(|_| Error::invalid("as_of", "Write the date as YYYY-MM-DD."))
}

/// Calls `on_change` from a background thread: once to begin with, then whenever any other
/// connection (this process's own, the CLI, an agent) commits to the database at `path`. Does
/// nothing for `:memory:`.
pub fn watch(path: &Path, on_change: impl Fn() + Send + 'static) {
    if path.as_os_str() == ":memory:" {
        return;
    }
    let path = path.to_owned();
    std::thread::spawn(move || {
        let Ok(db) = rusqlite::Connection::open(&path) else { return };
        let version = || db.query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0)).ok();
        let mut seen = version();
        on_change();
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let now = version();
            if now != seen {
                seen = now;
                on_change();
            }
        }
    });
}

fn check_draft<'a>(draft: &AccountDraft<'a>) -> Result<AccountInput<'a>> {
    if draft.name.trim().is_empty() {
        return Err(Error::invalid("name", "Give the account a name."));
    }
    let t = draft.account_type;
    if let Some(c) = draft.asset_class.filter(|c| t.asset_class() != Some(*c) && !t.asset_classes().contains(c)) {
        return Err(Error::invalid("asset_class", format!("{} can't be put under {}.", t.label(), c.label())));
    }
    if draft.liquidity.is_some_and(|l| t.liquidity() != Some(l) && !t.liquidities().contains(&l)) {
        return Err(Error::invalid("liquidity", format!("How soon {} could be cash follows from its type.", t.label())));
    }
    let fields = t.fields();
    let mut details = Vec::new();
    for (key, typed) in draft.details {
        let Some(detail) = fields.iter().find(|d| d.key == *key) else {
            let keys: Vec<&str> = fields.iter().map(|d| d.key).collect();
            return Err(Error::refused(format!(
                "{} has no detail {key:?}; it takes {}.",
                t.label(),
                list_or_none(&keys)
            )));
        };
        if typed.trim().is_empty() {
            continue;
        }
        let value = (detail.check)(typed).map_err(|why| Error::invalid(detail.key, why))?;
        details.push((detail.key, value));
    }
    Ok(AccountInput {
        name: draft.name.trim(),
        member_id: draft.owner,
        account_type: t,
        // The usual answer is left to the type.
        chosen_class: draft.asset_class.filter(|c| t.asset_class() != Some(*c)),
        chosen_liquidity: draft.liquidity.filter(|l| t.liquidity() != Some(*l)),
        details,
    })
}

fn list_or_none(items: &[&str]) -> String {
    if items.is_empty() { "none".to_owned() } else { items.join(", ") }
}
