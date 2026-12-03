//! A JOB ARMED AGAIN BY ITS OWN FIRING FOR THE MOMENT IT WAS DUE AT (need CHID-N3), from a pack's seat. The pack
//! `echoes` keeps a note with its due time and arms the job `echoes.fire` for it. The first firing of the job writes
//! one line and arms the same job for the same note again, for the very moment it was due at. The rule: a job armed
//! again at or before now by its own firing fires at the next tick, once, and is never lost, not across a close and
//! a reopen either.

use super::home;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use proofs_host::{Build, Vault, done};

const PACK: Name = Name::new("echoes");
const KIND_NOTE: Name = Name::new("echoes.note");
const KIND_LINE: Name = Name::new("echoes.line");
const KEEP: Name = Name::new("echoes.keep");
const FIRE: Name = Name::new("echoes.fire");
const LINES: Name = Name::new("echoes.lines");
const EFFECT_ROWS: Name = Name::new("echoes.rows");
const FORM: Name = Name::new("echoes.form");
const UNREADABLE: Name = Name::new("echoes.unreadable");

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = [KIND_NOTE, KIND_LINE].map(|kind| KindDecl::new(kind.clone(), kind, Shape::Table)).to_vec();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.jobs = vec![JobDecl::new(FIRE, When::PerArming).at_its_subject().under_power(powers::WORK)];
    d.verbs = vec![
        VerbDecl::write(KEEP, FORM, FORM, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: KEEP }, &[EFFECT_ROWS]),
        VerbDecl::write(FIRE, FORM, FORM, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: KEEP }, &[EFFECT_ROWS]),
        VerbDecl::read(LINES, FORM, FORM),
    ];
    d.grant_asked.powers = [powers::WORK].into_iter().collect();
    d.words.error_words = vec![UNREADABLE];
    d
}

struct Echoes(Declaration);

impl CompiledBody for Echoes {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let said = |output: &u64, batch: Batch| Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() };
        let lines = view.scan(&KIND_LINE, b"").len() as u64;
        let unreadable = || Refusal::new(UNREADABLE, "a note's name and its due time");
        if name == &FIRE {
            // The firing writes one line; the first one arms the job again for the note, at the moment it was due at.
            let note = core_pack_api::armed_about(input)?;
            let (_, due_at): (String, u64) = view.get(&note).and_then(|row| row.read()).ok_or_else(unreadable)?;
            let line = RowKey::new(KIND_LINE, format!("{lines:04}").into_bytes());
            let answer = said(&lines, Batch::new().put(Draft::of(line, KIND_LINE, cx.place, &cx.at.0)));
            return Ok(if lines == 0 { answer.arming(FIRE, note, Moment(due_at)) } else { answer });
        }
        if name == &LINES {
            return Ok(said(&lines, Batch::new()));
        }
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| unreadable())?;
        let (note, due_at): (String, u64) = postcard::from_bytes(&frame.args).map_err(|_| unreadable())?;
        let key = RowKey::new(KIND_NOTE, note.clone().into_bytes());
        Ok(said(&due_at, Batch::new().put(Draft::of(key.clone(), KIND_NOTE, cx.place, &(note, due_at)))).arming(FIRE, key, Moment(due_at)))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), Echoes(declaration())));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    vault
}

fn lines(vault: &mut Vault) -> u64 {
    vault.owner(LINES, &(), home())
}

/// The door of need CHID-N3, by install, call and tick alone, with and without a close and a reopen right after the
/// first firing: the job fires once at its time, and once more at the next tick for the arming its firing made for
/// that same moment; then never again. Before the mend the second firing never came.
#[test]
fn a_job_armed_again_by_its_own_firing_for_the_moment_it_was_due_at_fires_once_more_at_the_next_tick() {
    for reopened in [false, true] {
        let mut vault = installed();
        let due_at = vault.now() + 500;
        done(vault.owner_answer(KEEP, &("tea".to_string(), due_at), home()), &KEEP);
        vault.tick_after(1_000);
        assert_eq!(lines(&mut vault), 1, "the first firing, at its time; reopened: {reopened}");
        if reopened {
            vault.reopen();
        }
        vault.ticks(1);
        assert_eq!(lines(&mut vault), 2, "armed again by its own firing for its due moment: fired at the next tick; reopened: {reopened}");
        vault.tick_after(3_600_000);
        vault.ticks(4);
        assert_eq!(lines(&mut vault), 2, "once, and no more; reopened: {reopened}");
    }
}
