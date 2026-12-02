//! The one multipart/form-data writer of this crate (RFC 7578). A voice clone, a transcription, an image edit and a
//! ComfyUI upload are forms: each is written here, and no wire writes one by hand.
//!
//! NEED MW-10 (filed): a multipart writer in the contract. Another pack writes forms of its own too; when the core
//! has the one writer, this module becomes one call of it.

use crate::forms::{Failure, FailureClass, WireResult};
use core_pack_api::base::fingerprint::{Id, Purpose};

/// The purpose of a form's boundary.
pub const BOUNDARY: Purpose = Purpose::new("model_wire.multipart_boundary");

/// One field of a form, in the order it is sent.
#[derive(Clone, Copy, Debug)]
pub enum Field<'a> {
    Text { name: &'a str, value: &'a str },
    File { name: &'a str, file_name: &'a str, media_type: &'a str, bytes: &'a [u8] },
}

/// A written form: the value of its `content-type` header and its body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Form {
    pub content_type: String,
    pub body: Vec<u8>,
}

fn invalid(detail: &str) -> Failure {
    Failure { detail: detail.into(), ..Failure::of(FailureClass::InvalidRequest) }
}

/// A name, a file name or a media type stands inside a header line of its part: empty, or with a quote, a
/// backslash or a control byte (a line end among them), it would break the form or add a header of the caller's.
fn plain(text: &str) -> bool {
    !text.is_empty() && !text.bytes().any(|byte| matches!(byte, b'"' | b'\\' | 0x7f) || byte < 0x20)
}

/// The form of `fields`, in their order. Its boundary is a function of the act: the fingerprint of everything the
/// form holds, so the same request writes the same bytes at every run. A field's name, file name or media type
/// that is not plain is refused; so is a form in whose values the boundary stands (no value can end the form).
pub fn write(fields: &[Field<'_>]) -> WireResult<Form> {
    let mut held: Vec<&[u8]> = Vec::with_capacity(fields.len() * 4);
    for field in fields {
        let (headers, value): (&[&str], &[u8]) = match field {
            Field::Text { name, value } => (&[name], value.as_bytes()),
            Field::File { name, file_name, media_type, bytes } => (&[name, file_name, media_type], bytes),
        };
        if !headers.iter().all(|text| plain(text)) {
            return Err(invalid("form field"));
        }
        held.extend(headers.iter().map(|text| text.as_bytes()));
        held.push(value);
    }
    let boundary = format!("form-{}", Id::of(BOUNDARY, &held).to_hex());
    let delimiter = format!("--{boundary}");
    let mut body = Vec::new();
    for field in fields {
        let value = match field {
            Field::Text { name, value } => {
                body.extend_from_slice(format!("{delimiter}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes());
                value.as_bytes()
            }
            Field::File { name, file_name, media_type, bytes } => {
                body.extend_from_slice(format!("{delimiter}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{file_name}\"\r\nContent-Type: {media_type}\r\n\r\n").as_bytes());
                bytes
            }
        };
        if value.windows(delimiter.len()).any(|window| window == delimiter.as_bytes()) {
            return Err(invalid("form boundary"));
        }
        body.extend_from_slice(value);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("{delimiter}--\r\n").as_bytes());
    Ok(Form { content_type: format!("multipart/form-data; boundary={boundary}"), body })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_form_holds_its_fields_in_order_between_one_boundary_and_the_same_fields_write_the_same_bytes() {
        let fields = [Field::Text { name: "name", value: "a voice\r\nof two lines" }, Field::File { name: "clip", file_name: "clip-0.wav", media_type: "audio/wav", bytes: &[0, 159, 255, 13, 10] }];
        let form = write(&fields).unwrap();
        let boundary = form.content_type.strip_prefix("multipart/form-data; boundary=").unwrap();
        let mut expected = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"name\"\r\n\r\na voice\r\nof two lines\r\n").into_bytes();
        expected.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"clip\"; filename=\"clip-0.wav\"\r\nContent-Type: audio/wav\r\n\r\n").as_bytes());
        expected.extend_from_slice(&[0, 159, 255, 13, 10]);
        expected.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        assert_eq!(form.body, expected);
        assert_eq!(write(&fields).unwrap(), form, "the same fields, the same bytes");
        let other = write(&[Field::Text { name: "name", value: "another" }]).unwrap();
        assert_ne!(other.content_type, form.content_type, "the boundary is a function of what the form holds");
    }

    #[test]
    fn a_field_that_would_break_a_header_line_of_the_form_is_refused() {
        for bad in ["", "a\"b", "a\r\nX-Added: 1", "a\\b", "a\u{7f}"] {
            assert!(write(&[Field::Text { name: bad, value: "v" }]).is_err(), "name {bad:?}");
            assert!(write(&[Field::File { name: "f", file_name: bad, media_type: "audio/wav", bytes: b"x" }]).is_err(), "file name {bad:?}");
            assert!(write(&[Field::File { name: "f", file_name: "a.wav", media_type: bad, bytes: b"x" }]).is_err(), "media type {bad:?}");
        }
    }
}
