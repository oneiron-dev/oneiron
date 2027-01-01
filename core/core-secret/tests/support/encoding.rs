//! Independent fixtures for the public reply filter and the custody guards.

pub(crate) const STD: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
pub(crate) const URL: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// The test's own layer of decoding, written apart from the release's: JSON string escapes (`\"`,
/// `\\`, `\/`, `\n`, `\r`, `\t`, `\u00XX`), then percent escapes in either case of hex.
pub(crate) fn decoded_apart(bytes: &[u8]) -> Vec<u8> {
    let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16)).map(|d| d as u8);
    let mut json = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let unit = bytes[i..].starts_with(b"\\u00").then(|| {
            let (high, low) = (hex(bytes.get(i + 4))?, hex(bytes.get(i + 5))?);
            Some(high << 4 | low)
        });
        let (byte, read) = match (bytes[i], bytes.get(i + 1), unit.flatten()) {
            (_, _, Some(b)) => (b, 6),
            (b'\\', Some(&c @ (b'"' | b'\\' | b'/')), _) => (c, 2),
            (b'\\', Some(b'n'), _) => (b'\n', 2),
            (b'\\', Some(b'r'), _) => (b'\r', 2),
            (b'\\', Some(b't'), _) => (b'\t', 2),
            (b, _, _) => (b, 1),
        };
        json.push(byte);
        i += read;
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < json.len() {
        let (byte, read) = match (json[i], hex(json.get(i + 1)), hex(json.get(i + 2))) {
            (b'%', Some(high), Some(low)) => (high << 4 | low, 3),
            (b, _, _) => (b, 1),
        };
        out.push(byte);
        i += read;
    }
    out
}

/// The test's own base64.
pub(crate) fn base64(bytes: &[u8], alphabet: &[u8; 64], pad: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (k, &b)| n | u32::from(b) << (16 - 8 * k));
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(alphabet[(n >> (18 - 6 * k) & 63) as usize]);
            } else if pad {
                out.push(b'=');
            }
        }
    }
    out
}
