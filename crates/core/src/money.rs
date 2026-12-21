//! Rupee amounts: stored as whole paise, shown in the Indian digit grouping (₹1,23,45,678).

use std::fmt;

/// An amount of Indian rupees, held as paise so sums are exact.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Inr(i64);

impl Inr {
    pub const ZERO: Inr = Inr(0);

    pub fn from_paise(paise: i64) -> Inr {
        Inr(paise)
    }

    pub fn paise(self) -> i64 {
        self.0
    }

    /// Exact rupees with two decimals and no grouping, `-1234.50`: what machines read and write.
    pub fn to_decimal(self) -> String {
        let sign = if self.0 < 0 { "-" } else { "" };
        let p = self.0.unsigned_abs();
        format!("{sign}{}.{:02}", p / 100, p % 100)
    }

    /// What a person would type back in, exactly: `58,23,522` or `58,23,522.50`.
    pub fn to_input(self) -> String {
        let sign = if self.0 < 0 { "-" } else { "" };
        let p = self.0.unsigned_abs();
        match p % 100 {
            0 => format!("{sign}{}", group_indian(p / 100)),
            paise => format!("{sign}{}.{paise:02}", group_indian(p / 100)),
        }
    }

    /// With an explicit sign, for a change: `+₹52,96,845`, `−₹1,200`, `₹0`.
    pub fn signed(self) -> String {
        if self.0 >= 50 { format!("+{self}") } else { self.to_string() }
    }

    /// Short, for an axis or a glance, in lakh and crore: `₹17.6 Cr`, `₹50 L`, `₹8,000`. At most
    /// three significant figures past the unit.
    pub fn compact(self) -> String {
        let sign = if self.0 < 0 { "−" } else { "" };
        let rupees = self.0.unsigned_abs() as f64 / 100.0;
        let (value, unit) = match rupees {
            r if r >= 1e7 => (r / 1e7, " Cr"),
            r if r >= 1e5 => (r / 1e5, " L"),
            _ => return format!("{sign}{}", Inr(self.0.abs())),
        };
        let decimals = if value >= 100.0 { 0 } else if value >= 10.0 { 1 } else { 2 };
        let digits = format!("{value:.decimals$}");
        let digits = if digits.contains('.') { digits.trim_end_matches('0').trim_end_matches('.') } else { &digits };
        format!("{sign}₹{digits}{unit}")
    }

    /// Parses what a person types: `123456`, `1,23,456.50`, `₹ 1,23,456`. Commas and spaces are
    /// ignored wherever they are. Negative amounts are refused: whether money is owed is a
    /// property of the account, not of the number.
    pub fn parse(input: &str) -> Result<Inr, ParseError> {
        let cleaned: String = input
            .trim()
            .trim_start_matches('₹')
            .chars()
            .filter(|c| *c != ',' && !c.is_whitespace())
            .collect();
        if cleaned.is_empty() {
            return Err(ParseError::Empty);
        }
        let (whole, frac) = match cleaned.split_once('.') {
            Some((w, f)) => (w, f),
            None => (cleaned.as_str(), ""),
        };
        let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
        if whole.is_empty() && frac.is_empty() || !digits(whole) || !digits(frac) {
            return Err(ParseError::NotANumber);
        }
        if frac.len() > 2 {
            return Err(ParseError::TooPrecise);
        }
        let rupees: i64 = if whole.is_empty() { 0 } else { whole.parse().map_err(|_| ParseError::TooLarge)? };
        let paise: i64 = format!("{frac:0<2}").parse().map_err(|_| ParseError::NotANumber)?;
        rupees
            .checked_mul(100)
            .and_then(|p| p.checked_add(paise))
            .map(Inr)
            .ok_or(ParseError::TooLarge)
    }
}

impl std::ops::Add for Inr {
    type Output = Inr;
    fn add(self, rhs: Inr) -> Inr {
        Inr(self.0 + rhs.0)
    }
}

impl std::ops::Sub for Inr {
    type Output = Inr;
    fn sub(self, rhs: Inr) -> Inr {
        Inr(self.0 - rhs.0)
    }
}

impl std::iter::Sum for Inr {
    fn sum<I: Iterator<Item = Inr>>(iter: I) -> Inr {
        iter.fold(Inr::ZERO, |a, b| a + b)
    }
}

/// Whole rupees (rounded half away from zero) in lakh/crore grouping: `₹1,23,45,678`, `−₹500`
/// (a true minus sign, as typeset; [`Inr::to_decimal`] is the machine form).
impl fmt::Display for Inr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let rupees = (self.0.unsigned_abs() + 50) / 100;
        let sign = if self.0 < 0 && rupees > 0 { "−" } else { "" };
        write!(f, "{sign}₹{}", group_indian(rupees))
    }
}

/// `12345678` → `1,23,45,678`: the last three digits, then pairs.
pub(crate) fn group_indian(n: u64) -> String {
    let digits = n.to_string();
    if digits.len() <= 3 {
        return digits;
    }
    let (head, last3) = digits.split_at(digits.len() - 3);
    let mut out = String::new();
    for (i, c) in head.chars().enumerate() {
        if i > 0 && (head.len() - i) % 2 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out.push(',');
    out.push_str(last3);
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    Empty,
    NotANumber,
    TooPrecise,
    TooLarge,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ParseError::Empty => "Enter an amount.",
            ParseError::NotANumber => "Use digits only, like 1,25,000 or 1250.50.",
            ParseError::TooPrecise => "At most two digits after the decimal point.",
            ParseError::TooLarge => "That amount is too large.",
        })
    }
}

