//! The one window: household net worth, the accounts behind it, and the forms and lists for
//! changing them. Every action has a key (all in `ui/keys.rs`); the mouse is optional.
//!
//! This file is the frame: what is on screen, reloading it, and drawing around it. Each screen is
//! a file of its own in `ui/`, with its state, what its keys do, and how it looks; `list.rs`
//! and `form.rs` are what they are made of. All rules live in `newo_core`; this only turns keys
//! and fields into calls on it.

mod accounts;
mod allocation;
mod backups;
mod chart;
mod cover;
mod form;
mod history;
mod import;
mod keys;
mod list;
mod members;
mod privacy;
mod search;
mod settings;
mod statement;
mod trend;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use chrono::{Datelike, NaiveDate};
use newo_core::{Appearance, Balance, Holding, Inr, Kind, Member, NetWorth, Newo, Settings};
use rune::{ColorScheme, Cx, El, Key, ScrollSpec, TextEdit, TextStyle, Tx, Waker, col, row};
use rune_kit::Kit;

use crate::brand::{self, figures};
use form::{Form, OPEN_ROW, balance_inputs, form_card, form_footer, input, open_row};
pub use keys::{go_to_settings, on_key};
use list::{List, Target, list_row, plain_row};
use privacy::{masked, text};

pub struct State {
    newo: Newo,
    /// The household's own data, put aside while `o` shows the made-up one.
    real: Option<Newo>,
    mode: Mode,
    members: Vec<Member>,
    accounts: accounts::Accounts,
    history: history::History,
    /// Net worth on each recorded day, oldest first.
    trend: List<(NaiveDate, NetWorth)>,
    shares: allocation::Shares,
    policies: cover::Policies,
    import: import::Import,
    backups: backups::Backups,
    settings: Settings,
    /// The settings screen's rows.
    rows: List<settings::Setting>,
    /// `⌘K` is open over the screen.
    search: Option<search::Search>,
    form: Form,
    /// `p`: amounts are hidden.
    hidden: bool,
    /// `?` is showing every key, over whatever screen was open.
    show_keys: bool,
    /// What the key just pressed will do if it is pressed again.
    armed: Option<Target>,
    /// What `z` said, in place of the hint bar until the next key, and whether it is a warning.
    said: Option<(String, bool)>,
    /// Why the last backup failed, if it did. Written by the watcher thread, which makes them.
    backup_problem: Arc<Mutex<Option<String>>>,
    /// Set from the watcher thread when the database changed or was backed up.
    changed: Arc<AtomicBool>,
    /// The appearance the window's own parts (its menus, its dialogs) were last given.
    given: Appearance,
    today: NaiveDate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Browse,
    /// Recording a new balance for this account.
    Update(i64),
    /// Asking for the day to close this account on.
    Close(i64),
    History(i64),
    /// Correcting the balance an account had on a day, from its history.
    EditBalance { account: i64, was: NaiveDate },
    /// Household net worth over time.
    Trend,
    /// The household summed up: what the assets are made of, whose they are.
    Allocation,
    NewAccount,
    EditAccount(i64),
    Members,
    NewMember,
    /// Imported statements, and how to get one.
    Statements,
    /// What an imported statement held, and what changed since the one before.
    Statement,
    /// Asking for a locked statement's password.
    Unlock,
    /// What an opened statement would record, and where each holding goes.
    Review,
    /// The copies newo has kept, and the second folder they go to.
    Backups,
    Settings,
    /// Each person's insurance cover, and the policies behind it.
    Cover,
    NewPolicy,
    EditPolicy(i64),
}

/// `AppSpec::setup`: reload and back up whenever anything writes to the database, and back up once
/// at the start. The backup stays off the interface's thread, as a second folder can be slow.
pub fn watch_for_changes(s: &mut State, wake: Waker) {
    let flag = Arc::clone(&s.changed);
    let problem = Arc::clone(&s.backup_problem);
    let path = s.newo.path().to_owned();
    newo_core::watch(s.newo.path(), move || {
        let reload = || {
            flag.store(true, Ordering::Relaxed);
            wake();
        };
        reload();
        let failed = Newo::open(&path).and_then(|newo| newo.back_up()).err();
        *problem.lock().expect("no panic while it is held") = failed.map(|e| e.to_string());
        reload();
    });
}

/// `AppSpec::poll`: pick up what the watcher saw.
pub fn poll(s: &mut State, _now: f64, tx: &mut Tx) -> bool {
    let changed = s.changed.swap(false, Ordering::Relaxed);
    if changed {
        s.refresh();
    }
    if s.given != s.settings.appearance {
        s.given = s.settings.appearance;
        tx.set_color_scheme(match s.given {
            Appearance::System => ColorScheme::System,
            Appearance::Light => ColorScheme::Light,
            Appearance::Dark => ColorScheme::Dark,
        });
    }
    changed
}

impl State {
    pub fn new(newo: Newo) -> State {
        let settings = read(newo.settings());
        let mut s = State {
            newo,
            real: None,
            mode: Mode::Browse,
            members: Vec::new(),
            accounts: Default::default(),
            history: Default::default(),
            trend: Default::default(),
            shares: Default::default(),
            policies: Default::default(),
            import: Default::default(),
            backups: Default::default(),
            settings,
            rows: Default::default(),
            search: None,
            form: Form::default(),
            hidden: settings.start_hidden,
            show_keys: false,
            armed: None,
            said: None,
            backup_problem: Arc::default(),
            changed: Arc::default(),
            given: Appearance::System,
            today: Newo::today(),
        };
        s.refresh();
        s
    }

    /// `o`: look around a made-up household, where nothing is saved, or go back to the real one.
    fn toggle_sample(&mut self, tx: &mut Tx) {
        let back = self.real.take();
        let going_back = back.is_some();
        let other = back.unwrap_or_else(crate::sample::household);
        let real = std::mem::replace(&mut self.newo, other);
        if !going_back {
            self.real = Some(real);
        }
        self.mode = Mode::Browse;
        self.accounts = Default::default();
        self.history = Default::default();
        self.trend = Default::default();
        self.shares = Default::default();
        self.import = Default::default();
        self.backups = Default::default();
        self.form = Form::default();
        self.search = None;
        self.armed = None;
        self.said = Some(if going_back {
            ("Back to your household.".into(), false)
        } else {
            ("A made-up household: try anything, nothing is saved. Press o to go back to yours.".into(), false)
        });
        self.refresh();
        tx.scroll_into_view("summary");
    }

    /// `z z`: undo the last change to any balance.
    fn undo(&mut self) {
        let Some(last) = read(self.newo.last_action()) else {
            self.said = Some(("Nothing to undo.".into(), false));
            return;
        };
        if !self.confirm(Target::Action(last.id)) {
            let when = day_label(last.at.date_naive());
            self.said = Some((format!("Press z again to undo what was done on {when}: {}.", last.did), true));
            return;
        }
        self.said = Some(match self.newo.undo(last.id) {
            Ok(None) => (format!("Undone: {}.", last.did), false),
            Ok(Some(why)) => (format!("Undone: {}. Its PDF couldn't be moved to the Trash: {why}", last.did), true),
            Err(e) => (e.to_string(), true),
        });
        self.refresh();
    }

    /// Back to the accounts, dropping any form, pass or statement that was open.
    fn leave(&mut self, tx: &mut Tx) {
        self.form = Form::default();
        self.accounts.pass = None;
        self.import = Default::default();
        self.mode = Mode::Browse;
        tx.blur();
    }

    /// Re-reads everything on screen, each list keeping its highlight where it was. For after any
    /// change, from here or elsewhere.
    fn refresh(&mut self) {
        self.settings = read(self.newo.settings());
        self.members = read(self.newo.members());
        self.load_accounts();
        self.load_policies();
        self.load_search();
        match self.mode {
            Mode::History(id) | Mode::EditBalance { account: id, .. } => self.load_history(id),
            Mode::Trend => self.load_trend(),
            Mode::Allocation => self.load_allocation(),
            Mode::Statements | Mode::Unlock => self.load_documents(),
            Mode::Statement => self.reread(),
            Mode::Review => self.replan(),
            Mode::Backups => self.load_backups(),
            Mode::Settings => self.load_backup_folder(),
            _ => {}
        }
    }
}

/// What was read from the local database. Failing here means the file itself is broken.
fn read<T>(from: newo_core::Result<T>) -> T {
    from.expect("reading the newo database")
}

/// The widest the page grows; wider windows centre it.
const PAGE_WIDTH: f32 = 880.0;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let k = &brand::kit(match s.settings.appearance {
        Appearance::System => cx.system_dark(),
        Appearance::Light => false,
        Appearance::Dark => true,
    });
    privacy::set_hidden(s.hidden);
    let mut layer = Vec::new();
    let body = match s.mode {
        _ if s.show_keys => keys::all_keys(k),
        Mode::NewAccount | Mode::EditAccount(_) => form::account_form(s, k, &mut layer),
        Mode::History(id) | Mode::EditBalance { account: id, .. } => history::view(s, k, id),
        Mode::Trend => trend::view(s, k),
        Mode::Allocation => allocation::view(s, k),
        Mode::Members | Mode::NewMember => members::view(s, k),
        Mode::Statements | Mode::Unlock => import::statements(s, k),
        Mode::Statement => statement::view(s, k),
        Mode::Review => import::review(s, k, &mut layer),
        Mode::Backups => backups::view(s, k),
        Mode::Settings => settings::view(s, k),
        Mode::Cover | Mode::NewPolicy | Mode::EditPolicy(_) => cover::view(s, k),
        Mode::Browse | Mode::Update(_) | Mode::Close(_) => accounts::view(s, k),
    };
    search::view(s, k, &mut layer);
    // Past a comfortable reading width the page stays centred rather than pushing names and
    // amounts to opposite edges of a full-screen window.
    let tabs = !s.show_keys
        && !s.accounts.list.is_empty()
        && matches!(s.mode, Mode::Browse | Mode::Update(_) | Mode::Close(_) | Mode::Allocation | Mode::Cover | Mode::NewPolicy | Mode::EditPolicy(_));
    let page = col()
        .w_full()
        .max_w(PAGE_WIDTH)
        .h_full()
        // The key list has a lot to fit and nothing to do with the total.
        .children((!s.show_keys).then(|| summary(s, k)))
        .children(tabs.then(|| allocation::tabs(s, k)))
        .child(body.grow(1.0).min_h(0.0));
    let window = col()
        .w_full()
        .h_full()
        .fill(k.c.bg_base)
        .on_drop_files(|s: &mut State, files, tx: &mut Tx| s.drop_statements(files, tx))
        .accepts_extensions(&["pdf"])
        .accepts_drag(|s: &State, _| keys::screen(s).is_some_and(|sc| sc.lists))
        .child(titlebar(k, cx.chrome_insets().leading))
        .child(row().w_full().grow(1.0).min_h(0.0).justify_center().child(page))
        .child(keys::hints(s, k));
    rune_kit::root(window, layer)
}

/// The band the window buttons sit in, with the mark and wordmark a fixed gap after them.
/// Dragging it moves the window. In full screen (no buttons) they line up with the page margin.
fn titlebar(k: &Kit, buttons: f32) -> El {
    let start = if buttons > 0.0 { buttons + 16.0 } else { 24.0 };
    row()
        .key("titlebar")
        .w_full()
        .h(brand::TITLEBAR)
        .pl(start)
        .gap(7.0)
        .center_y()
        .window_drag()
        .child(brand::mark())
        .child(
            text("newo")
                .font(TextStyle { size: 16.0, weight: 600.0, line_height: 20.0, tracking: -0.2, ..k.ty.ui })
                .color(k.c.text_base),
        )
}

fn summary(s: &State, k: &Kit) -> El {
    let nw = NetWorth::of(&s.accounts.list);
    let mut totals = format!("Assets {}  ·  Liabilities {}", nw.assets, nw.liabilities);
    let due = s.accounts.list.iter().filter(|h| h.is_due(s.today)).count();
    if due > 0 && matches!(s.mode, Mode::Browse | Mode::Update(_) | Mode::Close(_)) {
        totals.push_str(&format!("  ·  {due} due an update"));
    }
    match s.policies.due {
        0 => {}
        1 => totals.push_str("  ·  1 policy to renew"),
        n => totals.push_str(&format!("  ·  {n} policies to renew")),
    }
    if s.mode != Mode::Backups && s.backup_problem.lock().expect("no panic while it is held").is_some() {
        totals.push_str("  ·  Backup failed, press b");
    }
    col()
        .key("summary")
        .w_full()
        .px(24.0)
        .pt(12.0)
        .pb(20.0)
        .gap(6.0)
        .child(
            text(if s.real.is_some() { "Sample household  ·  nothing is saved, o goes back to yours" } else { "Household net worth" })
                .key("title")
                .font(k.ty.ui)
                .color(k.c.text_muted),
        )
        .child(
            text(nw.total().to_string())
                .key("net-worth")
                .font(TextStyle { size: 32.0, weight: 600.0, line_height: 44.0, ..figures(k.ty.ui) })
                .color(k.c.text_base),
        )
        .child(
            text(totals)
                .key("totals")
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
}

fn group_heading(k: &Kit, key: String, label: &str) -> El {
    text(label.to_owned()).key(key).font(k.ty.small_medium).color(k.c.text_faint).px(8.0).pt(14.0).pb(4.0)
}

fn amount(k: &Kit, kind: Kind, a: Inr) -> El {
    let t = match kind {
        Kind::Asset => text(a.to_string()).color(k.c.text_base),
        Kind::Liability => text(format!("−{a}")).color(k.c.danger.fg),
    };
    t.font(figures(k.ty.ui_medium)).align(rune::Align::End)
}

/// `1 account`, `3 accounts`.
fn count(n: usize, what: &str) -> String {
    if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") }
}

fn row_key(id: i64) -> String {
    format!("account-{id}")
}

fn iso(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// `1 Dec 2026`.
fn day_label(d: NaiveDate) -> String {
    d.format("%-d %b %Y").to_string()
}
