//! Custody, unanimous parent consent, direct-only identity, stale-version races, reopen,
//! departure vs parent-erase blob cleanup, and replica travel tests for `pack-keepsake`.

use core_gate::core_body::part_b::{
    checkin::{OPEN_SUDO, OpenSudoArgs},
    people::{self as people_verbs, PutOutArgs},
};
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{MemoryCalls, SourcesSeen, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Draft, Expected, Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall,
};
use core_people::acts::PutOutHow;
use pack_keepsake::custody::kept_key;
use pack_keepsake::forms::{
    DecisionArgs, ListReply, PlaceArgs, ProposalArgs, ProposalFile, ReadReply, Reply, SummaryState,
    WhichArgs,
};
use pack_keepsake::{PARENTS_YES_REQUIRED, body, declaration, verbs, words};
use proofs_host::{Build, Vault, calling_pack, decode, done, host_account};
use serde::Serialize;
use std::collections::BTreeMap;

mod support;
use support::{gguf_v3, proposal, require_yes};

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
