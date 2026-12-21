//! Statements from providers: who sends them, how to get one, and reading one into holdings.
//!
//! A statement is read from the words of its PDF and where they sit on the page, as Poppler's
//! `pdftotext -tsv` gives them. [`words`] is the only place that knows about Poppler.

use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;

use chrono::NaiveDate;

use crate::cdsl;
use crate::money::Inr;
use crate::units::Units;

/// Someone who sends statements that newo can read.
pub struct Provider {
    pub key: &'static str,
    pub name: &'static str,
    /// How to get a statement, for someone who has never fetched one.
    pub how_to_get: &'static str,
    /// What opens the file, which comes locked.
    pub password_hint: &'static str,
    recognise: fn(&[Line]) -> bool,
    read: fn(&'static Provider, &[Line]) -> Result<Statement, String>,
}

pub const CDSL: Provider = Provider {
    key: "cdsl",
    name: "CDSL e-CAS",
    how_to_get: "CDSL emails this Consolidated Account Statement every month there is a transaction \
        in a demat account under your PAN (every six months otherwise), to the email your broker has. \
        For one now: cdslindia.com → CAS, enter your PAN and a 16-digit demat (BO) ID, and pick the \
        period. It covers every demat account under your PAN, at CDSL and at NSDL.",
    password_hint: "the first holder's PAN, in capitals",
    recognise: cdsl::recognise,
    read: cdsl::read,
};

/// Every provider newo reads, in the order to show them.
pub const PROVIDERS: &[&Provider] = &[&CDSL];

/// What a statement says: who it is for, and what each of their accounts held on a day.
pub struct Statement {
    pub provider: &'static Provider,
    /// The day its holdings are valued on.
    pub as_of: NaiveDate,
    /// The first holder, as the statement names them.
    pub holder: String,
    pub accounts: Vec<StatementAccount>,
}

/// A demat account on a statement.
pub struct StatementAccount {
    /// The depository participant (broker or bank) it is held with.
    pub name: String,
    /// The 16-character BO ID (CDSL), or DP ID and client ID (NSDL).
    pub id: String,
    pub total: Inr,
    pub holdings: Vec<Security>,
}

impl StatementAccount {
    /// The key a link for the whole account is stored under.
    pub fn key(&self) -> String {
        format!("demat:{}", self.id)
    }

    /// The key a link for one of its holdings is stored under; it wins over the account's.
    pub fn holding_key(&self, security: &Security) -> String {
        format!("demat:{}/{}", self.id, security.isin)
    }
}

/// One security held in a demat account.
pub struct Security {
    pub isin: String,
    pub name: String,
    pub units: Units,
    pub value: Inr,
    /// The statement's warning about the value, if it has one.
    pub caution: Option<&'static str>,
}

/// Why a statement couldn't be read.
pub(crate) enum ReadError {
    /// It is locked and no password was given.
    Locked,
    /// The password given doesn't open it.
    WrongPassword,
    /// Anything else, in words for the person importing.
    Other(String),
}

/// A word of a PDF and where it sits: `x` and `y` from the page's top left, in points.
pub(crate) struct Word {
    pub page: u32,
    pub x: f32,
    pub y: f32,
    pub text: String,
}

/// Words that sit on one baseline of a page, left to right.
pub(crate) struct Line {
    pub page: u32,
    pub y: f32,
    pub words: Vec<Word>,
}

impl Line {
    pub fn text(&self) -> String {
        self.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
    }
}

/// Reads the statement at `path`, opening it with `password` when it is locked.
pub(crate) fn read(path: &Path, password: Option<&str>) -> Result<Statement, ReadError> {
    let lines = lines(words(path, password)?);
    let provider = PROVIDERS.iter().find(|p| (p.recognise)(&lines)).ok_or_else(|| {
        let names: Vec<&str> = PROVIDERS.iter().map(|p| p.name).collect();
        ReadError::Other(format!("This isn't a statement newo can read. It reads: {}.", names.join(", ")))
    })?;
    (provider.read)(provider, &lines).map_err(|why| {
        ReadError::Other(format!("newo couldn't read this {} reliably, so nothing was imported: {why}", provider.name))
    })
}

/// Every word of the PDF with its position, from Poppler's `pdftotext`.
fn words(path: &Path, password: Option<&str>) -> Result<Vec<Word>, ReadError> {
    let run = |program: &str| {
        let mut cmd = Command::new(program);
        cmd.arg("-tsv");
        if let Some(p) = password {
            cmd.arg("-upw").arg(p);
        }
        cmd.arg(path).arg("-").output()
    };
    // Apps opened from the Finder don't get Homebrew on their PATH.
    let output = ["pdftotext", "/opt/homebrew/bin/pdftotext", "/usr/local/bin/pdftotext"]
        .iter()
        .map(|p| run(p))
        .find(|r| !matches!(r, Err(e) if e.kind() == ErrorKind::NotFound));
    let output = match output {
        Some(Ok(o)) => o,
        Some(Err(e)) => return Err(ReadError::Other(format!("Couldn't run pdftotext: {e}"))),
        None => {
            return Err(ReadError::Other(
                "newo reads statements with Poppler's pdftotext, which isn't installed. Install it with `brew install poppler`.".into(),
            ));
        }
    };
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        if err.contains("Incorrect password") {
            return Err(if password.is_some() { ReadError::WrongPassword } else { ReadError::Locked });
        }
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
        return Err(ReadError::Other(if path.exists() {
            format!("{name} can't be read as a PDF.")
        } else {
            format!("There is no file at {}.", path.display())
        }));
    }
    let tsv = String::from_utf8_lossy(&output.stdout);
    // level page_num par_num block_num line_num word_num left top width height conf text
    Ok(tsv
        .lines()
        .skip(1)
        .filter_map(|row| {
            let cols: Vec<&str> = row.splitn(12, '\t').collect();
            if cols.len() < 12 || cols[0] != "5" || cols[11].trim().is_empty() {
                return None;
            }
            Some(Word { page: cols[1].parse().ok()?, x: cols[6].parse().ok()?, y: cols[7].parse().ok()?, text: cols[11].trim().to_owned() })
        })
        .collect())
}

/// Groups words into lines: those on one page whose tops are within a point and a half.
fn lines(mut words: Vec<Word>) -> Vec<Line> {
    words.sort_by(|a, b| (a.page, a.y).partial_cmp(&(b.page, b.y)).expect("positions are numbers"));
    let mut lines: Vec<Line> = Vec::new();
    for w in words {
        match lines.last_mut() {
            Some(l) if l.page == w.page && w.y - l.y < 1.5 => l.words.push(w),
            _ => lines.push(Line { page: w.page, y: w.y, words: vec![w] }),
        }
    }
    for l in &mut lines {
        l.words.sort_by(|a, b| a.x.partial_cmp(&b.x).expect("positions are numbers"));
    }
    lines
}
