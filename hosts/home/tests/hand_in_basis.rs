//! Real Gate calls in a disposable vault. No merge, outside process, or model is involved.

use core_pack_api::Access;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach, powers, roles};
use core_pack_api::rows::scope::{Axis, Place};
use host_node::forms::Forms;
use pack_program::forms::{
    HandInArgs, HandInCut, HandInCutArgs, HandInCutSeen, HandInProof, HandInReply, HandInSeen,
    LandState, LandingBefore, LandingSeen, ReadingRow, RestoreLandingArgs,
};
use pack_program::{HAND_IN_ROW, LANDING_ROW, READING_ROW, verbs, words};
use pack_tasks::forms::{CreateArgs, Created, FinishArgs, Moved, NoteArgs, TaskRef, TaskState};
use pack_tasks::verbs as tasks;
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde_json::json;
use std::collections::BTreeSet;

struct Lane {
    vault: Vault,
    forms: Forms,
    holder: LetIn,
    peer_builder: LetIn,
    reader: LetIn,
}

impl Lane {
    fn open(place: Place) -> Self {
        let program = pack_program::declaration();
        let cut_verb = program
            .verbs
            .iter()
            .find(|verb| verb.name == verbs::HAND_IN_CUT)
            .expect("program.hand_in_cut is declared");
        assert_eq!(cut_verb.access, Access::Read);
        assert_eq!(cut_verb.power, verbs::HAND_IN_CUT);
        assert!(cut_verb.effects.is_empty());
        let member_preset = program
            .words
            .role_presets
            .iter()
            .find(|preset| preset.role == roles::MEMBER)
            .expect("MEMBER preset");
        assert!(!member_preset.powers.contains(&verbs::HAND_IN_CUT));

        let hand_in_verb = program
            .verbs
            .iter()
            .find(|verb| verb.name == verbs::HAND_IN)
            .expect("program.hand_in");
        assert_eq!(
            hand_in_verb.output,
            pack_program::forms::names::HAND_IN_SEEN
        );
        let landing_verb = program
            .verbs
            .iter()
            .find(|verb| verb.name == verbs::LANDING)
            .expect("program.landing");
        assert_eq!(
            landing_verb.output,
            pack_program::forms::names::LANDING_SEEN
        );

        let tasks_decl = pack_tasks::declaration();
        let forms = Forms::of(
            &core_gate::tables::core_decl().unwrap(),
            std::slice::from_ref(&program),
            &[pack_program::forms],
        );
        assert!(forms.rpc_binding(&verbs::HAND_IN).is_some());
        assert!(forms.rpc_binding(&verbs::HAND_IN_CUT).is_some());
        assert!(forms.rpc_binding(&verbs::LANDING).is_some());

        let build = Build::default()
            .with_pack(tasks_decl.clone(), pack_tasks::body())
            .with_pack(program.clone(), pack_program::body());
        let mut vault = Vault::open(build);
        vault.install(&tasks_decl);
        vault.install(&program);
        let holder = vault.let_in("Builder", Some(place));
        let peer_builder = vault.let_in("Peer builder", Some(place));
        let reader = vault.let_in("Reader", None);
        vault.give(
            Holder::person(reader.person),
            None,
            &[powers::READ, verbs::HAND_IN_CUT],
            Reach::At(place),
        );
        Self {
            vault,
            forms,
            holder,
            peer_builder,
            reader,
        }
    }

    fn create(&mut self, place: Place) -> Id {
        let args = CreateArgs {
            open_to_take: Some(true),
            ..CreateArgs::line("Review the change")
        };
        let made: Created = self.vault.owner(tasks::CREATE, &args, place);
        made.task
    }

    fn take_by(&mut self, who: &LetIn, place: Place, task: Id) -> Id {
        let reply = self
            .vault
            .call_signed(&who.key, tasks::TAKE, &TaskRef { task }, place);
        let moved: Moved = decode(&done(reply, &tasks::TAKE).0);
        assert_eq!(moved.state, TaskState::Taken);
        moved.attempt.unwrap()
    }

    fn take(&mut self, place: Place) -> (Id, Id) {
        let task = self.create(place);
        let holder = self.holder;
        let attempt = self.take_by(&holder, place, task);
        (task, attempt)
    }

    fn cut_work(&mut self, place: Place, work: Option<String>) -> HandInCutSeen {
        let args = HandInCutArgs { work: work.clone() };
        let text = json!({"work": work}).to_string();
        let verb = verbs::HAND_IN_CUT;
        let wire = self.forms.args(&verb, &text, None).unwrap().unwrap();
        assert_eq!(wire, postcard::to_allocvec(&args).unwrap());
        // Positional argument form agrees byte-for-byte with Option<String>.
        assert_eq!(wire, postcard::to_allocvec(&work).unwrap());
        if work.is_none() {
            assert_eq!(self.forms.args(&verb, "{}", None).unwrap().unwrap(), wire);
        }
        let answer = self
            .vault
            .call_as(&self.reader.key, verb.clone(), &work, place);
        let (bytes, _) = done(answer, &verb);
        let seen: HandInCutSeen = decode(&bytes);
        assert_eq!(postcard::to_allocvec(&seen).unwrap(), bytes);
        let named = self.forms.output(&verb, &bytes).unwrap();
        assert_eq!(
            serde_json::from_value::<HandInCutSeen>(named.clone()).unwrap(),
            seen
        );
        if work.is_none() {
            assert_eq!(named, json!({"cut": seen.cut}));
        } else {
            assert!(named["history"].is_array());
            assert_eq!(named.get("current"), Some(&json!(seen.current)));
        }
        seen
    }

    fn cut(&mut self, place: Place, task: Option<Id>) -> HandInCutSeen {
        self.cut_work(place, task.map(|id| id.to_hex()))
    }

    fn accept_by(
        &mut self,
        who: &LetIn,
        place: Place,
        task: Id,
        attempt: Id,
        head: &str,
    ) -> HandInProof {
        let args = hand_in(task.to_hex(), head);
        let verb = verbs::HAND_IN;
        let text = serde_json::to_string(&args).unwrap();
        let wire = self.forms.args(&verb, &text, None).unwrap().unwrap();
        assert_eq!(wire, postcard::to_allocvec(&args).unwrap());
        let answer = self.vault.call_signed(&who.key, verb.clone(), &args, place);
        let (bytes, receipt) = done(answer, &verb);
        let holder = who.person.into();
        assert_eq!(receipt.actor.id, holder);
        let changed_tables: BTreeSet<_> = receipt
            .changed
            .iter()
            .filter(|key| key.table.is_under(&pack_program::PACK))
            .map(|key| key.table.clone())
            .collect();
        let expected_tables: BTreeSet<_> = [HAND_IN_ROW, LANDING_ROW, READING_ROW].into();
        assert_eq!(changed_tables, expected_tables);

        let expected = HandInProof {
            id: receipt.call.0,
            at: receipt.at,
            work: args.work,
            task,
            place,
            repo: args.repo,
            branch: args.branch,
            head: args.head,
            holder,
            attempt,
        };
        let seen: HandInReply = decode(&bytes);
        assert_eq!(seen.proof.as_ref(), Some(&expected));
        assert_eq!(postcard::to_allocvec(&seen).unwrap(), bytes);
        let legacy: LandingSeen = decode(&bytes);
        let task_reply: HandInSeen = decode(&bytes);
        assert_eq!(task_reply.landing, legacy);
        assert_eq!(task_reply.proof, expected);
        let (_, tail) = postcard::take_from_bytes::<LandingSeen>(&bytes).unwrap();
        assert_eq!(tail, postcard::to_allocvec(&expected).unwrap());
        assert_eq!(legacy.state, LandState::HandedIn);
        assert_eq!(legacy.attempt, Some(attempt));

        let mut named = json!(legacy);
        named["proof"] = json!(expected);
        assert_eq!(self.forms.output(&verb, &bytes), Some(named));
        expected
    }

    fn accept(&mut self, place: Place, task: Id, attempt: Id, head: &str) -> HandInProof {
        let holder = self.holder;
        self.accept_by(&holder, place, task, attempt, head)
    }

    fn standing(&mut self, place: Place, task: Id, history: &[HandInProof]) -> HandInCutSeen {
        let seen = self.cut(place, Some(task));
        assert_eq!(seen.history.as_deref(), Some(history));
        assert_eq!(seen.current.as_ref(), history.last());
        assert_eq!(self.cut(place, None).cut, seen.cut);
        seen
    }
}

fn hand_in(work: String, head: &str) -> HandInArgs {
    HandInArgs {
        work,
        repo: "unused".into(),
        branch: "change".into(),
        head: head.into(),
        route: None,
    }
}

fn check_grants(lane: &mut Lane, place: Place, task: Id) {
    let work = task.to_hex();
    let query = HandInCutArgs {
        work: Some(work.clone()),
    };
    // Member preset does NOT grant program.hand_in_cut.
    let denied = lane
        .vault
        .call_as(&lane.holder.key, verbs::HAND_IN_CUT, &query, place);
    assert_eq!(refused(denied).word.as_str(), "grant.missing_power");
    // Explicitly granted peer has program.hand_in_cut without general program.landing power.
    let denied = lane
        .vault
        .call_as(&lane.reader.key, verbs::LANDING, &work, place);
    assert_eq!(refused(denied).word.as_str(), "grant.missing_power");
    // Wrong holder is refused with NOT_THE_HOLDER.
    let args = hand_in(work, "wrong");
    let denied = lane
        .vault
        .call_as(&lane.peer_builder.key, verbs::HAND_IN, &args, place);
    assert_eq!(refused(denied).word, words::NOT_THE_HOLDER);
    // Unclaimed task is refused with NOT_THE_HOLDER.
    let unclaimed = lane.create(place);
    let args = hand_in(unclaimed.to_hex(), "nobody");
    let denied = lane
        .vault
        .call_as(&lane.holder.key, verbs::HAND_IN, &args, place);
    assert_eq!(refused(denied).word, words::NOT_THE_HOLDER);
}

fn hidden_task(lane: &mut Lane, place: Place, work: String, empty: HandInCut) {
    let limited = lane.vault.let_in("No task visibility", None);
    lane.vault.give(
        Holder::person(limited.person),
        None,
        &[verbs::HAND_IN_CUT, verbs::HAND_IN, tasks::GET],
        Reach::At(place),
    );
    let cut: HandInCutSeen = lane.vault.done_by(
        Some(limited.key),
        verbs::HAND_IN_CUT,
        &HandInCutArgs { work: None },
        place,
    );
    assert_eq!(cut.cut, empty);
    let query = HandInCutArgs {
        work: Some(work.clone()),
    };
    let seen: HandInCutSeen =
        lane.vault
            .done_by(Some(limited.key), verbs::HAND_IN_CUT, &query, place);
    assert_eq!(
        (seen.cut, seen.history, seen.current),
        (empty, Some(Vec::new()), None)
    );
    let args = hand_in(work, "not plain");
    lane.vault.never_ask_for_reversible_work();
    let denied = lane
        .vault
        .call_as(&limited.key, verbs::HAND_IN, &args, place);
    assert_eq!(refused(denied).word, words::NOT_THE_HOLDER);
}

fn plain_work(lane: &mut Lane, place: Place, work: String, expected_cut: HandInCut) {
    let args = hand_in(work, "A");
    let answer = lane
        .vault
        .call_as(&lane.holder.key, verbs::HAND_IN, &args, place);
    let (bytes, receipt) = done(answer, &verbs::HAND_IN);
    assert!(receipt.changed.iter().all(|key| key.table != HAND_IN_ROW));
    let legacy: LandingSeen = decode(&bytes);
    assert_eq!(bytes, postcard::to_allocvec(&legacy).unwrap());
    let mut named = json!(legacy);
    named["proof"] = serde_json::Value::Null;
    assert_eq!(lane.forms.output(&verbs::HAND_IN, &bytes), Some(named));
    let reply: HandInReply = decode(&bytes);
    assert!(reply.proof.is_none());

    // program.landing keeps the exact 20-field LandingSeen JSON shape (no proof key).
    let read_answer = lane
        .vault
        .call_as(&lane.holder.key, verbs::LANDING, &args.work, place);
    let (read_bytes, _) = done(read_answer, &verbs::LANDING);
    let read: LandingSeen = decode(&read_bytes);
    assert_eq!(read.head, "A");
    assert!(read.attempt.is_none());
    let read_json = lane.forms.output(&verbs::LANDING, &read_bytes).unwrap();
    assert_eq!(read_json, json!(read));
    assert!(read_json.get("proof").is_none());

    // No acceptance record is fabricated for plain work, and cut is unchanged.
    let seen = lane.cut_work(place, Some(args.work));
    assert_eq!(
        (seen.cut, seen.history, seen.current),
        (expected_cut, Some(Vec::new()), None)
    );
}

fn check_stored_and_legacy(lane: &mut Lane, place: Place, history: &[HandInProof]) {
    let last = history.last().unwrap();
    let rows = lane.vault.stored_rows();
    let proofs: Vec<HandInProof> = rows
        .iter()
        .filter(|(key, _)| key.table == HAND_IN_ROW)
        .map(|(_, row)| row.read().unwrap())
        .collect();
    assert_eq!(proofs, history);
    let get = |table| {
        &rows
            .iter()
            .find(|(key, _)| key.table == table && key.key == last.work.as_bytes())
            .unwrap()
            .1
    };
    let row = get(LANDING_ROW);
    let landing: LandingSeen = row.read().unwrap();
    assert_eq!(postcard::to_allocvec(&landing).unwrap(), row.body);
    assert!(postcard::from_bytes::<HandInSeen>(&row.body).is_err());
    assert_eq!(landing.head, last.head);
    assert_eq!(landing.attempt, Some(last.attempt));
    assert_eq!(row.stamp, get(READING_ROW).stamp);
    assert!(
        get(READING_ROW)
            .read::<ReadingRow>()
            .unwrap()
            .reading
            .is_none()
    );
    // Pre-receipt 16-field positional LandingBefore still converts cleanly to LandingSeen.
    let before = LandingBefore {
        work: landing.work.clone(),
        repo: landing.repo.clone(),
        branch: landing.branch.clone(),
        head: landing.head.clone(),
        handed_in_by: landing.handed_in_by,
        state: landing.state,
        reads: landing.reads.clone(),
        target: None,
        remote: None,
        landed_by: None,
        machine: None,
        commit: None,
        scan: None,
        hits: Vec::new(),
        files: Vec::new(),
        why: None,
    };
    let old_bytes = postcard::to_allocvec(&before).unwrap();
    assert!(postcard::from_bytes::<LandingSeen>(&old_bytes).is_err());
    let decoded_old = LandingSeen::from(postcard::from_bytes::<LandingBefore>(&old_bytes).unwrap());
    assert_eq!(
        (
            decoded_old.receipt,
            decoded_old.after,
            decoded_old.grade,
            decoded_old.attempt
        ),
        (None, None, None, None)
    );

    lane.vault.reopen();
    let mut expected = landing;
    expected.machine = Some(row.stamp.machine);
    let read: LandingSeen =
        lane.vault
            .done_by(Some(lane.holder.key), verbs::LANDING, &last.work, place);
    assert_eq!(read, expected);
}

fn settle_and_close(lane: &mut Lane, place: Place, task: Id, history: Vec<HandInProof>) {
    let before = lane.cut(place, None).cut;
    let restore = RestoreLandingArgs {
        work: task.to_hex(),
        branch: "change".into(),
        commit: "merged".into(),
    };
    let landed: LandingSeen = lane.vault.owner(verbs::RESTORE_LANDING, &restore, place);
    assert_eq!(landed.state, LandState::Landed);
    lane.vault.reopen();
    let after = lane.cut(place, Some(task));
    assert_ne!(after.cut.stamp, before.stamp);
    assert_eq!(after.cut.revision, before.revision + 1);
    assert_eq!(after.history, Some(history));
    assert_eq!(after.current, None);

    let finish = FinishArgs {
        task,
        attempt: None,
        result: "done".into(),
        behind: None,
        judged: None,
    };
    let ended: Moved = lane
        .vault
        .done_by(Some(lane.holder.key), tasks::FINISH, &finish, place);
    assert_eq!(ended.state, TaskState::Done);
    let args = hand_in(task.to_hex(), "late");
    let denied = lane
        .vault
        .call_as(&lane.holder.key, verbs::HAND_IN, &args, place);
    assert_eq!(refused(denied).word, words::NOT_THE_HOLDER);
    assert_eq!(lane.cut(place, Some(task)), after);

    // Owner's own hand-in on a closed task is never refused, fabricates no proof, and leaves
    // history intact with current == None.
    let owner_args = hand_in(task.to_hex(), "owner-after-close");
    let owner_ans = lane.vault.owner_answer(verbs::HAND_IN, &owner_args, place);
    let (owner_bytes, owner_receipt) = done(owner_ans, &verbs::HAND_IN);
    assert!(owner_receipt.changed.iter().all(|k| k.table != HAND_IN_ROW));
    let owner_reply: HandInReply = decode(&owner_bytes);
    assert!(owner_reply.proof.is_none());
    let after_owner = lane.cut(place, Some(task));
    assert_eq!(after_owner.history, after.history);
    assert_eq!(after_owner.current, None);
    assert_ne!(after_owner.cut.stamp, after.cut.stamp);
}

#[test]
fn hand_in_basis() {
    let id = |label| Id::of(Purpose::new("program.test"), &[label]);
    let place = Place::whole_world(id(b"world"));
    let inner = Place {
        facet: Axis::One(id(b"facet")),
        ..place
    };
    let mut lane = Lane::open(place);
    let empty = lane.cut(place, None).cut;
    assert_eq!((empty.revision, empty.through), (0, 0));
    assert_ne!(empty.stamp, lane.cut(inner, None).cut.stamp);

    let (task, attempt) = lane.take(place);
    check_grants(&mut lane, place, task);
    plain_work(&mut lane, place, "plain".into(), empty);
    plain_work(&mut lane, place, id(b"not a task").to_hex(), empty);
    assert_eq!(empty, lane.standing(place, task, &[]).cut);

    // Signed holder hand-in and A -> B -> A replacement on the same open try.
    let mut history = Vec::new();
    let mut stamps = vec![empty.stamp];
    let mut prior = empty;
    for head in ["A", "B", "A"] {
        let proof = lane.accept(place, task, attempt, head);
        assert!(history.iter().all(|old: &HandInProof| old.id != proof.id));
        history.push(proof);
        let cut = lane.standing(place, task, &history).cut;
        assert_eq!(cut.revision, prior.revision + 1);
        assert!(!stamps.contains(&cut.stamp));
        stamps.push(cut.stamp);
        prior = cut;
    }

    hidden_task(&mut lane, place, task.to_hex(), empty);
    check_stored_and_legacy(&mut lane, place, &history);
    lane.vault.tick_after(100);
    assert_eq!(lane.standing(place, task, &history).cut, prior);

    // Distinct exact places: a write at `inner` must not leak into `place`'s cut or history.
    let (other, other_try) = lane.take(inner);
    for (at, task_id) in [(place, other), (inner, task)] {
        let args = hand_in(task_id.to_hex(), "wrong place");
        let denied = lane
            .vault
            .call_as(&lane.holder.key, verbs::HAND_IN, &args, at);
        assert_eq!(refused(denied).word, words::CLAIM_UNREAD);
    }
    let there = lane.accept(inner, other, other_try, "elsewhere");
    lane.standing(inner, other, &[there]);
    for (at, named) in [(place, other), (inner, task)] {
        let seen = lane.cut(at, Some(named));
        assert_eq!((seen.history, seen.current), (Some(Vec::new()), None));
    }
    // Non-canonical spelling does not leak a task's history or standing proof.
    let non_canon = lane.cut_work(place, Some(format!(" {}", task.to_hex())));
    assert_eq!(
        (non_canon.cut, non_canon.history, non_canon.current),
        (prior, Some(Vec::new()), None)
    );
    assert_eq!(lane.standing(place, task, &history).cut, prior);

    // Second visible task at `place`: restore_landing without any acceptance row still enters
    // cut.stamp, then holder hands in, gives back, peer takes (second try), and peer hands in.
    let (peer, peer_try) = lane.take(place);
    let restore = RestoreLandingArgs {
        work: peer.to_hex(),
        branch: "old".into(),
        commit: "before".into(),
    };
    let _: LandingSeen = lane.vault.owner(verbs::RESTORE_LANDING, &restore, place);
    let after_peer_restore = lane.cut(place, Some(peer));
    assert_ne!(after_peer_restore.cut.stamp, prior.stamp);
    assert_eq!(
        (after_peer_restore.history, after_peer_restore.current),
        (Some(Vec::new()), None)
    );
    assert_eq!(lane.cut(place, None).cut, after_peer_restore.cut);

    let first_peer = lane.accept(place, peer, peer_try, "peer-1");
    let give_back = NoteArgs {
        task: peer,
        attempt: Some(peer_try),
        text: "handover".into(),
    };
    let given: Moved =
        lane.vault
            .done_by(Some(lane.holder.key), tasks::GIVE_BACK, &give_back, place);
    assert_eq!(given.state, TaskState::Open);
    let peer_builder = lane.peer_builder;
    let second_try = lane.take_by(&peer_builder, place, peer);
    assert_ne!(second_try, peer_try);
    let second_peer = lane.accept_by(&peer_builder, place, peer, second_try, "peer-2");
    assert_ne!(first_peer.holder, second_peer.holder);
    assert_ne!(first_peer.attempt, second_peer.attempt);
    let updated = lane.standing(place, peer, &[first_peer, second_peer]).cut;
    assert_eq!(lane.standing(place, task, &history).cut, updated);

    settle_and_close(&mut lane, place, task, history);
}
