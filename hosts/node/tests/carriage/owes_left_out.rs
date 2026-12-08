//! What a hand-over of changes only left out is owed to the other machine and goes again with no restart (row
//! m3-replica-owes-what-a-hand-over-left-out; its check is tools/m3/replica_owes_left_out.sh, which runs this test and
//! reads its lines). Each case on its own throwaway vault of two hosts on two temporary folders of one machine,
//! joined by the path in memory and moved by their own loops; no host is closed until the case is over, and then only
//! to read both Stores:
//!   left out   a row whose large bytes cannot be read on the first machine at its commit is left out of that
//!              hand-over; the bytes are back, and the following commits hand it again;
//!   travels    a kind whose rows stayed on the first machine starts to travel (the Owner's accepted upgrade of its
//!              pack): its old rows go to the second machine with the following commits;
//!   refused    units the second machine refuses beside units it takes (spoiled on the way): its word names them,
//!              and the first machine hands them again at the following commits;
//!   steady     after each case a commit passes over only the rows it changed, as before it.

use super::sends_changes::{b_equals_the_full_pass, passes_to, said, times};
use super::{Two, home, turns, write_record};
use core_base::register::{Name, Refusal};
use core_gate::receive::Pass;
use core_gate::types::{CallAnswer, CallId};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::store::{Batch, BlobHash, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use core_replica::Unit;
use host_node::Opening;
use std::sync::Arc;

const PACK: Name = Name::new("hostowes");
const FILE: Name = Name::new("hostowes.file");
const LOCAL: Name = Name::new("hostowes.local");
const KEEP: Name = Name::new("hostowes.keep");
const NOTE: Name = Name::new("hostowes.note");
const FORM: Name = Name::new("hostowes.form");

/// A pack of two verbs: one stages the bytes it is handed and keeps a row that uses them, one keeps a note of a kind
/// that stays on one machine at version 1 and travels at version 2.
fn declaration(version: u32) -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(version, 0, 0));
    d.body = BodyForm::Compiled;
    let local = KindDecl::new(LOCAL, LOCAL, Shape::Table);
    let local = if version == 1 { local.stays_on_one_machine("kept on this machine until the pack's upgrade") } else { local };
    d.kinds = vec![KindDecl::new(FILE, FILE, Shape::Table), local];
    d.grant_asked.powers.insert(core_pack_api::decls::grant::powers::WORK);
    d.grant_asked.powers.insert(KEEP);
    d.grant_asked.powers.insert(NOTE);
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }, EffectDecl { name: NOTE, guarded: false }];
    d.verbs = vec![
        VerbDecl::write(KEEP, FORM, FORM, REVERSIBLE_WORK, Undo::ByVerb { verb: KEEP }, &[KEEP]),
        VerbDecl::write(NOTE, FORM, FORM, REVERSIBLE_WORK, Undo::ByVerb { verb: NOTE }, &[NOTE]),
    ];
    d
}

struct Keeper;

impl CompiledBody for Keeper {
    fn pin(&self) -> Pin {
        declaration(1).pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| Refusal::new(Name::new("hostowes.bad_input"), "no frame"))?;
        if *name == NOTE {
            let key = RowKey::new(LOCAL, frame.args.clone());
            return Ok(Answer { batch: Batch::new().put(Draft::of(key, LOCAL, cx.place, &frame.args)), ..Answer::default() });
        }
        let hash = core.stage_blob(&frame.args)?;
        let key = RowKey::new(FILE, frame.args[..24].to_vec());
        let row = Draft::of(key.clone(), FILE, cx.place, &(hash, frame.args.len() as u64));
        Ok(Answer { batch: Batch::new().put(row).use_blob(key, hash), ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// Two machines with the pack installed and a full copy for the second, at rest. `linked`: the program links the
/// pack's declaration (its kinds are the linked ones); else the declaration in force is the catalogue's, which the
/// Owner's accepted upgrade moves with no restart.
fn two_with_the_pack(linked: bool) -> Two {
    let compiled = if linked { vec![declaration(1)] } else { Vec::new() };
    let with_pack = move |opening: Opening| Opening { compiled: compiled.clone(), bodies: vec![Arc::new(Keeper)], ..opening };
    let mut two = Two::paired(with_pack);
    two.rounds(4);
    let installed = two.owners.call_with_this_machines_key(CallId::of(&[b"install"]), Name::new("pack.install"), proofs_host::frame(declaration(1).encode()), core_vault::log::log_place());
    assert!(matches!(installed, Some(CallAnswer::Done { .. })), "the Owner's install is done: {installed:?}");
    two.a.later(100);
    turns(&mut two.owners, 2);
    two.give_b_a_full_copy();
    settle(&mut two, 5);
    two
}

fn call(two: &mut Two, verb: Name, args: Vec<u8>) {
    two.a.later(10);
    let id = CallId::of(&[verb.as_str().as_bytes(), &args[..]]);
    let answer = two.owners.call_with_this_machines_key(id, verb.clone(), ActInput { args, ..ActInput::default() }.encode(), home()).expect("the Owner's machine");
    assert!(matches!(answer, CallAnswer::Done { .. }), "the Owner's {verb} is done: {answer:?}");
}

/// What `settle` saw: the first machine's hand-overs to the second, and the second machine's runs with a refusal
/// (refused, taken).
#[derive(Default)]
struct Seen {
    passes: Vec<Pass>,
    refused: Vec<(usize, usize)>,
}

/// Rounds of both loops, the first machine first, with time going on between them.
fn settle(two: &mut Two, rounds: usize) -> Seen {
    let b = two.b_id();
    let mut seen = Seen::default();
    for _ in 0..rounds {
        two.a.later(10);
        seen.passes.extend(passes_to(&turns(&mut two.owners, 1), b));
        for turn in turns(&mut two.joining, 1) {
            for (_, report) in turn.received.iter().filter(|(_, r)| !r.refused.is_empty()) {
                seen.refused.push((report.refused.len(), report.taken + report.known));
            }
        }
    }
    seen
}

/// Commits on the first machine, each followed by rounds of both loops, until a hand-over of changes only follows
/// one that owes nothing more: the hand-overs on the way.
fn commits_until_steady(two: &mut Two, case: &str) -> (Vec<Pass>, usize) {
    let mut passes = Vec::new();
    for i in 0..4 {
        write_record(&mut two.owners, &format!("{case}: a commit after it {i}"));
        passes.extend(settle(two, 4).passes);
    }
    (passes, steady(two, case))
}

/// One steady commit: a record written, the hand-over after it. Gives the rows it passed over.
fn steady(two: &mut Two, case: &str) -> usize {
    two.a.later(10);
    write_record(&mut two.owners, &format!("{case}: a steady commit at {}", two.a.now()));
    let passes = passes_to(&turns(&mut two.owners, 1), two.b_id());
    settle(two, 3);
    assert_eq!(passes.len(), 1, "{case}: the turn after a steady commit hands the second machine its units once: {passes:?}");
    assert!(matches!(passes[0], Pass::Changes { .. }), "{case}: a steady commit hands over only what changed: {:?}", passes[0]);
    passes[0].looked()
}

/// The units of the first machine's whole pass to the second that hold `table`'s rows.
fn rows_of(two: &Two, table: &Name) -> usize {
    two.owners.gate().units_for(two.b_id(), times(two)).iter().filter_map(|bytes| core_replica::decode(bytes).ok()).filter(|u| matches!(u, Unit::Row(c) if c.key.table == *table)).count()
}

fn whole_because(passes: &[Pass], because: &str) -> bool {
    passes.iter().any(|p| matches!(p, Pass::Full { why, .. } if why.contains(because)))
}

#[test]
fn what_a_hand_over_of_changes_left_out_goes_again_with_no_restart() {
    let mut lines = Vec::new();

    // Left out: the large bytes of a row cannot be read on the first machine at its commit.
    let mut two = two_with_the_pack(true);
    let before = steady(&mut two, "left out");
    let scan: Vec<u8> = b"a scan whose bytes are away at its commit ".iter().copied().cycle().take(3_000).collect();
    call(&mut two, KEEP, scan.clone());
    let blob = two.a.data().join("blobs").join(BlobHash::of(&scan).to_hex());
    let away = blob.with_extension("away");
    std::fs::rename(&blob, &away).expect("the bytes are moved away");
    let left = settle(&mut two, 4).passes;
    assert!(left.iter().all(|p| matches!(p, Pass::Changes { .. })), "the commit is handed over as changes: {left:?}");
    std::fs::rename(&away, &blob).expect("the bytes are back");
    let (again, after) = commits_until_steady(&mut two, "left out");
    assert!(whole_because(&again, "left rows out"), "the row left out is owed and handed again: {again:?}");
    assert_eq!(rows_of(&two, &FILE), 1);
    let units = b_equals_the_full_pass(two);
    println!("left out: the commit's hand-over left the row out ({}); the following commits: {}", said(&left), said(&again));
    println!("left out: the second machine holds all {units} units of the whole pass, the row left out among them; a steady commit passes over {before} rows before, {after} after");
    lines.push((before, after));

    // Travels: a kind whose rows stayed here starts to travel with the Owner's accepted upgrade of its pack.
    let mut two = two_with_the_pack(false);
    call(&mut two, NOTE, b"a note kept on the first machine before the upgrade".to_vec());
    settle(&mut two, 4);
    assert_eq!(rows_of(&two, &LOCAL), 0, "the note's kind stays on the first machine");
    let before = steady(&mut two, "travels");
    two.a.later(10);
    let accepted = two.owners.call_with_this_machines_key(CallId::of(&[b"accept"]), Name::new("pack.accept_upgrade"), proofs_host::frame(declaration(2).encode()), core_vault::log::log_place());
    assert!(matches!(accepted, Some(CallAnswer::Done { .. })), "the Owner accepts the upgrade: {accepted:?}");
    let (again, after) = commits_until_steady(&mut two, "travels");
    assert_eq!(rows_of(&two, &LOCAL), 1, "the note's kind travels now (the tick after the acceptance builds the tables again)");
    assert!(whole_because(&again, "kind started to travel"), "the kind that started to travel is a whole pass: {again:?}");
    let units = b_equals_the_full_pass(two);
    println!("travels: after the accepted upgrade: {}", said(&again));
    println!("travels: the second machine holds all {units} units of the whole pass, the old note among them; a steady commit passes over {before} rows before, {after} after");
    lines.push((before, after));

    // Refused: units spoiled on the way are refused beside the units taken.
    let mut two = two_with_the_pack(true);
    let before = steady(&mut two, "refused");
    let marker = b"a record spoiled on the way".to_vec();
    two.line.wire().spoil = Some(marker.clone());
    two.a.later(10);
    write_record(&mut two.owners, "a record spoiled on the way");
    let spoiled = settle(&mut two, 3);
    let spoiled_units = two.line.wire().spoiled;
    assert!(spoiled_units > 0, "units were spoiled on the way");
    assert!(spoiled.refused.iter().any(|(refused, took)| *refused > 0 && *took > 0), "the second machine refused units beside units it took: {:?}", spoiled.refused);
    let (again, after) = commits_until_steady(&mut two, "refused");
    assert!(whole_because(&again, "refused units"), "the refused units are owed and handed again: {again:?}");
    let units = b_equals_the_full_pass(two);
    println!("refused: {spoiled_units} units spoiled on the way, refused beside the units taken {:?}; the following commits: {}", spoiled.refused, said(&again));
    println!("refused: the second machine holds all {units} units of the whole pass, the spoiled record among them; a steady commit passes over {before} rows before, {after} after");
    lines.push((before, after));

    for (before, after) in &lines {
        assert!(*after <= *before + 8, "a steady commit passes over the rows it changed, as before the case: {lines:?}");
    }
    println!("steady: rows passed over by a steady commit, before and after each case: {lines:?}");
}
