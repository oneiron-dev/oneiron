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

/// How the body reads its keys: a value it cannot take leaves today's value in force, never a guess; an entry of
/// `recall.floor` it cannot take refuses whoever needs the floors.
mod keys_in_force {
    use crate::body::Keys;
    use crate::effort_plan::Effort;
    use crate::evidence_floors::EvidenceFloors;
    use crate::{floor_pair, words};
    use core_pack_api::SettingsInForce;
    use core_pack_api::decls::setting::Value;

    #[test]
    fn the_declared_defaults_read_as_todays_values() {
        let settings: SettingsInForce = crate::declaration().keys.iter().map(|key| (key.name.clone(), key.default.clone())).collect();
        let k = Keys::read(&settings);
        assert_eq!((k.effort_default, k.rows_default, k.list_depth), (Effort::Medium, 0, 80));
        assert_eq!(k.half_life_days("memory.contact"), 365.0);
        assert_eq!(k.half_life_days("memory.claim"), 28.0);
        assert_eq!(k.half_life_days("a-kind-no-row-names"), 28.0);
        assert_eq!(k.blend_weights, crate::linear_blend::BlendWeights::seed(), "the five seed weights read back from thousandths");
    }

    /// Evidence floors out of range, or weak above strong, are not taken and never clamped; nor is an entry of any
    /// other shape than the three passed over. No floors are read of a key that holds one: whoever needs them is
    /// refused, and told each such entry by name, and none of those beside it that read.
    #[test]
    fn floors_out_of_range_are_never_taken() {
        let map = |entries: &[(&str, Value)]| {
            let entry = |(name, value): &(&str, Value)| ((*name).to_owned(), value.clone());
            Value::Map(entries.iter().map(entry).collect())
        };
        let settings = |entries: &[(&str, Value)]| -> SettingsInForce {
            [(crate::keys::FLOOR, map(entries))].into()
        };
        let taken = |weak, strong| EvidenceFloors::checked(weak, strong).ok();

        let values = settings(&[
            ("default", floor_pair(20, 60)),
            ("5f", floor_pair(0, 100)),
            ("5f/memory.claim", floor_pair(15, 15)),
        ]);
        let k = Keys::read(&values);
        let floors = k.floors().expect("every entry reads");
        assert_eq!(floors.pair, taken(0.2, 0.6));
        assert_eq!(floors.by_space.get("5f").copied(), taken(0.0, 1.0));
        assert_eq!(floors.keyed["5f"].get("memory.claim").copied(), taken(0.15, 0.15));

        let (weak, strong) = (("weak", Value::Int(30)), ("strong", Value::Int(50)));
        let more = ("note", Value::Int(1));
        let in_words = ("strong", Value::Text("50".into()));
        let unread = [
            ("default", floor_pair(-1, 50)),
            ("default", floor_pair(30, 101)),
            ("default", floor_pair(60, 50)),
            ("default", map(&[strong.clone()])),
            ("default", map(&[weak.clone()])),
            ("default", map(&[weak.clone(), strong, more])),
            ("default", map(&[weak, in_words])),
            ("default", Value::Int(30)),
            ("5f", map(&[("memory.claim", floor_pair(30, 50))])),
            ("", floor_pair(30, 50)),
            ("a/b/c", floor_pair(30, 50)),
            ("/memory.claim", floor_pair(30, 50)),
            ("5f/", floor_pair(30, 50)),
            ("default/memory.claim", floor_pair(30, 50)),
        ];
        for (entry, value) in unread {
            let beside = |name| (name, floor_pair(20, 60));
            let values = settings(&[beside("5e"), (entry, value.clone()), beside("a//b"), beside("60")]);
            let k = Keys::read(&values);
            let refusal = k.floors().expect_err("an entry does not read");
            assert_eq!(refusal.word, words::INPUT_REFUSED);
            let names = |entry: &str| refusal.why.contains(&format!("{entry:?}"));
            assert!(names(entry) && names("a//b"), "{value:?}: {refusal}");
            assert!(!names("5e") && !names("60"), "{value:?}: {refusal}");
        }
    }
}

/// The reply as a caller that spelt the eleven-field form (`recall.form.reply`, FROZEN by the brief's section 8)
/// reads it: field by field, EXACTLY (postcard, nothing left over), as a pack built before the form's tail does. Every
/// reply of whole rows, not spread over time, must read so (one that says more says it in the form's tail, after these
/// fields): the stand-in doors of the body call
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
    declaration_pin::holds(&[crate::declaration()], "0.19.0 a20bb521fe8a54ed65ef2ba77c172905616f93813b48e112a68dfdada0d5fb87");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

#[test]
fn b11_run_history_presets_and_retention_defaults() {
    use core_pack_api::decls::grant::roles::{DELEGATE, MEMBER, STEWARD};
    use core_pack_api::decls::setting::Value;

    let d = declaration();
    for role in [MEMBER, DELEGATE, STEWARD] {
        let preset = d.words.role_presets.iter().find(|p| p.role == role).unwrap();
        for verb in [verbs::EXPLAIN, verbs::OUTCOME_PUT, verbs::RUN_DROP] {
            assert!(preset.powers.contains(&verb));
        }
        assert_eq!(preset.powers.contains(&verbs::PRUNE), role == STEWARD);
    }
    let default = |name| &d.keys.iter().find(|k| k.name == name).unwrap().default;
    assert_eq!(default(keys::RUNS_KEEP_FOR), &Value::Int(30));
    assert_eq!(default(keys::PRUNE_EVERY), &Value::Int(24));
}

mod run_bytes {
    use crate::forms::RunRow;
    use core_pack_api::base::Id;
    use core_pack_api::rows::{form, scope::Moment};
    use proptest::prelude::*;

    #[derive(serde::Serialize)]
    struct BeforeSeals {
        run: Id,
        act: Id,
        at: Moment,
    }

    proptest! {
        #[test]
        fn b11_old_run_bytes_are_open_and_only_a_valid_seal_extends_them(
            seed in any::<[u8; 32]>(),
            time in any::<u64>(),
            invalid in 2..=u8::MAX,
        ) {
            let act = Id::of(crate::RUN_PURPOSE, &[&seed]);
            let run = crate::run_of(act);
            let at = Moment(time);
            let old = BeforeSeals { run, act, at };
            let open = RunRow { run, act, at, sealed: false };
            let stored = form::encode(&old).unwrap();
            let mut wire = postcard::to_allocvec(&old).unwrap();
            prop_assert_eq!(form::decode::<RunRow>(&stored).unwrap(), open.clone());
            prop_assert_eq!(postcard::from_bytes::<RunRow>(&wire).unwrap(), open.clone());
            prop_assert_eq!(postcard::to_allocvec(&open).unwrap(), wire.clone());
            wire.push(invalid);
            prop_assert!(postcard::from_bytes::<RunRow>(&wire).is_err());
            let sealed = RunRow { sealed: true, ..open };
            let stored = form::encode(&sealed).unwrap();
            let wire = postcard::to_allocvec(&sealed).unwrap();
            prop_assert_eq!(form::decode::<RunRow>(&stored).unwrap(), sealed.clone());
            prop_assert_eq!(postcard::from_bytes::<RunRow>(&wire).unwrap(), sealed);
        }
    }
}
