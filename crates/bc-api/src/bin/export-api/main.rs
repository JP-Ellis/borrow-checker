//! Writes the TypeScript side of the contract: `web/`'s types and client, their
//! hash for `bc_api::contract_hash`, and the samples that `e2e/contract`
//! type-checks against them.
//!
//! `mise run gen:api` runs it. With `--check` it writes nothing and fails when a
//! file differs from what it would write.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

mod render;
mod samples;

use std::fs;
use std::io;
use std::path::Path;
use std::process::ExitCode;

use sha2::Digest as _;
use sha2::Sha256;

/// Repository root, from this crate's directory.
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// The types and client.
const CONTRACT: &str = "web/src/lib/api/generated/contract.ts";

/// The SHA-256 of [`CONTRACT`].
const HASH: &str = "crates/bc-api/src/contract.sha256";

/// The serialised samples.
const SAMPLES: &str = "e2e/contract/samples.ts";

#[expect(clippy::print_stderr, reason = "command-line output")]
fn main() -> ExitCode {
    let check = match std::env::args().nth(1).as_deref() {
        None => false,
        Some("--check") => true,
        Some(other) => {
            eprintln!("unknown argument `{other}`; the only one is --check");
            return ExitCode::FAILURE;
        }
    };

    let contract = render::contract();
    let hash = sha256_line(&contract);
    let mut code = ExitCode::SUCCESS;
    for (path, text) in [
        (CONTRACT, contract),
        (HASH, hash),
        (SAMPLES, samples::render()),
    ] {
        let file = Path::new(ROOT).join(path);
        if check {
            if fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
                eprintln!("{path} does not match crates/bc-api; run `mise run gen:api`");
                code = ExitCode::FAILURE;
            }
        } else if let Err(error) = write(&file, &text) {
            eprintln!("{path}: {error}");
            code = ExitCode::FAILURE;
        }
    }
    code
}

/// Hashes `text` with SHA-256.
///
/// # Arguments
///
/// * `text` - The text to hash.
///
/// # Returns
///
/// The digest in lowercase hexadecimal, and a newline.
fn sha256_line(text: &str) -> String {
    let hex = Sha256::digest(text)
        .iter()
        .fold(String::new(), |hex, byte| format!("{hex}{byte:02x}"));
    format!("{hex}\n")
}

/// Writes `text` to `file`, creating its directory.
///
/// # Arguments
///
/// * `file` - The path to write.
/// * `text` - The whole content.
///
/// # Errors
///
/// Returns the I/O error if the directory or file cannot be written.
fn write(file: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(file, text)
}
