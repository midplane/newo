//! The kinds of accounts an Indian household holds, and the details worth keeping for each:
//! enough to find the account again (bank, number, branch, IFSC), never enough to use it.
//! Card numbers are limited to the last four digits for that reason.

use chrono::NaiveDate;

use crate::household::{AssetClass, Kind, Liquidity};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountType {
    Savings,
    Current,
    FixedDeposit,
    RecurringDeposit,
    Ppf,
    Epf,
    Nps,
    SukanyaSamriddhi,
    MutualFunds,
    Stocks,
    EmployeeStock,
    Bonds,
    Gold,
    Property,
    Cash,
    LoanReceivable,
    OtherAsset,
    CreditCard,
    HomeLoan,
    VehicleLoan,
    PersonalLoan,
    EducationLoan,
    OtherLiability,
}

/// What newo knows about a type of account.
#[derive(Clone, Copy)]
struct Traits {
    of: AccountType,
    /// What is stored in the database. Never change one; add a new type instead.
    key: &'static str,
    label: &'static str,
    side: Side,
    /// How many days a balance stays current.
    current_for: i64,
    /// The details that identify an account, in the order they are asked for.
    fields: &'static [Detail],
    /// The classes an account of this type may really be in, for types that can hold several.
    classes: &'static [AssetClass],
    /// Whether an account can say how soon it would be cash, as the type alone doesn't tell.
    asks_liquidity: bool,
}

#[derive(Clone, Copy)]
enum Side {
    /// Where its money sits, and how soon it could be in the bank. For types that let an account
    /// choose either, this is only the default.
    Asset(AssetClass, Liquidity),
    Liability,
}

/// Money moves in it, or it is priced daily: look every month.
const MONTH: i64 = 31;
/// Little changes between looks.
const QUARTER: i64 = 92;

const fn asset(
    of: AccountType,
    key: &'static str,
    label: &'static str,
    class: AssetClass,
    liquidity: Liquidity,
    current_for: i64,
    fields: &'static [Detail],
) -> Traits {
    Traits { of, key, label, side: Side::Asset(class, liquidity), current_for, fields, classes: &[], asks_liquidity: false }
}

const fn liability(of: AccountType, key: &'static str, label: &'static str, current_for: i64, fields: &'static [Detail]) -> Traits {
    Traits { of, key, label, side: Side::Liability, current_for, fields, classes: &[], asks_liquidity: false }
}

/// What a fund can mostly hold.
const FUND_CLASSES: &[AssetClass] = &[Equity, Debt, Hybrid];

use AccountType as T;
use AssetClass::{Debt, Equity, Hybrid, RealEstate};
use Liquidity::{Longer, Week, Year};

/// Every type, in the order to offer them, which is the order of [`AccountType`]. A deposit can be
/// broken and listed securities sold in days; property and unlisted employee stock need a buyer.
/// An "other" asset could be anything, so it counts as out of reach until the account says otherwise.
const TYPES: [Traits; 23] = [
    asset(T::Savings, "savings", "Savings account", AssetClass::Cash, Week, MONTH, &[BANK, ACCOUNT_NUMBER, IFSC, BRANCH]),
    asset(T::Current, "current", "Current account", AssetClass::Cash, Week, MONTH, &[BANK, ACCOUNT_NUMBER, IFSC, BRANCH]),
    asset(T::FixedDeposit, "fixed_deposit", "Fixed deposit", Debt, Week, QUARTER, DEPOSIT),
    asset(T::RecurringDeposit, "recurring_deposit", "Recurring deposit", Debt, Week, QUARTER, DEPOSIT),
    asset(T::Ppf, "ppf", "PPF", Debt, Longer, QUARTER, &[BANK_OR_POST_OFFICE, ACCOUNT_NUMBER, BRANCH]),
    asset(T::Epf, "epf", "EPF", Debt, Longer, MONTH, &[UAN, PF_MEMBER_ID, EMPLOYER]),
    Traits { classes: FUND_CLASSES, ..asset(T::Nps, "nps", "NPS", Hybrid, Longer, MONTH, &[PRAN]) },
    asset(T::SukanyaSamriddhi, "sukanya_samriddhi", "Sukanya Samriddhi", Debt, Longer, QUARTER, &[BANK_OR_POST_OFFICE, ACCOUNT_NUMBER, BRANCH]),
    Traits { classes: FUND_CLASSES, ..asset(T::MutualFunds, "mutual_funds", "Mutual funds", Equity, Week, MONTH, &[PLATFORM, FOLIO]) },
    asset(T::Stocks, "stocks", "Stocks & ETFs", Equity, Week, MONTH, &[BROKER, CLIENT_ID, DEMAT_ID]),
    asset(T::EmployeeStock, "employee_stock", "ESOPs & RSUs", Equity, Year, QUARTER, &[EMPLOYER]),
    asset(T::Bonds, "bonds", "Bonds", Debt, Longer, QUARTER, &[PLATFORM, HOLDING_ID]),
    asset(T::Gold, "gold", "Gold & silver", AssetClass::Gold, Week, QUARTER, &[KEPT_AT]),
    asset(T::Property, "property", "Property", RealEstate, Year, QUARTER, &[ADDRESS]),
    asset(T::Cash, "cash", "Cash", AssetClass::Cash, Week, MONTH, &[]),
    asset(T::LoanReceivable, "loan_receivable", "Loan receivable", Debt, Longer, QUARTER, &[DUE_DATE]),
    Traits { asks_liquidity: true, ..asset(T::OtherAsset, "other_asset", "Other asset", AssetClass::Other, Longer, QUARTER, &[]) },
    liability(T::CreditCard, "credit_card", "Credit card", MONTH, &[ISSUER, CARD_LAST4]),
    liability(T::HomeLoan, "home_loan", "Home loan", MONTH, LOAN),
    liability(T::VehicleLoan, "vehicle_loan", "Vehicle loan", MONTH, LOAN),
    liability(T::PersonalLoan, "personal_loan", "Personal loan", MONTH, LOAN),
    liability(T::EducationLoan, "education_loan", "Education loan", MONTH, LOAN),
    liability(T::OtherLiability, "other_liability", "Other liability", QUARTER, &[]),
];

const DEPOSIT: &[Detail] = &[BANK, DEPOSIT_NUMBER, IFSC, BRANCH, MATURITY_DATE];
const LOAN: &[Detail] = &[LENDER, LOAN_NUMBER];

impl AccountType {
    pub const ALL: [AccountType; TYPES.len()] = {
        let mut all = [AccountType::Savings; TYPES.len()];
        let mut i = 0;
        while i < all.len() {
            assert!(TYPES[i].of as usize == i, "TYPES is in the order of AccountType");
            all[i] = TYPES[i].of;
            i += 1;
        }
        all
    };

    fn traits(self) -> &'static Traits {
        static TABLE: [Traits; TYPES.len()] = TYPES;
        &TABLE[self as usize]
    }

    pub fn key(self) -> &'static str {
        self.traits().key
    }

    pub fn from_key(key: &str) -> Option<AccountType> {
        AccountType::ALL.into_iter().find(|t| t.key() == key)
    }

    pub fn label(self) -> &'static str {
        self.traits().label
    }

    pub fn kind(self) -> Kind {
        match self.traits().side {
            Side::Asset(..) => Kind::Asset,
            Side::Liability => Kind::Liability,
        }
    }

    /// Where its money sits unless the account says otherwise; None for liabilities.
    pub fn asset_class(self) -> Option<AssetClass> {
        match self.traits().side {
            Side::Asset(class, _) => Some(class),
            Side::Liability => None,
        }
    }

    /// The classes an account of this type can choose between; empty when the type settles it.
    pub fn asset_classes(self) -> &'static [AssetClass] {
        self.traits().classes
    }

    /// How soon it could be money in the bank unless the account says otherwise; None for
    /// liabilities.
    pub fn liquidity(self) -> Option<Liquidity> {
        match self.traits().side {
            Side::Asset(_, liquidity) => Some(liquidity),
            Side::Liability => None,
        }
    }

    /// What an account of this type can choose between; empty when the type settles it.
    pub fn liquidities(self) -> &'static [Liquidity] {
        if self.traits().asks_liquidity { &Liquidity::ALL } else { &[] }
    }

    /// How many days a balance stays current: a month where money moves or is priced daily, a
    /// quarter where little changes between looks.
    pub fn current_for(self) -> i64 {
        self.traits().current_for
    }

    /// The details that identify an account of this type, in the order they are asked for.
    pub fn fields(self) -> &'static [Detail] {
        self.traits().fields
    }
}

/// One piece of identifying information an account type asks for. All are optional.
#[derive(Clone, Copy, Debug)]
pub struct Detail {
    /// What is stored in the database. Never change one.
    pub key: &'static str,
    pub label: &'static str,
    pub placeholder: &'static str,
    /// Cleans up what was typed, or says what is wrong with it.
    pub check: fn(&str) -> Result<String, &'static str>,
}

const fn detail(key: &'static str, label: &'static str, placeholder: &'static str) -> Detail {
    Detail { key, label, placeholder, check: as_typed }
}

const fn checked(
    key: &'static str,
    label: &'static str,
    placeholder: &'static str,
    check: fn(&str) -> Result<String, &'static str>,
) -> Detail {
    Detail { key, label, placeholder, check }
}

const BANK: Detail = detail("bank", "Bank", "HDFC Bank");
const BANK_OR_POST_OFFICE: Detail = detail("bank", "Bank or post office", "SBI");
const ACCOUNT_NUMBER: Detail = checked("account_number", "Account number", "50100123456789", no_spaces);
const DEPOSIT_NUMBER: Detail = checked("account_number", "Deposit number", "50300123456789", no_spaces);
const IFSC: Detail = checked("ifsc", "IFSC", "HDFC0001234", ifsc);
const BRANCH: Detail = detail("branch", "Branch", "Koramangala");
const MATURITY_DATE: Detail = checked("maturity_date", "Maturity date", "YYYY-MM-DD", date);
const UAN: Detail = checked("uan", "UAN", "12 digits", |v| digits(v, 12, "A UAN is 12 digits."));
const PF_MEMBER_ID: Detail = checked("pf_member_id", "PF member ID", "MHBAN00123450000012345", no_spaces);
const EMPLOYER: Detail = detail("employer", "Employer", "Company name");
const PRAN: Detail = checked("pran", "PRAN", "12 digits", |v| digits(v, 12, "A PRAN is 12 digits."));
const PLATFORM: Detail = detail("platform", "Platform", "Zerodha Coin");
const FOLIO: Detail = checked("folio", "Folio number", "1234567/89", no_spaces);
const BROKER: Detail = detail("broker", "Broker", "Zerodha");
const CLIENT_ID: Detail = checked("client_id", "Client ID", "AB1234", no_spaces);
const DEMAT_ID: Detail = checked("demat_id", "Demat (BO) ID", "16 characters", demat_id);
const HOLDING_ID: Detail = checked("holding_id", "Account or holding ID", "", no_spaces);
const KEPT_AT: Detail = detail("kept_at", "Kept at", "Home locker, bank locker, SGB…");
const ADDRESS: Detail = detail("address", "Address", "Flat, building, city");
const DUE_DATE: Detail = checked("due_date", "Due date", "YYYY-MM-DD", date);
const ISSUER: Detail = detail("issuer", "Issuer", "HDFC Bank");
const CARD_LAST4: Detail = checked("card_last4", "Card's last 4 digits", "1234", |v| digits(v, 4, "Only the last 4 digits."));
const LENDER: Detail = detail("lender", "Lender", "SBI");
const LOAN_NUMBER: Detail = checked("loan_number", "Loan account number", "", no_spaces);

fn as_typed(v: &str) -> Result<String, &'static str> {
    Ok(v.trim().to_owned())
}

fn no_spaces(v: &str) -> Result<String, &'static str> {
    Ok(v.split_whitespace().collect())
}

fn digits(v: &str, n: usize, wrong: &'static str) -> Result<String, &'static str> {
    let v = no_spaces(v)?;
    if v.len() == n && v.bytes().all(|b| b.is_ascii_digit()) { Ok(v) } else { Err(wrong) }
}

/// Four letters for the bank, a zero, then six letters or digits for the branch.
fn ifsc(v: &str) -> Result<String, &'static str> {
    let v = no_spaces(v)?.to_ascii_uppercase();
    let b = v.as_bytes();
    let ok = b.len() == 11
        && b[..4].iter().all(u8::is_ascii_uppercase)
        && b[4] == b'0'
        && b[5..].iter().all(u8::is_ascii_alphanumeric);
    if ok { Ok(v) } else { Err("An IFSC is 4 letters, a 0, then 6 letters or digits, like HDFC0001234.") }
}

/// NSDL IDs are `IN` and 14 digits; CDSL IDs are 16 digits.
fn demat_id(v: &str) -> Result<String, &'static str> {
    let v = no_spaces(v)?.to_ascii_uppercase();
    let rest = v.strip_prefix("IN").unwrap_or(&v);
    let ok = v.len() == 16 && rest.bytes().all(|b| b.is_ascii_digit());
    if ok { Ok(v) } else { Err("A demat ID is 16 digits, or IN followed by 14 digits.") }
}

fn date(v: &str) -> Result<String, &'static str> {
    let v = v.trim();
    NaiveDate::parse_from_str(v, "%Y-%m-%d").map(|_| v.to_owned()).map_err(|_| "Write the date as YYYY-MM-DD.")
}
