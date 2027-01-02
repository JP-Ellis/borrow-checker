//! The API contract: the arguments and output of every command, as serde types.
//!
//! `bc-service` runs the commands. The CLI calls them with these types, in its
//! own process or over HTTP. The browser calls them through the TypeScript that
//! `mise run gen:api` generates from this crate, and `bc-wasm` reads the same
//! types. The crate therefore compiles for `wasm32-unknown-unknown` as well as
//! natively.
//!
//! # Type conventions
//!
//! - A monetary amount is an [`Amount`]: a decimal value and a currency code
//! - An ID is a `String`, the text of its newtype in `bc-models`
//! - A public enum carries `#[non_exhaustive]`, or an `#[expect]` that says why
//!   it does not
//! - Every type implements `Send + Sync`, `Serialize`, `Deserialize`, `Clone`
//!   and `Debug`, except that one holding a secret has no `Debug`

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

mod accounts;
mod amend;
mod assets;
mod auth;
mod backup;
mod balances;
mod budget;
pub mod commands;
mod contract;
mod currency;
mod draft;
mod error;
mod export;
mod import;
mod metadata;
mod money;
mod plugins;
mod query;
mod quote;
mod reply;
mod report;
mod settings;
mod sources;
/// Tag API types.
mod tags;
mod transfers;
mod typescript;

pub use accounts::AccountDetail;
pub use accounts::AccountNode;
pub use accounts::AccountPatchDto;
pub use accounts::AccountRef;
pub use accounts::AccountStats;
pub use accounts::AccountType;
pub use accounts::AcquisitionDto;
pub use accounts::ArchivePreviewDto;
pub use accounts::AuditEntry;
pub use accounts::ClosePreviewDto;
pub use accounts::CreatedAccounts;
pub use accounts::CreatedTransaction;
pub use accounts::DepreciationPolicyDto;
pub use accounts::EditPosting;
pub use accounts::EditTransaction;
pub use accounts::Filter;
pub use accounts::FilteredTransaction;
pub use accounts::NewPosting;
pub use accounts::NewTransaction;
pub use accounts::Posting;
pub use accounts::PostingAmount;
pub use accounts::Reconciliation;
pub use accounts::RegisterCursor;
pub use accounts::RegisterPage;
pub use accounts::RegisterRequest;
pub use accounts::RegisterRow;
pub use accounts::SparkPoint;
pub use accounts::Transaction;
pub use accounts::sparkline_bucketing_for;
pub use amend::AmendedTransaction;
pub use amend::PostingChanges;
pub use amend::PostingSelector;
pub use amend::PostingStep;
pub use amend::TransactionChanges;
pub use amend::TransactionTarget;
pub use assets::AmortizationPayment;
pub use assets::AmortizationSchedule;
pub use assets::CompoundingFrequency;
pub use assets::ValuationSource;
pub use auth::AuthInfo;
pub use auth::CreatedToken;
pub use auth::DeviceAnswer;
pub use auth::DeviceCode;
pub use auth::DevicePoll;
pub use auth::DevicePollSecret;
pub use auth::DeviceRequest;
pub use auth::DeviceStart;
pub use auth::NewToken;
pub use auth::TokenInfo;
pub use auth::TokenKind;
pub use backup::BackupInfo;
pub use backup::BackupSettings;
pub use balances::Balances;
pub use bc_period::Period;
pub use budget::BudgetInfo;
pub use budget::BudgetIntent;
pub use budget::BudgetOverview;
pub use budget::BudgetPatch;
pub use budget::BudgetRevisionView;
pub use budget::BudgetRowTransaction;
pub use budget::BudgetStatusRow;
pub use budget::BudgetSummary;
pub use budget::BudgetTargetText;
pub use budget::BudgetTreeNode;
pub use budget::Figure;
pub use budget::FigureError;
pub use budget::NativePeriodRow;
pub use budget::RolloverPolicy;
pub use budget::RowKind;
pub use budget::Verdict;
pub use budget::WindowOverlap;
pub use commands::Command;
pub use contract::CONTRACT_HASH_HEADER;
pub use contract::contract_hash;
pub use currency::CommodityInfo;
pub use currency::CommodityPatch;
pub use draft::PostingDraft;
pub use draft::RecordedTransaction;
pub use draft::Spread;
pub use draft::TypedMeta;
pub use error::Error as BcError;
pub use error::QueryProblem;
pub use export::ApplyAction;
pub use export::ApplyLine;
pub use export::ApplyReport;
pub use export::ApplyTotals;
pub use export::ExportLevel;
pub use export::ExportedFile;
pub use export::ExportedLedger;
pub use import::AccountTotal;
pub use import::BalanceCheckInfo;
pub use import::BalanceCheckStatusInfo;
pub use import::BatchCounts;
pub use import::BatchState;
pub use import::CauseCount;
pub use import::CommitResult;
pub use import::DeclarationKindInfo;
pub use import::DeclaredAccountInfo;
pub use import::DiagnosticInfo;
pub use import::DiscardCounts;
pub use import::DiscardDependant;
pub use import::DiscardInfo;
pub use import::DiscardPreview;
pub use import::FailureStageInfo;
pub use import::ImportBatchInfo;
pub use import::ImportBlocker;
pub use import::ImportBlockerKind;
pub use import::ImportFailure;
pub use import::ImportPreview;
pub use import::ImportProfileInfo;
pub use import::ImportProfiles;
pub use import::ImportResult;
pub use import::KeyFillInfo;
pub use import::LegFateInfo;
pub use import::MAX_BODY_MIB;
pub use import::MetadataFillInfo;
pub use import::PreviewLeg;
pub use import::PreviewResult;
pub use import::PreviewRow;
pub use import::ProfileDetail;
pub use import::ProfileOutcome;
pub use import::ProfileRun;
pub use import::RowFateInfo;
pub use import::SourceOutcomeInfo;
pub use import::SourceStatusInfo;
pub use import::StatementInfo;
pub use import::StoredUpload;
pub use import::SyncReport;
pub use import::UncheckedReasonInfo;
pub use import::UnresolvedItem;
pub use import::UploadCheck;
pub use import::UploadPreview;
pub use metadata::META_KEY_MAX_BYTES;
pub use metadata::MetaEntryDto;
pub use metadata::MetaKeyDefDto;
pub use metadata::MetaKeyProblem;
pub use metadata::MetaTypeDto;
pub use metadata::MetaValueDto;
pub use metadata::MetadataKeyUsage;
pub use metadata::MetadataUsage;
pub use metadata::RegisteredKey;
pub use metadata::RetypeCounts;
pub use metadata::validate_meta_key;
pub use money::Amount;
pub use money::AmountError;
pub use plugins::PluginInfo;
pub use plugins::PluginKind;
pub use query::CatalogCommodity;
pub use query::CatalogKey;
pub use query::CatalogPath;
pub use query::MetaValueCount;
pub use query::QueryCatalog;
pub use quote::Cost;
pub use quote::Quote;
pub use reply::Reply;
pub use reply::Warning;
pub use reply::WarningKind;
pub use report::CategoryReport;
pub use report::CategoryRow;
pub use report::HoldingValuation;
pub use report::NetWorth;
pub use report::NetWorthHolding;
pub use settings::SettingsInfo;
pub use sources::DeleteOutcome;
pub use sources::RejectedLeg;
pub use sources::RejectedRow;
pub use sources::TransactionProvenance;
pub use tags::TagInfo;
pub use transfers::TransferSuggestion;
