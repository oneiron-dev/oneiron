//! The declaration's own tests.

use crate::*;
use core_pack_api::CompiledBody;

#[test]
fn the_declaration_validates_and_the_body_is_pinned_to_it() {
    let d = declaration();
    core_pack::validate(&d).expect("the recall pack's declaration validates");
    assert_eq!(body().pin(), d.pin());
    assert_eq!(declaration().pin(), d.pin(), "the pin is stable");
}

/// How the body reads its keys: a value it cannot take leaves today's value in force, never a guess.
mod keys_in_force {
    use crate::body::Keys;
    use crate::effort_plan::Effort;
    use crate::keys;
    use core_pack_api::SettingsInForce;
    use core_pack_api::decls::setting::Value;
    use proptest::prelude::*;

    fn map(entries: &[(&str, Value)]) -> Value {
        Value::Map(entries.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect())
    }

    #[test]
    fn the_declared_defaults_read_as_todays_values() {
        let settings: SettingsInForce = crate::declaration().keys.iter().map(|key| (key.name.clone(), key.default.clone())).collect();
        let k = Keys::read(&settings);
        assert_eq!((k.effort_default, k.rows_default, k.list_depth), (Effort::Medium, 20, 80));
        assert_eq!(k.half_life_days("memory.contact"), 365.0);
        assert_eq!(k.half_life_days("memory.claim"), 28.0);
        assert_eq!(k.half_life_days("a-kind-no-row-names"), 28.0);
        assert_eq!(k.blend_weights, crate::linear_blend::BlendWeights::seed(), "the five seed weights read back from thousandths");
    }

    #[test]
    fn none_skips_a_reader_and_a_named_reader_takes_its_own_budget() {
        let budget = map(&[("default", Value::Text("none".into())), ("small-model", Value::Int(800))]);
        let k = Keys::read(&[(keys::READER_BUDGET, budget)].into_iter().collect());
        assert_eq!((k.reader_tokens(None), k.reader_tokens(Some("small-model")), k.reader_tokens(Some("other"))), (None, Some(800), None));
    }

    proptest! {
    }
}

/// The reply as a caller that spelt the eleven-field form (`recall.form.reply`, FROZEN by the brief's section 8)
/// reads it: field by field, EXACTLY (postcard, nothing left over), as pack-voice's `called::Reply` and its
/// `forms::read_exactly` do. Every reply the body makes must read so: the stand-in doors of the body call
/// `reads_exactly` on the replies they make (a budget that cut every row, an unreadable claim, a drill).
pub(crate) mod an_older_callers_copy_of_the_reply {
    use crate::forms::{Cut, Empty, Mark, ModelStage, Read, ReadMade, Reply, Served, Why};
    use core_pack_api::base::Id;
    use serde::Deserialize;

    #[derive(Deserialize)]
    #[allow(dead_code)]
    enum WhyOfSevenValues {
        SkippedByProfile,
        Deadline { deadline_ms: u64 },
        ReadNotMade { read: Read, need: String },
        StageNotStarted { stage: ModelStage, why: String },
        NoEvidence,
        ReadCeiling { read: Read, at_most: u32 },
        RowsCeiling { at_most: u32 },
    }

    #[derive(Deserialize)]
    #[allow(dead_code)]
    struct ReplyOfElevenFields {
        mark: Mark,
        why: Vec<WhyOfSevenValues>,
        effort: String,
        rows: Vec<Served>,
        cut: Vec<Cut>,
        withheld_by_floor: u32,
        empty: Option<Empty>,
        reads: Vec<ReadMade>,
        run: Option<Id>,
        text: Option<String>,
        handle: Option<Vec<u8>>,
    }

    /// Whether the eleven-field copy reads the reply's bytes exactly, nothing left over.
    pub(crate) fn reads_exactly(reply: &Reply) -> bool {
        let bytes = postcard::to_allocvec(reply).expect("a reply encodes");
        matches!(postcard::take_from_bytes::<ReplyOfElevenFields>(&bytes), Ok((_, rest)) if rest.is_empty())
    }

    #[test]
    fn an_eleven_field_copy_reads_every_reply_exactly() {
        let plain = Reply { mark: Mark::Full, effort: "light".into(), run: Some(Id::of(crate::RUN_PURPOSE, &[b"act"])), ..Reply::default() };
        assert!(reads_exactly(&plain), "a full reply naming a run");
        for why in [Why::SkippedByProfile, Why::NoEvidence, Why::RowsCeiling { at_most: 1 }, Why::Deadline { deadline_ms: 1 }] {
            assert!(reads_exactly(&Reply { mark: Mark::Degraded, why: vec![why.clone()], ..plain.clone() }), "{why:?}");
        }
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 c17a488d9f5064e43694a2532ca3f70cfcbea84a002a5ec021fd968cdff34c6c");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
