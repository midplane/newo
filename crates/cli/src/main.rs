//! `newo`: the household's accounts and balances from the command line, for people and for
//! agents. Every command prints a readable result, or with `--json` a JSON document whose shape
//! is described in `.claude/skills/newo/SKILL.md`. Errors exit with status 1; with `--json` the
//! error is printed to stdout as `{"error": {"message", "field"}}`.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use newo_core::{
    AccountDraft, AccountType, AssetClass, Balance, Destination, Detail, Document, Error, Holding, ImportPlan, Inr, Kind, Liquidity, Member, Newo, Opened,
    PROVIDERS, Policy, PolicyDraft, PolicyKind, Renewal, Standing,
};
use serde_json::{Value, json};

#[derive(Parser)]
#[command(name = "newo", version, about = "A household net worth tracker for India.")]
struct Cli {
    /// The database file. Defaults to $NEWO_DB, then the platform data directory.
    #[arg(long, global = true)]
    db: Option<PathBuf>,
    /// Print JSON instead of text.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Net worth, and every account with its latest balance. With `--over-time`, net worth on
    /// every day it changed instead.
    Summary {
        #[arg(long = "over-time")]
        over_time: bool,
    },
    /// What the assets are made of, by asset class, and each member's share of net worth.
    Allocation,
    /// The account types and the details each one takes.
    Types,
    /// The household's members.
    #[command(subcommand)]
    Members(MembersCommand),
    /// Accounts: list, show, add, edit.
    #[command(subcommand)]
    Accounts(AccountsCommand),
    /// Dated balances of an account: list, record, delete.
    #[command(subcommand)]
    Balances(BalancesCommand),
    /// Import a provider's statement. Without a file, lists the providers and how to get each
    /// one's statement. With a file, shows what it would record; `--apply` records it.
    Import {
        file: Option<PathBuf>,
        /// Record the balances, and keep the statement in the documents folder.
        #[arg(long)]
        apply: bool,
        /// A file holding the statement's password (`-` for stdin). Once imported, it is
        /// remembered in the keychain and not needed again.
        #[arg(long = "password-file", value_name = "FILE")]
        password_file: Option<PathBuf>,
    },
    /// Imported statements, newest first, and where each is kept.
    Documents,
    /// Undo an import, however long ago: the balances it recorded no longer count, any it replaced
    /// count again, and newo's copy of the PDF goes to the Trash. Links stay.
    #[command(name = "undo-import")]
    UndoImport {
        /// The statement's id, from `newo documents`.
        id: i64,
    },
    /// Show the last change to the balances, or with its id, undo it. What it replaced or deleted
    /// counts again. Repeat to go further back.
    Undo {
        /// From `newo undo`. Refused if something else has changed since.
        id: Option<i64>,
    },
    /// Where each demat account and holding on statements goes.
    Links,
    /// Send a demat account (`demat:<id>`) or one holding (`demat:<id>/<ISIN>`) on statements to
    /// an account, or leave it out with `--skip`. A holding's link wins over its account's.
    Link {
        key: String,
        /// The account it goes to: id, name, or Owner/Name.
        #[arg(required_unless_present = "skip", conflicts_with = "skip")]
        account: Option<String>,
        #[arg(long)]
        skip: bool,
    },
    /// Forget a link, so what it covered is unlinked again.
    Unlink { key: String },
    /// Insurance policies: health, term life, motor. They protect rather than count toward net worth.
    #[command(subcommand)]
    Policies(PoliciesCommand),
    /// Copies of the database, made after every change: list, restore, second folder.
    #[command(subcommand)]
    Backups(BackupsCommand),
    /// Write everything as CSV files (members, accounts, balances, net worth, policies) into a
    /// new folder `newo export YYYY-MM-DD` inside FOLDER.
    Export {
        /// Where the export's folder goes. Defaults to the current folder.
        #[arg(default_value = ".")]
        folder: PathBuf,
    },
}

#[derive(Subcommand)]
enum BackupsCommand {
    /// Every backup, newest first: one for each day something changed, kept for 30 days, then
    /// the last of each month.
    List,
    /// Replace everything with what a backup holds. The data as it was is kept as a backup too.
    Restore {
        /// A backup's file, from `newo backups list` or anywhere else.
        file: PathBuf,
    },
    /// Show the second folder that backups and statement PDFs are copied to, or choose one.
    Folder {
        folder: Option<PathBuf>,
        /// Stop copying to it. What is there stays.
        #[arg(long, conflicts_with = "folder")]
        off: bool,
    },
}

#[derive(Subcommand)]
enum PoliciesCommand {
    /// Every policy held, renewals due first, and each member's health and life cover. With
    /// `--ended`, ended policies too.
    List {
        #[arg(long)]
        ended: bool,
    },
    /// Add a policy.
    Add {
        /// `health`, `term` or `motor`.
        #[arg(long)]
        kind: String,
        #[arg(long)]
        name: String,
        /// The members it covers, by name or id, separated by commas: those insured, the life
        /// assured, or the vehicle's owner. Only health covers several.
        #[arg(long)]
        covers: String,
        /// For motor: the vehicle, such as `Creta KA01AB1234`.
        #[arg(long)]
        vehicle: Option<String>,
        /// The most it pays: sum insured, life cover, or the vehicle's IDV.
        #[arg(long = "sum-insured")]
        sum_insured: String,
        /// What it costs a year.
        #[arg(long)]
        premium: Option<String>,
        /// YYYY-MM-DD: when it runs out unless renewed, or for term, when the next premium is due.
        #[arg(long = "renews-on")]
        renews_on: Option<String>,
        #[arg(long)]
        insurer: Option<String>,
        /// The policy number.
        #[arg(long)]
        number: Option<String>,
        /// For term: who is paid.
        #[arg(long)]
        nominee: Option<String>,
        /// For health: cover through an employer, which ends with the job.
        #[arg(long)]
        employer: bool,
    },
    /// Change a policy. What isn't given stays as it was; an empty value clears it.
    Edit {
        /// The policy's id, from `newo policies list`.
        id: i64,
        #[arg(long)]
        name: Option<String>,
        /// The members it covers, by name or id, separated by commas: those insured, the life
        /// assured, or the vehicle's owner. Only health covers several.
        #[arg(long)]
        covers: Option<String>,
        /// For motor: the vehicle, such as `Creta KA01AB1234`.
        #[arg(long)]
        vehicle: Option<String>,
        /// The most it pays: sum insured, life cover, or the vehicle's IDV.
        #[arg(long = "sum-insured")]
        sum_insured: Option<String>,
        /// What it costs a year.
        #[arg(long)]
        premium: Option<String>,
        /// YYYY-MM-DD: when it runs out unless renewed, or for term, when the next premium is due.
        #[arg(long = "renews-on")]
        renews_on: Option<String>,
        #[arg(long)]
        insurer: Option<String>,
        /// The policy number.
        #[arg(long)]
        number: Option<String>,
        /// For term: who is paid.
        #[arg(long)]
        nominee: Option<String>,
        /// For health: `yes` if through an employer, `no` if not.
        #[arg(long)]
        employer: Option<String>,
    },
    /// It was renewed, or the year's premium was paid: its date moves a year on.
    Renew { id: i64 },
    /// Mark a policy as no longer held. It is kept, and listed with `--ended`.
    End { id: i64 },
    /// Hold an ended policy again.
    Reinstate { id: i64 },
}

#[derive(Subcommand)]
enum MembersCommand {
    List,
    Add { name: String },
}

#[derive(Subcommand)]
enum AccountsCommand {
    /// Every open account. With `--closed`, closed ones too.
    List {
        #[arg(long)]
        closed: bool,
        /// Only the ones due a new balance: over a month old where money moves often (banks,
        /// cards, funds, shares, EPF, NPS, loans), over a quarter for the rest.
        #[arg(long, conflicts_with = "closed")]
        due: bool,
    },
    /// One account with its details and balance history.
    Show { account: String },
    /// Add an account with its opening balance.
    Add {
        /// A type key from `newo types`, such as `savings` or `home_loan`.
        #[arg(long = "type")]
        account_type: String,
        /// A member's name or id.
        #[arg(long)]
        owner: String,
        #[arg(long)]
        name: String,
        /// The opening balance, such as `1,23,456.50`. Always positive; liabilities are owed.
        #[arg(long)]
        balance: String,
        /// The day of the opening balance, YYYY-MM-DD. Defaults to today.
        #[arg(long = "as-of")]
        as_of: Option<String>,
        /// What it mostly holds, for funds and NPS: one of the classes `newo types` lists for the type, or `default`.
        #[arg(long = "asset-class", value_name = "CLASS")]
        asset_class: Option<String>,
        /// How soon it could be cash, where the type leaves that open: `week`, `year`, `longer`
        /// or `default`.
        #[arg(long)]
        liquidity: Option<String>,
        /// A detail as `key=value` (keys from `newo types`). Repeat for more.
        #[arg(long = "detail", value_name = "KEY=VALUE")]
        details: Vec<String>,
    },
    /// Close an account: it counts through that day and not after, and keeps its history.
    Close {
        account: String,
        /// YYYY-MM-DD, on or after its latest balance. Defaults to today.
        #[arg(long = "as-of")]
        as_of: Option<String>,
    },
    /// Reopen a closed account.
    Reopen { account: String },
    /// Change an account's type, owner, name or details. Balances are left alone.
    Edit {
        account: String,
        #[arg(long = "type")]
        account_type: Option<String>,
        #[arg(long)]
        owner: Option<String>,
        #[arg(long)]
        name: Option<String>,
        /// What it mostly holds, for funds and NPS: one of the classes `newo types` lists for the type, or `default`.
        #[arg(long = "asset-class", value_name = "CLASS")]
        asset_class: Option<String>,
        /// How soon it could be cash, where the type leaves that open: `week`, `year`, `longer`
        /// or `default`.
        #[arg(long)]
        liquidity: Option<String>,
        /// `key=value` sets a detail, `key=` clears it. Repeat for more.
        #[arg(long = "detail", value_name = "KEY=VALUE")]
        details: Vec<String>,
    },
}

#[derive(Subcommand)]
enum BalancesCommand {
    /// Every balance of an account, newest (the one that counts) first.
    List {
        account: String,
        /// With the entries that no longer count: replaced, deleted or undone.
        #[arg(long)]
        all: bool,
    },
    /// Record what an account was worth on a day. The same day again replaces it.
    Record {
        account: String,
        /// Such as `1,23,456.50`. Always positive; liabilities are owed.
        amount: String,
        /// YYYY-MM-DD. Defaults to today.
        #[arg(long = "as-of")]
        as_of: Option<String>,
    },
    /// Change the balance recorded on a day: its amount or day. What isn't given stays as it was.
    Edit {
        account: String,
        /// The day of the balance to change, YYYY-MM-DD.
        #[arg(long = "as-of")]
        as_of: String,
        /// The corrected amount, such as `1,23,456.50`.
        #[arg(long)]
        amount: Option<String>,
        /// Move the balance to this day, YYYY-MM-DD. Refused if that day already has one.
        #[arg(long)]
        to: Option<String>,
    },
    /// Delete the balance recorded on a day. An account's only balance can't be deleted.
    Delete {
        account: String,
        #[arg(long = "as-of")]
        as_of: String,
    },
}

/// What a command produced: JSON for machines, lines for people.
struct Output {
    json: Value,
    text: String,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let path = cli.db.clone().unwrap_or_else(Newo::default_path);
    let done = Newo::open(&path).and_then(|mut newo| {
        let out = run(&mut newo, cli.command)?;
        if newo.has_changed()? && let Err(e) = newo.back_up() {
            eprintln!("warning: {e}");
        }
        Ok(out)
    });
    match done {
        Ok(out) => {
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&out.json).expect("JSON values serialize"));
            } else {
                println!("{}", out.text);
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            if cli.json {
                println!("{}", json!({ "error": { "message": e.to_string(), "field": e.field() } }));
            } else {
                eprintln!("error: {e}");
            }
            ExitCode::FAILURE
        }
    }
}

fn run(newo: &mut Newo, command: Command) -> Result<Output, Error> {
    match command {
        Command::Summary { over_time: false } => summary(newo),
        Command::Summary { over_time: true } => over_time(newo),
        Command::Allocation => allocation(newo),
        Command::Types => Ok(types()),
        Command::Members(MembersCommand::List) => members(newo),
        Command::Policies(PoliciesCommand::List { ended }) => policies(newo, ended),
        Command::Policies(PoliciesCommand::Add {
            kind,
            name,
            covers,
            vehicle,
            sum_insured,
            premium,
            renews_on,
            insurer,
            number,
            nominee,
            employer,
        }) => {
            let kind = policy_kind(&kind)?;
            let opt = |s: &Option<String>| s.clone().unwrap_or_default();
            let (vehicle, premium, renews_on, insurer, number, nominee) =
                (opt(&vehicle), opt(&premium), opt(&renews_on), opt(&insurer), opt(&number), opt(&nominee));
            let draft = PolicyDraft {
                kind,
                name: &name,
                insurer: &insurer,
                number: &number,
                covers: &covers,
                vehicle: &vehicle,
                sum_insured: &sum_insured,
                premium: &premium,
                renews_on: &renews_on,
                employer,
                nominee: &nominee,
            };
            let id = newo.add_policy(&draft)?;
            let p = newo.policy(id)?;
            Ok(Output { text: format!("Added {} ({}), policy {id}.", p.name, p.kind.label()), json: policy_json(&p) })
        }
        Command::Policies(PoliciesCommand::Edit {
            id,
            name,
            covers,
            vehicle,
            sum_insured,
            premium,
            renews_on,
            insurer,
            number,
            nominee,
            employer,
        }) => {
            let p = newo.policy(id)?;
            let text = |given: Option<String>, was: Option<&str>| given.unwrap_or_else(|| was.unwrap_or_default().to_owned());
            let amount = |given: Option<String>, was: Option<Inr>| given.unwrap_or_else(|| was.map(Inr::to_input).unwrap_or_default());
            let employer = match employer.as_deref() {
                None => p.employer,
                Some("yes") => true,
                Some("no") => false,
                Some(other) => return Err(cli_error("employer", format!("--employer takes yes or no, not {other:?}."))),
            };
            let (name, covers) = (text(name, Some(&p.name)), text(covers, Some(&p.covers_names())));
            let (vehicle, insurer, number, nominee) =
                (text(vehicle, p.vehicle.as_deref()), text(insurer, p.insurer.as_deref()), text(number, p.number.as_deref()), text(nominee, p.nominee.as_deref()));
            let (sum_insured, premium) = (amount(sum_insured, Some(p.sum_insured)), amount(premium, p.premium));
            let renews_on = renews_on.unwrap_or_else(|| p.renews_on.map(|d| d.to_string()).unwrap_or_default());
            let draft = PolicyDraft {
                kind: p.kind,
                name: &name,
                insurer: &insurer,
                number: &number,
                covers: &covers,
                vehicle: &vehicle,
                sum_insured: &sum_insured,
                premium: &premium,
                renews_on: &renews_on,
                employer,
                nominee: &nominee,
            };
            newo.update_policy(id, &draft)?;
            let p = newo.policy(id)?;
            Ok(Output { text: format!("Saved {}.", p.name), json: policy_json(&p) })
        }
        Command::Policies(PoliciesCommand::Renew { id }) => {
            let next = newo.renew_policy(id)?;
            let p = newo.policy(id)?;
            Ok(Output { text: format!("{}: {} {}.", p.name, p.kind.date_label().to_lowercase(), day_label(next)), json: policy_json(&p) })
        }
        Command::Policies(PoliciesCommand::End { id }) => {
            newo.end_policy(id)?;
            let p = newo.policy(id)?;
            Ok(Output { text: format!("{} has ended. It is kept, and listed with --ended.", p.name), json: policy_json(&p) })
        }
        Command::Policies(PoliciesCommand::Reinstate { id }) => {
            newo.reinstate_policy(id)?;
            let p = newo.policy(id)?;
            Ok(Output { text: format!("{} is held again.", p.name), json: policy_json(&p) })
        }
        Command::Members(MembersCommand::Add { name }) => {
            let m = newo.add_member(&name)?;
            Ok(Output { text: format!("Added {}.", m.name), json: member_json(&m) })
        }
        Command::Accounts(AccountsCommand::List { closed, due }) => accounts(newo, closed, due),
        Command::Accounts(AccountsCommand::Close { account, as_of }) => {
            let h = newo.account(&account)?;
            let day = newo_core::parse_day(&day_or_today(as_of))?;
            newo.close_account(h.account.id, day)?;
            let h = newo.account(&h.account.id.to_string())?;
            Ok(Output {
                text: format!("Closed {} on {}. Its history stays; it no longer counts toward net worth.", path_of(&h), day_label(day)),
                json: account_json(newo, &h)?,
            })
        }
        Command::Accounts(AccountsCommand::Reopen { account }) => {
            let h = newo.account(&account)?;
            newo.reopen_account(h.account.id)?;
            let h = newo.account(&h.account.id.to_string())?;
            Ok(Output { text: format!("Reopened {}.", describe(&h)), json: account_json(newo, &h)? })
        }
        Command::Accounts(AccountsCommand::Show { account }) => show(newo, &account),
        Command::Accounts(AccountsCommand::Add { account_type, owner, name, balance, as_of, asset_class, liquidity, details }) => {
            let account_type = parse_type(&account_type)?;
            let owner = newo.member(&owner)?.id;
            let details = parse_details(&details)?;
            let details: Vec<(&str, &str)> = details.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            let opening = newo_core::balance(&balance, &day_or_today(as_of))?;
            let draft = AccountDraft {
                name: &name,
                owner,
                account_type,
                asset_class: asset_class.as_deref().map(parse_class).transpose()?.flatten(),
                liquidity: liquidity.as_deref().map(parse_liquidity).transpose()?.flatten(),
                details: &details,
            };
            let id = newo.add_account(&draft, opening)?;
            let h = newo.account(&id.to_string())?;
            Ok(Output { text: format!("Added {}.", describe(&h)), json: account_json(newo, &h)? })
        }
        Command::Accounts(AccountsCommand::Edit { account, account_type, owner, name, asset_class, liquidity, details }) => {
            let h = newo.account(&account)?;
            let account_type = match account_type {
                Some(t) => parse_type(&t)?,
                None => h.account.account_type,
            };
            let owner = match owner {
                Some(o) => newo.member(&o)?.id,
                None => h.account.owner.id,
            };
            let name = name.unwrap_or_else(|| h.account.name.clone());
            // Keep the current details the (possibly new) type still takes; apply the changes.
            let mut merged: Vec<(String, String)> = newo
                .details(&h.account)?
                .into_iter()
                .filter(|(d, _)| account_type.fields().iter().any(|f| f.key == d.key))
                .map(|(d, v)| (d.key.to_owned(), v))
                .collect();
            for (key, value) in parse_details(&details)? {
                merged.retain(|(k, _)| *k != key);
                merged.push((key, value));
            }
            let merged: Vec<(&str, &str)> = merged.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            // As with details: what the type still leaves open stays as it was unless given.
            let draft = AccountDraft {
                name: &name,
                owner,
                account_type,
                asset_class: match &asset_class {
                    Some(c) => parse_class(c)?,
                    None => h.account.chosen_class.filter(|c| account_type.asset_classes().contains(c)),
                },
                liquidity: match &liquidity {
                    Some(l) => parse_liquidity(l)?,
                    None => h.account.chosen_liquidity.filter(|l| account_type.liquidities().contains(l)),
                },
                details: &merged,
            };
            newo.update_account(h.account.id, &draft)?;
            let h = newo.account(&h.account.id.to_string())?;
            Ok(Output { text: format!("Saved {}.", describe(&h)), json: account_json(newo, &h)? })
        }
        Command::Balances(BalancesCommand::List { account, all }) => {
            let h = newo.account(&account)?;
            if all {
                return ledger(newo, &h);
            }
            let balances = newo.balances(h.account.id)?;
            let text = balance_lines(&h, &balances);
            Ok(Output { text, json: json!({ "account": h.account.id, "balances": balances.iter().map(balance_json).collect::<Vec<_>>() }) })
        }
        Command::Balances(BalancesCommand::Record { account, amount, as_of }) => {
            let before = newo.account(&account)?;
            let balance = newo_core::balance(&amount, &day_or_today(as_of))?;
            newo.record_balance(before.account.id, balance)?;
            let after = newo.account(&before.account.id.to_string())?;
            let current = after.latest.as_of == balance.as_of;
            let mut text = format!(
                "Recorded {} for {} as of {}.",
                balance.amount,
                                path_of(&after),
                day_label(balance.as_of)
            );
            if !current {
                text.push_str(&format!(
                    "\nIt is older than the current balance ({} on {}), so net worth is unchanged.",
                    after.latest.amount,
                    day_label(after.latest.as_of)
                ));
            }
            Ok(Output {
                text,
                json: json!({ "recorded": balance_json(&balance), "is_current": current, "account": account_json(newo, &after)? }),
            })
        }
        Command::Balances(BalancesCommand::Edit { account, as_of, amount, to }) => {
            let h = newo.account(&account)?;
            let was = newo_core::parse_day(&as_of)?;
            let old = newo
                .balances(h.account.id)?
                .into_iter()
                .find(|b| b.as_of == was)
                .ok_or_else(|| Error::NotFound(format!("No balance recorded on {was}.")))?;
            let amount = amount.unwrap_or_else(|| old.amount.to_input());
            let day = to.unwrap_or_else(|| was.to_string());
            let typed = newo_core::balance(&amount, &day)?;
            newo.edit_balance(h.account.id, was, typed)?;
            let after = newo.account(&h.account.id.to_string())?;
            let balance = newo
                .balances(after.account.id)?
                .into_iter()
                .find(|b| b.as_of == typed.as_of)
                .expect("the balance just edited");
            let current = after.latest.as_of == balance.as_of;
            let moved = if balance.as_of == was { String::new() } else { format!(", moved from {}", day_label(was)) };
            Ok(Output {
                text: format!(
                    "{} on {} is now {}{moved}. It stands at {} as of {}.",
                    path_of(&after),
                    day_label(balance.as_of),
                    balance.amount,
                                        after.latest.amount,
                    day_label(after.latest.as_of)
                ),
                json: json!({ "edited": balance_json(&balance), "is_current": current, "account": account_json(newo, &after)? }),
            })
        }
        Command::Import { file: None, .. } => Ok(providers()),
        Command::Import { file: Some(file), apply, password_file } => {
            let password = password_file.as_deref().map(read_password).transpose()?;
            let opened = newo.open_statement(&file, password.as_deref())?;
            if apply { import(newo, &opened) } else { preview(newo, &opened) }
        }
        Command::Documents => documents(newo),
        Command::Export { folder } => {
            let done = newo.export(&folder)?;
            let folder = done.folder.canonicalize().unwrap_or(done.folder);
            Ok(Output {
                text: format!("Wrote {} to {}.", done.files.join(", "), folder.display()),
                json: json!({ "folder": folder, "files": done.files }),
            })
        }
        Command::Backups(BackupsCommand::List) => backups(newo),
        Command::Backups(BackupsCommand::Restore { file }) => {
            let done = newo.restore(&file)?;
            let nw = newo.net_worth()?.total();
            let mut text = format!("Restored {}. Household net worth is {nw}.", file.display());
            if let Some(saved) = &done.saved {
                text.push_str(&format!("\nWhat was there before is kept as {}", saved.display()));
            }
            if done.missing_pdfs > 0 {
                text.push_str(&format!("\nStatement PDFs missing: {}. See `newo documents`.", done.missing_pdfs));
            }
            Ok(Output {
                text,
                json: json!({
                    "restored": file.display().to_string(),
                    "net_worth": money_json(nw),
                    "saved_before": done.saved.map(|s| s.display().to_string()),
                    "missing_pdfs": done.missing_pdfs,
                }),
            })
        }
        Command::Backups(BackupsCommand::Folder { folder, off }) => {
            if off || folder.is_some() {
                newo.set_backup_folder(folder.as_deref())?;
            }
            let now = newo.backup_folder()?.map(|f| f.display().to_string());
            Ok(Output {
                text: match &now {
                    Some(f) => format!("Backups and statement PDFs are copied to {f}/newo after every change."),
                    None => "There is no second folder. Choose one with `newo backups folder <folder>`.".to_owned(),
                },
                json: json!({ "folder": now }),
            })
        }
        Command::Undo { id } => {
            let Some(last) = newo.last_action()? else {
                return match id {
                    Some(id) => Err(newo.undo(id).expect_err("there is nothing to undo")),
                    None => Ok(Output { text: "There is nothing to undo.".into(), json: json!({ "last": null }) }),
                };
            };
            let described = json!({ "id": last.id, "did": last.did.key(), "description": last.did.to_string(), "at": last.at.to_rfc3339() });
            let Some(id) = id else {
                let when = day_label(last.at.date_naive());
                let text = format!("The last change, on {when}: {}.\nUndo it with `newo undo {}`.", last.did, last.id);
                return Ok(Output { text, json: json!({ "last": described }) });
            };
            let left_behind = newo.undo(id)?;
            let mut text = format!("Undone: {}.", last.did);
            if let Some(why) = &left_behind {
                text.push_str(&format!(" Its PDF couldn't be moved to the Trash: {why}"));
            }
            Ok(Output { text, json: json!({ "undone": described, "pdf_left_behind": left_behind }) })
        }
        Command::UndoImport { id } => {
            let done = newo.undo_import(id)?;
            let d = &done.document;
            let mut text = format!("Removed the {} statement and {}.", day_label(d.statement_date), balance_count(d.balances));
            match &done.left_behind {
                None => text.push_str(" Its PDF is in the Trash."),
                Some(why) => text.push_str(&format!(" Its PDF is still at {}: {why}", d.file.display())),
            }
            Ok(Output { text, json: json!({ "removed": document_json(d), "pdf_left_behind": done.left_behind }) })
        }
        Command::Links => links(newo),
        Command::Link { key, account, skip: _ } => {
            let target = account.map(|a| newo.account(&a)).transpose()?;
            newo.link(&key, target.as_ref().map(|h| h.account.id))?;
            let key = key.trim();
            Ok(Output {
                text: match &target {
                    Some(h) => format!("{key} now goes to {}.", path_of(h)),
                    None => format!("{key} is now left out of imports."),
                },
                json: json!({ "key": key, "account": target.as_ref().map(account_ref) }),
            })
        }
        Command::Unlink { key } => {
            newo.unlink(&key)?;
            Ok(Output { text: format!("Forgot the link for {}.", key.trim()), json: json!({ "unlinked": key.trim() }) })
        }
        Command::Balances(BalancesCommand::Delete { account, as_of }) => {
            let h = newo.account(&account)?;
            let day = newo_core::parse_day(&as_of)?;
            newo.delete_balance(h.account.id, day)?;
            let after = newo.account(&h.account.id.to_string())?;
            Ok(Output {
                text: format!(
                    "Deleted the {} balance of {}. It now stands at {} as of {}. `newo undo` can bring it back.",
                    day_label(day),
                    path_of(&after),
                    after.latest.amount,
                    day_label(after.latest.as_of)
                ),
                json: account_json(newo, &after)?,
            })
        }
    }
}

/// The statement's password from a file, or from stdin for `-`.
fn read_password(path: &Path) -> Result<String, Error> {
    let mut text = String::new();
    let read = if path == Path::new("-") {
        std::io::stdin().read_to_string(&mut text).map(|_| ())
    } else {
        std::fs::read_to_string(path).map(|t| text = t)
    };
    read.map_err(|e| Error::Invalid { field: Some("password"), message: format!("Couldn't read {}: {e}", path.display()) })?;
    Ok(text.trim_end_matches(['\r', '\n']).to_owned())
}

/// The providers newo reads, and how to get each one's statement.
fn providers() -> Output {
    let mut text = String::from("newo reads these statements. Import one with `newo import <file>`.\n");
    for p in PROVIDERS {
        text.push_str(&format!("\n{}\n{}\n  Password: {}.\n", p.name, wrap(p.how_to_get, 88, "  "), p.password_hint));
    }
    let json = PROVIDERS
        .iter()
        .map(|p| json!({ "provider": p.key, "name": p.name, "how_to_get": p.how_to_get, "password_hint": p.password_hint }))
        .collect();
    Output { text: text.trim_end().to_owned(), json }
}

/// What importing a statement would record, and what stands in the way.
fn preview(newo: &Newo, opened: &Opened) -> Result<Output, Error> {
    let plan = newo.plan_import(opened)?;
    let mut text = statement_text(opened, &plan);
    match plan.blocker() {
        Some(why) => {
            text.push_str(&format!("\nNot ready: {why}\n"));
            if plan.unlinked() > 0 {
                text.push_str(
                    "  Send a whole demat account:   newo link demat:<id> <account>\n  \
                     Send one holding elsewhere:   newo link demat:<id>/<ISIN> <account>\n  \
                     Leave one out:                newo link <key> --skip\n",
                );
            }
        }
        None => text.push_str("\nRun again with --apply to record this and keep the statement.\n"),
    }
    Ok(Output { text: text.trim_end().to_owned(), json: plan_json(opened, &plan) })
}

fn import(newo: &mut Newo, opened: &Opened) -> Result<Output, Error> {
    let done = newo.import(opened)?;
    let s = &opened.statement;
    let mut text = format!("Imported the {} for {} of {}.\n", s.provider.name, s.holder, day_label(s.as_of));
    for e in &done.entries {
        text.push_str(&format!("  {}  {}\n", path_of(&e.account), e.balance.amount));
    }
    if done.entries.is_empty() {
        text.push_str("  Nothing on it goes to an account, so no balances were recorded.\n");
    }
    text.push_str(&format!("Kept it as {}\n", done.document.file.display()));
    match &done.remembered {
        Some(Ok(())) => text.push_str("Its password is in the keychain now, so the next one opens by itself.\n"),
        Some(Err(why)) => text.push_str(&format!("Couldn't keep its password in the keychain: {why}\n")),
        None => {}
    }
    let mut json = plan_json(opened, &newo.plan_import(opened)?);
    json["imported"] = document_json(&done.document);
    json["password_remembered"] = json!(done.remembered.as_ref().map(|r| r.is_ok()));
    Ok(Output { text: text.trim_end().to_owned(), json })
}

/// The statement's accounts and holdings, where each goes, and the balances that come of it.
fn statement_text(opened: &Opened, plan: &ImportPlan) -> String {
    let s = &opened.statement;
    let mut text = format!("{} for {}, holdings on {}\n", s.provider.name, s.holder, day_label(s.as_of));
    let rows: Vec<[String; 5]> = s
        .accounts
        .iter()
        .zip(&plan.routes)
        .flat_map(|(a, routes)| a.holdings.iter().zip(routes))
        .map(|(h, r)| {
            let to = match &r.to {
                Destination::Account(acc) => format!("→ {}", path_of(acc)),
                Destination::Skip => "left out".to_owned(),
                Destination::Unlinked => "not linked".to_owned(),
            };
            [h.isin.clone(), clip(&h.name, 46), h.units.to_string(), h.value.to_string(), to]
        })
        .collect();
    let width = |i: usize| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0);
    let widths: Vec<usize> = (0..5).map(width).collect();
    let mut rows = rows.into_iter();
    for a in &s.accounts {
        if a.holdings.is_empty() {
            text.push_str(&format!("\n{}  {}  nil\n", a.name, a.key()));
            continue;
        }
        text.push_str(&format!("\n{}  {}  {}\n", a.name, a.key(), a.total));
        for h in &a.holdings {
            let r = rows.next().expect("a row per holding");
            text.push_str(&format!(
                "  {:<w0$}  {:<w1$}  {:>w2$}  {:>w3$}  {}\n",
                r[0], r[1], r[2], r[3], r[4],
                w0 = widths[0], w1 = widths[1], w2 = widths[2], w3 = widths[3]
            ));
            if let Some(c) = h.caution {
                text.push_str(&format!("  {:w0$}  ! {c}\n", "", w0 = widths[0]));
            }
        }
    }
    if let Some(d) = &plan.already {
        text.push_str(&format!("\nImported on {}, kept as {}\n", d.imported_on, d.file.display()));
    } else if !plan.entries.is_empty() {
        text.push_str(&format!("\nBalances to record on {}:\n", day_label(s.as_of)));
        let w = plan.entries.iter().map(|e| path_of(&e.account).chars().count()).max().unwrap_or(0);
        let wa = plan.entries.iter().map(|e| e.balance.amount.to_string().chars().count()).max().unwrap_or(0);
        for e in &plan.entries {
            let n = if e.holdings == 1 { "1 holding".to_owned() } else { format!("{} holdings", e.holdings) };
            let previous = match e.previous {
                Some(p) if p.as_of == s.as_of => format!("replaces {}", p.amount),
                Some(p) => format!("was {} on {}", p.amount, day_label(p.as_of)),
                None => String::new(),
            };
            text.push_str(&format!("  {:<w$}  {:>wa$}  {n:<11}  {previous}\n", path_of(&e.account), e.balance.amount.to_string()));
            if let Some(p) = &e.problem {
                text.push_str(&format!("  {:w$}  ! {p}\n", ""));
            }
        }
    }
    text
}

fn plan_json(opened: &Opened, plan: &ImportPlan) -> Value {
    let s = &opened.statement;
    let accounts: Vec<Value> = s
        .accounts
        .iter()
        .zip(&plan.routes)
        .map(|(a, routes)| {
            let holdings: Vec<Value> = a
                .holdings
                .iter()
                .zip(routes)
                .map(|(h, r)| {
                    json!({
                        "isin": h.isin,
                        "name": h.name,
                        "units": h.units.to_decimal(),
                        "value": money_json(h.value),
                        "caution": h.caution,
                        "key": a.holding_key(h),
                        "linked_by": r.by,
                        "to": match &r.to {
                            Destination::Account(acc) => account_ref(acc),
                            Destination::Skip => json!("skip"),
                            Destination::Unlinked => Value::Null,
                        },
                    })
                })
                .collect();
            json!({ "name": a.name, "id": a.id, "key": a.key(), "total": money_json(a.total), "holdings": holdings })
        })
        .collect();
    let entries: Vec<Value> = plan
        .entries
        .iter()
        .map(|e| {
            json!({
                "account": account_ref(&e.account),
                "balance": balance_json(&e.balance),
                "holdings": e.holdings,
                "previous": e.previous.as_ref().map(balance_json),
                "problem": e.problem,
            })
        })
        .collect();
    json!({
        "provider": { "key": s.provider.key, "name": s.provider.name },
        "holder": s.holder,
        "as_of": s.as_of.to_string(),
        "accounts": accounts,
        "entries": entries,
        "unlinked": plan.unlinked(),
        "already_imported": plan.already.as_ref().map(document_json),
        "ready": plan.blocker().is_none(),
        "blocker": plan.blocker(),
    })
}

fn documents(newo: &Newo) -> Result<Output, Error> {
    let docs = newo.documents()?;
    let text = if docs.is_empty() {
        "No statements imported yet. See `newo import` for what newo reads.".to_owned()
    } else {
        docs.iter()
            .map(|d| {
                let name = PROVIDERS.iter().find(|p| p.key == d.provider).map_or(d.provider.as_str(), |p| p.name);
                let n = balance_count(d.balances);
                format!("{}  {}  {name}  {}  {}  {n}\n  {}", d.id, d.statement_date, d.holder, d.total, d.file.display())
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    Ok(Output { text, json: docs.iter().map(document_json).collect() })
}

fn backups(newo: &Newo) -> Result<Output, Error> {
    let all = newo.backups()?;
    let text = if all.is_empty() {
        "No backups yet. The first is made when something changes.".to_owned()
    } else {
        all.iter()
            .map(|b| {
                let note = b.before_restore.as_ref().map_or_else(String::new, |t| format!("  before a restore at {t}"));
                let held = match &b.contents {
                    Ok(h) => format!("{}  {} accounts", h.net_worth.total(), h.accounts),
                    Err(e) => e.clone(),
                };
                format!("{}  {held}{note}\n  {}", b.day, b.file.display())
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let json = all
        .iter()
        .map(|b| {
            json!({
                "file": b.file.display().to_string(),
                "day": b.day.to_string(),
                "before_restore": b.before_restore,
                "net_worth": b.contents.as_ref().ok().map(|h| money_json(h.net_worth.total())),
                "accounts": b.contents.as_ref().ok().map(|h| h.accounts),
                "problem": b.contents.as_ref().err(),
            })
        })
        .collect();
    Ok(Output { text, json })
}

fn balance_count(n: usize) -> String {
    if n == 1 { "1 balance".to_owned() } else { format!("{n} balances") }
}

fn links(newo: &Newo) -> Result<Output, Error> {
    let links = newo.links()?;
    let text = if links.is_empty() {
        "No links yet. `newo import <file>` shows the keys on a statement.".to_owned()
    } else {
        let w = links.iter().map(|l| l.key.len()).max().unwrap_or(0);
        links
            .iter()
            .map(|l| match &l.account {
                Some(h) => format!("{:<w$}  → {}", l.key, path_of(h)),
                None => format!("{:<w$}  left out", l.key),
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let json = links.iter().map(|l| json!({ "key": l.key, "account": l.account.as_ref().map(account_ref) })).collect();
    Ok(Output { text, json })
}

fn document_json(d: &Document) -> Value {
    json!({
        "id": d.id,
        "provider": d.provider,
        "holder": d.holder,
        "statement_date": d.statement_date.to_string(),
        "file": d.file.display().to_string(),
        "original_name": d.original_name,
        "imported_on": d.imported_on.to_string(),
        "balances": d.balances,
        "total": d.total.to_decimal(),
    })
}

/// An account named in another result: enough to find it again.
fn account_ref(h: &Holding) -> Value {
    json!({ "id": h.account.id, "account": path_of(h) })
}

/// `text` cut to `max` characters, with an ellipsis when it was longer.
fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max { text.to_owned() } else { text.chars().take(max - 1).collect::<String>() + "…" }
}

/// `text` broken into lines of at most `width` characters, each starting with `indent`.
fn wrap(text: &str, width: usize, indent: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(l) if l.chars().count() + 1 + word.chars().count() <= width => {
                l.push(' ');
                l.push_str(word);
            }
            _ => lines.push(format!("{indent}{word}")),
        }
    }
    lines.join("\n")
}

fn summary(newo: &Newo) -> Result<Output, Error> {
    let holdings = newo.holdings()?;
    let nw = newo.net_worth()?;
    let mut text = format!(
        "Household net worth {}\nAssets {}  ·  Liabilities {}\n",
        nw.total(),
        nw.assets,
        nw.liabilities
    );
    text.push('\n');
    text.push_str(&account_table(&holdings));
    let accounts = holdings.iter().map(|h| account_json(newo, h)).collect::<Result<Vec<_>, _>>()?;
    Ok(Output {
        text,
        json: json!({
            "net_worth": money_json(nw.total()),
            "assets": money_json(nw.assets),
            "liabilities": money_json(nw.liabilities),
            "accounts": accounts,
        }),
    })
}

/// One line per day net worth changed, oldest first, with the change since the day before it.
fn over_time(newo: &Newo) -> Result<Output, Error> {
    let series = newo.net_worth_over_time()?;
    let mut rows = Vec::new();
    let mut json = Vec::new();
    let mut previous: Option<Inr> = None;
    for (day, nw) in &series {
        let change = previous.map(|p| nw.total() - p);
        rows.push([
            day.to_string(),
            nw.assets.to_string(),
            nw.liabilities.to_string(),
            nw.total().to_string(),
            change.map(Inr::signed).unwrap_or_default(),
        ]);
        json.push(json!({
            "as_of": day.to_string(),
            "net_worth": money_json(nw.total()),
            "assets": money_json(nw.assets),
            "liabilities": money_json(nw.liabilities),
            "change": change.map(signed_json),
        }));
        previous = Some(nw.total());
    }
    let text = if rows.is_empty() {
        "No balances yet. Add an account with `newo accounts add`.".to_owned()
    } else {
        let header = ["As of", "Assets", "Liabilities", "Net worth", "Change"].map(str::to_owned);
        let width = |i: usize| rows.iter().chain([&header]).map(|r| r[i].chars().count()).max().unwrap_or(0);
        let widths: Vec<usize> = (0..5).map(width).collect();
        let line = |r: &[String; 5]| {
            let mut l = format!("{:<w$}", r[0], w = widths[0]);
            for (cell, w) in r[1..].iter().zip(&widths[1..]) {
                l.push_str(&format!("  {cell:>w$}"));
            }
            l.trim_end().to_owned() + "\n"
        };
        std::iter::once(&header).chain(&rows).map(line).collect::<String>().trim_end().to_owned()
    };
    Ok(Output { text, json: Value::Array(json) })
}

fn allocation(newo: &Newo) -> Result<Output, Error> {
    let a = newo.allocation()?;
    let (assets, net) = (a.net_worth.assets, a.net_worth.total());
    let accounts_json = |holdings: &[Holding]| -> Vec<Value> {
        holdings
            .iter()
            .map(|h| {
                let signed = match h.account.kind() {
                    Kind::Asset => h.latest.amount,
                    Kind::Liability => Inr::ZERO - h.latest.amount,
                };
                json!({ "account": path_of(h), "id": h.account.id, "amount": money_json(signed) })
            })
            .collect()
    };
    let classes: Vec<Value> = a
        .classes
        .iter()
        .map(|g| {
            json!({
                "class": g.of.key(),
                "label": g.of.label(),
                "amount": money_json(g.totals.assets),
                "share_percent": newo_core::share(g.totals.assets, assets).map(|f| (f * 1000.0).round() / 10.0),
                "accounts": accounts_json(&g.holdings),
            })
        })
        .collect();
    let liquidity: Vec<Value> = a
        .liquidity
        .iter()
        .map(|g| {
            json!({
                "within": g.of.key(),
                "label": g.of.label(),
                "amount": money_json(g.totals.assets),
                "share_percent": newo_core::share(g.totals.assets, assets).map(|f| (f * 1000.0).round() / 10.0),
                "accounts": accounts_json(&g.holdings),
            })
        })
        .collect();
    let members: Vec<Value> = a
        .members
        .iter()
        .map(|g| {
            json!({
                "member": member_json(&g.of),
                "net_worth": money_json(g.totals.total()),
                "assets": money_json(g.totals.assets),
                "liabilities": money_json(g.totals.liabilities),
                "share_percent": newo_core::share(g.totals.total(), net).map(|f| (f * 1000.0).round() / 10.0),
                "accounts": accounts_json(&g.holdings),
            })
        })
        .collect();
    let table = |rows: Vec<[String; 3]>| {
        let w0 = rows.iter().map(|r| r[0].chars().count()).max().unwrap_or(0);
        let w1 = rows.iter().map(|r| r[1].chars().count()).max().unwrap_or(0);
        rows.iter().map(|r| format!("  {:<w0$}  {:>w1$}  {:>4}\n", r[0], r[1], r[2])).collect::<String>()
    };
    let mut text = format!("Assets {assets} by asset class\n");
    text.push_str(&table(
        a.classes.iter().map(|g| [g.of.label().to_owned(), g.totals.assets.to_string(), newo_core::share_label(g.totals.assets, assets)]).collect(),
    ));
    text.push_str("\nAssets by how soon they could be cash\n");
    text.push_str(&table(
        a.liquidity.iter().map(|g| [g.of.label().to_owned(), g.totals.assets.to_string(), newo_core::share_label(g.totals.assets, assets)]).collect(),
    ));
    text.push_str(&format!("\nNet worth {net} by member\n"));
    text.push_str(&table(
        a.members.iter().map(|g| [g.of.name.clone(), g.totals.total().to_string(), newo_core::share_label(g.totals.total(), net)]).collect(),
    ));
    Ok(Output {
        text: text.trim_end().to_owned(),
        json: json!({
            "assets": money_json(assets),
            "net_worth": money_json(net),
            "classes": classes,
            "liquidity": liquidity,
            "members": members,
        }),
    })
}

fn accounts(newo: &Newo, closed: bool, due: bool) -> Result<Output, Error> {
    let mut holdings = if closed { newo.all_holdings()? } else { newo.holdings()? };
    if due {
        holdings.retain(|h| h.is_due(Newo::today()));
        if holdings.is_empty() {
            return Ok(Output { text: "Every balance is up to date.".to_owned(), json: json!([]) });
        }
    }
    let accounts = holdings.iter().map(|h| account_json(newo, h)).collect::<Result<Vec<_>, _>>()?;
    Ok(Output { text: account_table(&holdings), json: Value::Array(accounts) })
}

fn show(newo: &Newo, query: &str) -> Result<Output, Error> {
    let h = newo.account(query)?;
    let details = newo.details(&h.account)?;
    let balances = newo.balances(h.account.id)?;
    let mut text = format!("{}\n{} · {}", path_of(&h), h.account.account_type.label(), kind_word(h.account.kind()));
    if let Some(closed) = h.account.closed_on {
        text.push_str(&format!(" · closed on {}", day_label(closed)));
    }
    text.push('\n');
    if !h.account.account_type.asset_classes().is_empty() {
        text.push_str(&format!("  Mostly holds: {}\n", h.account.asset_class().map_or("", AssetClass::label)));
    }
    if !h.account.account_type.liquidities().is_empty() {
        text.push_str(&format!("  Could be cash: {}\n", h.account.liquidity().map_or("", Liquidity::label).to_lowercase()));
    }
    let width = details.iter().map(|(d, _)| d.label.chars().count()).max().unwrap_or(0);
    for (d, value) in &details {
        text.push_str(&format!("  {:width$}  {value}\n", d.label));
    }
    text.push('\n');
    text.push_str(&balance_lines(&h, &balances));
    let mut json = account_json(newo, &h)?;
    json["balances"] = balances.iter().map(balance_json).collect();
    Ok(Output { text, json })
}

fn policy_kind(key: &str) -> Result<PolicyKind, Error> {
    PolicyKind::from_key(key).ok_or_else(|| cli_error("kind", format!("No policy kind {key:?}. Kinds: health, term, motor.")))
}

fn policies(newo: &Newo, ended: bool) -> Result<Output, Error> {
    let today = Newo::today();
    let mut policies = newo.policies()?;
    policies.retain(|p| ended || p.is_held());
    let cover = newo.cover()?;
    let mut text = String::new();
    for p in policies.iter().filter(|p| p.renewal(today) != Renewal::Later) {
        text.push_str(&format!("Due: {} ({}), {}\n", p.name, p.kind.label(), renewal_text(p, today)));
    }
    if !text.is_empty() {
        text.push('\n');
    }
    if policies.is_empty() {
        text.push_str("No policies yet. Add one with `newo policies add`.\n");
    }
    let width = policies.iter().map(|p| p.name.chars().count()).max().unwrap_or(0);
    for p in &policies {
        let mut line = format!("{:>3}  {:<9}  {:<width$}  {}", p.id, p.kind.label(), p.name, p.covers_names());
        if let Some(v) = &p.vehicle {
            line.push_str(&format!(" · {v}"));
        }
        line.push_str(&format!("  {} {}", p.kind.cover_label(), p.sum_insured));
        match p.ended_on {
            Some(on) => line.push_str(&format!("  ended {}", day_label(on))),
            None => line.push_str(&format!("  {}", renewal_text(p, today))),
        }
        text.push_str(&line);
        text.push('\n');
    }
    if !cover.is_empty() && !policies.is_empty() {
        text.push_str("\nCover by member\n");
        let w = cover.iter().map(|c| c.member.name.chars().count()).max().unwrap_or(0);
        let hw = cover.iter().map(|c| c.health.to_string().chars().count()).max().unwrap_or(0);
        for c in &cover {
            text.push_str(&format!("  {:<w$}  health {:>hw$}  life {}\n", c.member.name, c.health.to_string(), c.life));
        }
    }
    let cover_json: Vec<Value> = cover
        .iter()
        .map(|c| json!({ "member": member_json(&c.member), "health": money_json(c.health), "life": money_json(c.life) }))
        .collect();
    Ok(Output {
        text: text.trim_end().to_owned(),
        json: json!({ "policies": policies.iter().map(policy_json).collect::<Vec<_>>(), "cover": cover_json }),
    })
}

/// When a policy falls due, as a person would say it.
fn renewal_text(p: &Policy, today: chrono::NaiveDate) -> String {
    let Some(due) = p.renews_on else { return "nothing due".to_owned() };
    let on = format!("{} {}", p.kind.date_label().to_lowercase(), day_label(due));
    match p.renewal(today) {
        Renewal::Overdue(d) => format!("{on}, overdue by {d} day{}", if d == 1 { "" } else { "s" }),
        Renewal::Soon(0) => format!("{on}, today"),
        Renewal::Soon(d) => format!("{on}, in {d} day{}", if d == 1 { "" } else { "s" }),
        Renewal::Later => on,
    }
}

fn policy_json(p: &Policy) -> Value {
    let today = Newo::today();
    let (status, days) = match p.renewal(today) {
        _ if !p.is_held() => ("ended", None),
        Renewal::Overdue(d) => ("overdue", Some(d)),
        Renewal::Soon(d) => ("soon", Some(d)),
        Renewal::Later => ("later", None),
    };
    json!({
        "id": p.id,
        "kind": p.kind.key(),
        "name": p.name,
        "insurer": p.insurer,
        "number": p.number,
        "covers": p.covers.iter().map(member_json).collect::<Vec<_>>(),
        "vehicle": p.vehicle,
        "sum_insured": money_json(p.sum_insured),
        "premium": p.premium.map(money_json),
        "renews_on": p.renews_on.map(|d| d.to_string()),
        "renewal": status,
        "days": days,
        "employer": p.employer,
        "nominee": p.nominee,
        "ended_on": p.ended_on.map(|d| d.to_string()),
    })
}

fn members(newo: &Newo) -> Result<Output, Error> {
    let members = newo.members()?;
    let holdings = newo.holdings()?;
    let text = if members.is_empty() {
        "No members yet. Add one with `newo members add <name>`.".to_owned()
    } else {
        members
            .iter()
            .map(|m| {
                let n = holdings.iter().filter(|h| h.account.owner.id == m.id).count();
                format!("{}  ({} account{})", m.name, n, if n == 1 { "" } else { "s" })
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    Ok(Output { text, json: members.iter().map(member_json).collect() })
}

fn types() -> Output {
    let mut text = String::new();
    for t in AccountType::ALL {
        let keys: Vec<&str> = t.fields().iter().map(|d| d.key).collect();
        let keys = if keys.is_empty() { "—".to_owned() } else { keys.join(", ") };
        let mut open = String::new();
        if !t.asset_classes().is_empty() {
            open.push_str(&format!("  [--asset-class {}]", t.asset_classes().iter().map(|c| c.key()).collect::<Vec<_>>().join("|")));
        }
        if !t.liquidities().is_empty() {
            open.push_str(&format!("  [--liquidity {}]", t.liquidities().iter().map(|l| l.key()).collect::<Vec<_>>().join("|")));
        }
        text.push_str(&format!("{:<18} {:<18} {:<9}  {keys}{open}\n", t.key(), t.label(), kind_word(t.kind())));
    }
    let json = AccountType::ALL
        .iter()
        .map(|t| {
            json!({
                "type": t.key(),
                "label": t.label(),
                "classification": kind_word(t.kind()),
                "asset_class": t.asset_class().map(AssetClass::key),
                "asset_class_choices": t.asset_classes().iter().map(|c| c.key()).collect::<Vec<_>>(),
                "liquidity": t.liquidity().map(Liquidity::key),
                "liquidity_choices": t.liquidities().iter().map(|l| l.key()).collect::<Vec<_>>(),
                "details": t.fields().iter().map(detail_json).collect::<Vec<_>>(),
            })
        })
        .collect();
    Output { text: text.trim_end().to_owned(), json }
}

fn account_table(holdings: &[Holding]) -> String {
    if holdings.is_empty() {
        return "No accounts yet. Add one with `newo accounts add`.".to_owned();
    }
    let rows: Vec<[String; 6]> = holdings
        .iter()
        .map(|h| {
            let name = match h.account.closed_on {
                Some(c) => format!("{} (closed {c})", h.account.name),
                None => h.account.name.clone(),
            };
            [
                h.account.id.to_string(),
                h.account.owner.name.clone(),
                name,
                h.account.account_type.label().to_owned(),
                h.latest.as_of.to_string(),
                signed(h.account.kind(), h.latest.amount),
            ]
        })
        .collect();
    let header = ["id", "owner", "account", "type", "as of", "balance"].map(String::from);
    let mut widths = [0; 6];
    for row in std::iter::once(&header).chain(&rows) {
        for (w, cell) in widths.iter_mut().zip(row) {
            *w = (*w).max(cell.chars().count());
        }
    }
    std::iter::once(&header)
        .chain(&rows)
        .map(|r| {
            format!(
                "{:>w0$}  {:<w1$}  {:<w2$}  {:<w3$}  {:<w4$}  {:>w5$}",
                r[0], r[1], r[2], r[3], r[4], r[5],
                w0 = widths[0], w1 = widths[1], w2 = widths[2], w3 = widths[3], w4 = widths[4], w5 = widths[5]
            )
            .trim_end()
            .to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn balance_lines(h: &Holding, balances: &[Balance]) -> String {
    let mut lines = vec![format!("Balances of {}, newest first (the first one counts):", path_of(h))];
    for b in balances {
        lines.push(format!("  {}  {:>14}", b.as_of, signed(h.account.kind(), b.amount)));
    }
    lines.join("\n")
}

fn account_json(newo: &Newo, h: &Holding) -> Result<Value, Error> {
    let details: serde_json::Map<String, Value> =
        newo.details(&h.account)?.into_iter().map(|(d, v)| (d.key.to_owned(), Value::String(v))).collect();
    Ok(json!({
        "id": h.account.id,
        "name": h.account.name,
        "owner": member_json(&h.account.owner),
        "type": h.account.account_type.key(),
        "type_label": h.account.account_type.label(),
        "classification": kind_word(h.account.kind()),
        "asset_class": h.account.asset_class().map(AssetClass::key),
        "liquidity": h.account.liquidity().map(Liquidity::key),
        "closed_on": h.account.closed_on.map(|d| d.to_string()),
        "balance": balance_json(&h.latest),
        "due": h.is_due(Newo::today()),
        "details": details,
    }))
}

fn member_json(m: &Member) -> Value {
    json!({ "id": m.id, "name": m.name })
}

/// An account's ledger: every entry, and what became of the ones that no longer count.
fn ledger(newo: &Newo, h: &Holding) -> Result<Output, Error> {
    let entries = newo.ledger(h.account.id)?;
    let mut lines = vec![format!("Every entry for {}, newest day first:", path_of(h))];
    let mut json = Vec::new();
    for e in &entries {
        let day = |t: &chrono::DateTime<chrono::Local>| day_label(t.date_naive());
        let (standing, at) = match &e.standing {
            Standing::Counts => ("counts", None),
            Standing::Replaced => ("replaced", None),
            Standing::Deleted(at) => ("deleted", Some(at)),
            Standing::Undone(at) => ("undone", Some(at)),
        };
        let mut notes = vec![standing.to_owned() + &at.map(|t| format!(" {}", day(t))).unwrap_or_default()];
        notes.extend(e.recorded_at.as_ref().map(|t| format!("recorded {}", day(t))));
        notes.extend(e.provider.as_ref().map(|p| format!("from {p}")));
        lines.push(format!("  {}  {:>14}  {}", e.balance.as_of, signed(h.account.kind(), e.balance.amount), notes.join(", ")));
        let mut entry = balance_json(&e.balance);
        entry["standing"] = json!(standing);
        entry["standing_since"] = json!(at.map(|t| t.to_rfc3339()));
        entry["recorded_at"] = json!(e.recorded_at.map(|t| t.to_rfc3339()));
        entry["provider"] = json!(e.provider);
        json.push(entry);
    }
    Ok(Output { text: lines.join("\n"), json: json!({ "account": h.account.id, "entries": json }) })
}

fn balance_json(b: &Balance) -> Value {
    json!({
        "as_of": b.as_of.to_string(),
        "amount": b.amount.to_decimal(),
        "display": b.amount.to_string(),
    })
}

/// An amount that can be negative, such as a change, shown with its sign.
fn signed_json(g: Inr) -> Value {
    json!({ "amount": g.to_decimal(), "display": g.signed() })
}

fn money_json(a: Inr) -> Value {
    json!({ "amount": a.to_decimal(), "display": a.to_string() })
}

fn detail_json(d: &Detail) -> Value {
    json!({ "key": d.key, "label": d.label, "example": d.placeholder })
}

fn parse_type(key: &str) -> Result<AccountType, Error> {
    AccountType::from_key(key.trim()).ok_or_else(|| {
        let keys: Vec<&str> = AccountType::ALL.iter().map(|t| t.key()).collect();
        Error::Invalid { field: Some("type"), message: format!("No type {key:?}. Types: {}.", keys.join(", ")) }
    })
}

/// An asset class by its key; None for `default`.
fn parse_class(key: &str) -> Result<Option<AssetClass>, Error> {
    let key = key.trim().to_ascii_lowercase();
    if key == "default" {
        return Ok(None);
    }
    let keys = AssetClass::ALL.map(AssetClass::key).join(", ");
    let wrong = || Error::Invalid { field: Some("asset_class"), message: format!("No asset class {key:?}. Classes: {keys}, or default.") };
    AssetClass::from_key(&key).map(Some).ok_or_else(wrong)
}

/// How soon something could be cash, by its key; None for `default`.
fn parse_liquidity(key: &str) -> Result<Option<Liquidity>, Error> {
    let key = key.trim().to_ascii_lowercase();
    if key == "default" {
        return Ok(None);
    }
    let wrong = || Error::Invalid { field: Some("liquidity"), message: "Liquidity is week, year, longer or default.".into() };
    Liquidity::from_key(&key).map(Some).ok_or_else(wrong)
}

fn parse_details(args: &[String]) -> Result<Vec<(String, String)>, Error> {
    args.iter()
        .map(|arg| match arg.split_once('=') {
            Some(("asset_class" | "liquidity", _)) => Err(Error::Invalid {
                field: None,
                message: "That isn't a detail any more: use --asset-class or --liquidity.".into(),
            }),
            Some((k, v)) => Ok((k.trim().to_owned(), v.to_owned())),
            None => Err(Error::Invalid { field: None, message: format!("Write details as key=value, not {arg:?}.") }),
        })
        .collect()
}

fn day_or_today(as_of: Option<String>) -> String {
    as_of.unwrap_or_else(|| Newo::today().to_string())
}

fn kind_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Asset => "asset",
        Kind::Liability => "liability",
    }
}

fn signed(kind: Kind, amount: Inr) -> String {
    match kind {
        Kind::Asset => amount.to_string(),
        Kind::Liability => format!("−{amount}"),
    }
}

fn path_of(h: &Holding) -> String {
    format!("{}/{}", h.account.owner.name, h.account.name)
}

fn describe(h: &Holding) -> String {
    format!("{} (id {}, {}) at {} as of {}", path_of(h), h.account.id, h.account.account_type.label(), h.latest.amount, day_label(h.latest.as_of))
}

fn day_label(d: chrono::NaiveDate) -> String {
    d.format("%-d %b %Y").to_string()
}

fn cli_error(field: &'static str, message: String) -> Error {
    Error::Invalid { field: Some(field), message }
}
