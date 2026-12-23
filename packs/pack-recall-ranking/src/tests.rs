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
    use core_pack_api::SettingsInForce;
    use core_pack_api::decls::setting::Value;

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

    /// Evidence floors out of range, or weak above strong, are not taken and never clamped: today's pair stands.
    #[test]
    fn floors_out_of_range_are_never_taken() {
        for (weak, strong, taken) in [(20, 60, (0.2, 0.6)), (-1, 50, (0.3, 0.5)), (30, 101, (0.3, 0.5)), (60, 50, (0.3, 0.5))] {
            let pair = Value::Map([("weak".into(), Value::Int(weak)), ("strong".into(), Value::Int(strong))].into_iter().collect());
            let k = Keys::read(&[(crate::keys::FLOOR, Value::Map([("default".into(), pair)].into_iter().collect()))].into_iter().collect());
            assert_eq!((k.floors.pair.floor, k.floors.pair.strong), taken, "{weak} {strong}");
        }
    }
}

/// The reply as a caller that spelt the eleven-field form (`recall.form.reply`, FROZEN by the brief's section 8)
/// reads it: field by field, EXACTLY (postcard, nothing left over), as pack-voice's `called::Reply` and its
/// `forms::read_exactly` do. Every reply of whole rows, not spread over time, must read so (one that says more says it in
/// the form's tail, after these fields): the stand-in doors of the body call
/// `reads_exactly` on the replies they make (a budget that cut every row, an unreadable claim, a drill). A served row is
/// spelt here too, its two times last: a copy of nine fields misreads a reply that holds a row.
pub(crate) mod an_older_callers_copy_of_the_reply {
    use crate::forms::{Cut, Empty, Mark, ModelStage, Part, Read, ReadMade, Reply};
    use core_pack_api::base::Id;
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::scope::{Moment, Place};
    use core_pack_api::rows::store::RowKey;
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
    struct ServedOfElevenFields {
        key: RowKey,
        version: Id,
        kind: Name,
        place: Place,
        sources: Vec<RowKey>,
        sources_not_shown: u32,
        score: f32,
        parts: Vec<Part>,
        text: String,
        occurred: Option<Moment>,
        learned: Moment,
    }

    #[derive(Deserialize)]
    #[allow(dead_code)]
    struct ReplyOfElevenFields {
        mark: Mark,
        why: Vec<WhyOfSevenValues>,
        effort: String,
        rows: Vec<ServedOfElevenFields>,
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
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.3.0 a699fbfac28e8667e380333443c8b26878b0f2b5ee85579b50ffc6b7898840d7");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
