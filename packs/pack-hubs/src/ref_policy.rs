// PORTED FROM crates/oneiron/src/skill_hub/ref_sync.rs @ fc850abbb26
//! Pins and the policy of each followed ref (`hubs.ref`): the policy is the ref's, not the hub's; the latest
//! hash seen and the latest hash taken are kept apart; a pin fits its policy. Also ported here, because these
//! rules are the forms of the ref and the hub: `HubPin`, `HubSyncPolicy`, `HubRef` and the hub's kind and
//! endpoint from crates/oneiron-store/src/write_envelope/skill_source/hub_record.rs, and `same_hub_ref` /
//! `same_hub_alias` from crates/oneiron/src/skill_hub/index.rs.

use serde::{Deserialize, Serialize};

/// The longest ref string, pin value or endpoint (the old hub text bound).
pub const HUB_TEXT_MAX_BYTES: usize = 4096;

/// A text a hub row or a ref carries: not blank, at most [`HUB_TEXT_MAX_BYTES`].
///
/// # Errors
/// The text is blank or too long; the error is `reason`.
pub fn check_hub_text(text: &str, reason: &'static str) -> Result<(), &'static str> {
    if text.trim().is_empty() || text.len() > HUB_TEXT_MAX_BYTES {
        return Err(reason);
    }
    Ok(())
}

/// A content hash as a hub, a pin and a row write it: 64 lower-case hex characters.
///
/// # Errors
/// Any other text.
pub fn check_content_hash_hex(hex: &str) -> Result<(), &'static str> {
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return Err("contentHash must be 64 lowercase hex characters");
    }
    Ok(())
}

/// The transport a hub is read through (design choice 2: git, an index over HTTP, a local folder).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HubKind {
    Git,
    HttpIndex,
    LocalDir,
}

/// The pin of a ref.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case", deny_unknown_fields)]
pub enum HubPin {
    Semver(String),
    Tag(String),
    Commit(String),
    ContentHash(String),
    None,
}

impl HubPin {
    /// The pinned word of the pin's kind.
    #[must_use]
    pub const fn pin_type(&self) -> &'static str {
        match self {
            Self::Semver(_) => "semver",
            Self::Tag(_) => "tag",
            Self::Commit(_) => "commit",
            Self::ContentHash(_) => "content_hash",
            Self::None => "none",
        }
    }

    /// A content hash is 64 lower-hex characters; any other value is a hub text.
    ///
    /// # Errors
    /// The value breaks its rule.
    pub fn check(&self) -> Result<(), &'static str> {
        match self {
            Self::ContentHash(value) => check_content_hash_hex(value),
            Self::Semver(value) | Self::Tag(value) | Self::Commit(value) => check_hub_text(value, "hub pin value must be non-empty"),
            Self::None => Ok(()),
        }
    }
}

/// What a followed ref does when the hub moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HubSyncPolicy {
    /// Follows a tag or a version: what it names is pinned at each fetch.
    PinnedRef,
    /// One commit.
    PinnedCommit,
    /// One content hash: drift is a failure.
    ContentHashFrozen,
    /// Whatever the hub serves: it has no pin of its own.
    MirrorOfHub,
}

impl HubSyncPolicy {
    /// Whether an update that needs nothing more may be taken without a person.
    #[must_use]
    pub const fn allows_automatic_update(self) -> bool {
        matches!(self, Self::PinnedRef | Self::MirrorOfHub)
    }
}

/// Each policy follows one kind of pin: a commit, a tag or version, or a frozen content hash. A mirror has no
/// pin of its own, so it has no ref row.
///
/// # Errors
/// The pin does not fit the policy.
pub fn check_policy_pin(policy: HubSyncPolicy, pin: &HubPin) -> Result<(), &'static str> {
    match (policy, pin) {
        (HubSyncPolicy::PinnedCommit, HubPin::Commit(_))
        | (HubSyncPolicy::PinnedRef, HubPin::Tag(_) | HubPin::Semver(_))
        | (HubSyncPolicy::ContentHashFrozen, HubPin::ContentHash(_)) => Ok(()),
        _ => Err("hub ref pin does not fit its sync policy"),
    }
}

/// The policy a ref with no row of its own follows: the one its pin implies.
///
/// # Errors
/// The ref has no pin.
pub fn policy_of_pin(pin: &HubPin) -> Result<HubSyncPolicy, &'static str> {
    match pin {
        HubPin::Commit(_) => Ok(HubSyncPolicy::PinnedCommit),
        HubPin::Tag(_) | HubPin::Semver(_) => Ok(HubSyncPolicy::PinnedRef),
        HubPin::ContentHash(_) => Ok(HubSyncPolicy::ContentHashFrozen),
        HubPin::None => Err("hub ref sync needs a pin"),
    }
}

/// One followed entry of a hub: the ref, its pin, its policy, and the latest hashes seen and taken, kept apart.
/// A pin moves only by a write of an Owner or Admin (the verb `hubs.ref.set`); a look for updates writes
/// `latest_seen` and nothing else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FollowedRef {
    pub ref_string: String,
    pub pin: HubPin,
    pub policy: HubSyncPolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_seen: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_taken: Option<String>,
}

impl FollowedRef {
    /// A ref string that is a hub text, a pin by its rule, a pin that fits the policy (so no `None` pin), and
    /// any hash seen or taken as 64 lower-hex characters.
    ///
    /// # Errors
    /// Any part breaks its rule.
    pub fn check(&self) -> Result<(), &'static str> {
        check_hub_text(&self.ref_string, "hub ref string must be non-empty")?;
        self.pin.check()?;
        check_policy_pin(self.policy, &self.pin)?;
        self.latest_seen.iter().chain(&self.latest_taken).try_for_each(|hash| check_content_hash_hex(hash))
    }

    /// The row after a look for updates saw `hash`: only `latest_seen` changes.
    #[must_use]
    pub fn after_seen(&self, hash: &str) -> Self {
        Self { latest_seen: Some(hash.to_owned()), ..self.clone() }
    }

    /// The row after `hash` was taken: only `latest_taken` changes.
    #[must_use]
    pub fn after_taken(&self, hash: &str) -> Self {
        Self { latest_taken: Some(hash.to_owned()), ..self.clone() }
    }
}

/// The same ref of the same hub, the pin apart: the pin is what an update moves to.
#[must_use]
pub fn same_hub_ref(left: (&str, &str), right: (&str, &str)) -> bool {
    left == right
}

/// The same ref of the same hub at the same pin: one origin.
#[must_use]
pub fn same_hub_alias(left: (&str, &str, &HubPin), right: (&str, &str, &HubPin)) -> bool {
    left == right
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "ab0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcd";

    fn followed(pin: HubPin, policy: HubSyncPolicy) -> FollowedRef {
        FollowedRef { ref_string: "skills/a".into(), pin, policy, latest_seen: None, latest_taken: None }
    }

    #[test]
    fn each_policy_follows_one_kind_of_pin() {
        assert!(check_policy_pin(HubSyncPolicy::PinnedCommit, &HubPin::Commit("c".into())).is_ok());
        assert!(check_policy_pin(HubSyncPolicy::PinnedRef, &HubPin::Semver("1.2.0".into())).is_ok());
        assert!(check_policy_pin(HubSyncPolicy::ContentHashFrozen, &HubPin::ContentHash(HASH.into())).is_ok());
        assert!(check_policy_pin(HubSyncPolicy::PinnedCommit, &HubPin::Tag("v1".into())).is_err());
        assert!(check_policy_pin(HubSyncPolicy::MirrorOfHub, &HubPin::None).is_err());
        assert_eq!(policy_of_pin(&HubPin::Tag("v1".into())), Ok(HubSyncPolicy::PinnedRef));
        assert!(policy_of_pin(&HubPin::None).is_err());
        assert!(HubSyncPolicy::PinnedRef.allows_automatic_update() && HubSyncPolicy::MirrorOfHub.allows_automatic_update());
        assert!(!HubSyncPolicy::PinnedCommit.allows_automatic_update() && !HubSyncPolicy::ContentHashFrozen.allows_automatic_update());
    }

    #[test]
    fn a_followed_ref_checks_every_part_and_keeps_seen_and_taken_apart() {
        let row = followed(HubPin::ContentHash(HASH.into()), HubSyncPolicy::ContentHashFrozen);
        assert!(row.check().is_ok());
        let seen = row.after_seen(HASH);
        assert_eq!((seen.latest_seen.as_deref(), seen.latest_taken.as_deref(), &seen.pin), (Some(HASH), None, &row.pin));
        assert!(seen.after_taken(HASH).check().is_ok());
        assert!(followed(HubPin::ContentHash(HASH.to_uppercase()), HubSyncPolicy::ContentHashFrozen).check().is_err());
        assert!(followed(HubPin::Commit(" ".into()), HubSyncPolicy::PinnedCommit).check().is_err());
        assert!(FollowedRef { ref_string: String::new(), ..row.clone() }.check().is_err());
        assert!(row.after_seen("not-a-hash").check().is_err());
    }

    #[test]
    fn pins_and_kinds_keep_their_wire_words() {
        let pin = HubPin::ContentHash(HASH.into());
        let json = serde_json::to_string(&pin).unwrap();
        assert_eq!(json, format!(r#"{{"type":"content_hash","value":"{HASH}"}}"#));
        assert_eq!(serde_json::to_string(&HubSyncPolicy::ContentHashFrozen).unwrap(), r#""content-hash-frozen""#);
        assert_eq!(serde_json::to_string(&HubKind::HttpIndex).unwrap(), r#""http-index""#);
        assert_eq!(pin.pin_type(), "content_hash");
    }

    #[test]
    fn an_alias_is_hub_ref_and_pin_and_a_ref_is_hub_and_ref() {
        let one = HubPin::Tag("v1".into());
        let two = HubPin::Tag("v2".into());
        assert!(same_hub_ref(("h", "skills/a"), ("h", "skills/a")));
        assert!(!same_hub_alias(("h", "skills/a", &one), ("h", "skills/a", &two)));
        assert!(same_hub_alias(("h", "skills/a", &one), ("h", "skills/a", &one)));
    }
}
