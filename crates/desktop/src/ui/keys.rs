//! Every key of every screen: what it is called, what it does, and the code that does it. The
//! hint bar, the `?` screen and the key handling all read these tables, so they can't disagree.

use rune::KeyEvent;

use super::allocation::By;
use super::*;

/// A key press a binding answers to.
enum Press {
    Char(&'static str),
    /// With `⌘`. These work in forms too.
    Cmd(char),
    Up,
    Down,
    Left,
    Right,
    Enter,
    Esc,
}

use Press::*;

impl Press {
    fn is(&self, key: &Key) -> bool {
        match (self, key) {
            (Cmd(c), Key::Command(k)) => c == k,
            (Char(c), Key::Text(t)) => c == t,
            (Up, Key::Up) | (Down, Key::Down) | (Left, Key::Left) | (Right, Key::Right) => true,
            (Enter, Key::Enter) | (Esc, Key::Escape) => true,
            _ => false,
        }
    }
}

type Act = fn(&mut State, &mut Tx);

struct Binding {
    /// As shown: `j k`, `d d`.
    keys: &'static str,
    does: &'static str,
    /// Empty when the field or picker with the focus handles it itself.
    on: &'static [(Press, Act)],
    /// What `⌘K` calls it, if it finds it.
    name: Option<&'static str>,
}

impl Binding {
    const fn named(self, name: &'static str) -> Binding {
        Binding { name: Some(name), ..self }
    }
}

const fn key(keys: &'static str, does: &'static str, on: &'static [(Press, Act)]) -> Binding {
    Binding { keys, does, on, name: None }
}

/// The keys of one screen.
pub(super) struct Screen {
    title: &'static str,
    keys: &'static [Binding],
    /// How many of `keys` (from the first) fit in the hint bar; the rest are a `?` away.
    in_bar: usize,
    /// A list screen, where single letters are shortcuts (and `?` lists them all).
    pub lists: bool,
}

/// Work on every list screen, on top of its own.
static EVERYWHERE: Screen = Screen {
    title: "Any list",
    keys: &[
        key("cmd k", "search", &[(Cmd('k'), State::toggle_search)]),
        key("cmd ,", "settings", &[(Cmd(','), go_to_settings)]),
        key("p", "hide amounts", &[(Char("p"), |s, _| s.hidden = !s.hidden)]).named("Hide or show amounts"),
        key("z z", "undo last change", &[(Char("z"), |s, _| s.undo())]).named("Undo the last change"),
        key("?", "all keys", &[(Char("?"), |s, _| s.show_keys = true)]).named("All keys"),
        // Each screen has its own; the key list says them once, here.
        key("j k", "move", &[]),
        key("esc", "back", &[]),
    ],
    in_bar: 0,
    lists: true,
};

static ACCOUNTS: Screen = Screen {
    title: "Accounts",
    keys: &[
        key("j k", "move", &[
            (Char("j"), |s, tx| s.move_selection(1, tx)),
            (Down, |s, tx| s.move_selection(1, tx)),
            (Char("k"), |s, tx| s.move_selection(-1, tx)),
            (Up, |s, tx| s.move_selection(-1, tx)),
        ]),
        key("enter", "record balance", &[(Enter, State::open_update)]),
        key("u", "update what's due", &[(Char("u"), State::start_due_pass)]).named("Update what's due"),
        key("h", "history", &[(Char("h"), |s, _| s.open_history())]),
        key("e", "edit account", &[(Char("e"), State::open_edit_account)]),
        key("n", "new account", &[(Char("n"), State::open_new_account)]).named("New account"),
        key("U", "update every one", &[(Char("U"), State::start_full_pass)]).named("Update every account"),
        key("x", "close or reopen", &[(Char("x"), State::close_or_reopen)]),
        key("c", "show or hide closed", &[(Char("c"), State::toggle_closed)]),
        key("t", "over time", &[(Char("t"), |s, _| s.open_trend())]).named("Net worth over time"),
        key("1 to 6", "tabs", &[
            (Char("1"), |s, _| s.open_tab(0)),
            (Char("2"), |s, _| s.open_tab(1)),
            (Char("3"), |s, _| s.open_tab(2)),
            (Char("4"), |s, _| s.open_tab(3)),
            (Char("5"), |s, _| s.open_tab(4)),
            (Char("6"), |s, _| s.open_tab(5)),
            (Left, |s, _| s.step_tab(-1)),
            (Right, |s, _| s.step_tab(1)),
        ]),
        key("a", "allocation", &[(Char("a"), |s, _| s.open_allocation(By::Class))]).named("Allocation"),
        key("i", "import statement", &[(Char("i"), |s, _| s.open_statements())]).named("Statements"),
        key("b", "backups", &[(Char("b"), |s, _| s.open_backups())]).named("Backups"),
        key("m", "members", &[(Char("m"), State::open_members)]).named("Members"),
        key("s", "settings", &[(Char("s"), |s, _| s.open_settings())]).named("Settings"),
        key("o", "sample household", &[(Char("o"), State::toggle_sample)]).named("Look around a sample household"),
    ],
    in_bar: 6,
    lists: true,
};

/// Newest first, so down and left go back in time, as on the chart.
static HISTORY: Screen = Screen {
    title: "Balance history",
    keys: &[
        key("j k", "move", &[
            (Char("j"), |s, tx| s.move_history(1, tx)),
            (Down, |s, tx| s.move_history(1, tx)),
            (Left, |s, tx| s.move_history(1, tx)),
            (Char("k"), |s, tx| s.move_history(-1, tx)),
            (Up, |s, tx| s.move_history(-1, tx)),
            (Right, |s, tx| s.move_history(-1, tx)),
        ]),
        key("enter", "edit balance", &[(Enter, State::open_edit_balance), (Char("e"), State::open_edit_balance)]),
        key("d d", "delete balance", &[(Char("d"), |s, _| s.delete_history_entry())]),
        key("t", "chart", &[(Char("t"), |s, _| s.history.chart = !s.history.chart)]),
        key("c", "corrections", &[(Char("c"), |s, _| s.toggle_corrections())]),
        key("esc", "back", &[(Esc, to_accounts), (Char("h"), to_accounts)]),
    ],
    in_bar: 6,
    lists: true,
};

/// The accounts behind a share, moved into with `Enter`.
static SLICE: Screen = Screen {
    title: "A share's accounts",
    keys: &[
        key("j k", "move", &[
            (Char("j"), |s, tx| s.move_inside(1, tx)),
            (Down, |s, tx| s.move_inside(1, tx)),
            (Char("k"), |s, tx| s.move_inside(-1, tx)),
            (Up, |s, tx| s.move_inside(-1, tx)),
        ]),
        key("enter", "go to account", &[(Enter, |s, tx| s.go_to_inside(false, tx))]),
        key("h", "its history", &[(Char("h"), |s, tx| s.go_to_inside(true, tx))]),
        key("esc", "back to shares", &[(Esc, State::leave_slice)]),
    ],
    in_bar: 4,
    lists: true,
};

static COVER: Screen = Screen {
    title: "Cover",
    keys: &[
        key("j k", "move", &[
            (Char("j"), |s, tx| s.move_policy(1, tx)),
            (Down, |s, tx| s.move_policy(1, tx)),
            (Char("k"), |s, tx| s.move_policy(-1, tx)),
            (Up, |s, tx| s.move_policy(-1, tx)),
        ]),
        key("n", "new policy", &[(Char("n"), State::open_new_policy)]).named("New policy"),
        key("enter", "edit policy", &[(Enter, State::open_edit_policy), (Char("e"), State::open_edit_policy)]),
        key("r", "renewed for a year", &[(Char("r"), State::renew_policy)]),
        key("x", "end or reinstate", &[(Char("x"), State::end_or_reinstate)]),
        key("c", "show or hide ended", &[(Char("c"), State::toggle_ended)]),
        key("1 to 6", "tabs", &[
            (Char("1"), |s, _| s.open_tab(0)),
            (Char("2"), |s, _| s.open_tab(1)),
            (Char("3"), |s, _| s.open_tab(2)),
            (Char("4"), |s, _| s.open_tab(3)),
            (Char("5"), |s, _| s.open_tab(4)),
            (Char("6"), |s, _| s.open_tab(5)),
            (Left, |s, _| s.step_tab(-1)),
            (Right, |s, _| s.step_tab(1)),
        ]),
        key("esc", "back", &[(Esc, to_accounts)]),
    ],
    in_bar: 4,
    lists: true,
};

/// The list runs newest first, so down goes back in time; left and right follow the chart.
static TREND: Screen = Screen {
    title: "Over time",
    keys: &[
        key("j k", "move", &[
            (Char("j"), |s, tx| s.move_trend(-1, tx)),
            (Down, |s, tx| s.move_trend(-1, tx)),
            (Char("k"), |s, tx| s.move_trend(1, tx)),
            (Up, |s, tx| s.move_trend(1, tx)),
        ]),
        key("left right", "earlier, later", &[
            (Left, |s, tx| s.move_trend(-1, tx)),
            (Right, |s, tx| s.move_trend(1, tx)),
        ]),
        key("esc", "back", &[(Esc, to_accounts), (Char("t"), to_accounts)]),
    ],
    in_bar: 3,
    lists: true,
};

static ALLOCATION: Screen = Screen {
    title: "Summaries",
    keys: &[
        key("j k", "move", &[
            (Char("j"), |s, tx| s.move_allocation(1, tx)),
            (Down, |s, tx| s.move_allocation(1, tx)),
            (Char("k"), |s, tx| s.move_allocation(-1, tx)),
            (Up, |s, tx| s.move_allocation(-1, tx)),
        ]),
        key("enter", "its accounts", &[(Enter, State::enter_slice)]),
        key("1 to 6", "tabs", &[
            (Char("1"), |s, _| s.open_tab(0)),
            (Char("2"), |s, _| s.open_tab(1)),
            (Char("3"), |s, _| s.open_tab(2)),
            (Char("4"), |s, _| s.open_tab(3)),
            (Char("5"), |s, _| s.open_tab(4)),
            (Char("6"), |s, _| s.open_tab(5)),
            (Left, |s, _| s.step_tab(-1)),
            (Right, |s, _| s.step_tab(1)),
        ]),
        key("esc", "back", &[(Esc, to_accounts), (Char("a"), to_accounts)]),
    ],
    in_bar: 4,
    lists: true,
};

static MEMBERS: Screen = Screen {
    title: "Members",
    keys: &[
        key("n", "add member", &[(Char("n"), State::open_new_member)]),
        key("esc", "back", &[(Esc, to_accounts), (Char("m"), to_accounts)]),
    ],
    in_bar: 2,
    lists: true,
};

static STATEMENTS: Screen = Screen {
    title: "Statements",
    keys: &[
        key("i", "choose a PDF", &[(Char("i"), State::choose_statement)]),
        key("j k", "move", &[
            (Char("j"), |s, tx| s.move_document(1, tx)),
            (Down, |s, tx| s.move_document(1, tx)),
            (Char("k"), |s, tx| s.move_document(-1, tx)),
            (Up, |s, tx| s.move_document(-1, tx)),
        ]),
        key("enter", "holdings", &[(Enter, State::open_document)]),
        key("o", "open PDF", &[(Char("o"), State::open_pdf)]),
        key("d d", "undo import", &[(Char("d"), |s, _| s.undo_import())]),
        key("esc", "back", &[(Esc, to_accounts)]),
        key("g", "how to get one", &[(Char("g"), |s, _| s.import.show_how = !s.import.show_how)]),
    ],
    in_bar: 6,
    lists: true,
};

static STATEMENT: Screen = Screen {
    title: "A statement",
    keys: &[
        key("j k", "move", &[
            (Char("j"), |s, tx| s.move_position(1, tx)),
            (Down, |s, tx| s.move_position(1, tx)),
            (Char("k"), |s, tx| s.move_position(-1, tx)),
            (Up, |s, tx| s.move_position(-1, tx)),
        ]),
        key("o", "open PDF", &[(Char("o"), State::open_pdf)]),
        key("esc", "back", &[(Esc, State::close_to_statements)]),
    ],
    in_bar: 3,
    lists: true,
};

static REVIEW: Screen = Screen {
    title: "Reviewing a statement",
    keys: &[
        key("j k", "move", &[
            (Char("j"), |s, tx| s.move_review(1, tx)),
            (Down, |s, tx| s.move_review(1, tx)),
            (Char("k"), |s, tx| s.move_review(-1, tx)),
            (Up, |s, tx| s.move_review(-1, tx)),
        ]),
        key("enter", "choose account", &[(Enter, |s, _| s.pick_link())]),
        key("x", "leave out", &[(Char("x"), |s, _| s.leave_out())]),
        key("i", "import", &[(Char("i"), State::import_statement)]),
        key("esc", "cancel", &[(Esc, State::close_to_statements)]),
    ],
    in_bar: 5,
    lists: true,
};

static BACKUPS: Screen = Screen {
    title: "Backups",
    keys: &[
        key("j k", "move", &[
            (Char("j"), |s, tx| s.move_backup(1, tx)),
            (Down, |s, tx| s.move_backup(1, tx)),
            (Char("k"), |s, tx| s.move_backup(-1, tx)),
            (Up, |s, tx| s.move_backup(-1, tx)),
        ]),
        key("r r", "restore", &[(Char("r"), |s, _| s.restore_backup())]),
        key("f", "second folder", &[(Char("f"), State::choose_backup_folder)]),
        key("x", "stop second copy", &[(Char("x"), |s, _| s.stop_second_copy())]),
        key("esc", "back", &[(Esc, to_accounts), (Char("b"), to_accounts)]),
    ],
    in_bar: 5,
    lists: true,
};

static SETTINGS: Screen = Screen {
    title: "Settings",
    keys: &[
        key("j k", "move", &[
            (Char("j"), |s, tx| s.move_setting(1, tx)),
            (Down, |s, tx| s.move_setting(1, tx)),
            (Char("k"), |s, tx| s.move_setting(-1, tx)),
            (Up, |s, tx| s.move_setting(-1, tx)),
        ]),
        key("enter", "change or open", &[(Enter, State::change_setting)]),
        key("left right", "choose", &[
            (Left, |s, _| s.step_setting(-1, false)),
            (Right, |s, _| s.step_setting(1, false)),
        ]),
        key("x", "stop second copy", &[(Char("x"), |s, _| s.clear_setting())]),
        key("esc", "back", &[(Esc, to_accounts), (Char("s"), to_accounts)]),
    ],
    in_bar: 5,
    lists: true,
};

// The rest are handled by the form or picker that has the focus.

static FORM: Screen = Screen {
    title: "Forms",
    keys: &[key("tab", "next field", &[]), key("enter", "save", &[]), key("esc", "cancel", &[])],
    in_bar: 3,
    lists: false,
};

static PASS: Screen = Screen {
    title: "Updating in turn",
    keys: &[key("enter", "save, next", &[]), key("enter on empty", "skip", &[]), key("tab", "next field", &[]), key("esc", "stop", &[])],
    in_bar: 4,
    lists: false,
};

static PICKER: Screen = Screen {
    title: "Pickers",
    keys: &[key("type", "filter", &[]), key("up down", "choose", &[]), key("enter", "pick", &[]), key("esc", "close", &[])],
    in_bar: 4,
    lists: false,
};

/// The `?` screen's columns, which fit the window as it opens.
static COLUMNS: [&[&Screen]; 3] = [
    &[&EVERYWHERE, &ACCOUNTS, &FORM],
    &[&HISTORY, &TREND, &ALLOCATION, &SLICE, &COVER, &MEMBERS],
    &[&STATEMENTS, &STATEMENT, &REVIEW, &SETTINGS, &BACKUPS, &PASS],
];

fn to_accounts(s: &mut State, _: &mut Tx) {
    s.mode = Mode::Browse;
}

/// `⌘,`, from anywhere.
pub fn go_to_settings(s: &mut State, tx: &mut Tx) {
    s.search = None;
    s.show_keys = false;
    s.leave(tx);
    s.open_settings();
}

/// Something `⌘K` can do: a key's work, under the name it goes by there.
#[derive(Clone, Copy)]
pub(super) struct Command {
    pub name: &'static str,
    pub does: &'static str,
    pub keys: &'static str,
    /// It acts on the screen that is open, rather than on the accounts.
    pub anywhere: bool,
    pub act: Act,
}

/// What can be done from here: opening each screen, and what works on any list if this is one.
pub(super) fn commands(s: &State) -> impl Iterator<Item = Command> {
    let here = if screen_below(s).lists { EVERYWHERE.keys } else { &[] };
    ACCOUNTS.keys.iter().map(|b| (b, false)).chain(here.iter().map(|b| (b, true))).filter_map(|(b, anywhere)| {
        Some(Command { name: b.name?, does: b.does, keys: b.keys, anywhere, act: b.on.first()?.1 })
    })
}

/// The screen on show, for its keys. None while the key list itself is open.
pub(super) fn screen(s: &State) -> Option<&'static Screen> {
    match s.search {
        _ if s.show_keys => None,
        Some(_) => Some(&PICKER),
        None => Some(screen_below(s)),
    }
}

/// The same, whatever is open over it.
fn screen_below(s: &State) -> &'static Screen {
    match s.mode {
        Mode::Browse => &ACCOUNTS,
        Mode::History(_) => &HISTORY,
        Mode::Trend => &TREND,
        Mode::Allocation if s.shares.inside.is_some() => &SLICE,
        Mode::Allocation => &ALLOCATION,
        Mode::Members => &MEMBERS,
        Mode::Statements => &STATEMENTS,
        Mode::Statement => &STATEMENT,
        Mode::Review if s.picking_link() => &PICKER,
        Mode::Review => &REVIEW,
        Mode::Backups => &BACKUPS,
        Mode::Settings => &SETTINGS,
        Mode::Cover => &COVER,
        Mode::NewAccount if s.form.type_picker.is_open() => &PICKER,
        Mode::Update(_) if s.accounts.pass.is_some() => &PASS,
        _ => &FORM,
    }
}

/// Keys nothing focused has claimed. Only the lists have single-letter shortcuts, so typing in a
/// form never triggers one.
pub fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
        let mut bindings = EVERYWHERE.keys.iter().flat_map(|b| b.on);
        let Some((_, act)) = bindings.find(|(press, _)| press.is(&ev.key)) else { return false };
        s.said = None;
        s.armed = None;
        act(s, tx);
        return true;
    }
    // The key list sits over the screen; nothing behind it reacts until it closes.
    if s.show_keys {
        if Esc.is(&ev.key) || Char("?").is(&ev.key) {
            s.show_keys = false;
        }
        return true;
    }
    s.said = None;
    let Some(screen) = screen(s).filter(|sc| sc.lists) else { return false };
    let mut bindings = screen.keys.iter().chain(EVERYWHERE.keys).flat_map(|b| b.on);
    let act = bindings.find(|(press, _)| press.is(&ev.key)).map(|(_, act)| *act);
    // Whatever was asked about stays so only if this key is what asked.
    let asked = s.armed.clone();
    if let Some(act) = act {
        act(s, tx);
    }
    if s.armed == asked {
        s.armed = None;
    }
    act.is_some()
}

/// `?`: every key on every screen.
pub(super) fn all_keys(k: &Kit) -> El {
    let section = |sc: &Screen| {
        let heading = text(sc.title).key(format!("keys-{}", sc.title)).font(k.ty.small_medium).color(k.c.text_faint).px(8.0).pt(10.0).pb(2.0);
        let mut c = col().w_full().child(heading);
        // What every list does, and the tabs, are said once: under any list and accounts.
        let said_above = |b: &Binding| {
            [&EVERYWHERE, &ACCOUNTS]
                .iter()
                .take_while(|above| !std::ptr::eq(sc, **above))
                .any(|above| above.keys.iter().any(|a| a.keys == b.keys && a.does == b.does))
        };
        let shown = sc.keys.iter().filter(|b| !said_above(b));
        for b in shown {
            c = c.child(
                row()
                    .w_full()
                    .h(20.0)
                    .px(8.0)
                    .gap(8.0)
                    .center_y()
                    .child(text(b.keys).font(k.ty.ui_medium).color(k.c.text_base).w(96.0))
                    .child(text(b.does).font(k.ty.ui).color(k.c.text_muted)),
            );
        }
        c
    };
    let columns = COLUMNS.iter().map(|screens| screens.iter().fold(col().w(0.0).grow(1.0), |c, sc| c.child(section(sc))));
    row().key("all-keys").w_full().px(16.0).gap(12.0).children(columns).scroll(ScrollSpec::default())
}

/// The bar along the bottom: the main keys of the screen on show.
pub(super) fn hints(s: &State, k: &Kit) -> El {
    if let Some((said, warning)) = &s.said {
        let color = if *warning { k.c.danger.fg } else { k.c.text_base };
        let said = text(said.clone()).key("said").role("alert").font(k.ty.small).color(color).w_full().truncate();
        return bar(k, said);
    }
    let pairs: Vec<(&str, &str)> = match screen(s) {
        None => vec![("esc", "close")],
        Some(sc) => {
            let mut keys: Vec<_> = sc.keys[..sc.in_bar].iter().map(|b| (b.keys, b.does)).collect();
            if sc.lists {
                keys.push(("cmd k", "search"));
                keys.push(("?", "all keys"));
            }
            keys
        }
    };
    let mut hints = row().w_full().gap(18.0).center_y();
    for (keys, action) in pairs {
        hints = hints.child(
            row()
                .gap(6.0)
                .center_y()
                .child(text(keys).font(k.ty.small_medium).color(k.c.text_base))
                .child(text(action).font(k.ty.small).color(k.c.text_muted)),
        );
    }
    bar(k, hints)
}

fn bar(k: &Kit, content: El) -> El {
    let content = row().w_full().max_w(PAGE_WIDTH).px(24.0).py(10.0).child(content);
    col()
        .key("hints")
        .w_full()
        .child(row().w_full().h(1.0).fill(k.c.border_muted))
        .child(row().w_full().justify_center().child(content))
}
