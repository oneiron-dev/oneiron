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
    declaration_pin::holds(&[crate::declaration()], "0.10.0 9ec18c3f3a93aa43887217bd5720626d6d5df29b8a42a065f0d3fd3d490e6f69");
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
    fn p20_archiving_the_anchor_revision_hides_its_pick_until_restored() {
        let mut v = vault();
        let agent = v.let_in_agent("recipient", Some(desk())).person.0;
        let first = page(&mut v);
        let file = first.manifest.file;
        let edit = edit(Some(&first), &[("a", "first")]);
        let second: Revised = v.owner(verbs::REVISE, &edit, desk());
        assert_eq!(first.manifest.display_hash, second.manifest.display_hash);
        let comment = CommentAsked {
            artifact: file_key(file),
            on: CommentOn::Quote {
                version: 2,
                block_id: "a".into(),
                span: TextSpan { start: 0, end: 5 },
            },
            text: "new thread".into(),
        };
        let thread = v.owner::<_, Commented>(verbs::COMMENT, &comment, desk()).thread;
        let mut decision = PickAsked {
            basis: view(&mut v, file).basis,
            thread,
            expected: None,
            decision: "keep".into(),
        };
        let pick: ReviewPick = v.owner(verbs::REVIEW_PICK, &decision, desk());
        let named = FileVersion { file, version: 2 };
        let _: FileVersion = v.owner(verbs::VERSION_ARCHIVE, &named, desk());
        v.reopen();
        let previous = view(&mut v, file);
        assert_eq!(previous.basis.version, 1);
        assert!(previous.carry.anchors.is_empty());
        assert!(previous.picks.is_empty(), "a pick cannot precede its anchor");
        decision.basis = previous.basis;
        assert_eq!(
            refused(v.owner_answer(verbs::REVIEW_PICK, &decision, desk())).word,
            words::NO_SUCH_THREAD
        );
        let settle = Settle {
            basis: previous.basis,
            picks: vec![pick.id],
            recipients: vec![agent],
        };
        let input = feedback(&settle, &[agent]);
        let answer = v.owner_frame(verbs::REVIEW_BATCH_SETTLE, input, desk());
        assert_eq!(refused(answer).word, words::STALE_REVIEW);
        let _: FileVersion = v.owner(verbs::VERSION_RESTORE, &named, desk());
        let restored = view(&mut v, file);
        assert_eq!(restored.carry.anchors.len(), 1);
        assert_eq!(restored.picks[0].pick, pick);
        assert!(!restored.picks[0].settled);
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
        let preview = share(&mut v, Some(PointerPolicy::Preview));
        let live = share(&mut v, Some(PointerPolicy::LiveDraft));
        let pin = share(&mut v, Some(PointerPolicy::Pin(1)));
        let wip = Revise {
            clean: false,
            ..edit(Some(&first), &[("a", "draft")])
        };
        let draft: Revised = v.owner(verbs::REVISE, &wip, desk());
        let read = |v: &mut Vault, share| {
            v.owner::<_, BytesRead>(
                verbs::PAGE_READ,
                &PageRead {
                    file,
                    share,
                    from: None,
                    len: None,
                    encoding: None,
                    if_none_match: None,
                },
                desk(),
            )
            .version
        };
        assert_eq!(read(&mut v, None), 2);
        assert_eq!(read(&mut v, Some(external)), 1);
        assert_eq!(read(&mut v, Some(preview)), 1);
        assert_eq!(read(&mut v, Some(live)), 2);
        assert_eq!(read(&mut v, Some(pin)), 1);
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
        assert_eq!(read(&mut v, Some(preview)), 3);
        assert_eq!(read(&mut v, Some(live)), 3);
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

    fn publish_first(v: &mut Vault, file: Id, pointer: Pointer, place: Place) {
        let publish = Publish {
            artifact: file_key(file),
            version: 1,
            pointer,
            tier: Some(Tier::PlaceMembers),
        };
        let _: Pointed = v.owner(verbs::PUBLISH, &publish, place);
    }

    fn preview(file: Id) -> Serve {
        Serve {
            artifact: file_key(file),
            pointer: Pointer::Preview,
            path: String::new(),
            link: None,
            from: 0,
            len: None,
            encoding: None,
            if_none_match: None,
        }
    }

    fn wip(previous: &Revised, text: &str) -> Revise {
        Revise {
            clean: false,
            ..edit(Some(previous), &[("a", text)])
        }
    }

    #[test]
    fn p20_upload_onto_page_is_refused_and_leaves_page_head_usable() {
        let mut v = vault();
        v.never_ask_for(core_pack_api::decls::checkin::classes::OUTBOUND_SEND);
        let first = page(&mut v);
        let file = first.manifest.file;
        publish_first(&mut v, file, Pointer::Preview, desk());
        let upload = Upload {
            file: Some(file),
            name: "page.txt".into(),
            media_type: "text/plain".into(),
            bytes: b"not a revision".to_vec(),
            fork_from: None,
            made_from: None,
            bytes_b64: None,
        };
        let denied = refused(v.owner_answer(verbs::UPLOAD, &upload, desk()));
        assert_eq!(denied.word, words::FORM_REFUSED);

        let head: BytesRead = v.owner(
            verbs::PAGE_READ,
            &PageRead {
                file,
                share: None,
                from: None,
                len: None,
                encoding: None,
                if_none_match: None,
            },
            desk(),
        );
        assert_eq!(head.version, 1);
        assert_eq!(head.bytes, b"first");
        assert_eq!(view(&mut v, file).basis.version, 1);
        let served: BytesRead = v.owner(verbs::SERVE, &preview(file), desk());
        assert_eq!(served.version, 1);
        assert_eq!(served.bytes, b"first");
        let next: Revised = v.owner(verbs::REVISE, &wip(&first, "draft"), desk());
        assert_eq!((next.manifest.file, next.manifest.version), (file, 2));
    }

    #[test]
    fn p20_preview_reads_and_serve_work_from_enclosing_place() {
        let mut v = vault();
        let outer = desk();
        let project = v.start_project("pages", outer.world);
        v.never_ask_for(core_pack_api::decls::checkin::classes::OUTBOUND_SEND);
        let first: Revised = v.owner(verbs::REVISE, &edit(None, &[("a", "first")]), project);
        let file = first.manifest.file;
        publish_first(&mut v, file, Pointer::Preview, project);
        let share = Share {
            file,
            scope: ShareScope::Private,
            policy: None,
        };
        let shared: Shared = v.owner(verbs::SHARE, &share, project);
        assert_eq!(shared.policy, PointerPolicy::Preview);
        let opt_in = Share {
            policy: Some(PointerPolicy::LiveDraft),
            ..share
        };
        let live: Shared = v.owner(verbs::SHARE, &opt_in, project);
        let draft: Revised = v.owner(verbs::REVISE, &wip(&first, "draft"), project);

        let named = PointerNamed {
            artifact: file_key(file),
            pointer: Pointer::Preview,
        };
        let admission: Admission = v.owner(verbs::ADMITS, &named, outer);
        assert!(admission.admitted);
        let check_preview = |v: &mut Vault, version, bytes: &[u8]| {
            let link = PageRead {
                file,
                share: Some(shared.share),
                from: None,
                len: None,
                encoding: None,
                if_none_match: None,
            };
            let served: BytesRead = v.owner(verbs::SERVE, &preview(file), outer);
            let read: BytesRead = v.owner(verbs::PAGE_READ, &link, outer);
            for seen in [served, read] {
                assert_eq!(seen.version, version);
                assert_eq!(seen.bytes, bytes);
            }
        };
        check_preview(&mut v, 1, b"first");
        for share in [Some(live.share), None] {
            let read: BytesRead = v.owner(
                verbs::PAGE_READ,
                &PageRead {
                    file,
                    share,
                    from: None,
                    len: None,
                    encoding: None,
                    if_none_match: None,
                },
                outer,
            );
            assert_eq!(read.version, 2);
            assert_eq!(read.bytes, b"draft");
        }
        let denied = refused(v.owner_answer(verbs::REVISE, &wip(&draft, "outside"), outer));
        assert_eq!(denied.word, words::NO_SUCH_ARTIFACT);

        let ready = edit(Some(&draft), &[("a", "ready")]);
        let _: Revised = v.owner(verbs::REVISE, &ready, project);
        check_preview(&mut v, 3, b"ready");
    }

    #[test]
    fn p20_revise_with_identical_export_bytes_advances_version() {
        let mut v = vault();
        let first = page(&mut v);
        let file = first.manifest.file;
        let next = Revise {
            code_digest: BlobHash::of(b"changed producer"),
            meaning_hash: BlobHash::of(b"changed meaning"),
            ..edit(Some(&first), &[("a", "first")])
        };
        let second: Revised = v.owner(verbs::REVISE, &next, desk());
        assert_eq!((second.manifest.file, second.manifest.version), (file, 2));
        assert_eq!(second.manifest.export_digest, first.manifest.export_digest);
        assert_eq!(second.manifest.code_digest, next.code_digest);
        assert_eq!(second.manifest.meaning_hash, next.meaning_hash);
        for manifest in [first.manifest, second.manifest] {
            let named = FileVersion {
                file,
                version: manifest.version,
            };
            let stored: RevisionManifest = v.owner(verbs::REVISION, &named, desk());
            assert_eq!(stored, manifest);
        }
    }

    fn page_link(
        v: &mut Vault,
        asked: Share,
        audience: &[Id],
        expected: PointerPolicy,
    ) -> PageRead {
        let answer = v.owner_frame(verbs::SHARE, feedback(&asked, audience), desk());
        let shared: Shared = decode(&done(answer, &verbs::SHARE).0);
        assert_eq!(shared.policy, expected, "{:?}", asked.scope);
        PageRead {
            file: asked.file,
            share: Some(shared.share),
            from: None,
            len: None,
            encoding: None,
            if_none_match: None,
        }
    }

    fn explicit_link(
        v: &mut Vault,
        file: Id,
        scope: ShareScope,
        audience: &[Id],
        policy: PointerPolicy,
    ) -> PageRead {
        let asked = Share {
            file,
            scope,
            policy: Some(policy),
        };
        page_link(v, asked, audience, policy)
    }

    fn assert_revision(seen: BytesRead, expected: &Revised) {
        assert_eq!(seen.version, expected.manifest.version);
        assert_eq!(BlobHash::of(&seen.bytes), expected.manifest.export_digest);
    }

    #[test]
    fn p20_a1_preview_serves_clean_only_and_explicit_live_draft_optin_follows_wip() {
        use ShareScope::{Circle, External, Private};

        let mut v = vault();
        let editor = v.let_in("editor", Some(desk()));
        let other = v.let_in("outside circle", Some(desk()));
        v.never_ask_for(core_pack_api::decls::checkin::classes::OUTBOUND_SEND);
        let first = page(&mut v);
        let file = first.manifest.file;
        publish_first(&mut v, file, Pointer::Published, desk());
        let publish = Publish {
            artifact: file_key(file),
            version: 1,
            pointer: Pointer::Preview,
            tier: Some(Tier::Private),
        };
        let _: Pointed = v.owner(verbs::PUBLISH, &publish, desk());

        let named = &[editor.person.0];
        let default_circle = Share {
            file,
            scope: Circle,
            policy: None,
        };
        let seeded = page_link(&mut v, default_circle, named, PointerPolicy::Preview);
        let preview_link = explicit_link(&mut v, file, External, &[], PointerPolicy::Preview);
        let published = explicit_link(&mut v, file, External, &[], PointerPolicy::Published);
        let pin = explicit_link(&mut v, file, External, &[], PointerPolicy::Pin(1));
        let live = explicit_link(&mut v, file, Circle, named, PointerPolicy::LiveDraft);
        let private = explicit_link(&mut v, file, Private, &[], PointerPolicy::LiveDraft);
        let desk_read = PageRead {
            file,
            share: None,
            from: None,
            len: None,
            encoding: None,
            if_none_match: None,
        };
        let read = |v: &mut Vault, link: &PageRead| {
            v.done_by::<_, BytesRead>(Some(editor.key), verbs::PAGE_READ, link, desk())
        };
        let serve = |v: &mut Vault| v.owner::<_, BytesRead>(verbs::SERVE, &preview(file), desk());

        let draft: Revised = v.done_by(
            Some(editor.key),
            verbs::REVISE,
            &wip(&first, "draft"),
            desk(),
        );
        assert_eq!(draft.manifest.producer, editor.person.0);
        assert_revision(serve(&mut v), &first);
        for link in [&seeded, &preview_link, &published, &pin] {
            assert_revision(read(&mut v, link), &first);
        }
        for link in [&live, &desk_read] {
            assert_revision(read(&mut v, link), &draft);
        }
        let draft_pin = Share {
            file,
            scope: External,
            policy: Some(PointerPolicy::Pin(2)),
        };
        let denied = refused(v.owner_answer(verbs::SHARE, &draft_pin, desk()));
        assert_eq!(denied.word, words::NOT_CLEAN);
        for (key, link) in [(&editor.key, &private), (&other.key, &live)] {
            let denied = refused(v.call_as(key, verbs::PAGE_READ, link, desk()));
            assert_eq!(denied.word, words::NOT_PUBLISHED);
        }
        let denied = refused(v.call_as(&editor.key, verbs::SERVE, &preview(file), desk()));
        assert_eq!(denied.word, words::NOT_PUBLISHED);
        let elsewhere = Place::whole_world(id("elsewhere"));
        let denied = refused(v.owner_answer(verbs::SERVE, &preview(file), elsewhere));
        assert_eq!(denied.word, words::NOT_PUBLISHED);

        let ready = edit(Some(&draft), &[("a", "ready")]);
        let clean: Revised = v.owner(verbs::REVISE, &ready, desk());
        assert_revision(serve(&mut v), &clean);
        for link in [&seeded, &preview_link, &live] {
            assert_revision(read(&mut v, link), &clean);
        }
        for link in [&published, &pin] {
            assert_revision(read(&mut v, link), &first);
        }

        for version in [1, 3] {
            let named = FileVersion { file, version };
            let _: FileVersion = v.owner(verbs::VERSION_ARCHIVE, &named, desk());
        }
        let denied = refused(v.owner_answer(verbs::SERVE, &preview(file), desk()));
        assert_eq!(denied.word, words::NOT_PUBLISHED);
        for link in [&seeded, &preview_link] {
            let denied = refused(v.call_as(&editor.key, verbs::PAGE_READ, link, desk()));
            assert_eq!(denied.word, words::NOT_PUBLISHED);
        }
        for link in [&live, &desk_read] {
            assert_revision(read(&mut v, link), &draft);
        }
    }

    #[test]
    fn p20_review_defaults_seed_share_policies_and_require_owner_to_change() {
        let mut v = vault();
        let member = v.let_in("reader", Some(desk()));
        let other = v.let_in("outside circle", Some(desk()));
        v.never_ask_for(core_pack_api::decls::checkin::classes::OUTBOUND_SEND);
        let set = Name::new("setting.set");
        v.give(
            Holder::person(member.person),
            None,
            std::slice::from_ref(&set),
            Reach::Vault,
        );
        let first = page(&mut v);
        let file = first.manifest.file;
        publish_first(&mut v, file, Pointer::Published, desk());
        let defaults = |v: &mut Vault| {
            let current = view(v, file);
            for scope in [ShareScope::Private, ShareScope::Circle, ShareScope::External] {
                let policy = crate::serve_check::seeded_policy(
                    scope,
                    &current.defaults,
                    current.basis.version,
                );
                assert_ne!(policy, PointerPolicy::LiveDraft);
            }
            current.defaults
        };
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
        let share = |v: &mut Vault, scope, audience: &[Id], expected| {
            let asked = Share {
                file,
                scope,
                policy: None,
            };
            page_link(v, asked, audience, expected)
        };
        let read = |v: &mut Vault, who, link: &PageRead, expected: &Revised| {
            let seen: BytesRead = v.done_by(who, verbs::PAGE_READ, link, desk());
            assert_revision(seen, expected);
        };
        let named = &[member.person.0];
        let private = share(&mut v, ShareScope::Private, &[], PointerPolicy::Preview);
        let circle = share(&mut v, ShareScope::Circle, named, PointerPolicy::Preview);
        let external = share(&mut v, ShareScope::External, &[], PointerPolicy::Published);
        let drafts = explicit_link(
            &mut v,
            file,
            ShareScope::External,
            &[],
            PointerPolicy::LiveDraft,
        );
        let draft: Revised = v.owner(verbs::REVISE, &wip(&first, "draft"), desk());
        read(&mut v, None, &private, &first);
        read(&mut v, Some(member.key), &circle, &first);
        read(&mut v, Some(other.key), &drafts, &draft);
        read(&mut v, Some(other.key), &external, &first);
        let denied = |v: &mut Vault, key, link: &PageRead| {
            let answer = v.call_as(&key, verbs::PAGE_READ, link, desk());
            assert_eq!(refused(answer).word, words::NOT_PUBLISHED);
        };
        denied(&mut v, member.key, &private);
        denied(&mut v, other.key, &circle);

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
        let pin = PointerPolicy::Pin(draft.manifest.version);
        let pinned_private = share(&mut v, ShareScope::Private, &[], pin);
        let pinned_circle = share(&mut v, ShareScope::Circle, named, pin);
        let preview = share(&mut v, ShareScope::External, &[], PointerPolicy::Preview);
        let latest: Revised = v.owner(verbs::REVISE, &wip(&draft, "later draft"), desk());
        read(&mut v, None, &pinned_private, &draft);
        read(&mut v, Some(member.key), &pinned_circle, &draft);
        read(&mut v, Some(other.key), &preview, &first);
        read(&mut v, Some(other.key), &drafts, &latest);
        denied(&mut v, member.key, &pinned_private);
        denied(&mut v, other.key, &pinned_circle);

        // A change of defaults affects new shares, not the links already handed out.
        read(&mut v, None, &private, &first);
        read(&mut v, Some(member.key), &circle, &first);
        read(&mut v, Some(other.key), &external, &first);

        let ready = edit(Some(&latest), &[("a", "ready")]);
        let clean: Revised = v.owner(verbs::REVISE, &ready, desk());
        read(&mut v, None, &private, &clean);
        read(&mut v, Some(member.key), &circle, &clean);
        read(&mut v, Some(other.key), &preview, &clean);
        read(&mut v, Some(other.key), &drafts, &clean);
        read(&mut v, Some(other.key), &external, &first);
    }

    #[test]
    fn matching_etags_do_not_admit_another_reader_to_private_bytes() {
        let mut v = vault();
        let member = v.let_in("member", Some(desk()));
        v.never_ask_for(core_pack_api::decls::checkin::classes::OUTBOUND_SEND);
        let file = page(&mut v).manifest.file;
        let publish = Publish {
            artifact: file_key(file),
            version: 1,
            pointer: Pointer::Preview,
            tier: Some(Tier::Private),
        };
        let _: Pointed = v.owner(verbs::PUBLISH, &publish, desk());
        let mut serve = preview(file);
        let served: BytesRead = v.owner(verbs::SERVE, &serve, desk());
        serve.if_none_match = Some(served.etag.expect("private pointer ETag"));
        let denied = refused(v.call_as(&member.key, verbs::SERVE, &serve, desk()));
        assert_eq!(denied.word, words::NOT_PUBLISHED);

        let mut pin = explicit_link(&mut v, file, ShareScope::Private, &[], PointerPolicy::Pin(1));
        let read: BytesRead = v.owner(verbs::PAGE_READ, &pin, desk());
        pin.if_none_match = Some(read.etag.expect("private share ETag"));
        let denied = refused(v.call_as(&member.key, verbs::PAGE_READ, &pin, desk()));
        assert_eq!(denied.word, words::NOT_PUBLISHED);
    }

    #[test]
    fn serve_and_page_read_etag_short_circuit_base64_and_tail_codec() {
        let mut v = vault();
        v.never_ask_for(core_pack_api::decls::checkin::classes::OUTBOUND_SEND);
        let first = page(&mut v);
        let file = first.manifest.file;
        publish_first(&mut v, file, Pointer::Published, desk());

        // 1. Serve returns strong ETag + no-cache directive and supports base64 encoding.
        let mut req = Serve {
            artifact: file_key(file),
            pointer: Pointer::Published,
            link: None,
            path: String::new(),
            from: 0,
            len: None,
            encoding: Some("base64".into()),
            if_none_match: None,
        };
        let b64: BytesRead = v.owner(verbs::SERVE, &req, desk());
        assert!(b64.bytes.is_empty());
        assert!(b64.bytes_b64.is_some());
        assert!(b64.not_modified.is_none());
        let etag = b64.etag.clone().expect("serve populates strong ETag");
        assert_eq!(b64.cache_control.as_deref(), Some("private, no-cache"));

        // 2. If-None-Match hit short-circuits before blob read (even with W/ prefix in a list).
        req.encoding = None;
        req.if_none_match = Some(format!("\"other\", W/{etag}"));
        let hit: BytesRead = v.owner(verbs::SERVE, &req, desk());
        assert_eq!(hit.not_modified, Some(true));
        assert!(hit.bytes.is_empty());
        assert!(hit.bytes_b64.is_none());
        assert_eq!(hit.etag.as_deref(), Some(etag.as_str()));

        // 3. Tail-cascading postcard codec preserves field alignment when earlier tail fields are None.
        let wire_bytes = postcard::to_allocvec(&req).expect("serve encodes");
        let decoded: Serve = postcard::from_bytes(&wire_bytes).expect("serve decodes");
        assert_eq!(decoded, req);

        // 4. Pinned PageRead returns immutable Cache-Control and supports ETag 304 + range streaming.
        let pin = explicit_link(
            &mut v,
            file,
            ShareScope::Private,
            &[],
            PointerPolicy::Pin(1),
        );
        let full: BytesRead = v.owner(verbs::PAGE_READ, &pin, desk());
        assert_eq!(
            full.cache_control.as_deref(),
            Some("private, max-age=31536000, immutable")
        );
        let hit_page: BytesRead = v.owner(
            verbs::PAGE_READ,
            &PageRead {
                if_none_match: full.etag.clone(),
                ..pin
            },
            desk(),
        );
        assert_eq!(hit_page.not_modified, Some(true));
        assert!(hit_page.bytes.is_empty());
    }
}
