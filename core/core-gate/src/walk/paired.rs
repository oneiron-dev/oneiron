use super::bench::{at, done, done_as, owner};
use crate::core_body::part_b::machine::{REDEEM, SHOW_LINK, ShowLinkArgs};
use crate::open::{OpenArgs, Start, StoreAt};
use crate::{AuthoritySnapshot, Gate, HomeLinkState, ReconnectExchange, tick};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_grant::Reach;
use core_machine::MachineId;
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
use core_rows::scope::Moment;
use core_rows::store::Batch;
use core_secret::Keystore;
use proofs_host::openings::plain;
use std::path::Path;

pub(crate) fn disk(dir: &Path, start: Start, ms: u64) -> OpenArgs {
    OpenArgs::new(
        StoreAt::Folder(dir.join("data")),
        Keystore::open(&dir.join("keys")).unwrap(),
        at(ms),
    )
    .start(start)
    .first_person("Owner")
}

pub(crate) fn offer(home: &mut Gate, link: ShowLinkArgs, ms: u64) -> ChallengeBoundPin {
    done_as(owner(home, SHOW_LINK, plain(&link), ms))
}

pub(crate) fn vault_link(answer: Option<LinkAnswer>) -> ShowLinkArgs {
    ShowLinkArgs {
        reach: Reach::Vault,
        answer,
        temporary: None,
    }
}

/// Redeem before first contact so callers can arrange residence or simulate a restart.
pub(crate) fn pair(home: &mut Gate, peer: &mut Gate, answer: Option<LinkAnswer>, ms: u64) {
    pair_with(home, peer, vault_link(answer), ms);
}

pub(crate) fn pair_with(
    home: &mut Gate,
    peer: &mut Gate,
    link: ShowLinkArgs,
    ms: u64,
) -> (MachineId, crate::Receipt) {
    let pin = offer(home, link, ms);
    let reply = peer.answer_pairing(&pin, at(ms + 1)).unwrap();
    let (out, receipt) = done(owner(home, REDEEM, plain(&reply), ms + 2));
    let machine: MachineId = postcard::from_bytes(&out).unwrap();
    assert_eq!(machine, MachineId(peer.machine));
    (machine, receipt)
}

pub(crate) fn land(gate: &mut Gate, batch: Batch, ms: u64) {
    let commit = tick::CoreCommit::new(gate, tick::VERB_TICK, &ms.to_le_bytes()).batch(batch);
    tick::land(gate, commit, at(ms)).unwrap();
}

pub(crate) fn proof(peer: MachineId, ms: u64) -> ReconnectExchange {
    const P: Purpose = Purpose::new("test.gate.receive");
    ReconnectExchange {
        peer,
        home_term: 1,
        cut: Id::of(P, &[b"compare"]),
        exchange_id: Id::of(P, &[format!("contact {ms}").as_bytes()]),
        authenticated_at: Moment(ms),
        expires_at: Some(Moment(ms + 100)),
    }
}

pub(crate) fn compare(gate: &mut Gate, e: ReconnectExchange) {
    use core_replica::behind::{StoredBehind, move_copy, peer_copy};
    use core_replica::{BehindMove, BehindState};

    let view = gate.store.snapshot();
    let by = match peer_copy(&view, e.peer).state {
        StoredBehind::NotFilled => BehindMove::Fill,
        StoredBehind::CaughtUp => BehindMove::Change,
        other => panic!("unexpected peer copy state: {other:?}"),
    };
    let batch = move_copy(&view, e.peer, by, BehindState::Behind, None).unwrap();
    land(gate, batch, e.authenticated_at.0);
    let batch = core_replica::exchanged(
        &gate.store.snapshot(),
        e.peer,
        e.cut,
        e.cut,
        e.authenticated_at,
    )
    .unwrap();
    land(gate, batch, e.authenticated_at.0);
}

pub(crate) fn hand_lane(gate: &mut Gate, e: ReconnectExchange) {
    gate.set_authority_snapshot(AuthoritySnapshot {
        home_term: e.home_term,
        contact_generation: e.authenticated_at.0,
        state: HomeLinkState::Handed,
        executor_epoch: 2,
        account_epoch: 3,
        expires_at: e.expires_at,
    });
}

pub(crate) fn interrupted_pack_work(g: &mut Gate) -> core_run::TryId {
    let here = crate::open::run_here(g, at(12));
    let new = core_run::NewPackWork {
        pack: &Name::new("notes"),
        kind: &Name::new("notes.index"),
        may_be_taken_again: true,
        tried_again_on: &[],
        key: b"index",
        bytes: &[],
        place: crate::open::vault_place(),
        started_under: core_run::StartedUnder {
            act: Id::of(Purpose::new("test.gate.receive"), &[b"index"]),
            grant: None,
        },
        asker: None,
        started_by: None,
    };
    let work = core_run::pack_work_id(new.pack, new.kind, new.key);
    let batch = core_run::enqueue_pack_work(&g.store.snapshot(), &here, new, 60).unwrap();
    land(g, batch, 12);
    let view = g.store.snapshot();
    let tr = core_run::open_try_of(&view, work).unwrap().id();
    let holder = tick::due::worker(g);
    let batch = core_run::claim_and_start(&view, &here, tr, holder, 60, true, None).unwrap();
    land(g, batch, 12);
    tr
}
