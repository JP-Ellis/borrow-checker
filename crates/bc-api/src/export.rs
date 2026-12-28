//! Exported ledger files.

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
