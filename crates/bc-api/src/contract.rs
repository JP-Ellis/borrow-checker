//! The identity of the API contract, which a remote client and its server must
//! share.

/// The request header in which a bearer client sends its [`contract_hash`].
pub const CONTRACT_HASH_HEADER: &str = "x-contract-hash";

/// `contract.sha256`, which `mise run gen:api` writes.
const HASH: &str = include_str!("contract.sha256").trim_ascii();

/// Identifies the API contract this crate was built with.
///
/// `mise run gen:api` computes it over `contract.ts`, the rendered TypeScript,
/// and commits it. A build embeds the digest alone, so every platform reports
/// the same value.
///
/// # Returns
///
/// The SHA-256 of `contract.ts`, as 64 lowercase hexadecimal digits.
#[inline]
#[must_use = "returns the hash and compares nothing"]
pub const fn contract_hash() -> &'static str {
    HASH
}
