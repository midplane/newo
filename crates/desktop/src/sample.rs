//! A made-up household in a throwaway in-memory database: for looking around before adding
//! one's own (`o` on the accounts), and for the `sample` scene. Never touches the real database.

use chrono::{Datelike, Duration, Months, NaiveDate};
use newo_core::{AccountDraft, AccountType, AssetClass, Balance, Inr, Newo, PolicyDraft, PolicyKind};

/// How far back the made-up balances go.
const MONTHS: u32 = 18;

pub fn household() -> Newo {
    use AccountType::*;

    let mut newo = Newo::open(":memory:").expect("in-memory database");
    let today = Newo::today();
    let asha = newo.add_member("Asha").expect("sample member").id;
    let ravi = newo.add_member("Ravi").expect("sample member").id;
    let meera = newo.add_member("Meera").expect("sample member").id;

    // (owner, name, type, class, rupees 18 months ago, rupees now, days since the last balance, details)
    type SampleAccount<'a> = (i64, &'a str, AccountType, Option<AssetClass>, i64, i64, i64, &'a [(&'a str, &'a str)]);
    let accounts: [SampleAccount; 15] = [
        (asha, "HDFC Savings", Savings, None, 3_10_000, 4_12_350, 1, &[("bank", "HDFC Bank"), ("ifsc", "HDFC0001234"), ("branch", "Koramangala")]),
        (asha, "PPF", Ppf, None, 9_80_000, 15_25_130, 40, &[("bank", "SBI")]),
        (asha, "Zerodha", Stocks, None, 28_00_000, 62_40_900, 0, &[("broker", "Zerodha"), ("client_id", "AB1234")]),
        (asha, "SBI Fixed deposit", FixedDeposit, None, 10_00_000, 10_72_000, 17, &[("bank", "SBI"), ("maturity_date", "2027-08-14")]),
        (asha, "Regalia", CreditCard, None, 52_000, 38_420, 2, &[("issuer", "HDFC Bank"), ("card_last4", "4021")]),
        (asha, "Sovereign gold bonds", Bonds, None, 3_60_000, 4_98_000, 2, &[("platform", "RBI")]),
        (asha, "Gold", Gold, None, 6_80_000, 8_95_000, 33, &[("kept_at", "Home locker")]),
        (ravi, "ICICI Savings", Savings, None, 1_20_000, 1_86_004, 2, &[("bank", "ICICI Bank")]),
        (ravi, "Coin", MutualFunds, Some(AssetClass::Equity), 9_20_000, 23_10_775, 0, &[("platform", "Zerodha Coin")]),
        (ravi, "Debt funds", MutualFunds, Some(AssetClass::Debt), 6_00_000, 6_95_400, 2, &[("platform", "Kuvera")]),
        (ravi, "EPF", Epf, None, 7_40_000, 11_65_114, 24, &[("employer", "Infosys")]),
        (ravi, "NPS", Nps, Some(AssetClass::Equity), 4_10_000, 5_82_300, 2, &[]),
        (ravi, "Flat in Whitefield", Property, None, 98_00_000, 1_18_00_000, 75, &[("address", "Whitefield, Bengaluru")]),
        (ravi, "Home loan", HomeLoan, None, 62_00_000, 48_75_000, 9, &[("lender", "SBI")]),
        (meera, "Sukanya Samriddhi", SukanyaSamriddhi, None, 1_50_000, 2_40_000, 51, &[("bank", "India Post")]),
    ];
    let month_ago = |m: u32| today.checked_sub_months(Months::new(m)).expect("a day in range");
    for (n, (owner, name, account_type, asset_class, from, to, age, details)) in accounts.into_iter().enumerate() {
        let draft = AccountDraft { name, owner, account_type, asset_class, liquidity: None, details };
        let at = |day: NaiveDate, rupees: i64| Balance { as_of: day, amount: Inr::from_paise(rupees * 100) };
        let id = newo.add_account(&draft, at(month_ago(MONTHS), from)).expect("sample account");
        let last = today - Duration::days(age);
        // Monthly balances on a straight line from `from` to `to`, give or take a little, so the
        // chart has a shape; markets move more than deposits do.
        let swing = if matches!(account_type, Stocks | MutualFunds | Nps) && asset_class != Some(AssetClass::Debt) { 0.04 } else { 0.005 };
        for m in (1..MONTHS).rev().map(month_ago).filter(|d| *d < last) {
            let along = (m - month_ago(MONTHS)).num_days() as f64 / (today - month_ago(MONTHS)).num_days() as f64;
            let wiggle = 1.0 + swing * ((m.ordinal() as f64 + n as f64 * 7.0).sin());
            let rupees = if account_type == CreditCard { 25_000 + (m.ordinal() as i64 * 977 + n as i64) % 45_000 } else { ((from as f64 + (to - from) as f64 * along) * wiggle) as i64 };
            newo.record_balance(id, at(m, rupees)).expect("sample balance");
        }
        newo.record_balance(id, at(last, to)).expect("sample balance");
    }

    // (kind, name, insurer, covers, vehicle, sum insured, premium, renews in days, through an employer, nominee)
    let policies = [
        (PolicyKind::Health, "Optima Secure", "HDFC Ergo", "Asha, Ravi, Meera", "", "25,00,000", "32,400", 18, false, ""),
        (PolicyKind::Health, "Group mediclaim", "Star Health", "Ravi, Asha, Meera", "", "5,00,000", "", 100, true, ""),
        (PolicyKind::Term, "iProtect Smart", "ICICI Prudential", "Ravi", "", "2,00,00,000", "24,800", 51, false, "Asha"),
        (PolicyKind::Term, "Click 2 Protect", "HDFC Life", "Asha", "", "1,50,00,000", "18,200", 163, false, "Ravi"),
        (PolicyKind::Motor, "Car insurance", "Acko", "Ravi", "Creta KA01AB1234", "9,40,000", "21,600", 271, false, ""),
    ];
    for (kind, name, insurer, covers, vehicle, sum_insured, premium, days, employer, nominee) in policies {
        let renews_on = (today + Duration::days(days)).to_string();
        let draft = PolicyDraft {
            kind,
            name,
            insurer,
            number: "",
            covers,
            vehicle,
            sum_insured,
            premium,
            renews_on: &renews_on,
            employer,
            nominee,
        };
        newo.add_policy(&draft).expect("sample policy");
    }
    newo
}
