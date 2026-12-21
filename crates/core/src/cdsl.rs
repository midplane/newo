//! The CDSL e-CAS: one statement for every demat account under a PAN, at CDSL and at NSDL.
//!
//! Each demat account starts with a `DP Name : … BO ID : …` line. Its holdings table follows a
//! `HOLDING STATEMENT AS ON` line and ends at `Portfolio Value … as on …`, which gives its total.
//! A holding's row starts with its ISIN and ends with seven number columns (current, frozen,
//! pledged, pledge-setup and free balances, price, value); its name wraps over lines above and
//! below that row. What is read is checked against the statement's own totals.

use chrono::NaiveDate;

use crate::money::Inr;
use crate::units::Units;
use crate::statement::{Line, Provider, Security, Statement, StatementAccount};

/// The marks the statement puts after an ISIN, and what they mean.
const CAUTIONS: &[(&str, &str)] = &[
    ("!!", "Valued at face value: no market price was available."),
    ("##", "Unlisted, and defaulted in redemption."),
    ("@@", "Listed, and defaulted in redemption."),
    ("**", "Under liquidation or winding up."),
    ("$$", "Referred to BIFR."),
];

/// The number columns that end a holding's row.
const NUMBER_COLUMNS: usize = 7;

/// How far (in points) a wrapped name line may sit above or below its ISIN's row.
const NAME_REACH: f32 = 16.0;

pub(crate) fn recognise(lines: &[Line]) -> bool {
    let has = |s: &str| lines.iter().take(60).any(|l| l.text().contains(s));
    has("Central Depository Services (India) Limited") && has("CONSOLIDATED ACCOUNT STATEMENT")
}

/// A holding's row while the statement is being read.
struct Row {
    account: usize,
    page: u32,
    y: f32,
    /// Where its number columns start; name words sit left of this.
    numbers_x: f32,
    security: Security,
    /// `(y, x, word)` of its name, wherever it wrapped.
    name: Vec<(f32, f32, String)>,
}

pub(crate) fn read(provider: &'static Provider, lines: &[Line]) -> Result<Statement, String> {
    let texts: Vec<String> = lines.iter().map(Line::text).collect();
    let as_of = texts
        .iter()
        .find_map(|t| {
            let rest = t.split("Statement for the period from").nth(1)?;
            NaiveDate::parse_from_str(rest.split_whitespace().last()?, "%d-%b-%Y").ok()
        })
        .ok_or("it doesn't say which period it is for")?;
    let holder = texts
        .iter()
        .find_map(|t| t.split_once("( PAN :").map(|(name, _)| name.trim().to_owned()))
        .filter(|n| !n.is_empty())
        .ok_or("it doesn't name its holder")?;
    let grand_total = lines
        .iter()
        .zip(&texts)
        .find(|(_, t)| t.contains("Total Portfolio Value across investments"))
        .and_then(|(l, _)| amount_before_as_on(l))
        .ok_or("it has no total portfolio value")?;

    let mut accounts: Vec<StatementAccount> = Vec::new();
    let mut valued: Vec<bool> = Vec::new();
    let mut rows: Vec<Row> = Vec::new();
    let mut loose: Vec<(usize, u32, f32, f32, String)> = Vec::new();
    let mut in_holdings = false;
    for (line, text) in lines.iter().zip(&texts) {
        if let Some((name, id)) = demat_header(text) {
            accounts.push(StatementAccount { name, id, total: Inr::ZERO, holdings: Vec::new() });
            valued.push(false);
            in_holdings = false;
            continue;
        }
        if let Some(rest) = text.split("HOLDING STATEMENT AS ON").nth(1) {
            in_holdings = !text.contains("Other Details");
            let day = rest.split_whitespace().next().and_then(|d| NaiveDate::parse_from_str(d, "%d-%m-%Y").ok());
            if in_holdings && day != Some(as_of) {
                return Err(format!("its holdings are valued on {} but its period ends on {as_of}", rest.trim()));
            }
            continue;
        }
        if text.contains("STATEMENT OF TRANSACTIONS") {
            in_holdings = false;
            continue;
        }
        if text.starts_with("Portfolio Value") {
            let (Some(account), Some(total)) = (accounts.last_mut(), amount_before_as_on(line)) else {
                return Err(format!("it has a portfolio value it couldn't place: {text}"));
            };
            account.total = total;
            *valued.last_mut().expect("one per account") = true;
            in_holdings = false;
            continue;
        }
        let Some(account) = accounts.len().checked_sub(1).filter(|_| in_holdings) else { continue };
        match row(account, line)? {
            Some(r) => rows.push(r),
            None => loose.extend(
                line.words
                    .iter()
                    .filter(|w| w.x > 40.0)
                    .map(|w| (account, line.page, line.y, w.x, w.text.clone())),
            ),
        }
    }

    // A wrapped name line, or a mark set a little off its ISIN's line, belongs to the nearest
    // row of its account above or below it.
    for (account, page, y, x, word) in loose {
        let nearest = rows
            .iter_mut()
            .filter(|r| r.account == account && r.page == page && (r.y - y).abs() <= NAME_REACH && x < r.numbers_x - 1.0)
            .min_by(|a, b| (a.y - y).abs().partial_cmp(&(b.y - y).abs()).expect("positions are numbers"));
        let Some(r) = nearest else { continue };
        match caution(&word) {
            Some(mark) => r.security.caution = r.security.caution.or(Some(mark)),
            None => r.name.push((y, x, word)),
        }
    }
    for mut r in rows {
        r.name.sort_by(|a, b| (a.0, a.1).partial_cmp(&(b.0, b.1)).expect("positions are numbers"));
        r.security.name = tidy_name(&r.security.isin, &join_name(&r.name));
        accounts[r.account].holdings.push(r.security);
    }

    for (account, valued) in accounts.iter().zip(&valued) {
        if account.holdings.is_empty() {
            continue;
        }
        if !valued {
            return Err(format!("{} has holdings but no portfolio value", account.name));
        }
        let sum: Inr = account.holdings.iter().map(|s| s.value).sum();
        if sum != account.total {
            return Err(format!("the holdings in {} add up to {sum}, but it says {}", account.name, account.total));
        }
    }
    let sum: Inr = accounts.iter().map(|a| a.total).sum();
    if sum != grand_total {
        return Err(format!(
            "its demat accounts add up to {sum}, but its total is {grand_total}. It may also hold mutual fund folios, which newo doesn't read yet"
        ));
    }
    Ok(Statement { provider, as_of, holder, accounts })
}

/// `(participant, account id)` from a `DP Name : X  BO ID : 1234…` (or `DPID : IN…`) line.
fn demat_header(text: &str) -> Option<(String, String)> {
    let rest = text.strip_prefix("DP Name :")?;
    let (name, id) = rest.split_once("BO ID :").or_else(|| rest.split_once("DPID :"))?;
    let id = id.split_whitespace().next()?;
    Some((name.trim().to_owned(), id.to_owned()))
}

/// A holding's row: a line that starts with an ISIN and ends with its number columns.
fn row(account: usize, line: &Line) -> Result<Option<Row>, String> {
    let words = &line.words;
    let Some(first) = words.first().filter(|w| w.x < 40.0 && w.text.len() >= 12 && is_isin(&w.text[..12])) else {
        return Ok(None);
    };
    let isin = first.text[..12].to_owned();
    let mut mark = caution(&first.text[12..]);
    let mut name_from = 1;
    if mark.is_none() && let Some(m) = words.get(1).and_then(|w| caution(&w.text)) {
        mark = Some(m);
        name_from = 2;
    }
    let numbers_from = words.len().checked_sub(NUMBER_COLUMNS).filter(|&i| i >= name_from);
    let Some(numbers_from) = numbers_from.filter(|&i| words[i..].iter().all(|w| is_number(&w.text))) else {
        return Err(format!("the row for {isin} doesn't have the columns it should"));
    };
    let value = Inr::parse(&words[words.len() - 1].text).map_err(|_| format!("the value of {isin} isn't a number"))?;
    let units = Units::parse(&words[numbers_from].text).ok_or_else(|| format!("the units of {isin} aren't a number"))?;
    Ok(Some(Row {
        account,
        page: line.page,
        y: line.y,
        numbers_x: words[numbers_from].x,
        name: words[name_from..numbers_from].iter().map(|w| (line.y, w.x, w.text.clone())).collect(),
        security: Security { isin, name: String::new(), units, value, caution: mark },
    }))
}

/// The amount just before `as on <date>` at the end of a line.
fn amount_before_as_on(line: &Line) -> Option<Inr> {
    let words = &line.words;
    let at = words.windows(2).position(|w| w[0].text == "as" && w[1].text == "on")?;
    Inr::parse(&words.get(at.checked_sub(1)?)?.text).ok()
}

/// A name's words in reading order. A word that ends a line with a hyphen joins the next.
fn join_name(words: &[(f32, f32, String)]) -> String {
    let mut name = String::new();
    let mut last_y = None;
    for (y, _, word) in words {
        let hyphen_break = last_y.is_some_and(|l| l != *y) && name.len() > 1 && name.ends_with('-') && !name.ends_with(" -");
        if !name.is_empty() && !hyphen_break {
            name.push(' ');
        }
        name.push_str(word);
        last_y = Some(*y);
    }
    name
}

/// The part of a name that tells holdings apart. CDSL writes `issuer # security`: for a share
/// that is the issuer (`HDFC BANK LIMITED # NEW EQUITY SHARES…`), for a fund the scheme after
/// the fund house (`UTI AMC LTD # UTI MF-UTI NIFTY 50…`), for a government security the issue
/// without its loan code (`GOVT OF INDIA#2.5% SGB 2019-20…-LOAN CODE 22506…`).
fn tidy_name(isin: &str, name: &str) -> String {
    let Some((issuer, security)) = name.split_once('#') else { return name.to_owned() };
    let tidy = if isin.starts_with("INE") {
        issuer
    } else {
        let scheme = security.split_once(" MF").and_then(|(_, rest)| rest.trim_start().strip_prefix('-'));
        let security = scheme.unwrap_or(security);
        security.split("LOAN CODE").next().unwrap_or(security)
    };
    let tidy = tidy.trim().trim_end_matches('-').trim_end();
    if tidy.is_empty() { name.to_owned() } else { tidy.to_owned() }
}

fn caution(mark: &str) -> Option<&'static str> {
    CAUTIONS.iter().find(|(m, _)| *m == mark).map(|(_, meaning)| *meaning)
}

/// `IN` and ten capital letters or digits.
pub(crate) fn is_isin(s: &str) -> bool {
    s.len() == 12 && s.starts_with("IN") && s.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// A number column: digits with commas and a point, or `--` for none.
fn is_number(s: &str) -> bool {
    s == "--" || (s.bytes().any(|b| b.is_ascii_digit()) && s.bytes().all(|b| b.is_ascii_digit() || b == b',' || b == b'.'))
}
