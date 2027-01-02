//! What each owner should pay of a statement, and what was recorded.

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::collections::HashSet;

use bc_sdk::Date;
use bc_sdk::Decimal;
use bc_sdk::report::Account;
use bc_sdk::report::AccountType;
use bc_sdk::report::Transaction;

use crate::calendar::Statement;
use crate::calendar::statements_between;
use crate::classify::Classified;
use crate::classify::Kind;
use crate::classify::classify;
use crate::config::CONFLICT;
use crate::config::Config;
use crate::config::RESERVED_LABELS;
use crate::ownership::OwnerRef;
use crate::ownership::OwnershipNote;
use crate::ownership::owners_of;
use crate::placement::PlacedBy;
use crate::placement::PlacementFault;
use crate::placement::place;

/// Why a person should look at a transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attention {
    /// Its own date placed it, for want of a usable processed date.
    NoProcessedDate,
    /// Its statement metadata, quoted here, does not name one month.
    OverrideNotAMonth(String),
    /// A processed value is not a date.
    ProcessedNotADate,
    /// Its processed dates differ.
    ProcessedDisagrees,
    /// Its tags name owners that contradict each other.
    Conflict,
    /// Its tagged postings do not divide the card amount, so the default owner
    /// takes all of it.
    NotDivisible,
    /// It is a purchase with a posting in the funding account.
    TouchesFunding,
    /// It is a purchase or a credit whose postings off the card are all outside
    /// income and expenses, and outside the funding account.
    NoExpenseLeg,
    /// It is a credit with no posting off the card.
    BareCredit,
    /// The split leaves out a card leg: one in another commodity, without an
    /// amount, or too large to add.
    ForeignCardLeg,
    /// It is a payment drawn partly from outside the funding account.
    PaymentOutsideFunding,
    /// It is a payment whose postings do not add up to what it took off the
    /// card.
    PaymentDoesNotAddUp,
    /// It is a payment with a posting off the card in another commodity, which
    /// no recorded figure includes.
    PaymentForeignLeg,
}

impl From<PlacementFault> for Attention {
    fn from(fault: PlacementFault) -> Self {
        match fault {
            PlacementFault::OverrideNotAMonth(quoted) => Self::OverrideNotAMonth(quoted),
            PlacementFault::ProcessedNotADate => Self::ProcessedNotADate,
            PlacementFault::ProcessedDisagrees => Self::ProcessedDisagrees,
        }
    }
}

/// What one owner takes of a purchase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurchaseLine {
    /// The transaction's id.
    pub transaction: String,
    /// The ids of its card legs.
    pub card_postings: Vec<String>,
    /// The transaction's date.
    pub date: Date,
    /// The part this owner takes, negative for a refund.
    pub amount: Decimal,
    /// What placed the purchase on the statement.
    pub placed_by: PlacedBy,
    /// The purchase was divided between owners by its tagged postings.
    pub shared: bool,
}

/// One payment of a statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentLine {
    /// The transaction's id.
    pub transaction: String,
    /// The transaction's date.
    pub date: Date,
    /// What placed the payment: the override names the statement it pays, and a
    /// date falls in the one after.
    pub placed_by: PlacedBy,
}

/// One owner's side of a statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnerShare {
    /// The owner's name.
    pub label: String,
    /// The sum of `purchases`.
    pub expected: Decimal,
    /// What the payments drew from the owner's envelope.
    pub recorded: Decimal,
    /// What the owner answers for, in date order.
    pub purchases: Vec<PurchaseLine>,
}

impl OwnerShare {
    /// A share with nothing in it.
    fn empty(label: &str) -> Self {
        Self {
            label: label.to_owned(),
            expected: Decimal::ZERO,
            recorded: Decimal::ZERO,
            purchases: Vec::new(),
        }
    }
}

/// What the payments drew from an account that is no owner's envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherRow {
    /// The last segment of the account, or its whole path when another row or
    /// an owner has that name or the report uses it.
    pub label: String,
    /// What the payments drew from it.
    pub recorded: Decimal,
}

/// One statement, divided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementSplit {
    /// The statement.
    pub statement: Statement,
    /// Every owner, in the config's order.
    pub owners: Vec<OwnerShare>,
    /// The purchases whose tags contradict each other. Nothing is ever recorded
    /// against them.
    pub conflict: Option<OwnerShare>,
    /// What was paid from elsewhere, in the order of the payments.
    pub other: Vec<OtherRow>,
    /// The payments, in date order. Empty when the statement is not yet paid.
    pub payments: Vec<PaymentLine>,
    /// What earlier statements left unpaid, negative when they were overpaid.
    pub carried: Decimal,
    /// The id of each transaction to look at with each cause, in date order.
    pub attention: Vec<(String, Attention)>,
    /// The id of each transaction on a statement that has no label, in date
    /// order. Every split lists them all, since nobody can ask for theirs.
    pub out_of_reach: Vec<String>,
}

impl StatementSplit {
    /// What the statement's purchases come to.
    pub fn expected_total(&self) -> Decimal {
        self.owners
            .iter()
            .chain(&self.conflict)
            .map(|share| share.expected)
            .sum()
    }

    /// What the payments' postings come to.
    pub fn recorded_total(&self) -> Decimal {
        let owners = self.owners.iter().map(|share| share.recorded);
        owners
            .chain(self.other.iter().map(|row| row.recorded))
            .sum()
    }

    /// Whether any payment was made for the statement.
    pub fn paid(&self) -> bool {
        !self.payments.is_empty()
    }

    /// Whether the statement, with what earlier ones left unpaid, leaves no debt
    /// for a payment to settle.
    pub fn owes_nothing(&self) -> bool {
        self.carried + self.expected_total() <= Decimal::ZERO
    }
}

/// What a transaction adds to its statement.
#[derive(Debug)]
enum Figures {
    /// A purchase, a refund or a credit.
    Purchase {
        card_amount: Decimal,
        card_postings: Vec<String>,
        placed_by: PlacedBy,
        shares: Vec<(OwnerRef, Decimal)>,
        shared: bool,
    },
    /// A payment or an outside payment.
    Payment {
        card_amount: Decimal,
        placed_by: PlacedBy,
        /// What each posting off the card drew from its account.
        drawn: Vec<(String, Decimal)>,
    },
    /// Nothing that can be added up.
    LeftOut,
}

impl Figures {
    /// The debt the transaction adds to the card.
    fn card_amount(&self) -> Decimal {
        match self {
            Self::Purchase { card_amount, .. } | Self::Payment { card_amount, .. } => *card_amount,
            Self::LeftOut => Decimal::ZERO,
        }
    }
}

/// A transaction on the statement it counts toward.
#[derive(Debug)]
struct Row {
    transaction: String,
    date: Date,
    /// The statement the row counts toward. For a payment that is the one it
    /// pays.
    statement: Statement,
    /// The statement the row would count toward by its transaction date alone.
    dated: Statement,
    attention: Vec<Attention>,
    figures: Figures,
}

/// Every transaction on the card, in date order.
#[derive(Debug)]
pub struct History {
    rows: Vec<Row>,
}

impl History {
    /// Classifies, places and attributes the card's transactions. A transaction
    /// and its reversal cancel out, so neither is kept when both are given.
    pub fn build(
        transactions: &[Transaction],
        accounts: &[Account],
        config: &Config,
        commodity: &str,
    ) -> Self {
        let account_types: HashMap<&str, AccountType> = accounts
            .iter()
            .map(|account| (account.path.as_str(), account.account_type))
            .collect();
        let reversed = reversed_pairs(transactions);
        let mut kept: Vec<&Transaction> = transactions
            .iter()
            .filter(|transaction| !reversed.contains(transaction.id.as_str()))
            .filter(|transaction| {
                transaction
                    .postings
                    .iter()
                    .any(|posting| posting.account == config.account)
            })
            .collect();
        kept.sort_by_key(|transaction| transaction.date);

        let mut budget = Budget::default();
        let rows = kept
            .into_iter()
            .map(|transaction| {
                let classified = classify(transaction, config, commodity, &account_types)
                    .filter(|classified| budget.admits(classified, config, commodity));
                row(transaction, classified.as_ref(), config, commodity)
            })
            .collect();
        Self { rows }
    }

    /// The statements to offer, oldest first: every one from the earliest by
    /// transaction date to the one holding `today`, and any other that holds a
    /// row. Metadata can place a row centuries away, so the statements between
    /// it and the rest are not offered. Nor is a statement without a label.
    pub fn statements(&self, today: Date, config: &Config) -> Vec<Statement> {
        let earliest = self.rows.iter().map(|row| row.dated.close).min();
        let mut offered: BTreeSet<Statement> = earliest
            .map(|first| statements_between(first.min(today), today, config.close_day))
            .unwrap_or_default()
            .into_iter()
            .collect();
        offered.extend(self.rows.iter().map(|row| row.statement));
        offered.retain(Statement::has_label);
        offered.into_iter().collect()
    }

    /// Divides `statement`. `config` is the one the history was built with.
    pub fn split(&self, statement: Statement, config: &Config) -> StatementSplit {
        let mut split = StatementSplit {
            statement,
            owners: config
                .owners
                .iter()
                .map(|owner| OwnerShare::empty(&owner.label))
                .collect(),
            conflict: None,
            other: Vec::new(),
            payments: Vec::new(),
            carried: self
                .rows
                .iter()
                .filter(|row| row.statement < statement)
                .map(|row| row.figures.card_amount())
                .sum(),
            attention: Vec::new(),
            out_of_reach: self
                .rows
                .iter()
                .filter(|row| !row.statement.has_label())
                .map(|row| row.transaction.clone())
                .collect(),
        };
        let mut drawn_from: Vec<(&str, Decimal)> = Vec::new();

        for row in self.rows.iter().filter(|row| row.statement == statement) {
            let causes = row.attention.iter().cloned();
            split
                .attention
                .extend(causes.map(|cause| (row.transaction.clone(), cause)));
            match &row.figures {
                Figures::Purchase {
                    card_postings,
                    placed_by,
                    shares,
                    shared,
                    ..
                } => {
                    for (owner, amount) in shares {
                        let share = match owner {
                            OwnerRef::Named(index) => &mut split.owners[*index],
                            OwnerRef::Conflict => split
                                .conflict
                                .get_or_insert_with(|| OwnerShare::empty(CONFLICT)),
                        };
                        share.expected += *amount;
                        share.purchases.push(PurchaseLine {
                            transaction: row.transaction.clone(),
                            card_postings: card_postings.clone(),
                            date: row.date,
                            amount: *amount,
                            placed_by: *placed_by,
                            shared: *shared,
                        });
                    }
                }
                Figures::Payment {
                    placed_by, drawn, ..
                } => {
                    split.payments.push(PaymentLine {
                        transaction: row.transaction.clone(),
                        date: row.date,
                        placed_by: *placed_by,
                    });
                    for (account, amount) in drawn {
                        match drawn_from.iter_mut().find(|(known, _)| known == account) {
                            Some((_, total)) => *total += *amount,
                            None => drawn_from.push((account, *amount)),
                        }
                    }
                }
                Figures::LeftOut => {}
            }
        }

        for (share, owner) in split.owners.iter_mut().zip(&config.owners) {
            share.recorded = drawn_from
                .iter()
                .find(|(account, _)| *account == owner.envelope)
                .map_or(Decimal::ZERO, |(_, total)| *total);
        }
        drawn_from.retain(|(account, _)| config.owner_of_envelope(account).is_none());
        split.other = other_rows(&drawn_from, config);
        split
    }
}

/// Pairs each reversal with the transaction it reverses, where both are given.
///
/// The latest reversal of a chain is paired first, so a reversed reversal leaves
/// its original standing. The ledger lets a transaction be reversed twice, and
/// only the earlier reversal is paired with it.
///
/// # Arguments
///
/// * `transactions` - The transactions, in any order.
///
/// # Returns
///
/// The ids of both transactions of every pair.
fn reversed_pairs(transactions: &[Transaction]) -> HashSet<&str> {
    let by_id: HashMap<&str, &Transaction> =
        transactions.iter().map(|t| (t.id.as_str(), t)).collect();
    let original = |reversal: &Transaction| {
        let id = reversal.reverses.as_deref()?;
        by_id.get(id).copied()
    };
    // The bound ends the walk around a cycle.
    let depth = |reversal: &Transaction| {
        std::iter::successors(original(reversal), |earlier| original(earlier))
            .take(transactions.len())
            .count()
    };
    let mut reversals: Vec<(&Transaction, &Transaction)> = transactions
        .iter()
        .filter_map(|reversal| Some((reversal, original(reversal)?)))
        .collect();
    reversals.sort_by_cached_key(|(reversal, _)| {
        (
            Reverse(depth(reversal)),
            reversal.date,
            reversal.id.as_str(),
        )
    });

    let mut pairs = HashSet::new();
    for (reversal, original) in reversals {
        let ids = [reversal.id.as_str(), original.id.as_str()];
        if ids.iter().all(|id| !pairs.contains(id)) {
            pairs.extend(ids);
        }
    }
    pairs
}

/// Keeps the history's figures small enough to add in any order.
#[derive(Default)]
struct Budget {
    /// The size of every figure admitted so far.
    spent: Decimal,
}

impl Budget {
    /// Whether the figures of `classified` can join the history. Every sum the
    /// split takes is over some of the admitted figures, each at most once, so
    /// it stays within half of [`Decimal::MAX`].
    fn admits(&mut self, classified: &Classified<'_>, config: &Config, commodity: &str) -> bool {
        let drawn = match classified.kind {
            Kind::Purchase => Vec::new(),
            Kind::Payment | Kind::OutsidePayment => drawn(classified, config, commodity),
        };
        let spent = drawn
            .iter()
            .map(|(_, amount)| *amount)
            .chain([classified.card_amount])
            .try_fold(self.spent, |sum, amount| sum.checked_add(amount.abs()))
            .filter(|spent| *spent <= Decimal::MAX / Decimal::TWO);
        self.spent = spent.unwrap_or(self.spent);
        spent.is_some()
    }
}

/// Places `transaction` and works out its figures, which are left out when it
/// is not `classified`.
fn row(
    transaction: &Transaction,
    classified: Option<&Classified<'_>>,
    config: &Config,
    commodity: &str,
) -> Row {
    let placement = place(transaction, config);
    let mut attention: Vec<Attention> = placement.faults.into_iter().map(Into::into).collect();
    if placement.by == PlacedBy::TransactionDate {
        attention.push(Attention::NoProcessedDate);
    }
    if classified.is_none_or(|found| !found.foreign_card_legs.is_empty()) {
        attention.push(Attention::ForeignCardLeg);
    }

    let figures = match classified {
        None => Figures::LeftOut,
        Some(purchase) if purchase.kind == Kind::Purchase => {
            let ownership = owners_of(purchase, config, commodity);
            if purchase.bare_credit {
                attention.push(Attention::BareCredit);
            }
            if purchase.no_expense_leg && !ownership.notes.contains(&OwnershipNote::TouchesFunding)
            {
                attention.push(Attention::NoExpenseLeg);
            }
            if ownership
                .shares
                .iter()
                .any(|(owner, _)| *owner == OwnerRef::Conflict)
            {
                attention.push(Attention::Conflict);
            }
            attention.extend(ownership.notes.iter().filter_map(|note| match note {
                OwnershipNote::Shared => None,
                OwnershipNote::NotDivisible => Some(Attention::NotDivisible),
                OwnershipNote::TouchesFunding => Some(Attention::TouchesFunding),
            }));
            Figures::Purchase {
                card_amount: purchase.card_amount,
                card_postings: purchase
                    .card_legs
                    .iter()
                    .map(|posting| posting.id.clone())
                    .collect(),
                placed_by: placement.by,
                shares: ownership.shares,
                shared: ownership.notes.contains(&OwnershipNote::Shared),
            }
        }
        Some(payment) => {
            let off_card = || {
                transaction
                    .postings
                    .iter()
                    .filter(|posting| posting.account != config.account)
            };
            if payment.kind == Kind::Payment
                && off_card().any(|posting| !config.in_funding(&posting.account))
            {
                attention.push(Attention::PaymentOutsideFunding);
            }
            let drawn = drawn(payment, config, commodity);
            let total: Decimal = drawn.iter().map(|(_, amount)| *amount).sum();
            if total != -payment.card_amount || off_card().any(|posting| posting.amount.is_none()) {
                attention.push(Attention::PaymentDoesNotAddUp);
            }
            if off_card()
                .filter_map(|posting| posting.amount.as_ref())
                .any(|amount| amount.commodity != commodity)
            {
                attention.push(Attention::PaymentForeignLeg);
            }
            Figures::Payment {
                card_amount: payment.card_amount,
                placed_by: placement.by,
                drawn,
            }
        }
    };

    let by_date = |statement: Statement| match figures {
        Figures::Payment { .. } => statement.previous(config.close_day),
        Figures::Purchase { .. } | Figures::LeftOut => statement,
    };
    let statement = match placement.by {
        PlacedBy::Override => placement.statement,
        PlacedBy::Processed | PlacedBy::TransactionDate => by_date(placement.statement),
    };
    Row {
        transaction: transaction.id.clone(),
        date: transaction.date,
        statement,
        dated: by_date(Statement::containing(transaction.date, config.close_day)),
        attention,
        figures,
    }
}

/// What each posting of a payment off the card drew from its account, for those
/// in `commodity`.
fn drawn(payment: &Classified<'_>, config: &Config, commodity: &str) -> Vec<(String, Decimal)> {
    payment
        .transaction
        .postings
        .iter()
        .filter(|posting| posting.account != config.account)
        .filter_map(|posting| {
            let amount = posting.amount.as_ref()?;
            (amount.commodity == commodity).then(|| (posting.account.clone(), -amount.value))
        })
        .collect()
}

/// A row per account, none of them named like another, like an owner or like
/// a row of the report's own.
fn other_rows(drawn_from: &[(&str, Decimal)], config: &Config) -> Vec<OtherRow> {
    let leaf = |account: &str| account.rsplit(':').next().unwrap_or(account).to_owned();
    drawn_from
        .iter()
        .map(|(account, recorded)| {
            let name = leaf(account);
            let taken = RESERVED_LABELS.contains(&name.as_str())
                || config.owners.iter().any(|owner| owner.label == name)
                || drawn_from
                    .iter()
                    .any(|(other, _)| other != account && leaf(other) == name);
            OtherRow {
                label: if taken { (*account).to_owned() } else { name },
                recorded: *recorded,
            }
        })
        .collect()
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_sdk::MetaValue;
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;
    use crate::testing::ALEX;
    use crate::testing::CARD;
    use crate::testing::JOINT;
    use crate::testing::SAM;
    use crate::testing::Tx;
    use crate::testing::account_types;
    use crate::testing::buying;
    use crate::testing::config;
    use crate::testing::december;
    use crate::testing::decimal;
    use crate::testing::processed;
    use crate::testing::processed_later;
    use crate::testing::tx;

    /// A history beside the transactions it was built from.
    struct Fixture {
        transactions: Vec<Transaction>,
        history: History,
    }

    fn history(transactions: impl IntoIterator<Item = Tx>) -> Fixture {
        let transactions: Vec<Transaction> = transactions.into_iter().map(Tx::build).collect();
        let accounts: Vec<Account> = transactions
            .iter()
            .flat_map(account_types)
            .map(|(path, account_type)| {
                Account::builder()
                    .id(path)
                    .path(path)
                    .account_type(account_type)
                    .build()
            })
            .collect();
        let history = History::build(&transactions, &accounts, &config(), "AUD");
        Fixture {
            transactions,
            history,
        }
    }

    impl Fixture {
        /// The split of the statement `label` names, once its figures agree
        /// with each other and with the next statement's.
        fn split(&self, label: &str) -> StatementSplit {
            let config = config();
            let statement = statement(label);
            let split = self.history.split(statement, &config);

            let owners = split.owners.iter().chain(&split.conflict);
            let differences: Decimal = owners
                .map(|share| share.recorded - share.expected)
                .chain(split.other.iter().map(|row| row.recorded))
                .sum();
            assert_eq!(
                split.expected_total() - split.recorded_total(),
                -differences,
                "the totals differ by what the rows differ by"
            );

            let paid: Decimal = split
                .payments
                .iter()
                .map(|payment| self.paid_by(&payment.transaction))
                .sum();
            let next = self
                .history
                .split(statement.next(config.close_day), &config);
            assert_eq!(
                next.carried,
                split.carried + split.expected_total() - paid,
                "what is left unpaid is carried"
            );
            split
        }

        /// What the transaction took off the card.
        fn paid_by(&self, id: &str) -> Decimal {
            let payment = self.transactions.iter().find(|t| t.id == id);
            payment
                .expect("the payment is in the fixture")
                .postings
                .iter()
                .filter(|posting| posting.account == CARD)
                .filter_map(|posting| posting.amount.as_ref())
                .filter(|amount| amount.commodity == "AUD")
                .map(|amount| amount.value)
                .sum()
        }

        /// The debt on the card at the end of `day`, from its legs alone.
        fn owed_at(&self, day: Date) -> Decimal {
            self.transactions
                .iter()
                .filter(|transaction| transaction.date <= day)
                .map(|transaction| -self.paid_by(&transaction.id))
                .sum()
        }

        /// The labels of the statements offered on 2 January 2027.
        fn offered(&self) -> Vec<String> {
            self.history
                .statements(Date::new(2027, 1, 2), &config())
                .iter()
                .map(Statement::label)
                .collect()
        }
    }

    fn statement(label: &str) -> Statement {
        Statement::from_label(label, 15).expect("the label is a month")
    }

    /// A payment of the December statement, with no leg yet.
    fn payment() -> Tx {
        processed((2026, 12, 29), "payment")
    }

    /// Each owner's expected and recorded shares, in the config's order.
    fn shares(split: &StatementSplit) -> Vec<(&str, Decimal, Decimal)> {
        split
            .owners
            .iter()
            .map(|share| (share.label.as_str(), share.expected, share.recorded))
            .collect()
    }

    /// Checks what Alex, Sam and Joint are each expected to pay.
    #[track_caller]
    fn assert_expected(split: &StatementSplit, expected: [&str; 3]) {
        let found: Vec<Decimal> = split.owners.iter().map(|share| share.expected).collect();
        assert_eq!(found, expected.map(decimal));
    }

    /// The causes listed, all of them for the transaction `description`.
    #[track_caller]
    fn causes(split: &StatementSplit, description: &str) -> Vec<Attention> {
        let id = format!("transaction_{description}");
        assert!(split.attention.iter().all(|(listed, _)| *listed == id));
        split.attention.iter().map(|(_, c)| c.clone()).collect()
    }

    #[rstest]
    #[case::not_yet_made(vec![], ["0", "0", "0"], &[], "475.00", &[])]
    #[case::in_full(
        vec![payment().leg(CARD, "475.00").leg(ALEX, "-55.00").leg(SAM, "-60.00").leg(JOINT, "-360.00")],
        ["55.00", "60.00", "360.00"], &[], "0", &[]
    )]
    #[case::from_the_wrong_envelopes(
        vec![payment().leg(CARD, "475.00").leg(ALEX, "-55.00").leg(SAM, "-50.00").leg(JOINT, "-370.00")],
        ["55.00", "50.00", "370.00"], &[], "0", &[]
    )]
    #[case::too_little(
        vec![payment().leg(CARD, "400.00").leg(JOINT, "-400.00")],
        ["0", "0", "400.00"], &[], "75.00", &[]
    )]
    #[case::twice(
        vec![
            payment().leg(CARD, "400.00").leg(JOINT, "-400.00"),
            processed((2027, 1, 4), "second").leg(CARD, "75.00").leg(JOINT, "-15.00").leg(SAM, "-60.00"),
        ],
        ["0", "60.00", "415.00"], &[], "0", &[]
    )]
    #[case::partly_from_the_funding_parent(
        vec![payment().leg(CARD, "475.00").leg(JOINT, "-455.00").leg("Assets:Bank:Offset", "-20.00")],
        ["0", "0", "455.00"], &[("Offset", "20.00")], "0", &[]
    )]
    #[case::from_outside_the_funding_account(
        vec![payment().leg(CARD, "100.00").leg("Assets:Cash", "-100.00")],
        ["0", "0", "0"], &[("Cash", "100.00")], "375.00", &[]
    )]
    #[case::partly_from_outside_the_funding_account(
        vec![payment().leg(CARD, "100.00").leg(JOINT, "-60.00").leg("Assets:Cash", "-40.00")],
        ["0", "0", "60.00"], &[("Cash", "40.00")], "375.00", &[Attention::PaymentOutsideFunding]
    )]
    #[case::with_legs_short_of_the_card_leg(
        vec![payment().leg(CARD, "475.00").leg(JOINT, "-470.00")],
        ["0", "0", "470.00"], &[], "0", &[Attention::PaymentDoesNotAddUp]
    )]
    #[case::with_a_leg_of_unknown_amount(
        vec![payment().leg(CARD, "475.00").leg(JOINT, "-475.00").leg_without_amount(SAM)],
        ["0", "0", "475.00"], &[], "0", &[Attention::PaymentDoesNotAddUp]
    )]
    #[case::with_a_foreign_card_leg(
        vec![payment().leg(CARD, "475.00").leg_in(CARD, "9.00", "USD").leg(JOINT, "-475.00")],
        ["0", "0", "475.00"], &[], "0", &[Attention::ForeignCardLeg]
    )]
    #[case::with_a_foreign_funding_leg(
        vec![payment().leg(CARD, "475.00").leg(JOINT, "-475.00").leg_in(SAM, "-9.00", "USD").leg_in(ALEX, "-5.00", "USD")],
        ["0", "0", "475.00"], &[], "0", &[Attention::PaymentForeignLeg]
    )]
    #[case::with_a_foreign_leg_in_place_of_another(
        vec![payment().leg(CARD, "475.00").leg(JOINT, "-400.00").leg_in(SAM, "-50.00", "USD")],
        ["0", "0", "400.00"], &[], "0", &[Attention::PaymentDoesNotAddUp, Attention::PaymentForeignLeg]
    )]
    #[case::from_outside_with_a_foreign_leg(
        vec![payment().leg(CARD, "100.00").leg("Assets:Cash", "-100.00").leg_in("Assets:Cash", "-9.00", "USD")],
        ["0", "0", "0"], &[("Cash", "100.00")], "375.00", &[Attention::PaymentForeignLeg]
    )]
    #[case::twice_from_one_other_account(
        vec![payment().leg(CARD, "100.00").leg("Assets:Cash", "-70.00").leg("Assets:Cash", "-30.00")],
        ["0", "0", "0"], &[("Cash", "100.00")], "375.00", &[]
    )]
    #[case::from_two_accounts_of_one_name(
        vec![payment().leg(CARD, "100.00").leg("Assets:Home:Cash", "-70.00").leg("Assets:Away:Cash", "-30.00")],
        ["0", "0", "0"], &[("Assets:Home:Cash", "70.00"), ("Assets:Away:Cash", "30.00")], "375.00", &[]
    )]
    #[case::from_an_account_named_like_an_owner(
        vec![payment().leg(CARD, "100.00").leg("Assets:Savings:Alex", "-100.00")],
        ["0", "0", "0"], &[("Assets:Savings:Alex", "100.00")], "375.00", &[]
    )]
    #[case::with_a_fee_outside_the_funding_account(
        vec![payment().leg(CARD, "475.00").leg(JOINT, "-480.00").leg("Expenses:Fees", "5.00")],
        ["0", "0", "480.00"], &[("Fees", "-5.00")], "0", &[Attention::PaymentOutsideFunding]
    )]
    #[case::with_an_unusable_override(
        vec![
            payment()
                .meta("statement", MetaValue::Text("soon".to_owned()))
                .leg(CARD, "475.00")
                .leg(JOINT, "-475.00"),
        ],
        ["0", "0", "475.00"], &[], "0", &[Attention::OverrideNotAMonth("soon".to_owned())]
    )]
    fn a_payment_changes_only_what_is_recorded(
        #[case] payments: Vec<Tx>,
        #[case] recorded: [&str; 3],
        #[case] other: &[(&str, &str)],
        #[case] left_unpaid: &str,
        #[case] attention: &[Attention],
    ) {
        let made = payments.len();
        let history = history(december().into_iter().chain(payments));

        let split = history.split("2026-12");

        let [alex, sam, joint] = recorded.map(decimal);
        assert_eq!(
            shares(&split),
            [
                ("Alex", decimal("55.00"), alex),
                ("Sam", decimal("60.00"), sam),
                ("Joint", decimal("360.00"), joint)
            ]
        );
        let found: Vec<(&str, Decimal)> = split
            .other
            .iter()
            .map(|row| (row.label.as_str(), row.recorded))
            .collect();
        let other: Vec<(&str, Decimal)> = other.iter().map(|(l, a)| (*l, decimal(a))).collect();
        assert_eq!(found, other);
        assert_eq!((split.payments.len(), split.paid()), (made, made > 0));
        assert_eq!(split.carried, Decimal::ZERO);
        assert_eq!(history.split("2027-01").carried, decimal(left_unpaid));
        assert_eq!(causes(&split, "payment"), attention);
    }

    #[test]
    fn an_empty_statement_has_zero_shares_for_every_owner() {
        let split = history(december()).split("2026-10");

        assert_eq!(
            shares(&split),
            ["Alex", "Sam", "Joint"].map(|label| (label, Decimal::ZERO, Decimal::ZERO))
        );
        assert!(!split.paid());
    }

    #[rstest]
    #[case::by_its_processed_date(
        processed_later((2026, 12, 14), (2026, 12, 16), "bakery"), "2026-12", "2027-01", &[]
    )]
    #[case::by_an_override(
        processed((2026, 12, 16), "bakery").meta("statement", MetaValue::Text("2026-12".to_owned())),
        "2027-01", "2026-12", &[]
    )]
    #[case::by_its_own_date(
        tx((2026, 12, 14), "bakery"), "2027-01", "2026-12", &[Attention::NoProcessedDate]
    )]
    #[case::by_its_own_date_for_want_of_a_month(
        tx((2026, 12, 14), "bakery").meta("statement", MetaValue::Text("soon".to_owned())),
        "2027-01", "2026-12",
        &[Attention::OverrideNotAMonth("soon".to_owned()), Attention::NoProcessedDate]
    )]
    fn a_purchase_counts_where_it_is_placed(
        #[case] purchase: Tx,
        #[case] absent: &str,
        #[case] present: &str,
        #[case] attention: &[Attention],
    ) {
        let history = history([buying(purchase, "8.00")]);

        assert_expected(&history.split(absent), ["0", "0", "0"]);
        let split = history.split(present);
        assert_expected(&split, ["0", "0", "8.00"]);
        assert_eq!(causes(&split, "bakery"), attention);
    }

    #[rstest]
    #[case::from_the_funding_account(JOINT)]
    #[case::from_elsewhere("Assets:Cash")]
    fn a_late_payment_with_an_override_pays_the_statement_it_names(#[case] source: &str) {
        let late = processed((2027, 1, 29), "payment")
            .meta("statement", MetaValue::Text("2026-12".to_owned()))
            .leg(CARD, "475.00")
            .leg(source, "-475.00");
        let history = history(december().into_iter().chain([late]));

        let named = history.split("2026-12");
        assert_eq!(
            named.payments,
            [PaymentLine {
                transaction: "transaction_payment".to_owned(),
                date: Date::new(2027, 1, 29),
                placed_by: PlacedBy::Override,
            }]
        );
        assert_eq!(named.recorded_total(), decimal("475.00"));

        let after = history.split("2027-01");
        assert!(!after.paid());
        assert_eq!(
            (after.recorded_total(), after.carried),
            (Decimal::ZERO, Decimal::ZERO)
        );
    }

    #[test]
    fn a_payment_placed_by_a_guess_is_listed_on_the_statement_it_pays() {
        let unplaced = tx((2026, 12, 29), "payment")
            .leg(CARD, "475.00")
            .leg(JOINT, "-475.00")
            .meta("processed", MetaValue::Text("soon".to_owned()));
        let history = history(december().into_iter().chain([unplaced]));

        let split = history.split("2026-12");

        assert_eq!(
            split.payments,
            [PaymentLine {
                transaction: "transaction_payment".to_owned(),
                date: Date::new(2026, 12, 29),
                placed_by: PlacedBy::TransactionDate,
            }]
        );
        assert_eq!(
            causes(&split, "payment"),
            [Attention::ProcessedNotADate, Attention::NoProcessedDate]
        );
        assert_eq!(split.recorded_total(), decimal("475.00"));
        assert_eq!(history.split("2027-01").attention, []);
    }

    #[test]
    fn a_shared_purchase_has_a_line_under_each_owner() {
        let shared = processed((2026, 12, 3), "shop")
            .leg(CARD, "-50.00")
            .leg("Expenses:Hair", "20.00")
            .leg_tag("alex")
            .leg("Expenses:Food", "30.00");

        let split = history([shared]).split("2026-12");

        let line = |amount| PurchaseLine {
            transaction: "transaction_shop".to_owned(),
            card_postings: vec!["transaction_shop_0".to_owned()],
            date: Date::new(2026, 12, 3),
            amount: decimal(amount),
            placed_by: PlacedBy::Processed,
            shared: true,
        };
        let lines: Vec<&[PurchaseLine]> = split
            .owners
            .iter()
            .map(|share| share.purchases.as_slice())
            .collect();
        assert_eq!(lines, [&[line("20.00")][..], &[], &[line("30.00")]]);
        assert_expected(&split, ["20.00", "0", "30.00"]);
        assert_eq!(split.attention, []);
    }

    #[test]
    fn a_conflict_goes_to_its_own_row_with_nothing_recorded() {
        let disputed = buying(processed((2026, 12, 3), "shop"), "50.00")
            .tag("alex")
            .tag("sam");

        let split = history([disputed]).split("2026-12");

        assert_expected(&split, ["0", "0", "0"]);
        let conflict = split.conflict.as_ref().expect("the tags conflict");
        assert_eq!(
            (
                conflict.expected,
                conflict.recorded,
                conflict.purchases.len()
            ),
            (decimal("50.00"), Decimal::ZERO, 1)
        );
        assert_eq!(split.expected_total(), decimal("50.00"));
        assert_eq!(causes(&split, "shop"), [Attention::Conflict]);
    }

    #[rstest]
    #[case::a_bare_credit(
        processed((2026, 12, 5), "odd").leg(CARD, "10.00"), "-10.00", Attention::BareCredit
    )]
    #[case::legs_that_do_not_divide(
        processed((2026, 12, 5), "odd").leg(CARD, "-30.00").leg("Expenses:Hair", "20.00").leg_tag("alex"),
        "30.00", Attention::NotDivisible
    )]
    #[case::a_funding_leg(
        processed((2026, 12, 5), "odd").leg(CARD, "-30.00").leg(SAM, "30.00"),
        "30.00", Attention::TouchesFunding
    )]
    #[case::a_foreign_card_leg_beside_another(
        processed((2026, 12, 5), "odd").leg(CARD, "-30.00").leg_in(CARD, "-7.00", "USD"),
        "30.00", Attention::ForeignCardLeg
    )]
    #[case::only_a_foreign_card_leg(
        processed((2026, 12, 5), "odd").leg_in(CARD, "-7.00", "USD").leg_in("Expenses:Food", "7.00", "USD"),
        "0", Attention::ForeignCardLeg
    )]
    #[case::only_a_card_leg_without_an_amount(
        processed((2026, 12, 5), "odd").leg_without_amount(CARD),
        "0", Attention::ForeignCardLeg
    )]
    fn an_odd_purchase_is_listed(
        #[case] odd: Tx,
        #[case] joint: &str,
        #[case] attention: Attention,
    ) {
        let split = history([odd]).split("2026-12");

        assert_expected(&split, ["0", "0", joint]);
        assert_eq!(causes(&split, "odd"), [attention]);
    }

    #[test]
    fn a_purchase_of_nothing_keeps_its_row() {
        let split = history([buying(processed((2026, 12, 5), "sample"), "0.00")]).split("2026-12");

        let amounts: Vec<Decimal> = split.owners[2].purchases.iter().map(|l| l.amount).collect();
        assert_eq!(amounts, [Decimal::ZERO]);
    }

    #[rstest]
    #[case::once(&["reversal"], "0", 0)]
    #[case::twice(&["reversal", "second_reversal"], "-60.00", 1)]
    fn a_reversal_cancels_its_original(
        #[case] reversals: &[&str],
        #[case] sam: &str,
        #[case] lines: usize,
    ) {
        let original = buying(processed((2026, 12, 3), "wax"), "60.00").tag("sam");
        let reversals = reversals.iter().map(|name| {
            buying(processed((2026, 12, 3), name), "-60.00")
                .tag("sam")
                .reversing("transaction_wax")
        });

        let split = history([original].into_iter().chain(reversals)).split("2026-12");

        assert_expected(&split, ["0", sam, "0"]);
        assert_eq!(split.owners[1].purchases.len(), lines);
    }

    #[test]
    fn a_payment_and_its_reversal_leave_the_statement_unpaid() {
        let paid = payment().leg(CARD, "475.00").leg(JOINT, "-475.00");
        let reversal = processed((2026, 12, 30), "reversal")
            .leg(CARD, "-475.00")
            .leg(JOINT, "475.00")
            .reversing("transaction_payment");

        let history = history(december().into_iter().chain([paid, reversal]));

        let split = history.split("2026-12");
        assert_eq!(
            (split.payments.as_slice(), split.other.as_slice()),
            (&[][..], &[][..])
        );
        assert_eq!(split.recorded_total(), Decimal::ZERO);
        assert_eq!(history.split("2027-01").carried, decimal("475.00"));
    }

    #[rstest]
    #[case::oldest_first([0, 1, 2])]
    #[case::newest_first([2, 1, 0])]
    #[case::last_reversal_first([2, 0, 1])]
    #[case::first_reversal_first([1, 2, 0])]
    fn a_reversed_reversal_leaves_the_original(#[case] order: [usize; 3]) {
        let row = |position| match position {
            0 => buying(processed((2026, 12, 3), "wax"), "60.00").tag("sam"),
            1 => buying(processed((2026, 12, 4), "reversal"), "-60.00")
                .tag("sam")
                .reversing("transaction_wax"),
            _ => buying(processed((2026, 12, 5), "reinstated"), "60.00")
                .tag("sam")
                .reversing("transaction_reversal"),
        };

        let split = history(order.map(row)).split("2026-12");

        let kept: Vec<&str> = split.owners[1]
            .purchases
            .iter()
            .map(|line| line.transaction.as_str())
            .collect();
        assert_eq!(kept, ["transaction_wax"]);
    }

    #[test]
    fn expected_and_carried_make_up_the_balance_of_the_card() {
        let bought = |on, name, amount| buying(processed(on, name), amount);
        let paid = |on, name, amount: &str| {
            processed(on, name)
                .leg(CARD, amount)
                .leg(JOINT, &format!("-{amount}"))
        };
        let history = history([
            bought((2026, 9, 20), "haircut", "30.00").tag("alex"),
            bought((2026, 10, 15), "wax", "60.00").tag("sam"),
            bought((2026, 10, 16), "groceries", "200.00"),
            paid((2026, 10, 29), "in_full", "90.00"),
            bought((2026, 11, 3), "refund", "-20.00"),
            bought((2026, 11, 20), "cinema", "25.00"),
            paid((2026, 11, 29), "too_little", "100.00"),
            paid((2027, 1, 2), "too_much", "150.00"),
        ]);

        for (label, balance) in [
            ("2026-10", "90.00"),
            ("2026-11", "180.00"),
            ("2026-12", "105.00"),
            ("2027-01", "-45.00"),
        ] {
            let split = history.split(label);

            assert_eq!(history.owed_at(split.statement.close), decimal(balance));
            assert_eq!(
                split.carried + split.expected_total(),
                decimal(balance),
                "{label}"
            );
        }
    }

    #[test]
    fn a_reversal_without_its_original_still_counts() {
        let reversal = buying(processed((2026, 12, 3), "reversal"), "-60.00")
            .tag("sam")
            .reversing("transaction_elsewhere");

        assert_expected(&history([reversal]).split("2026-12"), ["0", "-60.00", "0"]);
    }

    #[rstest]
    #[case::purchases(
        processed((2026, 12, 4), "vast").leg(CARD, "-39000000000000000000000000000"),
        "2026-12"
    )]
    #[case::payment(
        payment()
            .leg(CARD, "1.00")
            .leg(ALEX, "-79228162514264337593543950335")
            .leg(SAM, "-79228162514264337593543950335"),
        "2027-01"
    )]
    fn figures_too_large_to_add_are_left_out_and_listed(#[case] vast: Tx, #[case] on: &str) {
        let first = processed((2026, 12, 3), "large").leg(CARD, "-39000000000000000000000000000");
        let history = history([first, vast]);

        let split = history.split("2026-12");

        assert_expected(&split, ["0", "0", "39000000000000000000000000000"]);
        assert_eq!(split.recorded_total(), Decimal::ZERO);
        let listed: Vec<Attention> = history
            .split(on)
            .attention
            .into_iter()
            .map(|(_, cause)| cause)
            .collect();
        assert_eq!(listed, [Attention::ForeignCardLeg]);
    }

    #[test]
    fn every_statement_with_a_row_is_offered_without_filling_the_gaps() {
        let moved = |name, label: &str| {
            buying(processed((2026, 11, 20), name), "8.00")
                .meta("statement", MetaValue::Text(label.to_owned()))
        };
        let history = history([
            moved("late", "2062-12"),
            moved("early", "1926-12"),
            buying(processed((2026, 10, 3), "bakery"), "8.00"),
        ]);

        assert_eq!(
            history.offered(),
            [
                "1926-12", "2026-10", "2026-11", "2026-12", "2027-01", "2062-12"
            ]
        );
        for label in history.offered() {
            history.split(&label);
        }
        assert_eq!(history.split("2026-10").carried, decimal("8.00"));
    }

    #[test]
    fn a_payment_offers_the_statement_it_pays() {
        let history = history([payment().leg(CARD, "475.00").leg(JOINT, "-475.00")]);

        assert_eq!(history.offered(), ["2026-12", "2027-01"]);
        assert_eq!(history.split("2027-01").carried, decimal("-475.00"));
    }

    #[test]
    fn a_history_without_rows_offers_nothing() {
        let history = history([]);

        assert_eq!(history.offered(), Vec::<String>::new());
    }
}
