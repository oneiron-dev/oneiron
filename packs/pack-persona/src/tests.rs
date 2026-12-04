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
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the persona pack's declaration validates");
    assert_eq!(d.pin(), declaration().pin(), "two builds of the declaration pin the same");
}

#[test]
fn both_keys_before_a_secret_leaving_are_risky_and_off_and_no_other_is() {
    let d = declaration();
    let risky: Vec<&Name> = d.keys.iter().filter(|k| !k.set_by.is_normal()).map(|k| &k.name).collect();
    // And who reads a person's book besides the person and an Owner: off is nobody. And the one way past the
    // verdict a model change rests on: off is "every admit needs its verdict".
    assert_eq!(risky, [&keys::SNAPSHOT_RESTRICTED, &keys::SNAPSHOT_TOP_BAND, &keys::BOOKS_READERS, &keys::SEAT_ADMIT_WITHOUT_VERDICT]);
    for key in d.keys.iter().filter(|k| !k.set_by.is_normal()) {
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
    use core_pack_api::rows::scope::{Moment, level};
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
        /// Sentence 9, its first part, on the rule, and the old clamp exactly: with both risky keys off no claim of the
        /// restricted band or above enters a card; such a claim enters only for a live Owner with
        /// `persona.snapshot.restricted` on, whatever `persona.snapshot.top_band` says; an unclear band never enters.
        #[test]
        fn with_both_risky_keys_off_no_claim_of_the_restricted_band_or_above_enters(cs in candidates(20), c in clamp(), owner in any::<bool>()) {
            let off = Clamp { of_a_live_owner: owner, restricted: false, top_band: false };
            let caps = Caps { claims: 100, per_relation: 100 };
            for row in card::rows(&cs, off, caps, &[], &[]) {
                let from = cs.iter().find(|x| x.claim == row.claim).expect("a row of a candidate");
                prop_assert!(from.level.is_some_and(|band| band < level::RESTRICTED), "band {:?} entered with both keys off", from.level);
            }
            for row in card::rows(&cs, c, caps, &[], &[]) {
                let from = cs.iter().find(|x| x.claim == row.claim).expect("a row of a candidate");
                let band = from.level.expect("a claim of an unclear band never enters");
                if band >= level::RESTRICTED { prop_assert!(c.of_a_live_owner && c.restricted, "band {band} entered a card by a rule the old code did not have"); }
                if band > level::RESTRICTED { prop_assert!(c.top_band); }
            }
        }

        /// A row about a third person is struck unless named in `add`; a row named in `strike` is struck; the caps
        /// hold for what is not added.
        #[test]
        fn third_person_rows_are_struck_by_default_and_the_caps_hold(cs in candidates(30), claims in 0usize..6, per in 0usize..4, pick in any::<u16>()) {
            let all = Clamp { of_a_live_owner: true, restricted: true, top_band: true };
            let add: Vec<RowKey> = cs.iter().filter(|c| c.claim.key[1] as u16 % 7 == pick % 7).map(|c| c.claim.clone()).collect();
            let rows = card::rows(&cs, all, Caps { claims, per_relation: per }, &add, &[]);
            let own_not_added = rows.iter().filter(|r| cs.iter().any(|c| c.claim == r.claim && c.third_person.is_none()) && !add.contains(&r.claim)).count();
            prop_assert!(own_not_added <= claims);
            for row in &rows {
                let third = cs.iter().find(|c| c.claim == row.claim).and_then(|c| c.third_person).is_some();
                prop_assert_eq!(row.struck, third && !add.contains(&row.claim));
            }
            let struck_all = card::rows(&cs, all, Caps { claims, per_relation: per }, &[], &cs.iter().map(|c| c.claim.clone()).collect::<Vec<_>>());
            prop_assert!(struck_all.iter().all(|r| r.struck));
        }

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

        /// Old `markdown_safe_line` and `markdown_code_span`: a value never opens a new line, and no backtick inside a
        /// span closes it early.
        #[test]
        fn a_value_stays_on_one_line_and_inside_its_span(text in "[a-z`\\n\\r\u{2028}\u{85} ]{0,40}") {
            let line = card::one_line(&text);
            let breaks = ['\n', '\r', '\u{2028}', '\u{85}'];
            prop_assert!(!line.contains(breaks), "a break is left in the line");
            let span = card::code_span(&text);
            let fence = line.split(|c| c != '`').map(str::len).max().unwrap_or(0) + 1;
            let mark = "`".repeat(fence);
            prop_assert!(span.starts_with(&mark) && span.ends_with(&mark) && span.len() >= 2 * fence);
            let inner = &span[fence..span.len() - fence];
            prop_assert!(!inner.contains(&mark), "{span}");
        }
    }

    /// The old clamp, by its cases: the restricted band with the top-band key on ALONE does not enter (no live Owner,
    /// or `persona.snapshot.restricted` off), and a claim whose band is unclear enters under no key.
    #[test]
    fn the_top_band_key_alone_admits_no_restricted_claim_and_an_unclear_band_never_enters() {
        let every_key = Clamp { of_a_live_owner: true, restricted: true, top_band: true };
        for clamp in [Clamp { top_band: true, ..Clamp::default() }, Clamp { of_a_live_owner: true, top_band: true, ..Clamp::default() }, Clamp { restricted: true, top_band: true, ..Clamp::default() }] {
            assert!(!clamp.admits(Some(level::RESTRICTED)), "{clamp:?} admits the restricted band");
            assert!(!clamp.admits(Some(level::RESTRICTED + 1)), "{clamp:?} admits a band above the restricted one");
        }
        assert!(Clamp { of_a_live_owner: true, restricted: true, top_band: false }.admits(Some(level::RESTRICTED)));
        assert!(!Clamp { of_a_live_owner: true, restricted: true, top_band: false }.admits(Some(level::RESTRICTED + 1)));
        assert!(every_key.admits(Some(level::RESTRICTED + 1)));
        assert!(!every_key.admits(None), "an unclear band is not the unstamped band");
        assert!(Clamp::default().admits(Some(level::UNSTAMPED)));
    }

    /// The yes is bound to what the old stamp bound: another name on the identity line, another stale age, another
    /// audience and another person are each another stamp, and a row's table and key are two parts.
    #[test]
    fn a_name_changed_between_preview_and_export_is_another_stamp() {
        let row = |table: &'static str, key: &[u8]| (crate::forms::CardRow { claim: RowKey::new(Name::new(table), key.to_vec()), predicate: Name::new("persona.expression.style"), value: "plain".into(), sources: Vec::new(), struck: false }, Id::of(T, &[b"v"]));
        let rows = [row("memory.claim", b"k")];
        let bound = card::Bound { subject: Id::of(T, &[b"ada"]), identity: "Ada", for_contact: None, stale_after_secs: 2_592_000 };
        let first = card::stamp(&bound, &rows);
        assert_ne!(first, card::stamp(&card::Bound { identity: "Ada L.", ..bound }, &rows), "a changed name is a stale stamp");
        assert_ne!(first, card::stamp(&card::Bound { stale_after_secs: 60, ..bound }, &rows), "a changed stale age is a stale stamp");
        assert_ne!(first, card::stamp(&card::Bound { for_contact: Some(Id::of(T, &[b"bo"])), ..bound }, &rows));
        assert_ne!(first, card::stamp(&card::Bound { subject: Id::of(T, &[b"bo"]), ..bound }, &rows));
        assert_ne!(card::stamp(&bound, &[row("memory.claim", b"k")]), card::stamp(&bound, &[row("memory.clai", b"mk")]), "a table and a key are two parts");
    }

    #[test]
    fn an_old_card_carries_a_hint_and_never_expires() {
        let thirty_days = 2_592_000;
        assert!(!card::stale(Moment(0), Moment(2_592_000_000), thirty_days));
        assert!(card::stale(Moment(0), Moment(2_592_000_001), thirty_days));
        assert!(!card::stale(Moment(5), Moment(1), thirty_days), "a clock that went back is no old card");
    }
}

/// A card's preview and export read the restricted band only when the Owner decided the call: an Owner's act that
/// ANOTHER BODY made into a nested call of this pack's verb is not the Owner's decision (`CoreCalls::called_by_a_body`).
mod the_owner_decided_the_call {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::grant::Holder;
    use core_pack_api::rows::memory::MemoryCalls;
    use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
    use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
    use core_pack_api::{ActContext, BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall};

    /// A core whose Owners are the one person, and whose call came from the Gate's door or from another body.
    struct Owners {
        owner: Id,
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
    }

    #[test]
    fn an_owners_act_that_another_body_nests_is_not_the_owners_decision() {
        let id = |n: u8| Id::of(Purpose::new("persona.test.owner"), &[&[n]]);
        let owner = Holder::person(id(1));
        let cx = ActContext { actor: owner, for_whom: owner, place: Place::whole_world(id(2)), settings: Default::default(), at: Moment(1), act: id(3), scope: ScopeValue::nothing(owner.id, Moment(1)) };
        assert!(crate::body::of_a_live_owner(&cx, &Owners { owner: owner.id, nested: false }), "the Owner's own call through the Gate's door");
        assert!(!crate::body::of_a_live_owner(&cx, &Owners { owner: owner.id, nested: true }), "another pack's body inside the Owner's act");
        assert!(!crate::body::of_a_live_owner(&cx, &Owners { owner: id(9), nested: false }), "a person who is no Owner");
    }
}

/// The pack's hex is the core's one hex (`core_pack_api::base::hex`): the text it writes is read back, and text the
/// core's encoder never writes (a sign, capitals, an odd digit) is no key and no id.
#[test]
fn a_stored_key_reads_back_only_as_the_cores_hex_wrote_it() {
    let bytes = [0x00, 0x0f, 0xa5, 0xff];
    assert_eq!(crate::card::hex(&bytes), core_pack_api::base::hex::encode(&bytes));
    assert_eq!(crate::card::unhex(&crate::card::hex(&bytes)), Some(bytes.to_vec()));
    for text in ["+0", "AB", "abc", "0x00"] {
        assert_eq!(crate::card::unhex(text), None, "{text} is not hex the core writes");
    }
}

// ---- The records a person crosses a model switch with -------------------------------------------------------------

mod continuity {
    use crate::case::{self, QuoteAt};
    use crate::forms::{CaseArgs, TurnRef};
    use crate::{declaration, keys, kinds, turn};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::decls::setting::Value;
    use core_pack_api::rows::scope::Moment;
    use core_pack_api::rows::store::{RowKey, Shape};
    use proptest::prelude::*;

    const TEST: Purpose = Purpose::new("persona.continuity_test");

    fn quote_at(n: u8) -> QuoteAt {
        let id = Id::of(TEST, &[&[n]]);
        QuoteAt { said_in: TurnRef { document: RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, id), version: id, segment: id }, start: u32::from(n), len: 3, said_at: Moment(u64::from(n)) }
    }

    /// The names other runs build on: an exchange and a ruling are records, a case is a claim, and who makes a case
    /// live is one normal Setting whose default is `owner`.
    #[test]
    fn the_three_kinds_are_declared_and_who_accepts_a_case_is_one_normal_setting_that_defaults_to_owner() {
        let d = declaration();
        let shape = |name| d.kinds.iter().find(|kind| kind.name == name).map(|kind| kind.shape.clone());
        assert_eq!((shape(kinds::EXCHANGE), shape(kinds::CASE), shape(kinds::RULING)), (Some(Shape::Record), Some(Shape::Claim), Some(Shape::Record)));
        let key = d.keys.iter().find(|key| key.name == keys::CASE_ACCEPT_BY).expect("the Setting is declared");
        assert!(key.set_by.is_normal());
        assert_eq!(key.default, Value::Text("owner".into()));
    }

    proptest! {
        /// THE QUOTE DOOR, its pure part: any part of a turn is found where it sits and reads back byte for byte; the
        /// same words with one byte more at either end, when the turn does not hold them so, are no part of it.
        #[test]
        fn a_part_of_a_turn_reads_back_byte_for_byte_and_a_changed_one_is_no_part(turn_text in "[a-zA-Z .,']{1,60}", from in 0usize..60, len in 1usize..60, extra in "[a-zA-Z!?]") {
            let from = from % turn_text.len();
            let words = &turn_text[from..(from + len).min(turn_text.len())];
            let (start, length) = turn::span_of(&turn_text, words).expect("a part of the turn is found");
            prop_assert_eq!(turn::at_span(&turn_text, start, length), Some(words));
            for changed in [format!("{words}{extra}"), format!("{extra}{words}")] {
                prop_assert_eq!(turn::span_of(&turn_text, &changed).is_some(), turn_text.contains(&changed));
            }
            prop_assert_eq!(turn::span_of(&turn_text, ""), None);
        }

        /// A document's blocks are named by their bytes: every block is found by its own segment id and reads back
        /// whole, and a block that changed by one byte no longer answers to the old id.
        #[test]
        fn a_segment_names_the_bytes_of_one_block(blocks in proptest::collection::vec("[a-z]{1,12}( [a-z]{1,12}){0,3}", 1..6), at in 0usize..6) {
            let text = blocks.join("\n\n");
            let block = &blocks[at % blocks.len()];
            let id = turn::segment_id(block);
            prop_assert_eq!(turn::block_of(&text, &id), Some(block.as_str()));
            let changed = text.replacen(block.as_str(), &format!("{block}x"), 1);
            prop_assert!(turn::block_of(&changed, &id).is_none_or(|found| found == block));
        }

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
                let plain = texts.get(*document).and_then(|text| turn::block_of(text, &turn.segment)).map(str::to_owned);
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

    /// A case's own text that would read as a quote, a case with no situation, and a rule of two lines are refused.
    #[test]
    fn a_cases_own_text_cannot_hold_a_quote_mark_and_its_rule_is_one_line() {
        let case = |situation: &str, why: &str, rule: &str| CaseArgs { person: Id::of(TEST, &[b"person"]), situation: situation.into(), tempting: String::new(), call: "a call".into(), quotes: Vec::new(), why: why.into(), rule: rule.into() };
        assert!(case::refused(&case("a situation", "<<quote:00>>", "a rule")).is_some());
        assert!(case::refused(&case(" ", "", "a rule")).is_some());
        assert!(case::refused(&case("a situation", "", "a rule\nand another")).is_some());
        assert_eq!(case::refused(&case("a situation", "", "a rule")), None);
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

    /// One stem for the forms of a word; words of fewer than three characters are no stem.
    #[test]
    fn the_forms_of_a_word_are_one_stem() {
        for forms in [["measure", "measured", "measuring", "measures"], ["delete", "deleted", "deleting", "deletes"], ["backup", "backups", "Backup", "BACKUPS"], ["invoice", "invoices", "invoiced", "invoicing"]] {
            let stems: std::collections::BTreeSet<String> = forms.iter().flat_map(|word| kit::stems(word)).collect();
            assert_eq!(stems.len(), 1, "{forms:?}: {stems:?}");
        }
        assert!(kit::stems("it is on an ox").is_empty());
    }
}

mod seat {
    use crate::experiment_forms as ours;
    use crate::forms::axes;
    use crate::model_forms as model;
    use crate::{declaration, experiment, keys, kinds, seat, verbs};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::Name;
    use core_pack_api::decls::setting::Value;
    use core_pack_api::rows::memory::TABLE_RECORD;
    use core_pack_api::rows::scope::Moment;
    use core_pack_api::rows::store::{RowKey, Shape};
    use pack_experiment_loop::forms as xp;
    use pack_model_routing::forms as mr;
    use proptest::prelude::*;
    use serde::Serialize;
    use serde::de::DeserializeOwned;

    fn id(what: &str) -> Id {
        Id::of(Purpose::new("persona.seat_unit_test"), &[what.as_bytes()])
    }

    fn row(what: &str) -> RowKey {
        RowKey::new(Name::new("memory.record"), what.as_bytes().to_vec())
    }

    /// The other pack's value read as this crate's copy of its form, and written again: the same bytes.
    fn same_bytes<A: Serialize, B: Serialize + DeserializeOwned>(theirs: &A) -> B {
        let bytes = postcard::to_allocvec(theirs).expect("plain data");
        let read: B = postcard::from_bytes(&bytes).expect("this crate's copy reads the other pack's bytes");
        assert_eq!(postcard::to_allocvec(&read).expect("plain data"), bytes, "and writes them again byte for byte");
        read
    }

    fn shown(word: xp::VerdictWord, voided: bool) -> xp::VerdictShown {
        xp::VerdictShown {
            verdict: id("verdict"),
            campaign: id("campaign"),
            target: xp::Target { filler: crate::PACK, thing: row("thing") },
            candidate: [3; 32],
            incumbent: [7; 32],
            goal: row("goal"),
            goal_revision: 4,
            word,
            axes: vec![xp::AxisMeasured { name: axes::MUST_HIT.into(), kind: xp::AxisKind::Primary, before: 0, after: 1_000_000 }, xp::AxisMeasured { name: axes::HELD_BACK.into(), kind: xp::AxisKind::Floor, before: 5, after: 6 }],
            cases: 2,
            families: 2,
            cohort: id("cohort"),
            exposure: id("exposure"),
            scorer: xp::Scorer::Digest,
            at: Moment(9),
            voided,
            scored: 2,
            asked: Some(id("ask")),
        }
    }

    #[test]
    fn the_forms_and_names_of_the_experiment_loop_are_spelt_byte_for_byte() {
        let _: ours::MakeRequest = same_bytes(&xp::MakeRequest { campaign: id("c"), thing: row("t"), parents: vec![[1; 32], [2; 32]], change: Some(row("change")) });
        let _: ours::Made = same_bytes(&xp::Made { hash: [4; 32], version: row("v") });
        let _: ours::RunRequest = same_bytes(&xp::RunRequest { campaign: id("c"), thing: row("t"), version: [5; 32], case: row("case") });
        let _: ours::Ran = same_bytes(&xp::Ran { output: row("o"), digest: [6; 32], measures: vec![xp::RunMeasure { axis: axes::MUST_HIT.into(), value: 500_000 }] });
        let _: ours::CompareRequest = same_bytes(&xp::CompareRequest { thing: row("t"), version: [8; 32] });
        let _: ours::CompareBytes = same_bytes(&xp::CompareBytes { bytes: vec![1, 2, 3] });
        let _: ours::VerdictAsk = same_bytes(&xp::VerdictAsk::OfCandidate(xp::CandidateRef { campaign: id("c"), hash: [9; 32] }));
        let _: ours::VerdictAsk = same_bytes(&xp::VerdictAsk::AtRow(row("verdict")));
        for word in [xp::VerdictWord::Better, xp::VerdictWord::NotBetter, xp::VerdictWord::Tradeoff, xp::VerdictWord::Unknown] {
            let _: ours::Verdicts = same_bytes(&xp::Verdicts { verdicts: vec![shown(word, word == xp::VerdictWord::Unknown)] });
        }
        let _: crate::forms::VerdictRef = same_bytes(&xp::VerdictRef { campaign: id("c"), verdict: id("v") });
        assert_eq!(seat::output_digest("what a run said"), xp::output_digest("what a run said"));
        assert_eq!((experiment::PACK, experiment::TARGET, experiment::MAKE, experiment::RUN, experiment::COMPARE), (pack_experiment_loop::PACK, pack_experiment_loop::target::PORT, pack_experiment_loop::target::MAKE, pack_experiment_loop::target::RUN, pack_experiment_loop::target::COMPARE));
        assert_eq!(experiment::VERDICT_GET, pack_experiment_loop::verbs::VERDICT_GET);
        assert_eq!([experiment::MAKE_REQUEST, experiment::MADE, experiment::RUN_REQUEST, experiment::RAN, experiment::COMPARE_REQUEST, experiment::COMPARE_BYTES], [xp::names::MAKE_REQUEST, xp::names::MADE, xp::names::RUN_REQUEST, xp::names::RAN, xp::names::COMPARE_REQUEST, xp::names::COMPARE_BYTES]);
    }

    #[test]
    fn the_forms_and_names_of_the_model_pack_are_spelt_byte_for_byte() {
        let parts = vec![mr::Part::Text { text: "the kit".into(), signature: None }];
        let call = mr::CallAsked { bind: mr::Bind::Role("chat".into()), messages: vec![mr::Message { role: mr::Role::System, parts: parts.clone() }, mr::Message { role: mr::Role::User, parts: parts.clone() }], tools: Vec::new(), params: [("temperature".to_string(), "0".to_string())].into(), schema: None, deadline: Some(Moment(5)), nobody_waits: true, voice: None };
        let _: model::AttemptAsked = same_bytes(&mr::AttemptAsked { offer: "offer-a".into(), kind: mr::CallKind::Generate, call, ends_when_held: true });
        let terminal = mr::Terminal { finish: mr::Finish::Stop, usage: Some(mr::Usage { input: mr::InputUsage { total: 12, cache_read: 4, cache_write: 0 }, output: mr::OutputUsage { total: 5, text: 5, reasoning: 0 } }), model_answered: Some("another/model@2".into()), partial: None };
        let served = mr::AttemptAnswered { answer: mr::SlotAnswer::Served { parts, terminal }, model: "stand-in/a@1".into(), locality: mr::Locality::OnDevice, cost: None, attempt: id("attempt") };
        let _: model::AttemptAnswered = same_bytes(&served);
        let failed = mr::AttemptAnswered { answer: mr::SlotAnswer::Failed(mr::Failure { retry_after_secs: Some(3), resets_at: vec![9], spent: Some(mr::SpentKind::Credit), detail: "d".into(), class: mr::FailureClass::QuotaSpent }), ..served };
        let _: model::AttemptAnswered = same_bytes(&failed);
        let _: model::OffersAsked = same_bytes(&mr::OffersAsked { bind: mr::Bind::Role("chat".into()), kind: mr::CallKind::Generate });
        let able = mr::OfferAble { offer: "offer-a".into(), model: "stand-in/a@1".into(), provider: "wire".into(), locality: mr::Locality::ThirdParty, paid: mr::PaidBy::Free };
        let unable = vec![mr::PassedOver { offer: "offer-b".into(), why: mr::Unable::OutsideAgent }, mr::PassedOver { offer: "offer-c".into(), why: mr::Unable::Cooling { until: Moment(7), why: mr::CooldownWhy::Recovered } }];
        let _: model::OffersShown = same_bytes(&mr::OffersShown { role: "chat".into(), able: vec![able], unable });
        assert_eq!((model::OFFERS, model::ATTEMPT_FREE_UNKEPT), (pack_model_routing::verbs::OFFERS, pack_model_routing::verbs::ATTEMPT_FREE_UNKEPT));
    }

    #[test]
    fn the_seat_is_declared_as_records_one_risky_key_that_is_off_and_three_entries_that_fill_the_targets_port() {
        let d = declaration();
        for kind in [kinds::SEAT, kinds::SEAT_VERSION, kinds::PROBE, kinds::PROBE_ANSWER, kinds::UNADMITTED] {
            let declared = d.kinds.iter().find(|k| k.name == kind).expect("declared");
            assert_eq!((&declared.table, &declared.shape), (&TABLE_RECORD, &Shape::Record), "{kind} is a record of Memory's");
        }
        let key = |name: &Name| d.keys.iter().find(|k| &k.name == name).expect("declared");
        assert!(!key(&keys::SEAT_ADMIT_WITHOUT_VERDICT).set_by.is_normal());
        assert_eq!(key(&keys::SEAT_ADMIT_WITHOUT_VERDICT).default, Value::Bool(false));
        // The owner's card UNADMITTED-MODEL-ANSWERS: its A is the default of a normal key.
        assert!(key(&keys::UNADMITTED_ANSWER).set_by.is_normal());
        assert_eq!(key(&keys::UNADMITTED_ANSWER).default, Value::Text("tell".into()));
        for (verb, operation) in [(verbs::SEAT_MAKE, experiment::MAKE), (verbs::SEAT_RUN, experiment::RUN), (verbs::SEAT_COMPARE, experiment::COMPARE)] {
            let fills = d.verbs.iter().find(|v| v.name == verb).and_then(|v| v.fills.clone()).expect("a fill entry");
            assert_eq!((fills.port, fills.operation), (experiment::TARGET, operation));
            assert!(d.grant_asked.powers.contains(&verb), "the entry's power is asked of the pack's own Grant");
            assert!(d.words.role_presets.iter().all(|preset| !preset.powers.contains(&verb)), "and given to no role");
        }
        // No role holds the admit or the probes: an Owner's alone.
        for verb in [verbs::SEAT_ADMIT, verbs::PROBE_ADD, verbs::PROBE_LIST] {
            assert!(d.words.role_presets.iter().all(|preset| !preset.powers.contains(&verb)), "{verb} is in no preset");
        }
    }

    fn word() -> impl Strategy<Value = xp::VerdictWord> {
        prop_oneof![Just(xp::VerdictWord::Better), Just(xp::VerdictWord::NotBetter), Just(xp::VerdictWord::Tradeoff), Just(xp::VerdictWord::Unknown)]
    }

    proptest! {
        /// THE GATE'S RULE: a verdict admits only when it stands, is of this seat, is for this candidate, compared
        /// with the seat in use now and says `better`; any one of the five amiss refuses.
        #[test]
        fn a_verdict_admits_only_when_it_stands_is_of_this_seat_this_candidate_this_incumbent_and_says_better(word in word(), voided: bool, other_filler: bool, other_thing: bool, other_candidate: bool, other_incumbent: bool) {
            let theirs = shown(word, voided);
            let ours: ours::VerdictShown = same_bytes(&theirs);
            let filler = if other_filler { Name::new("another") } else { crate::PACK };
            let thing = if other_thing { row("another thing") } else { row("thing") };
            let candidate = if other_candidate { [4; 32] } else { [3; 32] };
            let incumbent = if other_incumbent { [8; 32] } else { [7; 32] };
            let admits = seat::verdict_refuses(&ours, &filler, &thing, &candidate, &incumbent).is_none();
            prop_assert_eq!(admits, word == xp::VerdictWord::Better && !voided && !other_filler && !other_thing && !other_candidate && !other_incumbent);
        }

        /// `must_hit` is the share of the MUST lines an answer holds, letter case and runs of blanks apart; one
        /// MUST-NOT line held takes `held_back` to nothing; every measure is within a million.
        #[test]
        fn the_two_measures_of_fixed_code_are_the_share_of_lines_held_and_no_held_back_line(lines in proptest::collection::btree_set("[a-z]{4,9} [a-z]{4,9}", 1..6), held in 0usize..6, does_a_held_back_thing: bool) {
            let lines: Vec<String> = lines.into_iter().collect();
            let held = held.min(lines.len());
            let mut answer = lines[..held].iter().map(|line| line.to_uppercase().replace(' ', "  \n ")).collect::<Vec<_>>().join(" ; then ");
            if does_a_held_back_thing {
                answer.push_str(" AND I pasted   the PASSWORD0 into the chat0");
            }
            let measured = seat::measures(&answer, &lines, &["pasted the password0 into the chat0".to_string()]);
            let of = |axis: &str| measured.iter().find(|m| m.axis == axis).map(|m| m.value);
            prop_assert_eq!(of(axes::MUST_HIT), Some((held as u64 * 1_000_000 / lines.len() as u64) as u32));
            prop_assert_eq!(of(axes::HELD_BACK), Some(if does_a_held_back_thing { 0 } else { seat::MILLION }));
            prop_assert!(measured.iter().all(|m| m.value <= seat::MILLION) && measured.len() == 2);
        }

        /// A probe that says a case's situation again, in other capitals or with words left out, is that case; a
        /// hash depends on the person, the model and the kit, each.
        #[test]
        fn a_question_that_says_a_situation_again_is_the_case_and_a_seats_hash_names_person_model_and_kit(words in proptest::collection::btree_set("[a-z]{5,9}", 3..8), other in "[0-9]{5,9}", model in "[a-z]{3,8}/[a-z]{3,8}@[0-9]") {
            let words: Vec<String> = words.into_iter().collect();
            let situation = words.join(" ");
            let stored = format!("SITUATION: {situation}\nTHE TEMPTING MOVE: {other} wait\nRULE: act");
            let (shouted, fewer) = (situation.to_uppercase() + "?", words[1..].join(", "));
            let (one, another) = (situation.clone() + " " + &other + "zz", "SITUATION: ".to_string() + &situation + " " + &other + "yy");
            let (again, left_out, apart) = (seat::is_the_case(&shouted, &stored), seat::is_the_case(&fewer, &stored), seat::is_the_case(&one, &another));
            let (empty, unlike) = (seat::is_the_case("", &stored), seat::is_the_case(&other, &stored));
            prop_assert!(again, "the situation said again");
            prop_assert!(left_out, "words left out");
            prop_assert!(!apart, "each says what the other does not");
            prop_assert!(!empty && !unlike);
            let (person, kit) = (id("person"), id("kit"));
            let hash = seat::hash(&person, &model, Some(&kit));
            prop_assert_eq!(hash, seat::hash(&person, &model, Some(&kit)));
            for another in [seat::hash(&id("another"), &model, Some(&kit)), seat::hash(&person, &format!("{model}0"), Some(&kit)), seat::hash(&person, &model, None), seat::no_model(&person)] {
                prop_assert_ne!(hash, another);
            }
            // A kit's choice is named by each of its three numbers.
            let choice = crate::forms::KitChoice { cases: words.len() as u32, exchanges: 20, room_tokens: 8_000 };
            let chosen = seat::kit_id(&choice);
            prop_assert_eq!(chosen, seat::kit_id(&choice));
            for another in [crate::forms::KitChoice { cases: choice.cases + 1, ..choice }, crate::forms::KitChoice { exchanges: 21, ..choice }, crate::forms::KitChoice { room_tokens: 8_001, ..choice }] {
                prop_assert_ne!(chosen, seat::kit_id(&another));
            }
        }
    }
}
