//! The accounts and what each is worth: the list newo opens on, recording balances (one, or
//! several in turn), and closing an account.

use super::*;

#[derive(Default)]
pub(super) struct Accounts {
    /// The open accounts, and closed ones too while `show_closed`.
    pub list: List<Holding>,
    pub show_closed: bool,
    pub closed_count: usize,
    /// `u` or `U` is walking through the accounts, recording each one's balance in turn.
    pub pass: Option<Pass>,
}

/// An update pass: the accounts still to come, and how far along it is.
pub(super) struct Pass {
    next: Vec<i64>,
    /// 1 for the first account.
    at: usize,
    of: usize,
}

impl State {
    pub(super) fn load_accounts(&mut self) {
        let mut all = read(self.newo.all_holdings());
        let a = &mut self.accounts;
        a.closed_count = all.iter().filter(|h| !h.account.is_open()).count();
        a.show_closed &= a.closed_count > 0;
        all.retain(|h| a.show_closed || h.account.is_open());
        a.list.load(all, |h| h.account.id);
    }

    pub(super) fn selected_holding(&self) -> Option<&Holding> {
        self.accounts.list.selected()
    }

    pub(super) fn select_account(&mut self, id: i64) {
        self.accounts.list.select_where(|h| h.account.id == id);
    }

    /// Highlights account `id`, showing the closed ones if it is one.
    pub(super) fn go_to_account(&mut self, id: i64, tx: &mut Tx) {
        if !self.accounts.list.iter().any(|h| h.account.id == id) {
            self.accounts.show_closed = true;
            self.load_accounts();
        }
        self.select_account(id);
        self.show_selected(tx);
    }

    pub(super) fn move_selection(&mut self, by: isize, tx: &mut Tx) {
        self.accounts.list.step(by);
        self.show_selected(tx);
    }

    fn show_selected(&self, tx: &mut Tx) {
        if let Some(h) = self.selected_holding() {
            tx.scroll_into_view(row_key(h.account.id));
        }
    }

    pub(super) fn open_update(&mut self, tx: &mut Tx) {
        let Some(id) = self.selected_holding().map(|h| h.account.id) else { return };
        self.open_update_on(id, iso(self.today), tx);
    }

    /// The balance form on account `id`, dated `as_of`.
    fn open_update_on(&mut self, id: i64, as_of: String, tx: &mut Tx) {
        self.select_account(id);
        self.form = Form { as_of: TextEdit::new(as_of), ..Form::default() };
        self.mode = Mode::Update(id);
        tx.focus("form/amount", false);
        tx.scroll_into_view(OPEN_ROW);
    }

    /// `u`: record the balances that are due, in turn, from the highlighted account round to the
    /// one above it. With none due, the same as `U`.
    pub(super) fn start_due_pass(&mut self, tx: &mut Tx) {
        let (above, below) = self.accounts.list.split_at(self.accounts.list.at());
        let due: Vec<i64> =
            below.iter().chain(above).filter(|h| h.is_due(self.today)).map(|h| h.account.id).collect();
        if due.is_empty() { self.start_full_pass(tx) } else { self.start_pass(due, tx) }
    }

    /// `U`: record every open account's balance in turn, from the highlighted one down.
    pub(super) fn start_full_pass(&mut self, tx: &mut Tx) {
        let open = self.accounts.list.iter().skip(self.accounts.list.at()).filter(|h| h.account.is_open());
        let ids = open.map(|h| h.account.id).collect();
        self.start_pass(ids, tx);
    }

    fn start_pass(&mut self, ids: Vec<i64>, tx: &mut Tx) {
        let Some((&first, rest)) = ids.split_first() else { return };
        self.accounts.pass = Some(Pass { next: rest.to_vec(), at: 1, of: ids.len() });
        self.open_update_on(first, iso(self.today), tx);
    }

    /// On to the pass's next account, keeping the day typed so far; past the last, it ends.
    pub(super) fn next_in_pass(&mut self, tx: &mut Tx) {
        let as_of = self.form.as_of.text.clone();
        let Some(pass) = self.accounts.pass.as_mut() else { return };
        if pass.next.is_empty() {
            return self.close_form(tx);
        }
        let id = pass.next.remove(0);
        pass.at += 1;
        self.open_update_on(id, as_of, tx);
    }

    /// `x`: close the highlighted account (asking for the day), or reopen it if it is closed.
    pub(super) fn close_or_reopen(&mut self, tx: &mut Tx) {
        let Some(account) = self.selected_holding().map(|h| h.account.clone()) else { return };
        if account.is_open() {
            self.form = Form { as_of: TextEdit::new(iso(self.today)), ..Form::default() };
            self.mode = Mode::Close(account.id);
            tx.focus("form/as_of", false);
            tx.scroll_into_view(OPEN_ROW);
        } else {
            self.newo.reopen_account(account.id).expect("reopening a closed account");
            self.refresh();
        }
    }

    /// `c`: show or hide closed accounts, keeping the highlight where it can.
    pub(super) fn toggle_closed(&mut self, tx: &mut Tx) {
        if self.accounts.closed_count == 0 {
            return;
        }
        self.accounts.show_closed = !self.accounts.show_closed;
        self.refresh();
        self.show_selected(tx);
    }
}

pub(super) fn view(s: &State, k: &Kit) -> El {
    if s.accounts.list.is_empty() {
        let prompt = if s.members.is_empty() {
            "Press m to add the household's members, then n to add accounts.\nTo look around first, press o for a made-up household."
        } else if s.accounts.closed_count > 0 {
            "Every account is closed. Press c to see them, or n to add one."
        } else {
            "No accounts yet. Press n to add the first one."
        };
        let lines = prompt.lines().map(|line| text(line).font(k.ty.ui).color(k.c.text_muted));
        return col().key("empty").center().gap(4.0).children(lines);
    }
    let mut list = col().key("accounts").w_full().px(16.0).pb(16.0);
    let mut owner = None;
    for (i, h) in s.accounts.list.iter().enumerate() {
        if owner != Some(h.account.owner.id) {
            owner = Some(h.account.owner.id);
            list = list.child(group_heading(k, format!("owner-{}", h.account.owner.id), &h.account.owner.name));
        }
        let row = account_row(s, k, i, h);
        list = list.child(match s.mode {
            Mode::Update(id) if id == h.account.id => open_row(row, update_form(s, k, h)),
            Mode::Close(id) if id == h.account.id => open_row(row, close_form(s, k, h)),
            _ => row,
        });
    }
    list.scroll(ScrollSpec::default())
}

fn account_row(s: &State, k: &Kit, i: usize, h: &Holding) -> El {
    if let Some(closed) = h.account.closed_on {
        return closed_row(s, k, i, h, closed);
    }
    // A balance that is due an update says how old it is instead of its date.
    let (as_of, color) = if h.is_due(s.today) {
        (format!("{} days ago", (s.today - h.latest.as_of).num_days()), k.c.text_base)
    } else {
        (day_label(h.latest.as_of), k.c.text_faint)
    };
    account_list_row(s, k, i, h)
        .label(format!("{}, {}", h.account.name, h.account.owner.name))
        .child(text(h.account.name.clone()).font(k.ty.ui).color(k.c.text_base).grow(1.0).truncate())
        .child(text(h.account.account_type.label()).font(k.ty.small).color(k.c.text_faint))
        .child(text(as_of).font(k.ty.small).color(color).w(date_width(s)).align(rune::Align::End))
        .child(amount(k, h.account.kind(), h.latest.amount).w(130.0))
}

/// A closed account, shown while `c` is on: faint, with the day it closed in place of its balance
/// date, and its last balance for reference.
fn closed_row(s: &State, k: &Kit, i: usize, h: &Holding, closed: NaiveDate) -> El {
    account_list_row(s, k, i, h)
        .label(format!("{}, {}, closed", h.account.name, h.account.owner.name))
        .child(text(h.account.name.clone()).font(k.ty.ui).color(k.c.text_muted).grow(1.0).truncate())
        .child(text(h.account.account_type.label()).font(k.ty.small).color(k.c.text_faint))
        .child(
            text(format!("Closed {}", day_label(closed)))
                .font(k.ty.small)
                .color(k.c.text_faint)
                // In place of an open row's date.
                .w(date_width(s))
                .align(rune::Align::End),
        )
        .child(
            text(match h.account.kind() {
                Kind::Asset => h.latest.amount.to_string(),
                Kind::Liability => format!("−{}", h.latest.amount),
            })
            .font(figures(k.ty.ui))
            .color(k.c.text_faint)
            .align(rune::Align::End)
            .w(130.0),
        )
}

/// Room for the day of a balance, or for `Closed 30 Nov 2024` while closed accounts show.
fn date_width(s: &State) -> f32 {
    if s.accounts.show_closed { 124.0 } else { 92.0 }
}

fn update_form(s: &State, k: &Kit, h: &Holding) -> El {
    let f = &s.form;
    let inputs = balance_inputs(k, f);
    // Only the newest balance counts, so say so before an older one is saved.
    let note = match s.form_date() {
        Some(d) if d < h.latest.as_of => format!(
            "This is older than the current balance ({} on {}), so it goes into history and the total won't change.",
            h.latest.amount,
            day_label(h.latest.as_of)
        ),
        Some(d) if d == h.latest.as_of => format!("Replaces the {} recorded on {}.", h.latest.amount, day_label(d)),
        _ => format!("Currently {} as of {}.", h.latest.amount, day_label(h.latest.as_of)),
    };
    let (note, save) = match &s.accounts.pass {
        Some(p) => (format!("{} of {}. {note} Leave it empty to skip.", p.at, p.of), "Save, next"),
        None => (note, "Save balance"),
    };
    form_card(k)
        .child(inputs)
        .child(text(note).key("form/note").font(k.ty.small).color(k.c.text_muted).w_full().wrap())
        .child(form_footer(f, k, save))
}

fn close_form(s: &State, k: &Kit, h: &Holding) -> El {
    let f = &s.form;
    let note = format!(
        "{} stops counting toward net worth after this day. Its balances stay in its history; press c to see closed accounts.",
        h.account.name
    );
    form_card(k)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .child(input(k, f, &f.as_of, "Closed on", "YYYY-MM-DD", "as_of", |s| &mut s.form.as_of).w(340.0)),
        )
        .child(text(note).key("form/note").font(k.ty.small).color(k.c.text_muted).w_full().wrap())
        .child(form_footer(f, k, "Close account"))
}

fn account_list_row(s: &State, k: &Kit, i: usize, h: &Holding) -> El {
    list_row(k, row_key(h.account.id), i == s.accounts.list.at(), false, move |s, tx| {
        if s.mode == Mode::Browse {
            s.accounts.list.select(i);
            tx.blur();
        }
    })
}
