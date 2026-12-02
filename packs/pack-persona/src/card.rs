//! The card of a person: which claims enter, which are struck, the stamp of what it was compiled from, and its two
//! renderings. Pure: the body hands in the claims its view gave.
//!
//! PORT of `crates/oneiron/src/persona_snapshot/compile.rs`: the clamp (lines 24 to 34: an unclear band never enters,
//! the restricted band and every band above it only for a live Owner with the key on), third-person rows struck by
//! default and put in only by an explicit un-strike (lines 515 to 540), the caps (12 claims, 4 of one relation), the
//! fingerprint over a schema version, the subject, the identity line, the audience, the stale age and every row with
//! its strike (lines 136 to 172), one line per row with no break a reader could split on (lines 255 to 285) and a
//! code span no backtick closes early (lines 287 to 303); `export.rs` and `copy.rs`: the copy with the refs left out
//! has the same rows and stamp, and a card older than the stale age carries a hint (no expiry).

use crate::forms::CardRow;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, level};
use core_pack_api::rows::store::RowKey;

/// The purpose a card's stamp is made under.
pub const STAMP: Purpose = Purpose::new("persona.card.stamp");

/// The line every card carries: a copy handed on is a copy.
pub const COPY_LINE: &str = "This card is a copy made at the moment stamped; it does not change when the vault does.";

/// The identity line kept when the person struck it (old `types.rs` lines 47 to 50): the kept card is a row a reader
/// can query, so struck name or role text must not survive in it.
pub const STRUCK_IDENTITY: &str = "(identity struck)";

/// The table of the key that names a card's identity line in `CardArgs::strike`.
pub const IDENTITY_TABLE: Name = Name::new("persona.card.identity");

/// The key that strikes the identity line of `subject`'s card when `CardArgs::strike` names it.
pub fn identity_key(subject: Id) -> RowKey {
    RowKey::new(IDENTITY_TABLE, subject.to_stored().to_vec())
}

/// A row as a kept card holds it: a struck row keeps its claim's key and its predicate only, no value and no
/// sources (old `types.rs` lines 143 to 144: struck row ids only).
pub fn kept(row: &CardRow) -> CardRow {
    if row.struck { CardRow { value: String::new(), sources: Vec::new(), ..row.clone() } } else { row.clone() }
}

/// One claim the view gave, as the card needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub claim: RowKey,
    /// The version of the claim's row as read: the stamp changes when a source changes.
    pub version: Id,
    pub predicate: Name,
    pub value: String,
    pub sources: Vec<RowKey>,
    /// The claim's sensitivity band (`core_pack_api::rows::scope::level`); `None`: the band is unclear (no band was
    /// read, or one no table names). An unclear band is not the unstamped one.
    pub level: Option<u8>,
    /// `None`: a claim about the card's person; `Some(other)`: a private row about a third person, of that relation.
    pub third_person: Option<Id>,
}

/// What lets a band in. The old rule, exactly: a claim of an unclear band never enters; the restricted band and
/// every band above it enter only a card of a live Owner with `persona.snapshot.restricted` on. The new key
/// `persona.snapshot.top_band` only narrows: a band ABOVE the restricted one needs it on as well.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Clamp {
    pub of_a_live_owner: bool,
    pub restricted: bool,
    pub top_band: bool,
}

impl Clamp {
    /// True when a claim of `band` may enter a card.
    pub fn admits(&self, band: Option<u8>) -> bool {
        match band {
            None => false,
            Some(b) if b < level::RESTRICTED => true,
            // CHOICE[persona-top-band]: the key admits nothing the old rule did not.
            Some(b) => self.of_a_live_owner && self.restricted && (b == level::RESTRICTED || self.top_band),
        }
    }
}

/// The caps a card starts with (`persona.snapshot.claims`, `persona.snapshot.per_relation`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caps {
    pub claims: usize,
    pub per_relation: usize,
}

/// The rows of a card from the ranked candidates: the clamp first, then the caps; a row about a third person is
/// struck unless `add` names it; a row `strike` names is struck.
pub fn rows(ranked: &[Candidate], clamp: Clamp, caps: Caps, add: &[RowKey], strike: &[RowKey]) -> Vec<CardRow> {
    let mut own = 0;
    let mut per: Vec<(Id, usize)> = Vec::new();
    let mut out = Vec::new();
    for c in ranked.iter().filter(|c| clamp.admits(c.level)) {
        let taken = match c.third_person {
            None => {
                own += 1;
                own <= caps.claims
            }
            Some(other) => {
                let at = per.iter().position(|(o, _)| *o == other).unwrap_or_else(|| {
                    per.push((other, 0));
                    per.len() - 1
                });
                per[at].1 += 1;
                per[at].1 <= caps.per_relation
            }
        };
        if !taken && !add.contains(&c.claim) {
            continue;
        }
        let struck = strike.contains(&c.claim) || (c.third_person.is_some() && !add.contains(&c.claim));
        out.push(CardRow { claim: c.claim.clone(), predicate: c.predicate.clone(), value: c.value.clone(), sources: c.sources.clone(), struck });
    }
    out
}

/// The layout of what a stamp binds: a change of the layout is another stamp (old
/// `PERSONA_SNAPSHOT_COMPILE_STAMP_SCHEMA_VERSION`).
const STAMP_SCHEMA: &[u8] = b"persona.card.stamp/2";

/// What a yes to a card is bound to, beside its rows: the person, the identity line as rendered, whom the card is
/// for and the stale age in force.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bound<'a> {
    pub subject: Id,
    pub identity: &'a str,
    pub for_contact: Option<Id>,
    pub stale_after_secs: i64,
}

/// The stamp: a fingerprint of everything the yes is bound to and of every row with its version and its strike. A
/// changed source (a new version), another strike, another audience, another name on the identity line or another
/// stale age is another stamp.
pub fn stamp(bound: &Bound, rows: &[(CardRow, Id)]) -> Id {
    let mut parts: Vec<Vec<u8>> = vec![
        STAMP_SCHEMA.to_vec(),
        bound.subject.to_stored().to_vec(),
        bound.identity.as_bytes().to_vec(),
        bound.for_contact.map(|c| c.to_stored().to_vec()).unwrap_or_default(),
        bound.stale_after_secs.to_be_bytes().to_vec(),
    ];
    for (row, version) in rows {
        parts.extend([row.claim.table.as_str().as_bytes().to_vec(), row.claim.key.clone(), version.to_stored().to_vec(), vec![u8::from(row.struck)]]);
    }
    let refs: Vec<&[u8]> = parts.iter().map(Vec::as_slice).collect();
    Id::of(STAMP, &refs)
}

/// `text` on one line: every break a reader could split on becomes one space (old `markdown_safe_line`).
pub fn one_line(text: &str) -> String {
    let breaks = ['\n', '\r', '\u{0b}', '\u{0c}', '\u{1c}', '\u{1d}', '\u{1e}', '\u{85}', '\u{2028}', '\u{2029}'];
    let mut out = String::with_capacity(text.len());
    let mut in_break = false;
    for ch in text.chars() {
        if breaks.contains(&ch) {
            in_break = true;
            continue;
        }
        if in_break {
            out.push(' ');
            in_break = false;
        }
        out.push(ch);
    }
    out
}

/// `text` as one code span, fenced by one backtick more than its longest run (old `markdown_code_span`).
pub fn code_span(text: &str) -> String {
    let text = one_line(text);
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    let pad = if text.starts_with('`') || text.ends_with('`') { " " } else { "" };
    format!("{fence}{pad}{text}{pad}{fence}")
}

/// The two renderings of one card, from the same rows: with the refs, and the copy with the refs left out. A struck
/// row is in neither.
pub fn render(identity: &str, rows: &[CardRow], with_refs: bool) -> String {
    let mut out = format!("# {}\n", one_line(identity));
    for row in rows.iter().filter(|r| !r.struck) {
        out.push_str(&format!("- {}: {}", one_line(row.predicate.as_str()), one_line(&row.value)));
        if with_refs {
            let refs: Vec<String> = std::iter::once(&row.claim).chain(&row.sources).map(|k| code_span(&format!("{}/{}", k.table, hex(&k.key)))).collect();
            out.push_str(&format!(" ({})", refs.join(", ")));
        }
        out.push('\n');
    }
    out.push_str(COPY_LINE);
    out
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The bytes `hex` wrote; `None` for text that is not such.
pub(crate) fn unhex(hex: &str) -> Option<Vec<u8>> {
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect()
}

/// A hint, no expiry: the card is older than `stale_after_secs` (moments in milliseconds).
pub fn stale(made: Moment, now: Moment, stale_after_secs: i64) -> bool {
    let after_ms = u64::try_from(stale_after_secs.max(0)).unwrap_or(u64::MAX).saturating_mul(1000);
    now.0.saturating_sub(made.0) > after_ms
}
