//! What an imported statement held, by the account each holding went to, beside the statement
//! before it. Worked out from the positions kept when each was imported.

use std::cmp::Reverse;

use chrono::NaiveDate;

use crate::household::{Document, Holding};
use crate::money::Inr;
use crate::units::Units;

/// A security on an imported statement, as kept: what it was worth and where it went.
pub(crate) struct Kept {
    pub demat_id: String,
    pub demat_name: String,
    pub isin: String,
    pub name: String,
    pub units: Units,
    pub value: Inr,
    /// The statement's warning about the value, if it had one.
    pub caution: Option<String>,
    /// The account its value went into. None: left out.
    pub account: Option<i64>,
}

/// An imported statement's holdings.
pub struct Contents {
    pub document: Document,
    /// What its holdings add up to, without the ones left out.
    pub total: Change,
    /// The day of the statement it is compared with: the same holder's one before it. None: this
    /// is the first. Err: why that one couldn't be read.
    pub since: Option<Result<NaiveDate, String>>,
    /// Largest first, with what is left out last.
    pub groups: Vec<Contained>,
}

/// Everything on a statement that went to one place.
pub struct Contained {
    /// None: left out of the import.
    pub account: Option<Holding>,
    pub total: Change,
    /// Largest first; what is no longer held comes last.
    pub positions: Vec<Position>,
}

/// One security on a statement, or on the one before and gone from this one.
pub struct Position {
    pub isin: String,
    pub name: String,
    pub units: Units,
    /// Units on the statement before, zero when it wasn't held. None: nothing to compare with.
    pub units_before: Option<Units>,
    pub value: Change,
    pub caution: Option<String>,
}

/// An amount, and what it was on the statement before if there is one to compare with.
#[derive(Clone, Copy, Default)]
pub struct Change {
    pub now: Inr,
    pub before: Option<Inr>,
}

impl Change {
    pub fn by(&self) -> Option<Inr> {
        self.before.map(|b| self.now - b)
    }

    fn add(&mut self, other: Change) {
        self.now = self.now + other.now;
        self.before = self.before.zip(other.before).map(|(a, b)| a + b);
    }
}

/// `before`: the day and positions of the statement to compare with, or why there are none.
pub(crate) fn contents(
    document: Document,
    now: Vec<Kept>,
    before: Option<Result<(NaiveDate, Vec<Kept>), String>>,
    account: impl Fn(i64) -> Holding,
) -> Contents {
    let since = before.as_ref().map(|b| b.as_ref().map(|(day, _)| *day).map_err(Clone::clone));
    let before = before.and_then(Result::ok).map(|(_, kept)| kept);
    let compared = before.is_some();
    let nothing = Change { now: Inr::ZERO, before: compared.then_some(Inr::ZERO) };
    let mut groups: Vec<Contained> = Vec::new();
    let earlier = before.into_iter().flatten().map(|k| (false, k));
    for (is_now, kept) in earlier.chain(now.into_iter().map(|k| (true, k))) {
        let g = match groups.iter().position(|g| g.account.as_ref().map(|h| h.account.id) == kept.account) {
            Some(g) => &mut groups[g],
            None => {
                groups.push(Contained { account: kept.account.map(&account), total: nothing, positions: Vec::new() });
                groups.last_mut().expect("just added")
            }
        };
        // The same security in two demat accounts is one position.
        let p = match g.positions.iter().position(|p| p.isin == kept.isin) {
            Some(p) => &mut g.positions[p],
            None => {
                g.positions.push(Position {
                    isin: kept.isin,
                    name: String::new(),
                    units: Units::ZERO,
                    units_before: compared.then_some(Units::ZERO),
                    value: nothing,
                    caution: None,
                });
                g.positions.last_mut().expect("just added")
            }
        };
        p.name = kept.name;
        if is_now {
            p.units = p.units + kept.units;
            p.value.now = p.value.now + kept.value;
            p.caution = kept.caution;
        } else {
            p.units_before = p.units_before.map(|u| u + kept.units);
            p.value.before = p.value.before.map(|v| v + kept.value);
        }
    }
    let mut total = nothing;
    for g in &mut groups {
        // Statements go on listing a matured security for a while, at nothing.
        g.positions.retain(|p| {
            p.units != Units::ZERO || p.value.now != Inr::ZERO || p.units_before.is_some_and(|u| u != Units::ZERO)
        });
        g.positions.sort_by(|a, b| (Reverse(a.value.now), &a.name).cmp(&(Reverse(b.value.now), &b.name)));
        g.positions.iter().for_each(|p| g.total.add(p.value));
        if g.account.is_some() {
            total.add(g.total);
        }
    }
    groups.retain(|g| !g.positions.is_empty());
    groups.sort_by_key(|g| (g.account.is_none(), Reverse(g.total.now)));
    Contents { document, total, since, groups }
}
