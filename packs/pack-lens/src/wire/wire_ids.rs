// PORTED FROM crates/oneiron-lens-wire/src/lens/wire_ids.rs @ fc850abbb26
//! Bounded wire tokens shared by every other lens concern.
//!
//! `lens_token_type!` and the newtypes it generates stay in this one file:
//! the macro is only ever invoked here, so the generated surface is readable in
//! place. [`LensHandleRef`]/[`LensHandleRole`] live here too because lens nodes
//! ([`super::atom`], [`super::generated_ui`]) and the host mediation chokepoint
//! ([`super::mediation`]) all name them.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::{Error, Result};

use super::bounds;
use super::validate::{validate_lens_capability_name, validate_lens_token};

macro_rules! lens_token_type {
    ($name:ident, $context:literal) => {
        lens_token_type!($name, $context, false);
    };

    ($name:ident, $context:literal, $reject_forbidden_capability:expr) => {
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(String);

        impl $name {
            pub fn new(value: impl Into<String>) -> Result<Self> {
                let value = value.into();
                validate_lens_token($context, &value)?;
                if $reject_forbidden_capability {
                    validate_lens_capability_name($context, &value)?;
                }
                Ok(Self(value))
            }

            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = Error;

            fn try_from(value: String) -> Result<Self> {
                Self::new(value)
            }
        }

        impl TryFrom<&str> for $name {
            type Error = Error;

            fn try_from(value: &str) -> Result<Self> {
                Self::new(value)
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> Self {
                value.0
            }
        }

        impl Serialize for $name {
            fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
            where
                S: Serializer,
            {
                serializer.serialize_newtype_struct(bounds::NEWTYPE_TOKEN, self.0.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let value = String::deserialize(deserializer)?;
                Self::new(value).map_err(de::Error::custom)
            }
        }
    };
}

lens_token_type!(LensAtomId, "lens atom id");
lens_token_type!(LensHandleName, "lens handle name");
lens_token_type!(LensRenderId, "lens render id");
lens_token_type!(LensBackingRefId, "lens backing ref id");
lens_token_type!(LensMediaHandle, "lens media handle");
lens_token_type!(LensResultSetRowId, "lens result set row id");
lens_token_type!(SelfUiControlId, "self.ui control id");
lens_token_type!(SelfUiActionId, "self.ui action id", true);
lens_token_type!(SelfUiOptionValue, "self.ui option value");
lens_token_type!(SelfUiStateKey, "self.ui state key");
lens_token_type!(GeneratedUiCatalogName, "generated-ui catalog name", true);
lens_token_type!(
    GeneratedUiComponentName,
    "generated-ui component name",
    true
);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LensHandleRef {
    pub name: LensHandleName,
    pub role: LensHandleRole,
}

/// The ordering/hash derives are additive: they let a bound-read set be held in a
/// canonical `BTreeSet`/`BTreeMap` so behavior diffs are deterministic. They add no
/// wire meaning — a role is still an opaque closed token.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum LensHandleRole {
    ClaimSet,
    EntitySet,
    Timeline,
    QueryResult,
    ActionTarget,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_refuses_empty_long_and_foreign_bytes_with_the_old_texts() {
        assert_eq!(
            LensAtomId::new("").unwrap_err(),
            Error::InvalidConfig("lens atom id must not be empty".into())
        );
        let long = "a".repeat(super::super::validate::MAX_LENS_TOKEN_BYTES + 1);
        assert!(LensAtomId::new(long).unwrap_err().to_string().contains("must be at most"));
        assert_eq!(
            LensAtomId::new("a b").unwrap_err(),
            Error::InvalidConfig("lens atom id must use only ASCII alnum, '.', '_', or '-'".into())
        );
        assert_eq!(LensAtomId::new("node.1_a-b").unwrap().as_str(), "node.1_a-b");
    }

    #[test]
    fn a_capability_token_refuses_a_forbidden_capability_in_any_spelling() {
        for name in ["runScript", "net.fetch", "JSEval", "local-storage", "XMLNetwork"] {
            assert_eq!(
                GeneratedUiComponentName::new(name).unwrap_err(),
                Error::InvalidConfig("generated-ui component name names a forbidden lens capability".into()),
                "{name}"
            );
        }
        // A plain token type does not check capabilities.
        assert!(LensAtomId::new("runScript").is_ok());
        assert!(GeneratedUiComponentName::new("Card").is_ok());
    }

    #[test]
    fn a_token_writes_its_bare_string_and_refuses_a_bad_one_at_decode() {
        let id = LensRenderId::new("render-1").unwrap();
        assert_eq!(serde_json::to_string(&id).unwrap(), "\"render-1\"");
        let bytes = postcard::to_allocvec(&id).unwrap();
        assert_eq!(postcard::from_bytes::<LensRenderId>(&bytes).unwrap(), id);
        assert!(serde_json::from_str::<LensRenderId>("\"\"").is_err());
        assert!(serde_json::from_str::<SelfUiActionId>("\"doFetch\"").is_err());
    }
}
