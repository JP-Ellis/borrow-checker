//! Random secrets and IDs, and the hash a secret is stored as.

use bc_config::Token;
use sha2::Digest as _;
use sha2::Sha256;

/// Returns `N` random bytes from the operating system.
#[expect(
    clippy::expect_used,
    reason = "without a random source no secret can be made safely"
)]
fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0_u8; N];
    getrandom::fill(&mut bytes).expect("the operating system provides random bytes");
    bytes
}

/// Makes a secret of 256 random bits.
///
/// # Arguments
///
/// * `prefix` - What the secret starts with, in printable ASCII.
///
/// # Returns
///
/// `prefix` followed by 64 lowercase hex characters.
#[expect(
    clippy::expect_used,
    reason = "a printable prefix and hex digits always make a token"
)]
pub(crate) fn generate(prefix: &str) -> Token {
    let hex = random::<32>().map(|byte| format!("{byte:02x}")).concat();
    Token::new(format!("{prefix}{hex}")).expect("a printable ASCII secret")
}

/// Hashes a secret for storage and lookup.
///
/// # Arguments
///
/// * `secret` - The whole secret, prefix included.
///
/// # Returns
///
/// Its SHA-256.
pub(crate) fn hash(secret: &str) -> [u8; 32] {
    Sha256::digest(secret.as_bytes()).into()
}

/// Makes a token ID, which is not a secret.
///
/// # Returns
///
/// Ten random characters of `a-z2-7`.
pub(crate) fn id() -> String {
    const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    random::<10>()
        .iter()
        .filter_map(|byte| ALPHABET.get(usize::from(byte & 31)))
        .copied()
        .map(char::from)
        .collect()
}
