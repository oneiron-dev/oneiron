//! Custody, unanimous parent consent, direct-only identity, stale-version races, reopen,
//! departure vs parent-erase blob cleanup, and replica travel tests for `pack-keepsake`.

use core_gate::core_body::part_b::{
    checkin::{OPEN_SUDO, OpenSudoArgs},
    machine,
    people::{self as people_verbs, PutOutArgs},
};
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    MemoryCalls, SourcesSeen, TABLE_ENTITY, WriteContext, Writer, WriterClass,
};
use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue};
use core_pack_api::rows::store::{
    Batch, BlobHash, ByteRange, Change, Draft, Expected, Row, RowKey, Stamp, View,
};
use core_pack_api::{
    ActContext, ActInput, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall,
};
use core_people::acts::PutOutHow;
use pack_keepsake::custody::{MODEL_FILE_NAME, draft_key, kept_key, read_kept_bytes};
use pack_keepsake::forms::{
    DecisionArgs, ListReply, Made, PlaceArgs, ProposalArgs, ProposalFile, ReadReply, Reply,
    ReplyState, SummaryState, WhichArgs,
};
use pack_keepsake::{
    NO_PARENT_COPY, PARENT_ERASE_TAKES_IT, PARENTS_YES_REQUIRED, STATED_BYTES, body, declaration,
    kinds, verbs, words,
};
use proofs_host::{Build, Vault, calling_pack, decode, done, host_account};
use serde::Serialize;
use std::collections::BTreeMap;

mod support;
use support::{decision, gguf_v3, proposal, require_yes};

fn test_id(label: &str) -> Id {
    Id::of(Purpose::new("keepsake.parents_test"), &[label.as_bytes()])
}

fn home() -> Place {
    core_vault::log::log_place()
}

fn refusal_of(answer: CallAnswer) -> Refusal {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal,
        other => panic!("expected refusal, got {other:?}"),
    }
}

fn frame_of<T: Serialize>(args: &T) -> ActInput {
    ActInput {
        args: postcard::to_allocvec(args).expect("args encode"),
        ..ActInput::default()
    }
}

fn open_vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    require_yes(&mut vault);
    vault
}

fn erase_takes_model(vault: &mut Vault) {
    let set = vault.set(None, PARENT_ERASE_TAKES_IT, Value::Bool(true));
    vault.done_or_confirmed(set, &core_gate::core_body::part_a::setting::SET);
}

fn kept_settings() -> BTreeMap<Name, Value> {
    BTreeMap::from([
        (PARENTS_YES_REQUIRED, Value::Bool(true)),
        (PARENT_ERASE_TAKES_IT, Value::Bool(false)),
        (NO_PARENT_COPY, Value::Bool(false)),
        (STATED_BYTES, Value::Int(65_536)),
    ])
}

fn blob_uses_closed(vault: &mut Vault, hash: &BlobHash) -> u64 {
    vault.close();
    let uses = vault.machine.closed_store().blob_uses(hash);
    vault.reopen();
    uses
}

fn blob_bytes_closed(vault: &mut Vault, hash: &BlobHash) -> Option<Vec<u8>> {
    vault.close();
    let bytes = vault
        .machine
        .closed_store()
        .blob(hash)
        .expect("store reads blob");
    vault.reopen();
    bytes
}

#[test]
fn sole_parent_requires_explicit_yes_and_reopen_preserves_kept_model() {
    let mut vault = open_vault();
    let owner = vault.owner_person().0;
    let bytes = gguf_v3(b"sole-parent-payload-001");
    let expected_hash = BlobHash::of(&bytes);

    // Proposing as sole parent MUST still return `proposed` with zero implicit yes.
    let proposed: Reply = vault.owner(
        verbs::PROPOSE,
        &proposal("Solo Model", vec![owner], bytes.clone()),
        home(),
    );
    assert_eq!(proposed.state, ReplyState::Proposed);

    let read_before: ReadReply = vault.owner(verbs::READ, &WhichArgs { id: proposed.id }, home());
    assert_eq!(read_before.summary.state, SummaryState::Proposed);
    assert_eq!(read_before.summary.date, read_before.proposed_at);
    assert_eq!(read_before.summary.made, Some(Made { outside: owner }));
    assert_eq!(read_before.keeper, Some(owner));
    assert_eq!(read_before.summary.parent_count, 1);
    assert_eq!(read_before.kept_at, None);
    assert!(read_before.agreed.is_empty());
    assert_eq!(read_before.words, "");
    assert!(read_before.decisions.is_empty());
    assert_eq!(read_before.settings_at_keep, None);
    assert_eq!(read_before.file.name, MODEL_FILE_NAME);
    assert_eq!(read_before.file.hash, expected_hash);
    assert_eq!(read_before.file.size, bytes.len() as u64);

    let list_before: ListReply = vault.owner(verbs::LIST, &PlaceArgs::default(), home());
    assert_eq!(list_before.items.len(), 1);
    assert_eq!(list_before.items[0].id, proposed.id);
    assert_eq!(list_before.items[0].state, SummaryState::Proposed);

    // Explicit yes finalizes to kept.
    let kept: Reply = vault.owner(
        verbs::YES,
        &DecisionArgs {
            id: proposed.id,
            words: "Keep it.".into(),
        },
        home(),
    );
    assert_eq!(kept.id, proposed.id);
    assert_eq!(kept.state, ReplyState::Kept);

    let read_after: ReadReply = vault.owner(verbs::READ, &WhichArgs { id: proposed.id }, home());
    assert_eq!(read_after.summary.state, SummaryState::Kept);
    assert_eq!(read_after.kept_at, Some(read_after.summary.date));
    assert_eq!(read_after.agreed, vec![owner]);
    assert_eq!(read_after.words, "Keep it.");
    assert_eq!(read_after.settings_at_keep, Some(kept_settings()));

    // Voting yes or no on an already-kept model fails `keepsake.unavailable`.
    let vote_kept = refusal_of(vault.owner_answer(
        verbs::YES,
        &DecisionArgs {
            id: proposed.id,
            words: "Keep it.".into(),
        },
        home(),
    ));
    assert_eq!(vote_kept.word, words::UNAVAILABLE);
    let no_kept = refusal_of(vault.owner_answer(verbs::NO, &decision(proposed.id, ""), home()));
    assert_eq!(no_kept.word, words::UNAVAILABLE);

    // Reopen persistence: kept record and its blob survive close + reopen.
    vault.reopen();
    let list_reopened: ListReply = vault.owner(verbs::LIST, &PlaceArgs::default(), home());
    assert_eq!(list_reopened.items.len(), 1);
    assert_eq!(list_reopened.items[0].state, SummaryState::Kept);
    let read_reopened: ReadReply = vault.owner(verbs::READ, &WhichArgs { id: proposed.id }, home());
    assert_eq!(read_reopened, read_after);
    assert!(
        !vault
            .large_bytes_holding(b"sole-parent-payload-001")
            .is_empty()
    );
}

#[test]
fn multi_parent_human_and_agent_consent_rejections_and_no_owner_on_behalf() {
    let mut vault = open_vault();
    let alice = vault.let_in("Alice", Some(home()));
    let bot = vault.let_in_agent("HelperBot", Some(home()));
    let named = (bot.person, vault.this_machine().id, None::<Id>);
    let named_answer = vault.owner_answer(machine::NAME_AGENT, &named, home());
    vault.done_or_confirmed(named_answer, &machine::NAME_AGENT);
    let bystander = vault.let_in("Bystander", Some(home()));
    vault.give(
        Holder::person(alice.person),
        None,
        &[verbs::PROPOSE],
        Reach::At(home()),
    );

    let bytes = gguf_v3(b"multi-parent-human-agent");
    let file_hash = BlobHash::of(&bytes);

    // Provide parents in arbitrary order; pack sorts canonically by `Id::to_stored()`.
    let mut expected_parents = vec![alice.person.0, bot.person.0];
    expected_parents.sort_by_key(|p| p.to_stored());
    let unsorted_parents = vec![expected_parents[1], expected_parents[0]];

    let proposed: Reply = decode(
        &done(
            vault.call_as(
                &alice.key,
                verbs::PROPOSE,
                &proposal("Shared Keepsake", unsorted_parents, bytes.clone()),
                home(),
            ),
            &verbs::PROPOSE,
        )
        .0,
    );
    assert_eq!(proposed.state, ReplyState::Proposed);

    let initial: ReadReply = decode(
        &done(
            vault.call_as(
                &alice.key,
                verbs::READ,
                &WhichArgs { id: proposed.id },
                home(),
            ),
            &verbs::READ,
        )
        .0,
    );
    assert_eq!(initial.summary.parents, expected_parents);
    assert!(initial.agreed.is_empty());

    // Each of these is now a valid agreement, preserved exactly, even on a draft.
    for words in ["", "I agree.", "  yes\n", "\"my words\"", "別の言葉"] {
        let draft: Reply = vault.owner(
            verbs::PROPOSE,
            &proposal("Own words", expected_parents.clone(), bytes.clone()),
            home(),
        );
        let vote: Reply = decode(
            &done(
                vault.call_as(&alice.key, verbs::YES, &decision(draft.id, words), home()),
                &verbs::YES,
            )
            .0,
        );
        assert_eq!(vote.state, ReplyState::Proposed);
        let read: ReadReply = vault.owner(verbs::READ, &WhichArgs { id: draft.id }, home());
        assert_eq!(read.words, words);
        assert_eq!(read.decisions[0].words, words);
        let ended: Reply = decode(
            &done(
                vault.call_as(
                    &alice.key,
                    verbs::NO,
                    &decision(draft.id, "not now"),
                    home(),
                ),
                &verbs::NO,
            )
            .0,
        );
        assert_eq!(ended.state, ReplyState::Ended);
    }

    // Bystander and Owner (not a named parent) cannot vote on behalf of any parent.
    let bystander_yes = refusal_of(vault.call_as(
        &bystander.key,
        verbs::YES,
        &DecisionArgs {
            id: proposed.id,
            words: "Keep it.".into(),
        },
        home(),
    ));
    assert_eq!(bystander_yes.word, words::NOT_PARENT);

    let owner_yes = refusal_of(vault.owner_answer(
        verbs::YES,
        &DecisionArgs {
            id: proposed.id,
            words: "Keep it.".into(),
        },
        home(),
    ));
    assert_eq!(owner_yes.word, words::NOT_PARENT);

    let owner_no = refusal_of(vault.owner_answer(verbs::NO, &decision(proposed.id, ""), home()));
    assert_eq!(owner_no.word, words::NOT_PARENT);

    // Human parent agrees -> stays Proposed, preserves single blob use.
    let first_yes: Reply = decode(
        &done(
            vault.call_as(
                &alice.key,
                verbs::YES,
                &DecisionArgs {
                    id: proposed.id,
                    words: "Keep it.".into(),
                },
                home(),
            ),
            &verbs::YES,
        )
        .0,
    );
    assert_eq!(first_yes.state, ReplyState::Proposed);
    assert_eq!(blob_uses_closed(&mut vault, &file_hash), 1);

    // Duplicate yes by Alice is rejected and does NOT double-count or finalize.
    let dup_yes = refusal_of(vault.call_as(
        &alice.key,
        verbs::YES,
        &DecisionArgs {
            id: proposed.id,
            words: "Keep it.".into(),
        },
        home(),
    ));
    assert_eq!(dup_yes.word, words::UNAVAILABLE);
    let mid: ReadReply = vault.owner(verbs::READ, &WhichArgs { id: proposed.id }, home());
    assert_eq!(mid.summary.state, SummaryState::Proposed);
    assert_eq!(mid.agreed, vec![alice.person.0]);

    // Agent parent agrees directly as itself -> atomically transitions to Kept.
    let final_yes: Reply = decode(
        &done(
            vault.call_as(
                &bot.key,
                verbs::YES,
                &DecisionArgs {
                    id: proposed.id,
                    words: "Keep it.".into(),
                },
                home(),
            ),
            &verbs::YES,
        )
        .0,
    );
    assert_eq!(final_yes.state, ReplyState::Kept);
    assert_eq!(blob_uses_closed(&mut vault, &file_hash), 1);

    // Draft deleted, kept stands, agreed matches sorted parents.
    let rows = vault.stored_rows();
    assert!(!rows.iter().any(|(k, _)| k.table == kinds::DRAFT));
    assert!(rows.iter().any(|(k, _)| *k == kept_key(proposed.id)));
    vault.reopen();

    let final_read: ReadReply = vault.owner(verbs::READ, &WhichArgs { id: proposed.id }, home());
    assert_eq!(final_read.summary.state, SummaryState::Kept);
    assert_eq!(final_read.agreed, expected_parents);
    assert!(final_read.kept_at.is_some());
}

#[test]
fn no_after_prior_yes_ends_draft_and_releases_blob_and_stale_vote_races_fail() {
    let mut vault = open_vault();
    let alice = vault.let_in("Alice", Some(home()));
    let bob = vault.let_in("Bob", Some(home()));

    let bytes = gguf_v3(b"ephemeral-draft-only-bytes");
    let file_hash = BlobHash::of(&bytes);

    let proposed: Reply = vault.owner(
        verbs::PROPOSE,
        &proposal(
            "Draft To End",
            vec![alice.person.0, bob.person.0],
            bytes.clone(),
        ),
        home(),
    );
    assert_eq!(blob_uses_closed(&mut vault, &file_hash), 1);

    // Alice says yes first.
    let first: Reply = decode(
        &done(
            vault.call_as(
                &alice.key,
                verbs::YES,
                &DecisionArgs {
                    id: proposed.id,
                    words: "Keep it.".into(),
                },
                home(),
            ),
            &verbs::YES,
        )
        .0,
    );
    assert_eq!(first.state, ReplyState::Proposed);

    // Capture a stale final-yes Batch for Bob against the snapshot BEFORE Alice votes `no`.
    let stale_snapshot = vault.host().gate().store_snapshot();
    let draft_row_before_no = stale_snapshot
        .get(&draft_key(proposed.id))
        .expect("draft stands before no");
    let stale_bob_cx = ActContext {
        actor: Holder::person(bob.person),
        for_whom: Holder::person(bob.person),
        place: home(),
        settings: kept_settings(),
        at: Moment(vault.now() + 10),
        act: test_id("stale-bob-act"),
        scope: ScopeValue::nothing(bob.person.0, Moment(vault.now() + 10)),
    };
    let stale_core = SnapshotCore {
        writer: Writer {
            id: bob.person.0,
            class: WriterClass::Human,
        },
        blob_bytes: bytes.clone(),
        sources: SourcesSeen {
            shown: 3,
            withheld: 0,
            gone: 0,
        },
    };
    let stale_answer = body()
        .call(
            &verbs::YES,
            &stale_bob_cx,
            &stale_snapshot,
            &frame_of(&DecisionArgs {
                id: proposed.id,
                words: "Keep it.".into(),
            })
            .encode(),
            &stale_core,
        )
        .expect("body produces final-yes batch against pre-no snapshot");
    assert!(
        stale_answer.batch.expects.iter().any(|e| {
            e.key == draft_key(proposed.id)
                && e.is == Expected::Version(draft_row_before_no.version())
        }),
        "final-yes batch must expect exact draft version"
    );

    // Alice (who previously said yes!) now calls `keepsake.no`.
    let ended: Reply = decode(
        &done(
            vault.call_as(
                &alice.key,
                verbs::NO,
                &decision(proposed.id, "I changed my mind."),
                home(),
            ),
            &verbs::NO,
        )
        .0,
    );
    assert_eq!(ended.id, proposed.id);
    assert_eq!(ended.state, ReplyState::Ended);

    // `ended` is never listed; `read` and subsequent `yes` return `keepsake.unavailable`.
    let list: ListReply = vault.owner(verbs::LIST, &PlaceArgs::default(), home());
    assert!(list.items.is_empty());
    assert_eq!(
        refusal_of(vault.owner_answer(verbs::READ, &WhichArgs { id: proposed.id }, home())).word,
        words::UNAVAILABLE
    );
    assert_eq!(
        refusal_of(vault.call_as(
            &bob.key,
            verbs::YES,
            &DecisionArgs {
                id: proposed.id,
                words: "Keep it.".into(),
            },
            home(),
        ))
        .word,
        words::UNAVAILABLE
    );

    // Applying Bob's stale final-yes batch directly against a real Store holding the post-`no`
    // state MUST fail `store.stale` (and a stale second vote racing against a first vote fails too).
    let machine_id = vault.host().gate().machine();
    let stamp = Stamp {
        who: bob.person.0,
        when: Moment(vault.now() + 20),
        basis: test_id("stale-commit"),
        machine: machine_id,
    };
    let (mem_store, mut mem_writer) = core_store::Store::open_in_memory();
    let stale_err = mem_writer
        .apply(Change::from_batch(stale_answer.batch, &stamp))
        .expect_err("stale final vote must not race past `no`");
    assert_eq!(stale_err.word, Name::new("store.stale"));
    assert!(mem_store.snapshot().get(&kept_key(proposed.id)).is_none());
    assert_eq!(blob_uses_closed(&mut vault, &file_hash), 0);

    // Blob file was removed on disk.
    assert!(
        vault
            .large_bytes_holding(b"ephemeral-draft-only-bytes")
            .is_empty()
    );
}

#[test]
fn direct_only_blocks_body_caller_and_proxy_for_whom_and_invalid_inputs() {
    let (caller_decl, caller_body) = calling_pack::calling(verbs::YES);
    let mut vault = Vault::open_hosted(
        Build::default()
            .with_pack(declaration(), body())
            .with_pack(caller_decl.clone(), caller_body),
    );
    vault.install(&declaration());
    vault.install(&caller_decl);
    vault.never_ask_for_reversible_work();

    // A hosted Owner needs a fresh login to change a risky setting.
    let (owner, at) = (vault.owner_person(), Moment(vault.now()));
    let login = vault.host().gate().attest_fresh_login(owner, at).unwrap();
    let args = OpenSudoArgs {
        by: serde_json::from_value(serde_json::json!("FreshLogin")).unwrap(),
        login: Some(login),
    };
    let opened = vault.owner_answer(OPEN_SUDO, &args, home());
    vault.done_or_confirmed(opened, &OPEN_SUDO);
    require_yes(&mut vault);

    let alice = vault.let_in_by_account("Alice", Some(home()));
    let proxy = vault.let_in_by_account("ProxyCaller", Some(home()));
    vault.give(
        Holder::person(alice),
        None,
        &[calling_pack::CALL],
        Reach::At(home()),
    );
    vault.give(
        core_pack_api::decls::grant::pack_holder(&calling_pack::PACK),
        None,
        &[verbs::READ],
        Reach::At(home()),
    );

    let bytes = gguf_v3(b"direct-only-bytes");
    let proposed: Reply = vault.owner(
        verbs::PROPOSE,
        &proposal("Direct Model", vec![alice.0], bytes.clone()),
        home(),
    );

    // 1. Nested body caller (`calling_pack`) is refused; draft remains Pending.
    let called: calling_pack::Called = decode(
        &done(
            vault.signed_in(
                alice,
                calling_pack::CALL,
                &DecisionArgs {
                    id: proposed.id,
                    words: "Keep it.".into(),
                },
                home(),
            ),
            &calling_pack::CALL,
        )
        .0,
    );
    assert!(called.done.is_none());
    assert_eq!(
        called.refused.as_deref(),
        Some(words::UNAVAILABLE.as_str()),
        "body-originated call must be rejected"
    );

    // 2. Proxy call (`for_whom: Some(alice)` by another authenticated person) is refused.
    let call = CallId::of(&[b"proxy-yes-call"]);
    let challenge = vault.host().challenge(call);
    let presented = vault
        .host()
        .gate()
        .vouch_for_sign_in(&challenge, proxy, host_account("ProxyCaller"))
        .expect("hosted machine vouches sign-in");
    let proxy_req = CallReq {
        call,
        verb: verbs::YES,
        input: frame_of(&DecisionArgs {
            id: proposed.id,
            words: "Keep it.".into(),
        })
        .encode(),
        presented,
        for_whom: Some(Holder::person(alice)),
        place: home(),
    };
    let proxy_answer = vault.host().call(proxy_req);
    assert!(
        matches!(proxy_answer, CallAnswer::Refused { .. }),
        "proxy for_whom call must be refused: {proxy_answer:?}"
    );

    // Also verify body itself refuses `for_whom != actor` directly.
    let snap = vault.host().gate().store_snapshot();
    let proxy_cx = ActContext {
        actor: Holder::person(proxy),
        for_whom: Holder::person(alice),
        place: home(),
        settings: BTreeMap::from([(PARENTS_YES_REQUIRED, Value::Bool(true))]),
        at: Moment(vault.now()),
        act: test_id("direct-proxy-check"),
        scope: ScopeValue::nothing(proxy.0, Moment(vault.now())),
    };
    let proxy_core = SnapshotCore {
        writer: Writer {
            id: proxy.0,
            class: WriterClass::Agent,
        },
        blob_bytes: bytes.clone(),
        sources: SourcesSeen {
            shown: 1,
            withheld: 0,
            gone: 0,
        },
    };
    let direct_refusal = body()
        .call(
            &verbs::YES,
            &proxy_cx,
            &snap,
            &frame_of(&DecisionArgs {
                id: proposed.id,
                words: "Keep it.".into(),
            })
            .encode(),
            &proxy_core,
        )
        .expect_err("for_whom != actor must fail");
    assert_eq!(direct_refusal.word, words::UNAVAILABLE);

    // Draft is still untouched (Proposed, agreed empty).
    let still_pending: ReadReply = vault.owner(verbs::READ, &WhichArgs { id: proposed.id }, home());
    assert_eq!(still_pending.summary.state, SummaryState::Proposed);
    assert!(still_pending.agreed.is_empty());

    // 3. Invalid proposal inputs & trailing postcard bytes fail `keepsake.invalid`.
    let owner = vault.owner_person().0;
    let bad_proposals = [
        // Blank name
        proposal("   ", vec![owner], bytes.clone()),
        // Empty parents
        proposal("No Parents", vec![], bytes.clone()),
        // Duplicate parents
        proposal("Dup Parents", vec![owner, owner], bytes.clone()),
        // Zero items
        ProposalArgs {
            items: 0,
            stated: None,
            ..proposal("Zero Items", vec![owner], bytes.clone())
        },
        // Wrong filename
        ProposalArgs {
            file: ProposalFile {
                name: "wrong.gguf".into(),
                ..proposal("Bad File", vec![owner], bytes.clone()).file
            },
            stated: None,
            ..proposal("Bad File", vec![owner], bytes.clone())
        },
        // Bad GGUF version (v2 instead of v3)
        proposal(
            "Bad GGUF",
            vec![owner],
            b"GGUF\x02\x00\x00\x00data".to_vec(),
        ),
        // Big-endian v3 (invalid)
        proposal("BE GGUF", vec![owner], b"GGUF\x00\x00\x00\x03data".to_vec()),
        // Digest mismatch
        ProposalArgs {
            file: ProposalFile {
                hash: BlobHash::of(b"different"),
                ..proposal("Bad Hash", vec![owner], bytes.clone()).file
            },
            stated: None,
            ..proposal("Bad Hash", vec![owner], bytes.clone())
        },
    ];
    for bad in bad_proposals {
        assert_eq!(
            refusal_of(vault.owner_answer(verbs::PROPOSE, &bad, home())).word,
            words::INVALID
        );
    }

    // Trailing postcard bytes on input form rejected `keepsake.invalid`.
    let mut trailing = postcard::to_allocvec(&PlaceArgs::default()).unwrap();
    trailing.push(0xAA);
    let trail_refusal = refusal_of(vault.owner_frame(
        verbs::LIST,
        ActInput {
            args: trailing,
            ..ActInput::default()
        },
        home(),
    ));
    assert_eq!(trail_refusal.word, words::INVALID);

    // The list's selector is always sent, as one byte that is 0 or 1.
    for args in [vec![], vec![2], vec![1, 0]] {
        let frame = ActInput {
            args,
            ..ActInput::default()
        };
        let refusal = refusal_of(vault.owner_frame(verbs::LIST, frame, home()));
        assert_eq!(refusal.word, words::INVALID);
    }
    for archived in [false, true] {
        let args = PlaceArgs { archived };
        assert_eq!(postcard::to_allocvec(&args).unwrap(), [u8::from(archived)]);
        let list: ListReply = vault.owner(verbs::LIST, &args, home());
        // The proposal made above is still pending.
        assert_eq!(list.items.len(), usize::from(!archived));
    }
}

#[test]
fn missing_hidden_or_departed_parent_fails_closed_without_leaking_which_parent() {
    let mut vault = open_vault();
    let alice = vault.let_in("Alice", Some(home()));
    let bob = vault.let_in("Bob", Some(home()));
    let unknown = test_id("nonexistent-parent");

    let bytes = gguf_v3(b"parent-standing-check");

    // Unknown parent fails `keepsake.unavailable` without leaking the id.
    let missing_refusal = refusal_of(vault.owner_answer(
        verbs::PROPOSE,
        &proposal(
            "Missing Parent",
            vec![alice.person.0, unknown],
            bytes.clone(),
        ),
        home(),
    ));
    assert_eq!(missing_refusal.word, words::UNAVAILABLE);
    assert!(!missing_refusal.why.contains(&unknown.to_hex()));
    assert!(!missing_refusal.why.contains(&unknown.short()));

    // Hidden parent: a proposer who holds Grants only at a narrow sub-place cannot see
    // `people.person` rows at `whole_world`; fails closed with identical non-leaking refusal.
    let sub_place = Place {
        relationship: Axis::One(test_id("isolated-room")),
        ..home()
    };
    let narrow = vault.let_in("Narrow", Some(sub_place));
    vault.give(
        Holder::person(narrow.person),
        None,
        &[verbs::PROPOSE],
        Reach::At(sub_place),
    );
    let hidden_refusal = refusal_of(vault.call_as(
        &narrow.key,
        verbs::PROPOSE,
        &proposal(
            "Hidden Parent",
            vec![alice.person.0, bob.person.0],
            bytes.clone(),
        ),
        sub_place,
    ));
    assert_eq!(hidden_refusal.word, words::UNAVAILABLE);
    assert_eq!(hidden_refusal.why, missing_refusal.why);
    assert!(!hidden_refusal.why.contains(&alice.person.0.to_hex()));
    assert!(!hidden_refusal.why.contains(&bob.person.0.to_hex()));

    // Propose with Alice and Bob standing IN, then Bob leaves before finalization.
    let proposed: Reply = vault.owner(
        verbs::PROPOSE,
        &proposal(
            "Before Departure",
            vec![alice.person.0, bob.person.0],
            bytes.clone(),
        ),
        home(),
    );
    let _: Reply = decode(
        &done(
            vault.call_as(
                &bob.key,
                verbs::YES,
                &DecisionArgs {
                    id: proposed.id,
                    words: "Keep it.".into(),
                },
                home(),
            ),
            &verbs::YES,
        )
        .0,
    );

    // Bob is removed before Alice casts the final yes -> finalization fails closed (`keepsake.unavailable`).
    let put_out = vault.owner_answer(
        people_verbs::PUT_OUT,
        &PutOutArgs {
            person: bob.person,
            how: PutOutHow::Remove,
        },
        home(),
    );
    vault.done_or_confirmed(put_out, &people_verbs::PUT_OUT);

    let final_blocked = refusal_of(vault.call_as(
        &alice.key,
        verbs::YES,
        &DecisionArgs {
            id: proposed.id,
            words: "Keep it.".into(),
        },
        home(),
    ));
    assert_eq!(final_blocked.word, words::UNAVAILABLE);
    assert_eq!(final_blocked.why, missing_refusal.why);
    assert!(
        vault
            .host()
            .gate()
            .store_snapshot()
            .get(&kept_key(proposed.id))
            .is_none()
    );
}

#[test]
fn departure_keeps_model_while_parent_erase_with_pack_off_purges_and_preserves_shared_blob() {
    for takes_model in [true, false] {
        let mut vault = open_vault();
        if takes_model {
            erase_takes_model(&mut vault);
        }
        let alice = vault.let_in("Alice", Some(home()));
        let bob = vault.let_in("Bob", Some(home()));
        let carol = vault.let_in("Carol", Some(home()));

        let shared_bytes = gguf_v3(b"shared-weights-across-two-keepsakes");
        let unshared_bytes = gguf_v3(b"unshared-weights-only-alice");
        let shared_hash = BlobHash::of(&shared_bytes);
        let unshared_hash = BlobHash::of(&unshared_bytes);

        // 1. Keep k_unshared (sole parent: Alice).
        let k_unshared: Reply = vault.owner(
            verbs::PROPOSE,
            &proposal("Alice Only", vec![alice.person.0], unshared_bytes.clone()),
            home(),
        );
        let _: Reply = decode(
            &done(
                vault.call_as(
                    &alice.key,
                    verbs::YES,
                    &DecisionArgs {
                        id: k_unshared.id,
                        words: "Keep it.".into(),
                    },
                    home(),
                ),
                &verbs::YES,
            )
            .0,
        );

        // 2. Keep k_shared_1 (parents: Alice, Bob) and k_shared_2 (parents: Bob, Carol) with identical bytes.
        let k_shared_1: Reply = vault.owner(
            verbs::PROPOSE,
            &proposal(
                "Alice And Bob",
                vec![alice.person.0, bob.person.0],
                shared_bytes.clone(),
            ),
            home(),
        );
        for key in [&alice.key, &bob.key] {
            let _: Reply = decode(
                &done(
                    vault.call_as(
                        key,
                        verbs::YES,
                        &DecisionArgs {
                            id: k_shared_1.id,
                            words: "Keep it.".into(),
                        },
                        home(),
                    ),
                    &verbs::YES,
                )
                .0,
            );
        }

        let k_shared_2: Reply = vault.owner(
            verbs::PROPOSE,
            &proposal(
                "Bob And Carol",
                vec![bob.person.0, carol.person.0],
                shared_bytes.clone(),
            ),
            home(),
        );
        for key in [&bob.key, &carol.key] {
            let _: Reply = decode(
                &done(
                    vault.call_as(
                        key,
                        verbs::YES,
                        &DecisionArgs {
                            id: k_shared_2.id,
                            words: "Keep it.".into(),
                        },
                        home(),
                    ),
                    &verbs::YES,
                )
                .0,
            );
        }

        assert_eq!(blob_uses_closed(&mut vault, &unshared_hash), 1);
        assert_eq!(blob_uses_closed(&mut vault, &shared_hash), 2);

        // Ordinary departure (putting Bob out without erasing him) leaves ALL kept models intact.
        let bob_leaves = vault.owner_answer(
            people_verbs::PUT_OUT,
            &PutOutArgs {
                person: bob.person,
                how: PutOutHow::Remove,
            },
            home(),
        );
        vault.done_or_confirmed(bob_leaves, &people_verbs::PUT_OUT);
        let bob_entity = vault
            .host()
            .gate()
            .store_snapshot()
            .get(&RowKey::by_id(TABLE_ENTITY, bob.person.0))
            .expect("departed parent row still stands")
            .read::<core_pack_api::rows::memory::EntityBody>()
            .expect("person body");
        assert_eq!(
            bob_entity.fields.get("standing").map(String::as_str),
            Some("out")
        );

        let list_after_leave: ListReply = vault.owner(verbs::LIST, &PlaceArgs::default(), home());
        assert_eq!(list_after_leave.items.len(), 3);
        assert_eq!(blob_uses_closed(&mut vault, &shared_hash), 2);

        // Switch `keepsake` pack OFF, then erase Alice.
        let switch_off = Name::new("pack.switch_off");
        done(
            vault.owner_answer(switch_off.clone(), &pack_keepsake::PACK, home()),
            &switch_off,
        );

        vault.erase(&RowKey::by_id(TABLE_ENTITY, alice.person.0), home());

        if takes_model {
            // With pack OFF: Alice's keepsakes (k_unshared, k_shared_1) are purged;
            // unshared blob is deleted, while shared blob stays for k_shared_2 (1 use left)!
            let rows_after_alice = vault.stored_rows();
            assert_eq!(blob_uses_closed(&mut vault, &unshared_hash), 0);
            assert_eq!(blob_uses_closed(&mut vault, &shared_hash), 1);
            assert!(
                !rows_after_alice
                    .iter()
                    .any(|(k, _)| *k == kept_key(k_unshared.id))
            );
            assert!(
                !rows_after_alice
                    .iter()
                    .any(|(k, _)| *k == kept_key(k_shared_1.id))
            );
            assert!(
                rows_after_alice
                    .iter()
                    .any(|(k, _)| *k == kept_key(k_shared_2.id))
            );
            assert!(
                vault
                    .large_bytes_holding(b"unshared-weights-only-alice")
                    .is_empty()
            );
            assert_eq!(
                vault
                    .large_bytes_holding(b"shared-weights-across-two-keepsakes")
                    .len(),
                1
            );

            // Reopen and erase Carol (still with pack OFF): last use of shared blob goes and file leaves disk.
            vault.reopen();
            vault.erase(&RowKey::by_id(TABLE_ENTITY, carol.person.0), home());

            let rows_after_carol = vault.stored_rows();
            assert_eq!(blob_uses_closed(&mut vault, &shared_hash), 0);
            assert!(
                !rows_after_carol
                    .iter()
                    .any(|(k, _)| *k == kept_key(k_shared_2.id))
            );
            assert!(
                vault
                    .large_bytes_holding(b"shared-weights-across-two-keepsakes")
                    .is_empty()
            );
        } else {
            let check_files = |vault: &mut Vault| {
                let snap = vault.host().gate().store_snapshot();
                for kept in [&k_unshared, &k_shared_1, &k_shared_2] {
                    assert!(snap.get(&kept_key(kept.id)).is_some());
                }
                assert_eq!(blob_uses_closed(vault, &unshared_hash), 1);
                assert_eq!(blob_uses_closed(vault, &shared_hash), 2);
                assert_eq!(
                    blob_bytes_closed(vault, &unshared_hash),
                    Some(unshared_bytes.clone())
                );
                assert_eq!(
                    blob_bytes_closed(vault, &shared_hash),
                    Some(shared_bytes.clone())
                );
                assert_eq!(vault.large_bytes_holding(&unshared_bytes).len(), 1);
                assert_eq!(vault.large_bytes_holding(&shared_bytes).len(), 1);
            };
            check_files(&mut vault);
            vault.reopen();
            vault.erase(&RowKey::by_id(TABLE_ENTITY, carol.person.0), home());
            check_files(&mut vault);
            vault.reopen();
            let on = Name::new("pack.switch_on");
            done(
                vault.owner_answer(on.clone(), &pack_keepsake::PACK, home()),
                &on,
            );
            let lone: ReadReply =
                vault.owner(verbs::READ, &WhichArgs { id: k_unshared.id }, home());
            assert_eq!(lone.summary.parent_count, 1);
            assert!(lone.summary.parents.is_empty());
            assert!(lone.decisions.is_empty());
            for id in [k_shared_1.id, k_shared_2.id] {
                let shared: ReadReply = vault.owner(verbs::READ, &WhichArgs { id }, home());
                assert_eq!(shared.summary.parent_count, 2);
                assert_eq!(shared.summary.parents, [bob.person.0]);
                assert_eq!(shared.agreed, [bob.person.0]);
                assert_eq!(shared.decisions.len(), 1);
            }
        }
    }
}

#[test]
fn replica_keeps_draft_local_and_carries_kept_with_blob() {
    let mut first = open_vault();
    let mut second = first.pair_a_second_machine();
    first.give_a_full_copy(&mut second);

    let owner = first.owner_person().0;
    let bytes = gguf_v3(b"travelling-kept-bytes");
    let hash = BlobHash::of(&bytes);

    // Propose on machine 1 and exchange -> draft stays local, never travels to machine 2.
    let proposed: Reply = first.owner(
        verbs::PROPOSE,
        &proposal("Traveller", vec![owner], bytes.clone()),
        home(),
    );
    first.exchange_with(&mut second);

    assert!(
        first
            .host()
            .gate()
            .store_snapshot()
            .get(&draft_key(proposed.id))
            .is_some()
    );
    assert!(
        second
            .host()
            .gate()
            .store_snapshot()
            .get(&draft_key(proposed.id))
            .is_none(),
        "keepsake.draft must stay on the proposing machine"
    );

    // Also propose a second draft that stays pending while the first is finalized.
    let local_only: Reply = first.owner(
        verbs::PROPOSE,
        &proposal(
            "Still Local Draft",
            vec![owner],
            gguf_v3(b"still-local-draft-bytes"),
        ),
        home(),
    );

    // Finalize the first on machine 1 and run the real host-to-host exchange.
    // Deleting the local-only draft via Memory own-kind delete writes a `memory.mark`
    // that peer receive properly rejects as `replica.local_authority` while accepting
    // the travelling `keepsake.kept` row and its pinned blob.
    let kept: Reply = first.owner(
        verbs::YES,
        &DecisionArgs {
            id: proposed.id,
            words: "Keep it.".into(),
        },
        home(),
    );
    assert_eq!(kept.state, ReplyState::Kept);

    let here = core_machine::MachineId(first.host().gate().machine());
    let there = core_machine::MachineId(second.host().gate().machine());
    for round in 0..16 {
        first.host().send_to(there).expect("first sends to second");
        second.host().send_to(here).expect("second sends to first");
        let (h1, h2) = (first.host(), second.host());
        let mut received = h2.receive_asking(&mut |_, ask| h1.piece_for(there, ask));
        received.extend(h1.receive_asking(&mut |_, ask| h2.piece_for(here, ask)));
        let unexpected: Vec<_> = received
            .iter()
            .flat_map(|(_, report)| &report.refused)
            .filter(|r| r.word != Name::new("replica.local_authority"))
            .collect();
        assert!(
            unexpected.is_empty(),
            "unexpected replica refusals: {unexpected:?}"
        );
        if received.iter().all(|(_, report)| report.taken == 0) {
            break;
        }
        assert!(round < 15, "replica exchange did not settle");
    }

    let second_snap = second.host().gate().store_snapshot();
    assert!(second_snap.get(&draft_key(proposed.id)).is_none());
    assert!(
        second_snap.get(&draft_key(local_only.id)).is_none(),
        "pending keepsake.draft must remain local to machine 1"
    );
    assert!(
        second_snap.get(&kept_key(proposed.id)).is_some(),
        "keepsake.kept must travel to machine 2"
    );
    let mut links = proposed.id.to_stored().to_vec();
    links.extend_from_slice(b"/p/");
    let here_snap = first.host().gate().store_snapshot();
    let parts = here_snap.scan(&kinds::DECISION, &links);
    assert_eq!(parts.len(), 1);
    assert_eq!(second_snap.scan(&kinds::DECISION, &links), parts);
    assert_eq!(blob_uses_closed(&mut second, &hash), 1);
    assert_eq!(blob_bytes_closed(&mut second, &hash), Some(bytes));
    assert!(
        second
            .large_bytes_holding(b"still-local-draft-bytes")
            .is_empty(),
        "local draft blob must not travel to machine 2"
    );
}

#[test]
fn custody_read_kept_bytes_enforces_place_sources_and_integrity() {
    let mut vault = open_vault();
    erase_takes_model(&mut vault);
    let owner = vault.owner_person().0;
    let bytes = gguf_v3(b"verified-custody-helper-bytes");
    let proposed: Reply = vault.owner(
        verbs::PROPOSE,
        &proposal("Helper Check", vec![owner], bytes.clone()),
        home(),
    );
    let kept: Reply = vault.owner(
        verbs::YES,
        &DecisionArgs {
            id: proposed.id,
            words: "Keep it.".into(),
        },
        home(),
    );
    assert_eq!(kept.state, ReplyState::Kept);

    let owner_person = vault.owner_person();
    let now = vault.now();
    let snap = vault.host().gate().store_snapshot();
    let make_cx = |place: Place| ActContext {
        actor: Holder::person(owner_person),
        for_whom: Holder::person(owner_person),
        place,
        settings: BTreeMap::from([(PARENTS_YES_REQUIRED, Value::Bool(true))]),
        at: Moment(now),
        act: test_id("helper-read"),
        scope: ScopeValue::nothing(owner, Moment(now)),
    };

    // Valid exact-place read with complete sources succeeds.
    let ok_core = SnapshotCore {
        writer: Writer {
            id: owner,
            class: WriterClass::Human,
        },
        blob_bytes: bytes.clone(),
        sources: SourcesSeen {
            shown: 1,
            withheld: 0,
            gone: 0,
        },
    };
    assert_eq!(
        read_kept_bytes(&make_cx(home()), &snap, &ok_core, kept.id),
        Ok(bytes.clone())
    );

    // Withheld-but-standing parent is NOT gone and succeeds.
    let withheld_core = SnapshotCore {
        sources: SourcesSeen {
            shown: 0,
            withheld: 1,
            gone: 0,
        },
        ..ok_core.clone()
    };
    assert_eq!(
        read_kept_bytes(&make_cx(home()), &snap, &withheld_core, kept.id),
        Ok(bytes.clone())
    );

    // Wrong place fails `keepsake.unavailable`.
    let other_place = Place {
        relationship: Axis::One(test_id("other")),
        ..home()
    };
    assert_eq!(
        read_kept_bytes(&make_cx(other_place), &snap, &ok_core, kept.id)
            .unwrap_err()
            .word,
        words::UNAVAILABLE
    );

    // Gone source fails `keepsake.unavailable`.
    let gone_core = SnapshotCore {
        sources: SourcesSeen {
            shown: 0,
            withheld: 0,
            gone: 1,
        },
        ..ok_core.clone()
    };
    assert_eq!(
        read_kept_bytes(&make_cx(home()), &snap, &gone_core, kept.id)
            .unwrap_err()
            .word,
        words::UNAVAILABLE
    );

    // A default root needs no sources, even if its last parent link goes away.
    let mut default_vault = open_vault();
    let parent = default_vault.let_in("Clover", Some(home()));
    let draft: Reply = default_vault.owner(
        verbs::PROPOSE,
        &proposal("Independent", vec![parent.person.0], bytes.clone()),
        home(),
    );
    done(
        default_vault.call_as(&parent.key, verbs::YES, &decision(draft.id, "yes"), home()),
        &verbs::YES,
    );
    default_vault.erase(&RowKey::by_id(TABLE_ENTITY, parent.person.0), home());
    let after = default_vault.host().gate().store_snapshot();
    assert_eq!(
        read_kept_bytes(&make_cx(home()), &after, &gone_core, draft.id),
        Ok(bytes.clone())
    );

    // Corrupt blob bytes fail `keepsake.invalid` without leaking bytes.
    let mut corrupt = bytes;
    corrupt[0] ^= 0xFF;
    let corrupt_core = SnapshotCore {
        blob_bytes: corrupt,
        ..ok_core
    };
    assert_eq!(
        read_kept_bytes(&make_cx(home()), &snap, &corrupt_core, kept.id)
            .unwrap_err()
            .word,
        words::INVALID
    );
}

#[test]
fn custody_refuses_an_archived_file_before_opening_it_in_both_erase_modes() {
    for tied in [false, true] {
        let mut vault = open_vault();
        if tied {
            erase_takes_model(&mut vault);
        }
        let person = vault.owner_person();
        let bytes = gguf_v3(b"opened only while active");
        let args = proposal("Set aside", vec![person.0], bytes.clone());
        let draft: Reply = vault.owner(verbs::PROPOSE, &args, home());
        let kept: Reply = vault.owner(verbs::YES, &decision(draft.id, "yes"), home());
        let which = WhichArgs { id: kept.id };
        let now = Moment(vault.now());
        let cx = ActContext {
            actor: Holder::person(person),
            for_whom: Holder::person(person),
            place: home(),
            settings: BTreeMap::new(),
            at: now,
            act: test_id("archived-read"),
            scope: ScopeValue::nothing(person.0, now),
        };
        let core = SnapshotCore {
            writer: Writer {
                id: person.0,
                class: WriterClass::Human,
            },
            blob_bytes: bytes.clone(),
            sources: SourcesSeen {
                shown: 1,
                withheld: 0,
                gone: 0,
            },
        };

        let _: WhichArgs = vault.owner(verbs::ARCHIVE, &which, home());
        let archived = vault.host().gate().store_snapshot();
        let refusal = read_kept_bytes(&cx, &archived, &Unopened(core.clone()), kept.id);
        assert_eq!(refusal.unwrap_err().word, words::UNAVAILABLE);

        let _: WhichArgs = vault.owner(verbs::RESTORE, &which, home());
        let restored = vault.host().gate().store_snapshot();
        assert_eq!(read_kept_bytes(&cx, &restored, &core, kept.id), Ok(bytes));
    }
}

/// [`SnapshotCore`] for an act that must not open a file.
struct Unopened(SnapshotCore);

impl CoreCalls for Unopened {
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        self.0.call_verb(verb, input)
    }

    fn call_port(
        &self,
        call: &PortCall,
        request: &[u8],
        bound: Option<&core_pack_api::BoundEnvelope>,
    ) -> PortAnswer {
        self.0.call_port(call, request, bound)
    }

    fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer> {
        self.0.fill_outcome(call)
    }

    fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        self.0.stage_blob(bytes)
    }

    fn read_blob(
        &self,
        _view: &dyn View,
        _row: &RowKey,
        _hash: &BlobHash,
        _range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        panic!("the file is not opened")
    }

    fn memory(&self) -> &dyn MemoryCalls {
        &self.0
    }
}

/// Minimal `CoreCalls` adapter backed by a real Store snapshot for testing stale batches and
/// `custody::read_kept_bytes` boundary conditions.
#[derive(Clone)]
struct SnapshotCore {
    writer: Writer,
    blob_bytes: Vec<u8>,
    sources: SourcesSeen,
}

impl CoreCalls for SnapshotCore {
    fn call_verb(&self, _verb: &Name, _input: &[u8]) -> InnerCall {
        unreachable!()
    }

    fn call_port(
        &self,
        _call: &PortCall,
        _request: &[u8],
        _bound: Option<&core_pack_api::BoundEnvelope>,
    ) -> PortAnswer {
        unreachable!()
    }

    fn fill_outcome(&self, _call: &PortCall) -> Option<PortAnswer> {
        None
    }

    fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        Ok(BlobHash::of(bytes))
    }

    fn read_blob(
        &self,
        _view: &dyn View,
        _row: &RowKey,
        _hash: &BlobHash,
        _range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        Ok(self.blob_bytes.clone())
    }

    fn memory(&self) -> &dyn MemoryCalls {
        self
    }
}

impl MemoryCalls for SnapshotCore {
    fn put_record(
        &self,
        _view: &dyn View,
        _kind: &core_pack_api::rows::store::KindDecl,
        _cx: &WriteContext,
        _new: core_pack_api::rows::memory::NewRecord,
    ) -> Result<(core_pack_api::rows::memory::RecordId, Batch), Refusal> {
        unreachable!()
    }

    fn archive(
        &self,
        _view: &dyn View,
        _cx: &WriteContext,
        _key: &RowKey,
    ) -> Result<Batch, Refusal> {
        unreachable!()
    }

    fn put_table_row(
        &self,
        view: &dyn View,
        _kind: &core_pack_api::rows::store::KindDecl,
        _cx: &WriteContext,
        row: Draft,
        _written_from: &[RowKey],
    ) -> Result<Batch, Refusal> {
        let key = row.key.clone();
        let expected = view
            .get(&key)
            .map_or(Expected::Absent, |r| Expected::Version(r.version()));
        Ok(Batch::new().expect(key, expected).put(row))
    }

    fn delete_own_kind(
        &self,
        view: &dyn View,
        _cx: &WriteContext,
        key: &RowKey,
    ) -> Result<Batch, Refusal> {
        let row = view
            .get(key)
            .ok_or_else(|| Refusal::new(Name::new("memory.not_shown"), "absent"))?;
        Ok(Batch::new()
            .expect(key.clone(), Expected::Version(row.version()))
            .delete(key.clone()))
    }

    fn writer(&self) -> Option<Writer> {
        Some(self.writer)
    }

    fn sources_seen(&self, _view: &dyn View, _row: &RowKey) -> Option<SourcesSeen> {
        Some(self.sources)
    }

    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        view.get(key)
    }

    fn read_rows(
        &self,
        view: &dyn View,
        table: &Name,
        filter: &core_pack_api::rows::memory::Filter,
        limit: usize,
    ) -> Vec<core_pack_api::rows::memory::Seen> {
        let mut out: BTreeMap<Vec<u8>, Row> = BTreeMap::new();
        for (key, row) in view.scan(table, &[]) {
            if filter.selects(&row) {
                out.insert(key, row);
            }
        }
        out.into_iter()
            .take(if limit == 0 { usize::MAX } else { limit })
            .map(|(k, row)| core_pack_api::rows::memory::Seen {
                key: RowKey::new(table.clone(), k),
                row,
            })
            .collect()
    }

    fn plain_search(
        &self,
        _view: &dyn View,
        _query: &core_pack_api::rows::memory::Query,
    ) -> Vec<core_pack_api::rows::memory::Found> {
        Vec::new()
    }
}
