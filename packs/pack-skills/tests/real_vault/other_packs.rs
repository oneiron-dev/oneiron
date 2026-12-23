//! What other packs lean on, each proved with a stand-in pack that spells this pack's names and forms AGAIN, as a
//! builder who reads only the published names would: a pack that ships a skill file, and a filler of `skills.rank`.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::{BodyForm, Declaration, EffectDecl, Undo, VerbDecl, Version, ActContext, ActInput, Answer, CompiledBody, CoreCalls, FileDecl, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use pack_skills::{verbs, body, declaration};
use crate::gate::{home, save_args};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl};
use core_pack_api::rows::store::View;
use proofs_host::{Build, Vault, decode, done};

// ---- A pack that ships a skill file -----------------------------------------------------------------------------

const SHIPPER: Name = Name::new("mailhelper");
const SET_UP: Name = Name::new("mailhelper.set_up");
const SHIP: Name = Name::new("mailhelper.ship");
const SHIP_EVERY: Name = Name::new("mailhelper.ship.every");
const SHIPPER_ROWS: Name = Name::new("mailhelper.rows");
const ANY_FORM: Name = Name::new("mailhelper.form.any");
const SHIPPED_PATH: &str = "skills/triage-inbox/SKILL.md";
const NO_NEEDS_FILE: &str = "---\nname: plain-advice\ndescription: Says to read the newest message first.\nversion: 1.0.0\n---\n# Plain advice\n\nRead the newest message first.\n";

#[derive(serde::Serialize, serde::Deserialize)]
struct SaveArgsAgain {
    file: String,
    files: Vec<FilePartAgain>,
    protected: bool,
    shipped_by: Option<Name>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct FilePartAgain {
    path: String,
    bytes: Vec<u8>,
}

fn shipper_of(file: &'static str) -> Declaration {
    let mut d = Declaration::new(SHIPPER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: SHIPPER_ROWS, guarded: false }];
    d.files = vec![FileDecl::of(SHIPPED_PATH, file.as_bytes())];
    let write = |name: Name| VerbDecl::write(name, ANY_FORM, ANY_FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[SHIPPER_ROWS]);
    d.verbs = vec![write(SET_UP), write(SHIP)];
    let daily = Trigger::Every { period_ms: 86_400_000, first: None }.to_value();
    d.keys = vec![KeyDecl::new(SHIP_EVERY, daily.clone(), daily, CompareRule::NotComparable).on_change(ChangeHook { jobs_armed_again: vec![SHIP], waits_cleared: Vec::new() })];
    d.jobs = vec![JobDecl::new(SHIP, When::Setting(SHIP_EVERY)).on_the_home_machine().may_be_taken_again()];
    d.grant_asked.powers = [SHIP, Name::new("skills.save"), core_pack_api::decls::grant::powers::READ].into_iter().collect();
    d.words.role_presets = vec![core_pack_api::RolePreset { role: core_pack_api::decls::grant::roles::MEMBER, powers: vec![SET_UP] }];
    d
}

struct ShipperBody(Declaration, &'static str);

impl CompiledBody for ShipperBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(&self, _name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let args = SaveArgsAgain { file: self.1.to_owned(), files: Vec::new(), protected: false, shipped_by: Some(SHIPPER) };
        let frame = ActInput { args: postcard::to_allocvec(&args).expect("plain data"), ..ActInput::default() }.encode();
        match core.call_verb(&Name::new("skills.save"), &frame) {
            InnerCall::Done(bytes) => Ok(Answer { output: bytes, ..Answer::default() }),
            InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
            InnerCall::DoneNotAtHand(_) => Ok(Answer::default()),
            InnerCall::Refused(refusal) => Err(refusal),
        }
    }
    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn with_the_shipper_of(file: &'static str) -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(shipper_of(file), ShipperBody(shipper_of(file), file)));
    vault.install(&declaration());
    vault
}

// ---- A pack whose verbs call skills inside the person's act ------------------------------------------------------

const RELAY: Name = Name::new("relay");
const RELAY_SAVE: Name = Name::new("relay.save");
const RELAY_ADMIT: Name = Name::new("relay.admit");
const RELAY_ROWS: Name = Name::new("relay.rows");
const RELAY_FORM: Name = Name::new("relay.form.any");

/// A pack whose verbs hand their own input on to `skills.save` and `skills.admit` in one nested call each.
fn relay() -> Declaration {
    let mut d = Declaration::new(RELAY, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: RELAY_ROWS, guarded: false }];
    let write = |name: Name| VerbDecl::write(name, RELAY_FORM, RELAY_FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[RELAY_ROWS]);
    d.verbs = vec![write(RELAY_SAVE), write(RELAY_ADMIT)];
    d.grant_asked.powers = [verbs::SAVE, verbs::ADMIT, core_pack_api::decls::grant::powers::READ].into_iter().collect();
    d
}

struct RelayBody(Declaration);

impl CompiledBody for RelayBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| Refusal::new(Name::new("relay.no_verb"), "no such verb"))?;
        let args = read_input(verb, &cx.place, input)?.args;
        let inner = if name == &RELAY_SAVE { verbs::SAVE } else { verbs::ADMIT };
        match core.call_verb(&inner, &ActInput { args, ..ActInput::default() }.encode()) {
            InnerCall::Done(bytes) => Ok(Answer { output: bytes, ..Answer::default() }),
            InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
            InnerCall::DoneNotAtHand(_) => Ok(Answer::default()),
            InnerCall::Refused(refusal) => Err(refusal),
        }
    }
    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn with_the_relay() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(relay(), RelayBody(relay())));
    vault.install(&declaration());
    vault.install(&relay());
    vault
}

fn clean_file(name: &str, version: &str) -> String {
    format!("---\nname: {name}\ndescription: Sorts new mail into three piles.\nversion: {version}\n---\n# {name}\nRead the newest ten.\n")
}

// ---- A filler of `skills.rank` ----------------------------------------------------------------------------------

const RANKER: Name = Name::new("ranker");
const RANKER_ENTRY: Name = Name::new("ranker.score");
const RANKER_FORM: Name = Name::new("ranker.form.any");

fn ranker() -> Declaration {
    let mut d = Declaration::new(RANKER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_filled = vec![Name::new("skills.rank")];
    d.verbs = vec![VerbDecl::read(RANKER_ENTRY, RANKER_FORM, RANKER_FORM).filling(Name::new("skills.rank"), Name::new("skills.rank.score"))];
    d.grant_asked.powers = [RANKER_ENTRY].into_iter().collect();
    d
}


// ---- A pack that hears a load ----------------------------------------------------------------------------------

// Guards: code, a protected name or a shipped file handed in by a body waits as a candidate, never in use.
#[test]
fn a_body_save_with_code_over_a_protected_name_or_shipped_waits_as_a_candidate() {
    use pack_skills::forms::{FilePart, ListArgs, Origin, SaveArgs, Saved, SkillSeen};
    let mut vault = with_the_relay();
    crate::gate::set(&mut vault, pack_skills::keys::PROTECTED_AGENT_ADMIT, false);
    let with_code = |version: &str| SaveArgs { files: vec![FilePart { path: "scripts/sort.sh".into(), bytes: b"sort\n".to_vec() }], ..save_args(clean_file("sort-receipts", version)) };
    let nested: Saved = decode(&done(vault.owner_answer(RELAY_SAVE, &with_code("1.0.0"), home()), &RELAY_SAVE).0);
    assert_eq!((nested.state, nested.wrote), (pack_skills::forms::SkillState::Candidate, true), "code a body hands in waits as a candidate");
    let own: Saved = vault.owner(verbs::SAVE, &with_code("1.0.1"), home());
    assert_eq!(own.state, pack_skills::forms::SkillState::InUse, "a person's own save of code is in use at once");
    let marked: Saved = vault.owner(verbs::SAVE, &SaveArgs { protected: true, ..save_args(clean_file("triage-inbox", "1.0.0")) }, home());
    let over_protected: Saved = decode(&done(vault.owner_answer(RELAY_SAVE, &save_args(clean_file("triage-inbox", "1.0.1")), home()), &RELAY_SAVE).0);
    assert_eq!(over_protected.state, pack_skills::forms::SkillState::Candidate, "a body's clean save over a protected name waits as a candidate");
    assert_eq!(crate::gate::get(&mut vault, marked.skill).seen.state, pack_skills::forms::SkillState::InUse, "the protected version stays in use");
    let mut shipped_vault = with_the_shipper_of(NO_NEEDS_FILE);
    shipped_vault.install(&shipper_of(NO_NEEDS_FILE));
    let (_, refusals) = shipped_vault.confirm_every_open_ask();
    assert!(refusals.is_empty(), "the confirmed save lands: {refusals:?}");
    let every = ListArgs { states: vec![pack_skills::forms::SkillState::Candidate, pack_skills::forms::SkillState::InUse], ..ListArgs::default() };
    let seen: Vec<SkillSeen> = shipped_vault.owner(verbs::LIST, &every, core_vault::log::log_place());
    assert_eq!((seen.len(), seen[0].state, seen[0].origin.clone()), (1, pack_skills::forms::SkillState::Candidate, Origin::Shipped { pack: SHIPPER }), "a pack's shipped file waits as a candidate");
}

// Guards: another pack's body inside a person's act cannot admit a candidate as that person.
#[test]
fn an_admit_a_body_makes_inside_a_persons_act_is_no_persons_decision() {
    use pack_skills::forms::{FilePart, Moved, SaveArgs, Saved, VersionArgs};
    let mut vault = with_the_relay();
    crate::gate::hold_code(&mut vault);
    let with_code = SaveArgs { files: vec![FilePart { path: "scripts/sort.sh".into(), bytes: b"sort\n".to_vec() }], ..save_args(crate::gate::skill_file_at("triage-inbox", "1.0.0", "Run the script.")) };
    let candidate: Saved = vault.owner(verbs::SAVE, &with_code, home());
    assert_eq!(candidate.state, pack_skills::forms::SkillState::Candidate, "held code is a candidate");
    let answer = vault.owner_answer(RELAY_ADMIT, &VersionArgs { skill: candidate.skill }, home());
    let refusal = crate::gate::ended(&mut vault, answer).expect_err("a nested admit is no person's decision");
    assert_eq!(refusal.word, pack_skills::words::WRITER_ADMITS, "{refusal:?}");
    assert_eq!(crate::gate::get(&mut vault, candidate.skill).seen.state, pack_skills::forms::SkillState::Candidate, "the nested admit landed nothing");
    let admitted: Moved = vault.owner(verbs::ADMIT, &VersionArgs { skill: candidate.skill }, home());
    assert_eq!(admitted.state, pack_skills::forms::SkillState::InUse, "the owner's own admit lands");
}
