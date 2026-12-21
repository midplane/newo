//! Amounts over time as a line, with its gridlines, dates and highlighted day.

use rune::{Color, Shape, canvas_with};

use super::*;

/// The chart's height, and the room above and below its plot for the first and last axis labels.
const CHART_H: f32 = 220.0;
const CHART_PAD: f32 = 9.0;

/// Space either side of the line, so the marker on the first and last day isn't clipped.
const CHART_INSET: f32 = 6.0;

/// The amount labels to the right of the chart.
const AXIS_W: f32 = 72.0;

/// `series` (oldest first) as a line, with amount gridlines, date ticks, and a marker on the
/// `selected` day. `what` names it for screen readers.
pub(super) fn chart(k: &Kit, series: &[(NaiveDate, Inr)], selected: usize, what: &str) -> El {
    let totals: Vec<i64> = series.iter().map(|(_, a)| a.paise()).collect();
    let ticks = amount_ticks(totals.iter().copied().min().unwrap_or(0).min(0), totals.iter().copied().max().unwrap_or(0).max(0));
    let (low, high) = (ticks[0] as f64, ticks[ticks.len() - 1] as f64);
    let y = move |paise: i64| CHART_PAD + ((high - paise as f64) / (high - low)) as f32 * (CHART_H - 2.0 * CHART_PAD);

    let first = series[0].0;
    let last = series[series.len() - 1].0;
    let span = (last - first).num_days().max(1) as f32;
    let single = series.len() == 1;
    let at = move |d: NaiveDate| if single { 0.5 } else { (d - first).num_days() as f32 / span };
    let points: Vec<(f32, f32)> = series.iter().map(|(d, a)| (at(*d), y(a.paise()))).collect();
    let (tick_names, tick_days) = time_ticks(first, last);
    let tick_marks: Vec<f32> = tick_days.iter().map(|d| at(*d)).collect();
    let grid: Vec<f32> = ticks.iter().map(|t| y(*t)).collect();
    let marks = tick_marks.clone();
    let (line, rule, marker, ring) = (k.c.text_base, k.c.border_muted, k.c.text_faint, k.c.bg_base);

    let plot = canvas_with(move |[w, _], _| {
        let x = |f: f32| CHART_INSET + f * (w - 2.0 * CHART_INSET);
        let mut shape = Shape::new();
        for gy in &grid {
            shape = shape.rect([0.0, gy.round() - 0.5, w, 1.0], rule);
        }
        // Ticks run upward from the lowest amount, so the first gridline is the bottom one.
        let base = grid[0];
        for f in &marks {
            shape = shape.rect([x(*f).round() - 0.5, base, 1.0, 5.0], rule);
        }
        let (sx, sy) = (x(points[selected].0), points[selected].1);
        shape = shape.rect([sx.round() - 0.5, CHART_PAD, 1.0, base - CHART_PAD], marker);
        let line_points: Vec<[f32; 2]> = points.iter().map(|(f, py)| [x(*f), *py]).collect();
        shape = if line_points.len() > 1 { shape.stroke(line_points, 1.5, line) } else { shape };
        dot(dot(shape, [sx, sy], 5.5, ring), [sx, sy], 3.5, line)
    })
    .key("trend-chart")
    .role("img")
    .label(format!("{what} from {} to {}", day_label(first), day_label(last)))
    .grow(1.0)
    .h(CHART_H);

    // Amount labels beside their gridlines, stacked with spacers since the chart's height is fixed.
    let mut axis = col().w(AXIS_W).h(CHART_H).pl(10.0);
    let mut top = 0.0;
    for t in ticks.iter().rev() {
        let label_top = y(*t) - 8.0;
        axis = axis.child(col().h(label_top - top)).child(
            text(Inr::from_paise(*t).compact()).font(figures(k.ty.small)).color(k.c.text_faint).h(16.0),
        );
        top = label_top + 16.0;
    }

    // Date labels, each starting at its tick: the row is split into spans weighted by days.
    // Without a tick in range, the first and last days stand at either end.
    let label = |t: String| text(t).font(figures(k.ty.small)).color(k.c.text_faint).pt(2.0);
    let mut labels = row().w_full().h(20.0).px(CHART_INSET);
    if single {
        // One point sits in the middle, so its day does too.
        labels = labels.justify_center().child(label(day_label(first)));
    } else if tick_names.is_empty() {
        labels = labels.child(label(day_label(first)).grow(1.0)).child(label(day_label(last)));
    } else {
        labels = labels.child(col().w(0.0).grow(tick_marks[0]));
        for (i, name) in tick_names.into_iter().enumerate() {
            let next = tick_marks.get(i + 1).copied().unwrap_or(1.0);
            labels = labels.child(col().w(0.0).grow(next - tick_marks[i]).child(label(name).pl(4.0)));
        }
    }

    col()
        .w_full()
        .px(8.0)
        .pb(12.0)
        .child(row().w_full().child(plot).child(axis))
        .child(row().w_full().child(labels.grow(1.0)).child(col().w(AXIS_W)))
}

/// Ticks along the time axis, with their labels: each new year across two years or more, else
/// each new month (named with its year in January, or by the year alone across more than a
/// year, where the months are too narrow for both). Empty when no boundary falls in range.
fn time_ticks(first: NaiveDate, last: NaiveDate) -> (Vec<String>, Vec<NaiveDate>) {
    let by_year = (last - first).num_days() >= 730;
    let narrow = (last - first).num_days() > 366;
    let mut ticks = Vec::new();
    let mut d = first;
    loop {
        d = match (by_year, d.month()) {
            (true, _) => NaiveDate::from_ymd_opt(d.year() + 1, 1, 1),
            (false, 12) => NaiveDate::from_ymd_opt(d.year() + 1, 1, 1),
            (false, m) => NaiveDate::from_ymd_opt(d.year(), m + 1, 1),
        }
        .expect("the first of a month is a day");
        if d > last {
            break;
        }
        ticks.push(d);
    }
    let names = ticks
        .iter()
        .map(|d| match (by_year, d.month()) {
            (true, _) => d.year().to_string(),
            (false, 1) if narrow => d.year().to_string(),
            (false, 1) => d.format("%b %Y").to_string(),
            (false, _) => d.format("%b").to_string(),
        })
        .collect();
    (names, ticks)
}

/// A filled circle.
fn dot(shape: Shape, [x, y]: [f32; 2], r: f32, color: Color) -> Shape {
    shape.rounded_rect([x - r, y - r, 2.0 * r, 2.0 * r], r, color)
}

/// Gridline amounts in paise from at or below `low` to at or above `high`: zero and three to five
/// round steps (1, 2 or 5 of a power of ten rupees).
fn amount_ticks(low: i64, high: i64) -> Vec<i64> {
    let range = ((high - low) as f64 / 100.0).max(1.0);
    let rough = range / 4.0;
    let power = 10f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0].iter().map(|m| m * power).find(|s| *s >= rough).unwrap_or(10.0 * power);
    let step = (step * 100.0) as i64;
    let start = low.div_euclid(step) * step;
    let end = -((-high).div_euclid(step)) * step;
    (0..=((end - start) / step).max(1)).map(|i| start + i * step).collect()
}
