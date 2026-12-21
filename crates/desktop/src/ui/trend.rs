//! Household net worth over time: a chart of every recorded day, and the same days as a list.

use super::chart::chart;
use super::*;

impl State {
    pub(super) fn open_trend(&mut self) {
        self.mode = Mode::Trend;
        self.trend = List::default();
        self.load_trend();
        self.trend.select(self.trend.len());
    }

    /// Re-reads net worth over time, keeping the highlight on the same day.
    pub(super) fn load_trend(&mut self) {
        self.trend.load(read(self.newo.net_worth_over_time()), |(day, _)| *day);
    }

    /// Moves the highlighted day `by` recorded days (negative: earlier).
    pub(super) fn move_trend(&mut self, by: isize, tx: &mut Tx) {
        self.trend.step(by);
        if let Some((day, _)) = self.trend.selected() {
            tx.scroll_into_view(point_key(*day));
        }
    }
}

/// The chart and the list share one highlighted day.
pub(super) fn view(s: &State, k: &Kit) -> El {
    let mut page = col().key("trend").w_full().h_full().px(16.0).child(group_heading(k, "trend-title".into(), "Net worth over time"));
    let Some(&(day, nw)) = s.trend.selected() else {
        return page.child(text("No balances yet. Press esc, then n to add an account.").font(k.ty.ui).color(k.c.text_muted).px(8.0).pt(8.0));
    };
    let previous = s.trend.at().checked_sub(1).map(|i| s.trend[i]);
    let since = match previous {
        Some((d, p)) => format!("{} since {}", (nw.total() - p.total()).signed(), day_label(d)),
        None => "First recorded day".to_owned(),
    };
    let falling = previous.is_some_and(|(_, p)| nw.total() < p.total());
    page = page
        .child(
            row()
                .key("trend-readout")
                .w_full()
                .px(8.0)
                .pt(4.0)
                .pb(12.0)
                .gap(12.0)
                .center_y()
                .child(text(day_label(day)).font(k.ty.ui_medium).color(k.c.text_base))
                .child(text(since).font(figures(k.ty.small)).color(if falling { k.c.danger.fg } else { k.c.text_muted }).grow(1.0))
                .child(text(nw.total().to_string()).font(figures(k.ty.ui_medium)).color(k.c.text_base)),
        )
        .child(chart(k, &s.trend.iter().map(|(d, nw)| (*d, nw.total())).collect::<Vec<_>>(), s.trend.at(), "Net worth"))
        .child(trend_list(s, k).grow(1.0).min_h(0.0));
    page
}

/// Every recorded day, newest first, with what changed since the one before.
fn trend_list(s: &State, k: &Kit) -> El {
    let head = |label: &str| text(label.to_owned()).font(k.ty.small).color(k.c.text_faint).w(130.0).align(rune::Align::End);
    let header = plain_row()
        .h(28.0)
        .child(text("As of").font(k.ty.small).color(k.c.text_faint).grow(1.0))
        .child(head("Assets"))
        .child(head("Liabilities"))
        .child(head("Change"))
        .child(head("Net worth"));
    let mut list = col().key("trend-list").w_full().pb(16.0);
    for i in (0..s.trend.len()).rev() {
        let (day, nw) = s.trend[i];
        let change = i.checked_sub(1).map(|p| nw.total() - s.trend[p].1.total());
        let small = |a: Inr| text(a.to_string()).font(figures(k.ty.small)).color(k.c.text_muted).w(130.0).align(rune::Align::End);
        list = list.child(
            list_row(k, point_key(day), i == s.trend.at(), false, move |s, _| s.trend.select(i))
                .label(masked(format!("{}, net worth {}", day_label(day), nw.total())))
                .child(text(day_label(day)).font(k.ty.ui).color(k.c.text_base).grow(1.0))
                .child(small(nw.assets))
                .child(small(nw.liabilities))
                .child(
                    text(change.map(Inr::signed).unwrap_or_default())
                        .font(figures(k.ty.small))
                        .color(if change.is_some_and(|c| c < Inr::ZERO) { k.c.danger.fg } else { k.c.text_muted })
                        .w(130.0)
                        .align(rune::Align::End),
                )
                .child(
                    text(nw.total().to_string())
                        .font(figures(k.ty.ui_medium))
                        .color(if nw.total() < Inr::ZERO { k.c.danger.fg } else { k.c.text_base })
                        .w(130.0)
                        .align(rune::Align::End),
                ),
        );
    }
    col().w_full().child(header).child(list.scroll(ScrollSpec::default()).grow(1.0).min_h(0.0))
}

fn point_key(d: NaiveDate) -> String {
    format!("point-{}", iso(d))
}
