//! A bearer token that no output prints.

use core::fmt;

/// What a [`Token`] prints and serialises as.
const REDACTED: &str = "[redacted]";

/// The secret of `Authorization: Bearer <token>`.
///
/// `Debug`, `Display` and `Serialize` give `[redacted]`. Only
/// [`expose`](Self::expose) returns the secret. There is no `PartialEq`,
/// because `==` on text takes longer the more of the secret matches.
#[derive(Clone)]
pub struct Token(String);

/// Why a value cannot be a [`Token`]. The value itself is never quoted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum TokenError {
    /// The value is empty.
    #[error("must not be empty")]
    Empty,
    /// An HTTP header could not carry the value unchanged.
    #[error("must be printable ASCII without spaces")]
    NotPrintable,
}

impl Token {
    /// Wraps a secret.
    ///
    /// # Arguments
    ///
    /// * `secret` - The token as configured.
    ///
    /// # Errors
    ///
    /// Returns [`TokenError`] when `secret` is empty, or holds a space, a
    /// control character or anything outside ASCII.
    #[inline]
    pub fn new(secret: impl Into<String>) -> Result<Self, TokenError> {
        let raw = secret.into();
        if raw.is_empty() {
            return Err(TokenError::Empty);
        }
        if !raw.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(TokenError::NotPrintable);
        }
        Ok(Self(raw))
    }

    /// Returns the secret, to send it or to compare it in constant time.
    #[inline]
    #[must_use = "returns the secret itself"]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Token {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

impl fmt::Display for Token {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

impl serde::Serialize for Token {
    #[inline]
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(REDACTED)
    }
}
