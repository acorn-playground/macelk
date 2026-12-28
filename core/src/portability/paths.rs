//! File path manipulation, by NSString's rules (for the paths the core handles).

fn trimming_trailing_slashes(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() && !path.is_empty() { "/" } else { trimmed }
}

/// "/a/b.ssd" -> "b.ssd".
pub fn last_component(path: &str) -> &str {
    match trimming_trailing_slashes(path) {
        "/" => "/",
        trimmed => trimmed.rsplit('/').next().unwrap_or(""),
    }
}

/// "b.ssd" -> "ssd"; "" without one.
pub fn file_extension(path: &str) -> &str {
    match last_component(path).rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => extension,
        _ => "",
    }
}

/// "/a/b.ssd" -> "/a/b".
pub fn deleting_extension(path: &str) -> &str {
    let trimmed = trimming_trailing_slashes(path);
    match file_extension(trimmed) {
        "" => trimmed,
        extension => &trimmed[..trimmed.len() - extension.len() - 1],
    }
}
