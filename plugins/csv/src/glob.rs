//! Picks a profile's statement files out of its directory.

use std::path::PathBuf;

use bc_sdk::ImportError;
use bc_sdk::glob::matches;

/// Returns the paths in `dir` whose file name matches `pattern`, sorted
/// lexicographically for deterministic transaction order.
///
/// `dir` is interpreted in the plugin's filesystem namespace (relative to the
/// host-preopened documents root). Non-recursive.
///
/// # Errors
///
/// Returns [`ImportError`] if `dir` cannot be read.
pub fn matching_files(dir: &str, pattern: &str) -> Result<Vec<PathBuf>, ImportError> {
    let entries = std::fs::read_dir(dir).map_err(|e| ImportError::BadValue {
        field: "source_dir".to_owned(),
        detail: format!("cannot read directory {dir:?}: {e}"),
    })?;

    let mut matched: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| ImportError::Parse(format!("directory entry error: {e}")))?;
        // Skip entries that are not regular files (e.g. subdirectories); on a
        // file-type read error, skip the entry rather than fail the whole scan.
        if !entry.file_type().is_ok_and(|ft| ft.is_file()) {
            continue;
        }
        // Filenames that are not valid UTF-8 are skipped (`to_str` yields `None`).
        if entry
            .file_name()
            .to_str()
            .is_some_and(|name| matches(pattern, name))
        {
            matched.push(entry.path());
        }
    }
    matched.sort();
    Ok(matched)
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use std::io::Write as _;

    use pretty_assertions::assert_eq;

    #[test]
    fn matching_files_filters_and_sorts() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path();
        for name in ["2025-02.csv", "2025-01.csv", "notes.txt"] {
            let mut f = std::fs::File::create(dir.join(name)).expect("create");
            f.write_all(b"x").expect("write");
        }
        std::fs::create_dir_all(dir.join("archive.csv")).expect("mkdir subdir");

        let got = super::matching_files(dir.to_str().expect("utf8"), "*.csv").expect("glob");
        let names: Vec<String> = got
            .iter()
            .map(|p| p.file_name().expect("name").to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            vec!["2025-01.csv".to_owned(), "2025-02.csv".to_owned()]
        );
    }

    #[test]
    fn matching_files_errors_on_missing_dir() {
        assert!(super::matching_files("/no/such/bc/dir", "*.csv").is_err());
    }
}
