//! The household's members, their accounts, and what each account was worth on a given day.

use chrono::NaiveDate;

use crate::account_type::AccountType;
use crate::money::Inr;

/// Whether an account adds to net worth or takes away from it. Balances are always entered as
/// positive amounts; the kind, which follows from the account's type, decides the sign.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Asset,
    Liability,
}

/// Where an asset's money sits, in the usual classes for an Indian household.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AssetClass {
    Equity,
    Debt,
    /// Funds that mix equity and debt, like NPS on its default choice.
    Hybrid,
    RealEstate,
    Gold,
    Cash,
    Other,
}

impl AssetClass {
    pub const ALL: [AssetClass; 7] = [
        AssetClass::Equity,
        AssetClass::Debt,
        AssetClass::Hybrid,
        AssetClass::RealEstate,
        AssetClass::Gold,
        AssetClass::Cash,
        AssetClass::Other,
    ];

    pub fn key(self) -> &'static str {
        match self {
            AssetClass::Equity => "equity",
            AssetClass::Debt => "debt",
            AssetClass::Hybrid => "hybrid",
            AssetClass::RealEstate => "real_estate",
            AssetClass::Gold => "gold",
            AssetClass::Cash => "cash",
            AssetClass::Other => "other",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AssetClass::Equity => "Equity",
            AssetClass::Debt => "Debt",
            AssetClass::Hybrid => "Hybrid",
            AssetClass::RealEstate => "Real estate",
            AssetClass::Gold => "Gold",
            AssetClass::Cash => "Cash & bank",
            AssetClass::Other => "Other",
        }
    }

    pub fn from_key(key: &str) -> Option<AssetClass> {
        AssetClass::ALL.into_iter().find(|c| c.key() == key)
    }
}

/// How soon an asset could be money in the bank, if it had to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Liquidity {
    Week,
    Year,
    /// Locked in by its rules, or no telling when.
    Longer,
}

impl Liquidity {
    pub const ALL: [Liquidity; 3] = [Liquidity::Week, Liquidity::Year, Liquidity::Longer];

    pub fn key(self) -> &'static str {
        match self {
            Liquidity::Week => "week",
            Liquidity::Year => "year",
            Liquidity::Longer => "longer",
        }
    }

    pub fn from_key(key: &str) -> Option<Liquidity> {
        Liquidity::ALL.into_iter().find(|l| l.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Liquidity::Week => "Within a week",
            Liquidity::Year => "Within a year",
            Liquidity::Longer => "Over a year",
        }
    }
}

/// A person (or an HUF) in the household who owns accounts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub id: i64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub owner: Member,
    pub account_type: AccountType,
    /// The class it is really in, when that isn't its type's usual one.
    pub chosen_class: Option<AssetClass>,
    /// How soon it would be cash, when that isn't its type's usual answer.
    pub chosen_liquidity: Option<Liquidity>,
    /// The day it was closed: it counts through that day and not after. Its history stays.
    pub closed_on: Option<NaiveDate>,
}

impl Account {
    pub fn kind(&self) -> Kind {
        self.account_type.kind()
    }

    /// Where its money sits; None for liabilities.
    pub fn asset_class(&self) -> Option<AssetClass> {
        self.chosen_class.or(self.account_type.asset_class())
    }

    /// How soon it could be money in the bank; None for liabilities.
    pub fn liquidity(&self) -> Option<Liquidity> {
        self.chosen_liquidity.or(self.account_type.liquidity())
    }

    pub fn is_open(&self) -> bool {
        self.closed_on.is_none()
    }
}

/// What an account was worth on a day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Balance {
    pub as_of: NaiveDate,
    pub amount: Inr,
}

/// An account with its most recent balance. Every account is created with an opening balance and
/// its last balance can't be deleted, so there always is one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holding {
    pub account: Account,
    pub latest: Balance,
}

impl Holding {
    /// Whether it is time for a new balance: the latest is older than its type stays current for.
    /// A closed account never is.
    pub fn is_due(&self, today: NaiveDate) -> bool {
        self.account.is_open() && (today - self.latest.as_of).num_days() > self.account.account_type.current_for()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NetWorth {
    pub assets: Inr,
    pub liabilities: Inr,
}

impl NetWorth {
    /// Today's totals over the open accounts among `holdings`; closed ones count for nothing.
    pub fn of(holdings: &[Holding]) -> NetWorth {
        NetWorth::sum(holdings.iter().filter(|h| h.account.is_open()).map(|h| (h.account.kind(), h.latest)))
    }

    /// Totals over balances, each counted as an asset or a liability.
    pub(crate) fn sum(balances: impl Iterator<Item = (Kind, Balance)>) -> NetWorth {
        let mut nw = NetWorth::default();
        for (kind, b) in balances {
            match kind {
                Kind::Asset => nw.assets = nw.assets + b.amount,
                Kind::Liability => nw.liabilities = nw.liabilities + b.amount,
            }
        }
        nw
    }

    pub fn total(self) -> Inr {
        self.assets - self.liabilities
    }
}

/// What the household's assets are made of, and whose they are. Only open accounts count.
#[derive(Clone, Debug, Default)]
pub struct Allocation {
    /// Every asset class that holds something, largest first; liabilities are in none.
    pub classes: Vec<Group<AssetClass>>,
    /// The same assets by how soon they could be money in the bank, soonest first.
    pub liquidity: Vec<Group<Liquidity>>,
    /// Every member with an open account, largest net worth first; liabilities net off.
    pub members: Vec<Group<Member>>,
    /// Every type of account in use: assets, largest first, then what is owed, largest first.
    pub types: Vec<Group<AccountType>>,
    pub net_worth: NetWorth,
}

/// One slice of the allocation: its accounts, largest first, and their totals.
#[derive(Clone, Debug)]
pub struct Group<T> {
    pub of: T,
    pub holdings: Vec<Holding>,
    pub totals: NetWorth,
}

/// `part` as a fraction of `whole`; None when the whole is zero or less.
pub fn share(part: Inr, whole: Inr) -> Option<f64> {
    (whole > Inr::ZERO).then(|| part.paise() as f64 / whole.paise() as f64)
}

/// `part` of `whole` as a whole percent, `64%` or `−17%` (a true minus), or `<1%` when it
/// rounds to nothing. Empty when there is no share to give. Shares of net worth can pass 100%
/// when some member's net worth is negative.
pub fn share_label(part: Inr, whole: Inr) -> String {
    match share(part, whole) {
        Some(f) if f > 0.0 && f < 0.005 => "<1%".to_owned(),
        Some(f) if f <= -0.005 => format!("−{:.0}%", -f * 100.0),
        Some(f) => format!("{:.0}%", f.max(0.0) * 100.0),
        None => String::new(),
    }
}

/// A statement that was imported, kept as a file in the documents folder next to the database.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub id: i64,
    /// The [`Provider`](crate::Provider) key, such as `cdsl`.
    pub provider: String,
    /// The first holder, as the statement names them.
    pub holder: String,
    /// The day its balances are from.
    pub statement_date: NaiveDate,
    /// Where it is kept: relative to the documents folder as stored, absolute from [`crate::Newo::documents`].
    pub file: std::path::PathBuf,
    /// The file's name when it was imported.
    pub original_name: String,
    pub imported_on: NaiveDate,
    /// The action that imported it, which undoing the import undoes.
    pub action_id: i64,
    /// How many balances still come from it.
    pub balances: usize,
    /// What those balances add up to.
    pub total: Inr,
}
