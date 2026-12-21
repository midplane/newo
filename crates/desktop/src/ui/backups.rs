//! Backups: the copies newo has kept, going back to one, and the second folder they also go to.
//! Making them is the runtime's; `watch_for_changes` asks for one after every change.

use std::path::{Path, PathBuf};

use newo_core::Backup;
use rune::FileDialogOptions;

use super::*;

#[derive(Default)]
pub(super) struct Backups {
    /// Newest first.
    list: List<Backup>,
    /// The second folder, if there is one.
    pub folder: Option<PathBuf>,
    /// What the last restore or change of folder came to, and whether it failed.
    pub notice: Option<(String, bool)>,
}

impl State {
    pub(super) fn open_backups(&mut self) {
        self.backups = Backups::default();
        self.mode = Mode::Backups;
        self.load_backups();
    }

    /// Re-reads the list, keeping the highlight on the same backup.
    pub(super) fn load_backups(&mut self) {
        self.backups.list.load(read(self.newo.backups()), |b| b.file.clone());
        self.load_backup_folder();
    }

    pub(super) fn load_backup_folder(&mut self) {
        self.backups.folder = read(self.newo.backup_folder());
    }

    pub(super) fn move_backup(&mut self, by: isize, tx: &mut Tx) {
        self.backups.list.step(by);
        tx.scroll_into_view(backup_key(self.backups.list.at()));
    }

    /// `r r`: replace everything with the highlighted backup.
    pub(super) fn restore_backup(&mut self) {
        let Some(b) = self.backups.list.selected() else { return };
        let (file, day) = (b.file.clone(), b.day);
        if let Err(why) = &b.contents {
            self.backups.notice = Some((why.clone(), true));
            return;
        }
        if !self.confirm(Target::Backup(file.clone())) {
            return;
        }
        self.backups.notice = Some(match self.newo.restore(&file) {
            Ok(done) => {
                let mut notice = format!("Restored {}.", day_label(day));
                if done.saved.is_some() {
                    notice.push_str(" What was here before is in the list too.");
                }
                match done.missing_pdfs {
                    0 => (notice, false),
                    1 => (format!("{notice} One statement's PDF is missing."), true),
                    n => (format!("{notice} {n} statements' PDFs are missing."), true),
                }
            }
            Err(e) => (e.to_string(), true),
        });
        self.refresh();
    }

    pub(super) fn choose_backup_folder(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Keep a second copy in".into(),
            directory: self.backups.folder.clone().or_else(|| std::env::var_os("HOME").map(PathBuf::from)),
            ..Default::default()
        };
        tx.open_folder(options, |s: &mut State, answer, _: &mut Tx| match answer {
            Ok(Some(folder)) => {
                s.backups.notice = s.newo.set_backup_folder(Some(&folder)).err().map(|e| (e.to_string(), true));
                s.refresh();
            }
            Ok(None) => {}
            Err(e) => s.backups.notice = Some((format!("Couldn't choose a folder: {e}"), true)),
        });
    }

    /// `x`: no more second copies. What is in the folder stays there.
    pub(super) fn stop_second_copy(&mut self) {
        let Some(folder) = self.backups.folder.clone() else { return };
        self.newo.set_backup_folder(None).expect("saving to the newo database");
        self.backups.notice = Some((format!("Stopped copying to {}. What is there stays.", place(&folder)), false));
        self.refresh();
    }
}

pub(super) fn view(s: &State, k: &Kit) -> El {
    let b = &s.backups;
    let mut page = col().key("backups").w_full().h_full().px(16.0).child(group_heading(k, "backups-title".into(), "Backups"));
    let second = match &b.folder {
        Some(f) => format!("Copied with the statement PDFs to {}.", place(&f.join("newo"))),
        None => "Press f to also copy them, with the statement PDFs, to another disk or a synced folder.".into(),
    };
    for (key, line) in [
        ("kept", "One for each day something changed, for 30 days, then the last of each month. They aren't encrypted."),
        ("second", second.as_str()),
    ] {
        page = page.child(
            text(line.to_owned()).key(format!("backups-{key}")).font(k.ty.small).color(k.c.text_muted).w_full().wrap().px(8.0).pb(2.0),
        );
    }
    let problem = s.backup_problem.lock().expect("no panic while it is held").clone();
    let status = if matches!(s.armed, Some(Target::Backup(_))) {
        Some(("Press r again to replace everything in newo with this backup. What is here now is kept as a backup too.".into(), true))
    } else {
        b.notice.clone().or(problem.map(|p| (p, true)))
    };
    if let Some((message, failed)) = status {
        let color = if failed { k.c.danger.fg } else { k.c.text_muted };
        page = page.child(text(message).key("backups-notice").role("alert").font(k.ty.small).color(color).w_full().wrap().px(8.0).pt(6.0));
    }
    if b.list.is_empty() {
        return page.child(text("None yet. The first is made when there is something to keep.").font(k.ty.ui).color(k.c.text_muted).px(8.0).pt(12.0));
    }
    let rows = b.list.iter().enumerate().map(|(i, backup)| backup_row(s, k, i, backup));
    let list = col().key("backups-list").w_full().pt(10.0).pb(16.0).children(rows);
    page.child(list.scroll(ScrollSpec::default()).grow(1.0).min_h(0.0))
}

fn backup_row(s: &State, k: &Kit, i: usize, b: &Backup) -> El {
    let note = b.before_restore.as_ref().map_or_else(String::new, |t| format!("Before restoring, {t}"));
    let (accounts, worth, color) = match &b.contents {
        Ok(h) => (count(h.accounts, "account"), h.net_worth.total().to_string(), k.c.text_base),
        Err(_) => (String::new(), "can't be read".to_owned(), k.c.text_faint),
    };
    let armed = matches!(&s.armed, Some(Target::Backup(file)) if *file == b.file);
    list_row(k, backup_key(i), i == s.backups.list.at(), armed, move |s, _| s.backups.list.select(i))
        .label(format!("{} {note}", day_label(b.day)))
        .child(text(day_label(b.day)).font(k.ty.ui).color(k.c.text_base).w(100.0))
        .child(text(note).font(k.ty.small).color(k.c.text_muted).grow(1.0).truncate())
        .child(text(accounts).font(k.ty.small).color(k.c.text_faint))
        .child(text(worth).font(figures(k.ty.ui)).color(color).w(130.0).align(rune::Align::End))
}

/// A folder as people know it: iCloud Drive by name, the home folder as `~`.
pub(super) fn place(folder: &Path) -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    if let Ok(rest) = folder.strip_prefix(home.join("Library/Mobile Documents/com~apple~CloudDocs")) {
        return Path::new("iCloud Drive").join(rest).display().to_string().trim_end_matches('/').to_owned();
    }
    match folder.strip_prefix(&home) {
        Ok(rest) => Path::new("~").join(rest).display().to_string(),
        Err(_) => folder.display().to_string(),
    }
}

fn backup_key(i: usize) -> String {
    format!("backup-{i}")
}
