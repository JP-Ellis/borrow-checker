//! Writes the TypeScript side of the contract: `web/`'s types and client, and
//! the samples that `e2e/contract` type-checks against them.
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

/// Repository root, from this crate's directory.
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// The types and client.
const CONTRACT: &str = "web/src/lib/api/generated/contract.ts";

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

    let mut code = ExitCode::SUCCESS;
    for (path, text) in [(CONTRACT, render::contract()), (SAMPLES, samples::render())] {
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
