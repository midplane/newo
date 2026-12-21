//! The household summed up one way at a time: by class, by liquidity, by person, by type. Each is
//! a tab beside the accounts, with the accounts behind the highlighted share.

use newo_core::{Group, NetWorth, share_label};

use super::*;

/// What the accounts are summed up by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum By {
    #[default]
    Class,
    Liquidity,
    Person,
    Type,
}

impl By {
    const ALL: [By; 4] = [By::Class, By::Liquidity, By::Person, By::Type];

    fn label(self) -> &'static str {
        match self {
            By::Class => "Class",
            By::Liquidity => "Liquidity",
            By::Person => "Person",
            By::Type => "Type",
        }
    }

    fn title(self) -> &'static str {
        match self {
            By::Class => "Assets by class",
            By::Liquidity => "Assets by liquidity",
            By::Person => "Net worth by person",
            By::Type => "Accounts by type",
        }
    }
}

#[derive(Default)]
pub(super) struct Shares {
    by: By,
    rows: List<Slice>,
    /// `Enter` moved into the accounts behind the highlighted row: the one highlighted there.
    pub inside: Option<usize>,
}

/// A row: some accounts, what they come to, and what that is a share of.
struct Slice {
    label: String,
    amount: Inr,
    /// Zero for what is owed, which is no share of anything.
    whole: Inr,
    /// Largest first.
    holdings: Vec<Holding>,
}

impl State {
    pub(super) fn open_allocation(&mut self, by: By) {
        self.mode = Mode::Allocation;
        self.shares = Shares { by, ..Shares::default() };
        self.load_allocation();
    }

    /// `left`, `right`: the tab beside this one. The accounts are the first.
    pub(super) fn step_tab(&mut self, by: isize) {
        self.open_tab(open_tab(self).saturating_add_signed(by).min(By::ALL.len() + 1));
    }

    /// `1` to `6`.
    pub(super) fn open_tab(&mut self, i: usize) {
        match i.checked_sub(1) {
            None => self.mode = Mode::Browse,
            Some(i) if i == By::ALL.len() => self.open_cover(),
            Some(i) if self.mode == Mode::Allocation && self.shares.by == By::ALL[i] => {}
            Some(i) => self.open_allocation(By::ALL[i]),
        }
    }

    pub(super) fn load_allocation(&mut self) {
        let a = read(self.newo.allocation());
        let (assets, net) = (a.net_worth.assets, a.net_worth.total());
        fn slices<T>(groups: Vec<Group<T>>, label: impl Fn(&T) -> &str, whole: impl Fn(NetWorth) -> Inr) -> Vec<Slice> {
            let slice = |g: Group<T>| Slice {
                label: label(&g.of).to_owned(),
                amount: g.totals.total(),
                whole: whole(g.totals),
                holdings: g.holdings,
            };
            groups.into_iter().map(slice).collect()
        }
        let rows = match self.shares.by {
            By::Class => slices(a.classes, |c| c.label(), |_| assets),
            By::Liquidity => slices(a.liquidity, |l| l.label(), |_| assets),
            By::Person => slices(a.members, |m| &m.name, |_| net),
            By::Type => slices(a.types, |t| t.label(), |sum| if sum.liabilities > Inr::ZERO { Inr::ZERO } else { assets }),
        };
        self.shares.rows.load(rows, |slice| slice.label.clone());
    }

    pub(super) fn move_allocation(&mut self, by: isize, tx: &mut Tx) {
        self.shares.rows.step(by);
        tx.scroll_into_view(slice_key(self.shares.rows.at()));
        tx.scroll_into_view(ACCOUNTS_TITLE);
    }

    /// `Enter`: into the accounts behind the highlighted row.
    pub(super) fn enter_slice(&mut self, tx: &mut Tx) {
        if self.shares.rows.selected().is_some_and(|s| !s.holdings.is_empty()) {
            self.shares.inside = Some(0);
            tx.scroll_into_view(ACCOUNTS_TITLE);
        }
    }

    pub(super) fn move_inside(&mut self, by: isize, tx: &mut Tx) {
        let (Some(at), Some(slice)) = (self.shares.inside, self.shares.rows.selected()) else { return };
        let at = at.saturating_add_signed(by).min(slice.holdings.len() - 1);
        self.shares.inside = Some(at);
        tx.scroll_into_view(inside_key(slice.holdings[at].account.id));
    }

    /// `Esc`: back out to the rows.
    pub(super) fn leave_slice(&mut self, _: &mut Tx) {
        self.shares.inside = None;
    }

    /// `Enter` on an account: it, highlighted among the accounts; with `history`, its history.
    pub(super) fn go_to_inside(&mut self, history: bool, tx: &mut Tx) {
        let (Some(at), Some(slice)) = (self.shares.inside, self.shares.rows.selected()) else { return };
        let id = slice.holdings[at].account.id;
        self.leave(tx);
        self.go_to_account(id, tx);
        if history {
            self.open_history();
        }
    }
}

/// Which tab is open: the accounts, a summary, or cover.
fn open_tab(s: &State) -> usize {
    match s.mode {
        Mode::Allocation => 1 + s.shares.by as usize,
        Mode::Cover | Mode::NewPolicy | Mode::EditPolicy(_) => 1 + By::ALL.len(),
        _ => 0,
    }
}

/// The accounts and the ways to sum them up, each after its key.
pub(super) fn tabs(s: &State, k: &Kit) -> El {
    let open = open_tab(s);
    let labels = std::iter::once("Accounts").chain(By::ALL.into_iter().map(By::label)).chain(["Cover"]);
    let tab = |(i, label): (usize, &'static str)| {
        let (font, color) = if i == open { (k.ty.ui_medium, k.c.text_base) } else { (k.ty.ui, k.c.text_faint) };
        row()
            .key(format!("tab-{}", i + 1))
            .role("tab")
            .label(label)
            .gap(6.0)
            .center_y()
            .child(text((i + 1).to_string()).font(figures(k.ty.small)).color(k.c.text_faint))
            .child(text(label).font(font).color(color))
            .on_press(move |s: &mut State, _: &mut Tx| {
                // A form open among the accounts isn't lost to a stray click.
                if matches!(s.mode, Mode::Browse | Mode::Allocation | Mode::Cover) {
                    s.open_tab(i);
                }
            })
    };
    row().key("tabs").w_full().px(24.0).pb(6.0).gap(18.0).center_y().children(labels.enumerate().map(tab))
}

/// The shares on the left, the accounts behind the highlighted one on the right.
pub(super) fn view(s: &State, k: &Kit) -> El {
    let by = s.shares.by;
    let title = group_heading(k, "allocation-title".into(), by.title());
    let Some(selected) = s.shares.rows.selected() else {
        return col()
            .key("allocation")
            .px(16.0)
            .child(title)
            .child(text("No accounts yet. Press esc, then n to add one.").font(k.ty.ui).color(k.c.text_muted).px(8.0).pt(8.0));
    };
    let mut groups = col().w(0.0).grow(1.15).child(title);
    for (i, slice) in s.shares.rows.iter().enumerate() {
        groups = groups.child(share_row(s, k, i, &slice.label, slice.amount, slice.whole));
    }

    // The accounts behind the highlighted row.
    let count = count(selected.holdings.len(), "account");
    let mut detail = col()
        .key("allocation-accounts")
        .w(0.0)
        .grow(1.0)
        .child(group_heading(k, ACCOUNTS_TITLE.into(), &format!("{} · {count}", selected.label)));
    for (j, h) in selected.holdings.iter().enumerate() {
        // Within a person, an owner label would repeat; elsewhere, it tells accounts apart.
        let mut name = row().w(0.0).grow(1.0).gap(8.0).center_y().child(text(h.account.name.clone()).font(k.ty.ui).color(k.c.text_base).truncate());
        if by != By::Person {
            name = name.child(text(h.account.owner.name.clone()).font(k.ty.small).color(k.c.text_faint));
        }
        let row = match s.shares.inside {
            // Moved into: a list to pick from, which goes to the account.
            Some(at) => list_row(k, inside_key(h.account.id), at == j, false, move |s, _| s.shares.inside = Some(j)),
            None => plain_row().key(inside_key(h.account.id)),
        };
        detail = detail.child(
            row
                .child(name)
                .child(
                    text(match h.account.kind() {
                        Kind::Asset => share_label(h.latest.amount, selected.amount),
                        Kind::Liability => String::new(),
                    })
                    .font(figures(k.ty.small))
                    .color(k.c.text_muted)
                    .w(36.0)
                    .align(rune::Align::End),
                )
                .child(amount(k, h.account.kind(), h.latest.amount).w(112.0)),
        );
    }

    row()
        .key("allocation")
        .w_full()
        .h_full()
        .px(16.0)
        .gap(24.0)
        .child(groups.scroll(ScrollSpec::default()))
        .child(detail.scroll(ScrollSpec::default()))
}

/// One share: its name, a bar for its share, the share, and the amount.
fn share_row(s: &State, k: &Kit, i: usize, label: &str, part: Inr, whole: Inr) -> El {
    const BAR: f32 = 56.0;
    let fraction = newo_core::share(part, whole).unwrap_or(0.0).clamp(0.0, 1.0) as f32;
    list_row(k, slice_key(i), i == s.shares.rows.at(), false, move |s, _| {
        s.shares.rows.select(i);
        s.shares.inside = None;
    })
        .label(masked(format!("{label}, {part}, {}", share_label(part, whole))))
        .child(text(label.to_owned()).font(k.ty.ui).color(k.c.text_base).grow(1.0).truncate())
        .children((whole > Inr::ZERO).then(|| {
            row()
                .w(BAR)
                .h(4.0)
                .radius(2.0)
                .fill(k.c.layer_03)
                .child(row().w((BAR * fraction).max(if fraction > 0.0 { 2.0 } else { 0.0 })).h(4.0).radius(2.0).fill(k.c.text_muted))
        }))
        .child(text(share_label(part, whole)).font(figures(k.ty.small)).color(k.c.text_muted).w(36.0).align(rune::Align::End))
        .child(
            text(part.to_string())
                .font(figures(k.ty.ui_medium))
                .color(if part < Inr::ZERO { k.c.danger.fg } else { k.c.text_base })
                .w(112.0)
                .align(rune::Align::End),
        )
}

const ACCOUNTS_TITLE: &str = "accounts-title";

fn inside_key(id: i64) -> String {
    format!("allocation-account-{id}")
}

fn slice_key(i: usize) -> String {
    format!("allocation-{i}")
}
