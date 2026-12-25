//! Gives the program the stamp of what it is built from (`host_built_from`), which it tells: `oneiron built-from`.

use host_built_from::Sources;
use std::path::Path;

fn main() {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    let sources = Sources::of(Path::new("../.."), &os).unwrap_or_else(|why| panic!("{why}"));
    // Each file by itself: the time of a folder moves with a test or a note in it. And from here: one build folder
    // serves trees at several places.
    for file in sources.files() {
        println!("cargo::rerun-if-changed=../../{}", file.display());
    }
    println!("cargo::rustc-env=ONEIRON_BUILT_FROM={}", sources.stamp());
}
