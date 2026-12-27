//! The declaration's own tests (the pure rules carry theirs in their modules).

use crate::*;
use core_pack::validate;
use core_pack_api::{CompiledBody, Declaration};

/// The declaration validates, its pin is stable and the body's, and its bytes read back.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_its_bytes_read_back() {
    let decl = declaration();
    validate(&decl).expect("the artifacts pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()));
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    for word in words::ALL.iter().chain(receipts::ALL) {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

mod properties {


    use crate::body::{decode, encode};
    use crate::forms::{VersionAsked};
    use crate::{file_key, words};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use proptest::prelude::*;

    const TEST: Purpose = Purpose::new("artifacts.tests");

    proptest! {
        /// A form is read in exactly its bytes: one byte after it and it does not read.
        #[test]
        fn a_form_followed_by_a_byte_is_refused(version in any::<u64>(), tail in any::<u8>(), name in "[a-z]{1,8}") {
            let asked = VersionAsked { artifact: file_key(Id::of(TEST, &[name.as_bytes()])), version };
            let mut bytes = encode(&asked);
            prop_assert_eq!(decode::<VersionAsked>(&bytes, "the form").ok(), Some(asked));
            bytes.push(tail);
            prop_assert_eq!(decode::<VersionAsked>(&bytes, "the form").map_err(|refusal| refusal.word).err(), Some(words::UNREADABLE));
        }
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.5.0 67f2a0f2a4adbbf74797fa1ce0c0a2892e764b8f486b3511d31f9c74ab90df2c");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

mod pages {
    use crate::body::encode;
    use crate::forms::*;
    use crate::{
        body, declaration, file_key, keys, kinds, pointer_key, receipts, verbs, version_key, words,
    };
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::base::register::Name;
    use core_pack_api::decls::grant::{Holder, Reach};
    use core_pack_api::decls::setting::Value;
    use core_pack_api::rows::scope::Place;
    use core_pack_api::rows::store::{BlobHash, View};
    use core_pack_api::{ActInput, Audience};
    use proofs_host::models::id;
    use proofs_host::{Build, Vault, decode, done, refused};

    fn desk() -> Place {
        Place::whole_world(id("desk"))
    }

    fn vault() -> Vault {
        let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
        v.install(&declaration());
        v
    }

    fn edit(previous: Option<&Revised>, blocks: &[(&str, &str)]) -> Revise {
        Revise {
            previous: previous.map(|r| FileVersion {
                file: r.manifest.file,
                version: r.manifest.version,
            }),
            name: "page.txt".into(),
            blocks: blocks
                .iter()
                .map(|&(id, text)| Block {
                    id: id.into(),
                    producer_id: Some(id.into()),
                    text: text.into(),
                })
                .collect(),
            replacements: vec![],
            code_digest: BlobHash::of(b"producer"),
            schema_digest: BlobHash::of(b"schema"),
            meaning_hash: BlobHash::of(b"first meaning"),
            clean: true,
        }
    }

    fn page(v: &mut Vault) -> Revised {
        v.owner(verbs::REVISE, &edit(None, &[("a", "first")]), desk())
    }

    fn quote(v: &mut Vault, file: Id, block: &str, start: u64, end: u64) -> Id {
        let on = CommentOn::Quote {
            version: 1,
            block_id: block.into(),
            span: TextSpan { start, end },
        };
        let asked = CommentAsked {
            artifact: file_key(file),
            on,
            text: "@recipient copied feedback".into(),
        };
        v.owner::<_, Commented>(verbs::COMMENT, &asked, desk())
            .thread
    }

    fn view(v: &mut Vault, file: Id) -> ReviewView {
        v.owner(
            verbs::REVIEW_VIEW,
            &ArtifactAsked {
                artifact: file_key(file),
            },
            desk(),
        )
    }

    #[test]
    fn p20_revise_anchored_carry_dispositions_emoji_and_meaning_hash_picks() {
        let mut v = vault();
        let first: Revised = v.owner(
            verbs::REVISE,
            &edit(
                None,
                &[
                    ("face", "é🙂!"),
                    ("old", "word"),
                    ("double", "twice"),
                    ("gone", "lost"),
                    ("rename", "title"),
                    ("kept", "here"),
                ],
            ),
            desk(),
        );
        let file = first.manifest.file;
        let face = quote(&mut v, file, "face", 1, 2);
        quote(&mut v, file, "old", 0, 4);
        let double = quote(&mut v, file, "double", 0, 5);
        let gone = quote(&mut v, file, "gone", 0, 4);
        quote(&mut v, file, "rename", 0, 5);
        quote(&mut v, file, "kept", 0, 4);
        let initial = view(&mut v, file);
        let original = initial
            .carry
            .anchors
            .iter()
            .find(|(q, _)| q.thread == face)
            .unwrap()
            .0
            .clone();
        assert_eq!(
            (&*original.prefix, &*original.quote, &*original.suffix),
            ("é", "🙂", "!")
        );
        let pick = PickAsked {
            basis: initial.basis,
            thread: face,
            expected: None,
            decision: "yes".into(),
        };
        let prior: ReviewPick = v.owner(verbs::REVIEW_PICK, &pick, desk());
        assert_eq!(
            refused(v.owner_answer(verbs::REVIEW_PICK, &pick, desk())).word,
            words::STALE_REVIEW
        );
        let mut next = edit(
            Some(&first),
            &[
                ("old", "unrelated"),
                ("face", "àé🙂!"),
                ("new", "word"),
                ("two", "twice twice"),
                ("new_title", "title"),
                ("kept", "here"),
                ("another", "title"),
            ],
        );
        next.replacements.push(Replacement {
            original_revision: 1,
            original_block: "rename".into(),
            target_block: "new_title".into(),
        });
        let second: Revised = v.owner(verbs::REVISE, &next, desk());
        let c = &second.carry;
        assert_eq!((c.kept, c.moved, c.exact_quote, c.replaced), (1, 1, 1, 1));
        assert_eq!((&c.ambiguous, &c.detached), (&vec![double], &vec![gone]));
        let (q, placed) = c.anchors.iter().find(|(q, _)| q.thread == face).unwrap();
        assert_eq!(q, &original);
        assert!(matches!(
            placed,
            CarryDisposition::Placed {
                span: TextSpan { start: 2, end: 3 },
                ..
            }
        ));
        let typo = view(&mut v, file);
        assert_eq!(typo.carry, *c);
        assert_eq!(typo.picks[0].pick, prior);
        assert!(typo.picks[0].needs_reconfirmation);
        let mut confirm = PickAsked {
            expected: Some(prior.id),
            ..pick
        };
        for stale in [
            confirm.basis,
            ReviewBasis {
                semantic_revision: 99,
                ..typo.basis
            },
            ReviewBasis {
                meaning_hash: BlobHash::of(b"wrong"),
                ..typo.basis
            },
        ] {
            confirm.basis = stale;
            let err = refused(v.owner_answer(verbs::REVIEW_PICK, &confirm, desk()));
            assert_eq!(err.word, words::STALE_REVIEW);
        }
        v.put_setting(keys::REVIEW_ALLOW_TYPO_RECONFIRM, Value::Bool(false));
        assert!(view(&mut v, file).picks.is_empty());
        v.put_setting(keys::REVIEW_ALLOW_TYPO_RECONFIRM, Value::Bool(true));
        confirm.basis = typo.basis;
        let _: ReviewPick = v.owner(verbs::REVIEW_PICK, &confirm, desk());
        assert!(!view(&mut v, file).picks[0].needs_reconfirmation);
        let changed = Revise {
            meaning_hash: BlobHash::of(b"new meaning"),
            ..edit(Some(&second), &[("face", "àé🙂!")])
        };
        let _: Revised = v.owner(verbs::REVISE, &changed, desk());
        let current = view(&mut v, file);
        assert!(current.picks.is_empty());
        assert_ne!(
            current.basis.semantic_revision,
            typo.basis.semantic_revision
        );
        assert!(current.carry.anchors.iter().any(|(q, _)| q == &original));
        let again = PickAsked {
            basis: current.basis,
            expected: None,
            ..confirm
        };
        let _: ReviewPick = v.owner(verbs::REVIEW_PICK, &again, desk());
    }

    #[test]
    fn p20_desk_wip_external_clean_pin_survives_and_repoint_preserves_data() {
        let mut v = vault();
        v.never_ask_for(core_pack_api::decls::checkin::classes::OUTBOUND_SEND);
        let first = page(&mut v);
        let file = first.manifest.file;
        let artifact = file_key(file);
        let publish = Publish {
            artifact: artifact.clone(),
            version: 1,
            pointer: Pointer::Published,
            tier: Some(Tier::PlaceMembers),
        };
        let pointer = pointer_key(&artifact, Pointer::Published);
        let publish_frame = ActInput {
            args: encode(&publish),
            binds: vec![version_key(file, 1), artifact.clone(), pointer.clone()],
            ..ActInput::default()
        };
        let sent = v.owner_frame(verbs::PUBLISH, publish_frame, desk());
        v.done_or_confirmed(sent, &verbs::PUBLISH);
        let share = |v: &mut Vault, policy| {
            let asked = Share {
                file,
                scope: ShareScope::External,
                policy,
            };
            v.owner::<_, Shared>(verbs::SHARE, &asked, desk()).share
        };
        let external = share(&mut v, None);
        let live = share(&mut v, Some(PointerPolicy::Preview));
        let pin = share(&mut v, Some(PointerPolicy::Pin(1)));
        let wip = Revise {
            clean: false,
            ..edit(Some(&first), &[("a", "draft")])
        };
        let draft: Revised = v.owner(verbs::REVISE, &wip, desk());
        let read = |v: &mut Vault, share| {
            v.owner::<_, BytesRead>(verbs::PAGE_READ, &PageRead { file, share }, desk())
                .version
        };
        assert_eq!(read(&mut v, None), 2);
        assert_eq!(read(&mut v, Some(external)), 1);
        assert_eq!(read(&mut v, Some(live)), 2);
        let move_to = |v: &mut Vault, expected, version| {
            let repoint = Repoint {
                artifact: artifact.clone(),
                pointer: Pointer::Published,
                expected,
                version,
            };
            v.owner_frame(
                verbs::REPOINT,
                ActInput {
                    args: encode(&repoint),
                    binds: vec![version_key(file, version), pointer.clone()],
                    ..ActInput::default()
                },
                desk(),
            )
        };
        assert_eq!(refused(move_to(&mut v, 1, 2)).word, words::NOT_CLEAN);
        let last: Revised = v.owner(
            verbs::REVISE,
            &edit(Some(&draft), &[("a", "ready")]),
            desk(),
        );
        assert_eq!(read(&mut v, Some(external)), 1);
        done(move_to(&mut v, 1, 3), &verbs::REPOINT);
        assert_eq!(read(&mut v, Some(external)), 3);
        assert_eq!(read(&mut v, Some(pin)), 1);
        done(move_to(&mut v, 3, 1), &verbs::REPOINT);
        assert_eq!(read(&mut v, Some(external)), 1);
        assert_eq!(read(&mut v, None), 3);
        for rev in [first, draft, last] {
            let named = FileVersion {
                file,
                version: rev.manifest.version,
            };
            assert_eq!(
                v.owner::<_, RevisionManifest>(verbs::REVISION, &named, desk()),
                rev.manifest
            );
        }
    }

    fn feedback(args: &impl serde::Serialize, to: &[Id]) -> ActInput {
        ActInput {
            args: encode(args),
            audience: to.iter().copied().map(Audience::Person).collect(),
            ..ActInput::default()
        }
    }

    #[test]
    fn p20_review_batch_settle_idempotent_wake_and_structured_recipients_only() {
        let mut v = vault();
        let recipient = v.let_in_agent("recipient", Some(desk()));
        let agent = recipient.person.0;
        let file = page(&mut v).manifest.file;
        let thread = quote(&mut v, file, "a", 0, 5);
        let basis = view(&mut v, file).basis;
        let decision = PickAsked {
            basis,
            thread,
            expected: None,
            decision: "@recipient copied feedback".into(),
        };
        let pick: ReviewPick = v.owner(verbs::REVIEW_PICK, &decision, desk());
        let settle = Settle {
            basis,
            picks: vec![pick.id],
            recipients: vec![agent],
        };
        let rows = |v: &mut Vault, table: &Name| v.host().gate().store_snapshot().scan(table, b"");
        let grants = rows(&mut v, &core_grant::rows::TABLE_GRANT);
        for (intent, audience) in [
            (vec![], vec![]),
            (vec![agent], vec![]),
            (vec![id("unadmitted")], vec![id("unadmitted")]),
        ] {
            let bad = Settle {
                recipients: intent,
                ..settle.clone()
            };
            let answer = v.owner_frame(
                verbs::REVIEW_BATCH_SETTLE,
                feedback(&bad, &audience),
                desk(),
            );
            assert_eq!(refused(answer).word, words::REVIEW_REFUSED);
        }
        assert!(rows(&mut v, &kinds::REVIEW_DELIVERY).is_empty());
        let submit = |v: &mut Vault, asked: &Settle, word| -> ReviewBatch {
            let input = feedback(asked, &[agent]);
            let answer = v.owner_frame(verbs::REVIEW_BATCH_SETTLE, input, desk());
            let (out, receipt) = done(answer, &verbs::REVIEW_BATCH_SETTLE);
            assert_eq!(receipt.word, Some(word));
            decode(&out)
        };
        let batch = submit(&mut v, &settle, receipts::SETTLED);
        assert_eq!(batch.picks, vec![pick.clone()]);
        assert_eq!(batch.mode, SettleMode::Live);
        assert_eq!(submit(&mut v, &settle, receipts::REPLAYED), batch);
        v.close();
        v.reopen();
        assert_eq!(submit(&mut v, &settle, receipts::REPLAYED), batch);
        let deliveries = rows(&mut v, &kinds::REVIEW_DELIVERY);
        assert_eq!(deliveries.len(), 1);
        let (key, row) = &deliveries[0];
        let delivery: ReviewBatchDelivery = row.read_in_form().unwrap();
        assert_eq!(delivery.contract, "review.batch.deliver");
        assert_eq!(delivery.recipient, agent);
        assert_eq!(row.stamp.who, delivery.sender);
        assert_eq!(
            key,
            &[
                agent.to_stored().as_slice(),
                &delivery.delivery_id.to_stored()
            ]
            .concat()
        );
        assert_eq!(rows(&mut v, &kinds::REVIEW_BATCH).len(), 1);
        assert_eq!(grants, rows(&mut v, &core_grant::rows::TABLE_GRANT));
        assert!(rows(&mut v, &kinds::POINTER).is_empty());
        let inbox = |v: &mut Vault| {
            let request = ArtifactAsked {
                artifact: file_key(file),
            };
            v.done_by::<_, ReviewView>(
                Some(recipient.key.clone()),
                verbs::REVIEW_VIEW,
                &request,
                desk(),
            )
            .batches
        };
        assert_eq!(inbox(&mut v), vec![batch.clone()]);
        v.put_setting(keys::REVIEW_SETTLE_MODE, Value::Text("draft".into()));
        let update = PickAsked {
            expected: Some(pick.id),
            decision: "no".into(),
            ..decision
        };
        let new: ReviewPick = v.owner(verbs::REVIEW_PICK, &update, desk());
        let draft = Settle {
            picks: vec![new.id],
            ..settle
        };
        let frozen = submit(&mut v, &draft, receipts::DRAFTED);
        assert_eq!(frozen.picks, vec![new]);
        assert_eq!(inbox(&mut v), vec![batch]);
        let push = Deliver {
            file,
            batch: frozen.id,
            recipients: vec![agent],
        };
        for expected in [receipts::DELIVERED, receipts::REPLAYED] {
            let answer = v.owner_frame(
                verbs::REVIEW_BATCH_DELIVER,
                feedback(&push, &[agent]),
                desk(),
            );
            assert_eq!(
                done(answer, &verbs::REVIEW_BATCH_DELIVER).1.word,
                Some(expected)
            );
        }
        assert_eq!(inbox(&mut v).len(), 2);
        assert_eq!(rows(&mut v, &kinds::REVIEW_DELIVERY).len(), 2);
        v.erase(&file_key(file), desk());
        for table in [
            kinds::MANIFEST,
            kinds::REVIEW_ANCHOR,
            kinds::REVIEW_PICK,
            kinds::REVIEW_BATCH,
            kinds::REVIEW_DELIVERY,
        ] {
            assert!(
                rows(&mut v, &table).is_empty(),
                "{table} must go with the file"
            );
        }
    }

    #[test]
    fn p20_policy_seed_authorized_override_and_unauthorized_attempt_evidence() {
        let mut v = vault();
        let member = v.let_in("reader", Some(desk()));
        let set = Name::new("setting.set");
        v.give(
            Holder::person(member.person),
            None,
            std::slice::from_ref(&set),
            Reach::Vault,
        );
        let file = page(&mut v).manifest.file;
        let defaults = |v: &mut Vault| view(v, file).defaults;
        assert_eq!(
            defaults(&mut v),
            ReviewDefaults {
                follow_latest_private: true,
                follow_latest_circle: true,
                external_follow_live: false,
                settle_mode: SettleMode::Live,
                allow_typo_reconfirm: true,
            }
        );
        for (key, value) in [
            (keys::FOLLOW_LATEST_PRIVATE, Value::Bool(false)),
            (keys::FOLLOW_LATEST_CIRCLE, Value::Bool(false)),
            (keys::EXTERNAL_FOLLOW_LIVE, Value::Bool(true)),
            (keys::REVIEW_SETTLE_MODE, Value::Text("draft".into())),
            (keys::REVIEW_ALLOW_TYPO_RECONFIRM, Value::Bool(false)),
        ] {
            let before = defaults(&mut v);
            let history = v.setting_history_snapshot();
            let denied = refused(v.set(Some(member.key.clone()), key.clone(), value.clone()));
            assert_eq!(denied.word.as_str(), "setting.risky_needs_owner", "{key}");
            assert_eq!(v.setting_history_snapshot(), history);
            assert_eq!(defaults(&mut v), before);
            v.put_setting(key, value);
            assert_ne!(v.setting_history_snapshot(), history);
            assert_ne!(defaults(&mut v), before);
        }
        assert_eq!(
            defaults(&mut v),
            ReviewDefaults {
                follow_latest_private: false,
                follow_latest_circle: false,
                external_follow_live: true,
                settle_mode: SettleMode::Draft,
                allow_typo_reconfirm: false,
            }
        );
    }
}
