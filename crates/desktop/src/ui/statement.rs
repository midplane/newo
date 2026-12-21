//! An imported statement: what it held, and what changed since the one before.

use newo_core::{Change, Contents, Position, Units};

use super::import::account_name;
use super::*;

/// The statement on screen.
pub(super) struct Reading {
    pub contents: Contents,
    /// Every position, as (group, place in it).
    rows: List<(usize, usize)>,
}

impl Reading {
    fn new(contents: Contents) -> Reading {
        Reading { rows: List::new(rows(&contents)), contents }
    }
}

fn rows(c: &Contents) -> Vec<(usize, usize)> {
    c.groups.iter().enumerate().flat_map(|(g, group)| (0..group.positions.len()).map(move |p| (g, p))).collect()
}

impl State {
    /// `Enter` on an imported statement: show what it held.
    pub(super) fn read_document(&mut self, id: i64, password: Option<&str>, tx: &mut Tx) {
        self.import.notice = None;
        match self.newo.contents(id, password) {
            Ok(contents) => {
                self.close_to_statements(tx);
                self.import.reading = Some(Reading::new(contents));
                self.mode = Mode::Statement;
            }
            Err(e) if e.field() == Some("password") => self.ask_password(import::Locked::Kept(id), e, tx),
            Err(e) => {
                self.close_to_statements(tx);
                self.import.notice = Some((e.to_string(), true));
            }
        }
    }

    /// Works the statement out again after the database changed. If it is gone, because its import
    /// was undone, goes back to the list.
    pub(super) fn reread(&mut self) {
        let Some(r) = &mut self.import.reading else { return };
        if let Ok(contents) = self.newo.contents(r.contents.document.id, None) {
            r.rows.load(rows(&contents), |row| *row);
            r.contents = contents;
        } else {
            self.import.reading = None;
            self.mode = Mode::Statements;
            self.load_documents();
        }
    }

    /// Highlights the holding `isin` in `account`, on the statement just opened.
    pub(super) fn show_position(&mut self, account: Option<i64>, isin: &str, tx: &mut Tx) {
        let Some(r) = &mut self.import.reading else { return };
        let groups = &r.contents.groups;
        r.rows.select_where(|&(g, p)| {
            groups[g].account.as_ref().map(|h| h.account.id) == account && groups[g].positions[p].isin == isin
        });
        tx.scroll_into_view(position_key(r.rows.at()));
    }

    pub(super) fn move_position(&mut self, by: isize, tx: &mut Tx) {
        let Some(r) = &mut self.import.reading else { return };
        r.rows.step(by);
        // Going back to the top brings the first heading back too.
        tx.scroll_into_view(if r.rows.at() == 0 { "held-0".to_owned() } else { position_key(r.rows.at()) });
    }
}

pub(super) fn view(s: &State, k: &Kit) -> El {
    let Some(r) = &s.import.reading else { return col() };
    let c = &r.contents;
    let since = match &c.since {
        Some(Ok(day)) => format!("Changes are since {}.", day_label(*day)),
        Some(Err(why)) => format!("Couldn't compare with the statement before: {why}"),
        None => "The first statement, so there is nothing to compare it with yet.".to_owned(),
    };
    let title = format!("{} · {}", import::provider_name(&c.document.provider), c.document.holder);
    let head = col()
        .w_full()
        .child(group_heading(k, "statement-title".into(), &title))
        .child(
            row()
                .w_full()
                .px(8.0)
                .gap(12.0)
                .center_y()
                .child(text(day_label(c.document.statement_date)).font(k.ty.ui_medium).color(k.c.text_base).grow(1.0))
                .child(changed(k, c.total))
                .child(worth(k, c.total.now, true)),
        )
        .child(text(since).key("since").font(k.ty.small).color(k.c.text_muted).w_full().wrap().px(8.0).pt(2.0).pb(6.0));

    let mut list = col().key("statement-list").w_full().pb(16.0);
    let mut i = 0;
    for (g, group) in c.groups.iter().enumerate() {
        let name = group.account.as_ref().map_or_else(|| "Left out".to_owned(), account_name);
        list = list.child(
            plain_row()
                .key(format!("held-{g}"))
                .mt(if g == 0 { 4.0 } else { 14.0 })
                .child(text(name).font(k.ty.ui_medium).color(k.c.text_base).grow(1.0).truncate())
                .child(changed(k, group.total))
                .child(worth(k, group.total.now, true)),
        );
        for p in &group.positions {
            list = list.child(position_row(k, i, i == r.rows.at(), p));
            i += 1;
        }
    }
    col()
        .key("statement")
        .w_full()
        .h_full()
        .px(16.0)
        .child(head)
        .child(list.scroll(ScrollSpec::default()).grow(1.0).min_h(0.0))
        .children(import::notice(s, k).map(|n| n.px(8.0).py(8.0)))
}

fn position_row(k: &Kit, i: usize, selected: bool, p: &Position) -> El {
    let gone = p.units == Units::ZERO;
    let name = text(p.name.clone())
        .font(k.ty.ui)
        .color(if gone { k.c.text_muted } else { k.c.text_base })
        .w_full()
        .truncate();
    let traded = match p.units_before {
        Some(_) if gone => None,
        Some(Units::ZERO) => Some("new".to_owned()),
        Some(before) if before != p.units => Some(privacy::figure((p.units - before).signed())),
        _ => None,
    };
    let held = match p.units_before {
        Some(before) if gone => format!("had {} units", privacy::figure(before.to_string())),
        _ => format!("{} units", privacy::figure(p.units.to_string())),
    };
    let press = move |s: &mut State, _: &mut Tx| {
        if let Some(r) = &mut s.import.reading {
            r.rows.select(i);
        }
    };
    list_row(k, position_key(i), selected, false, press)
        .h(if p.caution.is_some() { 54.0 } else { 36.0 })
        .child(
            col()
                .w(0.0)
                .grow(1.0)
                .pl(12.0)
                .child(name)
                .children(p.caution.clone().map(|c| text(c).font(k.ty.small).color(k.c.text_muted).w_full().truncate())),
        )
        .child(
            row()
                .w(150.0)
                .gap(8.0)
                .center_y()
                .justify_end()
                .children(traded.map(|t| text(t).font(figures(k.ty.small_medium)).color(k.c.text_base)))
                .child(text(held).font(figures(k.ty.small)).color(k.c.text_faint)),
        )
        .child(changed(k, p.value))
        .child(worth(k, p.value.now, false))
}

/// How much an amount moved since the statement before; empty when there is none, or it didn't.
fn changed(k: &Kit, c: Change) -> El {
    let by = c.by().filter(|by| by.paise().abs() >= 50).map(|by| by.signed()).unwrap_or_default();
    text(by).font(figures(k.ty.small)).color(k.c.text_muted).w(92.0).align(rune::Align::End)
}

fn worth(k: &Kit, value: Inr, strong: bool) -> El {
    text(value.to_string())
        .font(figures(if strong { k.ty.ui_medium } else { k.ty.ui }))
        .color(k.c.text_base)
        .w(112.0)
        .align(rune::Align::End)
}

fn position_key(i: usize) -> String {
    format!("position-{i}")
}
