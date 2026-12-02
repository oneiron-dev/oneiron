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
    use crate::effort_plan::{Effort, EffortProfile};
    use crate::keys;
    use core_pack_api::SettingsInForce;
    use core_pack_api::decls::setting::Value;
    use proptest::prelude::*;

    fn map(entries: &[(&str, Value)]) -> Value {
        Value::Map(entries.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect())
    }

    #[test]
    fn with_no_value_every_key_reads_todays_default() {
        let k = Keys::read(&SettingsInForce::new());
        assert_eq!((k.effort_default, k.deadline_call, k.deadline_default, k.rows_default, k.list_depth), (Effort::Medium, 100, 5_000, 20, 80));
        assert_eq!(k.reader_tokens(None), Some(4_000));
        assert_eq!((k.floors.pair.floor, k.floors.pair.strong), (0.3, 0.5));
        assert_eq!(k.half_life_days("a-kind-no-row-names"), 28.0);
        assert_eq!(k.profile(Effort::Max), EffortProfile::today(Effort::Max));
    }

    #[test]
    fn the_declared_defaults_read_as_todays_values() {
        let settings: SettingsInForce = crate::declaration().keys.iter().map(|key| (key.name.clone(), key.default.clone())).collect();
        let k = Keys::read(&settings);
        assert_eq!((k.effort_default, k.rows_default, k.list_depth), (Effort::Medium, 20, 80));
        assert_eq!(k.half_life_days("person"), 365.0);
        assert_eq!(k.half_life_days("notification"), 7.0);
        assert_eq!(k.half_life_days("a-kind-no-row-names"), 28.0);
        assert_eq!(k.blend_weights, crate::linear_blend::BlendWeights::seed(), "the five seed weights read back from thousandths");
        for effort in Effort::ALL {
            assert_eq!(k.profile(effort), EffortProfile::today(effort), "{effort:?}");
        }
    }

    #[test]
    fn none_skips_a_reader_and_a_named_reader_takes_its_own_budget() {
        let budget = map(&[("default", Value::Text("none".into())), ("small-model", Value::Int(800))]);
        let k = Keys::read(&[(keys::READER_BUDGET, budget)].into_iter().collect());
        assert_eq!((k.reader_tokens(None), k.reader_tokens(Some("small-model")), k.reader_tokens(Some("other"))), (None, Some(800), None));
    }

    proptest! {
        /// Floors out of range, or weak above strong, are not taken (the check refuses, never clamps): the pair
        /// before it stands. A pair in range is taken, keyed by space and kind.
        #[test]
        fn floors_out_of_range_are_never_taken(weak in -50_i64..200, strong in -50_i64..200) {
            let pair = map(&[("weak", Value::Int(weak)), ("strong", Value::Int(strong))]);
            let floors = map(&[("default", pair.clone()), ("space-a/memory.record", pair)]);
            let k = Keys::read(&[(keys::FLOOR, floors)].into_iter().collect());
            let in_range = (0..=100).contains(&weak) && (0..=100).contains(&strong) && weak <= strong;
            let expected = if in_range { (weak as f32 / 100.0, strong as f32 / 100.0) } else { (0.3, 0.5) };
            prop_assert_eq!((k.floors.pair.floor, k.floors.pair.strong), expected);
            prop_assert_eq!(k.floors.keys_space("space-a"), in_range);
        }
    }
}
