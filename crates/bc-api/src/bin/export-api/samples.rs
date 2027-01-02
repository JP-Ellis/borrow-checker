//! Values whose JSON `e2e/contract` type-checks against the generated types.
//!
//! They cover the shapes `ts-rs` could describe differently from what serde
//! writes: patches, containers with a conversion, tagged enums and strings that
//! hold a number or a date.

use std::collections::BTreeSet;

use bc_api::AccountDetail;
use bc_api::AccountPatchDto;
use bc_api::AccountRef;
use bc_api::AccountType;
use bc_api::AcquisitionDto;
use bc_api::AmortizationPayment;
use bc_api::AmortizationSchedule;
use bc_api::Amount;
use bc_api::ApplyAction;
use bc_api::ApplyLine;
use bc_api::ApplyReport;
use bc_api::ApplyTotals;
use bc_api::BalanceCheckStatusInfo;
use bc_api::BatchState;
use bc_api::BcError;
use bc_api::BudgetInfo;
use bc_api::BudgetIntent;
use bc_api::BudgetPatch;
use bc_api::BudgetStatusRow;
use bc_api::BudgetTargetText;
use bc_api::BudgetTreeNode;
use bc_api::CategoryReport;
use bc_api::CategoryRow;
use bc_api::ClosePreviewDto;
use bc_api::CommitResult;
use bc_api::CommodityInfo;
use bc_api::CommodityPatch;
use bc_api::CompoundingFrequency;
use bc_api::Cost;
use bc_api::CreatedAccounts;
use bc_api::CreatedToken;
use bc_api::DeclarationKindInfo;
use bc_api::DepreciationPolicyDto;
use bc_api::DevicePoll;
use bc_api::DiscardPreview;
use bc_api::ExportLevel;
use bc_api::ExportedFile;
use bc_api::ExportedLedger;
use bc_api::FailureStageInfo;
use bc_api::HoldingValuation;
use bc_api::ImportBlocker;
use bc_api::ImportBlockerKind;
use bc_api::ImportFailure;
use bc_api::ImportProfileInfo;
use bc_api::ImportResult;
use bc_api::LegFateInfo;
use bc_api::MetaKeyDefDto;
use bc_api::MetaTypeDto;
use bc_api::MetaValueDto;
use bc_api::MetadataKeyUsage;
use bc_api::MetadataUsage;
use bc_api::NetWorth;
use bc_api::NetWorthHolding;
use bc_api::NewToken;
use bc_api::Period;
use bc_api::PluginInfo;
use bc_api::PluginKind;
use bc_api::PostingAmount;
use bc_api::PostingChanges;
use bc_api::PostingDraft;
use bc_api::PostingSelector;
use bc_api::PostingStep;
use bc_api::PreviewResult;
use bc_api::ProfileDetail;
use bc_api::ProfileOutcome;
use bc_api::ProfileRun;
use bc_api::QueryProblem;
use bc_api::Quote;
use bc_api::RejectedLeg;
use bc_api::RejectedRow;
use bc_api::Reply;
use bc_api::RowFateInfo;
use bc_api::RowKind;
use bc_api::SourceStatusInfo;
use bc_api::Spread;
use bc_api::SyncReport;
use bc_api::TokenInfo;
use bc_api::TokenKind;
use bc_api::TransactionChanges;
use bc_api::TransactionTarget;
use bc_api::TypedMeta;
use bc_api::UncheckedReasonInfo;
use bc_api::ValuationSource;
use bc_api::Warning;
use bc_api::WarningKind;
use bc_api::commands;
use jiff::Timestamp;
use rust_decimal::Decimal;
use serde::Serialize;
use ts_rs::TS;

use crate::render;

/// Samples rendered so far.
#[derive(Default)]
struct Samples {
    /// Types the samples name.
    names: BTreeSet<String>,
    /// One assertion per sample.
    checks: Vec<String>,
    /// Errors with the text each displays, as TypeScript array items.
    messages: Vec<String>,
}

impl Samples {
    /// Appends `value`, asserted to have the TypeScript type of `T`.
    #[expect(clippy::expect_used, reason = "every DTO serialises")]
    fn add<T>(&mut self, value: &T)
    where
        T: Serialize + TS,
    {
        let config = render::config();
        let json = serde_json::to_string_pretty(value).expect("a DTO serialises");
        self.names.insert(T::ident(&config));
        self.checks
            .push(format!("({json}) satisfies Wire<{}>;\n", T::name(&config)));
    }

    /// Appends `error` with the text it displays, for a test to compare.
    #[expect(clippy::expect_used, reason = "every error serialises")]
    fn add_error(&mut self, error: &BcError) {
        self.names.insert(BcError::ident(&render::config()));
        let item = serde_json::json!({ "error": error, "message": error.to_string() });
        let json = serde_json::to_string_pretty(&item).expect("an error serialises");
        self.messages.push(format!("{json},\n"));
    }
}

/// Renders `samples.ts`.
///
/// # Returns
///
/// The whole file.
pub(crate) fn render() -> String {
    let mut samples = Samples::default();
    accounts(&mut samples);
    assets(&mut samples);
    transactions(&mut samples);
    registries(&mut samples);
    budget(&mut samples);
    reports(&mut samples);
    exports(&mut samples);
    import_profiles(&mut samples);
    import(&mut samples);
    sign_in(&mut samples);
    replies(&mut samples);
    let names: Vec<String> = samples.names.into_iter().collect();
    format!(
        "{}\nimport type {{\n  {},\n}} from '../../web/src/lib/api/generated/contract.js';\nimport type {{ Wire }} from './wire.js';\n\n{}\n\
         /** Errors as serde writes them, each with the text Rust displays for it. */\n\
         export const errorMessages: {{ error: Wire<BcError>; message: string }}[] = [\n{}];\n",
        render::HEADER,
        names.join(",\n  "),
        samples.checks.concat(),
        samples.messages.concat()
    )
}

/// A fixed date.
const DATE: jiff::civil::Date = jiff::civil::date(2026, 1, 31);

/// An amount of 10.50 AUD.
fn amount() -> Amount {
    Amount::new(Decimal::new(1050, 2), "AUD")
}

/// Patches, the acquisition record and the lifecycle previews.
fn accounts(samples: &mut Samples) {
    samples.add(&commands::NoArgs {});
    samples.add(&AccountPatchDto::default());
    samples.add(
        &AccountPatchDto::builder()
            .parent_id(None)
            .description(None)
            .opened_on(None)
            .build(),
    );
    samples.add(
        &AccountPatchDto::builder()
            .name("Cash")
            .parent_id(Some("account_1".to_owned()))
            .opened_on(Some(DATE))
            .closed_on(DATE)
            .acquisition(
                AcquisitionDto::builder()
                    .cost(Amount::new(Decimal::new(1050, 2), "AUD"))
                    .depreciation_policy(DepreciationPolicyDto::StraightLine {
                        annual_rate: Decimal::new(25, 2),
                    })
                    .build(),
            )
            .build(),
    );
    samples.add(&DepreciationPolicyDto::None);
    let account = AccountRef::new("account_1", "Assets:Cash");
    samples.add(
        &ClosePreviewDto::builder()
            .cascade(vec![account.clone()])
            .balances(vec![(account, vec![amount()])])
            .postings_after(1)
            .build(),
    );
}

/// Created accounts, valuations and loans.
fn assets(samples: &mut Samples) {
    samples.add(
        &CreatedAccounts::builder()
            .account(
                AccountDetail::builder()
                    .id("account_2")
                    .name("Car")
                    .path("Assets :: Car")
                    .parent_id("account_1")
                    .account_type(AccountType::Asset)
                    .commodity_codes(vec!["AUD".to_owned()])
                    .tags(vec![])
                    .opened_on(DATE)
                    .event_count(1)
                    .build(),
            )
            .created(true)
            .also_created(vec![AccountRef::new("account_1", "Assets")])
            .build(),
    );
    samples.add(&commands::RecordValuationArgs {
        account: "Assets:Car".to_owned(),
        counterpart: "Equity:Revaluation".to_owned(),
        value: amount(),
        source: ValuationSource::ManualEstimate,
        date: DATE,
    });
    samples.add(
        &commands::SetLoanTermsArgs::builder()
            .account("Assets:Loan")
            .principal(amount())
            .annual_rate(Decimal::new(65, 3))
            .start_date(DATE)
            .term_months(12)
            .repayment_frequency(Period::Monthly)
            .compounding_frequency(CompoundingFrequency::Daily)
            .offset_accounts(vec!["Assets:Offset".to_owned()])
            .build(),
    );
    samples.add(
        &AmortizationSchedule::builder()
            .commodity("AUD")
            .rows(vec![
                AmortizationPayment::builder()
                    .payment_number(1)
                    .date(DATE)
                    .total_payment(Decimal::new(1050, 2))
                    .principal(Decimal::new(1000, 2))
                    .interest(Decimal::new(50, 2))
                    .remaining_balance(Decimal::ZERO)
                    .build(),
            ])
            .build(),
    );
}

/// Amounts, quotes and metadata values as postings carry them.
fn transactions(samples: &mut Samples) {
    samples.add(&PostingAmount::Stored(amount()));
    samples.add(&PostingAmount::Derived(vec![amount()]));
    samples.add(&PostingAmount::Ambiguous);
    samples.add(&Cost::new(Quote::PerUnit(amount()), Some(DATE), None));
    samples.add(&MetaValueDto::Text("invoice".to_owned()));
    samples.add(&MetaValueDto::Number(Decimal::new(15, 1)));
    samples.add(&MetaValueDto::Boolean(true));
    samples.add(&MetaValueDto::Date(DATE));
    samples.add(&MetaValueDto::Timestamp(Timestamp::UNIX_EPOCH));
    samples.add(&MetaValueDto::Amount(amount()));
    samples.add(&commands::RecordTransactionArgs {
        date: DATE,
        description: "Supermarket".to_owned(),
        metadata: vec![TypedMeta::new("payee", "Supermarket")],
        tags: vec!["trip:example".to_owned()],
        postings: vec![
            PostingDraft::builder()
                .account("Expenses:Food")
                .amount(amount())
                .spread(Spread::new(DATE, DATE))
                .build(),
            PostingDraft::builder().account("Assets:Cash").build(),
        ],
    });
    amendments(samples);
    let leg = RejectedLeg::new(
        "source_ref_1".to_owned(),
        "Assets:Cash".to_owned(),
        DATE,
        "Supermarket".to_owned(),
        Some(amount()),
    );
    samples.add(&RejectedRow::Leg {
        transaction_id: "transaction_1".to_owned(),
        leg: leg.clone(),
    });
    samples.add(&RejectedRow::Transaction {
        deleted_transaction_id: "transaction_2".to_owned(),
        legs: vec![leg],
    });
}

/// Changes to a stored transaction, each clearable field absent, `null` and set.
fn amendments(samples: &mut Samples) {
    let named = || PostingSelector::Named {
        name: "Expenses:Food".to_owned(),
    };
    samples.add(&commands::AmendTransactionArgs {
        target: TransactionTarget::Id {
            id: "transaction_1".to_owned(),
        },
        changes: TransactionChanges::default(),
        postings: vec![
            PostingStep::Set {
                posting: named(),
                changes: PostingChanges::default(),
            },
            PostingStep::Remove { posting: named() },
        ],
    });
    samples.add(&commands::AmendTransactionArgs {
        target: TransactionTarget::Find {
            account: "Assets:Cash".to_owned(),
            date: DATE,
            amount: None,
        },
        changes: TransactionChanges::builder()
            .date(DATE)
            .description("Supermarket")
            .set_metadata(vec![TypedMeta::new("payee", "Supermarket")])
            .clear_metadata(vec!["note".to_owned()])
            .add_tags(vec!["trip:example".to_owned()])
            .remove_tags(vec!["trip:other".to_owned()])
            .build(),
        postings: vec![PostingStep::Set {
            posting: PostingSelector::AccountAmount {
                account: "Expenses:Food".to_owned(),
                amount: amount(),
            },
            changes: PostingChanges::builder()
                .price(None)
                .cost(None)
                .spread(None)
                .build(),
        }],
    });
    samples.add(&commands::AmendTransactionArgs {
        target: TransactionTarget::Find {
            account: "Assets:Cash".to_owned(),
            date: DATE,
            amount: Some(amount().value),
        },
        changes: TransactionChanges::default(),
        postings: vec![
            PostingStep::Add {
                posting: PostingDraft::builder().account("Assets:Cash").build(),
            },
            PostingStep::Set {
                posting: named(),
                changes: PostingChanges::builder()
                    .account("Expenses:Household")
                    .amount(amount())
                    .price(Some(Quote::PerUnit(amount())))
                    .cost(Some(Quote::Total(amount())))
                    .lot_date(DATE)
                    .lot_label("lot-a")
                    .spread(Some(Spread::new(DATE, DATE)))
                    .build(),
            },
        ],
    });
}

/// Commodities, their patches, metadata keys and plugins.
fn registries(samples: &mut Samples) {
    let mut commodity = CommodityInfo::new("commodity_1", "ACME", None, vec![], 2, false, false);
    samples.add(&commodity);
    commodity.active_from = Some(DATE);
    commodity.active_until = Some(DATE);
    samples.add(&commodity);
    samples.add(&CommodityPatch::default());
    samples.add(
        &CommodityPatch::builder()
            .name(None)
            .symbol(None)
            .exchange(None)
            .description(None)
            .active_from(None)
            .active_until(None)
            .build(),
    );
    samples.add(
        &CommodityPatch::builder()
            .name(Some("Acme Ltd".to_owned()))
            .add_aliases(vec!["acme-shares".to_owned()])
            .remove_aliases(vec!["acme".to_owned()])
            .decimals(4)
            .is_iso(false)
            .active_from(Some(DATE))
            .build(),
    );
    let mut key = MetaKeyDefDto::new("invoice", MetaTypeDto::Number);
    samples.add(&key);
    key.created_at = Some(Timestamp::UNIX_EPOCH);
    samples.add(&key);
    samples.add(
        &MetadataKeyUsage::builder()
            .key("invoice".to_owned())
            .ty(MetaTypeDto::Number)
            .created_at(Timestamp::UNIX_EPOCH)
            .usage(MetadataUsage::new(2, 1))
            .mismatched(1)
            .build(),
    );
    samples.add(&PluginInfo::new(
        "csv".to_owned(),
        PluginKind::Importer,
        0,
        "csv.wasm".to_owned(),
        "/plugins/csv.wasm".to_owned(),
        false,
    ));
}

/// Periods, patches, the figure container and the figures beside it.
fn budget(samples: &mut Samples) {
    samples.add(&Period::Monthly);
    samples.add(&Period::Fortnightly { anchor: DATE });
    samples.add(&Period::FinancialYear {
        start_month: 7,
        start_day: 1,
    });
    samples.add(&Period::Custom {
        days: Some(10),
        weeks: None,
        months: None,
    });
    samples.add(&commands::EffectiveDate(DATE));
    samples.add(&BudgetPatch::default());
    samples.add(&BudgetPatch::builder().name(None).target(None).build());
    samples.add(
        &BudgetPatch::builder()
            .target(Some(BudgetTargetText::new("(30.00 / 4)", "AUD")))
            .intent(BudgetIntent::Goal)
            .build(),
    );
    samples.add(
        &BudgetStatusRow::builder()
            .budget(
                BudgetInfo::builder()
                    .id("budget_1")
                    .account(AccountRef::new("account_1", "Expenses :: Groceries"))
                    .build(),
            )
            .window_start(DATE)
            .window_end(DATE)
            .allocated(Decimal::ZERO)
            .actuals(Decimal::ZERO)
            .rollover(Decimal::ZERO)
            .available(Decimal::ZERO)
            .mixed(false)
            .unvalued(vec![amount()])
            .build(),
    );
    samples.add(
        &BudgetTreeNode::builder()
            .id("budget_1")
            .kind(RowKind::Budget)
            .account_id("account_1")
            .label("Groceries")
            .actual(amount())
            .default_intent(BudgetIntent::Limit)
            .claimed(Decimal::new(5, 1))
            .native_period_label("monthly")
            .build(),
    );
}

/// Report figures, with each way a holding can enter a total.
fn reports(samples: &mut Samples) {
    let account = AccountRef::new("account_1", "Assets :: Cash");
    let holding = |archived, valuation| {
        NetWorthHolding::builder()
            .account(account.clone())
            .archived(archived)
            .balance(amount())
            .valuation(valuation)
            .build()
    };
    samples.add(
        &NetWorth::builder()
            .total(amount())
            .holdings(vec![
                holding(false, HoldingValuation::Native),
                holding(true, HoldingValuation::Converted { amount: amount() }),
                holding(false, HoldingValuation::Unvalued),
            ])
            .converted(vec![amount()])
            .unvalued(vec![amount()])
            .build(),
    );
    samples.add(&commands::CategoryReportArgs {
        start: DATE,
        end: DATE,
        accounts: vec!["Expenses:Groceries".to_owned()],
        tags: vec!["trip".to_owned()],
        commodity: None,
    });
    samples.add(
        &CategoryReport::builder()
            .start(DATE)
            .end(DATE)
            .rows(vec![
                CategoryRow::builder()
                    .account(account)
                    .depth(0)
                    .own(amount())
                    .rolled_up(amount())
                    .build(),
            ])
            .total(amount())
            .excluded_postings(1)
            .ambiguous_transactions(0)
            .build(),
    );
}

/// An export of each level, and a report of an applied one.
fn exports(samples: &mut Samples) {
    samples.add(&commands::ExportLedgerArgs {
        format: "beancount".to_owned(),
        level: ExportLevel::Archive,
        from: Some(DATE),
        until: None,
        query: None,
    });
    samples.add(
        &ExportedLedger::builder()
            .transactions(1)
            .files(vec![ExportedFile::new("export.bean", "")])
            .sidecar("{}".to_owned())
            .build(),
    );
    samples.add(
        &ApplyReport::builder()
            .batch_id("import_batch_1".to_owned())
            .lines(vec![
                ApplyLine::builder()
                    .action(ApplyAction::Refused)
                    .handle("a1b".to_owned())
                    .date(DATE)
                    .description("Supermarket".to_owned())
                    .reason("changed since export".to_owned())
                    .build(),
            ])
            .totals(ApplyTotals::default())
            .build(),
    );
}

/// Import profiles.
fn import_profiles(samples: &mut Samples) {
    let config = serde_json::json!({ "account": "Assets:Cash", "header": { "lines": 3_i32 } });
    samples.add(
        &ImportProfileInfo::builder()
            .id("profile_1".to_owned())
            .name("everyday".to_owned())
            .importer("csv".to_owned())
            .installed(true)
            .config_text(config.to_string())
            .created_at(Timestamp::UNIX_EPOCH)
            .build(),
    );
    samples.add(
        &ProfileDetail::builder()
            .id("profile_1".to_owned())
            .name("everyday".to_owned())
            .importer("csv".to_owned())
            .config(config.clone())
            .created_at(Timestamp::UNIX_EPOCH)
            .build(),
    );
    samples.add(&commands::UpdateImportProfileArgs {
        name: "everyday".to_owned(),
        new_name: None,
        importer: Some("ofx".to_owned()),
        config: Some(config),
    });
}

/// What an import reports, and the enums it reports through.
fn import(samples: &mut Samples) {
    samples.add(&SourceStatusInfo::Parsed { directives: 2 });
    samples.add(&SourceStatusInfo::Failed {
        reason: "unreadable".to_owned(),
    });
    samples.add(&DeclarationKindInfo::Open);
    samples.add(&BalanceCheckStatusInfo::Agreed);
    samples.add(&BalanceCheckStatusInfo::Unchecked {
        reason: UncheckedReasonInfo::MissingAccount,
    });
    samples.add(&RowFateInfo::Create);
    samples.add(&RowFateInfo::Conflict {
        owners: vec!["transaction_1".to_owned()],
    });
    samples.add(&LegFateInfo::Stored);
    samples.add(&LegFateInfo::Skipped {
        cause: "tombstoned".to_owned(),
    });
    samples.add(&BatchState::Complete);
    samples.add(&DiscardPreview::Blocked { dependants: vec![] });
    let failure = ImportFailure::builder()
        .stage(FailureStageInfo::SourceChanged)
        .message("the source changed".to_owned())
        .build();
    samples.add(&PreviewResult::Failed(failure.clone()));
    samples.add(&CommitResult::Failed(failure));
    let result = ImportResult::builder()
        .batch_id("import_batch_1".to_owned())
        .sources(vec![])
        .new_transactions(1)
        .attached_postings(0)
        .skipped_postings(0)
        .unresolved_account_postings(0)
        .unresolved_commodity_postings(0)
        .other_skipped_postings(0)
        .skipped_rejected(0)
        .skips_by_cause(vec![])
        .unresolved_accounts(vec![])
        .unresolved_commodities(vec![])
        .created_tags(vec![])
        .created_accounts(vec![])
        .declared(vec![])
        .balance_checks(vec![])
        .build();
    samples.add(&CommitResult::Imported(result.clone()));
    let run = |outcome| {
        ProfileRun::builder()
            .profile("everyday".to_owned())
            .importer("csv".to_owned())
            .outcome(outcome)
            .build()
    };
    samples.add(
        &SyncReport::builder()
            .profiles(vec![
                run(ProfileOutcome::Committed {
                    result,
                    warnings: vec![],
                }),
                run(ProfileOutcome::Failed {
                    failure: ImportFailure::builder()
                        .stage(FailureStageInfo::Engine)
                        .message("not found: account_1".to_owned())
                        .error(BcError::NotFound("account_1".to_owned()))
                        .batch_id("import_batch_2".to_owned())
                        .build(),
                }),
            ])
            .build(),
    );
    samples.add(&commands::PreviewUploadArgs {
        profile: "everyday".to_owned(),
        files: vec![commands::StatementFile {
            file_name: "june.csv".to_owned(),
            content: b"invented".to_vec(),
        }],
    });
    samples.add(
        &ImportBlocker::builder()
            .kind(ImportBlockerKind::UnresolvedAccount)
            .items(vec!["Expenses:Dining".to_owned()])
            .build(),
    );
}

/// Tokens and the answers to a poll.
fn sign_in(samples: &mut Samples) {
    let login = TokenInfo::builder()
        .id("token1")
        .kind(TokenKind::Login)
        .name("laptop")
        .created_at(Timestamp::UNIX_EPOCH)
        .last_used_at(Timestamp::UNIX_EPOCH)
        .expires_at(Timestamp::UNIX_EPOCH)
        .build();
    samples.add(&login);
    let machine = TokenInfo::builder()
        .id("token2")
        .kind(TokenKind::Machine)
        .name("backup")
        .created_at(Timestamp::UNIX_EPOCH)
        .expires_at(Timestamp::UNIX_EPOCH)
        .build();
    samples.add(&CreatedToken::new("bcm_example", machine));
    samples.add(&NewToken::new("backup", Timestamp::UNIX_EPOCH));
    samples.add(&DevicePoll::Pending);
    samples.add(&DevicePoll::Approved {
        token: "bcl_example".to_owned(),
        user: "alex".to_owned(),
    });
}

/// The envelope and the errors.
fn replies(samples: &mut Samples) {
    samples.add(&Reply::with_warnings(
        (),
        [
            Warning::new(
                WarningKind::PostingAfterAccountClosed,
                Some("account_1".to_owned()),
                "Assets:Cash closed on 2026-01-31",
            ),
            Warning::new(WarningKind::Unbalanced, None, "unbalanced by 10.50 AUD")
                .with_amounts(vec![amount()]),
        ],
    ));
    samples.add_error(&BcError::NotFound("account_1".to_owned()));
    samples.add_error(&BcError::AlreadyClosed("account_1".to_owned()));
    samples.add_error(&BcError::Preflight(
        "2 problems, nothing written".to_owned(),
    ));
    samples.add_error(&BcError::Query(vec![
        QueryProblem::new("unknown key '@colour'", 0, 7),
        QueryProblem::new("unclosed group", 8, 9),
    ]));
    samples.add_error(&BcError::SignedOut);
}
