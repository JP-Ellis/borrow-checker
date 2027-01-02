//! Arguments of the report definition and report run commands.

use crate::ReportParamValue;

/// Arguments for the commands that act on one report definition.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ReportNameArgs {
    /// The definition's name.
    pub name: String,
}

/// Arguments for the `create_report_definition` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct CreateReportDefinitionArgs {
    /// Unique name for the definition.
    pub name: String,
    /// Name of the report plugin that builds the report.
    pub reporter: String,
    /// The plugin's configuration, an object.
    ///
    /// A number crosses as JSON, so one that a 64-bit integer or float cannot
    /// hold belongs in a string.
    #[ts(type = "Record<string, unknown>")]
    pub config: serde_json::Value,
}

/// Arguments for the `update_report_definition` command.
///
/// A field left out, or `null`, keeps its stored value.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct UpdateReportDefinitionArgs {
    /// The definition's current name.
    pub name: String,
    /// The name to give it.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub new_name: Option<String>,
    /// The report plugin to use instead.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub reporter: Option<String>,
    /// The configuration that replaces the whole stored one. It takes the
    /// same values as in `create_report_definition`.
    #[serde(default)]
    #[ts(optional = nullable, type = "Record<string, unknown> | null")]
    pub config: Option<serde_json::Value>,
}

/// Arguments for the `run_report` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct RunReportArgs {
    /// The definition's name.
    pub name: String,
    /// Values for the parameters that `describe_report` lists. One left out
    /// takes its default.
    #[serde(default)]
    #[ts(optional, as = "Option<Vec<ReportParam>>")]
    pub params: Vec<ReportParam>,
}

/// One parameter of a report run.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ReportParam {
    /// The parameter's key.
    pub key: String,
    /// Its value.
    pub value: ReportParamValue,
}
