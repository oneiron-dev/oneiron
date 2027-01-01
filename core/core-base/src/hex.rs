// COPIED FROM crates/oneiron-hex/src/lib.rs @ fc850abbb26
//! Hex text for bytes: encode, decode and check in one place.
//!
//! One policy: lowercase is the canonical form. Every encoder writes
//! lowercase, and the plain decoders and checks accept only lowercase.
//! Accepting `A-F` is a named, explicit choice: the `*_any_case` functions
//! are for text that an outside format lets be either case (MIME, CSS
//! colours, typed CLI input, a foreign webhook).
//!
//! No function trims, strips a `0x` prefix or caps a length; a caller that
//! needs one keeps it at its own door.

const LOWER_DIGITS: &[u8; 16] = b"0123456789abcdef";

/// Lowercase hex of `bytes`: two digits per byte.
pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    encode_into(bytes, &mut out);
    out
}

/// Appends the lowercase hex of `bytes` to `out`.
pub fn encode_into(bytes: &[u8], out: &mut String) {
    out.reserve(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(LOWER_DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(LOWER_DIGITS[usize::from(byte & 0x0f)]));
    }
}

/// `N` bytes from exactly `2 * N` lowercase hex digits; anything else is `None`.
pub fn decode<const N: usize>(text: &str) -> Option<[u8; N]> {
    decode_array_with(text, nibble)
}

/// Bytes from an even count of lowercase hex digits (`""` gives an empty Vec);
/// anything else is `None`.
pub fn decode_vec(text: &str) -> Option<Vec<u8>> {
    decode_vec_with(text, nibble)
}

/// [`decode`] that also accepts `A-F`, for text an outside format lets be
/// either case.
pub fn decode_any_case<const N: usize>(text: &str) -> Option<[u8; N]> {
    decode_array_with(text, nibble_any_case)
}

/// [`decode_vec`] that also accepts `A-F`, for text an outside format lets be
/// either case.
pub fn decode_vec_any_case(text: &str) -> Option<Vec<u8>> {
    decode_vec_with(text, nibble_any_case)
}

/// Whether `text` is lowercase hex: exactly `len` digits when `Some(len)`,
/// else one or more digits of any count (an abbreviated git id may be odd).
/// `""` passes only as `Some(0)`.
pub fn is_lower_hex(text: &str, len: Option<usize>) -> bool {
    is_hex_with(text, len, nibble)
}

/// The value of one lowercase hex digit (`0-9`, `a-f`); anything else is `None`.
pub fn nibble(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        _ => None,
    }
}

/// The value of one hex digit of either case (`0-9`, `a-f`, `A-F`); anything
/// else is `None`.
pub fn nibble_any_case(digit: u8) -> Option<u8> {
    match digit {
        b'A'..=b'F' => Some(digit - b'A' + 10),
        _ => nibble(digit),
    }
}

fn decode_array_with<const N: usize>(
    text: &str,
    digit_value: fn(u8) -> Option<u8>,
) -> Option<[u8; N]> {
    let (pairs, rest) = text.as_bytes().as_chunks::<2>();
    if pairs.len() != N || !rest.is_empty() {
        return None;
    }
    let mut out = [0u8; N];
    for (slot, &[high, low]) in out.iter_mut().zip(pairs) {
        *slot = (digit_value(high)? << 4) | digit_value(low)?;
    }
    Some(out)
}

fn decode_vec_with(text: &str, digit_value: fn(u8) -> Option<u8>) -> Option<Vec<u8>> {
    let (pairs, rest) = text.as_bytes().as_chunks::<2>();
    if !rest.is_empty() {
        return None;
    }
    pairs
        .iter()
        .map(|&[high, low]| Some((digit_value(high)? << 4) | digit_value(low)?))
        .collect()
}

fn is_hex_with(text: &str, len: Option<usize>, digit_value: fn(u8) -> Option<u8>) -> bool {
    let length_matches = match len {
        Some(len) => text.len() == len,
        None => !text.is_empty(),
    };
    length_matches && text.bytes().all(|digit| digit_value(digit).is_some())
}

#[cfg(test)]
mod tests {
    use crate::hex::*;

    #[test]
    fn hex_pairs_follow_the_lowercase_wire_alphabet() {
        for byte in u8::MIN..=u8::MAX {
            let digit = char::from(byte);
            let value = digit.to_digit(16).map(|v| v as u8);
            assert_eq!(nibble_any_case(byte), value);
            assert_eq!(nibble(byte), value.filter(|_| !digit.is_ascii_uppercase()));
            assert_eq!(encode(&[byte]), format!("{byte:02x}"));
            assert_eq!(decode::<1>(&format!("{byte:02x}")), Some([byte]));
        }
    }

    #[test]
    fn only_explicitly_permissive_decoders_take_mixed_case() {
        for text in ["AbC0", "abc0", "ABC0"] {
            assert_eq!(decode_any_case::<2>(text), Some([0xab, 0xc0]));
            assert_eq!(decode_vec_any_case(text), Some(vec![0xab, 0xc0]));
            assert_eq!(decode::<2>(text).is_some(), text == "abc0");
            assert_eq!(decode_vec(text).is_some(), text == "abc0");
        }
        for text in ["a", "abc", "A", "g0", "G0", "0x", " a", "+a", "00zz", "é", "00é"] {
            assert_eq!(decode::<1>(text), None);
            assert_eq!(decode_any_case::<1>(text), None);
            assert_eq!(decode_vec(text), None);
            assert_eq!(decode_vec_any_case(text), None);
        }
    }

    #[test]
    fn lengths_count_digits_for_abbreviations_and_pairs_for_bytes() {
        fn check<const N: usize>(bytes: [u8; N]) {
            let text = encode(&bytes);
            assert_eq!(decode::<N>(&text), Some(bytes));
            assert_eq!(decode_vec(&text), Some(bytes.to_vec()));
            assert_eq!(decode_any_case::<N>(&text.to_uppercase()), Some(bytes));
            assert_eq!(decode::<1>(&text), None);
        }
        check([]);
        check([0xab; 16]);
        check([0xfe; 32]);
        assert_eq!(decode::<2>("ab"), None);
        for text in ["", "a", "abc", "00ff", "0123456789abcdef", "ab ", "abC", "00fg", "é"] {
            let valid = text.bytes().all(|b| b"0123456789abcdef".contains(&b));
            assert_eq!(is_lower_hex(text, None), valid && !text.is_empty());
            for len in 0..=text.len() + 2 {
                assert_eq!(is_lower_hex(text, Some(len)), valid && text.len() == len);
            }
        }
    }
}
