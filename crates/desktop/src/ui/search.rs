//! `⌘K`: find an account, a holding, a statement or anything newo does, and go to it.

use rune::Color;
use rune_kit::{Dialog, TextInput};

use super::*;

#[derive(Default)]
pub(super) struct Search {
    typed: TextEdit,
    /// Everything there is to find, in the order shown before anything is typed.
    all: Vec<Item>,
    /// What matches, best first, as places in `all`.
    found: List<usize>,
}

struct Item {
    name: String,
    /// What sets it apart: an account's type and owner, where a holding is.
    note: String,
    /// Words it is found by but doesn't show.
    also: String,
    /// At the end of the row: an amount, or the key that does the same.
    end: String,
    go: Go,
}

#[derive(Clone)]
enum Go {
    Accounts,
    Account(i64),
    /// A holding on this statement, in this account.
    Holding { document: i64, account: Option<i64>, isin: String },
    Statement(i64),
    Policy(i64),
    Run(keys::Command),
}

impl State {
    /// `⌘K`: opens the search, or closes it.
    pub fn toggle_search(&mut self, tx: &mut Tx) {
        if self.search.take().is_some() {
            return;
        }
        self.show_keys = false;
        self.search = Some(Search::default());
        self.load_search();
        tx.focus(FIELD, false);
    }

    /// Re-reads what can be found, keeping what was typed.
    pub(super) fn load_search(&mut self) {
        if self.search.is_none() {
            return;
        }
        let all = self.findable();
        if let Some(search) = &mut self.search {
            search.all = all;
            search.find();
        }
    }

    fn findable(&self) -> Vec<Item> {
        let mut all = Vec::new();
        if self.mode != Mode::Browse {
            all.push(Item { name: "Accounts".into(), note: String::new(), also: "home net worth".into(), end: "esc".into(), go: Go::Accounts });
        }
        all.extend(keys::commands(self).map(|c| Item {
            name: c.name.into(),
            note: String::new(),
            also: c.does.into(),
            end: c.keys.into(),
            go: Go::Run(c),
        }));
        let (open, closed): (Vec<_>, Vec<_>) = read(self.newo.all_holdings()).into_iter().partition(|h| h.account.is_open());
        all.extend(open.into_iter().map(account_item));
        for c in read(self.newo.latest_contents()) {
            for group in c.groups {
                let place = group.account.as_ref().map_or_else(|| "Left out".to_owned(), import::account_name);
                all.extend(group.positions.into_iter().map(|p| Item {
                    name: p.name,
                    note: place.clone(),
                    also: p.isin.clone(),
                    end: p.value.now.to_string(),
                    go: Go::Holding { document: c.document.id, account: group.account.as_ref().map(|h| h.account.id), isin: p.isin },
                }));
            }
        }
        all.extend(read(self.newo.documents()).into_iter().map(|d| Item {
            name: format!("{}, {}", import::provider_name(&d.provider), day_label(d.statement_date)),
            note: d.holder,
            also: "statement".into(),
            end: d.total.to_string(),
            go: Go::Statement(d.id),
        }));
        let (held, ended): (Vec<_>, Vec<_>) = read(self.newo.policies()).into_iter().partition(|p| p.is_held());
        let policy = |p: newo_core::Policy| {
            let mut note = format!("{} · {}", p.kind.label(), p.covers_names());
            if let Some(v) = &p.vehicle {
                note = format!("{note} · {v}");
            }
            if !p.is_held() {
                note.push_str(" · ended");
            }
            let also = [p.insurer.as_deref(), p.number.as_deref(), Some("policy insurance")].into_iter().flatten().collect::<Vec<_>>().join(" ");
            Item { name: p.name, note, also, end: p.sum_insured.to_string(), go: Go::Policy(p.id) }
        };
        all.extend(held.into_iter().map(policy));
        all.extend(closed.into_iter().map(account_item));
        all.extend(ended.into_iter().map(policy));
        all
    }

    fn move_found(&mut self, by: isize, tx: &mut Tx) {
        let Some(search) = &mut self.search else { return };
        search.found.step(by);
        tx.scroll_into_view(found_key(search.found.at()));
    }

    /// `Enter`: goes to the highlighted one, leaving whatever was open as `Esc` would.
    fn go_to_found(&mut self, tx: &mut Tx) {
        let Some(go) = self.search.as_ref().and_then(|s| s.found.selected().map(|&i| s.all[i].go.clone())) else { return };
        self.search = None;
        self.armed = None;
        if let Go::Run(command) = &go && command.anywhere {
            return (command.act)(self, tx);
        }
        self.leave(tx);
        match go {
            Go::Accounts => {}
            Go::Run(command) => (command.act)(self, tx),
            Go::Account(id) => self.go_to_account(id, tx),
            Go::Policy(id) => self.go_to_policy(id, tx),
            Go::Statement(id) => {
                self.open_statements();
                self.read_document(id, None, tx);
            }
            Go::Holding { document, account, isin } => {
                self.open_statements();
                self.read_document(document, None, tx);
                self.show_position(account, &isin, tx);
            }
        }
    }
}

impl Search {
    /// Every word typed has to be somewhere in an item. Best are the names that start with what
    /// was typed, then those with a word that does; otherwise they stay in order.
    fn find(&mut self) {
        let typed = self.typed.text.to_lowercase();
        let words: Vec<&str> = typed.split_whitespace().collect();
        let mut found: Vec<(u8, usize)> =
            self.all.iter().enumerate().filter_map(|(i, item)| Some((item.rank(&words)?, i))).collect();
        found.sort();
        self.found = List::new(found.into_iter().map(|(_, i)| i).collect());
    }
}

impl Item {
    /// How well it matches, 0 being best. None: it doesn't.
    fn rank(&self, words: &[&str]) -> Option<u8> {
        let name = self.name.to_lowercase();
        let rest = format!("{} {}", self.note, self.also).to_lowercase();
        let starts = |s: &str, w: &str| s.split(|c: char| !c.is_alphanumeric()).any(|part| part.starts_with(w));
        words.iter().enumerate().try_fold(0, |worst, (i, w)| {
            let rank = match () {
                _ if i == 0 && name.starts_with(w) => 0,
                _ if starts(&name, w) => 1,
                _ if starts(&rest, w) => 2,
                _ if name.contains(w) || rest.contains(w) => 3,
                _ => return None,
            };
            Some(worst.max(rank))
        })
    }
}

fn account_item(h: Holding) -> Item {
    let about = format!("{} · {}", h.account.account_type.label(), h.account.owner.name);
    Item {
        note: match h.account.closed_on {
            None => about,
            Some(day) => format!("{about} · closed {}", day_label(day)),
        },
        end: match h.account.kind() {
            Kind::Asset => h.latest.amount.to_string(),
            Kind::Liability => format!("−{}", h.latest.amount),
        },
        go: Go::Account(h.account.id),
        also: String::new(),
        name: h.account.name,
    }
}

const FIELD: &str = "search/field";

pub(super) fn view(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let Some(search) = &s.search else { return };
    let field = TextInput::new(&search.typed)
        .label("Search")
        .placeholder("Accounts, holdings, statements, anything newo does")
        .width(None)
        .plain()
        .on_edit(|s: &mut State| &mut s.search.get_or_insert_default().typed)
        .on_change(|s: &mut State, tx: &mut Tx| {
            if let Some(search) = &mut s.search {
                search.find();
                tx.scroll_into_view(found_key(0));
            }
        })
        .on_submit(State::go_to_found)
        .on_key_preview(|s: &mut State, ev, tx| {
            match ev.key {
                Key::Down => s.move_found(1, tx),
                Key::Up => s.move_found(-1, tx),
                _ => return false,
            }
            true
        })
        .build(k)
        .key(FIELD);
    let rows = search.found.iter().enumerate().map(|(at, &i)| found_row(k, at, at == search.found.at(), &search.all[i]));
    let list = if search.found.is_empty() {
        col().w_full().child(text("Nothing matches.").font(k.ty.ui).color(k.c.text_muted).px(16.0).py(10.0))
    } else {
        col().key("found").w_full().padding(8.0).children(rows).scroll(ScrollSpec::default())
    };
    let body = col()
        .w_full()
        .h_full()
        .child(row().w_full().px(8.0).py(8.0).child(field.grow(1.0)))
        .child(row().w_full().h(1.0).fill(k.c.border_muted))
        .child(list.grow(1.0).min_h(0.0));
    Dialog::new("search", "Search")
        .open(true)
        .header(false)
        .width(600.0)
        .height(440.0)
        .on_close(|s: &mut State| s.search = None)
        .child(body)
        .build(k, layer);
}

fn found_row(k: &Kit, at: usize, selected: bool, item: &Item) -> El {
    let go = move |s: &mut State, tx: &mut Tx| {
        if let Some(search) = &mut s.search {
            search.found.select(at);
        }
        s.go_to_found(tx);
    };
    let (font, color) = match item.go {
        Go::Run(_) | Go::Accounts => (k.ty.small, k.c.text_faint),
        _ if item.end.starts_with('−') => (figures(k.ty.ui), k.c.danger.fg),
        _ => (figures(k.ty.ui), k.c.text_base),
    };
    list_row(k, found_key(at), selected, false, go)
        .fill(if selected { k.c.layer_03 } else { Color::TRANSPARENT })
        .label(masked(format!("{} {}", item.name, item.note)))
        .child(text(item.name.clone()).font(k.ty.ui).color(k.c.text_base).shrink().min_w(0.0).truncate())
        .child(text(item.note.clone()).font(k.ty.small).color(k.c.text_faint).grow(1.0))
        .child(text(item.end.clone()).font(font).color(color))
}

fn found_key(at: usize) -> String {
    format!("found-{at}")
}
