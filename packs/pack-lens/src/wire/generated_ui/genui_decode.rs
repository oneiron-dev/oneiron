// PORTED FROM crates/oneiron-lens-wire/src/lens/generated_ui/genui_decode.rs @ fc850abbb26
//! The staged version boundary every generated-UI envelope crosses first
//! (FIX 7967, 7970): the protocol version
//! and the whole-card fallback are read before any typed tree or catalog
//! decoding. That first pass reads only version fields, catalog name and
//! fallback text. It skips every other value unread, at any depth. A version this build does not know
//! yields its fallback text alone, its body never interpreted; a supported
//! one is decoded from the same original text by its own typed decoder,
//! with every structural error it had before.

use std::fmt;

use serde::de::{self, DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Deserializer, Serialize};

use super::{GENERATED_UI_WIRE_VERSION, GeneratedUiCard, GeneratedUiRender};
use crate::wire::atom::LensText;
use crate::wire::validate::validate_required_lens_text;
use crate::{Error, Result};

/// The whole card as text, from an envelope whose `protocolVersion` this
/// build does not know. It is not a card: it carries no tree, action or
/// backing ref, and nothing on it can be acted on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedUiFallback {
    pub protocol_version: u64,
    pub reason: String,
    pub fallback_text: LensText,
}

/// What an envelope decodes to: the typed value of a supported protocol
/// version, or only the fallback text of an unsupported one.
#[derive(Debug, Clone, PartialEq)]
pub enum GeneratedUiDecoded<T> {
    Supported(T),
    Fallback(GeneratedUiFallback),
}

impl GeneratedUiCard {
    /// One card envelope from JSON text, version first.
    pub fn decode_json(text: &str) -> Result<GeneratedUiDecoded<Self>> {
        decode_staged(text, "card")
    }
}

impl GeneratedUiRender {
    /// One flat render envelope from JSON text, version first.
    pub fn decode_json(text: &str) -> Result<GeneratedUiDecoded<Self>> {
        decode_staged(text, "render")
    }
}

/// Decode `text` as `T` when its `protocolVersion` is this build's, else
/// return its whole-card fallback.
fn decode_staged<T: DeserializeOwned>(text: &str, kind: &str) -> Result<GeneratedUiDecoded<T>> {
    let head = serde_json::from_str::<GeneratedUiEnvelopeHead>(text)
        .map_err(|error| Error::InvalidConfig(format!("generated-ui {kind}: {error}")))?;
    if let Some(fallback) = head.unsupported_fallback(kind)? {
        return Ok(GeneratedUiDecoded::Fallback(fallback));
    }
    serde_json::from_str(text)
        .map(GeneratedUiDecoded::Supported)
        .map_err(|error| Error::InvalidConfig(format!("generated-ui {kind}: {error}")))
}

/// What the first pass reads of an envelope: its versions, catalog and
/// whole-card `fallbackText`. Every other member is skipped unread. A member
/// of another shape, a repeated one, or a value that is no object reads as
/// naming nothing more, for the typed decode to judge.
#[derive(Debug, Default)]
pub(super) struct GeneratedUiEnvelopeHead {
    protocol_version: Option<u64>,
    catalog: Option<String>,
    catalog_version: Option<String>,
    envelope_version: Option<String>,
    fallback_text: Option<String>,
}

impl GeneratedUiEnvelopeHead {
    pub(super) fn protocol_version(&self) -> Option<u64> {
        self.protocol_version
    }

    /// The fallback of an envelope that names a protocol version other than
    /// this build's; `None` when it names this build's, or none.
    pub(super) fn unsupported_fallback(&self, kind: &str) -> Result<Option<GeneratedUiFallback>> {
        let current = u64::from(GENERATED_UI_WIRE_VERSION);
        let protocol_version = self.protocol_version.unwrap_or(current);
        let reason = if protocol_version != current {
            format!("unsupported wire version {protocol_version}")
        } else if let Some(version) = &self.envelope_version {
            // The current envelope has no separate version member.
            format!("unsupported envelope version {version}")
        } else if let Some(version) = &self.catalog_version
            && self
                .catalog
                .as_deref()
                .is_none_or(|name| name == "lens_atom_kit")
            && version != super::LENS_ATOM_KIT_CATALOG_VERSION
        {
            format!("unsupported catalog version {version}")
        } else {
            return Ok(None);
        };
        let fallback_text = self
            .fallback_text
            .clone()
            .map(LensText::new)
            .transpose()?
            .ok_or_else(|| {
                Error::InvalidConfig(format!(
                    "generated-ui {kind} of {reason} must carry its whole-card fallbackText"
                ))
            })?;
        validate_required_lens_text(
            "generated-ui unsupported-version fallbackText",
            &fallback_text,
        )?;
        Ok(Some(GeneratedUiFallback {
            protocol_version,
            reason,
            fallback_text,
        }))
    }
}

impl<'de> Deserialize<'de> for GeneratedUiEnvelopeHead {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(field_identifier, rename_all = "camelCase")]
        enum Field {
            ProtocolVersion,
            Catalog,
            CatalogVersion,
            EnvelopeVersion,
            FallbackText,
            #[serde(other)]
            Other,
        }

        struct HeadVisitor;

        impl<'de> de::Visitor<'de> for HeadVisitor {
            type Value = GeneratedUiEnvelopeHead;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("generated-ui envelope")
            }

            fn visit_map<A>(self, mut map: A) -> std::result::Result<Self::Value, A::Error>
            where
                A: de::MapAccess<'de>,
            {
                let mut head = GeneratedUiEnvelopeHead::default();
                while let Some(field) = map.next_key::<Field>()? {
                    match field {
                        Field::ProtocolVersion => {
                            let value = map.next_value::<HeadScalar>()?;
                            if let HeadScalar::Number(version) = value {
                                head.protocol_version.get_or_insert(version);
                            }
                        }
                        Field::Catalog | Field::CatalogVersion | Field::EnvelopeVersion => {
                            let slot = match field {
                                Field::Catalog => &mut head.catalog,
                                Field::CatalogVersion => &mut head.catalog_version,
                                _ => &mut head.envelope_version,
                            };
                            match map.next_value::<HeadScalar>()? {
                                HeadScalar::Text(text) => {
                                    slot.get_or_insert(text);
                                }
                                HeadScalar::Number(n) => {
                                    slot.get_or_insert(n.to_string());
                                }
                                _ => {}
                            }
                        }
                        Field::FallbackText => {
                            let value = map.next_value::<HeadScalar>()?;
                            if let HeadScalar::Text(text) = value {
                                head.fallback_text.get_or_insert(text);
                            }
                        }
                        Field::Other => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(head)
            }

            fn visit_seq<A>(self, mut seq: A) -> std::result::Result<Self::Value, A::Error>
            where
                A: de::SeqAccess<'de>,
            {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(GeneratedUiEnvelopeHead::default())
            }

            fn visit_unit<E: de::Error>(self) -> std::result::Result<Self::Value, E> {
                Ok(GeneratedUiEnvelopeHead::default())
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> std::result::Result<Self::Value, E> {
                Ok(GeneratedUiEnvelopeHead::default())
            }

            fn visit_i64<E: de::Error>(self, _: i64) -> std::result::Result<Self::Value, E> {
                Ok(GeneratedUiEnvelopeHead::default())
            }

            fn visit_u64<E: de::Error>(self, _: u64) -> std::result::Result<Self::Value, E> {
                Ok(GeneratedUiEnvelopeHead::default())
            }

            fn visit_f64<E: de::Error>(self, _: f64) -> std::result::Result<Self::Value, E> {
                Ok(GeneratedUiEnvelopeHead::default())
            }

            fn visit_str<E: de::Error>(self, _: &str) -> std::result::Result<Self::Value, E> {
                Ok(GeneratedUiEnvelopeHead::default())
            }
        }

        deserializer.deserialize_any(HeadVisitor)
    }
}

/// What the first pass reads of one stream line: its `segment` name, when
/// it is a string, and the head of its `payload`. Every other member is
/// skipped unread.
#[derive(Debug, Default)]
pub(super) struct GeneratedUiSegmentHead {
    pub(super) generation: Option<u64>,
    pub(super) sequence: Option<u64>,
    pub(super) segment: Option<String>,
    pub(super) payload: GeneratedUiEnvelopeHead,
}

pub(crate) fn check_segment_header(line: &str) -> Result<()> {
    serde_json::from_str::<GeneratedUiSegmentHead>(line)
        .map(|_| ())
        .map_err(|e| Error::InvalidConfig(format!("generated-ui segment: {e}")))
}

impl<'de> Deserialize<'de> for GeneratedUiSegmentHead {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(field_identifier, rename_all = "camelCase")]
        enum Field {
            Segment,
            Generation,
            Sequence,
            EnvelopeVersion,
            Payload,
            #[serde(other)]
            Other,
        }

        struct SegmentHeadVisitor;

        impl<'de> de::Visitor<'de> for SegmentHeadVisitor {
            type Value = GeneratedUiSegmentHead;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("generated-ui segment")
            }

            fn visit_map<A>(self, mut map: A) -> std::result::Result<Self::Value, A::Error>
            where
                A: de::MapAccess<'de>,
            {
                let mut head = GeneratedUiSegmentHead::default();
                let mut envelope = None;
                let mut payload = false;
                while let Some(field) = map.next_key::<Field>()? {
                    match field {
                        Field::Sequence | Field::Generation => {
                            let slot = match field {
                                Field::Sequence => &mut head.sequence,
                                _ => &mut head.generation,
                            };
                            if slot.replace(map.next_value()?).is_some() {
                                return Err(de::Error::custom("duplicate stream position"));
                            }
                        }
                        Field::Segment => {
                            if head.segment.replace(map.next_value()?).is_some() {
                                return Err(de::Error::duplicate_field("segment"));
                            }
                        }
                        Field::EnvelopeVersion => {
                            if envelope.is_some() {
                                return Err(de::Error::duplicate_field("envelopeVersion"));
                            }
                            envelope = Some(match map.next_value::<HeadScalar>()? {
                                HeadScalar::Text(s) => s,
                                HeadScalar::Number(n) => n.to_string(),
                                _ => return Err(de::Error::custom("invalid envelopeVersion")),
                            });
                        }
                        Field::Payload => {
                            if payload {
                                return Err(de::Error::duplicate_field("payload"));
                            }
                            head.payload = map.next_value()?;
                            payload = true;
                        }
                        Field::Other => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                if envelope.is_some() {
                    head.payload.envelope_version = envelope;
                }
                Ok(head)
            }
        }

        deserializer.deserialize_map(SegmentHeadVisitor)
    }
}

/// One head member as the first pass reads it: a non-negative integer, a
/// string, or anything else, which is skipped unread.
enum HeadScalar {
    Number(u64),
    Text(String),
    Other,
}

impl<'de> Deserialize<'de> for HeadScalar {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct ScalarVisitor;

        impl<'de> de::Visitor<'de> for ScalarVisitor {
            type Value = HeadScalar;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("any JSON value")
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> std::result::Result<Self::Value, E> {
                Ok(HeadScalar::Number(value))
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> std::result::Result<Self::Value, E> {
                Ok(u64::try_from(value).map_or(HeadScalar::Other, HeadScalar::Number))
            }

            fn visit_f64<E: de::Error>(self, _: f64) -> std::result::Result<Self::Value, E> {
                Ok(HeadScalar::Other)
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> std::result::Result<Self::Value, E> {
                Ok(HeadScalar::Other)
            }

            fn visit_unit<E: de::Error>(self) -> std::result::Result<Self::Value, E> {
                Ok(HeadScalar::Other)
            }

            fn visit_str<E: de::Error>(self, value: &str) -> std::result::Result<Self::Value, E> {
                Ok(HeadScalar::Text(value.to_owned()))
            }

            fn visit_seq<A>(self, mut seq: A) -> std::result::Result<Self::Value, A::Error>
            where
                A: de::SeqAccess<'de>,
            {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(HeadScalar::Other)
            }

            fn visit_map<A>(self, mut map: A) -> std::result::Result<Self::Value, A::Error>
            where
                A: de::MapAccess<'de>,
            {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(HeadScalar::Other)
            }
        }

        deserializer.deserialize_any(ScalarVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(text: &str) -> GeneratedUiEnvelopeHead {
        serde_json::from_str(text).expect("the first pass reads any JSON value")
    }

    #[test]
    fn first_pass_reads_version_and_fallback_only_and_keeps_the_first() {
        let read = head(
            r#"{"root": {"deep": [[{"protocolVersion": 7}]]}, "protocolVersion": 9,
                "fallbackText": "plain", "protocolVersion": 10, "fallbackText": 3}"#,
        );
        assert_eq!(read.protocol_version(), Some(9));
        assert_eq!(read.fallback_text.as_deref(), Some("plain"));
        for other in ["[1, 2]", "null", "true", "-1", "1.5", "\"card\"", r#"{"protocolVersion": -3}"#] {
            assert_eq!(head(other).protocol_version(), None, "{other}");
        }
    }

    #[test]
    fn unsupported_version_without_fallback_is_refused_and_current_is_none() {
        let current = head(&format!(r#"{{"protocolVersion": {GENERATED_UI_WIRE_VERSION}}}"#));
        assert!(current.unsupported_fallback("card").unwrap().is_none());
        assert!(head("{}").unsupported_fallback("card").unwrap().is_none());
        let error = head(r#"{"protocolVersion": 999}"#).unsupported_fallback("card").unwrap_err();
        assert!(error.to_string().contains(
            "generated-ui card of unsupported wire version 999 must carry its whole-card fallbackText"
        ));
    }

    #[test]
    fn unsupported_version_decodes_to_its_fallback_text_alone() {
        let decoded = GeneratedUiCard::decode_json(
            r#"{"protocolVersion": 999, "fallbackText": "an older card", "root": {"anything": [1]}}"#,
        )
        .unwrap();
        let GeneratedUiDecoded::Fallback(fallback) = decoded else {
            panic!("an unknown version is never decoded as a card");
        };
        assert_eq!(fallback.protocol_version, 999);
        assert_eq!(fallback.fallback_text.as_str(), "an older card");
        let blank = GeneratedUiRender::decode_json(r#"{"protocolVersion": 999, "fallbackText": " "}"#);
        assert!(blank.is_err());
    }
}

/// Editable transport: the typed card can change, but custom blocks must travel
/// as raw JSON (including duplicate keys, spacing, escapes and numeric spelling).
/// Blocks are never passed to a renderer or interpreted as capabilities.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneratedUiEditable {
    pub card: GeneratedUiCard,
    #[serde(default)]
    pub custom_blocks: Vec<Box<serde_json::value::RawValue>>,
}
