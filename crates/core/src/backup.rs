//! Backups: a copy of the database for each day it changed, in `backups` beside it, and the same
//! again with the statement PDFs in a second folder when there is one (an external disk, a synced
//! folder). Nothing here decides when to back up; the interfaces call [`Newo::back_up`] after
//! changes.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{Datelike, Local, NaiveDate};

use crate::household::NetWorth;
use crate::store::Store;
use crate::{Error, Newo, Result};

/// Every backup is kept this many days; after that, the last of each month.
const KEEP_DAYS: i64 = 30;

/// The setting that holds the second folder.
const FOLDER: &str = "backup_folder";

/// A saved copy of the database.
pub struct Backup {
    pub file: PathBuf,
    /// The day whose changes it has.
    pub day: NaiveDate,
    /// `HH:MM`, for the copy made just before a restore replaced everything.
    pub before_restore: Option<String>,
    /// What it holds, or why it can't be read.
    pub contents: std::result::Result<Held, String>,
}

/// What a backup holds, in brief.
pub struct Held {
    pub net_worth: NetWorth,
    /// Open accounts.
    pub accounts: usize,
}

/// What restoring a backup did.
pub struct Restored {
    /// Where the data as it was before went. None when there was nothing to keep.
    pub saved: Option<PathBuf>,
    /// Statements it lists whose PDFs are in neither folder.
    pub missing_pdfs: usize,
}

/// A backup's file name: `<database> <day>.db`, or `<database> <day> before restore HHMMSS.db`.
struct Name {
    day: NaiveDate,
    before_restore: Option<String>,
}

impl Name {
    fn parse(database: &str, file_name: &str) -> Option<Name> {
        let rest = file_name.strip_prefix(database)?.strip_prefix(' ')?.strip_suffix(".db")?;
        let (day, note) = rest.split_at_checked(10)?;
        let before_restore = match note.strip_prefix(" before restore ") {
            Some(t) if t.len() == 6 && t.bytes().all(|b| b.is_ascii_digit()) => Some(t.to_owned()),
            Some(_) => return None,
            None if note.is_empty() => None,
            None => return None,
        };
        Some(Name { day: NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?, before_restore })
    }

    fn file_name(&self, database: &str) -> String {
        match &self.before_restore {
            Some(t) => format!("{database} {} before restore {t}.db", self.day),
            None => format!("{database} {}.db", self.day),
        }
    }
}

impl Newo {
    pub(crate) fn in_memory(&self) -> bool {
        self.path.as_os_str() == ":memory:"
    }

    /// Where backups are kept: `backups` next to the database. None in memory.
    pub fn backups_dir(&self) -> Option<PathBuf> {
        (!self.in_memory()).then(|| self.path.with_file_name("backups"))
    }

    /// The database's name without its extension, which every backup's name starts with.
    fn database(&self) -> String {
        self.path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
    }

    /// The second folder, as it was chosen. newo keeps to a `newo` folder inside it.
    pub fn backup_folder(&self) -> Result<Option<PathBuf>> {
        Ok(self.store.setting(FOLDER)?.map(PathBuf::from))
    }

    /// Sets the second folder, or (None) stops keeping one. What is already there stays.
    pub fn set_backup_folder(&mut self, folder: Option<&Path>) -> Result<()> {
        let Some(folder) = folder else { return Ok(self.store.set_setting(FOLDER, None)?) };
        let absolute = folder.canonicalize().ok().filter(|f| f.is_dir());
        let folder = absolute.ok_or_else(|| Error::invalid("folder", format!("{} isn't a folder.", folder.display())))?;
        let data = self.path.parent().and_then(|d| d.canonicalize().ok());
        if data.is_some_and(|d| folder.starts_with(d)) {
            return Err(Error::invalid("folder", "That is where newo's own data is. Choose a folder somewhere else."));
        }
        let text = folder.to_str().ok_or_else(|| Error::invalid("folder", "That folder's name can't be stored."))?;
        Ok(self.store.set_setting(FOLDER, Some(text))?)
    }

    /// Whether anything was written through this connection since it was opened.
    pub fn has_changed(&self) -> Result<bool> {
        Ok(self.store.has_changed()?)
    }

    /// Brings today's backup up to date if the database differs from the newest one, then does
    /// the same for the second folder. A household with no members yet isn't backed up, so an
    /// empty new database never takes the place of a full one.
    pub fn back_up(&self) -> Result<()> {
        let Some(dir) = self.backups_dir() else { return Ok(()) };
        if self.members()?.is_empty() {
            return Ok(());
        }
        let database = self.database();
        let today = Name { day: Newo::today(), before_restore: None };
        (|| {
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let partial = partial(&dir.join(today.file_name(&database)));
            self.store.copy_to(&partial).map_err(|e| e.to_string())?;
            let newest = names(&dir, &database).into_iter().filter(|n| n.before_restore.is_none()).max_by_key(|n| n.day);
            let same = newest.is_some_and(|n| {
                let read = (fs::read(&partial), fs::read(dir.join(n.file_name(&database))));
                matches!(read, (Ok(a), Ok(b)) if a == b)
            });
            let done = if same { fs::remove_file(&partial) } else { fs::rename(&partial, dir.join(today.file_name(&database))) };
            done.and_then(|_| prune(&dir, &database, today.day)).map_err(|e| e.to_string())
        })()
        .map_err(|e: String| Error::refused(format!("Couldn't back up to {}: {e}", dir.display())))?;

        let Some(folder) = self.backup_folder()? else { return Ok(()) };
        let failed = |why: String| Error::refused(format!("Couldn't back up to {}: {why}", folder.display()));
        if !folder.is_dir() {
            return Err(failed("the folder isn't there.".into()));
        }
        self.mirror(&dir, &folder.join("newo"), &database, today.day).map_err(|e| failed(e.to_string()))
    }

    /// Copies what is missing or older in `to` from the backups and the statements.
    fn mirror(&self, backups: &Path, to: &Path, database: &str, today: NaiveDate) -> io::Result<()> {
        let there = to.join("backups");
        fs::create_dir_all(&there)?;
        for n in names(backups, database) {
            let name = n.file_name(database);
            copy_if_newer(&backups.join(&name), &there.join(&name))?;
        }
        prune(&there, database, today)?;
        let from = self.documents_dir().unwrap_or_default();
        for d in self.store.documents().map_err(|e| io::Error::other(e.to_string()))? {
            if from.join(&d.file).exists() {
                copy_if_newer(&from.join(&d.file), &to.join("documents").join(&d.file))?;
            }
        }
        Ok(())
    }

    /// Every backup, newest first: the ones beside the database, and any only in the second
    /// folder (after moving to another computer, all of them).
    pub fn backups(&self) -> Result<Vec<Backup>> {
        let database = self.database();
        let second = self.backup_folder()?.map(|f| f.join("newo").join("backups"));
        let mut seen = HashSet::new();
        let mut found: Vec<(Name, PathBuf)> = Vec::new();
        for dir in self.backups_dir().into_iter().chain(second) {
            for n in names(&dir, &database) {
                let name = n.file_name(&database);
                if seen.insert(name.clone()) {
                    found.push((n, dir.join(name)));
                }
            }
        }
        found.sort_by(|(a, _), (b, _)| newest_first(a, b));
        Ok(found
            .into_iter()
            .map(|(n, file)| {
                let contents = read(&file).and_then(|b| {
                    let holdings = b.holdings()?;
                    Ok(Held { net_worth: NetWorth::of(&holdings), accounts: holdings.len() })
                });
                Backup {
                    contents: contents.map_err(|e| e.to_string()),
                    file,
                    day: n.day,
                    before_restore: n.before_restore.map(|t| format!("{}:{}", &t[..2], &t[2..4])),
                }
            })
            .collect())
    }

    /// Replaces everything with what the backup at `file` holds, after setting aside a copy of
    /// the data as it is. Settings stay as they are now. Statement PDFs that are no
    /// longer beside the database are brought back from the second folder.
    pub fn restore(&mut self, file: &Path) -> Result<Restored> {
        let mut backup = read(file)?;
        let folder = self.backup_folder()?;
        backup.store.take_settings(&self.store)?;

        let mut saved = None;
        if let Some(dir) = self.backups_dir().filter(|_| self.members().is_ok_and(|m| !m.is_empty())) {
            let database = self.database();
            let now = Name { day: Newo::today(), before_restore: Some(Local::now().format("%H%M%S").to_string()) };
            let aside = dir.join(now.file_name(&database));
            let kept = fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|_| {
                self.store.copy_to(&partial(&aside)).map_err(|e| e.to_string())?;
                fs::rename(partial(&aside), &aside).map_err(|e| e.to_string())
            });
            kept.map_err(|e| Error::refused(format!("Couldn't set the current data aside, so nothing was restored: {e}")))?;
            saved = Some(aside);
        }
        self.store.replace_with(&backup.store)?;

        let mut missing_pdfs = 0;
        if let Some(dir) = self.documents_dir() {
            for d in self.store.documents()? {
                let here = dir.join(&d.file);
                let second = folder.as_ref().map(|f| f.join("newo").join("documents").join(&d.file));
                if !here.exists() && !second.is_some_and(|s| copy_if_newer(&s, &here).is_ok()) {
                    missing_pdfs += 1;
                }
            }
        }
        Ok(Restored { saved, missing_pdfs })
    }
}

/// A backup opened as a household of its own, in memory, so the file is never touched.
fn read(file: &Path) -> Result<Newo> {
    let store = Store::open_copy(file).map_err(|e| {
        let name = file.file_name().unwrap_or(file.as_os_str()).to_string_lossy();
        Error::refused(format!("{name} can't be read as a newo backup: {e}"))
    })?;
    Ok(Newo { store, path: ":memory:".into() })
}

/// Newest first; on one day, its own backup and then what restores set aside, latest first.
fn newest_first(a: &Name, b: &Name) -> std::cmp::Ordering {
    let key = |n: &Name| (n.day, n.before_restore.is_none(), n.before_restore.clone());
    key(b).cmp(&key(a))
}

/// The backups of `database` in `dir`; none when it can't be read.
fn names(dir: &Path, database: &str) -> Vec<Name> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    entries.filter_map(|e| Name::parse(database, e.file_name().to_str()?)).collect()
}

/// Deletes the backups that are past keeping: older than [`KEEP_DAYS`] and not the last of their
/// month.
fn prune(dir: &Path, database: &str, today: NaiveDate) -> io::Result<()> {
    let all = names(dir, database);
    for n in all.iter().filter(|n| (today - n.day).num_days() > KEEP_DAYS) {
        let month = |d: NaiveDate| (d.year(), d.month());
        let superseded = n.before_restore.is_some()
            || all.iter().any(|o| o.before_restore.is_none() && month(o.day) == month(n.day) && o.day > n.day);
        if superseded {
            fs::remove_file(dir.join(n.file_name(database)))?;
        }
    }
    Ok(())
}

/// Copies `from` to `to` (making its folder) unless `to` is already as new and as large. Goes by
/// the file's details alone, so a synced folder doesn't have to download it to compare.
fn copy_if_newer(from: &Path, to: &Path) -> io::Result<()> {
    let have = fs::metadata(from)?;
    if let Ok(there) = fs::metadata(to)
        && there.len() == have.len()
        && there.modified()? >= have.modified()?
    {
        return Ok(());
    }
    fs::create_dir_all(to.parent().unwrap_or(Path::new("")))?;
    let partial = partial(to);
    let copied = (|| {
        fs::copy(from, &partial)?;
        fs::File::options().write(true).open(&partial)?.set_modified(have.modified()?)?;
        fs::rename(&partial, to)
    })();
    if copied.is_err() {
        let _ = fs::remove_file(&partial);
    }
    copied
}

/// Where a file is written before it takes its real name, so a half-written one is never taken
/// for a backup. Named for this process, as the app and the CLI can back up at once.
fn partial(file: &Path) -> PathBuf {
    let mut name = file.file_name().unwrap_or(OsStr::new("backup")).to_owned();
    name.push(format!(".{}.partial", std::process::id()));
    file.with_file_name(name)
}
