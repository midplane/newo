//! Statements: the ones already imported, opening a new one, and reviewing what it would record
//! before it is. Reading, linking and recording are the runtime's; this is its screens.

use std::path::{Path, PathBuf};

use newo_core::{Destination, Document, Error, ImportPlan, Link, Opened, PROVIDERS, Security, StatementAccount};
use rune::FileDialogOptions;
use rune_kit::headless::ComboboxEvent;
use rune_kit::{Button, ButtonVariant, Combobox, ComboboxOption, ComboboxState};

use super::*;

/// Picker ids that aren't an account's.
const LEAVE_OUT: &str = "leave-out";
const WITH_THE_REST: &str = "with-the-rest";

#[derive(Default)]
pub(super) struct Import {
    /// Imported statements, newest first.
    pub(super) documents: List<Document>,
    /// What the last import or attempt came to, and whether it failed.
    pub(super) notice: Option<(String, bool)>,
    /// The locked file whose password is being asked for.
    locked: Option<Locked>,
    review: Option<Review>,
    /// The imported statement on screen.
    pub(super) reading: Option<statement::Reading>,
    /// `g`: how to get each statement. Always shown until one is imported.
    pub(super) show_how: bool,
}

/// A file waiting for its password, and so what to do once it opens.
#[derive(Clone)]
pub(super) enum Locked {
    /// Review it, to import.
    New(PathBuf),
    /// Already imported, by id: show what it held.
    Kept(i64),
}

/// An opened statement, with what importing it would do under the links as they are.
struct Review {
    opened: Opened,
    plan: ImportPlan,
    links: Vec<Link>,
    lines: List<Line>,
    /// Where the highlighted row goes, while `Enter` is choosing.
    picker: ComboboxState,
}

/// A line of the review that can be linked: a demat account, or one of its holdings.
#[derive(Clone, Copy)]
struct Line {
    account: usize,
    holding: Option<usize>,
}

/// Every demat account that holds something, each followed by its holdings.
fn lines(accounts: &[StatementAccount]) -> Vec<Line> {
    let holding = accounts.iter().enumerate().filter(|(_, a)| !a.holdings.is_empty());
    holding
        .flat_map(|(account, a)| {
            std::iter::once(None).chain((0..a.holdings.len()).map(Some)).map(move |holding| Line { account, holding })
        })
        .collect()
}

impl Review {
    fn account(&self, line: Line) -> &StatementAccount {
        &self.opened.statement.accounts[line.account]
    }

    fn key(&self, line: Line) -> String {
        let a = self.account(line);
        line.holding.map_or_else(|| a.key(), |h| a.holding_key(&a.holdings[h]))
    }

    fn link(&self, line: Line) -> Option<&Link> {
        let key = self.key(line);
        self.links.iter().find(|l| l.key == key)
    }
}

impl State {
    pub(super) fn open_statements(&mut self) {
        self.import = Import::default();
        self.mode = Mode::Statements;
        self.load_documents();
    }

    pub(super) fn load_documents(&mut self) {
        self.import.documents.load(read(self.newo.documents()), |d| d.id);
    }

    pub(super) fn highlighted_document(&self) -> Option<&Document> {
        self.import.documents.selected()
    }

    pub(super) fn move_document(&mut self, by: isize, tx: &mut Tx) {
        self.import.documents.step(by);
        if let Some(d) = self.highlighted_document() {
            tx.scroll_into_view(document_key(d.id));
        }
    }

    /// `Enter` on an imported statement: show what it held.
    pub(super) fn open_document(&mut self, tx: &mut Tx) {
        if let Some(id) = self.highlighted_document().map(|d| d.id) {
            self.read_document(id, None, tx);
        }
    }

    /// `d d`: undo the highlighted import.
    pub(super) fn undo_import(&mut self) {
        let Some(id) = self.highlighted_document().map(|d| d.id) else { return };
        if !self.confirm(Target::Statement(id)) {
            return;
        }
        self.import.notice = Some(match self.newo.undo_import(id) {
            Ok(done) => {
                let d = &done.document;
                let removed = match d.balances {
                    0 => format!("Removed the {} statement.", day_label(d.statement_date)),
                    n => format!("Removed the {} statement and the {} it recorded.", day_label(d.statement_date), count(n, "balance")),
                };
                match done.left_behind {
                    None => (format!("{removed} Its PDF is in the Trash."), false),
                    Some(why) => (format!("{removed} Its PDF is still at {}: {why}", d.file.display()), true),
                }
            }
            Err(e) => (e.to_string(), true),
        });
        self.refresh();
    }

    /// `o`: the PDF itself, in whatever opens PDFs.
    pub(super) fn open_pdf(&mut self, tx: &mut Tx) {
        let reading = self.import.reading.as_ref().map(|r| &r.contents.document);
        let Some(d) = reading.or_else(|| self.highlighted_document()) else { return };
        if !d.file.exists() {
            self.import.notice = Some((format!("{} isn't there any more.", d.file.display()), true));
        } else if let Err(e) = tx.open_path(&d.file) {
            self.import.notice = Some((format!("Couldn't open it: {e}"), true));
        }
    }

    pub(super) fn choose_statement(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Import a statement".into(),
            directory: std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Downloads")),
            ..Default::default()
        }
        .filter("PDF", &["pdf"]);
        tx.open_file(options, |s: &mut State, answer, tx| match answer {
            Ok(Some(path)) => s.read_statement(&path, None, tx),
            Ok(None) => {}
            Err(e) => s.import.notice = Some((format!("Couldn't choose a file: {e}"), true)),
        });
    }

    /// PDFs dropped on the window, from any list screen.
    pub(super) fn drop_statements(&mut self, files: &[PathBuf], tx: &mut Tx) {
        self.open_statements();
        match files {
            [one] => self.read_statement(one, None, tx),
            _ => self.import.notice = Some(("Import one statement at a time.".into(), true)),
        }
    }

    /// Opens the statement at `path`: on to its review, or to asking for its password.
    fn read_statement(&mut self, path: &Path, password: Option<&str>, tx: &mut Tx) {
        self.import.notice = None;
        let opened = match self.newo.open_statement(path, password) {
            Ok(opened) => opened,
            Err(e) if e.field() == Some("password") => {
                return self.ask_password(Locked::New(path.to_owned()), e, tx);
            }
            Err(e) => {
                self.close_to_statements(tx);
                self.import.notice = Some((e.to_string(), true));
                return;
            }
        };
        self.close_to_statements(tx);
        let (plan, links) = self.plan(&opened);
        if let Some(d) = &plan.already {
            self.import.documents.select_where(|known| known.id == d.id);
            self.import.notice = Some((format!("That statement was already imported, on {}.", day_label(d.imported_on)), false));
            return;
        }
        let lines = List::new(lines(&opened.statement.accounts));
        self.import.review = Some(Review { opened, plan, links, lines, picker: ComboboxState::default() });
        self.mode = Mode::Review;
    }

    /// Asks for the password of a file that `refused` to open, or says the one typed is wrong.
    pub(super) fn ask_password(&mut self, locked: Locked, refused: Error, tx: &mut Tx) {
        if self.mode == Mode::Unlock {
            return self.refuse(refused.into(), tx);
        }
        self.import.locked = Some(locked);
        self.form = Form { password: TextEdit::default().secure(), ..Form::default() };
        self.mode = Mode::Unlock;
        tx.focus("form/password", false);
    }

    pub(super) fn unlock_statement(&mut self, tx: &mut Tx) {
        let password = self.form.password.text.trim().to_owned();
        let password = Some(password.as_str()).filter(|p| !p.is_empty());
        match self.import.locked.clone() {
            Some(Locked::New(path)) => self.read_statement(&path, password, tx),
            Some(Locked::Kept(id)) => self.read_document(id, password, tx),
            None => {}
        }
    }

    pub(super) fn close_to_statements(&mut self, tx: &mut Tx) {
        self.form = Form::default();
        self.import.review = None;
        self.import.reading = None;
        self.import.locked = None;
        self.mode = Mode::Statements;
        tx.blur();
    }

    fn plan(&self, opened: &Opened) -> (ImportPlan, Vec<Link>) {
        (
            read(self.newo.plan_import(opened)),
            read(self.newo.links()),
        )
    }

    /// Works the review out again after a link, or anything else in the database, changed.
    pub(super) fn replan(&mut self) {
        let Some(mut review) = self.import.review.take() else { return };
        (review.plan, review.links) = self.plan(&review.opened);
        self.import.review = Some(review);
    }

    pub(super) fn picking_link(&self) -> bool {
        self.import.review.as_ref().is_some_and(|r| r.picker.is_open())
    }

    pub(super) fn move_review(&mut self, by: isize, tx: &mut Tx) {
        let Some(r) = &mut self.import.review else { return };
        r.lines.step(by);
        tx.scroll_into_view(line_key(r.lines.at()));
    }

    pub(super) fn pick_link(&mut self) {
        let Some(r) = &mut self.import.review else { return };
        if !r.lines.is_empty() {
            r.picker.step(ComboboxEvent::Toggle { current: None });
        }
    }

    /// Sends the highlighted line where the picker said: an account's id, or one of the others.
    pub(super) fn link_to(&mut self, choice: &str) {
        let Some(r) = &mut self.import.review else { return };
        r.picker.close();
        let Some(&line) = r.lines.selected() else { return };
        let key = r.key(line);
        let done = match choice {
            WITH_THE_REST => self.newo.unlink(&key),
            LEAVE_OUT => self.newo.link(&key, None),
            id => self.newo.link(&key, Some(id.parse().expect("the other choices are account ids"))),
        };
        self.import.notice = done.err().map(|e| (e.to_string(), true));
        self.replan();
    }

    pub(super) fn leave_out(&mut self) {
        self.link_to(LEAVE_OUT);
    }

    /// `i` in the review: record the balances and keep the statement.
    pub(super) fn import_statement(&mut self, tx: &mut Tx) {
        let Some(r) = &self.import.review else { return };
        if r.plan.blocker().is_some() {
            return;
        }
        let day = day_label(r.opened.statement.as_of);
        match self.newo.import(&r.opened) {
            Ok(done) => {
                let mut notice = match done.entries.len() {
                    0 => "Kept the statement. Nothing on it goes to an account, so no balances were recorded.".to_owned(),
                    1 => format!("Recorded 1 balance as of {day}."),
                    n => format!("Recorded {n} balances as of {day}."),
                };
                let failed = match done.remembered {
                    Some(Ok(())) => {
                        notice.push_str(" Its password is in your keychain, so the next one opens by itself.");
                        false
                    }
                    Some(Err(why)) => {
                        notice.push_str(&format!(" Its password couldn't be kept in your keychain: {why}."));
                        true
                    }
                    None => false,
                };
                self.close_to_statements(tx);
                self.refresh();
                self.import.documents.select_where(|d| d.id == done.document.id);
                self.import.notice = Some((notice, failed));
            }
            Err(e) => self.import.notice = Some((e.to_string(), true)),
        }
    }
}

/// Imported statements, and how to get the next one.
pub(super) fn statements(s: &State, k: &Kit) -> El {
    let i = &s.import;
    let mut page = col().key("statements").w_full().px(16.0).pb(16.0).child(group_heading(k, "statements-title".into(), "Statements"));
    if s.mode == Mode::Unlock {
        page = page.child(unlock_form(s, k));
    }
    let armed = |d: &Document| s.armed == Some(Target::Statement(d.id));
    let status = match i.documents.selected() {
        Some(d) if armed(d) => {
            let with = if d.balances == 0 { String::new() } else { format!(" and the {} it recorded", count(d.balances, "balance")) };
            let ask = format!("Press d again to remove the {} statement{with}.", day_label(d.statement_date));
            Some(text(ask).key("notice").role("alert").font(k.ty.small).color(k.c.danger.fg).w_full().wrap())
        }
        _ => notice(s, k),
    };
    if let Some(n) = status {
        page = page.child(n.px(8.0).pt(4.0).pb(8.0));
    }
    for (n, d) in i.documents.iter().enumerate() {
        let provider = provider_name(&d.provider);
        // Its balances may all have been replaced or deleted since.
        let total = if d.balances == 0 { "no balances".to_owned() } else { d.total.to_string() };
        page = page.child(
            list_row(k, document_key(d.id), n == i.documents.at() && s.mode == Mode::Statements, armed(d), move |s, _| {
                if s.mode == Mode::Statements {
                    s.import.documents.select(n);
                }
            })
                .label(format!("{provider}, {}, {}", d.holder, day_label(d.statement_date)))
                .child(text(day_label(d.statement_date)).font(k.ty.ui).color(k.c.text_base).w(100.0))
                .child(text(provider.to_owned()).font(k.ty.ui).color(k.c.text_base))
                .child(text(d.holder.clone()).font(k.ty.small).color(k.c.text_muted).grow(1.0).truncate())
                .child(text(total).font(figures(k.ty.ui)).color(if d.balances == 0 { k.c.text_faint } else { k.c.text_base })),
        );
    }
    if i.documents.is_empty() && s.mode == Mode::Statements {
        page = page.child(
            text("None imported yet. Press i to choose a PDF, or drop one here.").font(k.ty.ui).color(k.c.text_muted).px(8.0).py(8.0),
        );
    }
    let how = if i.show_how || i.documents.is_empty() { PROVIDERS } else { &[] };
    for p in how {
        page = page.child(group_heading(k, format!("get-{}", p.key), &format!("Getting a {}", p.name))).child(
            text(format!("{} It opens with {}.", p.how_to_get, p.password_hint))
                .key(format!("how-{}", p.key))
                .font(rune::TextStyle { line_height: 18.0, ..k.ty.small })
                .color(k.c.text_muted)
                .w_full()
                .max_w(640.0)
                .px(8.0)
                .wrap(),
        );
    }
    page.scroll(ScrollSpec::default())
}

fn unlock_form(s: &State, k: &Kit) -> El {
    let f = &s.form;
    let file = match &s.import.locked {
        Some(Locked::New(path)) => path.file_name().map(|n| n.to_string_lossy().into_owned()),
        Some(Locked::Kept(id)) => {
            s.import.documents.iter().find(|d| d.id == *id).map(|d| format!("The {} statement", day_label(d.statement_date)))
        }
        None => None,
    }
    .unwrap_or_default();
    let hints: Vec<String> = PROVIDERS.iter().map(|p| format!("A {} opens with {}.", p.name, p.password_hint)).collect();
    // A refusal repeats the hints itself.
    let hints = if f.error.is_none() { hints.join(" ") + " " } else { String::new() };
    let kept = if matches!(s.import.locked, Some(Locked::New(_))) { "Once imported" } else { "Once it opens" };
    let note = format!("{hints}{kept}, newo keeps it in your keychain.");
    form_card(k)
        .child(text(format!("{file} is locked")).font(k.ty.ui_medium).color(k.c.text_base).w_full().truncate())
        .child(input(k, f, &f.password, "Password", "", "password", |s| &mut s.form.password))
        .child(text(note).key("form/note").font(k.ty.small).color(k.c.text_muted).w_full().wrap())
        .child(form_footer(f, k, "Open statement"))
}

/// What a statement would record, and where each thing on it goes.
pub(super) fn review(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let Some(r) = &s.import.review else { return col() };
    let st = &r.opened.statement;
    let title = format!("{} · {} · {}", st.provider.name, st.holder, day_label(st.as_of));
    let mut page = col().key("review").w_full().h_full().px(16.0).child(group_heading(k, "review-title".into(), &title));
    for e in &r.plan.entries {
        page = page.child(entry_row(k, e, st.as_of));
    }

    page = page.child(group_heading(k, "review-holdings".into(), "Where each holding goes"));

    let mut list = col().key("review-list").w_full().pb(16.0);
    for (i, line) in r.lines.iter().copied().enumerate() {
        let a = r.account(line);
        let holding = line.holding.map(|h| &a.holdings[h]);
        if holding.is_none() && i > 0 {
            list = list.child(col().h(10.0));
        }
        let goes_to = if i == r.lines.at() && r.picker.is_open() {
            link_picker(s, k, r, line, layer)
        } else {
            destination(k, r, line)
        };
        list = list.child(line_row(k, i, i == r.lines.at(), a, holding, goes_to));
    }
    let empty: Vec<&str> = st.accounts.iter().filter(|a| a.holdings.is_empty()).map(|a| a.name.as_str()).collect();
    if !empty.is_empty() {
        list = list.child(
            text(format!("Nothing held at {}.", empty.join(", "))).font(k.ty.small).color(k.c.text_faint).w_full().wrap().px(8.0).pt(12.0),
        );
    }
    page.child(list.scroll(ScrollSpec::default()).grow(1.0).min_h(0.0)).child(review_footer(s, k, r))
}

/// A balance the import would record, beside what the account stands at.
fn entry_row(k: &Kit, e: &newo_core::Recording, as_of: NaiveDate) -> El {
    let before = match e.previous {
        Some(p) if p.as_of == as_of => format!("replaces {}", p.amount),
        Some(p) => format!("was {} on {}", p.amount, day_label(p.as_of)),
        None => String::new(),
    };
    let line = row()
        .w_full()
        .h(30.0)
        .px(8.0)
        .gap(12.0)
        .center_y()
        .child(text(account_name(&e.account)).font(k.ty.ui_medium).color(k.c.text_base).grow(1.0).truncate())
        .child(text(before).font(k.ty.small).color(k.c.text_faint))
        .child(amount(k, Kind::Asset, e.balance.amount).w(130.0));
    col()
        .key(format!("entry-{}", e.account.account.id))
        .w_full()
        .child(line)
        .children(e.problem.iter().map(|p| text(p.clone()).font(k.ty.small).color(k.c.danger.fg).w_full().wrap().px(8.0).pb(6.0)))
}

fn line_row(k: &Kit, i: usize, selected: bool, a: &StatementAccount, holding: Option<&Security>, goes_to: El) -> El {
    let (name, value) = holding.map_or((&a.name, a.total), |h| (&h.name, h.value));
    let heading = holding.is_none();
    let caution = holding.and_then(|h| h.caution);
    let name = text(name.clone()).font(if heading { k.ty.ui_medium } else { k.ty.ui }).color(k.c.text_base).w_full().truncate();
    let press = move |s: &mut State, _: &mut Tx| {
        if let Some(r) = s.import.review.as_mut().filter(|r| !r.picker.is_open()) {
            r.lines.select(i);
        }
    };
    list_row(k, line_key(i), selected, false, press)
        .h(if caution.is_some() { 54.0 } else { 36.0 })
        .child(
            col()
                .w(0.0)
                .grow(1.0)
                .pl(if heading { 0.0 } else { 12.0 })
                .child(name)
                .children(caution.map(|c| text(c).font(k.ty.small).color(k.c.text_muted).w_full().truncate())),
        )
        .child(goes_to.w(210.0))
        .child(text(value.to_string()).font(figures(if heading { k.ty.ui_medium } else { k.ty.ui })).color(k.c.text_base).w(120.0).align(rune::Align::End))
}

/// Where a line goes: plainly when it has its own link or needs one, faintly when it only
/// follows its demat account.
fn destination(k: &Kit, r: &Review, line: Line) -> El {
    let own = r.link(line);
    let name = |to: Option<&Holding>| to.map_or_else(|| "Left out".to_owned(), account_name);
    let label = match (line.holding, own) {
        (_, Some(l)) => name(l.account.as_ref()),
        (None, None) => "Choose an account".to_owned(),
        (Some(h), None) => match &r.plan.routes[line.account][h].to {
            Destination::Account(to) => name(Some(to)),
            Destination::Skip => name(None),
            Destination::Unlinked => "Not linked".to_owned(),
        },
    };
    let color = if own.is_some() || line.holding.is_none() { k.c.text_base } else { k.c.text_faint };
    text(label).font(k.ty.small).color(color).truncate()
}

fn link_picker(s: &State, k: &Kit, r: &Review, line: Line, layer: &mut Vec<El>) -> El {
    let mut options: Vec<ComboboxOption> = s
        .accounts
        .list
        .iter()
        .filter(|h| h.account.is_open() && h.account.kind() == Kind::Asset)
        .map(|h| ComboboxOption::new(h.account.id.to_string(), account_name(h)).detail(h.account.account_type.label()))
        .collect();
    options.push(ComboboxOption::new(LEAVE_OUT, "Leave out").detail("Not imported"));
    let own = r.link(line);
    if own.is_some() {
        let undo = if line.holding.is_some() { "Same as the demat account" } else { "Not linked" };
        options.push(ComboboxOption::new(WITH_THE_REST, undo));
    }
    let current = own.map(|l| l.account.as_ref().map_or_else(|| LEAVE_OUT.to_owned(), |h| h.account.id.to_string()));
    Combobox::new("review/link", &r.picker, &options, |s: &mut State| {
        &mut s.import.review.as_mut().expect("the picker is part of the review").picker
    })
    .label("Goes to")
    .placeholder("Pick an account")
    .search_placeholder("Account or owner")
    .current(current.as_deref())
    .fill()
    .menu_min_width(340.0)
    .max_height(260.0)
    .on_choose(|s: &mut State, id: &str, tx: &mut Tx| {
        s.link_to(id);
        tx.blur();
    })
    .build(k, layer)
}

/// What stands in the way of importing, or that nothing does.
fn review_footer(s: &State, k: &Kit, r: &Review) -> El {
    let blocker = r.plan.blocker();
    let ready = blocker.is_none();
    let status = notice(s, k).unwrap_or_else(|| {
        text(blocker.unwrap_or_else(|| "Everything has a place.".into())).key("review-status").font(k.ty.small).color(k.c.text_muted)
    });
    row()
        .w_full()
        .px(8.0)
        .py(10.0)
        .gap(8.0)
        .center_y()
        .child(status.grow(1.0).wrap())
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State, tx: &mut Tx| s.close_to_statements(tx))
                .build(k)
                .key("cancel"),
        )
        .child(
            Button::new("Import")
                .variant(ButtonVariant::Submit)
                .disabled(!ready)
                .on_press(|s: &mut State, tx: &mut Tx| s.import_statement(tx))
                .build(k)
                .key("import"),
        )
}

pub(super) fn notice(s: &State, k: &Kit) -> Option<El> {
    let (message, failed) = s.import.notice.as_ref()?;
    let color = if *failed { k.c.danger.fg } else { k.c.text_muted };
    Some(text(message.clone()).key("notice").role("alert").font(k.ty.small).color(color).w_full().wrap())
}

pub(super) fn provider_name(key: &str) -> &str {
    PROVIDERS.iter().find(|p| p.key == key).map_or(key, |p| p.name)
}

pub(super) fn account_name(h: &Holding) -> String {
    format!("{} · {}", h.account.name, h.account.owner.name)
}

fn document_key(id: i64) -> String {
    format!("document-{id}")
}

fn line_key(i: usize) -> String {
    format!("line-{i}")
}
