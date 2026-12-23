//! The pack's own tests: the declaration and the pure parts, with properties for the ported rules.

use crate::expression::{self, Candidate, live_values, valid_language, valid_style};
use crate::forms::{ExpressionValue, Formality, Register, SaidBy, predicates};
use crate::standing;
use crate::*;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use proptest::prelude::*;

#[test]
fn both_keys_before_a_secret_leaving_are_risky_and_off_and_no_other_is() {
    let d = declaration();
    let owner_open: std::collections::BTreeSet<Name> = d
        .verbs
        .iter()
        .filter_map(|v| core_pack_api::decls::grant::owner_open_key(v.name.as_str()))
        .collect();
    // Exclude verb-opening keys to check the pack's own keys.
    let risky: Vec<&Name> = d
        .keys
        .iter()
        .filter(|k| !k.set_by.is_normal() && !owner_open.contains(&k.name))
        .map(|k| &k.name)
        .collect();
    // And who reads a person's book besides the person and an Owner: off is nobody. And the one way past the
    // verdict a model change rests on: the one that starts on, since off is a rule, "every admit needs its verdict",
    // and no protective rule holds until somebody sets it.
    assert_eq!(risky, [&keys::SNAPSHOT_RESTRICTED, &keys::SNAPSHOT_TOP_BAND, &keys::BOOKS_READERS, &keys::SEAT_ADMIT_WITHOUT_VERDICT]);
    for key in d.keys.iter().filter(|k| !k.set_by.is_normal()) {
        if key.name == keys::SEAT_ADMIT_WITHOUT_VERDICT {
            assert_eq!(
                key.default,
                core_pack_api::decls::setting::Value::Bool(true)
            );
            continue;
        }
        let off = [core_pack_api::decls::setting::Value::Bool(false), core_pack_api::decls::setting::Value::Text(String::new())];
        assert!(off.contains(&key.default), "{} is off by default", key.name);
    }
}

fn key(n: u8) -> RowKey {
    RowKey::new(Name::new("memory.claim"), vec![n])
}

fn said() -> impl Strategy<Value = SaidBy> {
    prop_oneof![Just(SaidBy::Stated), Just(SaidBy::Observed), Just(SaidBy::Inferred)]
}

fn candidate() -> impl Strategy<Value = Candidate> {
    let predicate = prop_oneof![Just(predicates::LANGUAGE), Just(predicates::REGISTER), Just(predicates::FORMALITY), Just(predicates::STYLE)];
    (predicate, said(), 0u64..50, 0u64..50, any::<u8>())
        .prop_map(|(predicate, said_by, from, learned, n)| Candidate { predicate, said_by, from: Moment(from), learned: Moment(learned), claim: key(n) })
}

proptest! {
    /// Old `expression_preference_order`: what a person stated stands over what was observed, and that over what was
    /// inferred, whatever their moments; then the later `from`, then the later learned.
    #[test]
    fn a_stated_value_stands_over_an_observed_one_and_that_over_an_inferred_one(cs in proptest::collection::vec(candidate(), 0..12)) {
        let live = live_values(&cs);
        let order = [predicates::LANGUAGE, predicates::REGISTER, predicates::FORMALITY, predicates::STYLE];
        let mut last = 0;
        for winner in &live {
            let at = order.iter().position(|p| p == &winner.predicate).expect("a predicate of the family");
            prop_assert!(at >= last, "one value per predicate, in the family's order");
            last = at + 1;
            for c in cs.iter().filter(|c| c.predicate == winner.predicate) {
                prop_assert!(expression::order(c) <= expression::order(winner));
                if c.said_by < winner.said_by {
                    prop_assert!(false, "a value of a higher source was passed over");
                }
            }
        }
        let predicates_with_values = order.iter().filter(|p| cs.iter().any(|c| &c.predicate == *p)).count();
        prop_assert_eq!(live.len(), predicates_with_values);
    }

    /// Old lines 113 to 121: a value that holds from later than now is refused; from now or before is taken.
    #[test]
    fn a_value_holds_from_now_or_before_and_never_from_later(now in 0u64..1_000, from in proptest::option::of(0u64..2_000)) {
        let got = expression::holds_from(from.map(Moment), Moment(now));
        match from {
            Some(f) if f > now => prop_assert_eq!(got.unwrap_err().word, words::FROM_LATER),
            Some(f) => prop_assert_eq!(got.unwrap(), Moment(f)),
            None => prop_assert_eq!(got.unwrap(), Moment(now)),
        }
    }

    /// Old `valid_expression_language`: a lower-case language, a region in upper case, a script in title case.
    #[test]
    fn a_well_formed_language_tag_is_taken(lang in "[a-z]{2,8}", region in proptest::option::of("[A-Z]{2}"), script in proptest::option::of("[A-Z][a-z]{3}")) {
        let tag = [Some(lang), script, region].into_iter().flatten().collect::<Vec<_>>().join("-");
        prop_assert!(valid_language(&tag), "{tag}");
        prop_assert_eq!(expression::from_claim(&predicates::LANGUAGE, &tag), Some(ExpressionValue::Language(tag.clone())));
    }

    /// The bound of a tag (35 bytes), a first subtag in upper case, a lower-case region, and bytes that are not ASCII
    /// are each refused.
    #[test]
    fn a_language_tag_past_its_bounds_is_refused(lang in "[a-z]{2,8}", long in "[a-z0-9]{3,8}") {
        let too_long = std::iter::repeat_n(long.as_str(), 8).fold(lang.clone(), |t, p| format!("{t}-{p}"));
        prop_assert_eq!(valid_language(&too_long), too_long.len() <= expression::LANGUAGE_TAG_MAX_BYTES);
        prop_assert!(!valid_language(&lang.to_uppercase()));
        let lower_region = format!("{}-jp", lang);
        prop_assert!(!valid_language(&lower_region));
        let not_ascii = format!("{}-\u{e9}", lang);
        prop_assert!(!valid_language(&not_ascii));
        let refused = expression::to_claim(&ExpressionValue::Language(lang.to_uppercase())).unwrap_err();
        prop_assert_eq!(refused.word, words::VALUE_REFUSED);
    }

    /// Old `valid_expression_style`: 1 to 64 bytes, a lower-case letter first, then letters, digits, `_` and `-`.
    #[test]
    fn a_style_token_is_taken_within_its_bounds_and_refused_past_them(token in "[a-z][a-z0-9_-]{0,80}") {
        prop_assert_eq!(valid_style(&token), token.len() <= expression::STYLE_TOKEN_MAX_BYTES);
        let digit_first = format!("9{}", token);
        prop_assert!(!valid_style(&digit_first));
        prop_assert!(!valid_style(&token.to_uppercase()) || token.to_uppercase() == token);
    }

    /// Old `standing_block` lines 412 to 425: whole claims are cut from the end of the ranking until the text fits;
    /// a line is never cut in part.
    #[test]
    fn whole_claims_are_cut_from_the_end_until_the_block_fits(lines in proptest::collection::vec("[a-z ]{1,40}", 0..10), room in 0u32..120) {
        let ranked: Vec<(RowKey, String)> = lines.iter().enumerate().map(|(i, l)| (key(i as u8), format!("persona.standing.holds: {l}"))).collect();
        let (text, used, cut) = standing::compile(&ranked, room);
        prop_assert!(standing::tokens(&text) <= room);
        prop_assert_eq!(used.len() + cut as usize, ranked.len());
        let kept: Vec<RowKey> = ranked.iter().take(used.len()).map(|(k, _)| k.clone()).collect();
        prop_assert_eq!(&used, &kept, "the claims used are the head of the ranking");
        let whole: Vec<String> = ranked.iter().take(used.len()).map(|(_, l)| l.clone()).collect();
        prop_assert_eq!(text, whole.join("\n"));
    }
}

/// The block's cut never drops a person's own statement while a model's accepted proposal stays, whatever their keys
/// and moments (old `standing.rs` line 402: the least salient goes first).
#[test]
fn a_cut_never_drops_an_owners_stated_value_while_an_accepted_proposal_of_an_agent_stays() {
    let line = |words: &str| format!("persona.standing.holds: {words}");
    let claims = || {
        vec![
            standing::Ranked { persons_own: false, believed_from: Some(Moment(900)), key: key(1), line: line("keeps the harbour log") },
            standing::Ranked { persons_own: true, believed_from: Some(Moment(100)), key: key(9), line: line("answers in short lines") },
        ]
    };
    let ranked = standing::rank(claims());
    let one = standing::tokens(&ranked[1].1).max(standing::tokens(&ranked[0].1));
    let (text, used, cut) = standing::compile(&ranked, one);
    assert_eq!((used, cut), (vec![key(9)], 1), "the Owner's statement stays and the accepted proposal is cut: {text}");
    let mut reversed = claims();
    reversed.reverse();
    assert_eq!(standing::rank(reversed), ranked, "the order is the claims', not their order in the view");
}

#[test]
fn every_value_of_the_family_is_read_back_as_written() {
    let values = [
        ExpressionValue::Register(Register::Casual),
        ExpressionValue::Register(Register::Neutral),
        ExpressionValue::Register(Register::Formal),
        ExpressionValue::Formality(Formality::None),
        ExpressionValue::Formality(Formality::Teineigo),
        ExpressionValue::Formality(Formality::Sonkeigo),
        ExpressionValue::Formality(Formality::Kenjogo),
        ExpressionValue::Formality(Formality::Adaptive),
        ExpressionValue::Language("zh-Hant-TW".into()),
        ExpressionValue::Style("plain_words".into()),
    ];
    for value in values {
        let (predicate, words) = expression::to_claim(&value).expect("a value of the family");
        assert_eq!(expression::from_claim(&predicate, &words), Some(value));
    }
    assert_eq!(expression::from_claim(&predicates::REGISTER, "shouting"), None);
}

/// A count that counts too few lets a cut block pass its reserve: text outside ASCII costs one token a character at
/// least, so a Japanese block cut to a room is inside it by the count. (Four bytes a token counted 8 for these ten
/// characters, and kept a third line: thirty characters in a room of 25.)
#[test]
fn a_japanese_block_cut_to_its_room_is_inside_it_at_one_token_a_character() {
    let line = "港の記録を毎朝つける";
    assert_eq!(standing::tokens(line), 10, "one token for each of the ten characters");
    assert_eq!(standing::tokens("abcdefgh"), 2, "ASCII: four bytes a token");
    assert_eq!(standing::tokens("abcde港"), 3, "five ASCII bytes are two tokens, and one for the kanji");
    let ranked: Vec<(RowKey, String)> = (0..4).map(|i| (key(i), line.to_string())).collect();
    let (text, used, cut) = standing::compile(&ranked, 25);
    assert_eq!((used.len(), cut), (2, 2), "two lines of ten characters and one break fit 25; a third does not");
    assert_eq!((text.chars().count(), standing::tokens(&text)), (21, 21), "the cut block is inside its room of 25");
}

#[test]
fn a_block_name_is_not_blank_and_at_most_128_bytes() {
    assert!(standing::names_a_block("Ada at the harbour"));
    assert!(!standing::names_a_block("   "));
    assert!(!standing::names_a_block(&"n".repeat(129)));
    assert!(standing::names_a_block(&"n".repeat(128)));
}

mod the_card {
    use crate::card::{self, Candidate, Caps, Clamp};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::scope::{level};
    use core_pack_api::rows::store::RowKey;
    use proptest::prelude::*;

    const T: Purpose = Purpose::new("persona.test.card");

    fn candidate() -> impl Strategy<Value = Candidate> {
        (any::<u16>(), 0u8..6, proptest::option::of(0u8..3), "[a-z]{1,12}", any::<u8>()).prop_map(|(n, band, third, value, v)| Candidate {
            claim: RowKey::new(Name::new("memory.claim"), n.to_be_bytes().to_vec()),
            version: Id::of(T, &[&[v]]),
            predicate: Name::new("persona.expression.style"),
            value,
            sources: Vec::new(),
            level: match band { 5 => Some(level::SEALED), 4 => None, b => Some(b) },
            third_person: third.map(|t| Id::of(T, &[&[t]])),
        })
    }

    /// Candidates with one key each: a claim is one row.
    fn candidates(most: usize) -> impl Strategy<Value = Vec<Candidate>> {
        proptest::collection::vec(candidate(), 0..most).prop_map(|mut cs| {
            let mut seen = std::collections::BTreeSet::new();
            cs.retain(|c| seen.insert(c.claim.key.clone()));
            cs
        })
    }

    fn clamp() -> impl Strategy<Value = Clamp> {
        (any::<bool>(), any::<bool>(), any::<bool>()).prop_map(|(of_a_live_owner, restricted, top_band)| Clamp { of_a_live_owner, restricted, top_band })
    }

    proptest! {
        /// Sentence 5, on the rule: a struck row is in neither rendering, and the copy with the refs left out has the
        /// same rows; a new version of a source is a new stamp.
        #[test]
        fn a_struck_row_is_in_neither_rendering_and_a_changed_source_is_a_new_stamp(cs in candidates(10).prop_filter("a card of one row at least", |cs| !cs.is_empty()), which in any::<prop::sample::Index>()) {
            let all = Clamp { of_a_live_owner: true, restricted: true, top_band: true };
            let caps = Caps { claims: 100, per_relation: 100 };
            let victim = cs[which.index(cs.len())].claim.clone();
            let rows = card::rows(&cs, all, caps, &[], std::slice::from_ref(&victim));
            let with = card::render("Ada", &rows, true);
            let without = card::render("Ada", &rows, false);
            let stripped: Vec<&str> = with.lines().map(|l| l.split(" (").next().unwrap_or(l)).collect();
            prop_assert_eq!(stripped, without.lines().collect::<Vec<_>>(), "the two renderings hold the same rows");
            let row_lines = without.lines().filter(|l| l.starts_with("- ")).count();
            prop_assert_eq!(row_lines, rows.iter().filter(|r| !r.struck).count(), "a struck row is in neither rendering");
            let hex: String = victim.key.iter().map(|b| format!("{b:02x}")).collect();
            prop_assert!(!with.contains(&hex) || rows.iter().any(|r| !r.struck && r.sources.contains(&victim)), "the struck row's ref is in no rendering");
            let versions: Vec<_> = rows.iter().map(|r| (r.clone(), cs.iter().find(|c| c.claim == r.claim).unwrap().version)).collect();
            let bound = card::Bound { subject: Id::of(T, &[b"ada"]), identity: "Ada", for_contact: None, stale_after_secs: 2_592_000 };
            let first = card::stamp(&bound, &versions);
            prop_assert_eq!(first, card::stamp(&bound, &versions));
            if let Some(((row, _), rest)) = versions.split_first() {
                let mut changed = vec![(row.clone(), Id::of(T, &[b"a newer version"]))];
                changed.extend(rest.iter().cloned());
                prop_assert_ne!(first, card::stamp(&bound, &changed));
            }
        }
    }

    // An unclear band must never enter a handed-on card.
    #[test]
    fn a_claim_of_an_unclear_band_never_enters_a_card() {
        let candidate = |level: Option<u8>, value: &str| Candidate {
            claim: RowKey::new(Name::new("memory.claim"), value.as_bytes().to_vec()),
            version: Id::of(T, &[b"v"]),
            predicate: Name::new("persona.expression.style"),
            value: value.to_owned(),
            sources: Vec::new(),
            level,
            third_person: None,
        };
        let every_key = Clamp { of_a_live_owner: true, restricted: true, top_band: true };
        let caps = Caps { claims: 10, per_relation: 10 };
        let rows = card::rows(&[candidate(None, "unclear-value"), candidate(Some(level::UNSTAMPED), "plain-value")], every_key, caps, &[], &[]);
        let values: Vec<&str> = rows.iter().map(|row| row.value.as_str()).collect();
        assert_eq!(values, ["plain-value"], "an unclear band is excluded even with every key on, while an unstamped claim still enters");
    }

}

/// A card's preview and export read the restricted band only when the Owner decided the call: an Owner's act that
/// ANOTHER BODY made into a nested call of this pack's verb is not the Owner's decision (`CoreCalls::called_by_a_body`).
mod the_owner_decided_the_call {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::grant::{GrantBasis, GrantId};
    use core_pack_api::rows::memory::MemoryCalls;
    use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
    use core_pack_api::{BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall};

    /// A core whose Owners are the one person, and whose call came from the Gate's door or from another body.
    struct Owners {
        owner: Id,
        access: GrantBasis,
        nested: bool,
    }

    impl CoreCalls for Owners {
        fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
            InnerCall::Refused(Refusal::new(Name::new("persona.test.no_call"), format!("no verb {verb} in this test")))
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
        fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            PortAnswer::Refused(Refusal::new(Name::new("persona.test.no_call"), format!("no port {} in this test", call.port)))
        }
        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            Err(Refusal::new(Name::new("persona.test.no_call"), "no bytes in this test"))
        }
        fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(Name::new("persona.test.no_call"), "no bytes in this test"))
        }
        fn memory(&self) -> &dyn MemoryCalls {
            unreachable!("the Owner's check reaches no Memory move")
        }
        fn owners(&self) -> Result<Vec<Id>, Refusal> {
            Ok(vec![self.owner])
        }
        fn called_by_a_body(&self) -> bool {
            self.nested
        }
        fn grant_basis(&self) -> GrantBasis {
            self.access.clone()
        }
    }

    #[test]
    fn an_owners_act_that_another_body_nests_is_not_the_owners_decision() {
        let id = |n: u8| Id::of(Purpose::new("persona.test.owner"), &[&[n]]);
        assert!(
            crate::body::direct_owner_access(&Owners {
                owner: id(1),
                access: GrantBasis::Owner { grant: GrantId::of(&[b"owner"]) },
                nested: false,
            }),
            "the Owner's own call through the Gate's door"
        );
        assert!(
            !crate::body::direct_owner_access(&Owners {
                owner: id(1),
                access: GrantBasis::Owner { grant: GrantId::of(&[b"owner"]) },
                nested: true,
            }),
            "another pack's body inside the Owner's act"
        );
        assert!(
            !crate::body::direct_owner_access(&Owners {
                owner: id(9),
                access: GrantBasis::None,
                nested: false,
            }),
            "a person who is no Owner"
        );
    }
}

// ---- The records a person crosses a model switch with -------------------------------------------------------------

mod continuity {
    use crate::case::{self, QuoteAt};
    use crate::forms::{CaseArgs, TurnRef};
    use crate::{turn};
    use core_pack_api::base::fingerprint::{Id, Purpose};

    use core_pack_api::rows::scope::Moment;
    use core_pack_api::rows::store::{RowKey};
    use proptest::prelude::*;

    const TEST: Purpose = Purpose::new("persona.continuity_test");

    fn quote_at(n: u8) -> QuoteAt {
        let id = Id::of(TEST, &[&[n]]);
        QuoteAt { said_in: TurnRef { document: RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, id), version: id, segment: id }, start: u32::from(n), len: 3, said_at: Moment(u64::from(n)) }
    }

    proptest! {
        /// THE QUADRATIC PATH, as a property (the second reading's fifth finding: a list read the whole document again
        /// for every reference). Over any number of references into any documents, in any order: each document is
        /// read ONCE, and every reference reads exactly the bytes a plain search of the document's blocks finds.
        #[test]
        fn a_document_is_read_once_for_any_number_of_references_and_each_reads_the_bytes_it_names(documents in proptest::collection::vec(proptest::collection::vec("[a-z]{1,8}( [a-z]{1,8}){0,2}", 1..8), 1..4), asked in proptest::collection::vec((0usize..6, 0usize..12, any::<bool>()), 0..40)) {
            let key = |n: usize| RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, Id::of(TEST, &[&[n as u8]]));
            let texts: Vec<String> = documents.iter().map(|blocks| blocks.join("\n\n")).collect();
            let reads = std::cell::RefCell::new(std::collections::BTreeMap::<RowKey, u32>::new());
            let shelf = turn::Shelf::new(|asked_for: &RowKey| {
                *reads.borrow_mut().entry(asked_for.clone()).or_default() += 1;
                (0..texts.len()).find(|n| &key(*n) == asked_for).map(|n| (Id::of(TEST, &[b"version"]), texts[n].clone()))
            });
            for (document, block, there) in &asked {
                // A reference to a document that is not there (`document` past the last), to a block of it, or to bytes no block holds.
                let named = documents.get(*document).map(|blocks| blocks[block % blocks.len()].clone()).filter(|_| *there).unwrap_or_else(|| "NO SUCH BLOCK".into());
                let turn = TurnRef { document: key(*document), version: Id::of(TEST, &[b"version"]), segment: turn::segment_id(&named) };
                let mut held = texts.get(*document).into_iter().flat_map(|text| turn::blocks(text));
                let plain = held.find(|block| turn::segment_id(block) == turn.segment);
                let plain = plain.map(str::to_owned);
                prop_assert_eq!(shelf.turn(&turn), plain.clone());
                prop_assert_eq!(shelf.turn_at_its_version(&turn), plain);
                prop_assert_eq!(shelf.turn_at_its_version(&TurnRef { version: Id::of(TEST, &[b"another version"]), ..turn }), None);
            }
            let named: std::collections::BTreeSet<RowKey> = asked.iter().map(|(document, _, _)| key(*document)).collect();
            prop_assert_eq!(reads.borrow().keys().cloned().collect::<std::collections::BTreeSet<_>>(), named);
            prop_assert!(reads.borrow().values().all(|times| *times == 1), "a document was read more than once: {:?}", reads.borrow());
        }

        /// A case's stored text: the situation is its first line and the rule its last, whatever the other parts say;
        /// it holds a mark and no word for each quote; a read puts each quote's words in, or says it is not shown.
        #[test]
        fn a_cases_text_has_the_situation_first_the_rule_last_and_marks_for_the_owners_words(situation in "[a-z ]{1,30}", tempting in "[a-z \n]{0,30}", call in "[a-z ]{1,30}", why in "[a-z \n]{0,30}", rule in "[a-z]{1,20}", quotes in 0u8..4) {
            let args = CaseArgs { person: Id::of(TEST, &[b"person"]), situation: format!("s{situation}"), tempting, call: format!("c{call}"), quotes: Vec::new(), why, rule };
            prop_assert_eq!(case::refused(&args), None);
            let at: Vec<QuoteAt> = (0..quotes).map(quote_at).collect();
            let stored = case::text(&args, &at);
            prop_assert_eq!(stored.lines().next().map(str::to_owned), Some(format!("SITUATION: {}", args.situation.trim())));
            prop_assert_eq!(stored.lines().last().map(str::to_owned), Some(format!("RULE: {}", args.rule)));
            let mut marks = Vec::new();
            let (read, gone) = case::rendered(&stored, &mut |quote| {
                marks.push(quote.clone());
                Some(format!("words of {}", quote.start))
            });
            prop_assert_eq!(&marks, &at);
            prop_assert_eq!(gone, 0);
            let all_read = at.iter().all(|quote| read.contains(&format!("THE OWNER'S WORDS: [{}] \"words of {}\"", quote.said_at.0, quote.start)));
            prop_assert!(all_read);
            let (unread, gone) = case::rendered(&stored, &mut |_| None);
            prop_assert_eq!((gone, unread.matches(case::NOT_SHOWN).count()), (u32::from(quotes), usize::from(quotes)));
        }
    }

    /// THE STORED MARKS ARE FROZEN. A quote's mark inside a case's text and a turn's reference inside a record's
    /// field are stored as postcard, which names no field: a field added to `QuoteAt` or `TurnRef`, even with a
    /// default, would make every stored mark unreadable (its quote would read as not shown). This test holds the bytes
    /// of one mark: a change of either form fails here by name, and must come with a new mark beside the old one.
    #[test]
    fn the_bytes_of_a_stored_quote_mark_and_turn_reference_do_not_change() {
        let mark = quote_at(3);
        let bytes = postcard::to_allocvec(&mark).expect("plain data encodes");
        let turn = postcard::to_allocvec(&mark.said_in).expect("plain data encodes");
        let id = postcard::to_allocvec(&Id::of(TEST, &[&[3]])).expect("plain data encodes");
        let key = postcard::to_allocvec(&mark.said_in.document).expect("plain data encodes");
        assert_eq!(turn, [key.as_slice(), &id, &id].concat(), "a turn's reference is its document's key, the version and the segment, in that order and no more");
        assert_eq!(bytes, [turn.as_slice(), &[3, 3, 3]].concat(), "a mark is the turn, the start, the length and the moment, in that order and no more");
        assert_eq!(postcard::from_bytes::<QuoteAt>(&bytes), Ok(mark));
    }
}

// ---- The kit ------------------------------------------------------------------------------------------------------

mod kit {
    use crate::forms::KitSection;
    use crate::kit::{self, Chosen};
    use crate::standing::tokens;
    use proptest::prelude::*;

    fn section() -> impl Strategy<Value = KitSection> {
        prop_oneof![Just(KitSection::Persona), Just(KitSection::Ruling), Just(KitSection::Case), Just(KitSection::Exchange)]
    }

    proptest! {
        /// A kit laid out is inside its room, holds its rows in the order persona, rulings, casebook, exchanges, and
        /// is made of the rows' own words and the four headings ALONE: with every taken row and every heading taken
        /// out of the text, only line breaks are left. No adjective and no label can come from the compile.
        #[test]
        fn a_kit_is_inside_its_room_in_the_studys_order_and_holds_only_its_rows_and_the_headings(rows in proptest::collection::vec((section(), "[a-z]{2,9}( [a-z]{2,9}){0,6}"), 0..14), room in 0u32..160) {
            let mut chosen: Vec<Chosen<usize>> = rows.iter().enumerate().map(|(n, (section, text))| Chosen { section: *section, row: n, text: format!("{text} r{n}.") }).collect();
            chosen.sort_by_key(|row| row.section);
            let (text, taken) = kit::lay_out(&chosen, room);
            prop_assert!(tokens(&text) <= room, "{} tokens in a room of {room}", tokens(&text));
            prop_assert_eq!(taken.len(), chosen.len());
            let mut rest = text.clone();
            let mut at = 0;
            for (row, _) in chosen.iter().zip(&taken).filter(|(_, taken)| **taken) {
                let found = text[at..].find(&row.text).expect("a taken row is in the text, after the one before it");
                at += found + row.text.len();
                rest = rest.replacen(&row.text, "", 1);
            }
            for (row, _) in chosen.iter().zip(&taken).filter(|(_, taken)| !**taken) {
                prop_assert!(!text.contains(&row.text), "a row left out is in the text");
            }
            for heading in [kit::PERSONA, kit::RULINGS, kit::CASEBOOK, kit::EXCHANGES] {
                prop_assert!(rest.matches(heading).count() <= 1, "a heading stands once at most");
                rest = rest.replacen(heading, "", 1);
            }
            prop_assert!(rest.chars().all(|c| c == '\n'), "the compile wrote words of its own: {rest:?}");
            // The first row is taken exactly when it fits the room with its part's heading.
            if let Some(first) = chosen.first() {
                let heading = match first.section {
                    KitSection::Persona => kit::PERSONA,
                    KitSection::Ruling => kit::RULINGS,
                    KitSection::Case => kit::CASEBOOK,
                    KitSection::Exchange => kit::EXCHANGES,
                };
                prop_assert_eq!(taken[0], tokens(&format!("{heading}\n{}", first.text)) <= room);
            }
        }

        /// Nearness is by the stems two texts share, the rarer among the candidates the heavier: the one candidate
        /// that holds a word of the situation no other holds is the nearest, whatever its place; a candidate that
        /// shares no stem scores nothing; the same question gives the same numbers.
        #[test]
        fn the_candidate_that_alone_shares_a_word_with_the_situation_is_the_nearest(fillers in proptest::collection::vec("[a-d]{3,6}( [a-d]{3,6}){0,5}", 1..9), at in 0usize..9) {
            let at = at % fillers.len();
            let candidates: Vec<String> = fillers.iter().enumerate().map(|(n, text)| if n == at { format!("{text} the certificates expired") } else { text.clone() }).collect();
            let texts: Vec<&str> = candidates.iter().map(String::as_str).collect();
            let near = kit::nearness("a certificate is expiring tonight", &texts);
            prop_assert_eq!(&near, &kit::nearness("a certificate is expiring tonight", &texts));
            prop_assert!(near.iter().enumerate().all(|(n, score)| (n == at) == (*score > 0)), "{near:?}");
        }
    }
}

mod seat;

// Another person could take the subject's stated and observed values into a card record.
#[test]
fn a_card_is_previewed_and_exported_only_by_the_person_it_is_of() {
    use crate::forms::{CardArgs, CardExportArgs};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::Refusal;
    use core_pack_api::decls::grant::Holder;
    use core_pack_api::rows::memory::{Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, WriteContext, Writer, WriterClass};
    use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
    use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, KindDecl, Row, RowKey, View};
    use core_pack_api::{ActContext, ActInput, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall, SettingsInForce};

    struct NoMemory;
    impl MemoryCalls for NoMemory {
        fn writer(&self) -> Option<Writer> {
            Some(Writer { id: Id::of(Purpose::new("persona.test.card_subject"), &[&[2u8]]), class: WriterClass::Human })
        }
        fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
            unreachable!("this test archives nothing")
        }
        fn read_row(&self, _: &dyn View, _: &RowKey) -> Option<Row> {
            None
        }
        fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
            Vec::new()
        }
        fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
            Vec::new()
        }
        fn put_record(&self, _: &dyn View, _: &KindDecl, _: &WriteContext, _: NewRecord) -> Result<(RecordId, Batch), Refusal> {
            Err(Refusal::new(Name::new("persona.test.no_record"), "no record in this test"))
        }
    }
    struct NoCore(NoMemory);
    impl CoreCalls for NoCore {
        fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
            InnerCall::Refused(Refusal::new(Name::new("persona.test.no_call"), format!("no verb {verb} in this test")))
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
        fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&core_pack_api::BoundEnvelope>) -> PortAnswer {
            PortAnswer::Refused(Refusal::new(Name::new("persona.test.no_call"), format!("no port {} in this test", call.port)))
        }
        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            Err(Refusal::new(Name::new("persona.test.no_call"), "no bytes in this test"))
        }
        fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(Name::new("persona.test.no_call"), "no bytes in this test"))
        }
        fn memory(&self) -> &dyn MemoryCalls {
            &self.0
        }
    }
    struct NoRows;
    impl View for NoRows {
        fn get(&self, _: &RowKey) -> Option<Row> {
            None
        }
        fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
            Vec::new()
        }
        fn seq(&self) -> u64 {
            0
        }
    }
    let id = |n: u8| Id::of(Purpose::new("persona.test.card_subject"), &[&[n]]);
    let (subject, other) = (id(1), id(2));
    let actor = Holder::person(other);
    let cx = ActContext { actor, for_whom: actor, place: Place::whole_world(id(9)), settings: SettingsInForce::new(), at: Moment(1), act: id(3), scope: ScopeValue::nothing(actor.id, Moment(1)) };
    let card = CardArgs { subject, for_contact: None, add: Vec::new(), strike: Vec::new() };
    let frame = |args: Vec<u8>| ActInput { place: Some(cx.place), args, ..Default::default() }.encode();
    let preview = body().call(&verbs::SNAPSHOT_PREVIEW, &cx, &NoRows, &frame(postcard::to_allocvec(&card).expect("the card encodes")), &NoCore(NoMemory));
    assert_eq!(preview.expect_err("another person's preview is refused").word, words::NOT_THE_SUBJECT);
    let export = CardExportArgs { card, stamp: id(4) };
    let exported = body().call(&verbs::SNAPSHOT_EXPORT, &cx, &NoRows, &frame(postcard::to_allocvec(&export).expect("the export encodes")), &NoCore(NoMemory));
    assert_eq!(exported.expect_err("another person's export is refused").word, words::NOT_THE_SUBJECT);
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.6.0 ae68946fd80012c64547f41a51622e137e95e8bf5b072d41675bb4e6e9b960ea",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
