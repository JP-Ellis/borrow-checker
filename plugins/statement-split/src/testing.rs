//! What the crate's tests build their input with.

use std::collections::HashMap;

use bc_sdk::Amount;
use bc_sdk::Date;
use bc_sdk::MetaEntry;
use bc_sdk::MetaValue;
use bc_sdk::Reconciliation;
use bc_sdk::report::AccountType;
use bc_sdk::report::Posting;
use bc_sdk::report::Transaction;

use crate::config::Config;

/// A card closing on the 15th, shared by Alex, Sam and the default owner,
/// Joint.
pub fn config() -> Config {
    Config::parse(
        r#"{
            "account": "Liabilities:Card",
            "close_day": 15,
            "funding": "Assets:Bank:Offset",
            "owners": [
                { "label": "Alex", "tag": "alex", "envelope": "Assets:Bank:Offset:Alex" },
                { "label": "Sam",  "tag": "sam",  "envelope": "Assets:Bank:Offset:Sam" },
                { "label": "Joint",               "envelope": "Assets:Bank:Offset:Joint" }
            ]
        }"#,
    )
    .expect("the config is valid")
}

/// The type of each account in `transaction`, from the first segment of its
/// path.
pub fn account_types(transaction: &Transaction) -> HashMap<&str, AccountType> {
    transaction
        .postings
        .iter()
        .map(|posting| {
            let account = posting.account.as_str();
            let account_type = match account.split(':').next() {
                Some("Assets") => AccountType::Asset,
                Some("Liabilities") => AccountType::Liability,
                Some("Equity") => AccountType::Equity,
                Some("Income") => AccountType::Income,
                Some("Expenses") => AccountType::Expense,
                root => panic!("no account type has the root {root:?}"),
            };
            (account, account_type)
        })
        .collect()
}

/// A transaction with no legs yet.
pub fn tx((year, month, day): (i32, u8, u8), description: &str) -> Tx {
    Tx(Transaction::builder()
        .id(format!("transaction_{description}"))
        .date(Date::new(year, month, day))
        .description(description)
        .reconciliation(Reconciliation::Unreconciled)
        .build())
}

/// A transaction being built.
pub struct Tx(Transaction);

impl Tx {
    /// Adds a leg in AUD.
    pub fn leg(self, account: &str, amount: &str) -> Self {
        self.leg_in(account, amount, "AUD")
    }

    /// Adds a leg in `commodity`.
    pub fn leg_in(self, account: &str, amount: &str, commodity: &str) -> Self {
        let value = amount.parse().expect("the amount is a decimal");
        self.push(account, Some(Amount::new(value, commodity)))
    }

    /// Adds a leg whose amount is unknown.
    pub fn leg_without_amount(self, account: &str) -> Self {
        self.push(account, None)
    }

    /// Tags the transaction.
    pub fn tag(mut self, tag: &str) -> Self {
        self.0.tags.push(tag.to_owned());
        self
    }

    /// Tags the latest leg.
    pub fn leg_tag(mut self, tag: &str) -> Self {
        self.latest().tags.push(tag.to_owned());
        self
    }

    /// Makes the transaction the reversal of the one with this id.
    pub fn reversing(mut self, id: &str) -> Self {
        self.0.reverses = Some(id.to_owned());
        self
    }

    /// Files metadata on the transaction.
    pub fn meta(mut self, key: &str, value: MetaValue) -> Self {
        self.0.metadata.push(MetaEntry::new(key, value));
        self
    }

    /// Files metadata on the latest leg.
    pub fn leg_meta(mut self, key: &str, value: MetaValue) -> Self {
        self.latest().metadata.push(MetaEntry::new(key, value));
        self
    }

    pub fn build(self) -> Transaction {
        self.0
    }

    fn push(mut self, account: &str, amount: Option<Amount>) -> Self {
        let id = format!("{}_{}", self.0.id, self.0.postings.len());
        self.0.postings.push(
            Posting::builder()
                .id(id)
                .account(account)
                .maybe_amount(amount)
                .build(),
        );
        self
    }

    fn latest(&mut self) -> &mut Posting {
        self.0.postings.last_mut().expect("a leg comes first")
    }
}
