//! Settings: how newo looks and starts, and where it keeps things.

use newo_core::{Appearance, Settings};

use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Setting {
    Appearance,
    StartHidden,
    SecondCopy,
    DataFolder,
    Export,
}

use Setting::*;

impl State {
    pub(super) fn open_settings(&mut self) {
        self.backups = Default::default();
        self.rows = List::new(vec![Appearance, StartHidden, SecondCopy, DataFolder, Export]);
        self.mode = Mode::Settings;
        self.load_backup_folder();
    }

    pub(super) fn move_setting(&mut self, by: isize, tx: &mut Tx) {
        self.rows.step(by);
        tx.scroll_into_view(setting_key(self.rows.at()));
    }

    /// `Enter`: the next choice, or what the highlighted setting opens.
    pub(super) fn change_setting(&mut self, tx: &mut Tx) {
        match self.rows.selected() {
            Some(SecondCopy) => self.choose_backup_folder(tx),
            Some(DataFolder) => {
                if let Err(e) = tx.reveal_path(self.newo.path()) {
                    self.said = Some((format!("Couldn't show it: {e}"), true));
                }
            }
            Some(Export) => self.export(tx),
            _ => self.step_setting(1, true),
        }
    }

    /// Everything as CSV files, in a new folder in Downloads, shown in Finder.
    fn export(&mut self, tx: &mut Tx) {
        let Some(downloads) = std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Downloads")) else { return };
        self.backups.notice = Some(match self.newo.export(&downloads) {
            Ok(done) => {
                let _ = tx.reveal_path(&done.folder);
                (format!("Wrote the CSV files to {}.", backups::place(&done.folder)), false)
            }
            Err(e) => (format!("Couldn't export: {e}"), true),
        });
    }

    /// `←` `→`: the choice `by` places along, stopping at either end unless it goes `round`.
    pub(super) fn step_setting(&mut self, by: isize, round: bool) {
        let Some(&setting) = self.rows.selected() else { return };
        let (options, current) = choices(setting, &self.settings);
        if options.is_empty() {
            return;
        }
        let next = current.saturating_add_signed(by);
        self.choose(setting, if round { next % options.len() } else { next.min(options.len() - 1) });
    }

    fn choose(&mut self, setting: Setting, i: usize) {
        match setting {
            Appearance => self.settings.appearance = Appearance::ALL[i],
            StartHidden => self.settings.start_hidden = i == 1,
            SecondCopy | DataFolder | Export => return,
        }
        self.newo.save_settings(&self.settings).expect("saving to the newo database");
    }

    /// `x`: the second copy can be turned off; the rest always have a value.
    pub(super) fn clear_setting(&mut self) {
        if self.rows.selected() == Some(&SecondCopy) {
            self.stop_second_copy();
        }
    }
}

/// What a setting can be, and which of them it is. Empty when it isn't a choice.
fn choices(setting: Setting, s: &Settings) -> (Vec<&'static str>, usize) {
    match setting {
        Appearance => {
            let at = Appearance::ALL.iter().position(|a| *a == s.appearance).unwrap_or_default();
            (Appearance::ALL.iter().map(|a| a.label()).collect(), at)
        }
        StartHidden => (vec!["Show", "Hide"], s.start_hidden.into()),
        SecondCopy | DataFolder | Export => (Vec::new(), 0),
    }
}

pub(super) fn view(s: &State, k: &Kit) -> El {
    let mut page = col().key("settings").w_full().px(16.0).pb(16.0).child(group_heading(k, "settings-title".into(), "Settings"));
    for (i, &setting) in s.rows.iter().enumerate() {
        page = page.child(setting_row(s, k, i, setting));
    }
    if let Some((message, failed)) = &s.backups.notice {
        let color = if *failed { k.c.danger.fg } else { k.c.text_muted };
        page = page.child(
            text(message.clone()).key("settings-notice").role("alert").font(k.ty.small).color(color).w_full().wrap().px(8.0).pt(8.0),
        );
    }
    page.scroll(ScrollSpec::default())
}

fn setting_row(s: &State, k: &Kit, i: usize, setting: Setting) -> El {
    let (name, about) = match setting {
        Appearance => ("Appearance", "System follows light and dark as your Mac does."),
        StartHidden => ("Amounts when newo opens", "p hides or shows them at any time."),
        SecondCopy => ("Second copy of backups", "Backups and statement PDFs, also kept on another disk or in a synced folder."),
        DataFolder => ("Data", "Everything newo keeps is in this folder."),
        Export => ("Export", "Members, accounts, balances, net worth and policies as CSV files, for any spreadsheet."),
    };
    let (options, current) = choices(setting, &s.settings);
    let value = match setting {
        SecondCopy => s.backups.folder.as_ref().map_or_else(|| "Off".to_owned(), |f| backups::place(&f.join("newo"))),
        DataFolder => s.newo.path().parent().map(backups::place).unwrap_or_default(),
        Export => "To Downloads".to_owned(),
        _ => options[current].to_owned(),
    };
    let mut shown = row().gap(14.0).center_y();
    if options.is_empty() {
        shown = shown.max_w(320.0).child(text(value.clone()).font(k.ty.ui).color(k.c.text_base).truncate());
    }
    for (o, label) in options.into_iter().enumerate() {
        let (font, color) = if o == current { (k.ty.ui_medium, k.c.text_base) } else { (k.ty.ui, k.c.text_faint) };
        shown = shown.child(text(label).key(format!("setting-{i}-{o}")).font(font).color(color).on_press(move |s: &mut State, _: &mut Tx| {
            s.rows.select(i);
            s.choose(setting, o);
        }));
    }
    list_row(k, setting_key(i), i == s.rows.at(), false, move |s, _| s.rows.select(i))
        .h(54.0)
        .label(format!("{name}, {value}"))
        .child(
            col()
                .w(0.0)
                .grow(1.0)
                .child(text(name).font(k.ty.ui).color(k.c.text_base))
                .child(text(about).font(k.ty.small).color(k.c.text_muted).w_full().truncate()),
        )
        .child(shown)
}

fn setting_key(i: usize) -> String {
    format!("setting-{i}")
}
