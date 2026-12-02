// PORTED FROM crates/oneiron-browser/src/session/trail.rs:81-116 @ fc850abbb26
//! The kind of secret a text typed into a field, or a check's value, is: the one classifier of `secret_fields`.

use crate::row::Row;
use crate::secret_fields::{FieldFacts, SecretKind, SecretReadTooLarge, classify};

/// The kind of secret `text`, typed into `row`, is (`secret_field_policy`, the one classifier): the field's own, as
/// the read before the act found it, else the text's by its value with the row's role and name as its label. Empty
/// text is none.
pub fn typed_secret_kind(row: &Row, text: &str) -> Result<Option<SecretKind>, SecretReadTooLarge> {
    if text.is_empty() {
        return Ok(None);
    }
    if let Some(secret) = &row.secret {
        return Ok(Some(secret.kind));
    }
    classify(&FieldFacts {
        role: &row.role,
        protected: false,
        input_type: None,
        autocomplete: None,
        label: &row.name,
        description: "",
        value: text,
    })
}

/// The kind of secret a check's `value` is by its value alone, as the one classifier finds it (a card number).
pub fn value_secret_kind(value: &str) -> Result<Option<SecretKind>, SecretReadTooLarge> {
    classify(&FieldFacts {
        role: "",
        protected: false,
        input_type: None,
        autocomplete: None,
        label: "",
        description: "",
        value,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret_fields::RowSecret;

    fn field(role: &str, name: &str, secret: Option<SecretKind>) -> Row {
        Row {
            quote: None,
            item_id: None,
            item_from: None,
            target: "h1:1".to_owned(),
            locator: "e0".to_owned(),
            role: role.to_owned(),
            name: name.to_owned(),
            value: None,
            states: Vec::new(),
            depth: 0,
            href: None,
            level: None,
            datetimes: Vec::new(),
            unavailable: Vec::new(),
            secret: secret.map(|kind| RowSecret { kind, handle: None, note: None }),
        }
    }

    #[test]
    fn the_fields_own_kind_wins_then_the_label_then_the_value() {
        let kind = |row: &Row, t: &str| typed_secret_kind(row, t).expect("within the ceiling");
        assert_eq!(kind(&field("textbox", "Name", Some(SecretKind::Otp)), "x"), Some(SecretKind::Otp));
        assert_eq!(kind(&field("textbox", "Password", None), "x"), Some(SecretKind::Password));
        assert_eq!(kind(&field("textbox", "Note", None), "4111 1111 1111 1111"), Some(SecretKind::Card));
        assert_eq!(kind(&field("textbox", "Note", None), "hello"), None);
        assert_eq!(kind(&field("textbox", "Password", Some(SecretKind::Password)), ""), None, "empty text is none");
        assert_eq!(value_secret_kind("4111-1111-1111-1111"), Ok(Some(SecretKind::Card)));
        assert_eq!(value_secret_kind("123456"), Ok(None));
    }
}
