//! Recompiles a release `bc-server` when the web bundle appears or changes.

use std::path::Path;

/// The bundle that `src/assets.rs` embeds.
const BUNDLE: &str = "../bc-ui/dist-web";

/// The nearest directory that exists. Cargo reruns this script on every build
/// while a path it watches is missing.
const PARENT: &str = "../bc-ui";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    // A debug build embeds nothing.
    if std::env::var("PROFILE").is_ok_and(|profile| profile == "release") {
        let watched = if Path::new(BUNDLE).exists() {
            BUNDLE
        } else {
            PARENT
        };
        println!("cargo::rerun-if-changed={watched}");
    }
}
