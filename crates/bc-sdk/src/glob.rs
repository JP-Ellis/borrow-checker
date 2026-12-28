//! File name patterns with a single `*` wildcard.
//!
//! An importer picks its files with [`matches`], and the host checks an
//! uploaded file's name with it, so both agree on what is read.

/// Whether `name` matches `pattern`.
///
/// With no `*`, the match is exact. With one, the text before it must be a
/// prefix and the text after it a suffix of `name`. Any further `*` stands for
/// itself.
///
/// # Arguments
///
/// * `pattern` - The pattern, e.g. `"2025-*.csv"`.
/// * `name` - The file name, without its directory.
#[inline]
#[must_use = "returns whether `name` matches the pattern and changes nothing"]
pub fn matches(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((prefix, suffix)) => {
            name.len() >= prefix.len().saturating_add(suffix.len())
                && name.starts_with(prefix)
                && name.ends_with(suffix)
        }
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::matches;

    #[rstest]
    #[case::suffix("*.csv", "2025-06.csv", true)]
    #[case::prefix_and_suffix("2025-*.csv", "2025-06.csv", true)]
    #[case::anything("*", "anything.txt", true)]
    #[case::exact("exact.csv", "exact.csv", true)]
    #[case::other_suffix("*.csv", "notes.txt", false)]
    #[case::other_prefix("2025-*.csv", "2024-06.csv", false)]
    #[case::other_name("exact.csv", "other.csv", false)]
    #[case::other_case("*.csv", "2025-06.CSV", false)]
    #[case::overlap("xy*yx", "xyx", false)]
    fn the_first_star_stands_for_any_text(
        #[case] pattern: &str,
        #[case] name: &str,
        #[case] expected: bool,
    ) {
        assert_eq!(matches(pattern, name), expected);
    }
}
