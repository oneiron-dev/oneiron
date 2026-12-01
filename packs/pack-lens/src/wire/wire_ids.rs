//! Bounded wire tokens shared by every other lens concern.
//!
//! `lens_token_type!` and the newtypes it generates stay in this one file:
//! the macro is only ever invoked here, so the generated surface is readable in
//! place. [`LensHandleRef`]/[`LensHandleRole`] live here too because lens nodes
//! ([`super::atom`], [`super::generated_ui`]) and the host mediation chokepoint
//! ([`super::mediation`]) all name them.
// STUB[ports]: the public types and the signatures only; the port fills every body from the old file
// `crates/oneiron-lens-wire/src/lens/wire_ids.rs` and removes this line and the next.
#![allow(unused_variables, unused_imports, dead_code, unused_mut, clippy::all)]

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::{Error, Result};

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
        todo!()
    }

            #[must_use]
            pub fn as_str(&self) -> &str {
        todo!()
    }
        }

        impl TryFrom<String> for $name {
            type Error = Error;

            fn try_from(value: String) -> Result<Self> {
        todo!()
    }
        }

        impl TryFrom<&str> for $name {
            type Error = Error;

            fn try_from(value: &str) -> Result<Self> {
        todo!()
    }
        }

        impl From<$name> for String {
            fn from(value: $name) -> Self {
        todo!()
    }
        }

        impl Serialize for $name {
            fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
            where
                S: Serializer, {
        todo!()
    }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
            where
                D: Deserializer<'de>, {
        todo!()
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
    Deserialize
)]
#[serde(rename_all = "snake_case")]
pub enum LensHandleRole {
    ClaimSet,
    EntitySet,
    Timeline,
    QueryResult,
    ActionTarget,
}
