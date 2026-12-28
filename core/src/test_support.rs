//! What the unit tests share.

use std::path::PathBuf;

/// The tests' resources, which are the Swift tests' too.
pub fn resources() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../Tests/ElkCoreTests/Resources"))
}

/// Loads a file from the tests' Resources folder.
pub fn resource(path: &str) -> Vec<u8> {
    let path = resources().join(path);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}
