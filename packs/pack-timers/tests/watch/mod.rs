mod guest;
mod packs;

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::types::{CallId, CallReq};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{GrantId, Holder, Reach, powers};
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::RowKey;
use core_pack_api::runner::FENCE_IN_PROGRAM;
use forms_skills::{FilePart, SkillState};
pub use guest::Script;
use pack_skills::forms::{SaveArgs, Saved, VersionArgs};
use pack_timers::forms::{
    ArmWatchArgs, TimerList, TimerRef, TimerSeen, TimerSet, WatchLanguage, WatchProgram,
};
use pack_timers::{body, declaration, verbs};
pub use packs::{ARM, Job, LIST, NOTE_ROWS, PROGRAM, PUT, READ};
use proofs_host::{Build, KeyHandle, LetIn, Vault, log_place, openings::plain, refused};
use serde::{Serialize, de::DeserializeOwned};
use std::sync::{Arc, atomic::AtomicUsize};

pub struct Home {
    pub vault: Vault,
    pub desk: Place,
    pub resident: LetIn,
    pub runner: Arc<guest::Runner>,
    pub fired: Arc<AtomicUsize>,
}

pub enum Setup {
    Alarms,
    Watches,
    ExplicitGrants,
    Probe(Job),
}

impl Home {
    pub fn open(setup: Setup) -> Self {
        let member = !matches!(setup, Setup::ExplicitGrants | Setup::Probe(Job::Plain));
        let runner = Arc::new(guest::Runner::default());
        let mut build = Build::default()
            .with_pack(
                pack_agent_dispatch::declaration(),
                pack_agent_dispatch::body(),
            )
            .with_pack(declaration(), body());
        if !matches!(setup, Setup::Alarms) {
            let memo = packs::memo();
            build = build
                .with_pack(pack_code_mode::declaration(), pack_code_mode::body())
                .with_pack(pack_skills::declaration(), pack_skills::body())
                .with_pack(memo.0.clone(), memo)
                .with_in_program_runner(FENCE_IN_PROGRAM, runner.clone());
        }
        let mut fired = Arc::default();
        if let Setup::Probe(job) = setup {
            let probe = packs::probe(job);
            fired = probe.1.clone();
            build = build.with_pack(probe.0.clone(), probe);
        }
        let packs = build.compiled.clone();
        let mut vault = Vault::open(build);
        for pack in &packs {
            vault.install(pack);
        }
        let desk = vault.start_project("desk", log_place().world);
        let resident = vault.let_in_agent("resident", member.then_some(desk));
        vault.name_agent(resident.person);
        let mut home = Home {
            vault,
            desk,
            resident,
            runner,
            fired,
        };
        if !member {
            home.grant(&[
                powers::READ,
                powers::WORK,
                verbs::ARM,
                verbs::ARM_WATCH,
                verbs::CHANGE,
                verbs::PAUSE,
                verbs::RESUME,
                verbs::DISARM,
                verbs::READ,
                verbs::LIST,
                pack_code_mode::verbs::EXECUTE,
                pack_skills::verbs::SAVE,
                pack_skills::verbs::GET,
            ]);
        }
        home
    }

    pub fn unattended(setup: Setup) -> Self {
        let mut home = Self::open(setup);
        home.vault.never_ask_for_reversible_work();
        home
    }

    pub fn grant(&mut self, powers: &[Name]) -> GrantId {
        let resident = Holder::person(self.resident.person);
        self.vault
            .grant(resident, None, powers, Reach::At(self.desk))
    }

    pub fn call<T: Serialize, O: DeserializeOwned>(&mut self, verb: Name, args: &T) -> O {
        self.vault
            .done_by(Some(self.resident.key), verb, args, self.desk)
    }

    pub fn arm(&mut self, words: &str, when: Trigger) -> TimerSet {
        self.call(verbs::ARM, &super::arm_args(words, when))
    }

    pub fn turn(&mut self, verb: Name, timer: Id) -> TimerSet {
        self.call(verb, &TimerRef { timer })
    }

    pub fn read(&mut self, timer: Id) -> TimerSeen {
        self.call(verbs::READ, &TimerRef { timer })
    }

    pub fn list(&mut self) -> Vec<TimerSeen> {
        self.call::<_, TimerList>(verbs::LIST, &()).timers
    }

    pub fn refused<T: Serialize>(&mut self, verb: Name, args: &T) -> Name {
        refused(
            self.vault
                .call_as(&self.resident.key, verb, args, self.desk),
        )
        .word
    }

    pub fn program(&mut self, author: LetIn, script: Script) -> WatchProgram {
        let put = PutRecordInput {
            kind: Name::new("memory.record"),
            text: serde_json::to_string(&script).unwrap(),
            fields: Default::default(),
            source: Source::Generated,
            level: level::PRIVATE,
            written_from: vec![],
            origin: self.vault.now().to_be_bytes().to_vec(),
            occurred: None,
        };
        let ans = self
            .vault
            .call_at(Some(author), PUT_RECORD, &put, self.desk);
        let row: RowKey = proofs_host::decode(&proofs_host::done(ans, &PUT_RECORD).0);
        WatchProgram::Record {
            record: Id::from_stored(&row.key).unwrap(),
        }
    }

    pub fn skill(&mut self, script: Script) -> WatchProgram {
        let args = SaveArgs {
            file: r#"---
name: watch-notes
description: Watch notes.
role: callable
call:
  reference: watch.py
  arguments: {}
  returns: "string"
---
Run watch.py.
"#
            .into(),
            files: vec![FilePart {
                path: "watch.py".into(),
                bytes: serde_json::to_vec(&script).unwrap(),
            }],
            ..Default::default()
        };
        let saved: Saved = self.call(pack_skills::verbs::SAVE, &args);
        let skill = saved.skill;
        if saved.state != SkillState::InUse {
            let admit = VersionArgs {
                skill,
                replaced_by: None,
            };
            let ans = self
                .vault
                .owner_answer(pack_skills::verbs::ADMIT, &admit, self.desk);
            self.vault
                .done_or_confirmed(ans, &pack_skills::verbs::ADMIT);
        }
        WatchProgram::Skill { skill }
    }

    pub fn watch(
        &mut self,
        program: WatchProgram,
        when: Trigger,
        imports: Vec<Name>,
        value: Option<&str>,
    ) -> Id {
        let args = ArmWatchArgs {
            imports,
            value: value.map(str::to_owned),
            ..watch_args(program, when)
        };
        self.call::<_, TimerSet>(verbs::ARM_WATCH, &args).timer
    }

    pub fn run_count(&self) -> usize {
        self.runner.0.lock().unwrap().len()
    }

    pub fn as_other(&mut self, key: KeyHandle, verb: Name, args: &impl Serialize) -> Name {
        self.vault.machine.later(10);
        let call = CallId::of(&[b"watch-for-whom", &self.vault.now().to_le_bytes()]);
        let presented = self.vault.proof_of(call, &key);
        refused(self.vault.host().call(CallReq {
            call,
            verb,
            input: plain(args).encode(),
            presented,
            for_whom: Some(Holder::person(self.resident.person)),
            place: self.desk,
        }))
        .word
    }

    pub fn due(&self) -> Moment {
        Moment(self.vault.now() + super::HOUR)
    }
}

pub fn watch_args(program: WatchProgram, when: Trigger) -> ArmWatchArgs {
    ArmWatchArgs {
        words: "check".into(),
        when,
        program,
        imports: vec![],
        language: WatchLanguage::Python,
        value: None,
    }
}
