//! The rule for a file name that a plugin or a user chose.

/// Whether `name`, as a plugin or a user gave it, is one file name on every
/// platform.
///
/// The rule reads the text, so it answers alike everywhere. It refuses a path
/// and every name that Windows gives another meaning: drive letters,
/// backslashes, streams, device names, and names ending in a dot or a space,
/// which Windows trims.
pub(crate) fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name.contains(['/', '\\', ':'])
        && !name.contains(char::is_control)
        && !is_device(name)
}

/// Whether Windows opens a device for `name`, whatever its extension.
fn is_device(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix)
            .is_some_and(|rest| matches!(rest.as_bytes(), [b'1'..=b'9']))
    };
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT")
}
