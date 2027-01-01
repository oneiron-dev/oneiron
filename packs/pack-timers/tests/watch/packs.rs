use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{powers, roles::MEMBER};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::rows::memory::{
    Filter, KIND_ARCHIVE_MARK, KIND_LINEAGE, NewRecord, RecordBody, Source, TABLE_RECORD,
    WriteContext, Writer, WriterClass,
};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, ArmersProgramCall, ArmersProgramLanguage, BodyForm, CompiledBody,
    CoreCalls, Declaration, EffectDecl, GrantAsked, HookOutcome, HookPoint, InnerCall, Pin,
    RolePreset, Undo, VerbDecl, Version,
};
use proofs_host::{decode, models::encode};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

pub const PUT: Name = Name::new("memo.note.put");
pub const LIST: Name = Name::new("memo.note.list");
pub const NOTE_ROWS: Name = Name::new("memo.note_rows");
const NOTE: Name = Name::new("memo.note");

pub const ARM: Name = Name::new("probe.arm");
pub const PROGRAM: Name = Name::new("probe.arm_program");
pub const READ: Name = Name::new("probe.own_read");
const FIRE: Name = Name::new("probe.fire");
const ITEM: Name = Name::new("probe.item");
const EFFECT: Name = Name::new("probe.rows");

#[derive(Clone, Copy)]
pub enum Job {
    Plain,
    Armer,
}

pub struct Pack(pub Declaration, pub Arc<AtomicUsize>);

fn write(name: Name, form: Name, effect: Name) -> VerbDecl {
    VerbDecl::write(
        name,
        form.clone(),
        form,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effect],
    )
}

// proofs_test_client uses the notes namespace already requested by dispatch.
pub fn memo() -> Pack {
    let mut d = Declaration::new(Name::new("memo"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let mut note = KindDecl::new(NOTE, TABLE_RECORD, Shape::Record);
    note.indexed.words = true;
    note.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    d.kinds = vec![note];
    d.effects = vec![EffectDecl {
        name: NOTE_ROWS,
        guarded: false,
    }];
    let form = Name::new("memo.form");
    d.verbs = vec![
        write(PUT, form.clone(), NOTE_ROWS),
        VerbDecl::read(LIST, form.clone(), form),
    ];
    d.words.role_presets = vec![RolePreset {
        role: MEMBER,
        powers: vec![PUT, LIST],
    }];
    Pack(d, Arc::default())
}

pub fn probe(job: Job) -> Pack {
    let mut d = Declaration::new(Name::new("probe"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(ITEM, ITEM, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: EFFECT,
        guarded: false,
    }];
    let form = Name::new("probe.form");
    d.verbs = vec![
        write(ARM, form.clone(), EFFECT),
        write(PROGRAM, form.clone(), EFFECT),
        write(FIRE, form.clone(), EFFECT),
        VerbDecl::read(READ, form.clone(), form),
    ];
    let fire = JobDecl::new(FIRE, When::PerArming)
        .at_its_subject()
        .under_power(FIRE)
        .may_be_taken_again();
    d.jobs = vec![match job {
        Job::Plain => fire,
        Job::Armer => fire.runs_armers_program(),
    }];
    d.grant_asked = GrantAsked {
        powers: [FIRE, READ, powers::READ].into_iter().collect(),
    };
    Pack(d, Arc::default())
}

impl CompiledBody for Pack {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *verb == FIRE {
            let denied = |answer: InnerCall| match answer {
                InnerCall::Refused(r) => r.word,
                _ => panic!("plain job acquired another caller's power"),
            };
            let run = core.run_armers_program(&ArmersProgramCall {
                input: b"{}".to_vec(),
                imports: vec![LIST],
                language: ArmersProgramLanguage::Python,
            });
            let unit = ActInput::default().encode();
            assert_eq!(denied(run), core_pack_api::words::NOT_ARMERS_PROGRAM_JOB);
            assert_eq!(
                denied(core.call_as_caller(&LIST, &unit)),
                core_pack_api::words::NOT_CALLER_PROGRAM_VERB
            );
            assert_eq!(
                denied(core.call_verb(&LIST, &unit)),
                Name::new("grant.missing_power")
            );
            assert!(matches!(core.call_verb(&READ, &unit), InnerCall::Done(_)));
            self.1.fetch_add(1, Ordering::SeqCst);
            return Ok(Answer::default());
        }
        if *verb == READ {
            return Ok(Answer::default());
        }
        let declared = self.0.verbs.iter().find(|v| &v.name == verb).unwrap();
        let args = core_pack_api::read_input(declared, &cx.place, input)?.args;
        if *verb == PUT {
            let record = NewRecord {
                place: cx.place,
                text: decode(&args),
                fields: Default::default(),
                source: Source::Generated,
                level: level::PRIVATE,
                written_from: vec![],
                origin: cx.act.to_stored().to_vec(),
                occurred: None,
            };
            let writer = WriteContext {
                writer: Writer {
                    id: cx.actor.id,
                    class: WriterClass::Agent,
                },
                at: cx.at,
            };
            let (id, batch) = core
                .memory()
                .put_record(view, &self.0.kinds[0], &writer, record)?;
            return Ok(Answer {
                output: encode(&id.0),
                batch,
                ..Answer::default()
            });
        }
        if *verb == LIST {
            let filter = Filter {
                kinds: vec![NOTE],
                inside: Some(cx.place),
                written: core_pack_api::rows::scope::Window::ALWAYS,
            };
            let texts: Vec<_> = core
                .memory()
                .read_rows(view, &TABLE_RECORD, &filter, 0)
                .into_iter()
                .map(|row| row.row.read::<RecordBody>().unwrap().text)
                .collect();
            return Ok(Answer {
                output: encode(&texts),
                ..Answer::default()
            });
        }
        let key = RowKey::new(ITEM, cx.act.to_stored().to_vec());
        let draft = Draft::in_form(key.clone(), ITEM, cx.place, &true).unwrap();
        let answer = Answer {
            batch: Batch::new().put(draft),
            ..Answer::default()
        };
        if *verb == PROGRAM {
            let (due, program) = decode(&args);
            Ok(answer.arming_program(FIRE, key, due, program))
        } else {
            assert_eq!(*verb, ARM);
            Ok(answer.arming(FIRE, key, decode(&args)))
        }
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![])
    }
}
