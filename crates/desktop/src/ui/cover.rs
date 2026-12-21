//! Insurance: each person's health and life cover, and the policies behind it, with when each
//! must be renewed. Policies protect; they don't count toward net worth.

use newo_core::{Cover, Policy, PolicyDraft, PolicyKind, Renewal};

use super::form::{Problem, choice, pair};
use super::*;

#[derive(Default)]
pub(super) struct Policies {
    /// Held ones, and ended ones too while `show_ended`; held first, by kind, then by name.
    pub list: List<Policy>,
    pub show_ended: bool,
    ended: usize,
    cover: Vec<Cover>,
    /// Held policies due within a month or overdue.
    pub due: usize,
}

impl State {
    pub(super) fn load_policies(&mut self) {
        let mut all = read(self.newo.policies());
        let p = &mut self.policies;
        p.due = all.iter().filter(|p| p.renewal(self.today) != Renewal::Later).count();
        p.ended = all.iter().filter(|p| !p.is_held()).count();
        p.show_ended &= p.ended > 0;
        all.retain(|x| p.show_ended || x.is_held());
        p.list.load(all, |x| x.id);
        p.cover = read(self.newo.cover());
    }

    pub(super) fn open_cover(&mut self) {
        self.mode = Mode::Cover;
    }

    pub(super) fn move_policy(&mut self, by: isize, tx: &mut Tx) {
        self.policies.list.step(by);
        self.show_policy(tx);
    }

    fn show_policy(&self, tx: &mut Tx) {
        if let Some(p) = self.policies.list.selected() {
            tx.scroll_into_view(policy_key(p.id));
        }
    }

    /// `c`: show or hide ended policies.
    pub(super) fn toggle_ended(&mut self, tx: &mut Tx) {
        if self.policies.ended == 0 {
            self.said = Some(("No policy has ended.".into(), false));
            return;
        }
        self.policies.show_ended = !self.policies.show_ended;
        self.load_policies();
        self.show_policy(tx);
    }

    /// `r`: the highlighted policy was renewed, or its premium paid: its date moves a year on.
    pub(super) fn renew_policy(&mut self, _: &mut Tx) {
        let Some(p) = self.policies.list.selected().cloned() else { return };
        self.said = Some(match self.newo.renew_policy(p.id) {
            Ok(next) => (format!("{}: {} {}. Press Enter if the premium changed.", p.name, p.kind.date_label().to_lowercase(), day_label(next)), false),
            Err(e) => (e.to_string(), true),
        });
        self.refresh();
    }

    /// Opens the Cover tab on policy `id`, showing the ended ones if it is one.
    pub(super) fn go_to_policy(&mut self, id: i64, tx: &mut Tx) {
        self.open_cover();
        if !self.policies.list.iter().any(|p| p.id == id) {
            self.policies.show_ended = true;
            self.load_policies();
        }
        self.policies.list.select_where(|p| p.id == id);
        self.show_policy(tx);
    }

    /// `x`: the highlighted policy is no longer held, or is held again.
    pub(super) fn end_or_reinstate(&mut self, tx: &mut Tx) {
        let Some(p) = self.policies.list.selected().cloned() else { return };
        let done = if p.is_held() { self.newo.end_policy(p.id) } else { self.newo.reinstate_policy(p.id) };
        self.said = Some(match done {
            Ok(()) if p.is_held() && !self.policies.show_ended => (format!("{} has ended. Press c to see ended policies.", p.name), false),
            Ok(()) if p.is_held() => (format!("{} has ended.", p.name), false),
            Ok(()) => (format!("{} is held again.", p.name), false),
            Err(e) => (e.to_string(), true),
        });
        self.refresh();
        self.show_policy(tx);
    }

    pub(super) fn open_new_policy(&mut self, tx: &mut Tx) {
        if self.members.is_empty() {
            return self.open_new_member(tx);
        }
        self.form = Form { policy_kind: PolicyKind::Health, ..Form::default() };
        self.mode = Mode::NewPolicy;
        tx.focus("form/name", false);
        tx.scroll_into_view(OPEN_ROW);
    }

    pub(super) fn open_edit_policy(&mut self, tx: &mut Tx) {
        let Some(p) = self.policies.list.selected().cloned() else { return };
        let fields = [
            ("insurer", p.insurer.clone().unwrap_or_default()),
            ("number", p.number.clone().unwrap_or_default()),
            ("covers", p.covers_names()),
            ("vehicle", p.vehicle.clone().unwrap_or_default()),
            ("sum_insured", p.sum_insured.to_input()),
            ("premium", p.premium.map(Inr::to_input).unwrap_or_default()),
            ("renews_on", p.renews_on.map(iso).unwrap_or_default()),
            ("nominee", p.nominee.clone().unwrap_or_default()),
        ];
        self.form = Form {
            policy_kind: p.kind,
            name: TextEdit::new(p.name),
            employer: p.employer,
            details: fields.into_iter().map(|(k, v)| (k, TextEdit::new(v))).collect(),
            ..Form::default()
        };
        self.mode = Mode::EditPolicy(p.id);
        tx.focus("form/name", false);
        tx.scroll_into_view(OPEN_ROW);
    }

    pub(super) fn save_policy(&mut self, id: Option<i64>) -> Result<i64, Problem> {
        let f = &self.form;
        let field = |key| f.details.get(key).map_or("", |e: &TextEdit| e.text.as_str());
        let draft = PolicyDraft {
            kind: f.policy_kind,
            name: &f.name.text,
            insurer: field("insurer"),
            number: field("number"),
            covers: field("covers"),
            vehicle: field("vehicle"),
            sum_insured: field("sum_insured"),
            premium: field("premium"),
            renews_on: field("renews_on"),
            employer: f.employer,
            nominee: field("nominee"),
        };
        let id = match id {
            None => self.newo.add_policy(&draft)?,
            Some(id) => {
                self.newo.update_policy(id, &draft)?;
                id
            }
        };
        self.load_policies();
        self.policies.list.select_where(|p| p.id == id);
        Ok(id)
    }
}

pub(super) fn view(s: &State, k: &Kit) -> El {
    let p = &s.policies;
    let mut page = col().key("cover").w_full().px(16.0).pb(16.0);
    let held = p.list.iter().any(Policy::is_held);
    if held {
        page = page.child(cover_table(s, k));
    }
    if s.mode == Mode::NewPolicy {
        page = page.child(col().key(OPEN_ROW).w_full().child(policy_form(s, k)));
    }
    let mut kind = None;
    for (i, policy) in p.list.iter().enumerate() {
        let heading = if policy.is_held() { policy.kind.label() } else { "Ended" };
        if kind != Some(heading) {
            kind = Some(heading);
            page = page.child(group_heading(k, format!("policies-{heading}"), heading));
        }
        let row = policy_row(s, k, i, policy);
        page = page.child(if s.mode == Mode::EditPolicy(policy.id) { open_row(row, policy_form(s, k)) } else { row });
    }
    if p.list.is_empty() && s.mode == Mode::Cover {
        page = page.child(
            text("No policies yet. Press n to add a health, term life or motor policy.").font(k.ty.ui).color(k.c.text_muted).px(8.0).pt(14.0),
        );
    }
    page.scroll(ScrollSpec::default())
}

/// Health and life cover for each person, from the policies held.
fn cover_table(s: &State, k: &Kit) -> El {
    let cell = |t: String, color| text(t).font(figures(k.ty.ui)).color(color).w(130.0).align(rune::Align::End);
    let heading = |t: &str| text(t.to_owned()).font(k.ty.small_medium).color(k.c.text_faint).w(130.0).align(rune::Align::End);
    let mut table = col().w_full().child(
        row()
            .w_full()
            .px(8.0)
            .pt(14.0)
            .pb(4.0)
            .gap(12.0)
            .child(text("Cover by person").font(k.ty.small_medium).color(k.c.text_faint).grow(1.0))
            .child(heading("Health"))
            .child(heading("Life")),
    );
    // Someone on no policy at all, such as an HUF, has nothing to show.
    let insured = |c: &&Cover| s.policies.list.iter().any(|p| p.is_held() && p.covers.iter().any(|m| m.id == c.member.id));
    for c in s.policies.cover.iter().filter(insured) {
        let amount = |a: Inr| if a == Inr::ZERO { cell("None".into(), k.c.text_faint) } else { cell(a.to_string(), k.c.text_base) };
        table = table.child(
            plain_row()
                .key(format!("cover-{}", c.member.id))
                .h(30.0)
                .child(text(c.member.name.clone()).font(k.ty.ui).color(k.c.text_base).grow(1.0))
                .child(amount(c.health))
                .child(amount(c.life)),
        );
    }
    table
}

fn policy_row(s: &State, k: &Kit, i: usize, p: &Policy) -> El {
    let selected = i == s.policies.list.at();
    let held = p.is_held();
    let (when, color) = match (p.ended_on, p.renewal(s.today), p.renews_on) {
        (Some(on), ..) => (format!("Ended {}", day_label(on)), k.c.text_faint),
        (_, Renewal::Overdue(d), _) => (format!("{} overdue", days(d)), k.c.danger.fg),
        (_, Renewal::Soon(0), _) => ("Due today".into(), k.c.text_base),
        (_, Renewal::Soon(d), _) => (format!("Due in {}", days(d)), k.c.text_base),
        (_, _, Some(on)) => (day_label(on), k.c.text_faint),
        (_, _, None) => (String::new(), k.c.text_faint),
    };
    let mut who = p.covers_names();
    if let Some(v) = &p.vehicle {
        who = format!("{v} · {who}");
    }
    let name = row()
        .w(0.0)
        .grow(1.0)
        .gap(8.0)
        .center_y()
        .child(text(p.name.clone()).font(k.ty.ui).color(if held { k.c.text_base } else { k.c.text_muted }))
        .child(text(who).font(k.ty.small).color(k.c.text_faint).truncate());
    let line = list_row(k, policy_key(p.id), selected, false, move |s, _| {
        if s.mode == Mode::Cover {
            s.policies.list.select(i);
        }
    })
    .label(format!("{}, {}, {}", p.name, p.kind.label(), p.covers_names()))
    .child(name)
    .child(text(when).font(k.ty.small).color(color).w(110.0).align(rune::Align::End))
    .child(text(p.sum_insured.to_string()).font(figures(k.ty.ui_medium)).color(if held { k.c.text_base } else { k.c.text_faint }).w(130.0).align(rune::Align::End));
    if !selected || matches!(s.mode, Mode::EditPolicy(_)) {
        return line;
    }
    // The rest of what is known about it, under the highlighted one.
    let mut about = vec![format!("{} {}", p.kind.cover_label(), p.sum_insured)];
    about.extend(p.insurer.clone());
    about.extend(p.number.as_ref().map(|n| format!("No. {n}")));
    about.extend(p.premium.map(|a| format!("{a} a year")));
    about.extend(p.renews_on.map(|d| format!("{} {}", p.kind.date_label(), day_label(d))));
    about.extend(p.nominee.as_ref().map(|n| format!("Nominee {n}")));
    if p.employer {
        about.push("Through employer".into());
    }
    col().w_full().child(line).child(
        text(about.join("  ·  ")).key("policy-about").font(k.ty.small).color(k.c.text_muted).w_full().wrap().px(8.0).pt(2.0).pb(8.0),
    )
}

fn days(n: i64) -> String {
    if n == 1 { "1 day".into() } else { format!("{n} days") }
}

fn policy_key(id: i64) -> String {
    format!("policy-{id}")
}

/// Adding or changing a policy: what applies to its kind.
fn policy_form(s: &State, k: &Kit) -> El {
    let f = &s.form;
    let kind = f.policy_kind;
    let detail = |key: &'static str, label: &str, placeholder: &str| {
        let edit = f.details.get(key).unwrap_or(&form::EMPTY);
        input(k, f, edit, label, placeholder, key, move |s: &mut State| s.form.details.entry(key).or_default())
    };
    let names: Vec<&str> = s.members.iter().map(|m| m.name.as_str()).collect();
    let covers_hint = if kind.covers_several() { names.join(", ") } else { names.first().copied().unwrap_or_default().to_owned() };
    let covers_label = match kind {
        PolicyKind::Health => "Covers",
        PolicyKind::Term => "Life assured",
        PolicyKind::Motor => "Owner",
    };
    let editing = matches!(s.mode, Mode::EditPolicy(_));
    let pick = choice(k, "form/kind", "Kind", &PolicyKind::ALL, Some(kind), PolicyKind::label, |s, kind| s.form.policy_kind = kind);
    let mut card = form_card(k)
        .child(text(if editing { "Edit policy" } else { "New policy" }).font(k.ty.ui_medium).color(k.c.text_base))
        .child(pick)
        .child(pair(
            input(k, f, &f.name, "Name", "Optima Secure", "name", |s| &mut s.form.name),
            detail("covers", covers_label, &covers_hint),
        ));
    if kind == PolicyKind::Motor {
        card = card.child(pair(detail("vehicle", "Vehicle", "Creta KA01AB1234"), col()));
    }
    card = card
        .child(pair(detail("insurer", "Insurer", "HDFC Ergo"), detail("number", "Policy number", "")))
        .child(pair(detail("sum_insured", kind.cover_label(), "₹ amount"), detail("premium", "Premium a year", "₹ amount")))
        .child(pair(detail("renews_on", kind.date_label(), "YYYY-MM-DD"), match kind {
            PolicyKind::Term => detail("nominee", "Nominee", "Who is paid"),
            PolicyKind::Health => {
                const WHOSE: [bool; 2] = [false, true];
                let name = |through: bool| if through { "Employer's" } else { "Own" };
                let pick = choice(k, "form/employer", "Whose", &WHOSE, Some(f.employer), name, |s, through| s.form.employer = through);
                rune_kit::Field::new().label("Whose").control(pick).build(k)
            }
            PolicyKind::Motor => col(),
        }));
    card.child(form_footer(f, k, if editing { "Save policy" } else { "Add policy" }))
}
