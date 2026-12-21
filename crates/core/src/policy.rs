//! Insurance policies: what protects the household rather than what it owns. A policy has no
//! value to count toward net worth; what matters is what it covers, for whom, and when it must be
//! renewed or paid for.

use chrono::NaiveDate;

use crate::household::Member;
use crate::money::Inr;
use crate::{Error, Newo, Result, parse_day};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum PolicyKind {
    #[default]
    /// Hospital bills, for the people it covers: one person, or a family on a floater.
    Health,
    /// A sum paid out if the person it covers dies within the term.
    Term,
    /// A car or two-wheeler: damage to it, and to others.
    Motor,
}

impl PolicyKind {
    pub const ALL: [PolicyKind; 3] = [PolicyKind::Health, PolicyKind::Term, PolicyKind::Motor];

    pub fn key(self) -> &'static str {
        match self {
            PolicyKind::Health => "health",
            PolicyKind::Term => "term",
            PolicyKind::Motor => "motor",
        }
    }

    pub fn from_key(key: &str) -> Option<PolicyKind> {
        PolicyKind::ALL.into_iter().find(|k| k.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            PolicyKind::Health => "Health",
            PolicyKind::Term => "Term life",
            PolicyKind::Motor => "Motor",
        }
    }

    /// What its amount is called: the most it pays.
    pub fn cover_label(self) -> &'static str {
        match self {
            PolicyKind::Health => "Sum insured",
            PolicyKind::Term => "Cover",
            // Insured declared value: what the vehicle is insured for.
            PolicyKind::Motor => "IDV",
        }
    }

    /// What its date is: when it runs out unless renewed, or when the next premium is due.
    pub fn date_label(self) -> &'static str {
        match self {
            PolicyKind::Health | PolicyKind::Motor => "Renews on",
            PolicyKind::Term => "Next premium",
        }
    }

    /// Whether it can cover more than one person. A term policy is on one life, and a motor
    /// policy is in one owner's name.
    pub fn covers_several(self) -> bool {
        self == PolicyKind::Health
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    pub id: i64,
    pub kind: PolicyKind,
    /// What the household calls it, such as `Optima Secure`.
    pub name: String,
    pub insurer: Option<String>,
    pub number: Option<String>,
    /// The people it is for: those insured, the life assured, or the vehicle's owner.
    pub covers: Vec<Member>,
    /// For motor: the vehicle, such as `Creta KA01AB1234`.
    pub vehicle: Option<String>,
    pub sum_insured: Inr,
    /// What it costs a year, if known.
    pub premium: Option<Inr>,
    /// See [`PolicyKind::date_label`]. None: nothing falls due, such as a term policy fully paid.
    pub renews_on: Option<NaiveDate>,
    /// Health cover through an employer, which ends with the job.
    pub employer: bool,
    /// For term: who is paid.
    pub nominee: Option<String>,
    /// The day it was marked as no longer held. It is kept, out of the way.
    pub ended_on: Option<NaiveDate>,
}

/// Where a policy stands against its date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renewal {
    /// The date has passed by this many days.
    Overdue(i64),
    /// Due within [`RENEWAL_NOTICE`] days: in this many (0 is today).
    Soon(i64),
    /// Further off, or nothing falls due.
    Later,
}

/// How many days ahead a renewal counts as coming up.
pub const RENEWAL_NOTICE: i64 = 30;

impl Policy {
    pub fn is_held(&self) -> bool {
        self.ended_on.is_none()
    }

    /// An ended policy never falls due.
    pub fn renewal(&self, today: NaiveDate) -> Renewal {
        let Some(due) = self.renews_on.filter(|_| self.is_held()) else { return Renewal::Later };
        match (due - today).num_days() {
            d if d < 0 => Renewal::Overdue(-d),
            d if d <= RENEWAL_NOTICE => Renewal::Soon(d),
            _ => Renewal::Later,
        }
    }

    /// The people it covers, by name, joined with commas.
    pub fn covers_names(&self) -> String {
        self.covers.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join(", ")
    }
}

/// A policy as typed. Blank text leaves an optional field unset; what doesn't apply to the kind
/// (a vehicle for health, a nominee for motor) is ignored.
pub struct PolicyDraft<'a> {
    pub kind: PolicyKind,
    pub name: &'a str,
    pub insurer: &'a str,
    pub number: &'a str,
    /// Members' names or ids, separated by commas.
    pub covers: &'a str,
    pub vehicle: &'a str,
    pub sum_insured: &'a str,
    pub premium: &'a str,
    /// YYYY-MM-DD.
    pub renews_on: &'a str,
    pub employer: bool,
    pub nominee: &'a str,
}

/// A checked draft, ready to store.
pub(crate) struct PolicyInput {
    pub kind: PolicyKind,
    pub name: String,
    pub insurer: Option<String>,
    pub number: Option<String>,
    pub covers: Vec<i64>,
    pub vehicle: Option<String>,
    pub sum_insured: Inr,
    pub premium: Option<Inr>,
    pub renews_on: Option<NaiveDate>,
    pub employer: bool,
    pub nominee: Option<String>,
}

/// Each person's cover across the policies held: health and life.
#[derive(Clone, Debug)]
pub struct Cover {
    pub member: Member,
    /// The most health policies would pay for this person in a year. A floater's whole sum
    /// counts for each person on it, since any one of them could use it all.
    pub health: Inr,
    pub life: Inr,
}

impl Newo {
    /// Every policy, held ones first, by kind, then by name.
    pub fn policies(&self) -> Result<Vec<Policy>> {
        Ok(self.store.policies()?)
    }

    pub fn policy(&self, id: i64) -> Result<Policy> {
        self.policies()?.into_iter().find(|p| p.id == id).ok_or_else(|| Error::NotFound(format!("There is no policy {id}.")))
    }

    pub fn add_policy(&mut self, draft: &PolicyDraft) -> Result<i64> {
        let input = self.check_policy(draft)?;
        Ok(self.store.add_policy(&input)?)
    }

    /// Replaces everything about a policy but whether it has ended.
    pub fn update_policy(&mut self, id: i64, draft: &PolicyDraft) -> Result<()> {
        self.policy(id)?;
        let input = self.check_policy(draft)?;
        Ok(self.store.update_policy(id, &input)?)
    }

    /// Marks a policy as no longer held, today; it stays on record.
    pub fn end_policy(&mut self, id: i64) -> Result<()> {
        let p = self.policy(id)?;
        if let Some(on) = p.ended_on {
            return Err(Error::refused(format!("{} already ended, on {on}.", p.name)));
        }
        Ok(self.store.set_policy_ended(id, Some(Newo::today()))?)
    }

    /// Moves a policy's date a year on: it was renewed, or the year's premium was paid.
    pub fn renew_policy(&mut self, id: i64) -> Result<NaiveDate> {
        let p = self.policy(id)?;
        if !p.is_held() {
            return Err(Error::refused(format!("{} has ended. Reinstate it first.", p.name)));
        }
        let due = p.renews_on.ok_or_else(|| Error::refused(format!("{} has no date to move on. Edit it to give one.", p.name)))?;
        let next = due.checked_add_months(chrono::Months::new(12)).expect("a year on is a day");
        self.store.set_policy_renews_on(id, next)?;
        Ok(next)
    }

    /// Holds an ended policy again.
    pub fn reinstate_policy(&mut self, id: i64) -> Result<()> {
        let p = self.policy(id)?;
        if p.is_held() {
            return Err(Error::refused(format!("{} is held.", p.name)));
        }
        Ok(self.store.set_policy_ended(id, None)?)
    }

    /// Health and life cover for each member, from the policies held.
    pub fn cover(&self) -> Result<Vec<Cover>> {
        let policies = self.policies()?;
        Ok(self
            .members()?
            .into_iter()
            .map(|member| {
                let mut c = Cover { member, health: Inr::ZERO, life: Inr::ZERO };
                for p in policies.iter().filter(|p| p.is_held() && p.covers.iter().any(|m| m.id == c.member.id)) {
                    match p.kind {
                        PolicyKind::Health => c.health = c.health + p.sum_insured,
                        PolicyKind::Term => c.life = c.life + p.sum_insured,
                        PolicyKind::Motor => {}
                    }
                }
                c
            })
            .collect())
    }

    fn check_policy(&self, d: &PolicyDraft) -> Result<PolicyInput> {
        let given = |s: &str| Some(s.trim().to_owned()).filter(|s| !s.is_empty());
        let name = given(d.name).ok_or_else(|| Error::invalid("name", "Enter a name for the policy."))?;
        let mut covers = Vec::new();
        for who in d.covers.split(',').map(str::trim).filter(|w| !w.is_empty()) {
            let m = self.member(who).map_err(|e| Error::invalid("covers", e.to_string()))?;
            if !covers.contains(&m.id) {
                covers.push(m.id);
            }
        }
        match (covers.len(), d.kind) {
            (0, PolicyKind::Motor) => return Err(Error::invalid("covers", "Enter whose vehicle it is.")),
            (0, _) => return Err(Error::invalid("covers", "Enter who it covers.")),
            (1, _) => {}
            (_, k) if !k.covers_several() => {
                let one = if k == PolicyKind::Term { "A term policy is on one life." } else { "A motor policy is in one person's name." };
                return Err(Error::invalid("covers", one));
            }
            _ => {}
        }
        let vehicle = given(d.vehicle).filter(|_| d.kind == PolicyKind::Motor);
        if d.kind == PolicyKind::Motor && vehicle.is_none() {
            return Err(Error::invalid("vehicle", "Enter the vehicle, such as Creta KA01AB1234."));
        }
        let amount = |text: &str, field: &'static str| -> Result<Option<Inr>> {
            if text.trim().is_empty() {
                return Ok(None);
            }
            let a = Inr::parse(text).map_err(|e| Error::invalid(field, e.to_string()))?;
            if a <= Inr::ZERO {
                return Err(Error::invalid(field, "Enter an amount above zero."));
            }
            Ok(Some(a))
        };
        let sum_insured = amount(d.sum_insured, "sum_insured")?
            .ok_or_else(|| Error::invalid("sum_insured", format!("Enter the {}.", d.kind.cover_label().to_lowercase().replace("idv", "IDV"))))?;
        let premium = amount(d.premium, "premium")?;
        let renews_on = match d.renews_on.trim() {
            "" => None,
            text => Some(parse_day(text).map_err(|_| Error::invalid("renews_on", "Write the date as YYYY-MM-DD."))?),
        };
        Ok(PolicyInput {
            kind: d.kind,
            name,
            insurer: given(d.insurer),
            number: given(d.number),
            covers,
            vehicle,
            sum_insured,
            premium,
            renews_on,
            employer: d.employer && d.kind == PolicyKind::Health,
            nominee: given(d.nominee).filter(|_| d.kind == PolicyKind::Term),
        })
    }
}
