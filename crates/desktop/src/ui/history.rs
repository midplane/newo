//! One account's balances, newest first: correcting, deleting and charting them.

use newo_core::{Entry, Standing};

use super::chart::chart;
use super::*;

#[derive(Default)]
pub(super) struct History {
    /// Newest first.
    pub balances: List<Balance>,
    /// `t`: chart the balances above the list. Stays on between accounts.
    pub chart: bool,
    /// Every entry ever made, newest day first, whether or not it still counts.
    ledger: Vec<Entry>,
    /// `c`: show the entries that no longer count under the ones that do. Stays on between
    /// accounts.
    corrections: bool,
    /// Why the last delete was refused.
    refused: Option<String>,
}

impl State {
    pub(super) fn open_history(&mut self) {
        let Some(id) = self.selected_holding().map(|h| h.account.id) else { return };
        self.history = History { chart: self.history.chart, corrections: self.history.corrections, ..History::default() };
        self.mode = Mode::History(id);
        self.load_history(id);
    }

    /// Re-reads an account's balances, keeping the highlight on the same day.
    pub(super) fn load_history(&mut self, account: i64) {
        self.history.balances.load(read(self.newo.balances(account)), |b| b.as_of);
        self.history.ledger = read(self.newo.ledger(account));
    }

    /// `c`: show or hide what was corrected, and when each balance was recorded.
    pub(super) fn toggle_corrections(&mut self) {
        self.history.corrections = !self.history.corrections;
        if self.history.corrections && self.history.ledger.iter().all(|e| e.standing == Standing::Counts) {
            self.said = Some(("Nothing has been corrected in this account.".into(), false));
        }
    }

    pub(super) fn move_history(&mut self, by: isize, tx: &mut Tx) {
        self.history.refused = None;
        self.history.balances.step(by);
        if let Some(b) = self.history.balances.selected() {
            tx.scroll_into_view(balance_key(b.as_of));
        }
    }

    /// `Enter`/`e`: edit the highlighted balance in place.
    pub(super) fn open_edit_balance(&mut self, tx: &mut Tx) {
        let (Mode::History(account), Some(b)) = (self.mode, self.history.balances.selected().copied()) else { return };
        self.history.refused = None;
        self.form = Form {
            amount: TextEdit::new(b.amount.to_input()),
            as_of: TextEdit::new(iso(b.as_of)),
            ..Form::default()
        };
        self.mode = Mode::EditBalance { account, was: b.as_of };
        tx.focus("form/amount", false);
        tx.scroll_into_view(OPEN_ROW);
    }

    /// `d d`: delete the highlighted balance.
    pub(super) fn delete_history_entry(&mut self) {
        let (Mode::History(account), Some(b)) = (self.mode, self.history.balances.selected().copied()) else { return };
        self.history.refused = None;
        if !self.confirm(Target::Balance(account, b.as_of)) {
            return;
        }
        match self.newo.delete_balance(account, b.as_of) {
            Ok(()) => {
                self.refresh();
                self.said = Some((format!("Deleted {} on {}. Press z twice to bring it back.", b.amount, day_label(b.as_of)), false));
            }
            Err(e) => self.history.refused = Some(e.to_string()),
        }
    }
}

pub(super) fn view(s: &State, k: &Kit, account_id: i64) -> El {
    let Some(h) = s.accounts.list.iter().find(|h| h.account.id == account_id) else { return col() };
    let mut page = col()
        .key("history")
        .w_full()
        .h_full()
        .px(16.0)
        .child(group_heading(k, "history-title".into(), &format!("{} · {} · balance history", h.account.name, h.account.owner.name)));
    let balances = &s.history.balances;
    if s.history.chart && !balances.is_empty() {
        let series: Vec<(NaiveDate, Inr)> = balances.iter().rev().map(|b| (b.as_of, b.amount)).collect();
        let what = match h.account.kind() {
            Kind::Asset => format!("{}'s balance", h.account.name),
            Kind::Liability => format!("What {} owed", h.account.name),
        };
        page = page.child(chart(k, &series, balances.len() - 1 - balances.at(), &what).pt(4.0));
    }
    let mut list = col().w_full().pb(16.0);
    let shown = if s.history.corrections { &s.history.ledger[..] } else { &[] };
    let mut past = shown.iter().filter(|e| e.standing != Standing::Counts).peekable();
    let counted = |day: NaiveDate| shown.iter().find(|e| e.standing == Standing::Counts && e.balance.as_of == day);
    for (i, b) in balances.iter().enumerate() {
        let armed = s.armed == Some(Target::Balance(account_id, b.as_of));
        // A day whose only entries were deleted or undone has no row of its own.
        while let Some(e) = past.next_if(|e| e.balance.as_of > b.as_of) {
            list = list.child(past_row(k, e, true));
        }
        let mut tag = counted(b.as_of).map(source).unwrap_or_default();
        if i == 0 {
            tag = if tag.is_empty() { "current".into() } else { format!("{tag}  ·  current") };
        }
        let row = list_row(k, balance_key(b.as_of), i == balances.at(), armed, move |s, _| {
            if matches!(s.mode, Mode::History(_)) {
                s.history.refused = None;
                s.history.balances.select(i);
            }
        })
        .child(text(day_label(b.as_of)).font(k.ty.ui).color(k.c.text_base).grow(1.0))
        .child(text(tag).font(k.ty.small).color(k.c.text_faint))
        .child(amount(k, h.account.kind(), b.amount).w(130.0));
        let editing = s.mode == (Mode::EditBalance { account: account_id, was: b.as_of });
        list = list.child(if editing { open_row(row, edit_balance_form(s, k, b)) } else { row });
        while let Some(e) = past.next_if(|e| e.balance.as_of == b.as_of) {
            list = list.child(past_row(k, e, false));
        }
    }
    list = list.children(past.map(|e| past_row(k, e, true)));
    let status = match (&s.history.refused, &s.armed) {
        (Some(why), _) => why.clone(),
        (None, Some(Target::Balance(..))) => "Press d again to delete this balance.".into(),
        _ => String::new(),
    };
    let list = list.child(text(status).key("history-status").role("alert").font(k.ty.small).color(k.c.danger.fg).px(8.0).pt(8.0));
    page.child(list.scroll(ScrollSpec::default()).grow(1.0).min_h(0.0))
}

/// An entry that no longer counts: what it said and what became of it. `alone`: its day has no
/// balance above it to belong to.
fn past_row(k: &Kit, e: &Entry, alone: bool) -> El {
    let fate = match e.standing {
        Standing::Counts => String::new(),
        Standing::Replaced => "replaced".into(),
        Standing::Deleted(at) => format!("deleted {}", day_label(at.date_naive())),
        Standing::Undone(at) => format!("undone {}", day_label(at.date_naive())),
    };
    let source = source(e);
    let what = if source.is_empty() { fate } else { format!("{source}  ·  {fate}") };
    plain_row()
        .h(28.0)
        .child(text(if alone { day_label(e.balance.as_of) } else { String::new() }).font(k.ty.small).color(k.c.text_faint).grow(1.0))
        .child(text(what).font(k.ty.small).color(k.c.text_faint))
        .child(text(e.balance.amount.to_string()).font(figures(k.ty.small)).color(k.c.text_faint).w(130.0).align(rune::Align::End))
}

/// Where an entry came from and when, as far as newo knows.
fn source(e: &Entry) -> String {
    let on = e.recorded_at.map(|at| day_label(at.date_naive()));
    match (&e.provider, on) {
        (Some(p), Some(on)) => format!("{}, {on}", import::provider_name(p)),
        (None, Some(on)) => format!("recorded {on}"),
        (_, None) => String::new(),
    }
}

/// Correcting one balance in the history: the same fields as recording one.
fn edit_balance_form(s: &State, k: &Kit, b: &Balance) -> El {
    let f = &s.form;
    let inputs = balance_inputs(k, f);
    let note = match s.form_date() {
        Some(d) if d != b.as_of => format!("Moves this balance from {} to {}.", day_label(b.as_of), day_label(d)),
        _ => format!("Was {} on {}.", b.amount, day_label(b.as_of)),
    };
    form_card(k)
        .child(inputs)
        .child(text(note).key("form/note").font(k.ty.small).color(k.c.text_muted).w_full().wrap())
        .child(form_footer(f, k, "Save balance"))
}

fn balance_key(d: NaiveDate) -> String {
    format!("balance-{}", iso(d))
}
