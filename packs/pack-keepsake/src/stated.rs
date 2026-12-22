//! What a keeper says of a model's training, word for word, and the one limit on how much.
//!
//! The pack judges none of it. No base is looked up, no recipe is run and no trainer need be
//! known.

use crate::{STATED_BYTES, words};
use core_pack_api::SettingsInForce;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use serde::{Deserialize, Serialize};

/// The keeper's own account of a training. Every text is kept verbatim.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stated {
    pub base: Base,
    pub recipe: String,
    pub training_settings: String,
    pub trainer_revision: String,
    /// `Some(0)` states a seed of zero. `None` states no seed.
    pub seed: Option<u64>,
    pub ran_on: String,
}

/// What the training started from, in wire order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Base {
    FromScratch,
    Named {
        name: String,
        revision_or_hash: String,
    },
}

impl Stated {
    /// UTF-8 bytes of all the texts together, or `None` if a `u64` cannot count them.
    fn text_bytes(&self) -> Option<u64> {
        // Neither pattern has a `..`, so a text added to the form must be counted to compile.
        let Stated {
            base,
            recipe,
            training_settings,
            trainer_revision,
            seed: _,
            ran_on,
        } = self;
        let (name, revision_or_hash) = match base {
            Base::FromScratch => ("", ""),
            Base::Named {
                name,
                revision_or_hash,
            } => (name.as_str(), revision_or_hash.as_str()),
        };
        [
            name,
            revision_or_hash,
            recipe,
            training_settings,
            trainer_revision,
            ran_on,
        ]
        .iter()
        .try_fold(0u64, |sum, text| {
            sum.checked_add(u64::try_from(text.len()).ok()?)
        })
    }
}

/// Asked once, at proposal and before the file is staged. An admitted statement is never priced
/// again, whatever the setting becomes.
pub(crate) fn check_budget(
    stated: Option<&Stated>,
    settings: &SettingsInForce,
) -> Result<(), Refusal> {
    let Some(stated) = stated else {
        return Ok(());
    };
    // A value that is not positive allows no bytes, and so does one that cannot be read.
    let most = match settings.get(&STATED_BYTES) {
        Some(Value::Int(most)) => u64::try_from(*most).unwrap_or(0),
        _ => 0,
    };
    match stated.text_bytes() {
        Some(bytes) if bytes <= most => Ok(()),
        _ => Err(Refusal::new(
            words::INVALID,
            format!(
                "the stated training is longer than {} allows",
                STATED_BYTES.as_str()
            ),
        )),
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;
    use crate::custody::{MODEL_FILE_NAME, derive_request_id, validate_proposal};
    use crate::forms::{ProposalArgs, ProposalFile};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::scope::{Moment, Place};
    use core_pack_api::rows::store::BlobHash;
    use proptest::prelude::*;

    fn statement() -> impl Strategy<Value = Stated> {
        let base = prop_oneof![
            Just(Base::FromScratch),
            (".{0,6}", ".{0,6}").prop_map(|(name, revision_or_hash)| Base::Named {
                name,
                revision_or_hash,
            }),
        ];
        let texts = proptest::array::uniform4(".{0,6}");
        (base, texts, any::<Option<u64>>()).prop_map(|(base, texts, seed)| {
            let [recipe, training_settings, trainer_revision, ran_on] = texts;
            Stated {
                base,
                recipe,
                training_settings,
                trainer_revision,
                seed,
                ran_on,
            }
        })
    }

    // Counted by hand, apart from the code under test.
    fn bytes_of(stated: &Stated) -> i64 {
        let base = match &stated.base {
            Base::FromScratch => 0,
            Base::Named {
                name,
                revision_or_hash,
            } => name.len() + revision_or_hash.len(),
        };
        let rest = stated.recipe.len()
            + stated.training_settings.len()
            + stated.trainer_revision.len()
            + stated.ran_on.len();
        (base + rest) as i64
    }

    fn request_id(stated: Option<Stated>) -> Id {
        let id = |label: &[u8]| Id::of(Purpose::new("keepsake.test.stated"), &[label]);
        let bytes = b"GGUF\x03\0\0\0".to_vec();
        let args = ProposalArgs {
            name: "Model".into(),
            parents: vec![id(b"parent")],
            corpus_hash: BlobHash::of(b"corpus"),
            items: 1,
            file: ProposalFile {
                name: MODEL_FILE_NAME.into(),
                hash: BlobHash::of(&bytes),
                size: bytes.len() as u64,
                bytes,
            },
            stated,
        };
        let terms = validate_proposal(&args).expect("valid");
        let place = Place::whole_world(id(b"world"));
        derive_request_id(&[7; 32], &terms, &place, id(b"keeper"), Moment(10))
    }

    proptest! {
        #[test]
        fn the_budget_is_the_exact_count_of_every_text(
            stated in statement(),
            over in 0i64..4,
            low in i64::MIN..=0,
        ) {
            let bytes = bytes_of(&stated);
            let settings = |most| SettingsInForce::from([(STATED_BYTES, Value::Int(most))]);
            let check = |settings: &SettingsInForce| check_budget(Some(&stated), settings);
            prop_assert_eq!(check(&settings(bytes + over)), Ok(()));
            if bytes > 0 {
                let refusal = check(&settings(bytes - 1)).unwrap_err();
                prop_assert_eq!(refusal.word, words::INVALID);
                prop_assert!(refusal.why.contains("keepsake.stated_bytes"));
            }
            let unreadable = SettingsInForce::from([(STATED_BYTES, Value::Bool(true))]);
            for none_allowed in [settings(low), unreadable, SettingsInForce::new()] {
                prop_assert_eq!(check(&none_allowed).is_ok(), bytes == 0);
                prop_assert_eq!(check_budget(None, &none_allowed), Ok(()));
            }
        }

        #[test]
        fn a_statement_keeps_its_value_and_its_option_tags_in_both_encodings(
            stated in proptest::option::of(statement()),
        ) {
            let wire = postcard::to_allocvec(&stated).unwrap();
            prop_assert_eq!(wire[0], u8::from(stated.is_some()));
            prop_assert_eq!(postcard::take_from_bytes(&wire), Ok((stated.clone(), &[][..])));
            let text = serde_json::to_value(&stated).unwrap();
            prop_assert_eq!(serde_json::from_value::<Option<Stated>>(text).unwrap(), stated);
        }

        #[test]
        fn the_request_id_freezes_the_whole_statement(
            one in proptest::option::of(statement()),
            two in proptest::option::of(statement()),
        ) {
            let same = one == two;
            prop_assert_eq!(request_id(one.clone()), request_id(one.clone()));
            prop_assert_eq!(request_id(one) == request_id(two), same);
        }
    }
}
