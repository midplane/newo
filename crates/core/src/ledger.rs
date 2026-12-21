//! The ledger: balances are never overwritten or erased. Each change is an action that adds
//! entries, or voids ones an earlier action added, and undoing it only marks the action undone.
//! What counts for an account on a day is the latest entry still standing.

use std::fmt;

use chrono::{DateTime, Local, NaiveDate};

use crate::household::{Account, Balance, Document};
use crate::money::Inr;
use crate::statement::PROVIDERS;
use crate::{Error, Newo, Result, move_to_trash};

/// One entry in an account's ledger.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub balance: Balance,
    /// The [`Provider`](crate::Provider) key of the statement it came from. None: typed in.
    pub provider: Option<String>,
    /// When it was recorded. None: before newo kept track.
    pub recorded_at: Option<DateTime<Local>>,
    pub standing: Standing,
}

/// Whether an entry counts, or what became of it and when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// It is the account's balance on its day.
    Counts,
    /// A later entry took its place.
    Replaced,
    Deleted(DateTime<Local>),
    /// What recorded it was undone.
    Undone(DateTime<Local>),
}

/// The last change to the balances, which can be undone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub id: i64,
    pub at: DateTime<Local>,
    pub did: Did,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Did {
    Record { account: Account, balance: Balance, replaced: Option<Inr> },
    Edit { account: Account, was: Balance, now: Balance },
    Delete { account: Account, balance: Balance },
    Import(Document),
}

impl Did {
    pub fn key(&self) -> &'static str {
        match self {
            Did::Record { .. } => "record",
            Did::Edit { .. } => "edit",
            Did::Delete { .. } => "delete",
            Did::Import(_) => "import",
        }
    }
}

/// `recorded ₹4,20,000 for HDFC Savings (Asha) as of 20 Dec 2026`.
impl fmt::Display for Did {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = |a: &Account| format!("{} ({})", a.name, a.owner.name);
        let day = |d: NaiveDate| d.format("%-d %b %Y");
        match self {
            Did::Record { account, balance, replaced } => {
                write!(f, "recorded {} for {} as of {}", balance.amount, name(account), day(balance.as_of))?;
                replaced.map_or(Ok(()), |r| write!(f, ", replacing {r}"))
            }
            Did::Edit { account, was, now } if was.as_of == now.as_of => {
                write!(f, "changed {} on {} from {} to {}", name(account), day(was.as_of), was.amount, now.amount)
            }
            Did::Edit { account, was, now } => write!(
                f,
                "changed {} from {} on {} to {} on {}",
                name(account), was.amount, day(was.as_of), now.amount, day(now.as_of)
            ),
            Did::Delete { account, balance } => {
                write!(f, "deleted {} for {} on {}", balance.amount, name(account), day(balance.as_of))
            }
            Did::Import(d) => {
                let provider = PROVIDERS.iter().find(|p| p.key == d.provider).map_or(d.provider.as_str(), |p| p.name);
                write!(f, "imported the {provider} of {}", day(d.statement_date))
            }
        }
    }
}

/// What undoing an import did.
pub struct Undone {
    /// The statement as it was, with how many balances counted from it.
    pub document: Document,
    /// Why its PDF is still in the documents folder, if it couldn't be moved to the Trash.
    pub left_behind: Option<String>,
}

impl Newo {
    /// Everything ever recorded for an account, newest day first and the latest entry on a day
    /// before the ones it replaced.
    pub fn ledger(&self, account_id: i64) -> Result<Vec<Entry>> {
        Ok(self.store.ledger(account_id)?)
    }

    /// The last change to any balance that hasn't been undone: recording, editing or deleting
    /// one, or importing a statement. An account's opening balance isn't one.
    pub fn last_action(&self) -> Result<Option<Action>> {
        let Some((id, at, kind)) = self.store.last_action()? else { return Ok(None) };
        let (added, voided) = self.store.touched(id)?;
        let account = |id: i64| self.account(&id.to_string()).map(|h| h.account);
        let did = match (kind.as_str(), added.first(), voided.first()) {
            ("import", ..) => {
                let documents = self.documents()?;
                let Some(d) = documents.into_iter().find(|d| d.action_id == id) else { return Ok(None) };
                Did::Import(d)
            }
            ("edit", Some((a, now)), Some((_, was))) => Did::Edit { account: account(*a)?, was: *was, now: *now },
            ("delete", _, Some((a, b))) => Did::Delete { account: account(*a)?, balance: *b },
            ("record", Some((a, b)), _) => {
                Did::Record { account: account(*a)?, balance: *b, replaced: self.store.replaced_by(id)? }
            }
            _ => return Err(Error::Storage(format!("action {id} ({kind}) has no entries"))),
        };
        Ok(Some(Action { id, at, did }))
    }

    /// Undoes the last action, which must be the one numbered `id`: if something changed since
    /// it was looked up, nothing is undone. What it replaced or deleted counts again. An
    /// import's PDF goes to the Trash; returns why, if it couldn't.
    pub fn undo(&mut self, id: i64) -> Result<Option<String>> {
        let last = self.last_action()?.ok_or_else(|| Error::refused("There is nothing to undo."))?;
        if last.id != id {
            return Err(Error::refused(format!("That isn't the last change any more. The last one {}.", last.did)));
        }
        self.store.undo(id)?;
        Ok(match last.did {
            Did::Import(d) => move_to_trash(&d.file).err(),
            _ => None,
        })
    }

    /// Undoes an import, last change or not: the balances it recorded no longer count, the ones
    /// it had replaced count again, and newo's copy of the PDF goes to the Trash. Balances
    /// changed by hand since stay, and so do links, so it can be imported again.
    pub fn undo_import(&mut self, document_id: i64) -> Result<Undone> {
        let document = self.document(document_id)?;
        self.store.undo(document.action_id)?;
        let left_behind = move_to_trash(&document.file).err();
        Ok(Undone { document, left_behind })
    }
}
