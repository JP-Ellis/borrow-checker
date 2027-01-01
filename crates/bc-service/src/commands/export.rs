//! Command handler for exporting the ledger through an exporter plugin.

use std::sync::Arc;

use bc_api::BcError;
use bc_api::ExportLevel;
use bc_api::Reply;
use bc_api::Warning;
use bc_api::WarningKind;
use bc_api::commands;
use bc_core::ExportError;
use bc_core::Exporter as _;
use bc_plugins::PluginImporter;

use crate::AppState;
use crate::Handle;

/// Renders the selected transactions through an exporter plugin.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] when no loaded plugin has the format's name,
/// [`BcError::Query`] for query text that does not parse or resolve, and
/// [`BcError::Validation`] for a plugin that does not export, for names the
/// format cannot spell (listing every one) or for a metadata key the round
/// trip reserves. Returns [`BcError::Internal`] when the plugin fails or the
/// ledger cannot be read.
impl Handle<commands::ExportLedger> for AppState {
    async fn handle(
        &self,
        args: commands::ExportLedgerArgs,
    ) -> Result<Reply<bc_api::ExportedLedger>, BcError> {
        let commands::ExportLedgerArgs {
            format,
            level,
            from,
            until,
            query,
        } = args;
        let exporter = plugin(self, &format)
            .ok_or_else(|| BcError::NotFound(format!("a loaded exporter named '{format}'")))?;
        let selection = self
            .transactions
            .parse_query(query.as_deref().unwrap_or_default(), from, until)
            .await?;
        let export = self.round_trip.export(&selection, level.into()).await?;
        let sidecar = export.sidecar.map(|sidecar| sidecar.render()).transpose()?;

        let snapshot = export.snapshot;
        let transactions = u64::try_from(snapshot.transactions.len())
            .map_err(|e| BcError::Internal(e.to_string()))?;
        let warnings = (snapshot.narrowed && level == ExportLevel::Archive).then(|| {
            Warning::new(
                WarningKind::NarrowedArchive,
                None,
                "the archive's balance assertions cover only the exported transactions",
            )
        });
        // The exporter is a synchronous Wasmtime call over the whole selection;
        // run inline it would stall the caller's runtime.
        let files = tokio::task::spawn_blocking(move || exporter.export(&snapshot))
            .await
            .map_err(|join| BcError::Internal(format!("exporter task failed: {join}")))?
            .map_err(|error| exporter_error(&format, &error))?;

        Ok(Reply::with_warnings(
            bc_api::ExportedLedger::builder()
                .transactions(transactions)
                .files(
                    files
                        .into_iter()
                        .map(|file| bc_api::ExportedFile::new(file.path, file.contents))
                        .collect(),
                )
                .maybe_sidecar(sidecar)
                .build(),
            warnings,
        ))
    }
}

/// Returns the loaded plugin named `name`, if there is one.
pub(crate) fn plugin(state: &AppState, name: &str) -> Option<Arc<PluginImporter>> {
    (**state.plugin_registry).as_ref()?.exporter(name)
}

/// Maps an exporter's failure to the error a client sees.
///
/// A format that does not export and a name it cannot spell are the caller's
/// to fix. A plugin failure is not.
fn exporter_error(format: &str, error: &ExportError) -> BcError {
    match *error {
        ExportError::Unspellable(ref names) => BcError::Validation(format!(
            "{format} cannot express these names: {}",
            names.join(", ")
        )),
        ExportError::Unsupported => {
            BcError::Validation(format!("'{format}' does not support export"))
        }
        ExportError::Write(_) | ExportError::Plugin(_) | _ => BcError::Internal(error.to_string()),
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::BcError;
    use bc_core::ExportError;
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::exporter_error;

    #[rstest]
    #[case::unsupported(
        ExportError::Unsupported,
        BcError::Validation("'beancount' does not support export".to_owned())
    )]
    #[case::unspellable(
        ExportError::Unspellable(vec!["a b".to_owned(), "c d".to_owned()]),
        BcError::Validation("beancount cannot express these names: a b, c d".to_owned())
    )]
    #[case::plugin(
        ExportError::Plugin("trapped".to_owned()),
        BcError::Internal(ExportError::Plugin("trapped".to_owned()).to_string())
    )]
    #[case::write(
        ExportError::Write("disk full".to_owned()),
        BcError::Internal(ExportError::Write("disk full".to_owned()).to_string())
    )]
    fn an_export_failure_blames_the_caller_only_for_what_it_can_fix(
        #[case] error: ExportError,
        #[case] expected: BcError,
    ) {
        assert_eq!(exporter_error("beancount", &error), expected);
    }
}
