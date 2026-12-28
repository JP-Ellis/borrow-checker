//! Exported ledger files, and what applying an edited one did.

use jiff::civil::Date;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

/// How much bookkeeping an export carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[expect(
    clippy::exhaustive_enums,
    reason = "every consumer is in this workspace, and a new level must fail the build where it is \
              mapped, or it would export at another level"
)]
pub enum ExportLevel {
    /// What a person edits day to day, with a sidecar for
    /// `apply_transactions`.
    Working,
    /// Full bookkeeping for a durable copy.
    Archive,
}

/// The files of an export, from the `export_ledger` command.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ExportedLedger {
    /// How many transactions the files hold.
    pub transactions: u64,
    /// The files. A working export has one.
    pub files: Vec<ExportedFile>,
    /// The text `apply_transactions` needs beside the edited file; `None` for
    /// an archive.
    pub sidecar: Option<String>,
}

/// One exported file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ExportedFile {
    /// Where the file belongs under the output directory, with `/` between its
    /// parts. A client checks that it stays there.
    pub path: String,
    /// The file's text.
    pub contents: String,
}

impl ExportedFile {
    /// Creates a file.
    ///
    /// # Arguments
    ///
    /// * `path` - Where it belongs under the output directory.
    /// * `contents` - Its text.
    #[must_use = "constructs an `ExportedFile` without writing it anywhere"]
    pub fn new(path: impl Into<String>, contents: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            contents: contents.into(),
        }
    }
}

/// What applying an edited export did, or would do, from the
/// `apply_transactions` command.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ApplyReport {
    /// The import batch holding what was written; `None` when nothing was.
    pub batch_id: Option<String>,
    /// One line per transaction in the file, in file order.
    pub lines: Vec<ApplyLine>,
    /// How many transactions met each fate.
    pub totals: ApplyTotals,
}

/// What an apply did with one transaction of the file.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ApplyLine {
    /// What happened to it.
    pub action: ApplyAction,
    /// The transaction's handle in the export; a new transaction has none.
    pub handle: Option<String>,
    /// The date the file states.
    #[ts(as = "crate::typescript::IsoDate")]
    pub date: Date,
    /// The description the file states.
    pub description: String,
    /// Why, for a skip or a refusal.
    pub reason: Option<String>,
}

/// What an apply does with one transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ApplyAction {
    /// Replaces the stored transaction.
    Edit,
    /// Stores a new transaction.
    Create,
    /// Deletes the stored transaction.
    Delete,
    /// Writes nothing, since nothing changed.
    Skip,
    /// Leaves the transaction alone and says why.
    Refused,
}

/// How many transactions of a file met each fate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ApplyTotals {
    /// Transactions edited.
    pub edited: u64,
    /// Transactions created.
    pub created: u64,
    /// Transactions deleted.
    pub deleted: u64,
    /// Transactions left as they are.
    pub skipped: u64,
    /// Transactions refused.
    pub refused: u64,
}

impl ApplyTotals {
    /// Counts one more transaction with the fate `action`.
    ///
    /// # Arguments
    ///
    /// * `action` - What happened to it.
    pub const fn count(&mut self, action: ApplyAction) {
        let total = match action {
            ApplyAction::Edit => &mut self.edited,
            ApplyAction::Create => &mut self.created,
            ApplyAction::Delete => &mut self.deleted,
            ApplyAction::Skip => &mut self.skipped,
            ApplyAction::Refused => &mut self.refused,
        };
        *total = total.saturating_add(1);
    }
}
