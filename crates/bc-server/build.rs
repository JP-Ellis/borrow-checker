//! Recompiles a release `bc-server` when the web bundle appears or changes,
//! and refuses to embed one that holds the QA pages.

use std::path::Path;

/// The bundle that `src/assets.rs` embeds.
const BUNDLE: &str = "../../web/build";

/// The nearest directory that exists. Cargo reruns this script on every build
/// while a path it watches is missing.
const PARENT: &str = "../../web";

/// What `mise run //web:build --qa` leaves in a bundle with the `/__test`
/// pages.
const QA_MARKER: &str = ".qa";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    // A debug build embeds nothing.
    if std::env::var("PROFILE").is_ok_and(|profile| profile == "release") {
        let bundle = Path::new(BUNDLE);
        let watched = if bundle.exists() { BUNDLE } else { PARENT };
        println!("cargo::rerun-if-changed={watched}");
        if bundle.join(QA_MARKER).exists() {
            println!(
                "cargo::error=web/build holds the /__test QA pages, which a release must not \
                 embed; run `mise run //web:build` to replace it, or delete it"
            );
        }
    }
}
