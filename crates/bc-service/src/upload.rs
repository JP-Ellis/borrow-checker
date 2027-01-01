//! Stores an uploaded statement in the directory its import profile reads.
//!
//! The client chooses the file name, so everything here runs against an open
//! directory handle that cannot reach outside the documents root. A `..`, an
//! absolute path or a symlink that leads out is refused when it is followed,
//! and swapping a directory afterwards does not move the write. Plugins read
//! their files under the same rules.

mod preview;
mod statements;

use core::sync::atomic::AtomicU64;
use core::sync::atomic::Ordering;
use std::io;
use std::io::Read as _;
use std::io::Write as _;
use std::path::Component;
use std::path::Path;

use bc_api::BcError;
use bc_api::Reply;
use bc_api::StoredUpload;
use bc_core::ImportError;
use bc_core::SourceName;
use bc_core::StatementLocation;
use cap_std::ambient_authority;
use cap_std::fs::Dir;
use cap_std::fs::OpenOptions;
use unicode_normalization::UnicodeNormalization as _;

use crate::AppState;

/// Start of the name of the directory that holds an unfinished upload.
///
/// An importer reads files, never the directories beside them, so no pattern
/// picks up what is inside.
const STAGING_PREFIX: &str = ".bc-upload-";

/// The unfinished file inside a staging directory.
const PARTIAL: &str = "partial";

/// Longest file name accepted, in bytes: the limit of common filesystems.
const MAX_NAME_BYTES: usize = 255;

/// Numbers this process's staging directories.
static NEXT_STAGING: AtomicU64 = AtomicU64::new(0);

impl AppState {
    /// Stores a statement where `profile` reads its files from.
    ///
    /// The name appears only once the whole file is on disk, and an existing
    /// file is never replaced. The profile's directory is created if it is
    /// missing.
    ///
    /// # Arguments
    ///
    /// * `profile` - The import profile's name.
    /// * `file_name` - The name to store the statement under.
    /// * `bytes` - The statement.
    ///
    /// # Returns
    ///
    /// The name, and whether the same file was already there.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::NotFound`] if no profile has that name.
    ///
    /// Returns [`BcError::Validation`] if the documents root is not set, the
    /// name is not a plain file name or is one the profile does not read, the
    /// profile's importer is not loaded or names no location, or that
    /// directory neither opens nor can be created inside the documents root.
    ///
    /// Returns [`BcError::Conflict`] if the name is taken by other content, or
    /// by a name that differs only in case or Unicode form.
    ///
    /// Returns [`BcError::Internal`] if the file cannot be written.
    pub async fn store_upload<B>(
        &self,
        profile: &str,
        file_name: &str,
        bytes: B,
    ) -> Result<Reply<StoredUpload>, BcError>
    where
        B: AsRef<[u8]> + Send + 'static,
    {
        let root = self.documents_root.clone().ok_or_else(no_root)?;
        check_name(file_name)?;
        let stored = self.profiles.find_by_name(profile).await?;
        let importer = self
            .importers
            .create_for_name(&stored.importer)
            .ok_or_else(|| not_loaded(profile, &stored.importer))?;

        let name = file_name.to_owned();
        let owner = profile.to_owned();
        // The importer is a WASM plugin that runs synchronously, and so is the
        // file work.
        let (already_present, len) = tokio::task::spawn_blocking(move || {
            let location = importer
                .source_location(&stored.config)
                .map_err(|e| no_location(&owner, &e))?;
            let content = bytes.as_ref();
            store(&root, &location, &name, content).map(|present| (present, content.len()))
        })
        .await
        .map_err(|e| BcError::Internal(format!("the upload did not finish: {e}")))??;

        tracing::info!(profile, file_name, len, already_present, "statement upload");
        Ok(Reply::new(StoredUpload::new(file_name, already_present)))
    }
}

/// The error when `import.documents-root` is unset.
fn no_root() -> BcError {
    BcError::Validation("import.documents-root is not set, so no import reads files".into())
}

/// The error when no importer called `importer` is loaded for `profile`.
fn not_loaded(profile: &str, importer: &str) -> BcError {
    BcError::Validation(format!(
        "profile '{profile}' needs the importer '{importer}', which is not loaded"
    ))
}

/// The error when the config of `profile` names no location.
fn no_location(profile: &str, error: &ImportError) -> BcError {
    BcError::Validation(format!(
        "profile '{profile}' does not say where its files are: {error}"
    ))
}

/// Refuses a name that is not one plain file name on every platform.
///
/// # Errors
///
/// Returns [`BcError::Validation`] saying what is wrong with it.
fn check_name(name: &str) -> Result<(), BcError> {
    let problem = if name.is_empty() {
        "it is empty"
    } else if name.starts_with('.') {
        "it starts with a dot"
    } else if name.contains(['/', '\\']) || (cfg!(windows) && name.contains(':')) {
        "it holds a path separator"
    } else if name.contains(char::is_control) {
        "it holds a control character"
    } else if name.len() > MAX_NAME_BYTES {
        "it is longer than 255 bytes"
    } else {
        return Ok(());
    };
    Err(BcError::Validation(format!(
        "cannot store a file as {name:?}: {problem}"
    )))
}

/// Stores `bytes` as `name` in the directory at `location`.
///
/// # Returns
///
/// `true` if the same file was already there, or `false` if this call wrote it.
///
/// # Errors
///
/// As [`AppState::store_upload`], for the location, the name and the write.
fn store(
    root: &Path,
    location: &StatementLocation,
    name: &str,
    bytes: &[u8],
) -> Result<bool, BcError> {
    check_read(location, name)?;
    let dir = open_directory(root, &location.directory)?;
    if is_present(&dir, name, bytes)? {
        return Ok(true);
    }

    let failed = |e: io::Error| BcError::Internal(format!("cannot store '{name}': {e}"));
    let staging = Staging::create(&dir).map_err(failed)?;
    // Declared after `staging`, so it closes before the directory is removed.
    let inner = dir.open_dir(&staging.name).map_err(failed)?;
    write_whole(&inner, bytes).map_err(failed)?;
    // A hard link, unlike a rename, fails if the name exists by now.
    match inner.hard_link(PARTIAL, &dir, name) {
        Ok(()) => {
            sync_directory(&dir).map_err(failed)?;
            Ok(false)
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            if is_present(&dir, name, bytes)? {
                Ok(true)
            } else {
                Err(BcError::Conflict(format!(
                    "'{name}' changed during the upload; try again"
                )))
            }
        }
        Err(e) => Err(failed(e)),
    }
}

/// Refuses a name that a profile reading `location` would skip.
///
/// # Errors
///
/// Returns [`BcError::Validation`] naming what the profile reads.
fn check_read(location: &StatementLocation, name: &str) -> Result<(), BcError> {
    let (accepted, reads) = match &location.accepts {
        SourceName::Exact(only) => (only == name, format!("only '{only}'")),
        SourceName::Glob(pattern) => (
            bc_sdk::glob::matches(pattern, name),
            format!("only names that match '{pattern}'"),
        ),
        other => (false, format!("{other:?}")),
    };
    if accepted {
        Ok(())
    } else {
        Err(BcError::Validation(format!(
            "the profile would not import '{name}': it reads {reads}"
        )))
    }
}

/// Opens a profile's directory without leaving the documents root, and creates
/// it if it is missing.
///
/// # Errors
///
/// Returns [`BcError::Validation`] if the root does not open, `directory` does
/// not open and cannot be created, or `directory` leads outside `root`.
fn open_directory(root: &Path, directory: &str) -> Result<Dir, BcError> {
    if let Some(found) = find_directory(root, directory)? {
        return Ok(found);
    }
    create_directory(&open_root(root)?, directory).map_err(|cause| {
        BcError::Validation(format!(
            "cannot create the profile's directory '{directory}' in the documents root: {cause}"
        ))
    })
}

/// Opens a profile's directory without leaving the documents root, and creates
/// nothing.
///
/// # Returns
///
/// The directory, or `None` if it is missing and an upload would create it.
///
/// # Errors
///
/// Returns [`BcError::Validation`] if the root does not open, `directory` does
/// not open for another reason, or it leads outside `root`.
fn find_directory(root: &Path, directory: &str) -> Result<Option<Dir>, BcError> {
    match open_root(root)?.open_dir(directory) {
        Ok(found) => Ok(Some(found)),
        // Creating a path that climbs could leave part of it behind before the
        // climb is refused.
        Err(e) if e.kind() == io::ErrorKind::NotFound && !climbs(directory) => Ok(None),
        Err(e) => Err(BcError::Validation(format!(
            "cannot open the profile's directory '{directory}' in the documents root: {e}"
        ))),
    }
}

/// Opens the documents root.
///
/// # Errors
///
/// Returns [`BcError::Validation`] if it does not open.
fn open_root(root: &Path) -> Result<Dir, BcError> {
    Dir::open_ambient_dir(root, ambient_authority())
        .map_err(|e| BcError::Validation(format!("cannot open the documents root: {e}")))
}

/// Whether `directory` has a `..` in it.
fn climbs(directory: &str) -> bool {
    Path::new(directory)
        .components()
        .any(|part| part == Component::ParentDir)
}

/// Creates `directory` and its missing parents in `documents`, and flushes
/// their names to disk.
fn create_directory(documents: &Dir, directory: &str) -> io::Result<Dir> {
    documents.create_dir_all(directory)?;
    let created = documents.open_dir(directory)?;
    for parent in Path::new(directory).ancestors().skip(1) {
        if parent.as_os_str().is_empty() {
            sync_directory(documents)?;
        } else {
            sync_directory(&documents.open_dir(parent)?)?;
        }
    }
    tracing::info!(directory, "created a profile's directory");
    Ok(created)
}

/// Whether `name` is in `dir` already with the content `bytes`.
///
/// # Errors
///
/// Returns [`BcError::Conflict`] if the name is taken by anything else: other
/// content, something that is not a regular file, or a file whose name differs
/// only in case or Unicode form. Such a twin is the same file on some
/// filesystems, and on the others its rows would import twice.
///
/// Returns [`BcError::Internal`] if the directory or file cannot be read.
fn is_present(dir: &Dir, name: &str, bytes: &[u8]) -> Result<bool, BcError> {
    let failed = |e: io::Error| BcError::Internal(format!("cannot check for '{name}': {e}"));
    let mut twin = None;
    for entry in dir.entries().map_err(failed)? {
        let Ok(found) = entry.map_err(failed)?.file_name().into_string() else {
            continue;
        };
        if found == name {
            return if has_content(dir, name, bytes).map_err(failed)? {
                Ok(true)
            } else {
                Err(BcError::Conflict(format!(
                    "a different file named '{name}' is already there"
                )))
            };
        }
        if folded(&found) == folded(name) {
            twin = Some(found);
        }
    }
    twin.map_or(Ok(false), |found| {
        Err(BcError::Conflict(format!(
            "'{found}' is already there, and '{name}' differs from it only in case or Unicode form"
        )))
    })
}

/// Reduces a name to a form that ignores case and Unicode composition.
fn folded(name: &str) -> String {
    name.nfd().flat_map(char::to_lowercase).nfd().collect()
}

/// Whether `name` is a regular file that holds exactly `bytes`.
fn has_content(dir: &Dir, name: &str, bytes: &[u8]) -> io::Result<bool> {
    let metadata = dir.symlink_metadata(name)?;
    if !metadata.is_file() || u64::try_from(bytes.len()).ok() != Some(metadata.len()) {
        return Ok(false);
    }
    let mut stored = Vec::with_capacity(bytes.len());
    dir.open(name)?
        .take(metadata.len())
        .read_to_end(&mut stored)?;
    Ok(stored == bytes)
}

/// Writes the unfinished file in full, and flushes it to disk.
fn write_whole(staging: &Dir, bytes: &[u8]) -> io::Result<()> {
    let mut file = staging.open_with(PARTIAL, OpenOptions::new().write(true).create_new(true))?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Flushes a new name in `dir` to disk.
#[cfg(unix)]
fn sync_directory(dir: &Dir) -> io::Result<()> {
    dir.open(".")?.sync_all()
}

/// Does nothing: Windows opens no directory as a file.
#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the Unix version of this function can fail"
)]
fn sync_directory(_dir: &Dir) -> io::Result<()> {
    Ok(())
}

/// A directory for one unfinished upload, removed on drop.
///
/// It lies beside the final name, so both are on one filesystem.
struct Staging<'dir> {
    /// The directory that holds it.
    parent: &'dir Dir,
    /// Its name in `parent`.
    name: String,
}

impl<'dir> Staging<'dir> {
    /// Creates a staging directory in `parent`, past any that a killed process
    /// left behind.
    fn create(parent: &'dir Dir) -> io::Result<Self> {
        loop {
            let number = NEXT_STAGING.fetch_add(1, Ordering::Relaxed);
            let name = format!("{STAGING_PREFIX}{}-{number}", std::process::id());
            match parent.create_dir(&name) {
                Ok(()) => return Ok(Self { parent, name }),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
    }
}

impl Drop for Staging<'_> {
    fn drop(&mut self) {
        if let Err(error) = self.parent.remove_dir_all(&self.name) {
            tracing::warn!(%error, name = self.name, "cannot remove an unfinished upload");
        }
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use tempfile::TempDir;

    use super::*;

    /// An invented statement.
    const JUNE: &[u8] = b"Date,Amount\n2026-06-01,-42.00\n";

    /// A documents root holding an empty `Bank`, beside a directory that is
    /// not in it.
    struct Documents {
        /// Holds both; removed on drop.
        dir: TempDir,
    }

    impl Documents {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("tempdir");
            std::fs::create_dir_all(dir.path().join("docs/Bank")).expect("mkdir");
            std::fs::create_dir_all(dir.path().join("outside")).expect("mkdir");
            Self { dir }
        }

        fn root(&self) -> PathBuf {
            self.dir.path().join("docs")
        }

        /// Every file and directory below both, sorted.
        fn tree(&self) -> Vec<String> {
            let mut found = Vec::new();
            let mut pending = vec![self.dir.path().to_path_buf()];
            while let Some(next) = pending.pop() {
                for entry in std::fs::read_dir(next).expect("read dir") {
                    let found_entry = entry.expect("entry");
                    let path = found_entry.path();
                    if found_entry.file_type().expect("type").is_dir() {
                        pending.push(path.clone());
                    }
                    let below = path.strip_prefix(self.dir.path()).expect("below");
                    found.push(below.to_string_lossy().replace('\\', "/"));
                }
            }
            found.sort();
            found
        }

        /// Stores `bytes` as `name` for a profile that reads `*.csv` in
        /// `directory`.
        fn store(&self, directory: &str, name: &str, bytes: &[u8]) -> Result<bool, BcError> {
            let location = StatementLocation::new(directory, SourceName::Glob("*.csv".to_owned()));
            check_name(name)?;
            store(&self.root(), &location, name, bytes)
        }
    }

    #[rstest]
    #[case::empty("")]
    #[case::here(".")]
    #[case::parent("..")]
    #[case::traversal("../june.csv")]
    #[case::absolute("/june.csv")]
    #[case::windows_traversal("..\\june.csv")]
    #[case::windows_drive("C:\\june.csv")]
    #[case::hidden(".june.csv")]
    #[case::nul("june\0.csv")]
    #[case::newline("june\n.csv")]
    #[case::glob_miss("june.pdf")]
    #[case::other_case("june.CSV")]
    fn a_name_the_profile_would_not_read_is_refused(#[case] name: &str) {
        let documents = Documents::new();
        let before = documents.tree();

        let refused = documents.store("Savings", name, JUNE);

        assert!(
            matches!(refused, Err(BcError::Validation(_))),
            "{refused:?}"
        );
        assert_eq!(documents.tree(), before);
    }

    #[test]
    fn a_missing_directory_is_created_inside_the_root() {
        let documents = Documents::new();

        assert_eq!(
            documents.store("Bank/Trust/Savings", "june.csv", JUNE),
            Ok(false)
        );

        assert_eq!(
            documents.tree(),
            [
                "docs",
                "docs/Bank",
                "docs/Bank/Trust",
                "docs/Bank/Trust/Savings",
                "docs/Bank/Trust/Savings/june.csv",
                "outside"
            ]
        );
    }

    #[test]
    fn a_name_too_long_for_the_filesystem_is_refused() {
        let refused = Documents::new().store("Bank", &format!("{}.csv", "j".repeat(252)), JUNE);
        assert!(
            matches!(refused, Err(BcError::Validation(_))),
            "{refused:?}"
        );
    }

    #[rstest]
    #[case::match_("june.csv", true)]
    #[case::miss("july.csv", false)]
    fn a_profile_with_one_file_accepts_only_its_name(#[case] name: &str, #[case] accepted: bool) {
        let documents = Documents::new();
        let location = StatementLocation::new("Bank", SourceName::Exact("june.csv".to_owned()));
        let result = store(&documents.root(), &location, name, JUNE);
        assert_eq!(result.is_ok(), accepted, "{result:?}");
    }

    #[rstest]
    #[case::climbing("../outside")]
    #[case::climbing_midway("Bank/../../outside")]
    #[case::climbing_to_missing("../elsewhere")]
    #[case::climbing_from_missing("Savings/../../elsewhere")]
    #[case::empty("")]
    #[case::absolute("ROOT/docs/Bank")]
    #[case::absolute_outside("ROOT/outside")]
    #[cfg_attr(unix, case::symlink_out("link-out"))]
    #[cfg_attr(unix, case::symlink_out_to_missing("link-out/elsewhere"))]
    #[cfg_attr(unix, case::symlink_out_midway("link-up/outside"))]
    fn a_directory_not_inside_the_root_is_refused(#[case] directory: &str) {
        let documents = Documents::new();
        #[cfg(unix)]
        {
            symlink("../outside", documents.root().join("link-out")).expect("symlink");
            symlink("..", documents.root().join("link-up")).expect("symlink");
        }
        let before = documents.tree();
        let base = documents.dir.path().to_string_lossy().into_owned();

        let refused = documents.store(&directory.replace("ROOT", &base), "june.csv", JUNE);

        assert!(
            matches!(refused, Err(BcError::Validation(_))),
            "{refused:?}"
        );
        assert_eq!(documents.tree(), before);
    }

    #[test]
    fn a_repeat_succeeds_and_other_content_never_replaces_a_file() {
        let documents = Documents::new();
        // What a killed server leaves behind.
        let leftover = format!("docs/Bank/{STAGING_PREFIX}{}-0", std::process::id());
        std::fs::create_dir_all(documents.dir.path().join(&leftover)).expect("mkdir");

        assert_eq!(documents.store("Bank", "june.csv", JUNE), Ok(false));
        assert_eq!(documents.store("Bank", "june.csv", JUNE), Ok(true));
        // The same length, so only the bytes tell them apart.
        let changed = JUNE.to_ascii_lowercase();
        let refused = documents.store("Bank", "june.csv", &changed);

        assert!(matches!(refused, Err(BcError::Conflict(_))), "{refused:?}");
        assert_eq!(
            std::fs::read(documents.root().join("Bank/june.csv")).expect("read"),
            JUNE
        );
        assert_eq!(
            documents.tree(),
            [
                "docs",
                "docs/Bank",
                &leftover,
                "docs/Bank/june.csv",
                "outside"
            ]
        );
    }

    #[rstest]
    #[case::case("June.csv", "june.csv")]
    #[case::composed("jun\u{e9}.csv", "june\u{301}.csv")]
    fn a_twin_name_is_a_conflict(#[case] stored: &str, #[case] uploaded: &str) {
        let documents = Documents::new();
        documents.store("Bank", stored, JUNE).expect("stored");
        let refused = documents.store("Bank", uploaded, JUNE);
        assert!(matches!(refused, Err(BcError::Conflict(_))), "{refused:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_at_the_name_is_a_conflict_and_is_not_followed() {
        let documents = Documents::new();
        let target = documents.dir.path().join("outside/target.csv");
        symlink(&target, documents.root().join("Bank/june.csv")).expect("symlink");

        let refused = documents.store("Bank", "june.csv", JUNE);

        assert!(matches!(refused, Err(BcError::Conflict(_))), "{refused:?}");
        assert!(!target.exists());
    }

    #[test]
    fn of_two_racing_uploads_one_wins_whole() {
        let documents = Documents::new();
        let contents = [vec![b'a'; 100_000], vec![b'b'; 100_000]];

        let results = std::thread::scope(|scope| {
            contents
                .each_ref()
                .map(|bytes| scope.spawn(|| documents.store("Bank", "june.csv", bytes)))
                .map(|upload| upload.join().expect("no panic"))
        });

        let winner = match &results {
            [Ok(false), Err(BcError::Conflict(_))] => &contents[0],
            [Err(BcError::Conflict(_)), Ok(false)] => &contents[1],
            other => panic!("expected one winner, got {other:?}"),
        };
        let stored = std::fs::read(documents.root().join("Bank/june.csv")).expect("read");
        assert!(stored == *winner);
        assert_eq!(
            documents.tree(),
            ["docs", "docs/Bank", "docs/Bank/june.csv", "outside"]
        );
    }
}
