//! Everything newo keeps, as CSV files any spreadsheet opens: so the data is never locked in.
//! Amounts are exact rupees with no grouping (`1234.50`), always positive, beside `kind`; dates
//! are `YYYY-MM-DD`. The full ledger, with every correction, stays in the SQLite file itself.

use std::fs;
use std::path::{Path, PathBuf};

use crate::{Error, Inr, Kind, Newo, Result};

/// What an export wrote.
pub struct Exported {
    pub folder: PathBuf,
    pub files: Vec<&'static str>,
}

impl Newo {
    /// Writes the household into a new folder `newo export YYYY-MM-DD` inside `into`
    /// (with ` 2`, ` 3`… when one of that name is there).
    pub fn export(&self, into: &Path) -> Result<Exported> {
        let folder = free_folder(into, &format!("newo export {}", Newo::today()));
        fs::create_dir_all(&folder).map_err(|e| Error::Storage(format!("Couldn't make {}: {e}", folder.display())))?;

        let mut members = vec![row(["id", "name"])];
        for m in self.members()? {
            members.push(row([m.id.to_string(), m.name]));
        }

        let holdings = self.all_holdings()?;
        let mut accounts =
            vec![row(["id", "name", "owner", "type", "kind", "asset_class", "liquidity", "closed_on", "details"])];
        let mut balances = vec![row(["date", "account_id", "account", "owner", "kind", "amount"])];
        for h in &holdings {
            let a = &h.account;
            let details = self.details(a)?.into_iter().map(|(d, v)| format!("{}={v}", d.key)).collect::<Vec<_>>().join("; ");
            accounts.push(row([
                a.id.to_string(),
                a.name.clone(),
                a.owner.name.clone(),
                a.account_type.key().to_owned(),
                kind(a.kind()).to_owned(),
                a.asset_class().map(|c| c.key()).unwrap_or_default().to_owned(),
                a.liquidity().map(|l| l.key()).unwrap_or_default().to_owned(),
                day(a.closed_on),
                details,
            ]));
            let mut history = self.balances(a.id)?;
            history.sort_by_key(|b| b.as_of);
            for b in history {
                balances.push(row([
                    b.as_of.to_string(),
                    a.id.to_string(),
                    a.name.clone(),
                    a.owner.name.clone(),
                    kind(a.kind()).to_owned(),
                    b.amount.to_decimal(),
                ]));
            }
        }

        let mut net_worth = vec![row(["date", "assets", "liabilities", "net_worth"])];
        for (date, nw) in self.net_worth_over_time()? {
            net_worth.push(row([date.to_string(), nw.assets.to_decimal(), nw.liabilities.to_decimal(), nw.total().to_decimal()]));
        }

        let mut policies = vec![row([
            "id", "kind", "name", "insurer", "number", "covers", "vehicle", "sum_insured", "premium_a_year", "renews_on",
            "through_employer", "nominee", "ended_on",
        ])];
        for p in self.policies()? {
            policies.push(row([
                p.id.to_string(),
                p.kind.key().to_owned(),
                p.name.clone(),
                p.insurer.clone().unwrap_or_default(),
                p.number.clone().unwrap_or_default(),
                p.covers.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join("; "),
                p.vehicle.clone().unwrap_or_default(),
                p.sum_insured.to_decimal(),
                p.premium.map(Inr::to_decimal).unwrap_or_default(),
                day(p.renews_on),
                if p.employer { "yes" } else { "no" }.to_owned(),
                p.nominee.clone().unwrap_or_default(),
                day(p.ended_on),
            ]));
        }

        let files = [
            ("members.csv", members),
            ("accounts.csv", accounts),
            ("balances.csv", balances),
            ("net_worth.csv", net_worth),
            ("policies.csv", policies),
        ];
        for (name, rows) in &files {
            let path = folder.join(name);
            fs::write(&path, rows.concat()).map_err(|e| Error::Storage(format!("Couldn't write {}: {e}", path.display())))?;
        }
        Ok(Exported { folder, files: files.iter().map(|(name, _)| *name).collect() })
    }
}

fn kind(k: Kind) -> &'static str {
    match k {
        Kind::Asset => "asset",
        Kind::Liability => "liability",
    }
}

fn day(d: Option<chrono::NaiveDate>) -> String {
    d.map(|d| d.to_string()).unwrap_or_default()
}

/// One CSV line: fields with a comma, quote or line break are quoted, quotes doubled.
fn row<S: AsRef<str>>(fields: impl IntoIterator<Item = S>) -> String {
    let fields: Vec<String> = fields
        .into_iter()
        .map(|f| {
            let f = f.as_ref();
            if f.contains([',', '"', '\n', '\r']) { format!("\"{}\"", f.replace('"', "\"\"")) } else { f.to_owned() }
        })
        .collect();
    fields.join(",") + "\r\n"
}

fn free_folder(into: &Path, name: &str) -> PathBuf {
    let first = into.join(name);
    if !first.exists() {
        return first;
    }
    (2..).map(|n| into.join(format!("{name} {n}"))).find(|p| !p.exists()).expect("a free name")
}
