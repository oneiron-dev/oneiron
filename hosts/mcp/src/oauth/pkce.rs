//! PKCE `S256` validation and constant-time verification (RFC 7636).
//! Only `S256` is admitted; `plain` and non-RFC-7636 verifiers or challenges are refused.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::digest::{SHA256, digest};

/// Minimum RFC 7636 §4.1 `code_verifier` length.
pub const MIN_CODE_VERIFIER_LEN: usize = 43;
/// Maximum RFC 7636 §4.1 `code_verifier` length.
pub const MAX_CODE_VERIFIER_LEN: usize = 128;
/// Exact canonical base64url-no-pad length of a 32-byte SHA-256 `code_challenge`.
pub const S256_CODE_CHALLENGE_LEN: usize = 43;

/// Returns whether `verifier` conforms strictly to RFC 7636 §4.1:
/// `[A-Za-z0-9._~-]{43,128}`.
pub fn validate_code_verifier(verifier: &str) -> bool {
    let bytes = verifier.as_bytes();
    (MIN_CODE_VERIFIER_LEN..=MAX_CODE_VERIFIER_LEN).contains(&bytes.len())
        && bytes
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
}

/// Returns whether `challenge` is a canonical 43-character unpadded base64url encoding of 32 bytes.
pub fn validate_code_challenge(challenge: &str) -> bool {
    let bytes = challenge.as_bytes();
    if bytes.len() != S256_CODE_CHALLENGE_LEN
        || !bytes
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return false;
    }
    match URL_SAFE_NO_PAD.decode(bytes) {
        Ok(decoded) if decoded.len() == 32 => URL_SAFE_NO_PAD.encode(&decoded) == challenge,
        _ => false,
    }
}

/// Computes `BASE64URL_NO_PAD(SHA256(ASCII(verifier)))` per RFC 7636 §4.6.
pub fn pkce_s256_challenge(verifier: &str) -> String {
    let hashed = digest(&SHA256, verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(hashed.as_ref())
}

/// Verifies `verifier` against `expected_challenge` using `S256` and constant-time equality.
pub fn verify_pkce_s256(verifier: &str, expected_challenge: &str) -> bool {
    if !validate_code_verifier(verifier) || !validate_code_challenge(expected_challenge) {
        return false;
    }
    let computed = pkce_s256_challenge(verifier);
    ct_eq_bytes(computed.as_bytes(), expected_challenge.as_bytes())
}

fn ct_eq_bytes(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    std::hint::black_box(diff) == 0
}
