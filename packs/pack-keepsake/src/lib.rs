//! The `keepsake` pack: custody and parent decisions for keeping one copy of a personal
//! model at a vault place.

pub mod custody;
mod declaration;
pub mod forms;
mod from_run;
pub mod stated;

pub use custody::KeepsakeBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::base::register::Name;

/// Pack name: every kind, verb, effect, form, and error word sits under `keepsake`.
pub const PACK: Name = Name::new("keepsake");

/// Purpose for deriving opaque keepsake request identifiers.
pub const REQUEST_ID_PURPOSE: Purpose = Purpose::new("keepsake.request_id");

/// Risky vault setting controlling new proposals and decisions after keep.
pub const PARENTS_YES_REQUIRED: Name = Name::new("keepsake.parents_yes_required");

/// Live risky vault setting blocking the named-parent route to file copies.
pub const NO_PARENT_COPY: Name = Name::new("keepsake.no_parent_copy");

/// Risky vault setting frozen when the file becomes a kept model.
pub const PARENT_ERASE_TAKES_IT: Name = Name::new("keepsake.parent_erase_takes_it");

/// Vault setting: the most UTF-8 bytes of text a stated training may hold when it is proposed.
pub const STATED_BYTES: Name = Name::new("keepsake.stated_bytes");

/// Live risky vault setting blocking `keepsake.delete`, and nothing else.
pub const NO_DELETE: Name = Name::new("keepsake.no_delete");

/// Live vault setting: the most branches one talk may ask for. Zero turns talk off.
pub const MAX_BRANCHES: Name = Name::new("keepsake.max_branches");

/// Live vault setting: the most tokens a talk may ask for in each branch. Zero turns talk off.
pub const MAX_OUTPUT_TOKENS: Name = Name::new("keepsake.max_output_tokens");

/// Declared table kinds (`Shape::Table`).
pub mod kinds {
    use core_pack_api::base::register::Name;

    /// Local-only pending proposals and parent decisions (`stays_on_one_machine`).
    pub const DRAFT: Name = Name::new("keepsake.draft");
    /// Travelling kept records made once at an absent id. Only their archive bit changes.
    pub const KEPT: Name = Name::new("keepsake.kept");
    /// Travelling participant links and subsequent decisions, one per act.
    pub const DECISION: Name = Name::new("keepsake.decision");
    /// Travelling Gate receipts, one per answered copy act.
    pub const COPY_RECORD: Name = Name::new("keepsake.copy_record");
    /// Core person entity kind bound via lineage and `goes_with`.
    pub const PERSON: Name = Name::new("people.person");
}

/// Declared unguarded effects.
pub mod effects {
    use core_pack_api::base::register::Name;

    pub const ROWS: Name = Name::new("keepsake.rows");
}

/// Declared direct-only public verbs.
pub mod verbs {
    use core_pack_api::base::register::Name;

    pub const LIST: Name = Name::new("keepsake.list");
    pub const READ: Name = Name::new("keepsake.read");
    pub const PROPOSE: Name = Name::new("keepsake.propose");
    pub const YES: Name = Name::new("keepsake.yes");
    pub const NO: Name = Name::new("keepsake.no");
    pub const PARENT_COPY: Name = Name::new("keepsake.parent_copy");
    pub const COPY: Name = Name::new("keepsake.copy");
    pub const ARCHIVE: Name = Name::new("keepsake.archive");
    pub const RESTORE: Name = Name::new("keepsake.restore");
    pub const DELETE: Name = Name::new("keepsake.delete");
    pub const TALK: Name = Name::new("keepsake.talk");
}

/// Declared pack refusal words.
pub mod words {
    use core_pack_api::base::register::Name;

    pub const INVALID: Name = Name::new("keepsake.invalid");
    pub const UNAVAILABLE: Name = Name::new("keepsake.unavailable");
    pub const NOT_PARENT: Name = Name::new("keepsake.not_parent");
    /// The model slot gave no whole answer. The refusal never says why.
    pub const CANNOT_CONTINUE: Name = Name::new("keepsake.cannot_continue");
}

/// Names of the `model` and `train` packs this one leans on, copied from what they publish.
pub mod leans_on {
    use core_pack_api::base::register::Name;

    pub const MODEL_SLOT: Name = Name::new("model.slot");
    /// Continues a text with a model file handed over by value. The host alone fills it.
    pub const MODEL_SLOT_CONTINUE: Name = Name::new("model.slot.continue");
    /// Reads one file of a training run's result, with the run's own pins.
    pub const TRAIN_RESULT_FILE: Name = Name::new("train.result.file");
}

/// Returns the compiled body for `pack-keepsake`.
pub fn body() -> KeepsakeBody {
    KeepsakeBody::new()
}

/// Walks every wire form named by `declaration()`, once each.
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod unit_tests {
    use super::*;
    use crate::custody::MODEL_FILE_NAME;
    use crate::forms::{
        Base, CopyReply, CopyTaken, DecisionArgs, FileMeta, ListReply, Made, PlaceArgs,
        ProposalArgs, ReadReply, Reply, ReplyState, RunLink, Stated, Summary, SummaryState,
        WhichArgs,
    };
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, REVERSIBLE_WORK};
    use core_pack_api::decls::grant::roles;
    use core_pack_api::decls::setting::{
        AbsentEnd, CompareRule, KeyDecl, Loss, Value as SettingValue, ValueType,
    };
    use core_pack_api::rows::scope::{Moment, Place};
    use core_pack_api::rows::store::{BlobHash, ReaderRule, Shape};
    use core_pack_api::{Access, BodyForm, FormNames, PlaceFrom, Undo, VerbDecl};
    use host_node::forms::Forms;
    use proptest::prelude::*;
    use serde_json::{Value, json};
    use std::collections::BTreeSet;

    fn sample_id(label: &str) -> Id {
        Id::of(Purpose::new("keepsake.unit_test"), &[label.as_bytes()])
    }

    fn valid_gguf_bytes(extra: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(8 + extra.len());
        bytes.extend_from_slice(b"GGUF");
        bytes.extend_from_slice(&3u32.to_le_bytes());
        bytes.extend_from_slice(extra);
        bytes
    }

    #[test]
    fn declaration_contract_and_form_walk() {
        let decl = declaration();
        assert_eq!(decl.name, Name::new("keepsake"));
        assert_eq!(decl.version, VERSION);
        assert_eq!(decl.body, BodyForm::Compiled);
        assert_eq!(decl.content_hash(), declaration().content_hash());
        assert!(decl.hooks.is_empty());
        assert!(decl.jobs.is_empty());
        assert!(decl.hears.is_empty());

        let verb_names: Vec<Name> = decl.verbs.iter().map(|v| v.name.clone()).collect();
        assert_eq!(
            verb_names,
            vec![
                verbs::LIST,
                verbs::READ,
                verbs::PROPOSE,
                verbs::YES,
                verbs::NO,
                verbs::PARENT_COPY,
                verbs::COPY,
                verbs::ARCHIVE,
                verbs::RESTORE,
                verbs::DELETE,
                verbs::TALK,
            ]
        );
        for verb in &decl.verbs {
            assert_eq!(verb.place, PlaceFrom::Call);
            assert!(
                decl.is_direct_only(verb),
                "{} must be direct-only",
                verb.name
            );
            if verb.name == verbs::PARENT_COPY || verb.name == verbs::COPY {
                assert_eq!(verb.access, Access::Read);
                assert_eq!(verb.input, forms::names::WHICH);
                assert_eq!(verb.output, forms::names::COPY);
                assert_eq!(verb.logged_in, Some(kinds::COPY_RECORD));
                let power = if verb.name == verbs::PARENT_COPY {
                    verbs::READ
                } else {
                    verbs::COPY
                };
                assert_eq!(verb.power, power);
                continue;
            }
            assert_eq!(verb.logged_in, None);
            if verb.name == verbs::TALK {
                // Every field: a read under its own power, one port line and no kept answer.
                let talk = VerbDecl {
                    answer_not_kept: true,
                    ..VerbDecl::read(verbs::TALK, forms::names::TALK, forms::names::BRANCHES)
                        .calling(leans_on::MODEL_SLOT, leans_on::MODEL_SLOT_CONTINUE)
                };
                assert_eq!(verb, &talk);
                continue;
            }
            assert!(verb.ports.is_empty());
            let ladder = [
                (&verbs::ARCHIVE, REVERSIBLE_WORK, Some(&verbs::RESTORE)),
                (&verbs::RESTORE, REVERSIBLE_WORK, Some(&verbs::ARCHIVE)),
                (&verbs::DELETE, DELETE_ITEMS, None),
            ];
            if let Some((_, class, back)) = ladder.iter().find(|(name, ..)| **name == verb.name) {
                assert_eq!(verb.power, verb.name);
                assert_eq!(verb.input, forms::names::WHICH);
                assert_eq!(verb.output, forms::names::WHICH);
                assert_eq!(verb.effects, vec![effects::ROWS]);
                let undo = back.map_or(Undo::OneWay, |verb| Undo::ByVerb { verb: verb.clone() });
                let class = class.clone();
                assert_eq!(verb.access, Access::Write { class, undo });
                let losses: &[Loss] = match back {
                    Some(_) => &[],
                    None => &[Loss::DataWithNoCopy],
                };
                assert_eq!(verb.losses, losses);
                continue;
            }
            assert!(verb.losses.is_empty());
            if verb.name == verbs::LIST || verb.name == verbs::READ {
                assert_eq!(verb.access, Access::Read);
                assert_eq!(verb.power, verbs::READ);
            } else {
                match &verb.access {
                    Access::Write { undo, .. } => assert!(undo.verb().is_none()),
                    Access::Read => panic!("{} must be a write", verb.name),
                }
                assert_eq!(verb.effects, vec![effects::ROWS]);
                let expected_power = if verb.name == verbs::PROPOSE {
                    verbs::PROPOSE
                } else {
                    verbs::READ
                };
                assert_eq!(verb.power, expected_power);
            }
        }

        let member_preset = decl
            .words
            .role_presets
            .iter()
            .find(|p| p.role == roles::MEMBER)
            .expect("Member role preset");
        assert!(member_preset.powers.contains(&verbs::READ));
        assert!(member_preset.powers.contains(&verbs::TALK));
        assert!(member_preset.powers.contains(&verbs::PROPOSE));
        assert_eq!(
            decl.grant_asked.powers,
            BTreeSet::from([leans_on::TRAIN_RESULT_FILE])
        );
        assert!(
            decl.words
                .role_presets
                .iter()
                .all(|p| !p.powers.contains(&verbs::COPY))
        );
        for power in [verbs::ARCHIVE, verbs::RESTORE, verbs::DELETE] {
            assert!(
                decl.words
                    .role_presets
                    .iter()
                    .all(|p| !p.powers.contains(&power)),
                "{power} is given by name alone"
            );
        }
        assert_eq!(decl.keys.len(), 7);
        for (limit, start) in [(MAX_BRANCHES, 8), (MAX_OUTPUT_TOKENS, 256)] {
            assert!(decl.keys.contains(&KeyDecl::new(
                limit,
                SettingValue::Int(start),
                SettingValue::Int(0),
                CompareRule::SmallerIsStricter,
            )));
        }
        assert!(
            decl.keys.contains(
                &KeyDecl::new(
                    NO_DELETE,
                    SettingValue::Bool(false),
                    SettingValue::Bool(true),
                    CompareRule::TrueIsStricter,
                )
                .risky()
            )
        );
        // Equal in every field, so also not risky and at the vault alone.
        assert!(
            decl.keys.contains(
                &KeyDecl::new(
                    STATED_BYTES,
                    SettingValue::Absent,
                    SettingValue::Int(0),
                    CompareRule::SmallerIsStricter,
                )
                .absent(AbsentEnd::Loosest, ValueType::Int)
            )
        );
        assert!(
            decl.keys.contains(
                &KeyDecl::new(
                    PARENT_ERASE_TAKES_IT,
                    SettingValue::Bool(false),
                    SettingValue::Bool(true),
                    CompareRule::TrueIsStricter,
                )
                .risky()
            )
        );
        assert!(
            decl.keys.contains(
                &KeyDecl::new(
                    NO_PARENT_COPY,
                    SettingValue::Bool(false),
                    SettingValue::Bool(true),
                    CompareRule::TrueIsStricter,
                )
                .risky()
            )
        );

        let draft = decl
            .kinds
            .iter()
            .find(|k| k.name == kinds::DRAFT)
            .expect("keepsake.draft");
        assert_eq!(draft.shape, Shape::Table);
        assert!(!draft.travels());
        assert!(draft.readers.is_undeclared());
        assert!(draft.goes_with.contains(&kinds::PERSON));

        let kept = decl
            .kinds
            .iter()
            .find(|k| k.name == kinds::KEPT)
            .expect("keepsake.kept");
        assert_eq!(kept.shape, Shape::Table);
        assert!(kept.travels());
        assert_eq!(kept.readers, ReaderRule::AnyoneInThePlace);
        assert!(kept.goes_with.is_empty());
        assert!(kept.erased_with.contains(&kinds::DECISION));
        let decision = decl
            .kinds
            .iter()
            .find(|k| k.name == kinds::DECISION)
            .unwrap();
        assert_eq!(decision.shape, Shape::Table);
        assert_eq!(decision.table, kinds::DECISION);
        assert!(decision.travels());
        assert!(decision.readers.is_undeclared());
        let log = decl
            .kinds
            .iter()
            .find(|k| k.name == kinds::COPY_RECORD)
            .unwrap();
        assert_eq!(log.table, kinds::COPY_RECORD);
        assert_eq!(log.shape, Shape::Table);
        assert!(log.travels());
        assert!(log.readers.is_undeclared());

        assert_eq!(
            decl.words.error_words,
            vec![
                words::INVALID,
                words::UNAVAILABLE,
                words::NOT_PARENT,
                words::CANNOT_CONTINUE,
            ]
        );

        let mut walk = FormNames::default();
        crate::forms(&mut walk);
        assert_eq!(walk.against(&decl), Ok(10));
    }

    fn sample_statement() -> Stated {
        Stated {
            base: Base::Named {
                name: "n".into(),
                revision_or_hash: "r".into(),
            },
            recipe: "c".into(),
            training_settings: "s".into(),
            trainer_revision: "t".into(),
            seed: Some(0),
            ran_on: "o".into(),
        }
    }

    #[test]
    fn host_node_forms_round_trip_and_strict_json_checks() {
        let core = core_gate::tables::core_decl().expect("core declaration");
        let decl = declaration();
        let forms = Forms::of(&core, &[decl], &[crate::forms]);

        // keepsake.list
        let list_in = forms
            .rpc_request_bytes(&verbs::LIST, json!({}))
            .expect("binding")
            .expect("valid {}");
        assert_eq!(
            postcard::from_bytes::<PlaceArgs>(&list_in),
            Ok(PlaceArgs::default())
        );
        assert!(
            forms
                .rpc_request_bytes(&verbs::LIST, json!({"extra": 1}))
                .expect("binding")
                .is_err()
        );
        // The selector is always one byte on the binary wire, and `{}` is `false`.
        assert_eq!(list_in, [0]);
        assert!(!PlaceArgs::default().archived);
        for (archived, byte) in [(false, 0u8), (true, 1)] {
            let asked = forms
                .rpc_request_bytes(&verbs::LIST, json!({"archived": archived}))
                .expect("binding")
                .expect("valid selector");
            assert_eq!(asked, [byte]);
            assert_eq!(
                postcard::from_bytes::<PlaceArgs>(&asked),
                Ok(PlaceArgs { archived })
            );
        }
        assert!(postcard::from_bytes::<PlaceArgs>(&[]).is_err());
        for bad in [json!({"archived": 1}), json!({"archived": null})] {
            assert!(
                forms
                    .rpc_request_bytes(&verbs::LIST, bad)
                    .expect("binding")
                    .is_err()
            );
        }

        let id = sample_id("k1");
        let p1 = sample_id("p1");
        let keeper = sample_id("keeper");
        let place = Place::whole_world(sample_id("world"));
        let bytes = valid_gguf_bytes(b"weights");
        let hash = BlobHash::of(&bytes);
        let corpus_hash = BlobHash::of(b"corpus");

        // keepsake.propose
        let propose_json = json!({
            "name": "Winter Keepsake",
            "parents": [p1.to_hex()],
            "corpus_hash": corpus_hash.to_hex(),
            "items": 42u64,
            "file": {
                "name": MODEL_FILE_NAME,
                "hash": hash.to_hex(),
                "size": bytes.len() as u64,
                "bytes": bytes,
            }
        });
        let propose_bytes = forms
            .rpc_request_bytes(&verbs::PROPOSE, propose_json)
            .expect("binding")
            .expect("valid proposal");
        let decoded: ProposalArgs = postcard::from_bytes(&propose_bytes).expect("decodes");
        assert_eq!(decoded.name, "Winter Keepsake");
        assert_eq!(decoded.file.hash, hash);
        assert_eq!(decoded.stated, None);
        assert_eq!(propose_bytes.last(), Some(&0), "none keeps its option tag");

        // Uppercase hash must be rejected in JSON.
        let bad_hash = json!({
            "name": "Winter Keepsake",
            "parents": [p1.to_hex()],
            "corpus_hash": corpus_hash.to_hex().to_uppercase(),
            "items": 42u64,
            "file": {
                "name": MODEL_FILE_NAME,
                "hash": hash.to_hex(),
                "size": bytes.len() as u64,
                "bytes": bytes,
            }
        });
        assert!(
            forms
                .rpc_request_bytes(&verbs::PROPOSE, bad_hash)
                .expect("binding")
                .is_err()
        );

        // Unknown field rejected.
        let unknown = json!({"id": id.to_hex(), "unexpected": true});
        assert!(
            forms
                .rpc_request_bytes(&verbs::READ, unknown)
                .expect("binding")
                .is_err()
        );

        // keepsake.archive, keepsake.restore & keepsake.delete name one id and echo it.
        for verb in [verbs::ARCHIVE, verbs::RESTORE, verbs::DELETE] {
            let which = json!({"id": id.to_hex()});
            let asked = forms
                .rpc_request_bytes(&verb, which.clone())
                .expect("binding")
                .expect("valid id");
            assert_eq!(
                postcard::from_bytes::<WhichArgs>(&asked),
                Ok(WhichArgs { id })
            );
            let echoed = forms.rpc_result_value(&verb, &asked).expect("echo json");
            assert_eq!(echoed, which);
            for bad in [
                json!({}),
                json!({"id": id.to_hex(), "archived": true}),
                json!({"id": id.to_hex().to_uppercase()}),
            ] {
                assert!(
                    forms
                        .rpc_request_bytes(&verb, bad)
                        .expect("binding")
                        .is_err()
                );
            }
        }

        // Duplicate key rejected by serde_json + serde.
        let dup_raw = format!(r#"{{"id":"{}","id":"{}"}}"#, id.to_hex(), id.to_hex());
        assert!(serde_json::from_str::<WhichArgs>(&dup_raw).is_err());

        // keepsake.yes & keepsake.no & outputs
        for verb in [verbs::YES, verbs::NO] {
            for words in ["  freely written\n", ""] {
                let bytes = forms
                    .rpc_request_bytes(&verb, json!({"id": id.to_hex(), "words": words}))
                    .expect("binding")
                    .expect("valid decision");
                assert_eq!(
                    postcard::from_bytes::<DecisionArgs>(&bytes).unwrap(),
                    DecisionArgs {
                        id,
                        words: words.into()
                    }
                );
            }
            for bad in [
                json!({"id": id.to_hex()}),
                json!({"id": id.to_hex(), "words": "", "parent": p1.to_hex()}),
            ] {
                assert!(
                    forms
                        .rpc_request_bytes(&verb, bad)
                        .expect("binding")
                        .is_err()
                );
            }
        }

        let summary = Summary {
            id,
            name: Some("Winter Keepsake".into()),
            parents: vec![p1],
            place,
            date: Moment(100),
            made: Some(Made { outside: keeper }),
            size: 15,
            state: SummaryState::Proposed,
            parent_count: 1,
        };
        let list_out = forms
            .rpc_result_value(
                &verbs::LIST,
                &postcard::to_allocvec(&ListReply {
                    items: vec![summary.clone()],
                })
                .unwrap(),
            )
            .expect("list json");
        assert_eq!(list_out["items"][0]["state"], "proposed");
        assert_eq!(
            list_out["items"][0]["made"],
            json!({"outside": keeper.to_hex()})
        );

        let read_reply = ReadReply {
            summary,
            corpus_hash,
            items: 42,
            keeper: Some(keeper),
            proposed_at: Moment(100),
            kept_at: None,
            file: FileMeta {
                name: MODEL_FILE_NAME.into(),
                hash,
                size: 15,
            },
            agreed: vec![],
            words: String::new(),
            settings_at_keep: None,
            decisions: vec![],
            copies: vec![],
            stated: None,
            run_link: None,
            archived: false,
        };
        let read_out = forms
            .rpc_result_value(&verbs::READ, &postcard::to_allocvec(&read_reply).unwrap())
            .expect("read json");
        assert_eq!(read_out["corpus_hash"], corpus_hash.to_hex());
        assert_eq!(read_out["file"]["hash"], hash.to_hex());
        assert!(read_out["file"].get("bytes").is_none());
        assert_eq!(read_out["kept_at"], Value::Null);
        assert_eq!(read_out["words"], "");
        assert_eq!(read_out.get("settings_at_keep"), Some(&Value::Null));
        assert_eq!(read_out["decisions"], json!([]));
        assert_eq!(read_out["copies"], json!([]));
        assert_eq!(read_out.get("stated"), Some(&Value::Null));
        assert_eq!(read_out["archived"], false);
        assert!(read_out.get("bytes").is_none());

        let mut record = read_reply;
        assert_eq!(read_out["summary"]["parent_count"], 1);
        assert_eq!(read_out["summary"].as_object().unwrap().len(), 9);
        assert_eq!(read_out.as_object().unwrap().len(), 15);
        record.summary.state = SummaryState::Kept;
        record.kept_at = Some(record.summary.date);
        record.settings_at_keep = Some(Default::default());
        record.copies.push(CopyTaken {
            who: p1,
            at: Moment(101),
        });
        record.stated = Some(sample_statement());
        record.run_link = Some(RunLink {
            run: sample_id("run"),
            result_pin: sample_id("result"),
            foreign_source: true,
        });
        let copy = CopyReply { record, bytes };
        for verb in [verbs::PARENT_COPY, verbs::COPY] {
            let output = forms
                .rpc_result_value(&verb, &postcard::to_allocvec(&copy).unwrap())
                .expect("copy json");
            assert_eq!(output["bytes"], json!(copy.bytes));
            assert_eq!(serde_json::from_value::<CopyReply>(output).unwrap(), copy);
        }
        let mut missing = copy.record;
        missing.summary.name = None;
        missing.summary.made = None;
        missing.keeper = None;
        missing.stated = None;
        let output = forms
            .rpc_result_value(&verbs::READ, &postcard::to_allocvec(&missing).unwrap())
            .expect("read without keeper");
        for path in ["/keeper", "/summary/name", "/summary/made", "/stated"] {
            assert_eq!(output.pointer(path), Some(&Value::Null));
        }
        assert_eq!(
            serde_json::from_value::<ReadReply>(output).unwrap(),
            missing
        );
        // The archive bit is the last byte of the record: no landed field moved for it.
        let active = postcard::to_allocvec(&missing).unwrap();
        missing.archived = true;
        let archived = postcard::to_allocvec(&missing).unwrap();
        let (last, landed) = active.split_last().unwrap();
        assert_eq!((last, archived.last()), (&0, Some(&1)));
        assert_eq!(landed, &archived[..archived.len() - 1]);
        let output = forms
            .rpc_result_value(&verbs::READ, &archived)
            .expect("archived read json");
        assert_eq!(output["archived"], true);

        for (state, expected) in [
            (ReplyState::Proposed, "proposed"),
            (ReplyState::Kept, "kept"),
            (ReplyState::Ended, "ended"),
        ] {
            let reply_out = forms
                .rpc_result_value(
                    &verbs::YES,
                    &postcard::to_allocvec(&Reply { id, state }).unwrap(),
                )
                .expect("reply json");
            assert_eq!(reply_out["state"], expected);
        }
    }

    proptest! {
        #[test]
        fn prop_plain_hash_strict_hex(raw in any::<[u8; 32]>()) {
            let hash = BlobHash(raw);
            let meta = FileMeta {
                name: MODEL_FILE_NAME.into(),
                hash,
                size: 8,
            };
            let encoded_json = serde_json::to_string(&meta).expect("json");
            let back: FileMeta = serde_json::from_str(&encoded_json).expect("back");
            prop_assert_eq!(back.hash, hash);

            let encoded_bin = postcard::to_allocvec(&meta).expect("bin");
            let back_bin: FileMeta = postcard::from_bytes(&encoded_bin).expect("back bin");
            prop_assert_eq!(back_bin.hash, hash);

            let hex = hash.to_hex();
            if hex.bytes().any(|b| b.is_ascii_alphabetic()) {
                let upper = json!({"name": MODEL_FILE_NAME, "hash": hex.to_uppercase(), "size": 8});
                prop_assert!(serde_json::from_value::<FileMeta>(upper).is_err());
            }
        }
    }
}
