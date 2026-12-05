//! The crypto policy of a vault: ONE Setting key, `vault.crypto_policy` (the encryption switch's design, version 2:
//! part 6 "Classes of capsule" and part 8 "The policy record, and the Setting it is"; the switch's piece 5).
//!
//! Here are the record ([`Policy`]; its one stored form is [`Policy::to_value`], read by [`Policy::read`]), revision
//! 1 ([`Policy::default_of_the_build`]: today's two parts in every class, so no stored byte changes), the key's
//! declaration ([`key`]) with what Secret supplies for it through Setting's seam ([`supplied_rules`]: the order of
//! two whole policies, [`no_wider`], and the check of every change, [`check`], which holds the eight conditions of
//! part 8), the class of a capsule ([`class_of`]) and the read that every seal to a public key is handed
//! ([`PolicyRead`]).
//!
//! All of it is pure functions over values. Secret sits below Setting and reads no row: the Gate reads the key and
//! hands its value and its standing to each seal. Nothing here holds a secret byte, opens anything or keeps a seal
//! that waits: a seal that must wait is answered as [`WaitsFor`], and the work that asked stays owed.

use crate::rule::{self, AlgorithmFacts, AlgorithmId, PartKind, Rule, Unreadable, entries, shape};
use crate::words;
use core_base::register::{Name, Refusal};
use core_decls::setting::{AbsentEnd, ChangeHook, ChangeSignature, ChangeSigner, CompareRule, KeyDecl, SuppliedRule, Value, ValueType};
use leaf_crypto::{SuiteId, SuiteKind};
use std::collections::BTreeMap;

/// The three classes of capsule, a closed list: kept for years, between your machines, to someone else. The leaf
/// holds the list with the byte each class is stamped as; a pack cannot add one.
pub use leaf_crypto::CapsuleClass;

/// The key: risky, at the vault only, the same on every machine; on restore the live vault's choice stands.
pub const KEY_CRYPTO_POLICY: Name = Name::new("vault.crypto_policy");
/// The name under which Secret supplies the key's order and its check ([`supplied_rules`]).
pub const POLICY_RULE: Name = Name::new("secret.crypto_policy_rule");
/// The kind of wait of work whose seal to a public key waits for the policy ([`WaitsFor`]). The key's change hook
/// clears it, so the commit that changes the policy wakes the work.
pub const WAIT_SEAL_FOR_POLICY: Name = Name::new("secret.seal_waits_for_policy");

/// Revision 1 is today's policy: its number, which is the object epoch of everything sealed so far, and its payload
/// cipher. What is sealed under a key of this machine uses no public key and reads no policy: it is written with
/// these two, as before the policy existed.
pub(crate) const REVISION_1: u64 = 1;
pub(crate) const REVISION_1_PAYLOAD_CIPHER: SuiteId = SuiteId::XCHACHA20POLY1305_V1;

const GRAMMAR: &str = "grammar";
const REVISION: &str = "revision";
const MARKS_SEEN: &str = "marks_seen";
const COUNTED_AS_NOTHING: &str = "counted_as_nothing";
const WITHDRAWN: &str = "withdrawn";
const CLASSES: &str = "classes";
const PAYLOAD_CIPHER: &str = "payload_cipher";
const SIGNED_AS: &str = "signed_as";
const CLOSES: &str = "closes";
/// Grammar 2's one entry beyond grammar 1: the capsules a close drops, by id (hex text of the stored id).
const DROPS: &str = "drops";
/// The policy's grammar 2: grammar 1 and a `drops` entry. A value writes it only when it names a drop, so every value
/// of grammar 1 keeps its bytes; a build that reads grammar 1 alone reads it as a higher grammar (revision and line).
pub const GRAMMAR_DROPS: i64 = 2;
const RULE: &str = "rule";
const WRITTEN: &str = "written";
const READ: &str = "read";
const LEAVING: &str = "leaving";
const LIST: &str = "list";
const FROM: &str = "from";
const TO: &str = "to";

/// The class of a capsule. The recipient's role in its signed key record decides first: `by_role` is the class that
/// role gives (a machine of the same Owner: between your machines; an escrow, a recovery root, the kit's root or a
/// host: kept for years; a key another party published: to someone else). A purpose or a pack's declaration
/// (`declared`) can raise a capsule to kept for years; it never lowers one and never moves one between the two other
/// classes.
pub fn class_of(by_role: CapsuleClass, declared: Option<CapsuleClass>) -> CapsuleClass {
    if declared == Some(CapsuleClass::KeptForYears) { CapsuleClass::KeptForYears } else { by_role }
}

/// [`class_of`] for a SEAL. `None` where the declaration conflicts with the recipient's role: it states a class
/// that is neither the role's nor the raise to "kept for years". [`class_of`] passes such a declaration over; a
/// seal refuses it (`secret.declared_class_conflicts`), so no capsule is written under another class than its
/// purpose or its pack declared.
pub fn class_for_seal(by_role: CapsuleClass, declared: Option<CapsuleClass>) -> Option<CapsuleClass> {
    let class = class_of(by_role, declared);
    declared.is_none_or(|declared| declared == class).then_some(class)
}

/// The class of a capsule that carries none (today's exchange `0x0101`), by its PURPOSE alone: the ONE fixed mapping
/// that the seal and every open use. It is this build's, and no caller hands a class to either door; a capsule's
/// authentication binds its purpose, so what a purpose maps to cannot be changed for a capsule that exists.
///
/// The mapping: EVERY purpose maps to "between your machines", because the one keystore that opens such a capsule
/// is a machine's of the same Owner (the three sealed today: `secret.world_key_wrap`, `secret.travelling_value`
/// and the hand-over's image for the next home). No purpose maps to "kept for years" or "to someone else": a
/// capsule of those classes, by its recipient's role or by what its purpose declares ([`class_of`]), is not
/// written in this form at all. Its seal waits for the list form, whose header carries the class under its
/// authentication.
pub fn unstamped_class(purpose: core_base::fingerprint::Purpose) -> CapsuleClass {
    unstamped_class_of(purpose.as_str())
}

/// [`unstamped_class`] by the purpose's name, for a stored row that names its purpose as text (a registration).
/// No registration, present, absent or changed, moves this class: nothing authenticates one.
pub(crate) fn unstamped_class_of(_purpose: &str) -> CapsuleClass {
    CapsuleClass::BetweenYourMachines
}

/// The exchange id the leaf writes a list as. Today's two parts are `0x0101`; every other list is the list form,
/// whose seal the leaf does not build yet (the switch's piece 3).
pub(crate) fn exchange_of(list: &[AlgorithmId]) -> Option<SuiteId> {
    let today = SuiteId::KEM_X25519_MLKEM1024_V1;
    (leaf_crypto::parts_of(today).ok()? == list).then_some(today)
}

/// A run of object epochs under one list: the single points (list, from) to (list, to).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub list: Vec<AlgorithmId>,
    pub from: u64,
    pub to: u64,
}

/// What the policy says for one class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassPolicy {
    pub rule: Rule,
    /// The one list a new capsule of the class is sealed to. It meets the rule.
    pub written: Vec<AlgorithmId>,
    /// What a reader accepts: each list meets the rule.
    pub read: Vec<Span>,
    /// What is still read only while it is wrapped again. Not empty means: the window is open.
    pub leaving: Vec<Span>,
}

/// The cipher of a capsule's payload: a pick, not a list of parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayloadCipher {
    pub written: SuiteId,
    pub read: Vec<SuiteId>,
}

/// How an act that lets points leave the coverage says it closes the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Close {
    /// Every machine of the roster acknowledged the window, or was removed. The acknowledgements are acts among the
    /// close's ancestors; until the check is handed them, no point leaves under this close.
    Acknowledged,
    /// The Owner's "close anyway", marked as such.
    Anyway,
}

impl Close {
    const fn name(self) -> &'static str {
        match self {
            Close::Acknowledged => "acknowledged",
            Close::Anyway => "anyway",
        }
    }
}

/// Part 8's record: the value of [`KEY_CRYPTO_POLICY`]. The act before is named by the signed act that carries the
/// value (the heads it saw), so the record repeats no digest of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    /// 1 is the declared default. The revision is the object epoch of everything sealed under it.
    pub revision: u64,
    /// The number of the mark list when this was made: a record, never an input to a check.
    pub marks_seen: u64,
    /// Algorithms every rule line skips. They still take part in every capsule that names them.
    pub counted_as_nothing: Vec<AlgorithmId>,
    /// Algorithms no written list and no list under "read" may name.
    pub withdrawn: Vec<AlgorithmId>,
    /// In the order of [`CapsuleClass::ALL`].
    pub classes: [ClassPolicy; 3],
    pub payload_cipher: PayloadCipher,
    /// The signature line of an act on this policy: the lowest format of the core's signature the NEXT act must
    /// carry. Revision 1 states today's, format 1. The rule and the list per use are the switch's piece 11.
    pub signed_as: u8,
    /// Stated only by the act that closes a window.
    pub closes: Option<Close>,
    /// Stated only beside `closes` (grammar 2): the capsules the close drops, the Owner's screen's list, so the SIGNED
    /// record names them. Empty in grammar 1: an old record names no drop.
    pub drops: Vec<core_base::fingerprint::Id>,
}

fn whole(map: &BTreeMap<String, Value>, entry: &str, least: i64) -> Result<u64, Unreadable> {
    let number = map.get(entry).and_then(Value::as_int).filter(|n| *n >= least);
    number.map(|n| n as u64).ok_or_else(|| shape(format!("{entry} is a whole number of at least {least}")))
}

fn list<'v>(map: &'v BTreeMap<String, Value>, entry: &str) -> Result<&'v [Value], Unreadable> {
    map.get(entry).and_then(Value::as_list).ok_or_else(|| shape(format!("{entry} is a list")))
}

/// The ids of grammar 2's `drops`: a list, not empty, of the hex text of stored ids in rising order, none twice (the
/// one way [`Policy::to_value`] writes them).
fn dropped_ids(stored: &Value) -> Result<Vec<core_base::fingerprint::Id>, Unreadable> {
    let texts = stored.as_list().filter(|texts| !texts.is_empty()).ok_or_else(|| shape("drops is a list of ids, not empty"))?;
    let mut ids = Vec::with_capacity(texts.len());
    let mut before: Option<&str> = None;
    for text in texts {
        let text = match text {
            Value::Text(text) if before.is_none_or(|b| b < text.as_str()) => text.as_str(),
            _ => return Err(shape("drops holds hex ids in rising order, none twice")),
        };
        let id = core_base::hex::decode_vec(text).and_then(|bytes| core_base::fingerprint::Id::from_stored(&bytes));
        ids.push(id.ok_or_else(|| shape("drops holds stored ids"))?);
        before = Some(text);
    }
    Ok(ids)
}

fn id_of(stored: &Value) -> Option<u16> {
    stored.as_int().and_then(|n| u16::try_from(n).ok())
}

/// The one walk over ids as stored, on the borrowed values, and it gives no list: no more than `most`; whole
/// numbers of two bytes in rising order, none twice; each one passing `each`. It ends at the first fault.
fn checked_ids(stored: &[Value], most: usize, what: &str, each: &dyn Fn(u16) -> Result<(), Unreadable>) -> Result<(), Unreadable> {
    if stored.len() > most {
        return Err(shape(format!("{what} names more ids than the {most} there can be")));
    }
    let mut before = None;
    for value in stored {
        let id = id_of(value).ok_or_else(|| shape(format!("{what} holds ids of two bytes")))?;
        if before.is_some_and(|before| before >= id) {
            return Err(shape(format!("{what} names its ids in rising order, none twice")));
        }
        each(id)?;
        before = Some(id);
    }
    Ok(())
}

/// A list of algorithms as stored, judged on the borrowed values; nothing is collected. No more than `most` (for a
/// list of parts, what one capsule carries, the same in every build), every value an id of two bytes, and then
/// the ONE check of a list of ids, the one a list handed to a rule passes ([`rule::check_ids`]): the same faults
/// in the same priority.
fn checked_algorithms(stored: &[Value], most: usize, what: &str, catalogue: &[AlgorithmFacts]) -> Result<(), Unreadable> {
    if stored.len() > most {
        return Err(shape(format!("{what} names more ids than the {most} there can be")));
    }
    if stored.iter().any(|value| id_of(value).is_none()) {
        return Err(shape(format!("{what} holds ids of two bytes")));
    }
    rule::check_ids(stored.iter().filter_map(id_of).map(AlgorithmId), catalogue)
}

/// The ids of a list that [`checked_algorithms`] passed, collected once; nothing is judged here.
fn collected(stored: &[Value]) -> Vec<AlgorithmId> {
    stored.iter().filter_map(id_of).map(AlgorithmId).collect()
}

fn ids_value(ids: impl Iterator<Item = u16>) -> Value {
    Value::List(ids.map(|id| Value::Int(id.into())).collect())
}

fn algorithms_value(list: &[AlgorithmId]) -> Value {
    ids_value(list.iter().map(|id| id.0))
}

fn map_of<const N: usize>(entries: [(&str, Value); N]) -> Value {
    Value::Map(entries.into_iter().map(|(entry, value)| (entry.to_string(), value)).collect())
}

impl Span {
    fn to_value(&self) -> Value {
        map_of([(LIST, algorithms_value(&self.list)), (FROM, Value::Int(self.from as i64)), (TO, Value::Int(self.to as i64))])
    }

    /// What [`Span::read`] reads, judged on the borrowed value: its stored list, its two epochs. Nothing is collected.
    fn check<'v>(value: &'v Value, catalogue: &[AlgorithmFacts]) -> Result<(&'v [Value], u64, u64), Unreadable> {
        let map = entries(value, &[LIST, FROM, TO], "a span")?;
        let stored = list(map, LIST)?;
        checked_algorithms(stored, leaf_crypto::MAX_PARTS, "a span's list", catalogue)?;
        let (from, to) = (whole(map, FROM, 1)?, whole(map, TO, 1)?);
        if from > to { Err(shape("a span's epochs rise")) } else { Ok((stored, from, to)) }
    }

    /// Collects a span that [`Span::check`] passed: its fields are read again and judged no second time.
    fn read(value: &Value) -> Result<Span, Unreadable> {
        let map = entries(value, &[LIST, FROM, TO], "a span")?;
        Ok(Span { list: collected(list(map, LIST)?), from: whole(map, FROM, 1)?, to: whole(map, TO, 1)? })
    }
}

/// Spans in their one stored order: the order of their stored values, none twice.
fn spans_value(spans: &[Span]) -> Value {
    let mut stored: Vec<Value> = spans.iter().map(Span::to_value).collect();
    stored.sort();
    stored.dedup();
    Value::List(stored)
}

/// Stored spans judged on the borrowed values, each ONCE: their one order, then every span ([`Span::check`]).
/// Nothing is collected. `last_epoch` is raised to the last object epoch any of them names.
fn checked_spans(stored: &[Value], catalogue: &[AlgorithmFacts], last_epoch: &mut u64) -> Result<(), Unreadable> {
    if !stored.windows(2).all(|pair| pair[0] < pair[1]) {
        return Err(shape("spans stand in the order of their stored values, none twice"));
    }
    stored.iter().try_for_each(|span| Span::check(span, catalogue).map(|(_, _, to)| *last_epoch = (*last_epoch).max(to)))
}

impl ClassPolicy {
    fn to_value(&self) -> Value {
        map_of([(RULE, self.rule.to_value()), (WRITTEN, algorithms_value(&self.written)), (READ, spans_value(&self.read)), (LEAVING, spans_value(&self.leaving))])
    }

    /// A stored class judged whole on the borrowed value: its rule ([`Rule::check`]), its written list, its spans
    /// under "read" and "leaving". Nothing is collected or built, the rule's lines neither; `last_epoch` is
    /// raised to the last object epoch a span of the class names. [`Policy::read`] asks this of all three
    /// classes before it builds a rule or collects a list of any of them ([`ClassPolicy::collect`]).
    fn check(value: &Value, catalogue: &[AlgorithmFacts], last_epoch: &mut u64) -> Result<(), Unreadable> {
        let map = entries(value, &[RULE, WRITTEN, READ, LEAVING], "a class")?;
        // Only the policy's own grammar says that a later build wrote the value ([`check`]). A rule of another
        // grammar inside a policy of this one is malformed: no build writes it.
        Rule::check(map.get(RULE).ok_or_else(|| shape("a class states its rule"))?, catalogue).map_err(|unreadable| match unreadable {
            Unreadable::GrammarVersion(version) => shape(format!("a class's rule states grammar {version} inside a policy of grammar {}", rule::GRAMMAR_V1)),
            other => other,
        })?;
        checked_algorithms(list(map, WRITTEN)?, leaf_crypto::MAX_PARTS, "a written list", catalogue)?;
        checked_spans(list(map, READ)?, catalogue, last_epoch)?;
        checked_spans(list(map, LEAVING)?, catalogue, last_epoch)?;
        Ok(())
    }

    /// Builds the rule and collects the lists of a class that [`ClassPolicy::check`] passed.
    fn collect(value: &Value, catalogue: &[AlgorithmFacts]) -> Result<ClassPolicy, Unreadable> {
        let map = entries(value, &[RULE, WRITTEN, READ, LEAVING], "a class")?;
        let spans = |entry| list(map, entry)?.iter().map(Span::read).collect::<Result<Vec<Span>, Unreadable>>();
        let rule = Rule::read(map.get(RULE).ok_or_else(|| shape("a class states its rule"))?, catalogue)?;
        Ok(ClassPolicy { rule, written: collected(list(map, WRITTEN)?), read: spans(READ)?, leaving: spans(LEAVING)? })
    }

    /// Every span of the class's coverage: "read" and "leaving" together.
    fn coverage(&self) -> impl Iterator<Item = &Span> {
        self.read.iter().chain(&self.leaving)
    }
}

/// True when every point (list, from) to (list, to) lies under one of `spans`.
fn covered<'s>(list: &[AlgorithmId], from: u64, to: u64, spans: impl Iterator<Item = &'s Span>) -> bool {
    let mut runs: Vec<(u64, u64)> = spans.filter(|span| span.list == list).map(|span| (span.from, span.to)).collect();
    runs.sort_unstable();
    let mut next = from;
    for (run_from, run_to) in runs {
        if run_from > next {
            break;
        }
        if run_to >= to {
            return true;
        }
        next = next.max(run_to + 1);
    }
    false
}

fn is_superset(more: &[AlgorithmId], fewer: &[AlgorithmId]) -> bool {
    fewer.iter().all(|id| more.contains(id))
}

fn refused(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, format!("{}; the act on {KEY_CRYPTO_POLICY} does not count", why.into()))
}

impl Policy {
    /// The next revision that changes nothing: one revision higher, no close, and every class reads its written list
    /// at the new epoch too (the span that ended at this revision goes on, or a new one starts). What it can NOT
    /// reach: an act or a row; it makes a value that an act may state.
    pub fn next_revision(&self) -> Policy {
        let mut after = Policy { revision: self.revision + 1, closes: None, drops: Vec::new(), ..self.clone() };
        for class in &mut after.classes {
            match class.read.iter_mut().find(|span| span.list == class.written && span.to == self.revision) {
                Some(span) => span.to = after.revision,
                None => class.read.push(Span { list: class.written.clone(), from: after.revision, to: after.revision }),
            }
        }
        after
    }

    /// Revision 1, the declared default: today's rule and today's two parts (X25519, ML-KEM-1024) in every class,
    /// today's payload cipher, today's signature format. No other algorithm of the catalogue is in it.
    pub fn default_of_the_build() -> Policy {
        let list = rule::DEFAULT_LIST.to_vec();
        let class = || ClassPolicy { rule: Rule::default_of_the_build(), written: list.clone(), read: vec![Span { list: list.clone(), from: REVISION_1, to: REVISION_1 }], leaving: Vec::new() };
        Policy {
            revision: REVISION_1,
            marks_seen: 0,
            counted_as_nothing: Vec::new(),
            withdrawn: Vec::new(),
            classes: [class(), class(), class()],
            payload_cipher: PayloadCipher { written: REVISION_1_PAYLOAD_CIPHER, read: vec![REVISION_1_PAYLOAD_CIPHER] },
            signed_as: crate::SIGNATURE_FORMAT,
            closes: None,
            drops: Vec::new(),
        }
    }

    /// What the policy says for `class`.
    pub fn class(&self, class: CapsuleClass) -> &ClassPolicy {
        &self.classes[class as usize - 1]
    }

    /// The stored form: the value of the Setting. A map of the grammar's version, the revision, the marks seen, the
    /// two lists of algorithm ids, the three classes by their stored names (each its rule, its written list and
    /// its spans under `read` and `leaving`), the payload cipher, the signature format, and `closes` where the act
    /// closes a window.
    pub fn to_value(&self) -> Value {
        let classes = CapsuleClass::ALL.into_iter().zip(&self.classes).map(|(class, held)| (class.name().to_string(), held.to_value()));
        let cipher = map_of([(WRITTEN, Value::Int(self.payload_cipher.written.0.into())), (READ, ids_value(self.payload_cipher.read.iter().map(|id| id.0)))]);
        let mut map = BTreeMap::from([
            (GRAMMAR.to_string(), Value::Int(rule::GRAMMAR_V1)),
            (REVISION.to_string(), Value::Int(self.revision as i64)),
            (MARKS_SEEN.to_string(), Value::Int(self.marks_seen as i64)),
            (COUNTED_AS_NOTHING.to_string(), algorithms_value(&self.counted_as_nothing)),
            (WITHDRAWN.to_string(), algorithms_value(&self.withdrawn)),
            (CLASSES.to_string(), Value::Map(classes.collect())),
            (PAYLOAD_CIPHER.to_string(), cipher),
            (SIGNED_AS.to_string(), Value::Int(self.signed_as.into())),
        ]);
        if let Some(close) = self.closes {
            map.insert(CLOSES.to_string(), Value::Name(Name::new(close.name())));
        }
        if !self.drops.is_empty() {
            let mut drops: Vec<String> = self.drops.iter().map(core_base::fingerprint::Id::to_hex).collect();
            drops.sort();
            drops.dedup();
            map.insert(GRAMMAR.to_string(), Value::Int(GRAMMAR_DROPS));
            map.insert(DROPS.to_string(), Value::List(drops.into_iter().map(Value::Text).collect()));
        }
        Value::Map(map)
    }

    /// Reads a policy back from its value. The grammar's version is read first: under a version this build does
    /// not know, nothing else is looked at. Then only the one way [`Policy::to_value`] writes a policy is taken: no
    /// other entry, every list in its one order, every algorithm a row of the catalogue, no epoch past the
    /// record's own revision. `Value::Absent` is no policy: it is unreadable, which is "seal to no public key".
    pub fn read(value: &Value, catalogue: &[AlgorithmFacts]) -> Result<Policy, Unreadable> {
        let map = value.as_map().ok_or_else(|| shape("a policy is a map"))?;
        let grammar = match map.get(GRAMMAR).map(Value::as_int) {
            Some(Some(version @ (rule::GRAMMAR_V1 | GRAMMAR_DROPS))) => version,
            Some(Some(other)) => return Err(Unreadable::GrammarVersion(other)),
            _ => return Err(shape("a policy states its grammar version as a whole number")),
        };
        let allowed: &[&str] = match grammar {
            GRAMMAR_DROPS => &[GRAMMAR, REVISION, MARKS_SEEN, COUNTED_AS_NOTHING, WITHDRAWN, CLASSES, PAYLOAD_CIPHER, SIGNED_AS, CLOSES, DROPS],
            _ => &[GRAMMAR, REVISION, MARKS_SEEN, COUNTED_AS_NOTHING, WITHDRAWN, CLASSES, PAYLOAD_CIPHER, SIGNED_AS, CLOSES],
        };
        // Of grammar 2 this build reads the one form it writes, grammar 1 and `drops`; a value of grammar 2 with any
        // other entry, or with no `drops`, is of a grammar this build does not know (read as every grammar is kept).
        let map = match entries(value, allowed, "a policy") {
            Err(_) if grammar == GRAMMAR_DROPS => return Err(Unreadable::GrammarVersion(grammar)),
            other => other?,
        };
        let drops = match (grammar, map.get(DROPS)) {
            (GRAMMAR_DROPS, Some(stored)) => dropped_ids(stored)?,
            (GRAMMAR_DROPS, None) => return Err(Unreadable::GrammarVersion(grammar)),
            _ => Vec::new(),
        };
        let names = CapsuleClass::ALL.map(CapsuleClass::name);
        let classes = entries(map.get(CLASSES).ok_or_else(|| shape("a policy states its three classes"))?, &names, "the classes")?;
        let class = |name: &str| classes.get(name).ok_or_else(|| shape(format!("a policy states the class {name}")));
        let cipher = entries(map.get(PAYLOAD_CIPHER).ok_or_else(|| shape("a policy states its payload cipher"))?, &[WRITTEN, READ], "the payload cipher")?;
        // One walk over the borrowed ids asks each cipher as it comes; they are collected after the walk passed.
        let known = |id: u16| if leaf_crypto::suite_table().iter().any(|suite| suite.id.0 == id && suite.kind == SuiteKind::Aead) { Ok(()) } else { Err(Unreadable::UnknownCipher(id)) };
        let ciphers = list(cipher, READ)?;
        checked_ids(ciphers, leaf_crypto::suite_table().len(), "the payload ciphers read", &known)?;
        let written = u16::try_from(whole(cipher, WRITTEN, 1)?).map_err(|_| shape("a payload cipher is an id of two bytes"))?;
        known(written)?;
        let closes = match map.get(CLOSES).map(|close| close.as_name().map(Name::as_str)) {
            None => None,
            Some(Some(name)) => Some([Close::Acknowledged, Close::Anyway].into_iter().find(|close| close.name() == name).ok_or_else(|| shape("a close is acknowledged or anyway"))?),
            Some(None) => return Err(shape("a close is a name")),
        };
        if !drops.is_empty() && closes.is_none() {
            return Err(shape("a policy names drops only beside the close that makes them"));
        }
        // THE PREFLIGHT, on the borrowed values, in the order the faults always came: every list of the policy and
        // of all three classes is judged, and every object epoch held against the record's revision, BEFORE a
        // list of any class is collected. A fault in the last class leaves no list of an earlier one made.
        let (revision, marks_seen) = (whole(map, REVISION, 1)?, whole(map, MARKS_SEEN, 0)?);
        let (nothing, withdrawn) = (list(map, COUNTED_AS_NOTHING), list(map, WITHDRAWN));
        checked_algorithms(nothing.clone()?, catalogue.len(), "counted as nothing", catalogue)?;
        checked_algorithms(withdrawn.clone()?, catalogue.len(), "withdrawn", catalogue)?;
        let stored = [class(names[0])?, class(names[1])?, class(names[2])?];
        let mut last_epoch = 0;
        stored.iter().try_for_each(|class| ClassPolicy::check(class, catalogue, &mut last_epoch))?;
        let signed_as = u8::try_from(whole(map, SIGNED_AS, 1)?).map_err(|_| shape("a signature format is one byte"))?;
        if last_epoch > revision {
            return Err(shape("an object epoch is a revision that was: none lies past the record's own"));
        }
        Ok(Policy {
            revision,
            marks_seen,
            counted_as_nothing: collected(nothing?),
            withdrawn: collected(withdrawn?),
            classes: [ClassPolicy::collect(stored[0], catalogue)?, ClassPolicy::collect(stored[1], catalogue)?, ClassPolicy::collect(stored[2], catalogue)?],
            payload_cipher: PayloadCipher { written: SuiteId(written), read: ciphers.iter().filter_map(id_of).map(SuiteId).collect() },
            signed_as,
            closes,
            drops,
        })
    }

    /// The order of two whole policies: true only when, in every class, this rule is at least as strict as the
    /// other's, and this policy counts as nothing and withdraws everything the other does. Then every list that
    /// meets this policy in a class meets the other in it. The written lists, the spans, the payload cipher and the
    /// signature line are not in the order: their limits are the conditions of [`check`].
    pub fn at_least_as_strict_as(&self, other: &Policy) -> bool {
        self.classes.iter().zip(&other.classes).all(|(mine, theirs)| mine.rule.at_least_as_strict_as(&theirs.rule))
            && is_superset(&self.counted_as_nothing, &other.counted_as_nothing)
            && is_superset(&self.withdrawn, &other.withdrawn)
    }

    /// Conditions 3 and 4 of part 8, which a policy meets or fails by itself. In every class, also one with no
    /// capsule: the written list meets the rule, names no withdrawn algorithm, and names a shared-secret part only
    /// in the class between your machines; so does every list under "read"; and "read" holds the written list at
    /// this revision's own epoch, so that what is sealed now can be opened. The payload cipher written is read.
    fn stands_alone(&self, catalogue: &[AlgorithmFacts]) -> Result<(), Refusal> {
        for (class, held) in CapsuleClass::ALL.into_iter().zip(&self.classes) {
            let shared = |id: &AlgorithmId| catalogue.iter().any(|part| part.id == *id && part.kind == PartKind::SharedSecret);
            let fails = |list: &[AlgorithmId]| {
                !held.rule.meets(list, &self.counted_as_nothing, catalogue).unwrap_or(false)
                    || list.iter().any(|id| self.withdrawn.contains(id) || (class != CapsuleClass::BetweenYourMachines && shared(id)))
            };
            if fails(&held.written) || held.read.iter().any(|span| fails(&span.list)) {
                let why = "the written list or a list under \"read\" fails the class's rule (\"{rule}\"), names a withdrawn algorithm, or names a shared-secret part outside the class between your machines";
                return Err(refused(words::POLICY_LIST_FAILS, format!("{}: {}", class.name(), why.replace("{rule}", &held.rule.to_string()))));
            }
            if !covered(&held.written, self.revision, self.revision, held.read.iter()) {
                return Err(refused(words::POLICY_WRITTEN_NOT_READ, format!("{}: \"read\" does not hold the written list at this revision's own epoch, {}", class.name(), self.revision)));
            }
        }
        if !self.payload_cipher.read.contains(&self.payload_cipher.written) {
            return Err(refused(words::POLICY_WRITTEN_NOT_READ, "the payload cipher written is not among those read"));
        }
        Ok(())
    }

    /// Conditions 5 to 8 of part 8, against the head this record keeps. `heads` are all the heads the act saw (one,
    /// or the two or more of a fork it ends): a point that any of them covers may stay. In the act that ends a fork,
    /// whatever ANY head counted as nothing or withdrew and this act does not is lifted, and conditions 7 and 8 are
    /// judged against EVERY head (the switch review's fork-end MED): keeping the looser head drops no stricter one.
    fn follows(&self, kept: &Policy, heads: &[Policy], by_owner: bool) -> Result<(), Refusal> {
        let lifts = heads.iter().any(|head| !is_superset(&self.counted_as_nothing, &head.counted_as_nothing) || !is_superset(&self.withdrawn, &head.withdrawn));
        for (at, class) in CapsuleClass::ALL.into_iter().enumerate() {
            let (new, old, name) = (&self.classes[at], &kept.classes[at], class.name());
            // 5. Apart from the one new point (the written list at this revision), the coverage is a subset of the
            // coverage before: a point that left never returns, through "read" or through "leaving".
            for (span, under_read) in new.read.iter().map(|span| (span, true)).chain(new.leaving.iter().map(|span| (span, false))) {
                let own_point = under_read && span.list == new.written && span.to == self.revision;
                let to = if own_point { span.to - 1 } else { span.to };
                if span.from <= to && !covered(&span.list, span.from, to, heads.iter().flat_map(|head| head.classes[at].coverage())) {
                    let why = format!("{name}: a point that the revision before did not cover (a list at epochs {} to {to}) stands under \"read\" or \"leaving\"; a point that left never returns", span.from);
                    return Err(refused(words::POLICY_POINT_RETURNS, why));
                }
            }
            // 6. Points leave the coverage only from "leaving", and only in an act that closes the window. A close
            // that says every machine acknowledged rests on acts among its ancestors, which this check is not
            // handed (the switch's piece 9 hands them): until then it lets no point leave, and "anyway" does.
            let stays = |span: &Span| covered(&span.list, span.from, span.to, new.coverage());
            if !old.read.iter().all(stays) || (self.closes != Some(Close::Anyway) && !old.leaving.iter().all(stays)) {
                return Err(refused(words::POLICY_LEAVES_WITHOUT_CLOSE, format!("{name}: a point leaves the coverage only from \"leaving\", in an act that closes the window; the machines' acknowledgements cannot be proved to this build yet, so the close that counts is the Owner's \"closes: anyway\"")));
            }
            // 7. An act that lifts is made for that purpose: against every head it saw.
            let changes = |head: &Policy| new.rule != head.classes[at].rule || new.written != head.classes[at].written || new.leaving != head.classes[at].leaving;
            if lifts && heads.iter().any(changes) {
                return Err(refused(words::POLICY_LIFT_NOT_THE_OWNERS_ALONE, format!("{name}: an act that takes an algorithm off \"counted as nothing\" or \"withdrawn\" changes nothing else")));
            }
            // 8. Under a Grant a rule only becomes stricter and a written list only gains parts: against every head it saw.
            let tightens = |head: &Policy| new.rule.at_least_as_strict_as(&head.classes[at].rule) && is_superset(&new.written, &head.classes[at].written);
            if !by_owner && !heads.iter().all(tightens) {
                return Err(refused(words::POLICY_GRANT_ONLY_TIGHTENS, format!("{name}: under a Grant a rule only becomes stricter and no part leaves a written list; the Owner's own act may do either")));
            }
        }
        let same_lines = heads.iter().all(|head| self.payload_cipher == head.payload_cipher && self.signed_as == head.signed_as);
        if lifts {
            let only_lifts = heads.iter().all(|head| is_superset(&head.counted_as_nothing, &self.counted_as_nothing) && is_superset(&head.withdrawn, &self.withdrawn)) && same_lines && self.closes.is_none();
            if !by_owner || !only_lifts {
                return Err(refused(words::POLICY_LIFT_NOT_THE_OWNERS_ALONE, "an algorithm leaves \"counted as nothing\" or \"withdrawn\" only in an act of the Owner alone that changes nothing else"));
            }
        }
        // A close under a Grant is one "whose conditions hold": the acknowledgements of every machine. They are acts
        // among the close's ancestors, which a function of two values is not handed (the switch's piece 9 hands
        // them). Until then no close counts under a Grant, acknowledged or anyway.
        if !by_owner && !(heads.iter().all(|head| self.withdrawn == head.withdrawn) && same_lines && self.closes.is_none()) {
            return Err(refused(words::POLICY_GRANT_ONLY_TIGHTENS, "under a Grant an act withdraws nothing, changes neither the payload cipher nor the signature line, and closes no window; the Owner's own act may"));
        }
        Ok(())
    }
}

/// The check of every change of the policy (Setting's seam 2): the eight conditions of part 8, each a pure function
/// of the values the change replaces, the value it writes and who signed. Two machines of one build answer alike.
/// Two builds answer alike too, or the older one stops sealing: a value that a later build wrote (its grammar's
/// version is above this build's) is judged here by the fields every grammar keeps and by nothing else
/// ([`across_grammars`]). Where those hold the act counts, whoever signed it, and its value is unreadable here: the
/// strictest end, under which this build seals to no public key and opens no capsule. A build that reads the value
/// judges the act in full. Every other value this build cannot read is malformed and counts on no build.
///
/// After the eight conditions, the signature line itself: an act that asks the NEXT act for a signature format this
/// build does not make is refused, whoever signed it, because this build could sign no act after it (the second
/// format arrives with the switch's piece 11). The refusal says which format this build makes.
pub fn check(before: &[Value], after: Option<&Value>, signer: ChangeSigner) -> Result<(), Refusal> {
    conditions(before, after, signer, crate::SIGNATURE_FORMAT)?;
    line_made(after, crate::SIGNATURE_FORMAT)
}

/// The supplied check of a Gate that judges every act on the policy by its OWN signature ([`signed_at_least`] with the
/// verdict against the signer's pins, in the fold): the eight conditions but condition 2, which needs that verdict,
/// and the line an act asks of the next act may be any format this build makes, 1 or 2. Handed to Setting in place
/// of [`check`] only together with that verdict check: alone it would let an act lower the line for itself.
pub fn check_line_by_verdict(before: &[Value], after: Option<&Value>, signer: ChangeSigner) -> Result<(), Refusal> {
    conditions(before, after, signer, u8::MAX)?;
    line_made(after, crate::SIGNATURE_FORMAT_DUAL)
}

/// The check Setting hands an act whose own signature the fold judged (`SuppliedRule::check_signed`): all eight
/// conditions, condition 2 by the line the act's signature meets ([`line_met`]) against the values the act
/// REPLACED, which Setting works out again at every fold; and the line an act asks of the next act may be any format
/// this build makes, 1 or 2. What it can NOT reach: the act, a key or a row; it trusts the line it is handed.
pub fn check_at_line(before: &[Value], after: Option<&Value>, signed: ChangeSignature) -> Result<(), Refusal> {
    conditions(before, after, signed.signer, signed.format)?;
    line_made(after, crate::SIGNATURE_FORMAT_DUAL)?;
    line_met_by_itself(after, signed.format)
}

/// Nobody raises a line they cannot themselves meet (the switch review, its first HIGH): an act that asks the NEXT
/// act on the policy for a signature line above the line its OWN signature meets (`met`, [`line_met`]) is refused,
/// whoever signed it. Without it a format-1 act could ask format 2 and leave its signer, and every Owner with no
/// pins, unable to sign any act on the policy after it. Read from the fields every grammar keeps.
pub fn line_met_by_itself(after: Option<&Value>, met: u8) -> Result<(), Refusal> {
    match after.and_then(kept_fields) {
        Some((_, asked)) if asked > met => {
            let why = format!("the act asks the next act for signature format {asked} and its own signature meets format {met}: nobody raises a line they cannot themselves meet");
            Err(refused(words::POLICY_LINE_ABOVE_ITS_OWN, why))
        }
        _ => Ok(()),
    }
}

/// THE GATE ON THE RAISE (the switch's join, run 10): an act whose `written` values ask the next act on the policy for
/// a signature line above format 1 is refused while the build does not allow the raise (`allowed`, the host's option
/// `line_raise_allowed`, off by default): a verifier needs a second key's pins through a path an attacker does not
/// control, and those are not built yet. Read from the fields every grammar keeps, so a value of a later grammar is held
/// to it too; a value no grammar's fields read asks no line here (Setting's check refuses it). The signer asks it before
/// it signs and the fold asks it first for every act on the policy, wherever the act was signed and however it came.
/// What it can NOT reach: an act, a key or a row.
pub fn line_raise_built(written: &[Value], allowed: bool) -> Result<(), Refusal> {
    match written.iter().filter_map(line_asked).max() {
        Some(asked) if asked > crate::SIGNATURE_FORMAT && !allowed => {
            let why = format!("the act asks the next act on the policy for signature format {asked}; this build allows no raise of the line above format 1: the pins of a second key are not built yet");
            Err(refused(words::POLICY_LINE_RAISE_NOT_BUILT, why))
        }
        _ => Ok(()),
    }
}

/// The revision `value` states, read from the fields every grammar keeps; `None` for a value no grammar's fields read.
pub fn revision_of(value: &Value) -> Option<u64> {
    kept_fields(value).map(|(revision, _)| revision)
}

/// The signature line `value` asks of the next act on the policy, read from the fields every grammar keeps; `None`
/// for a value no grammar's fields read (a clear, the absent value, a malformed one).
pub fn line_asked(value: &Value) -> Option<u8> {
    kept_fields(value).map(|(_, line)| line)
}

/// The signature line an act's OWN signature meets for an act on the policy: format 2 (or above) for a dual record
/// that meets the rule of acts on this policy ([`crate::SignatureUse::PolicyAct`]: classical and hash-based), 1 for
/// any other signature that verifies (a legacy format-1 mark, a dual record below the rule), 0 for none.
pub fn line_met(verdict: crate::SignatureVerdict) -> u8 {
    match verdict.format() {
        Some(format) if format >= crate::SIGNATURE_FORMAT_DUAL && verdict.meets(crate::rule_of(crate::SignatureUse::PolicyAct)) => format,
        Some(_) => crate::SIGNATURE_FORMAT,
        None => 0,
    }
}

/// Refuses an act that asks the NEXT act for a signature format above `made`, the highest this build signs: this
/// build could sign no act after it. Read from the fields every grammar keeps, so a later build's line is held to too.
fn line_made(after: Option<&Value>, made: u8) -> Result<(), Refusal> {
    match after.and_then(kept_fields) {
        Some((_, asked)) if asked > made => {
            let why = format!("the act asks the next act for signature format {asked}; this build makes format {made} at most and could sign no act after it");
            Err(refused(words::POLICY_SIGNATURE_FORMAT_NOT_MADE, why))
        }
        _ => Ok(()),
    }
}

/// The eight conditions of part 8 ([`check`]); `carried` is the signature format of the act judged.
fn conditions(before: &[Value], after: Option<&Value>, signer: ChangeSigner, carried: u8) -> Result<(), Refusal> {
    let catalogue = &rule::catalogue_facts();
    let by_owner = signer == ChangeSigner::Owner;
    let Some(after) = after else {
        return Err(refused(words::POLICY_UNREADABLE, "a clear would bring revision 1 back; an act states the whole policy at the next revision"));
    };
    let new = match Policy::read(after, catalogue) {
        Ok(new) => new,
        // A later build's value: only a grammar version above this build's makes it one. Every other value this
        // build cannot read is malformed, in the grammar it reads or in none, and counts for no signer.
        Err(Unreadable::GrammarVersion(version)) if version > rule::GRAMMAR_V1 => return across_grammars(before, after, by_owner, carried, catalogue),
        Err(unreadable) => return Err(refused(words::POLICY_UNREADABLE, unreadable.to_string())),
    };
    new.stands_alone(catalogue)?;
    let default = Policy::default_of_the_build();
    let heads = match before.iter().map(|value| Policy::read(value, catalogue)).collect::<Result<Vec<Policy>, Unreadable>>() {
        Ok(heads) if !heads.is_empty() => heads,
        // The place held no value of its own: revision 1 stood there, and stating it again changes nothing.
        Ok(_) if new == default => return Ok(()),
        // The first act on the place follows revision 1, the declared default, the Owner's as every other.
        Ok(_) => vec![default],
        // A head this build cannot read: only the Owner's act follows it, stating the whole policy at the next revision.
        Err(_) => return across_grammars(before, after, by_owner, carried, catalogue),
    };
    // 1. One revision higher than the act in force; a fork is ended only by the Owner, one higher than the higher.
    let highest = heads.iter().map(|head| head.revision).max().unwrap_or(REVISION_1);
    if new.revision != highest + 1 || (heads.len() > 1 && !by_owner) {
        let why = format!("an act on the policy is one revision higher than the one in force ({highest}), and only an act of the Owner's ends a fork; this one states revision {}", new.revision);
        return Err(refused(words::POLICY_NOT_NEXT, why));
    }
    signed_as_asked(heads.iter().map(|head| head.signed_as), carried)?;
    // 5 to 8, against the head the act keeps: the first refusal is told when it keeps none.
    let mut first = None;
    for kept in &heads {
        match new.follows(kept, &heads, by_owner) {
            Ok(()) => return Ok(()),
            Err(refusal) => first = first.or(Some(refusal)),
        }
    }
    Err(first.expect("the act saw at least one head"))
}

/// Condition 2. Signed as the revision BEFORE it asks: no act lowers the bar for itself. `carried` is the act's format.
fn signed_as_asked(asked: impl Iterator<Item = u8>, carried: u8) -> Result<(), Refusal> {
    match asked.max().filter(|asked| *asked > carried) {
        Some(asked) => Err(refused(words::POLICY_SIGNED_BELOW, format!("the revision before asks for signature format {asked} on the next act; this act carries format {carried}"))),
        None => Ok(()),
    }
}

/// Condition 2 with the act's OWN signature (drill step 10 (iii)): an act on the policy is refused when the verdict
/// of its signature is below the signature line that the revision BEFORE it states (the highest of the heads it
/// follows; revision 1 where the place holds none), whoever signed it. A line of format 2 is met only by a dual
/// record that meets the rule of acts on this policy ([`crate::SignatureUse::PolicyAct`]: classical and
/// hash-based); a legacy format-1 mark never meets it. The act's own value plays no part, so an act that lowers the
/// line is judged by the line it lowers. A head no grammar's fields read (an unreadable value, a clear, the absent
/// value) never falls to the default format: as the key's absent end is its strictest, it asks the strictest line
/// this build makes, format 2 of the policy's rule, so only a dual record of that rule states the policy after it.
pub fn signed_at_least(before: &[Value], verdict: crate::SignatureVerdict) -> Result<(), Refusal> {
    let line_of = |head: &Value| kept_fields(head).map_or(crate::SIGNATURE_FORMAT_DUAL, |(_, line)| line);
    let asked = before.iter().map(line_of).max().unwrap_or(crate::SIGNATURE_FORMAT);
    let rule = crate::rule_of(crate::SignatureUse::PolicyAct);
    // A line of format 2 or above asks for a dual record of the policy's rule; a line of format 1 takes any that verifies.
    if line_met(verdict) >= asked {
        return Ok(());
    }
    let carried = match verdict {
        crate::SignatureVerdict::Refused => "no signature that verifies".to_string(),
        crate::SignatureVerdict::LegacyClassicalOnly => "format 1, a legacy classical-only mark".to_string(),
        crate::SignatureVerdict::Dual(dual) => format!("format 2 under {:?}, which does not meet \"{}\"", dual, rule.says),
    };
    Err(refused(words::POLICY_SIGNED_BELOW, format!("the revision before asks for signature format {asked} on the next act; this act carries {carried}")))
}

/// The fields every grammar keeps, read from a value of any grammar's: the revision and the signature line.
fn kept_fields(value: &Value) -> Option<(u64, u8)> {
    let map = value.as_map()?;
    let whole = |entry: &str| map.get(entry)?.as_int().filter(|number| *number >= 1);
    Some((u64::try_from(whole(REVISION)?).ok()?, u8::try_from(whole(SIGNED_AS)?).ok()?))
}

/// The act where this build cannot read the value it writes (a later build's) or a head it follows. It is judged by
/// the fields every grammar keeps, on which conditions 1 and 2 hold: one revision above the highest head (above
/// revision 1 where there is none), signed as every head asks, a fork ended only by the Owner; and only the Owner's
/// act follows a head this build cannot read. Such an act loosens nothing here: where the value in force is one
/// this build cannot read, it seals to no public key and opens no capsule.
fn across_grammars(before: &[Value], after: &Value, by_owner: bool, carried: u8, catalogue: &[AlgorithmFacts]) -> Result<(), Refusal> {
    let (revision, _) = kept_fields(after).ok_or_else(|| refused(words::POLICY_UNREADABLE, "the value states no revision and signature line as every grammar keeps them"))?;
    let run_a_build = || refused(words::POLICY_NOT_NEXT, "the policy in force states no revision this build can read: run a build that reads it, then state the policy");
    let heads = before.iter().map(kept_fields).collect::<Option<Vec<(u64, u8)>>>().ok_or_else(run_a_build)?;
    let highest = heads.iter().map(|head| head.0).max().unwrap_or(REVISION_1);
    let unread_head = before.iter().any(|head| Policy::read(head, catalogue).is_err());
    if revision != highest + 1 || ((heads.len() > 1 || unread_head) && !by_owner) {
        let why = format!("an act on the policy is one revision higher than the one in force ({highest}), and only an act of the Owner's ends a fork or follows a policy this build cannot read; this one states revision {revision}");
        return Err(refused(words::POLICY_NOT_NEXT, why));
    }
    signed_as_asked(heads.iter().map(|head| head.1), carried)
}

/// The order of two values of the key (Setting's seam 1): true when `a` is at least as strict as `b`. A value that
/// is no readable policy is the strictest end, as the absent value is: under it nothing is sealed to a public key.
pub fn no_wider(a: &Value, b: &Value) -> bool {
    let catalogue = rule::catalogue_facts();
    match (Policy::read(a, &catalogue), Policy::read(b, &catalogue)) {
        (Err(_), _) => true,
        (Ok(_), Err(_)) => false,
        (Ok(a), Ok(b)) => a.at_least_as_strict_as(&b),
    }
}

/// The declaration of [`KEY_CRYPTO_POLICY`]: risky; at the vault only; the same on every machine (each change one
/// signed act); on restore the live vault's choice stands; a structured value whose default is revision 1; ordered
/// and never merged, with its order and its check supplied by Secret; its absent value, which an unreadable row
/// reads as, the strictest end: seal to no public key. A change clears the waits of the seals that waited for it.
pub fn key() -> KeyDecl {
    KeyDecl::new(KEY_CRYPTO_POLICY, Policy::default_of_the_build().to_value(), Value::Absent, CompareRule::OrderedNeverMerged)
        .supplied_rule(POLICY_RULE)
        .absent(AbsentEnd::Strictest, ValueType::Map)
        .on_change(ChangeHook { jobs_armed_again: Vec::new(), waits_cleared: vec![WAIT_SEAL_FOR_POLICY] })
        .risky()
}

/// The owner of Secret's keys in the table of keys: the core (Pack's own name for it; Pack sits above this crate).
pub const KEY_OWNER: Name = Name::new("core");

/// What Secret supplies for its keys, each as its owner, the name the declaration gives and the rule: handed to the
/// table of keys beside the declarations (`core_setting::KeyTable::build_with`), which finds a rule by its owner and
/// its name, so no key of a pack can name this one.
pub fn supplied_rules() -> Vec<(Name, Name, SuppliedRule)> {
    vec![(KEY_OWNER, POLICY_RULE, SuppliedRule { no_wider, check, check_signed: None })]
}

/// [`supplied_rules`] for a Gate whose fold judges every act on the policy by its OWN signature: the same order, and
/// [`check_line_by_verdict`] as the check, so a policy line of format 2 can be stated (the switch's piece 11). The Gate
/// hands these in place of [`supplied_rules`] (its `tables.rs`) only in the same change that signs an act on the policy
/// under [`crate::SignatureUse::PolicyAct`] and refuses it in the fold by [`signed_at_least`] against the heads it
/// replaces: alone, an act could lower the line for itself. What it can NOT reach: an act, a key or a row.
pub fn supplied_rules_by_verdict() -> Vec<(Name, Name, SuppliedRule)> {
    vec![(KEY_OWNER, POLICY_RULE, SuppliedRule { no_wider, check: check_line_by_verdict, check_signed: Some(check_at_line) })]
}

/// The standing of the policy's slot, as Setting's read gives it (`core_setting::SlotStanding`, name for name:
/// Setting sits above this crate, so the Gate hands the standing in).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolicyStanding {
    /// No act on the key yet: the declared default is in force.
    Empty,
    Settled,
    Pending,
    Held,
    Conflict,
    Unreadable,
}

/// Why a seal to a public key waits. Nothing was sealed and nothing was kept: the work that asked stays owed, as a
/// wait of the kind [`WAIT_SEAL_FOR_POLICY`] on the key, and asks again when the policy changes or settles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitsFor {
    /// This vault is a restored copy: the live vault's policy stands, and a copy's is never sealed under.
    TheLiveVault,
    /// An act on the policy waits for a proof, a yes or a holder's tap.
    Pending,
    /// This machine's own counting keeps an act on the policy back.
    Held,
    /// Two acts on the policy that did not see each other differ: only the Owner's act that saw both ends it.
    Conflict,
    /// The policy in force cannot be read by this build, is absent, or does not stand by itself.
    Unreadable,
    /// The policy writes a list for this class, or a payload cipher, that this build cannot seal and open yet; or
    /// the capsule's class is one that only the list form can carry.
    NotBuilt,
}

impl WaitsFor {
    /// What ends the wait, in one plain clause.
    pub const fn until(self) -> &'static str {
        match self {
            WaitsFor::TheLiveVault => "this restored copy has met the live vault, whose policy stands",
            WaitsFor::Pending => "the act on the policy that waits for a proof or a yes counts",
            WaitsFor::Held => "this machine's own counting lets the act on the policy through",
            WaitsFor::Conflict => "an act of the Owner's that saw both differing acts on the policy states it whole",
            WaitsFor::Unreadable => "a policy this build can read is in force",
            WaitsFor::NotBuilt => "this build can seal the list, the payload cipher and the form of capsule that the policy and the capsule's class ask for",
        }
    }
}

/// What a seal to a public key is written under: all of it from the policy in force.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SealUnder {
    pub(crate) cipher: SuiteId,
    pub(crate) exchange: SuiteId,
    /// The policy's revision, stamped as the object epoch.
    pub(crate) epoch: u64,
}

/// The read of [`KEY_CRYPTO_POLICY`] that EVERY seal to a public key is handed: the value in force, the standing of
/// its slot, and whether this vault is a restored copy that has not met the live vault again. The Gate makes it from
/// Setting's read for each seal; none is kept between two seals.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyRead {
    pub value: Value,
    pub standing: PolicyStanding,
    pub restored_copy: bool,
    /// Under a Conflict, the value of every head of the policy's slot (the Gate's `ReadState::crypto_policy` hands
    /// them; empty otherwise): a point opens only where the value in force AND every head cover it, so a point one
    /// head closed does not open again while the fork stands (the switch review's conflict MED).
    pub heads: Vec<Value>,
}

impl PolicyRead {
    /// The read of a vault whose policy no act ever changed: the declared default, on an empty slot.
    pub fn never_changed() -> PolicyRead {
        PolicyRead { value: Policy::default_of_the_build().to_value(), standing: PolicyStanding::Empty, restored_copy: false, heads: Vec::new() }
    }

    /// True when the policy in force reads a capsule of `class` at `point`: its list at its object epoch stands
    /// under "read" or under "leaving", and the cipher of its payload is among those read. The coverage is the value
    /// in force's whatever the slot's standing and in a restored copy too: an act that waits and a conflict stop the
    /// SEAL, and what the value in force covers still opens. Under a value that is no readable policy no point is
    /// read: this build cannot know which points left. The capsule is not consumed by the refusal; it opens once a
    /// policy that covers its point is in force.
    pub(crate) fn reads(&self, class: CapsuleClass, point: &crate::envelope::CapsulePoint) -> bool {
        self.covers(class, point, true)
    }

    /// True when the policy in force reads the capsule `registration` stands for under "read" ALONE: its list at
    /// its object epoch stands under a span of "read" of its class, and its payload cipher is among those read.
    /// False for a point that stands under "leaving" only (it opens while the window is open and must be wrapped
    /// again before the window closes), for a point under neither, and under a value that is no readable policy.
    /// It reads the registration's stated point and nothing else: it opens nothing, needs no key, and cannot tell a
    /// registration that lies about its capsule ([`crate::in_inventory`] checks one against its capsule's header).
    pub fn reads_under_read_alone(&self, registration: &crate::Registration) -> bool {
        let point = crate::envelope::CapsulePoint {
            list: registration.list.iter().map(|algorithm| AlgorithmId(*algorithm)).collect(),
            epoch: registration.epoch,
            cipher: SuiteId(registration.cipher),
        };
        self.covers(crate::inventory::wire_class(registration.class), &point, false)
    }

    /// The one coverage check: the point under "read", or under "read" and "leaving" together, of the value in force
    /// and of every head handed beside it ([`PolicyRead::heads`]).
    fn covers(&self, class: CapsuleClass, point: &crate::envelope::CapsulePoint, with_leaving: bool) -> bool {
        let catalogue = rule::catalogue_facts();
        let one = |value: &Value| {
            Policy::read(value, &catalogue).is_ok_and(|policy| {
                let of_class = policy.class(class);
                let leaving = of_class.leaving.iter().filter(|_| with_leaving);
                policy.payload_cipher.read.contains(&point.cipher) && covered(&point.list, point.epoch, point.epoch, of_class.read.iter().chain(leaving))
            })
        };
        one(&self.value) && self.heads.iter().all(one)
    }

    /// What a capsule of `class` is sealed under, or why the seal waits. A public key is sealed to only when the
    /// slot is settled, or empty with the declared default in force, in a vault that is no restored copy.
    pub(crate) fn seal_under(&self, class: CapsuleClass) -> Result<SealUnder, WaitsFor> {
        if self.restored_copy {
            return Err(WaitsFor::TheLiveVault);
        }
        match self.standing {
            PolicyStanding::Settled => {}
            PolicyStanding::Empty if self.value == Policy::default_of_the_build().to_value() => {}
            PolicyStanding::Pending => return Err(WaitsFor::Pending),
            PolicyStanding::Held => return Err(WaitsFor::Held),
            PolicyStanding::Conflict => return Err(WaitsFor::Conflict),
            PolicyStanding::Empty | PolicyStanding::Unreadable => return Err(WaitsFor::Unreadable),
        }
        let catalogue = rule::catalogue_facts();
        let policy = Policy::read(&self.value, &catalogue).map_err(|_| WaitsFor::Unreadable)?;
        policy.stands_alone(&catalogue).map_err(|_| WaitsFor::Unreadable)?;
        // Never a capsule this build's own open would refuse: the list as the leaf seals it, the cipher it reads.
        let exchange = exchange_of(&policy.class(class).written).filter(|_| policy.payload_cipher.written == REVISION_1_PAYLOAD_CIPHER);
        Ok(SealUnder { cipher: policy.payload_cipher.written, exchange: exchange.ok_or(WaitsFor::NotBuilt)?, epoch: policy.revision })
    }
}

#[cfg(test)]
mod tests;
