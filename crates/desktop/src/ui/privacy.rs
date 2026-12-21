//! `p`: hide every amount, for when someone else can see the screen.
//!
//! All text goes through [`text`], which masks rupee amounts wherever they appear in it, so a
//! new screen or message can't show one by forgetting to ask.

use std::cell::Cell;

use rune::El;

thread_local! {
    static HIDDEN: Cell<bool> = const { Cell::new(false) };
}

/// Set at the start of each frame, from the state being drawn.
pub(super) fn set_hidden(hidden: bool) {
    HIDDEN.set(hidden);
}

pub(super) fn text(s: impl Into<String>) -> El {
    rune::text(masked(s.into()))
}

/// `s` as it may be shown or read out: with its amounts masked while they are hidden.
pub(super) fn masked(s: String) -> String {
    if HIDDEN.get() { mask(&s) } else { s }
}

/// A number other than rupees that still gives an amount away, such as units held.
pub(super) fn figure(s: String) -> String {
    if HIDDEN.get() { DOTS.to_owned() } else { s }
}

/// Always as many, so they don't tell a lakh from a crore.
const DOTS: &str = "•••••";

/// Replaces each `₹1,23,456.50` (and a `Cr` or `L` after it) with `₹•••••`. Signs stay.
fn mask(s: &str) -> String {
    let mut parts = s.split('₹');
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        out.push('₹');
        let digits = part.find(|c: char| !matches!(c, '0'..='9' | ',' | '.')).unwrap_or(part.len());
        // A comma or full stop at the end belongs to the sentence.
        let amount = part[..digits].trim_end_matches([',', '.']);
        if amount.is_empty() {
            out.push_str(part);
            continue;
        }
        let rest = &part[amount.len()..];
        out.push_str(DOTS);
        out.push_str(rest.strip_prefix(" Cr").or_else(|| rest.strip_prefix(" L")).unwrap_or(rest));
    }
    out
}
