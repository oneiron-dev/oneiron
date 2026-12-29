// PORTED FROM crates/oneiron/src/artifact_hosting/access.rs @ fc850abbb26
//! The check at each serve of a published pointer, as rules over values. Old lines 10-55 (the tiers, the link token
//! and its constant-time compare) and 154-209 (`authorize_artifact_read_in_txn`: which pointer a request names and
//! whether its tier lets this reader through) and 421 (the names a file export answers to) of `access.rs`; 140-186
//! of `crates/oneiron/src/artifact_hosting/pointer_rows.rs` (the path's rules); 12-49 of
//! `crates/oneiron/src/artifact_hosting/vocabulary.rs` (the two names of a pointer); 47-65 of
//! `crates/oneiron/src/artifact_hosting/serving_blob.rs` (a pinned export's name and media type); 341-369 of
//! `crates/oneiron/src/artifact_hosting/mod.rs` with 342-355 of `access.rs` (a stale taint at publish and at serve).
//!
//! Every serve is judged again (FIX 9574): the tier, the link and what that reader may see now. A private pointer
//! serves its vault's owner alone, and only on the owner's proof in this call: an identity alone, the owner's own
//! included, is no proof. A link's token is answered once and only its digest is kept; a token offered is compared
//! with that digest in constant time. Publishing is a pointer and not a copy (CHOICE[ART-3]): this module decides,
//! the host serves.

use core_pack_api::base::{hex, Id, Purpose};

/// The two names a pointer of an artifact may have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PointerName {
    #[default]
    Published,
    Preview,
}

impl PointerName {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Published => "published",
            Self::Preview => "preview",
        }
    }

    /// "artifact pointer channel must be published or preview".
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "published" => Some(Self::Published),
            "preview" => Some(Self::Preview),
            _ => None,
        }
    }
}

/// What a request to serve asks for: the version a pointer names now, or one pinned version by its own name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServeSelector<V> {
    Pointer(PointerName),
    Pinned(V),
}

/// Who may read a pointer (the old "serve tier"): the narrowest is the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ServeTier {
    #[default]
    Private,
    /// Whoever holds the link: the digest of its token, never the token.
    Link { digest: [u8; 32] },
    /// The members of the pointer's place.
    PlaceMembers,
    Public,
}

/// What the Gate proved about the reader in this call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReaderProof<'a> {
    /// The vault's owner proved himself in this call.
    pub owner_proved: bool,
    /// The reader is a member of the pointer's place now.
    pub place_member: bool,
    /// The link token the reader offered, as text.
    pub link_token: Option<&'a str>,
}

/// The purpose of a link token's digest (the core's one fingerprint; the old code's domain was
/// "oneiron artifact link token v1").
pub const LINK_TOKEN_PURPOSE: Purpose = crate::purposes::LINK_TOKEN;

/// The digest kept of a link's token.
pub fn link_token_digest(secret: &[u8; 32]) -> [u8; 32] {
    *Id::of_secret(LINK_TOKEN_PURPOSE, &[secret]).as_bytes()
}

/// A link tier from 32 random bytes (the caller draws them; this module draws nothing), with the token to answer
/// once: 64 lower-case hex characters. Only the tier, with the digest, is kept.
pub fn link_tier_from_secret(secret: &[u8; 32]) -> (ServeTier, String) {
    (ServeTier::Link { digest: link_token_digest(secret) }, hex::encode(secret))
}

/// Whether `offered` is the token whose digest is `digest`: 64 hex characters in either case, compared by digest
/// with no early exit on the first byte that differs.
pub fn link_token_matches(digest: &[u8; 32], offered: Option<&str>) -> bool {
    let Some(secret) = offered.filter(|text| text.len() == 64).and_then(hex::decode_any_case::<32>) else {
        return false;
    };
    let candidate = link_token_digest(&secret);
    let mut diff = 0_u8;
    for (a, b) in digest.iter().zip(candidate.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// Whether a pointer's tier lets this reader through now.
pub fn tier_admits(tier: &ServeTier, reader: &ReaderProof<'_>) -> bool {
    match tier {
        ServeTier::Private => reader.owner_proved,
        ServeTier::Link { digest } => link_token_matches(digest, reader.link_token),
        ServeTier::PlaceMembers => reader.place_member,
        ServeTier::Public => true,
    }
}

/// The pointers a selector looks at, in order: a named pointer alone; for a pinned version, the published pointer,
/// then the preview.
pub fn pointers_looked_at<V>(selector: &ServeSelector<V>) -> &'static [PointerName] {
    match selector {
        ServeSelector::Pointer(PointerName::Published) => &[PointerName::Published],
        ServeSelector::Pointer(PointerName::Preview) => &[PointerName::Preview],
        ServeSelector::Pinned(_) => &[PointerName::Published, PointerName::Preview],
    }
}

/// The pointer a request is served under: the first pointer looked at that exists, pins the version a pinned
/// selector names, and whose tier lets the reader through. `pointer(name)` reads the version that pointer pins and its
/// tier. A version no pointer pins is served to no one: publishing is a pointer.
pub fn pointer_served<V: PartialEq>(
    selector: &ServeSelector<V>,
    reader: &ReaderProof<'_>,
    pointer: impl Fn(PointerName) -> Option<(V, ServeTier)>,
) -> Option<(PointerName, V)> {
    pointer_admitted(selector, |name| pointer(name).map(|(pinned, tier)| (pinned, tier_admits(&tier, reader).then_some(())))).map(|(name, pinned, ())| (name, pinned))
}

/// [`pointer_served`] for a caller whose pointer answers its own admission: `pointer` gives what the pointer pins and,
/// when it lets the caller through, what the caller keeps of it (`None` when it does not). The same pointers are
/// looked at in the same order, a pinned value is matched the same way, and no tier or proof is made up.
pub fn pointer_admitted<V: PartialEq, T>(selector: &ServeSelector<V>, pointer: impl Fn(PointerName) -> Option<(V, Option<T>)>) -> Option<(PointerName, V, T)> {
    pointers_looked_at(selector).iter().find_map(|&name| {
        let (pinned, admitted) = pointer(name)?;
        if let ServeSelector::Pinned(asked) = selector
            && *asked != pinned
        {
            return None;
        }
        admitted.map(|kept| (name, pinned, kept))
    })
}

/// What the export's secrets say of it, as the core reads it at the call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaintState {
    Clean,
    /// Tainted by a secret that is still current.
    TaintedLive,
    /// Tainted by a secret that was rotated since: the export may hold an old value.
    TaintedStale,
}

/// Why a publish was refused for its export's taint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaintRefused {
    /// The export is live-tainted: fails closed until outbound masking is built.
    TaintedLive,
    /// The export is stale-tainted and the stale-publish policy does not permit it.
    TaintedStale,
}

/// The stamp a publish's pointer carries: none for a clean export; live-tainted fails closed;
/// for a stale-tainted one, the stamp while the stale-publish policy permits it, else a refusal.
pub fn publish_taint_stamp(state: TaintState, stale_publish_allowed: bool) -> Result<bool, TaintRefused> {
    match state {
        TaintState::Clean => Ok(false),
        TaintState::TaintedLive => Err(TaintRefused::TaintedLive),
        TaintState::TaintedStale if stale_publish_allowed => Ok(true),
        TaintState::TaintedStale => Err(TaintRefused::TaintedStale),
    }
}

/// Whether a serve passes the export's taint, read again at the serve before any byte (FIX 9574):
/// a clean export serves; a live-tainted export fails closed; a stale-tainted export serves only
/// under its pointer's stamp, and only while the stale-publish policy still permits it.
pub fn serve_passes_taint(state: TaintState, pointer_stamped: bool, stale_publish_allowed: bool) -> bool {
    match state {
        TaintState::Clean => true,
        TaintState::TaintedLive => false,
        TaintState::TaintedStale => pointer_stamped && stale_publish_allowed,
    }
}

/// The most bytes of a path one serve reads: a ceiling that keeps the process alive, not a policy. A path a tree
/// STORES is bounded at the pin by [`PINNED_PATH_MAX_BYTES`].
pub const PATH_BYTES_CEILING: usize = 1 << 16;

/// The most bytes of a path a pinned tree stores: the old route's bound (OLD `validate_artifact_path` in
/// crates/oneiron/src/artifact_hosting/pointer_rows.rs, `CODEBASE_FILE_PATH_MAX_BYTES` in
/// crates/oneiron-store/src/code_snapshot/snapshot.rs).
pub const PINNED_PATH_MAX_BYTES: usize = 4096;

/// The most entries one pinned tree names, judged before any entry is asked of the filler or staged. The old
/// snapshot asked the Owner past 100,000 files and never refused (FIX 8678); here a tree is pinned in one act, one
/// port call and one stage per entry, so the act is bounded before it starts.
pub const TREE_ENTRIES_MAX: usize = 100_000;

/// Why a path inside an artifact was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathRefused {
    /// "artifact path must be non-empty".
    Empty,
    /// The path is longer than [`PATH_BYTES_CEILING`].
    BytesCeilingPassed { ceiling: usize },
    /// "artifact text fields must not contain control characters".
    ControlCharacter,
    /// "artifact path must be bundle-relative": it starts with `/` or holds `\`.
    NotRelative,
    /// "artifact path must be normalized and cannot contain . or .. segments".
    NotNormalized,
}

/// A path inside an artifact: not empty, no control character, relative to the bundle, normalized. The old serve
/// checked the path before it read any pointer.
pub fn check_artifact_path(path: &str) -> Result<(), PathRefused> {
    if path.is_empty() {
        return Err(PathRefused::Empty);
    }
    if path.len() > PATH_BYTES_CEILING {
        return Err(PathRefused::BytesCeilingPassed { ceiling: PATH_BYTES_CEILING });
    }
    if path.chars().any(char::is_control) {
        return Err(PathRefused::ControlCharacter);
    }
    if path.starts_with('/') || path.contains('\\') {
        return Err(PathRefused::NotRelative);
    }
    if path.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
        return Err(PathRefused::NotNormalized);
    }
    Ok(())
}

/// The paths a file's export answers to: `export`, `index.html` and the export's own name.
pub fn export_path_answers(path: &str, export_name: &str) -> bool {
    path == "export" || path == "index.html" || path == export_name
}

/// Whether a pinned export's name and media type read as a version's must: each not empty and within its bound
/// (`usize::MAX` where the Owner set none).
pub fn export_presentation_well_formed(name: &str, media_type: &str, name_max_bytes: usize, media_type_max_bytes: usize) -> bool {
    !name.is_empty() && name.len() <= name_max_bytes && !media_type.is_empty() && media_type.len() <= media_type_max_bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: [u8; 32] = [0x5a; 32];
    const EXPORT_NAME_MAX_BYTES: usize = 512;
    const EXPORT_MEDIA_TYPE_MAX_BYTES: usize = 256;

    #[test]
    fn a_pointer_has_two_names_and_no_third() {
        for name in [PointerName::Published, PointerName::Preview] {
            assert_eq!(PointerName::parse(name.as_str()), Some(name));
        }
        assert_eq!(PointerName::parse("draft"), None);
        assert_eq!(PointerName::parse("Published"), None);
    }

    #[test]
    fn the_link_token_is_answered_once_and_only_its_digest_is_kept() {
        let (tier, token) = link_tier_from_secret(&SECRET);
        assert_eq!(token.len(), 64);
        let ServeTier::Link { digest } = tier else { panic!("a link tier") };
        // The kept digest holds no byte run of the token.
        assert_ne!(digest, SECRET);
        assert!(!hex::encode(&digest).contains(&token));
        assert!(link_token_matches(&digest, Some(&token)));
        assert!(link_token_matches(&digest, Some(&token.to_uppercase())));
    }

    #[test]
    fn a_wrong_short_or_missing_link_token_does_not_match() {
        let digest = link_token_digest(&SECRET);
        assert!(!link_token_matches(&digest, None));
        assert!(!link_token_matches(&digest, Some(&hex::encode(&[0x5b; 32]))));
        assert!(!link_token_matches(&digest, Some(&hex::encode(&SECRET)[..62])));
        assert!(!link_token_matches(&digest, Some(&"zz".repeat(32))));
        // The digest itself is not a token.
        assert!(!link_token_matches(&digest, Some(&hex::encode(&digest))));
    }

    #[test]
    fn a_private_pointer_serves_only_the_owner_proved_in_this_call() {
        let member = ReaderProof { place_member: true, link_token: None, owner_proved: false };
        assert!(!tier_admits(&ServeTier::Private, &member));
        assert!(tier_admits(&ServeTier::Private, &ReaderProof { owner_proved: true, ..ReaderProof::default() }));
        assert!(!tier_admits(&ServeTier::PlaceMembers, &ReaderProof::default()));
        assert!(tier_admits(&ServeTier::PlaceMembers, &member));
        assert!(tier_admits(&ServeTier::Public, &ReaderProof::default()));
        let (link, token) = link_tier_from_secret(&SECRET);
        assert!(!tier_admits(&link, &ReaderProof { owner_proved: true, ..ReaderProof::default() }));
        assert!(tier_admits(&link, &ReaderProof { link_token: Some(&token), ..ReaderProof::default() }));
    }

    #[test]
    fn a_pinned_version_is_served_only_under_a_pointer_that_pins_it() {
        let public = ReaderProof::default();
        let pointers = |name| match name {
            PointerName::Published => Some((2_u64, ServeTier::Private)),
            PointerName::Preview => Some((3_u64, ServeTier::Public)),
        };
        assert_eq!(pointer_served(&ServeSelector::Pinned(3), &public, pointers), Some((PointerName::Preview, 3)));
        assert_eq!(pointer_served(&ServeSelector::Pinned(2), &public, pointers), None);
        assert_eq!(pointer_served(&ServeSelector::Pinned(1), &public, pointers), None);
        assert_eq!(pointer_served(&ServeSelector::Pointer(PointerName::Published), &public, pointers), None);
        assert_eq!(pointer_served(&ServeSelector::Pointer(PointerName::Preview), &public, pointers), Some((PointerName::Preview, 3)));
        // After an unpublish the next serve finds no pointer.
        assert_eq!(pointer_served(&ServeSelector::Pointer(PointerName::Preview), &public, |_| None::<(u64, ServeTier)>), None);
    }

    #[test]
    fn a_pinned_version_looks_at_the_published_pointer_first() {
        let owner = ReaderProof { owner_proved: true, ..ReaderProof::default() };
        let both = |_| Some((4_u64, ServeTier::Private));
        assert_eq!(pointer_served(&ServeSelector::Pinned(4), &owner, both), Some((PointerName::Published, 4)));
    }

    #[test]
    fn a_stale_taint_publishes_with_a_stamp_only_while_the_policy_permits() {
        assert_eq!(publish_taint_stamp(TaintState::Clean, false), Ok(false));
        assert_eq!(publish_taint_stamp(TaintState::Clean, true), Ok(false));
        assert_eq!(
            publish_taint_stamp(TaintState::TaintedLive, false),
            Err(TaintRefused::TaintedLive),
        );
        assert_eq!(
            publish_taint_stamp(TaintState::TaintedLive, true),
            Err(TaintRefused::TaintedLive),
        );
        assert_eq!(publish_taint_stamp(TaintState::TaintedStale, true), Ok(true));
        assert_eq!(publish_taint_stamp(TaintState::TaintedStale, false), Err(TaintRefused::TaintedStale));
    }

    #[test]
    fn a_stale_taint_is_read_again_at_every_serve() {
        // FIX 9574: the export's taint is read again in the serve's own view, before any byte.
        assert!(serve_passes_taint(TaintState::Clean, false, false));
        assert!(!serve_passes_taint(TaintState::TaintedLive, false, false));
        assert!(!serve_passes_taint(TaintState::TaintedLive, true, true));
        assert!(serve_passes_taint(TaintState::TaintedStale, true, true));
        // The policy was narrowed after the publish: the stamp no longer serves.
        assert!(!serve_passes_taint(TaintState::TaintedStale, true, false));
        // The export went stale after a publish that carried no stamp.
        assert!(!serve_passes_taint(TaintState::TaintedStale, false, true));
    }

    #[test]
    fn a_path_is_relative_normalized_and_free_of_control_characters() {
        assert_eq!(check_artifact_path("site/index.html"), Ok(()));
        assert_eq!(check_artifact_path(""), Err(PathRefused::Empty));
        assert_eq!(check_artifact_path("/etc/passwd"), Err(PathRefused::NotRelative));
        assert_eq!(check_artifact_path("a\\b"), Err(PathRefused::NotRelative));
        assert_eq!(check_artifact_path("a/../b"), Err(PathRefused::NotNormalized));
        assert_eq!(check_artifact_path("a/./b"), Err(PathRefused::NotNormalized));
        assert_eq!(check_artifact_path("a//b"), Err(PathRefused::NotNormalized));
        assert_eq!(check_artifact_path("a/"), Err(PathRefused::NotNormalized));
        assert_eq!(check_artifact_path("a\nb"), Err(PathRefused::ControlCharacter));
        let long = "a".repeat(PATH_BYTES_CEILING + 1);
        assert_eq!(check_artifact_path(&long), Err(PathRefused::BytesCeilingPassed { ceiling: PATH_BYTES_CEILING }));
    }

    #[test]
    fn a_file_export_answers_to_three_paths() {
        assert!(export_path_answers("export", "report.pdf"));
        assert!(export_path_answers("index.html", "report.pdf"));
        assert!(export_path_answers("report.pdf", "report.pdf"));
        assert!(!export_path_answers("other.pdf", "report.pdf"));
    }

    #[test]
    fn an_export_name_and_media_type_are_not_empty_and_within_their_bounds() {
        assert!(export_presentation_well_formed("report.pdf", "application/pdf", EXPORT_NAME_MAX_BYTES, EXPORT_MEDIA_TYPE_MAX_BYTES));
        assert!(!export_presentation_well_formed("", "application/pdf", EXPORT_NAME_MAX_BYTES, EXPORT_MEDIA_TYPE_MAX_BYTES));
        assert!(!export_presentation_well_formed("report.pdf", "", EXPORT_NAME_MAX_BYTES, EXPORT_MEDIA_TYPE_MAX_BYTES));
        assert!(!export_presentation_well_formed(&"n".repeat(EXPORT_NAME_MAX_BYTES + 1), "text/plain", EXPORT_NAME_MAX_BYTES, EXPORT_MEDIA_TYPE_MAX_BYTES));
        assert!(!export_presentation_well_formed("n", &"t".repeat(EXPORT_MEDIA_TYPE_MAX_BYTES + 1), EXPORT_NAME_MAX_BYTES, EXPORT_MEDIA_TYPE_MAX_BYTES));
    }
}

/// A share freezes its policy at creation. Following the latest means clean
/// Preview, never Live Draft. Only an explicit share can opt into live edits.
pub fn seeded_policy(
    scope: crate::forms::ShareScope,
    settings: &crate::forms::ReviewDefaults,
    head: u64,
) -> crate::forms::PointerPolicy {
    use crate::forms::{PointerPolicy, ShareScope};
    match scope {
        ShareScope::External if !settings.external_follow_live => PointerPolicy::Published,
        ShareScope::Private if !settings.follow_latest_private => PointerPolicy::Pin(head),
        ShareScope::Circle if !settings.follow_latest_circle => PointerPolicy::Pin(head),
        _ => PointerPolicy::Preview,
    }
}
