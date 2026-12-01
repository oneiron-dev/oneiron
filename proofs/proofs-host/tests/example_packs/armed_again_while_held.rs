//! A job ARMED AGAIN FOR A ROW WHOSE EARLIER FIRING WAITS FOR A PERSON (need TAG-N7), from a pack's seat. The pack
//! `reminders` keeps notes: `reminders.keep` puts a note and arms the job `reminders.send` for it, due at the
//! time asked. The job's entry is a send (one-way), so each firing waits for the Owner's yes. Keeping the note
//! again while its firing waits arms the job again: the held firing goes on at the yes as the firing it was, and
//! the later arming stands for the next time. One firing per row and due time.

use super::home;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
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

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(KIND_NOTE, KIND_NOTE, Shape::Table), KindDecl::new(KIND_SENT, KIND_SENT, Shape::Table)];
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    // The job fires at the place of the note it was armed for; its entry is a send, which asks every time.
    d.jobs = vec![JobDecl::new(SEND, When::PerArming).at_its_subject().under_power(powers::WORK)];
    d.verbs = vec![
        VerbDecl::write(KEEP, FORM, FORM, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: KEEP }, &[EFFECT_ROWS]),
        VerbDecl::write(SEND, FORM, FORM, classes::OUTBOUND_SEND, Undo::OneWay, &[EFFECT_ROWS]),
        VerbDecl::read(SENT, FORM, FORM),
    ];
    d.grant_asked.powers = [powers::WORK].into_iter().collect();
    d.words.error_words = vec![UNREADABLE];
    d
}

struct Reminders(Declaration);

impl CompiledBody for Reminders {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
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
        let unreadable = || Refusal::new(UNREADABLE, "a note's name and its due time");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| unreadable())?;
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

/// The door of need TAG-N7, by install, call and tick alone: a note is kept and its job fires and waits for the
/// Owner; the note is kept again, which arms the job again for a later time; the Owner says yes. No tick refuses
/// anything, the held firing lands once at the yes, and the job fires once more for the note at the later time
/// (it waits for its own yes, and lands once). Before the mend every tick after the second keep refused
/// `run.no_such_work` and the job never fired for the note again.
#[test]
fn a_job_armed_again_for_a_row_whose_firing_waits_for_a_person_goes_on_at_the_yes_and_fires_again_at_the_later_time() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), Reminders(declaration())));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();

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
