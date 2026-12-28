//! Integration tests for bc-plugins loading WASM plugins.

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::path::Path;
    use std::path::PathBuf;

    use bc_core::Directive;
    use bc_core::ImportConfig;
    use bc_core::ImportOutput;
    use bc_core::ImporterRegistry;
    use bc_core::RawTransaction;
    use bc_core::SourceName;
    use bc_core::StatementLocation;
    use bc_plugins::PluginRegistry;
    use pretty_assertions::assert_eq;

    /// Keeps the transactions among an importer's directives, in order.
    fn transactions(output: ImportOutput) -> Vec<RawTransaction> {
        output
            .directives
            .into_iter()
            .filter_map(|directive| {
                if let Directive::Transaction(t) = directive {
                    Some(t)
                } else {
                    None
                }
            })
            .collect()
    }

    /// Returns the directory containing compiled plugin WASM artifacts.
    ///
    /// **Prerequisite:** Plugin WASMs must be built before running these tests.
    /// Run `mise run build-plugins` (or `cargo xtask build-plugins`) from the
    /// workspace root to compile all plugin crates to `target/plugins/`.
    ///
    /// To point at a custom directory, set `BORROW_CHECKER_PLUGIN_DIR`.
    fn get_plugin_dir() -> PathBuf {
        if let Ok(val) = env::var("BORROW_CHECKER_PLUGIN_DIR") {
            PathBuf::from(val)
        } else {
            let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
            path.pop(); // pop bc-plugins
            path.pop(); // pop crates
            path.join("target").join("plugins")
        }
    }

    fn load_registry() -> ImporterRegistry {
        load_registry_with_root(None)
    }

    fn load_registry_with_root(documents_root: Option<&Path>) -> ImporterRegistry {
        let plugin_dir = get_plugin_dir();
        assert!(
            plugin_dir.exists(),
            "Plugin directory does not exist: {}. Please run `mise run build-plugins` first.",
            plugin_dir.display()
        );
        let registry = PluginRegistry::load(&[plugin_dir], documents_root)
            .expect("Failed to load plugin registry");
        registry.into_importer_registry()
    }

    #[test]
    fn csv_plugin_import() {
        let root = env::temp_dir().join("bc-plugins-csv-import-test");
        let dir = root.join("import");
        drop(fs::remove_dir_all(&root));
        fs::create_dir_all(&dir).expect("mkdir");
        fs::write(
            dir.join("transactions.csv"),
            "Date,Amount,Description\n2024-01-15,-42.50,Test\n",
        )
        .expect("write csv");

        let registry = load_registry_with_root(Some(root.as_path()));
        let importer = registry
            .create_for_name("csv")
            .expect("CSV plugin not found in registry");

        assert_eq!(importer.name(), "csv");

        let config_json = r#"{
            "account": "Assets:Test",
            "commodity": "AUD",
            "source_dir": "import",
            "source_glob": "*.csv",
            "date_column": "Date",
            "date_format": "%Y-%m-%d",
            "amount_columns": {"style": "single", "column": "Amount"},
            "description_column": "Description"
        }"#;
        let value: serde_json::Value =
            serde_json::from_str(config_json).expect("hardcoded JSON is valid");
        let config = ImportConfig::from_value(value);

        let txns = transactions(importer.import(&config).expect("Import failed"));
        assert_eq!(txns.len(), 1);
        #[expect(
            clippy::indexing_slicing,
            reason = "test: length asserted on the line above"
        )]
        let first = &txns[0];
        assert_eq!(first.description, "Test");
        let posting = first.postings.first().expect("one posting emitted");
        assert_eq!(posting.account, "Assets:Test");
        let location = first
            .source_location
            .as_ref()
            .expect("csv plugin should report a source location");
        assert_eq!(location.display, "import/transactions.csv data row 1");
        assert!(location.uri.is_none(), "csv plugin does not populate a uri");

        drop(fs::remove_dir_all(&root));
    }

    /// A month that fails to parse crosses the WASM boundary as a failed
    /// source beside the month that parsed, not as rows that never appear.
    #[test]
    fn csv_plugin_reports_a_bad_file_beside_a_good_one() {
        let root = env::temp_dir().join("bc-plugins-csv-file-outcomes-test");
        let dir = root.join("import");
        drop(fs::remove_dir_all(&root));
        fs::create_dir_all(&dir).expect("mkdir");
        fs::write(
            dir.join("2024-01.csv"),
            "Date,Amount,Description\n2024-01-15,-42.50,Test\n",
        )
        .expect("write good csv");
        fs::write(
            dir.join("2024-02.csv"),
            "Date,Amount,Description\n15/02/2024,-9.00,Test\n",
        )
        .expect("write bad csv");

        let registry = load_registry_with_root(Some(root.as_path()));
        let importer = registry
            .create_for_name("csv")
            .expect("CSV plugin not found in registry");
        let config = ImportConfig::from_value(serde_json::json!({
            "account": "Assets:Test",
            "commodity": "AUD",
            "source_dir": "import",
            "source_glob": "*.csv",
            "date_column": "Date",
            "date_format": "%Y-%m-%d",
            "amount_columns": {"style": "single", "column": "Amount"},
            "description_column": "Description"
        }));

        let output = importer
            .import(&config)
            .expect("a bad file fails alone, not the import");

        let [parsed, failed] = output.sources.as_slice() else {
            panic!("one outcome per file, got {:?}", output.sources);
        };
        assert_eq!(
            *parsed,
            bc_core::SourceOutcome::parsed("import/2024-01.csv", 1)
        );
        assert_eq!(failed.source.display, "import/2024-02.csv");
        assert!(
            failed
                .failure()
                .is_some_and(|reason| reason.contains("'Date'")),
            "the reason names the column that broke: {failed:?}"
        );
        assert_eq!(transactions(output).len(), 1);

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn ledger_plugin_loads() {
        let registry = load_registry();
        let importer = registry
            .create_for_name("ledger")
            .expect("Ledger plugin not found in registry");

        assert_eq!(importer.name(), "ledger");
    }

    #[test]
    fn beancount_plugin_loads() {
        let registry = load_registry();
        let importer = registry
            .create_for_name("beancount")
            .expect("Beancount plugin not found in registry");

        assert_eq!(importer.name(), "beancount");
    }

    #[test]
    fn ofx_plugin_loads() {
        let registry = load_registry();
        let importer = registry
            .create_for_name("ofx")
            .expect("OFX plugin not found in registry");

        assert_eq!(importer.name(), "ofx");
    }

    /// Asked without a documents root, because the answer needs no file.
    #[test]
    fn each_plugin_says_where_its_statements_live() {
        let registry = load_registry();
        let glob = |pattern: &str| SourceName::Glob(pattern.to_owned());
        let exact = |name: &str| SourceName::Exact(name.to_owned());
        let cases = [
            (
                "csv",
                serde_json::json!({
                    "account": "Assets:Test",
                    "source_dir": "Bank/Checking",
                    "source_glob": "2025-*.csv",
                }),
                StatementLocation::new("Bank/Checking", glob("2025-*.csv")),
            ),
            (
                "ofx",
                serde_json::json!({ "account": "Assets:Test", "source_file": "Bank/june.ofx" }),
                StatementLocation::new("Bank", exact("june.ofx")),
            ),
            (
                "ledger",
                serde_json::json!({ "source_file": "main.ledger" }),
                StatementLocation::new(".", exact("main.ledger")),
            ),
            (
                "beancount",
                serde_json::json!({ "source_file": "books/old/../main.bean" }),
                StatementLocation::new("books", exact("main.bean")),
            ),
        ];

        for (name, config, expected) in cases {
            let importer = registry.create_for_name(name).expect("plugin is built");
            let location = importer
                .source_location(&ImportConfig::from_value(config))
                .expect(name);
            assert_eq!(location, expected, "{name}");
        }
    }

    #[test]
    fn malformed_config_is_handled_gracefully() {
        let registry = load_registry();
        let importer = registry
            .create_for_name("csv")
            .expect("CSV plugin not found");

        let config = ImportConfig::default();
        importer
            .import(&config)
            .expect_err("import with an incomplete config should return an error");
    }

    /// A guest call made from inside a Tokio runtime must not panic.
    ///
    /// WASI is linked with `add_to_linker_sync`, whose blocking shim calls
    /// `Handle::block_on` when a runtime is current. Every caller is async, so
    /// without the hop onto a runtime-free thread this aborts the process with
    /// "Cannot start a runtime from within a runtime". A synchronous test does
    /// not reach that path, which is why this one drives a runtime.
    #[tokio::test]
    async fn csv_plugin_import_from_within_a_tokio_runtime() {
        let root = env::temp_dir().join("bc-plugins-csv-import-async-test");
        let dir = root.join("import");
        drop(fs::remove_dir_all(&root));
        fs::create_dir_all(&dir).expect("mkdir");
        fs::write(
            dir.join("transactions.csv"),
            "Date,Amount,Description\n2024-01-15,-42.50,Test\n",
        )
        .expect("write csv");

        let registry = load_registry_with_root(Some(root.as_path()));
        let importer = registry
            .create_for_name("csv")
            .expect("CSV plugin not found in registry");

        let config_json = r#"{
            "account": "Assets:Test",
            "commodity": "AUD",
            "source_dir": "import",
            "source_glob": "*.csv",
            "date_column": "Date",
            "date_format": "%Y-%m-%d",
            "amount_columns": {"style": "single", "column": "Amount"},
            "description_column": "Description"
        }"#;
        let value: serde_json::Value =
            serde_json::from_str(config_json).expect("hardcoded JSON is valid");
        let config = ImportConfig::from_value(value);

        importer.validate(&config).expect("validate from a runtime");
        let txns = transactions(importer.import(&config).expect("import from a runtime"));
        assert_eq!(txns.len(), 1);

        drop(fs::remove_dir_all(&root));
    }
}
