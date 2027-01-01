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

#[test]
fn the_declared_defaults_read_as_todays_values() {
    use crate::body::Keys;
    use crate::effort_plan::Effort;
    let settings: core_pack_api::SettingsInForce = crate::declaration()
        .keys
        .iter()
        .map(|key| (key.name.clone(), key.default.clone()))
        .collect();
    let k = Keys::read(&settings);
    assert_eq!(
        (k.effort_default, k.rows_default, k.list_depth),
        (Effort::Medium, 0, 80)
    );
    assert_eq!(k.half_life_days("memory.contact"), 365.0);
    assert_eq!(k.half_life_days("memory.claim"), 28.0);
    assert_eq!(k.half_life_days("a-kind-no-row-names"), 28.0);
    assert_eq!(
        k.blend_weights,
        crate::linear_blend::BlendWeights::seed(),
        "the five seed weights read back from thousandths"
    );
}

#[path = "../tests/recall_ranking/legacy.rs"]
mod legacy;

pub(crate) fn reads_exactly(reply: &forms::Reply) -> bool {
    let bytes = postcard::to_allocvec(reply).expect("a reply encodes");
    matches!(postcard::take_from_bytes::<legacy::LegacyReply>(&bytes), Ok((_, rest)) if rest.is_empty())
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
        let preset = d
            .words
            .role_presets
            .iter()
            .find(|p| p.role == role)
            .unwrap();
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
