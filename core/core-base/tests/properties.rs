//! The old engine's fixes that land on Fingerprint and Register, held as properties (the ids are
//! those of `PROPERTIES-ALL.tsv`; harness H7, "one form", unless a test says otherwise).
//!
//! A property whose code did not come over (a counter search, a reserved range of derived ids, a
//! session key, a table of kind bytes) is one line in `NOTES.md`, not a test.

use core_base::fingerprint::{
    CanonicalBytesError, FileHasher, Fingerprinter, Id, Purpose, RULE_VERSION, canonical_bytes, canonical_value_bytes,
    check_purposes_distinct, file_hash, read_canonical,
};
use core_base::register::{Life, Name, Refusal, Register, RegisterBuilder, Row, WORD_NO_SUCH_MOVE, Words};
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

// ---------------------------------------------------------------------------------------------
// What the properties draw from
// ---------------------------------------------------------------------------------------------

/// Any purpose the rule admits. A purpose is a `&'static str`, so a drawn one is leaked.
fn any_purpose() -> impl Strategy<Value = Purpose> {
    "[a-z0-9._-]{1,64}".prop_map(|text| Purpose::new(Box::leak(text.into_boxed_str())))
}

fn any_parts() -> impl Strategy<Value = Vec<Vec<u8>>> {
    prop::collection::vec(prop::collection::vec(any::<u8>(), 0..48), 0..6)
}

fn as_slices(parts: &[Vec<u8>]) -> Vec<&[u8]> {
    parts.iter().map(Vec::as_slice).collect()
}

fn id_of(purpose: Purpose, parts: &[Vec<u8>]) -> Id {
    Id::of(purpose, &as_slices(parts))
}

/// Any name the rule admits: 1 to 4 segments of `a-z`, `0-9`, `_`, `-`, joined by `.`.
fn any_name_text() -> impl Strategy<Value = String> {
    prop::collection::vec("[a-z0-9_-]{1,12}", 1..5).prop_map(|segments| segments.join("."))
}

/// Any MessagePack value with distinct text keys in each map; the maps' entries in a drawn order.
fn any_value() -> impl Strategy<Value = rmpv::Value> {
    let leaf = prop_oneof![
        Just(rmpv::Value::Nil),
        any::<bool>().prop_map(rmpv::Value::from),
        any::<i64>().prop_map(rmpv::Value::from),
        any::<u64>().prop_map(rmpv::Value::from),
        any::<f64>().prop_map(rmpv::Value::from),
        any::<f32>().prop_map(rmpv::Value::from),
        "[a-z]{0,6}".prop_map(rmpv::Value::from),
        prop::collection::vec(any::<u8>(), 0..6).prop_map(rmpv::Value::Binary),
    ];
    leaf.prop_recursive(3, 24, 4, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..4).prop_map(rmpv::Value::Array),
            prop::collection::btree_map("[a-z]{0,4}", inner, 0..4)
                .prop_map(|entries| entries.into_iter().collect::<Vec<_>>())
                .prop_shuffle()
                .prop_map(|entries| {
                    rmpv::Value::Map(entries.into_iter().map(|(key, value)| (rmpv::Value::from(key), value)).collect())
                }),
        ]
    })
}

core_base::typed_id!(
    /// A typed id held in a record of the strict reader's properties.
    HeldId, "testing.held"
);

/// A record with every kind of field the stored forms use: text, a number, a set, an unset field left out, an
/// id, a typed id, and ids as the keys of a map.
#[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
struct Held {
    name: String,
    size: u64,
    tags: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    id: Id,
    thing: HeldId,
    by_id: BTreeMap<Id, u64>,
}

#[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
struct Small {
    name: String,
    size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

/// The same value with the entries of every map turned round.
fn maps_reversed(value: &rmpv::Value) -> rmpv::Value {
    match value {
        rmpv::Value::Array(items) => rmpv::Value::Array(items.iter().map(maps_reversed).collect()),
        rmpv::Value::Map(entries) => {
            rmpv::Value::Map(entries.iter().rev().map(|(key, value)| (key.clone(), maps_reversed(value))).collect())
        }
        other => other.clone(),
    }
}

// ---------------------------------------------------------------------------------------------
// Fingerprint
// ---------------------------------------------------------------------------------------------

proptest! {
    /// FP1: an id is worked out from its declared purpose, rule version and parts, and from
    /// nothing else: it is the rule's transcript, the same on every call and from both doors.
    #[test]
    fn fp1_an_id_is_its_purpose_rule_and_parts_and_nothing_else(purpose in any_purpose(), parts in any_parts()) {
        let mut transcript = vec![RULE_VERSION];
        transcript.extend_from_slice(&(purpose.as_str().len() as u16).to_le_bytes());
        transcript.extend_from_slice(purpose.as_str().as_bytes());
        transcript.extend_from_slice(&(parts.len() as u32).to_le_bytes());
        for part in &parts {
            transcript.extend_from_slice(&(part.len() as u64).to_le_bytes());
            transcript.extend_from_slice(part);
        }
        let id = id_of(purpose, &parts);
        let by_hand = blake3::hash(&transcript);
        prop_assert_eq!(id.as_bytes(), by_hand.as_bytes());
        prop_assert_eq!(id, id_of(purpose, &parts));
        let mut running = Fingerprinter::new(purpose);
        for part in &parts {
            running.part(part);
        }
        prop_assert_eq!(running.finish(), id);
        prop_assert_eq!(running.clone().finish(), id, "finishing twice, or a copy, changes nothing");
    }

    /// FP6: two different lists of parts, or one list under two purposes, never share an id. The
    /// second list is the first one cut at other places, so the two concatenations are equal.
    #[test]
    fn fp6_ids_keep_purposes_and_part_boundaries_apart(
        purpose in any_purpose(),
        other in any_purpose(),
        parts in any_parts(),
        cuts in prop::collection::vec(any::<prop::sample::Index>(), 0..5),
    ) {
        let whole: Vec<u8> = parts.concat();
        let mut at: Vec<usize> = cuts.iter().map(|cut| cut.index(whole.len() + 1)).collect();
        at.sort_unstable();
        let mut recut: Vec<Vec<u8>> = Vec::new();
        let mut from = 0;
        for cut in at {
            recut.push(whole[from..cut].to_vec());
            from = cut;
        }
        recut.push(whole[from..].to_vec());
        prop_assert_eq!(parts == recut, id_of(purpose, &parts) == id_of(purpose, &recut));
        prop_assert_eq!(purpose == other, id_of(purpose, &parts) == id_of(other, &parts));
        let mut one_more = parts.clone();
        one_more.push(Vec::new());
        prop_assert_ne!(id_of(purpose, &parts), id_of(purpose, &one_more), "an empty part is a part");
    }

    /// FP3: the key is a digest of the complete input. Its length never grows with the input, the
    /// rule byte leads it, and one changed bit anywhere in a long part gives another key.
    #[test]
    fn fp3_a_key_is_33_bytes_over_the_whole_input(
        purpose in any_purpose(),
        mut long in prop::collection::vec(any::<u8>(), 1..5000),
        place in any::<prop::sample::Index>(),
        bit in 0_u8..8,
    ) {
        let before = Id::of(purpose, &[&long]);
        let stored = before.to_stored();
        prop_assert_eq!(stored.len(), 33);
        prop_assert_eq!(stored[0], RULE_VERSION);
        prop_assert_eq!(before.to_hex().len(), 66);
        prop_assert_eq!(before.short().len(), 12);
        let place = place.index(long.len());
        long[place] ^= 1 << bit;
        prop_assert_ne!(Id::of(purpose, &[&long]), before);
    }

    /// RG7, on the one numeric table of this crate (the rule byte of a stored id): the reserved
    /// value 0 is never written, only a declared rule is read, and what is read is written back
    /// byte for byte.
    #[test]
    fn rg7_a_stored_id_reads_only_a_declared_rule(stored in prop::collection::vec(any::<u8>(), 33), parts in any_parts(), purpose in any_purpose()) {
        match Id::from_stored(&stored) {
            Some(id) => {
                prop_assert!((1..=RULE_VERSION).contains(&stored[0]));
                prop_assert_eq!(id.to_stored().to_vec(), stored.clone());
            }
            None => prop_assert!(stored[0] == 0 || stored[0] > RULE_VERSION),
        }
        prop_assert_eq!(Id::from_stored(&stored[..32]), None);
        let made = id_of(purpose, &parts);
        prop_assert_ne!(made.rule(), 0);
        prop_assert_eq!(Id::from_stored(&made.to_stored()), Some(made), "FP8: every derived id is read back; none is reserved");
    }

    /// FP4 and FP10: a file hash covers exactly the bytes: the same from the whole body or from
    /// its pieces however they are cut, and another hash for a body that is one byte shorter,
    /// one byte longer, or changed in one place. A hash that someone supplies is the body's only
    /// when it equals this one.
    #[test]
    fn fp4_fp10_a_file_hash_covers_exactly_the_bytes_whole_or_in_pieces(
        body in prop::collection::vec(any::<u8>(), 1..3000),
        cuts in prop::collection::vec(any::<prop::sample::Index>(), 0..6),
        place in any::<prop::sample::Index>(),
    ) {
        let whole = file_hash(&body);
        let mut at: Vec<usize> = cuts.iter().map(|cut| cut.index(body.len() + 1)).collect();
        at.sort_unstable();
        let mut pieces = FileHasher::new();
        let mut from = 0;
        for cut in at {
            pieces.update(&body[from..cut]);
            from = cut;
        }
        let short_by_the_tail = pieces.finish();
        pieces.update(&body[from..]);
        prop_assert_eq!(pieces.finish(), whole);
        if from < body.len() {
            prop_assert_ne!(short_by_the_tail, whole, "a stream that stops early has another hash");
        }
        prop_assert_ne!(file_hash(&body[..body.len() - 1]), whole);
        pieces.update(&[0]);
        prop_assert_ne!(pieces.finish(), whole, "a stream with one byte more has another hash");
        let mut changed = body.clone();
        let place = place.index(body.len());
        changed[place] ^= 0x01;
        prop_assert_ne!(file_hash(&changed), whole);
    }

    /// FP5: an unordered set is hashed as its distinct members in one order, whatever order and
    /// however often they were handed in; a set that is absent is not the empty set.
    #[test]
    fn fp5_a_set_has_one_form_and_absent_is_not_empty(
        purpose in any_purpose(),
        members in prop::collection::vec("[a-z]{0,5}", 0..8),
        repeat in any::<prop::sample::Index>(),
    ) {
        let set: BTreeSet<&str> = members.iter().map(String::as_str).collect();
        let mut handed_in: Vec<&str> = members.iter().rev().map(String::as_str).collect();
        if !members.is_empty() {
            handed_in.push(members[repeat.index(members.len())].as_str());
        }
        let again: BTreeSet<&str> = handed_in.into_iter().collect();
        prop_assert_eq!(canonical_bytes(&Some(&set)).unwrap(), canonical_bytes(&Some(&again)).unwrap());
        prop_assert_eq!(Id::of_record(purpose, &Some(&set)).unwrap(), Id::of_record(purpose, &Some(&again)).unwrap());
        let absent: Option<BTreeSet<&str>> = None;
        let empty: Option<BTreeSet<&str>> = Some(BTreeSet::new());
        prop_assert_ne!(canonical_bytes(&absent).unwrap(), canonical_bytes(&empty).unwrap());
        prop_assert_ne!(Id::of_record(purpose, &absent).unwrap(), Id::of_record(purpose, &empty).unwrap());
        // The same through the running door: the presence first, then the count, then the members.
        let mut present_and_empty = Fingerprinter::new(purpose);
        present_and_empty.flag(true).u64(0);
        let mut not_there = Fingerprinter::new(purpose);
        not_there.flag(false);
        prop_assert_ne!(present_and_empty.finish(), not_there.finish());
    }

    /// H7 on the canonical record form: a value has one form whatever the order of its maps'
    /// entries (exact), the form reads back as the value and writes itself again (sound: the bytes
    /// lose nothing), and two entries with one key have no form at all.
    #[test]
    fn a_value_has_one_canonical_form_that_reads_back(value in any_value()) {
        let bytes = canonical_value_bytes(&value).unwrap();
        prop_assert_eq!(&canonical_value_bytes(&maps_reversed(&value)).unwrap(), &bytes);
        let read = rmpv::decode::read_value(&mut bytes.as_slice()).unwrap();
        prop_assert_eq!(&canonical_value_bytes(&read).unwrap(), &bytes, "the form is its own canonical form");
        let twice = rmpv::Value::Map(vec![(rmpv::Value::from("k"), value.clone()), (rmpv::Value::from("k"), value)]);
        prop_assert_eq!(canonical_value_bytes(&twice), Err(CanonicalBytesError::DuplicateKey));
    }

    /// The strict reader's first property: what `canonical_bytes` wrote reads back equal, an id and a typed id
    /// among the fields.
    #[test]
    fn what_was_written_reads_back_equal(name in "[a-z.]{0,12}", size in any::<u64>(), tags in prop::collection::btree_set("[a-z]{1,4}", 0..4), note in prop::option::of("[a-z]{0,4}"), parts in any_parts(), purpose in any_purpose()) {
        let record = Held { name, size, tags, note, id: id_of(purpose, &parts), thing: HeldId::of(&as_slices(&parts)), by_id: BTreeMap::from([(id_of(purpose, &[]), size)]) };
        let bytes = canonical_bytes(&record).unwrap();
        prop_assert_eq!(read_canonical::<Held>(&bytes), Ok(record));
    }

    /// The strict reader's second property: whatever reads writes back to the same bytes. Drawn: a record's
    /// fields as a map in any order, with an unset field spelled out, a field the type does not know or a
    /// trailing byte; and plain bytes read as plain types.
    #[test]
    fn whatever_reads_writes_back_to_the_same_bytes(
        name in "[a-z.]{0,12}", size in any::<u64>(), note in prop::option::of("[a-z]{0,4}"),
        turn in 0_usize..4, unset_spelled in any::<bool>(), unknown in any::<bool>(), trailing in prop::option::of(any::<u8>()),
        noise in prop::collection::vec(any::<u8>(), 0..12),
    ) {
        let record = Small { name: name.clone(), size, note: note.clone() };
        let canonical = canonical_bytes(&record).unwrap();
        let mut entries = vec![(rmpv::Value::from("name"), rmpv::Value::from(name)), (rmpv::Value::from("size"), rmpv::Value::from(size))];
        // Between the two, where the canonical order has it: with no turn and nothing added, the bytes are canonical.
        match note {
            Some(note) => entries.insert(1, (rmpv::Value::from("note"), rmpv::Value::from(note))),
            None if unset_spelled => entries.insert(1, (rmpv::Value::from("note"), rmpv::Value::Nil)),
            None => {}
        }
        if unknown {
            entries.push((rmpv::Value::from("zeta"), rmpv::Value::Nil));
        }
        let turn = turn % entries.len();
        entries.rotate_left(turn);
        let mut bytes = Vec::new();
        rmpv::encode::write_value(&mut bytes, &rmpv::Value::Map(entries)).unwrap();
        bytes.extend(trailing);
        match read_canonical::<Small>(&bytes) {
            Ok(read) => {
                prop_assert_eq!(&canonical_bytes(&read).unwrap(), &bytes);
                prop_assert_eq!(&bytes, &canonical);
                prop_assert_eq!(&read, &record);
            }
            Err(_) => prop_assert_ne!(&bytes, &canonical, "the canonical bytes always read"),
        }
        let untouched = turn == 0 && !unknown && trailing.is_none() && !(unset_spelled && record.note.is_none());
        prop_assert_eq!(bytes == canonical, untouched, "only the map as it is written is canonical");
        if let Ok(read) = read_canonical::<u64>(&noise) {
            prop_assert_eq!(&canonical_bytes(&read).unwrap(), &noise);
        }
        if let Ok(read) = read_canonical::<Vec<Option<bool>>>(&noise) {
            prop_assert_eq!(&canonical_bytes(&read).unwrap(), &noise);
        }
        if let Ok(read) = read_canonical::<BTreeMap<u8, u8>>(&noise) {
            prop_assert_eq!(&canonical_bytes(&read).unwrap(), &noise);
        }
    }

    /// T16: the canonical bytes of a typed record name its fields, so they read back as the record
    /// and a map of the same fields in any order has the same bytes and the same id.
    #[test]
    fn a_record_reads_back_from_its_canonical_bytes(name in "[a-z.]{0,12}", size in any::<u64>(), tags in prop::collection::btree_set("[a-z]{1,4}", 0..4), purpose in any_purpose()) {
        #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
        struct Declared {
            name: String,
            size: u64,
            tags: BTreeSet<String>,
        }
        let record = Declared { name, size, tags };
        let bytes = canonical_bytes(&record).unwrap();
        prop_assert_eq!(&rmp_serde::from_slice::<Declared>(&bytes).unwrap(), &record);
        let as_map = rmpv::Value::Map(vec![
            (rmpv::Value::from("tags"), rmpv::Value::Array(record.tags.iter().map(|tag| rmpv::Value::from(tag.as_str())).collect())),
            (rmpv::Value::from("size"), rmpv::Value::from(record.size)),
            (rmpv::Value::from("name"), rmpv::Value::from(record.name.as_str())),
        ]);
        prop_assert_eq!(&canonical_value_bytes(&as_map).unwrap(), &bytes);
        prop_assert_eq!(Id::of_record(purpose, &record).unwrap(), Id::of(purpose, &[&bytes]));
    }

    /// FP6 at the join: the purposes of a build are distinct, or the first one declared twice is
    /// named with both of its owners.
    #[test]
    fn fp6_a_purpose_declared_twice_is_named_with_both_owners(declared in prop::collection::vec((0_usize..4, 0_usize..6), 0..8)) {
        const OWNERS: [&str; 4] = ["vault", "memory", "mail", "notes"];
        const PURPOSES: [Purpose; 6] = [
            Purpose::new("a.one"), Purpose::new("a.two"), Purpose::new("b.one"),
            Purpose::new("b.one.v2"), Purpose::new("c"), Purpose::new("c-d"),
        ];
        let list: Vec<(&str, Purpose)> = declared.iter().map(|&(owner, purpose)| (OWNERS[owner], PURPOSES[purpose])).collect();
        let mut first_owner: BTreeMap<&str, &str> = BTreeMap::new();
        let mut expected = Ok(());
        for (owner, purpose) in &list {
            if let Some(first) = first_owner.get(purpose.as_str()) {
                expected = Err((purpose.as_str(), first.to_string(), owner.to_string()));
                break;
            }
            first_owner.insert(purpose.as_str(), owner);
        }
        let got = check_purposes_distinct(&list).map_err(|twice| (twice.purpose, twice.first_owner, twice.second_owner));
        prop_assert_eq!(got, expected);
    }
}

// ---------------------------------------------------------------------------------------------
// Register
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Draft,
    Open,
    Closed,
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum Move {
    Open,
    Close,
    Amend,
}
const STATES: [State; 3] = [State::Draft, State::Open, State::Closed];
const MOVES: [Move; 3] = [Move::Open, Move::Close, Move::Amend];

fn any_state() -> impl Strategy<Value = State> {
    prop::sample::select(STATES.to_vec())
}
fn any_move() -> impl Strategy<Value = Move> {
    prop::sample::select(MOVES.to_vec())
}

/// A closed list of words, as a notion declares its refusal words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Words)]
#[serde(rename_all = "snake_case")]
#[register("test.refusal")]
enum RefusalWord {
    NoSuchMove,
    MissingPower,
    Stale,
}

proptest! {
    /// RG1: a move is made only when it is a row of the table, and a refusal names its own cause:
    /// the word of a move that is no row, and in its sentence this table, this state, this move.
    #[test]
    fn rg1_a_life_makes_only_its_rows_and_a_refusal_names_its_own_move(
        rows in prop::collection::btree_set((0_usize..3, 0_usize..3, 0_usize..3), 0..10),
        from in any_state(), by in any_move(), to in any_state(),
    ) {
        let rows: Vec<Row<State, Move>> =
            rows.iter().map(|&(from, by, to)| Row { from: STATES[from], by: MOVES[by], to: STATES[to], keeps: &[] }).collect();
        let life = Life { of: "test, the drawn table", rows: rows.leak() };
        prop_assert!(life.faults(&[]).is_empty());
        let ends: Vec<State> = life.rows.iter().filter(|row| row.from == from && row.by == by).map(|row| row.to).collect();
        prop_assert_eq!(life.ends(from, by), ends.clone());
        prop_assert_eq!(life.allows(from, by), !ends.is_empty());
        prop_assert_eq!(life.is_end(from), !life.rows.iter().any(|row| row.from == from));
        match life.go(from, by, to) {
            Ok(end) => {
                prop_assert!(ends.contains(&to));
                prop_assert_eq!(end, to);
            }
            Err(refusal) => {
                prop_assert!(!ends.contains(&to));
                prop_assert_eq!(&refusal.word, &WORD_NO_SUCH_MOVE);
                for names in [life.of.to_string(), format!("{by:?}"), format!("from {from:?}"), format!("to {to:?}")] {
                    prop_assert!(refusal.why.contains(&names), "{} must name {}", refusal.why, names);
                }
            }
        }
        match life.only(from, by) {
            Ok(end) => prop_assert_eq!(vec![end], ends),
            Err(refusal) => {
                prop_assert_ne!(ends.len(), 1);
                prop_assert_eq!(&refusal.word, &WORD_NO_SUCH_MOVE);
            }
        }
    }

    /// RG2: refusals reach the far side in their order, each with its word spelled as declared and
    /// kept apart from its sentence.
    #[test]
    fn rg2_refusals_keep_their_order_their_word_and_their_sentence(
        refusals in prop::collection::vec((any_name_text(), ".{0,24}"), 0..5),
    ) {
        let sent: Vec<Refusal> = refusals.iter().map(|(word, why)| Refusal::new(Name::parse(word).unwrap(), why.as_str())).collect();
        let bytes = canonical_bytes(&sent).unwrap();
        let received: Vec<Refusal> = rmp_serde::from_slice(&bytes).unwrap();
        prop_assert_eq!(&received, &sent);
        for (refusal, (word, why)) in received.iter().zip(&refusals) {
            prop_assert_eq!(refusal.word.as_str(), word.as_str());
            prop_assert_eq!(&refusal.why, why);
        }
    }

    /// RG5 and RG6: a name has one spelling in every form: as text, as shown, as stored; it is read
    /// back as the same name. A kind that has only a number is its decimal text, and that is a name.
    #[test]
    fn rg5_rg6_a_name_has_one_spelling_in_every_form(text in any_name_text(), byte in any::<u8>()) {
        let name = Name::parse(&text).unwrap();
        prop_assert_eq!(name.as_str(), text.as_str());
        prop_assert_eq!(name.to_string(), text.clone());
        let stored = canonical_bytes(&name).unwrap();
        prop_assert_eq!(&stored, &canonical_bytes(&text).unwrap(), "a stored name is its text and nothing else");
        prop_assert_eq!(rmp_serde::from_slice::<Name>(&stored).unwrap(), name);
        let decimal = byte.to_string();
        let kind = Name::parse(&decimal).unwrap();
        prop_assert_eq!(kind.as_str(), decimal.as_str());
    }

    /// RG6: what is not in the one alphabet is no name, as text and as stored bytes alike.
    #[test]
    fn rg6_a_text_outside_the_alphabet_is_no_name(text in "[a-zA-Z0-9_. -]{0,12}") {
        let segments_hold = !text.is_empty()
            && text.split('.').all(|segment| {
                !segment.is_empty() && segment.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-')
            });
        prop_assert_eq!(Name::parse(&text).is_ok(), segments_hold);
        let stored = canonical_bytes(&text).unwrap();
        prop_assert_eq!(rmp_serde::from_slice::<Name>(&stored).is_ok(), segments_hold);
    }

    /// A name sits under a prefix when the prefix's segments begin its own: never at half a segment.
    #[test]
    fn a_name_is_under_a_prefix_by_whole_segments(name in any_name_text(), prefix in any_name_text(), take in 1_usize..5) {
        let name = Name::parse(&name).unwrap();
        let prefix = Name::parse(&prefix).unwrap();
        let segments: Vec<&str> = name.as_str().split('.').collect();
        let prefix_segments: Vec<&str> = prefix.as_str().split('.').collect();
        prop_assert_eq!(name.is_under(&prefix), segments.starts_with(&prefix_segments));
        let own = Name::parse(&segments[..take.min(segments.len())].join(".")).unwrap();
        prop_assert!(name.is_under(&own));
        prop_assert_eq!(name.first_segment(), segments[0]);
    }

    /// RG3, RG4 and RG8: a closed list serves each name from its one declaration (the first; a
    /// second is refused with both owners named and replaces nothing), lists every declaration in
    /// the order of the names, and answers `None` for a name nobody declared.
    #[test]
    fn rg3_rg4_rg8_a_register_serves_each_name_from_its_one_declaration(
        declared in prop::collection::vec((0_usize..3, 0_usize..6, any::<u32>()), 0..12),
        asked in 0_usize..7,
    ) {
        const OWNERS: [&str; 3] = ["core", "mail", "notes"];
        const NAMES: [&str; 7] = ["mail.send", "mail.read", "notes.put", "vault.packs.put", "a", "a.b", "never.declared"];
        let mut builder = RegisterBuilder::new("verb");
        let mut model: BTreeMap<&str, (&str, u32)> = BTreeMap::new();
        for &(owner, name, what) in &declared {
            let got = builder.declare(&Name::new(OWNERS[owner]), Name::new(NAMES[name]), what);
            match model.get(NAMES[name]) {
                Some(&(first_owner, _)) => {
                    let twice = got.unwrap_err();
                    prop_assert_eq!((twice.list, twice.name.as_str()), ("verb", NAMES[name]));
                    prop_assert_eq!((twice.first_owner.as_str(), twice.second_owner.as_str()), (first_owner, OWNERS[owner]));
                }
                None => {
                    prop_assert!(got.is_ok());
                    model.insert(NAMES[name], (OWNERS[owner], what));
                }
            }
        }
        let register: Register<u32> = builder.close();
        prop_assert_eq!(register.len(), model.len());
        prop_assert_eq!(register.is_empty(), model.is_empty());
        let listed: Vec<(&str, &str, u32)> = register.iter().map(|row| (row.name.as_str(), row.owner.as_str(), row.what)).collect();
        let expected: Vec<(&str, &str, u32)> = model.iter().map(|(name, &(owner, what))| (*name, owner, what)).collect();
        prop_assert_eq!(listed, expected, "every declaration, sorted by name");
        let asked = Name::new(NAMES[asked]);
        prop_assert_eq!(register.get(&asked).copied(), model.get(asked.as_str()).map(|&(_, what)| what));
        prop_assert_eq!(register.owner_of(&asked).map(Name::as_str), model.get(asked.as_str()).map(|&(owner, _)| owner));
        prop_assert_eq!(register.contains(&asked), model.contains_key(asked.as_str()));
        prop_assert!(!register.contains(&Name::new("never.declared")));
    }

    /// RG4, RG6 and RG8 on a list of words: a text names a row only when it is that row's declared
    /// name, the declared name is the stored one, and it is a name of the one alphabet.
    #[test]
    fn rg4_rg8_a_word_is_found_only_by_its_declared_name(text in "[a-zA-Z_.]{0,14}", row in 0_usize..3) {
        let names: Vec<&str> = RefusalWord::ROWS.iter().map(|word| word.as_str()).collect();
        prop_assert_eq!(&names, &["no_such_move", "missing_power", "stale"]);
        prop_assert_eq!(RefusalWord::named(&text).is_some(), names.contains(&text.as_str()));
        let word = RefusalWord::ROWS[row];
        prop_assert_eq!(RefusalWord::named(word.name()), Some(word));
        prop_assert_eq!(canonical_bytes(&word).unwrap(), canonical_bytes(word.name()).unwrap());
        prop_assert!(Name::parse(word.name()).is_ok());
        prop_assert_eq!(RefusalWord::named(&word.name().to_uppercase()), None);
    }
}
