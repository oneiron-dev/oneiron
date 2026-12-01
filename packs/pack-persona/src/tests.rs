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
    assert_eq!(risky, [&keys::SNAPSHOT_RESTRICTED, &keys::SNAPSHOT_TOP_BAND]);
    for key in d.keys.iter().filter(|k| !k.set_by.is_normal()) {
        assert_eq!(key.default, core_pack_api::decls::setting::Value::Bool(false), "{} is off by default", key.name);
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

    /// Design choice 6: a reserve that does not fit the session is cut to it and refuses nothing.
    #[test]
    fn a_reserve_larger_than_the_session_is_cut_to_it(reserve in -10i64..10_000, session in proptest::option::of(0u32..5_000)) {
        let room = standing::room(reserve, session);
        prop_assert!(i64::from(room) <= reserve.max(0));
        if let Some(s) = session { prop_assert!(room <= s); }
    }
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

#[test]
fn a_block_name_is_not_blank_and_at_most_128_bytes() {
    assert!(standing::names_a_block("Ada at the harbour"));
    assert!(!standing::names_a_block("   "));
    assert!(!standing::names_a_block(&"n".repeat(129)));
    assert!(standing::names_a_block(&"n".repeat(128)));
}
