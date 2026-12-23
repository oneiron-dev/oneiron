//! Each of the seven verbs that write a run is the Owner's, and opened by a key of its own (`fold.owner_open.*`).

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::powers;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::RowKey;
use pack_context_folding::forms::*;
use pack_context_folding::{body, declaration, verbs, words};
use proofs_host::openings::{Openings, at, plain};
use proofs_host::{Vault, decode, done};

const TEST: Purpose = Purpose::new("fold.owner_key_test");

fn place() -> Place {
    Place::whole_world(Id::of(TEST, &[b"shared world"]))
}

fn run(n: u32) -> Id {
    Id::of(TEST, &[&n.to_le_bytes()])
}

fn turns(v: &mut Vault) -> Vec<RowKey> {
    let mut put = |text: &str| {
        let note = PutRecordInput {
            kind: proofs_test_client::kinds::NOTE,
            text: text.into(),
            fields: Default::default(),
            source: Source::UserStated,
            level: level::PUBLIC,
            written_from: Vec::new(),
            origin: Vec::new(),
            occurred: None,
        };
        decode(
            &done(
                v.owner_frame(PUT_RECORD, at(place(), &note), place()),
                &PUT_RECORD,
            )
            .0,
        )
    };
    ["zero", "one", "two", "three", "four"]
        .map(|text| put(text))
        .to_vec()
}

fn mark(v: &mut Vault, n: u32) -> MarkArgs {
    let turns = turns(v);
    MarkArgs {
        run: run(n),
        turns,
        from: 1,
        through: 1,
        kind: Some(FoldKind::ReplOutput),
        note: Some("a note".into()),
        step: 2,
    }
}

fn marked(v: &mut Vault, n: u32) -> (MarkArgs, u64) {
    let args = mark(v, n);
    let marked: Marked = v.owner(verbs::MARK, &args, place());
    (args, marked.fold)
}

fn stub(v: &mut Vault, n: u32) -> StubArgs {
    let (args, fold) = marked(v, n);
    let outputs = vec![FoldedTurn {
        turn: 1,
        handles: vec!["output:1".into()],
        ids: vec!["id-1".into()],
    }];
    StubArgs {
        run: args.run,
        fold,
        turns: args.turns,
        outputs,
    }
}

#[test]
fn owner_key_fold() {
    let closed: Name = words::NOT_YOUR_RUN;
    Openings::of(declaration(), body())
        .beside(
            pack_context_board::declaration(),
            pack_context_board::body(),
        )
        .beside(
            proofs_test_client::declaration(),
            proofs_test_client::body(),
        )
        .ordinary(
            &[
                verbs::LIST,
                verbs::DESCRIBE,
                verbs::WINDOW,
                powers::READ,
                powers::WORK,
            ],
            place(),
        )
        .verb(verbs::MARK, closed.clone(), |v, n| plain(&mark(v, n)))
        .verb(verbs::UNMARK, closed.clone(), |v, n| {
            plain(&FoldRef {
                run: run(n),
                fold: marked(v, n).1,
            })
        })
        .verb(verbs::STUB_PUT, closed.clone(), |v, n| plain(&stub(v, n)))
        .verb(verbs::UNFOLD, closed.clone(), |v, n| {
            let args = stub(v, n);
            let _: StubPut = v.owner(verbs::STUB_PUT, &args, place());
            plain(&UnfoldArgs {
                run: args.run,
                fold: args.fold,
                step: 2,
            })
        })
        .verb(verbs::COMPACT, closed.clone(), |v, n| {
            plain(&CompactArgs {
                run: run(n),
                turns: turns(v),
                note: None,
            })
        })
        .verb(verbs::IDLE_NOTE, closed.clone(), |v, n| {
            let cache_expires_ms = v.now() + 300_000;
            plain(&IdleNoteArgs {
                run: run(n),
                parked: true,
                class: "user".into(),
                session: "connected".into(),
                cache_expires_ms,
            })
        })
        .verb(verbs::PACKET_PUT, closed, |v, n| {
            plain(&PacketArgs {
                run: run(n),
                text: "a packet".into(),
                read: turns(v),
            })
        })
        .hold();
}
