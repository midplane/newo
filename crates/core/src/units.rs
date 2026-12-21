//! Units of a security, exact, as [`Inr`](crate::Inr) is for money.

use std::fmt;

use crate::money::group_indian;

/// How many units of a security, exact to six decimals (funds are dealt in three or four).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Units(i64);

impl Units {
    pub const ZERO: Units = Units(0);

    /// Reads units as a statement writes them, such as `5,079.410`. `--` is none: the
    /// security has matured or gone.
    pub(crate) fn parse(written: &str) -> Option<Units> {
        let written = written.replace(',', "");
        if written.chars().all(|c| c == '-') {
            return Some(Units::ZERO);
        }
        let (whole, frac) = written.split_once('.').unwrap_or((&written, ""));
        if frac.len() > 6 || !frac.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let whole: i64 = whole.parse().ok()?;
        let frac: i64 = format!("{frac:0<6}").parse().ok()?;
        whole.checked_mul(1_000_000)?.checked_add(frac).map(Units)
    }

    pub(crate) const fn from_millionths(n: i64) -> Units {
        Units(n)
    }

    pub(crate) const fn millionths(self) -> i64 {
        self.0
    }

    /// Plain digits, for machines: `53735.054`.
    pub fn to_decimal(self) -> String {
        self.to_string().replace(',', "").replace('−', "-")
    }

    /// With an explicit sign, for a change: `+50`, `−12.5`.
    pub fn signed(self) -> String {
        if self.0 > 0 { format!("+{self}") } else { self.to_string() }
    }
}

impl std::ops::Add for Units {
    type Output = Units;
    fn add(self, rhs: Units) -> Units {
        Units(self.0 + rhs.0)
    }
}

impl std::ops::Sub for Units {
    type Output = Units;
    fn sub(self, rhs: Units) -> Units {
        Units(self.0 - rhs.0)
    }
}

/// Grouped like rupees, without trailing zeros: `53,735.054`.
impl fmt::Display for Units {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "−" } else { "" };
        let n = self.0.unsigned_abs();
        let frac = format!("{:06}", n % 1_000_000);
        let frac = frac.trim_end_matches('0');
        let point = if frac.is_empty() { "" } else { "." };
        write!(f, "{sign}{}{point}{frac}", group_indian(n / 1_000_000))
    }
}
