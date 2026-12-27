//! Text offsets in the two units in use: `bc-query` counts bytes and
//! JavaScript counts UTF-16 code units.

/// The byte offset `units` UTF-16 code units into `text`, as the DOM counts
/// a cursor; the end of `text` when it is shorter.
///
/// # Arguments
///
/// * `text` - The input.
/// * `units` - The DOM's cursor offset.
#[must_use = "returns the byte offset for a UTF-16 cursor position"]
pub fn to_byte(text: &str, units: usize) -> usize {
    let mut seen = 0_usize;
    for (byte, c) in text.char_indices() {
        if seen >= units {
            return byte;
        }
        seen = seen.saturating_add(c.len_utf16());
    }
    text.len()
}

/// The UTF-16 code units before byte `byte` of `text`, as the DOM counts a
/// cursor.
///
/// # Arguments
///
/// * `text` - The input.
/// * `byte` - A byte offset into `text`.
#[must_use = "returns the UTF-16 cursor position for a byte offset"]
pub fn to_utf16(text: &str, byte: usize) -> usize {
    text.char_indices()
        .take_while(|(at, _)| *at < byte)
        .fold(0_usize, |units, (_, c)| units.saturating_add(c.len_utf16()))
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("abc", 2, 2)]
    #[case("café x", 6, 5)]
    #[case("😀x", 4, 2)]
    #[case("😀x", 5, 3)]
    #[case("café account:", 14, 13)]
    fn offsets_convert_between_bytes_and_units(
        #[case] text: &str,
        #[case] byte: usize,
        #[case] units: usize,
    ) {
        assert_eq!(to_utf16(text, byte), units);
        assert_eq!(to_byte(text, units), byte);
    }

    #[test]
    fn a_unit_past_the_end_clamps() {
        assert_eq!(to_byte("ab", 9), 2);
    }
}
