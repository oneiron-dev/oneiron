//! A job ARMED AGAIN FOR A ROW WHOSE EARLIER FIRING WAITS FOR A PERSON (need TAG-N7), from a pack's seat. The pack
//! `reminders` keeps notes: `reminders.keep` puts a note and arms the job `reminders.send` for it, due at the
//! time asked. The job's entry is a send (one-way), so each firing waits for the Owner's yes. Keeping the note
//! again while its firing waits arms the job again: the held firing goes on at the yes as the firing it was, and
//! the later arming stands for the next time. One firing per row and due time.
//!
//! REFUSED WORK OF A PACK'S OWN, ASKED AGAIN (audit M33). The same pack declares the kind of work
//! `reminders.deliver`, not taken again without a person; `reminders.post` enqueues one piece of it. Its entry
//! refuses bytes that say "busy". The core makes no next try of it, nothing of it stays queued, and the same kind
//! and key posted again is the ask for its next try, handed the new bytes, on the machine that ran it and not before
//! the moment the refused try named. On two machines (audit M23 with it): the refused work leaves the index of both,
//! and the other machine's older copy of the work's row does not undo the ask. A try that
//! LANDED and asked for a next one is the other side: that work keeps its row and is never asked again.
//! Where the key's work stands failed and is not asked again (not safe to repeat; or posted on a machine that did
//! not run it), the post is NOT refused: it lands, and its enqueue makes nothing.

use super::home;
use core_grant::Reach;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::{JobDecl, RETRY_FIRST_MS, When};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, NextMove, Pin, Undo, VerbDecl, Version, WorkDecl, WorkTry};
use proofs_host::{Build, Vault, done};

const PACK: Name = Name::new("reminders");
const KIND_NOTE: Name = Name::new("reminders.note");
const KIND_SENT: Name = Name::new("reminders.sent");
const KEEP: Name = Name::new("reminders.keep");
const SEND: Name = Name::new("reminders.send");
const SENT: Name = Name::new("reminders.sent_so_far");
const EFFECT_ROWS: Name = Name::new("reminders.rows");
const FORM: Name = Name::new("reminders.form");
const UNREADABLE: Name = Name::new("reminders.unreadable");
const KIND_DELIVERED: Name = Name::new("reminders.delivered");
const POST: Name = Name::new("reminders.post");
const DELIVER: Name = Name::new("reminders.deliver");
const DELIVERED: Name = Name::new("reminders.delivered_so_far");
const BUSY: Name = Name::new("reminders.busy");

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = [KIND_NOTE, KIND_SENT, KIND_DELIVERED].map(|kind| KindDecl::new(kind.clone(), kind, Shape::Table)).to_vec();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    // The job fires at the place of the note it was armed for; its entry is a send, which asks every time.
    d.jobs = vec![JobDecl::new(SEND, When::PerArming).at_its_subject().under_power(powers::WORK)];
    d.verbs = vec![
        VerbDecl::write(KEEP, FORM, FORM, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: KEEP }, &[EFFECT_ROWS]),
        VerbDecl::write(SEND, FORM, FORM, classes::OUTBOUND_SEND, Undo::OneWay, &[EFFECT_ROWS]),
        VerbDecl::read(SENT, FORM, FORM),
        VerbDecl::write(POST, FORM, FORM, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: POST }, &[EFFECT_ROWS]),
        VerbDecl::read(DELIVERED, FORM, FORM),
    ];
    d.grant_asked.powers = [powers::WORK].into_iter().collect();
    // The kind of work, and its entry: the verb of the kind's name, which only the core calls, under a power the
    // pack asks for itself. `WorkDecl::new`: not taken again, and no refusal of its entry is tried again.
    let deliver = VerbDecl::write(DELIVER, FORM, FORM, classes::STANDING_GRANT_WORK, Undo::Unstated, &[EFFECT_ROWS]);
    d.grant_asked.powers.insert(deliver.power.clone());
    d.verbs.push(VerbDecl { callers: Callers::CoreOnly, ..deliver });
    d.work = vec![WorkDecl::new(DELIVER)];
    d.words.error_words = vec![UNREADABLE, BUSY];
    d
}

struct Reminders(Declaration);

impl CompiledBody for Reminders {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let said = |output: &u64, batch: Batch| Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() };
        let sent = view.scan(&KIND_SENT, b"").len() as u64;
        if name == &SEND {
            // The firing: one line for the note it was armed for, with the moment it went.
            let note = core_pack_api::armed_about(input)?;
            let line = RowKey::new(KIND_SENT, format!("{sent:04}").into_bytes());
            return Ok(said(&sent, Batch::new().put(Draft::of(line, KIND_SENT, cx.place, &(note.key, cx.at.0)))));
        }
        if name == &SENT {
            return Ok(said(&sent, Batch::new()));
        }
        if name == &DELIVER {
            // One try of the work: it refuses bytes that say "busy", and writes one line for a try that lands.
            let handed = WorkTry::read(input)?;
            if handed.bytes == b"busy" {
                return Err(Refusal::new(BUSY, "the far side is busy"));
            }
            let line = format!("{} try {} {}", String::from_utf8_lossy(&handed.key), handed.number, String::from_utf8_lossy(&handed.bytes));
            let landed = said(&sent, Batch::new().put(Draft::of(RowKey::new(KIND_DELIVERED, handed.key), KIND_DELIVERED, cx.place, &line)));
            // Bytes that say "more": the try lands its line and asks for a next one, with what it leaves for it.
            let next = if handed.bytes == b"more" { NextMove::TryAgainAfter { after_ms: 10, left: b"page 2".to_vec() } } else { NextMove::Done };
            return Ok(Answer { next, ..landed });
        }
        if name == &DELIVERED {
            let lines: Vec<String> = view.scan(&KIND_DELIVERED, b"").into_iter().filter_map(|(_, row)| row.read::<String>()).collect();
            return Ok(Answer { output: postcard::to_allocvec(&lines).expect("plain data"), ..Answer::default() });
        }
        let unreadable = || Refusal::new(UNREADABLE, "a note's name and its due time");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| unreadable())?;
        if name == &POST {
            let (key, bytes): (String, String) = postcard::from_bytes(&frame.args).map_err(|_| unreadable())?;
            // The body says in its own answer why its enqueue will make nothing, where the core tells it so.
            let told = core.work_not_asked_again(&DELIVER, key.as_bytes()).map(|word| word.to_string());
            let answer = Answer { output: postcard::to_allocvec(&told).expect("plain data"), ..Answer::default() };
            return Ok(answer.enqueuing(DELIVER, key.as_bytes(), bytes.into_bytes()));
        }
        let (note, due_at): (String, u64) = postcard::from_bytes(&frame.args).map_err(|_| unreadable())?;
        let key = RowKey::new(KIND_NOTE, note.clone().into_bytes());
        Ok(said(&due_at, Batch::new().put(Draft::of(key.clone(), KIND_NOTE, cx.place, &note))).arming(SEND, key, Moment(due_at)))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn keep(vault: &mut Vault, note: &str, due_at: u64) {
    done(vault.owner_answer(KEEP, &(note.to_string(), due_at), home()), &KEEP);
}

fn sent(vault: &mut Vault) -> u64 {
    vault.owner(SENT, &(), home())
}

fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), Reminders(declaration())));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    vault
}

fn post(vault: &mut Vault, key: &str, bytes: &str) {
    done(vault.owner_answer(POST, &(key.to_string(), bytes.to_string()), home()), &POST);
}

fn delivered(vault: &mut Vault) -> Vec<String> {
    vault.owner(DELIVERED, &(), home())
}

/// The notes on the act of `receipt`, from its measurement row in the closed store; the vault is opened again.
fn notes_on(vault: &mut Vault, receipt: &core_gate::types::Receipt) -> Vec<String> {
    let rows = vault.rows_of::<core_gate::call::Measurement>(&Name::new("gate.measurement"));
    vault.reopen();
    rows.into_iter().filter(|row| row.call == receipt.call).flat_map(|row| row.hooks).map(|note| note.note).collect()
}

/// The rows of Run's index of queued pack work in the closed store; the vault is opened again.
fn queued_rows(vault: &mut Vault) -> usize {
    let queued = vault.stored_rows().into_iter().filter(|(key, _)| key.table == Name::new("run.pack_work")).count();
    vault.reopen();
    queued
}

/// The door of need TAG-N7, by install, call and tick alone: a note is kept and its job fires and waits for the
/// Owner; the note is kept again, which arms the job again for a later time; the Owner says yes. No tick refuses
/// anything, the held firing lands once at the yes, and the job fires once more for the note at the later time
/// (it waits for its own yes, and lands once). Before the mend every tick after the second keep refused
/// `run.no_such_work` and the job never fired for the note again.
#[test]
fn a_job_armed_again_for_a_row_whose_firing_waits_for_a_person_goes_on_at_the_yes_and_fires_again_at_the_later_time() {
    let mut vault = installed();

    let first = vault.now() + 500;
    keep(&mut vault, "tea", first);
    vault.tick_after(1_000);
    assert_eq!((vault.open_asks().len(), sent(&mut vault)), (1, 0), "the firing waits for the Owner");

    // Kept again while the firing waits: armed again, for a later time. Every tick after it goes clean.
    let later = vault.now() + 600_000;
    keep(&mut vault, "tea", later);
    vault.ticks(4);
    assert_eq!((vault.open_asks().len(), sent(&mut vault)), (1, 0), "still the one held firing");

    // The yes: the held firing goes on as the firing it was, once.
    vault.confirm_the_one_open_ask();
    assert_eq!((vault.open_asks().len(), sent(&mut vault)), (0, 1), "the held firing landed at its yes");
    vault.ticks(4);
    assert_eq!((vault.open_asks().len(), sent(&mut vault)), (0, 1), "nothing fires before the later time");

    // The later arming stands for the next time: the job fires for the note again, waits, and lands once.
    vault.tick_after(600_000);
    vault.ticks(4);
    assert_eq!((vault.open_asks().len(), sent(&mut vault)), (1, 1), "the later arming fired: a new firing waits");
    vault.confirm_the_one_open_ask();
    assert_eq!((vault.open_asks().len(), sent(&mut vault)), (0, 2));
    vault.tick_after(3_600_000);
    vault.ticks(4);
    assert_eq!((vault.open_asks().len(), sent(&mut vault)), (0, 2), "one firing for each due time, and no more");
}

/// The door of need CHID-N3's dedupe, by install, call and tick alone: the note is kept again for the SAME due time
/// while its firing waits for the Owner. That arming is the occurrence in flight: the held firing lands once at the
/// yes, and nothing fires for that due time again. Before the mend the job fired a second time at the next tick.
#[test]
fn a_row_armed_again_by_another_act_for_the_moment_whose_firing_waits_is_that_firing_and_fires_no_second_time() {
    let mut vault = installed();
    let first = vault.now() + 500;
    keep(&mut vault, "tea", first);
    vault.tick_after(1_000);
    assert_eq!((vault.open_asks().len(), sent(&mut vault)), (1, 0), "the firing waits for the Owner");
    keep(&mut vault, "tea", first);
    vault.confirm_the_one_open_ask();
    vault.ticks(4);
    vault.tick_after(3_600_000);
    vault.ticks(4);
    assert_eq!((vault.open_asks().len(), sent(&mut vault)), (0, 1), "one firing for the one due time");
}

/// The door of audit M33, by install, call and tick alone: work of a kind that is not taken again is refused once
/// with a word of its pack. The core makes no next try, and nothing of the work stays in the index of queued work
/// (its key and bytes are not kept for ever). The same kind and key posted again is the ask again: try 2 runs,
/// handed the bytes of that post. Once the work is done the same key enqueues nothing more. Before the mend the
/// queued row stayed, and the second post enqueued nothing: the key was dead for the life of the vault.
#[test]
fn work_refused_with_a_word_its_kind_does_not_list_leaves_nothing_queued_and_the_same_key_posted_again_runs() {
    let mut vault = installed();
    post(&mut vault, "account-7", "busy");
    assert_eq!(queued_rows(&mut vault), 1, "queued by the post");
    let (_, refused) = vault.ticks_and_refusals(6);
    assert_eq!(refused.iter().map(|refusal| refusal.word.clone()).collect::<Vec<_>>(), [BUSY], "the entry ran once and refused; the core tried no more");
    assert_eq!((delivered(&mut vault).len(), queued_rows(&mut vault)), (0, 0), "the refused work left the index");

    post(&mut vault, "account-7", "now");
    assert_eq!(queued_rows(&mut vault), 1, "asked again: queued with the new bytes");
    vault.ticks(6);
    assert_eq!((delivered(&mut vault).len(), queued_rows(&mut vault)), (0, 1), "the ask keeps the wait the refused try named: nothing runs before it");
    vault.tick_after(RETRY_FIRST_MS);
    vault.ticks(6);
    assert_eq!((delivered(&mut vault), queued_rows(&mut vault)), (vec!["account-7 try 2 now".to_string()], 0), "the ask is try 2 of the same work");

    post(&mut vault, "account-7", "later");
    vault.ticks(6);
    assert_eq!((delivered(&mut vault), queued_rows(&mut vault)), (vec!["account-7 try 2 now".to_string()], 0), "done work is one piece of work: nothing more is made");
}

/// The other side of audit M33, by install, call and tick alone: work of a kind that is not taken again whose
/// entry LANDED a line and answered "try again after". The core gives it no next try, and it is not safe to repeat:
/// its queued row stays, with what the try left, and the entry never runs a second time. The same key posted again
/// does not refuse the person's act: the post is done, and its enqueue makes nothing. (Deleting the row on any
/// failure dropped what the try left, and the second post ran the work from nothing as try 2; refusing the post
/// took the verb away from the person for the life of the pack.)
#[test]
fn work_not_taken_again_whose_try_landed_and_asked_for_more_keeps_its_row_and_the_same_key_posted_again_lands_and_enqueues_nothing() {
    let mut vault = installed();
    post(&mut vault, "account-9", "more");
    vault.ticks(6);
    assert_eq!((delivered(&mut vault), queued_rows(&mut vault)), (vec!["account-9 try 1 more".to_string()], 1), "the try landed; its row stays");
    let (_, receipt) = done(vault.owner_answer(POST, &("account-9".to_string(), "again".to_string()), home()), &POST);
    let notes = notes_on(&mut vault, &receipt);
    assert!(notes.len() == 1 && notes[0].contains("run.not_safe_to_repeat"), "the act's note says the enqueue made nothing, and why: {notes:?}");
    vault.tick_after(3_600_000);
    let (_, refusals) = vault.ticks_and_refusals(6);
    assert_eq!((delivered(&mut vault), queued_rows(&mut vault), refusals.len()), (vec!["account-9 try 1 more".to_string()], 1, 0), "no second try; the row is still there");
}

/// RN-13 through the door, on two paired machines: work refused on the machine that ran it, then posted again on
/// the OTHER machine. Only the executor's machine makes tries, so that post asks nothing again; it is not refused
/// either: the act is done there, nothing is queued by it on either machine, and no try follows from it. The same
/// key posted on the machine that ran the work is the ask, and its try runs. (Refused, the verb could not be used
/// on any other machine for as long as the work stood failed.)
#[test]
fn failed_work_posted_again_on_a_machine_that_did_not_run_it_lands_there_and_enqueues_nothing() {
    let mut first = installed();
    let mut second = first.pair_a_second_machine();
    let machine = second.this_machine();
    first.give(machine, None, &[POST, powers::READ], Reach::Vault);
    first.give_a_full_copy(&mut second);
    post(&mut first, "account-7", "busy");
    let (_, refused) = first.ticks_and_refusals(6);
    assert_eq!(refused.iter().map(|refusal| refusal.word.clone()).collect::<Vec<_>>(), [BUSY]);
    first.exchange_with(&mut second);
    second.ticks(6);

    let (_, receipt) = done(second.as_this_machine(POST, &("account-7".to_string(), "elsewhere".to_string()), home()), &POST);
    let notes = notes_on(&mut second, &receipt);
    assert!(notes.len() == 1 && notes[0].contains("run.not_the_executor"), "the act's note says the enqueue made nothing, and why: {notes:?}");
    assert_eq!(queued_rows(&mut second), 0, "the post on the other machine queued nothing");
    first.exchange_with(&mut second);
    first.tick_after(RETRY_FIRST_MS);
    let (_, refusals) = first.ticks_and_refusals(6);
    second.ticks(6);
    assert_eq!((delivered(&mut first).len(), queued_rows(&mut first), refusals.len()), (0, 0, 0), "and no try followed from it");

    let (_, receipt) = done(first.owner_answer(POST, &("account-7".to_string(), "now".to_string()), home()), &POST);
    assert!(notes_on(&mut first, &receipt).is_empty(), "an ask that is taken has no such note");
    first.ticks(6);
    assert_eq!(delivered(&mut first), ["account-7 try 2 now"], "posted where the work ran, it is the ask: try 2");
}

/// Audits M33 and M23 together, on two paired machines, by install, call, tick and exchange alone. The work is
/// queued on both machines when its entry refuses on the first. The refused work then leaves the index of BOTH:
/// its key and bytes stay on neither. Posted again on the first machine, the ask stands through the exchange: the
/// second machine's older copy of the work's row, which says "failed", does not put the failure back beside the
/// try that was asked for, and that try runs. Before the mends the second machine kept the queued row for ever,
/// and after the exchange the first machine's claim of try 2 was refused with `run.has_outcome`.
#[test]
fn refused_work_leaves_both_machines_and_its_ask_again_stands_after_they_exchange() {
    let mut first = installed();
    let mut second = first.pair_a_second_machine();
    first.give_a_full_copy(&mut second);
    post(&mut first, "account-7", "busy");
    first.exchange_with(&mut second);
    assert_eq!((queued_rows(&mut first), queued_rows(&mut second)), (1, 1), "queued, and carried to the second machine");

    let (_, refused) = first.ticks_and_refusals(6);
    assert_eq!(refused.iter().map(|refusal| refusal.word.clone()).collect::<Vec<_>>(), [BUSY]);
    // The second machine's copy of the queued row comes back to the first with the exchange (a delete of it does
    // not travel); each machine's own tick takes it away once it holds the work's row that says "failed".
    first.exchange_with(&mut second);
    second.ticks(6);
    first.ticks(6);
    first.exchange_with(&mut second);
    assert_eq!((queued_rows(&mut first), queued_rows(&mut second)), (0, 0), "the refused work left the index of both machines");

    post(&mut first, "account-7", "now");
    first.exchange_with(&mut second);
    second.ticks(6);
    first.exchange_with(&mut second);
    first.tick_after(RETRY_FIRST_MS);
    first.ticks(6);
    assert_eq!(delivered(&mut first), ["account-7 try 2 now"], "the try that was asked for ran after the exchange");
    first.exchange_with(&mut second);
    second.ticks(6);
    first.ticks(6);
    assert_eq!((queued_rows(&mut first), queued_rows(&mut second)), (0, 0), "done: nothing queued on either machine");
}

/// What a body is told (`CoreCalls::work_not_asked_again`), through the door on two paired machines: a value in the
/// body's own answer, never a refusal of its act. Nothing while the key has no work, while its work is queued, and
/// on the machine that ran refused work (which may ask again); `run.not_the_executor` on the other machine;
/// `run.not_safe_to_repeat` on both for work whose try landed and asked for a next one.
#[test]
fn a_body_is_told_as_a_value_why_its_enqueue_of_failed_work_will_make_nothing() {
    let told = |vault: &mut Vault, key: &str, bytes: &str| -> Option<String> { proofs_host::decode(&done(vault.owner_answer(POST, &(key.to_string(), bytes.to_string()), home()), &POST).0) };
    let mut first = installed();
    let mut second = first.pair_a_second_machine();
    let machine = second.this_machine();
    first.give(machine, None, &[POST, powers::READ], Reach::Vault);
    first.give_a_full_copy(&mut second);
    assert_eq!((told(&mut first, "account-7", "busy"), told(&mut first, "account-7", "busy")), (None, None), "new work, then queued work");
    assert_eq!(told(&mut first, "account-9", "more"), None);
    let (_, refused) = first.ticks_and_refusals(6);
    assert_eq!(refused.iter().map(|refusal| refusal.word.clone()).collect::<Vec<_>>(), [BUSY], "the one entry refused; the other landed and asked for more");
    first.exchange_with(&mut second);
    second.ticks(6);
    assert_eq!(told(&mut second, "account-7", "elsewhere").as_deref(), Some("run.not_the_executor"));
    assert_eq!([told(&mut first, "account-9", "again"), told(&mut second, "account-9", "again")].map(|word| word.unwrap_or_default()), ["run.not_safe_to_repeat"; 2]);
    assert_eq!(told(&mut first, "account-7", "now"), None, "the machine that ran the work may ask again");
}
