//! The one form on screen: its fields, what saving it does, and the widgets forms are made of.

use newo_core::{AccountDraft, AccountType, AssetClass, Error, Liquidity, PolicyKind};
use rune_kit::headless::ComboboxEvent;
use rune_kit::{Button, ButtonVariant, Combobox, ComboboxOption, ComboboxState, Field, SegmentedControl, TextInput};

use super::*;

impl State {
    pub(super) fn open_new_account(&mut self, tx: &mut Tx) {
        if self.members.is_empty() {
            return self.open_new_member(tx);
        }
        // New accounts most often belong to the person whose accounts you are looking at.
        let owner = self.selected_holding().map(|h| h.account.owner.id).or(self.members.first().map(|m| m.id));
        let mut form = Form { owner, as_of: TextEdit::new(iso(self.today)), ..Form::default() };
        // Start with the type list open: typing filters it, Enter picks and moves on to Name.
        form.type_picker.step(ComboboxEvent::Toggle { current: None });
        self.form = form;
        self.mode = Mode::NewAccount;
    }

    pub(super) fn open_edit_account(&mut self, tx: &mut Tx) {
        let Some(h) = self.selected_holding() else { return };
        let account = h.account.clone();
        let details = read(self.newo.details(&account));
        self.form = Form {
            account_type: Some(account.account_type),
            name: TextEdit::new(account.name),
            owner: Some(account.owner.id),
            asset_class: account.chosen_class,
            liquidity: account.chosen_liquidity,
            details: details.into_iter().map(|(d, value)| (d.key, TextEdit::new(value))).collect(),
            ..Form::default()
        };
        self.mode = Mode::EditAccount(account.id);
        tx.focus("form/name", false);
    }

    pub(super) fn close_form(&mut self, tx: &mut Tx) {
        if self.mode == Mode::Unlock {
            return self.close_to_statements(tx);
        }
        self.accounts.pass = None;
        self.mode = match self.mode {
            Mode::NewMember => Mode::Members,
            Mode::NewPolicy | Mode::EditPolicy(_) => Mode::Cover,
            Mode::EditBalance { account, .. } => Mode::History(account),
            _ => Mode::Browse,
        };
        self.form = Form::default();
        tx.blur();
    }

    pub(super) fn submit(&mut self, tx: &mut Tx) {
        if self.mode == Mode::Unlock {
            return self.unlock_statement(tx);
        }
        // In a pass, an empty value skips the account.
        let in_pass = self.accounts.pass.is_some();
        if in_pass && self.form.amount.text.trim().is_empty() {
            return self.next_in_pass(tx);
        }
        // The account to highlight afterwards.
        let saved = match self.mode {
            Mode::Update(id) => self.save_update(id).map(Some),
            Mode::EditBalance { account, was } => self.save_edit_balance(account, was).map(Some),
            Mode::Close(id) => self.save_close(id).map(Some),
            Mode::NewAccount => self.save_account(None).map(Some),
            Mode::EditAccount(id) => self.save_account(Some(id)).map(Some),
            Mode::NewMember => self.save_member().map(|()| None),
            Mode::NewPolicy | Mode::EditPolicy(_) => {
                let id = if let Mode::EditPolicy(id) = self.mode { Some(id) } else { None };
                match self.save_policy(id) {
                    Ok(_) => {
                        self.close_form(tx);
                        return self.refresh();
                    }
                    Err(problem) => return self.refuse(problem, tx),
                }
            }
            _ => return,
        };
        let id = match saved {
            Ok(id) => id,
            Err(problem) => return self.refuse(problem, tx),
        };
        if in_pass {
            self.refresh();
            return self.next_in_pass(tx);
        }
        self.close_form(tx);
        self.refresh();
        if let Some(id) = id {
            self.select_account(id);
            tx.scroll_into_view(row_key(id));
        }
    }

    /// Shows why a save was refused, with the focus on the field it is about.
    pub(super) fn refuse(&mut self, problem: Problem, tx: &mut Tx) {
        if let Some(field) = problem.field {
            tx.focus(format!("form/{field}"), true);
        }
        self.form.error = Some(problem);
    }

    /// Saves the corrected balance, and moves the highlight with it.
    fn save_edit_balance(&mut self, account: i64, was: NaiveDate) -> Result<i64, Problem> {
        let balance = self.form_balance()?;
        self.newo.edit_balance(account, was, balance)?;
        self.load_history(account);
        self.history.balances.select_where(|b| b.as_of == balance.as_of);
        Ok(account)
    }

    /// The balance typed into the form.
    fn form_balance(&self) -> Result<Balance, Problem> {
        Ok(newo_core::balance(&self.form.amount.text, &self.form.as_of.text)?)
    }

    fn save_update(&mut self, id: i64) -> Result<i64, Problem> {
        let balance = self.form_balance()?;
        self.newo.record_balance(id, balance)?;
        Ok(id)
    }

    fn save_close(&mut self, id: i64) -> Result<i64, Problem> {
        let day = newo_core::parse_day(&self.form.as_of.text)?;
        self.newo.close_account(id, day)?;
        Ok(id)
    }

    fn save_account(&mut self, id: Option<i64>) -> Result<i64, Problem> {
        let account_type = self.form.account_type.ok_or_else(|| Problem::at("type", "Pick a type."))?;
        let owner = self.form.owner.ok_or_else(|| Problem::at("owner", "Pick whose account this is."))?;
        let details: Vec<(&str, &str)> = account_type
            .fields()
            .iter()
            .filter_map(|d| self.form.details.get(d.key).map(|e| (d.key, e.text.as_str())))
            .collect();
        let draft = AccountDraft {
            name: &self.form.name.text,
            owner,
            account_type,
            // Picked for another type before this one, they don't apply.
            asset_class: self.form.asset_class.filter(|c| account_type.asset_classes().contains(c)),
            liquidity: self.form.liquidity.filter(|l| account_type.liquidities().contains(l)),
            details: &details,
        };
        Ok(match id {
            None => {
                let opening = self.form_balance()?;
                self.newo.add_account(&draft, opening)?
            }
            Some(id) => {
                self.newo.update_account(id, &draft)?;
                id
            }
        })
    }

    fn save_member(&mut self) -> Result<(), Problem> {
        self.newo.add_member(&self.form.name.text)?;
        Ok(())
    }

    pub(super) fn form_date(&self) -> Option<NaiveDate> {
        newo_core::parse_day(&self.form.as_of.text).ok()
    }
}

#[derive(Default)]
pub(super) struct Form {
    pub account_type: Option<AccountType>,
    pub type_picker: ComboboxState,
    pub name: TextEdit,
    pub owner: Option<i64>,
    /// What the account says about itself where its type leaves it open; None: the usual.
    pub asset_class: Option<AssetClass>,
    pub liquidity: Option<Liquidity>,
    /// Detail key → its editor. Keeps values typed for one type if you switch to another and
    /// back; only the chosen type's details are saved.
    pub details: HashMap<&'static str, TextEdit>,
    pub amount: TextEdit,
    pub as_of: TextEdit,
    pub password: TextEdit,
    pub policy_kind: PolicyKind,
    /// A health policy is through an employer.
    pub employer: bool,
    pub error: Option<Problem>,
}

impl Form {
    /// The message for `field`, when the last save was refused because of it.
    pub(super) fn error_for(&self, field: &str) -> Option<&str> {
        self.error.as_ref().filter(|p| p.field == Some(field)).map(|p| p.message.as_str())
    }
}

/// Why a save was refused, and which field to point at (`None`: the form as a whole). The field
/// names are the runtime's (`name`, `owner`, `type`, `amount`, `as_of`, `password`, detail keys); each
/// field's element key is `form/<field>`.
pub(super) struct Problem {
    pub field: Option<&'static str>,
    pub message: String,
}

impl From<Error> for Problem {
    fn from(e: Error) -> Problem {
        Problem { field: e.field(), message: e.to_string() }
    }
}

impl Problem {
    pub(super) fn at(field: &'static str, message: &str) -> Problem {
        Problem { field: Some(field), message: message.to_owned() }
    }
}

pub(super) fn account_form(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let f = &s.form;
    let editing = matches!(s.mode, Mode::EditAccount(_));
    let options: Vec<ComboboxOption> = AccountType::ALL
        .iter()
        .map(|t| {
            ComboboxOption::new(t.key(), t.label()).detail(match t.kind() {
                Kind::Asset => "Asset",
                Kind::Liability => "Liability",
            })
        })
        .collect();
    let type_picker = Combobox::new("form/type", &f.type_picker, &options, |s: &mut State| &mut s.form.type_picker)
        .label("Type")
        .placeholder("Pick a type")
        .search_placeholder("Savings, FD, PPF, home loan…")
        .current(f.account_type.map(AccountType::key))
        .invalid(f.error_for("type").is_some())
        .fill()
        .max_height(260.0)
        .on_choose(|s: &mut State, id: &str, tx: &mut Tx| {
            s.form.account_type = AccountType::from_key(id);
            s.form.error = None;
            tx.focus("form/name", false);
        })
        .build(k, layer);

    let mut card = form_card(k)
        .child(text(if editing { "Edit account" } else { "New account" }).font(k.ty.ui_medium).color(k.c.text_base))
        .child(Field::new().label("Type").control(type_picker).error_opt(f.error_for("type")).build(k))
        .child(pair(
            input(k, f, &f.name, "Name", "HDFC Savings x1599", "name", |s| &mut s.form.name),
            Field::new().label("Owner").control(owner_picker(s, k)).error_opt(f.error_for("owner")).build(k),
        ));

    let fields = f.account_type.map_or(&[][..], AccountType::fields);
    for two in fields.chunks(2) {
        let mut cells = two.iter().map(|d| {
            let key = d.key;
            let edit = f.details.get(key).unwrap_or(&EMPTY);
            input(k, f, edit, d.label, d.placeholder, key, move |s: &mut State| s.form.details.entry(key).or_default())
        });
        let first = cells.next().expect("chunks are never empty");
        card = card.child(match cells.next() {
            Some(second) => pair(first, second),
            None => pair(first, col()),
        });
    }

    if let Some(t) = f.account_type.filter(|t| !t.asset_classes().is_empty()) {
        let current = f.asset_class.or(t.asset_class());
        let pick = choice(k, "form/asset_class", "Asset class", t.asset_classes(), current, AssetClass::label, |s, c| s.form.asset_class = Some(c));
        card = card.child(Field::new().label("Mostly holds").control(pick).error_opt(f.error_for("asset_class")).build(k));
    }
    if let Some(t) = f.account_type.filter(|t| !t.liquidities().is_empty()) {
        let current = f.liquidity.or(t.liquidity());
        let name = |l| match l {
            Liquidity::Week => "A week",
            Liquidity::Year => "A year",
            Liquidity::Longer => "Longer",
        };
        let pick = choice(k, "form/liquidity", "Could be cash within", t.liquidities(), current, name, |s, l| s.form.liquidity = Some(l));
        card = card.child(Field::new().label("Could be cash within").control(pick).error_opt(f.error_for("liquidity")).build(k));
    }

    if !editing {
        let amount = input(k, f, &f.amount, "Balance", "₹ amount", "amount", |s| &mut s.form.amount);
        let as_of = input(k, f, &f.as_of, "As of", "YYYY-MM-DD", "as_of", |s| &mut s.form.as_of);
        card = card.child(pair(amount, as_of));
    }
    let card = card.child(form_footer(f, k, if editing { "Save account" } else { "Add account" }));
    col().key("account-form").px(16.0).pb(16.0).child(card).scroll(ScrollSpec::default())
}

/// The household's members as a segmented choice: a few names, picked with the arrow keys.
fn owner_picker(s: &State, k: &Kit) -> El {
    let names: Vec<&str> = s.members.iter().map(|m| m.name.as_str()).collect();
    let ids: Vec<i64> = s.members.iter().map(|m| m.id).collect();
    let current = s.form.owner.and_then(|id| ids.iter().position(|&m| m == id));
    SegmentedControl::new(&names, current)
        .label("Owner")
        .key("form/owner")
        .on_pick(move |s: &mut State, i: usize, _: &mut Tx| {
            s.form.owner = ids.get(i).copied();
            s.form.error = None;
        })
        .build(k)
}

/// One of a few fixed options, picked with the arrow keys.
pub(super) fn choice<T: Copy + PartialEq>(
    k: &Kit,
    key: &'static str,
    label: &str,
    options: &'static [T],
    current: Option<T>,
    name: fn(T) -> &'static str,
    set: fn(&mut State, T),
) -> El {
    let names: Vec<&str> = options.iter().map(|o| name(*o)).collect();
    SegmentedControl::new(&names, current.and_then(|c| options.iter().position(|o| *o == c)))
        .label(label)
        .key(key)
        .on_pick(move |s: &mut State, i: usize, _: &mut Tx| {
            set(s, options[i]);
            s.form.error = None;
        })
        .build(k)
}

pub(super) static EMPTY: std::sync::LazyLock<TextEdit> = std::sync::LazyLock::new(TextEdit::default);

/// A labelled single-line field that saves on Enter.
pub(super) fn input(
    k: &Kit,
    f: &Form,
    edit: &TextEdit,
    label: &str,
    placeholder: &str,
    field: &'static str,
    bind: impl Fn(&mut State) -> &mut TextEdit + 'static,
) -> El {
    let error = f.error_for(field);
    Field::new()
        .label(label)
        .control(
            TextInput::new(edit)
                .label(label)
                .placeholder(placeholder)
                .width(None)
                .invalid(error.is_some())
                .on_edit(bind)
                .on_change(|s: &mut State, _| s.form.error = None)
                .on_submit(|s: &mut State, tx: &mut Tx| s.submit(tx))
                .build(k)
                .key(format!("form/{field}")),
        )
        .error_opt(error)
        .build(k)
}

/// A balance's amount and day, side by side.
pub(super) fn balance_inputs(k: &Kit, f: &Form) -> El {
    row()
        .w_full()
        .gap(12.0)
        .child(input(k, f, &f.amount, "Balance", "₹ amount", "amount", |s| &mut s.form.amount).grow(1.0))
        .child(input(k, f, &f.as_of, "As of", "YYYY-MM-DD", "as_of", |s| &mut s.form.as_of).w(140.0))
}

/// Two form fields side by side, sharing the width.
pub(super) fn pair(a: El, b: El) -> El {
    row().w_full().gap(12.0).child(a.grow(1.0)).child(b.grow(1.0))
}

/// The row a form is open under, together with the form, to scroll both into view.
pub(super) const OPEN_ROW: &str = "open-row";

pub(super) fn open_row(row: El, form: El) -> El {
    col().key(OPEN_ROW).w_full().child(row).child(form)
}

pub(super) fn form_card(k: &Kit) -> El {
    col()
        .key("form")
        .w_full()
        .my(6.0)
        .padding(14.0)
        .gap(12.0)
        .radius(k.radius.lg)
        .fill(k.c.layer_01)
        .on_escape(|s: &mut State, tx: &mut Tx| s.close_form(tx))
}

pub(super) fn form_footer(f: &Form, k: &Kit, save: &str) -> El {
    let error = f.error.as_ref().filter(|p| p.field.is_none()).map(|p| p.message.clone()).unwrap_or_default();
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(text(error).key("form-error").role("alert").font(k.ty.small).color(k.c.danger.fg).grow(1.0).wrap())
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Ghost)
                .shortcut("esc")
                .on_press(|s: &mut State, tx: &mut Tx| s.close_form(tx))
                .build(k)
                .key("cancel"),
        )
        .child(
            Button::new(save)
                .variant(ButtonVariant::Submit)
                .shortcut("return")
                .on_press(|s: &mut State, tx: &mut Tx| s.submit(tx))
                .build(k)
                .key("save"),
        )
}
