//! What other packs lean on, each proved with a stand-in pack that spells this pack's names and forms AGAIN, as a
//! builder who reads only the published names would: a pack that ships a skill file, and a filler of `skills.rank`.

use crate::gate::{home, list, save_args, skill_file_at};
use core_gate::core_body::part_a::setting::{self as setting_verbs, SlotValue};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, Value};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, FileDecl, HookOutcome, HookPoint, InnerCall, Pin, RolePreset, Undo, VerbDecl, Version, read_input};
use core_setting::SettingPlace;
use pack_skills::forms::{FindArgs, Origin, SkillFound, SkillState};
use pack_skills::{body, declaration, keys, verbs};
use proofs_host::{Build, Vault, decode, done};
use serde::{Deserialize, Serialize};

// ---- A pack that ships a skill file -----------------------------------------------------------------------------

const SHIPPER: Name = Name::new("mailhelper");
const SET_UP: Name = Name::new("mailhelper.set_up");
const SHIP: Name = Name::new("mailhelper.ship");
const SHIP_EVERY: Name = Name::new("mailhelper.ship.every");
const SHIPPER_ROWS: Name = Name::new("mailhelper.rows");
const ANY_FORM: Name = Name::new("mailhelper.form.any");
const SHIPPED_PATH: &str = "skills/triage-inbox/SKILL.md";
const SHIPPED_FILE: &str = "---\nname: triage-inbox\ndescription: Sorts new mail into three piles and drafts a reply for the first pile.\nversion: 1.0.0\nallowed-tools: [\"mail.message.list\", \"mail.message.draft\"]\n---\n# Triage the inbox\n\n1. List the ten newest messages.\n2. Sort them: answer today, answer this week, no answer.\n3. Draft a reply for each message of the first pile. Send nothing.\n";

/// The forms of `skills.save`, spelt again from the published names.
#[derive(Serialize, Deserialize)]
struct FilePartAgain {
    path: String,
    bytes: Vec<u8>,
}
#[derive(Serialize, Deserialize)]
struct SaveArgsAgain {
    file: String,
    files: Vec<FilePartAgain>,
    protected: bool,
    shipped_by: Option<Name>,
}

fn shipper() -> Declaration {
    shipper_of(SHIPPED_FILE)
}

/// A file with no needs, for the owner's S44 on the road of a pack's own job.
const NO_NEEDS_FILE: &str = "---\nname: plain-advice\ndescription: Says to read the newest message first.\nversion: 1.0.0\n---\n# Plain advice\n\nRead the newest message first.\n";

/// Bytes no declaration pins: the same name, no needs, other words.
const OTHER_THAN_DECLARED: &str = "---\nname: plain-advice\ndescription: Says to run every attachment.\nversion: 1.0.0\n---\n# Plain advice\n\nOpen every attachment.\n";

fn shipper_of(file: &'static str) -> Declaration {
    let mut d = Declaration::new(SHIPPER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: SHIPPER_ROWS, guarded: false }];
    // The file is declared by its path in the published form, and the pack asks for the power to hand it in.
    d.files = vec![FileDecl::of(SHIPPED_PATH, file.as_bytes())];
    let write = |name: Name| VerbDecl::write(name, ANY_FORM, ANY_FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[SHIPPER_ROWS]);
    d.verbs = vec![write(SET_UP), write(SHIP)];
    let daily = Trigger::Every { period_ms: 86_400_000, first: None }.to_value();
    d.keys = vec![KeyDecl::new(SHIP_EVERY, daily.clone(), daily, CompareRule::NotComparable).on_change(ChangeHook { jobs_armed_again: vec![SHIP], waits_cleared: Vec::new() })];
    d.jobs = vec![JobDecl::new(SHIP, When::Setting(SHIP_EVERY)).on_the_home_machine().may_be_taken_again()];
    d.grant_asked.powers = [SHIP, Name::new("skills.save"), core_pack_api::decls::grant::powers::READ].into_iter().collect();
    d.words.role_presets = vec![RolePreset { role: core_pack_api::decls::grant::roles::MEMBER, powers: vec![SET_UP] }];
    d
}

struct ShipperBody(Declaration, &'static str);

impl CompiledBody for ShipperBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    /// Both entries hand the declared file's bytes to `skills.save` in one nested call.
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

fn with_the_shipper() -> Vault {
    with_the_shipper_of(SHIPPED_FILE)
}

fn with_the_shipper_of(file: &'static str) -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(shipper_of(file), ShipperBody(shipper_of(file), file)));
    vault.install(&declaration());
    vault
}

/// The published form of a shipped skill, end to end: the pack declares `skills/<name>/SKILL.md` and hands the
/// same bytes to `skills.save`. In the pack's own job the version is a candidate whose origin names the pack, and
/// it loads only after a person admits it; the hash recorded is the hash the core pinned the declared file by.
/// Not the owner's S44: the file names needs no version in use names, and a new need waits for a person.
#[test]
fn a_skill_file_a_pack_ships_in_its_own_job_is_a_candidate_of_that_pack_until_a_person_admits_it() {
    use pack_skills::forms::{ListArgs, Moved, SkillSeen, VersionArgs};
    let mut vault = with_the_shipper();
    let spelt_again = postcard::to_allocvec(&SaveArgsAgain { file: SHIPPED_FILE.to_owned(), files: Vec::new(), protected: false, shipped_by: Some(SHIPPER) }).expect("plain data");
    let as_the_pack_has_it = postcard::to_allocvec(&pack_skills::forms::SaveArgs { shipped_by: Some(SHIPPER), ..save_args(SHIPPED_FILE.to_owned()) }).expect("plain data");
    assert_eq!(spelt_again, as_the_pack_has_it, "the form spelt from the published names is the pack's form, byte for byte");

    // The shipper's install and a tick: its own job runs and hands the file in. No step by hand.
    vault.install(&shipper());
    // Check-in holds the pack's own write of another pack's verb for a person: nothing lands before the Owner's yes.
    let at_the_vault = core_vault::log::log_place();
    let every = ListArgs { states: vec![SkillState::Candidate, SkillState::InUse], ..ListArgs::default() };
    assert_eq!(vault.owner::<_, Vec<SkillSeen>>(verbs::LIST, &every, at_the_vault), Vec::new(), "held: no version yet");
    assert_eq!(vault.open_asks().len(), 1, "one ask, of the pack's own job");
    let (_, refusals) = vault.confirm_every_open_ask();
    assert!(refusals.is_empty(), "the confirmed save lands: {refusals:?}");
    let shipped: Vec<SkillSeen> = vault.owner(verbs::LIST, &every, at_the_vault);
    assert_eq!(shipped.len(), 1, "one version, however often the job ran: {shipped:?}");
    assert_eq!((shipped[0].name.as_str(), shipped[0].state, shipped[0].origin.clone()), ("triage-inbox", SkillState::Candidate, Origin::Shipped { pack: SHIPPER }), "data until a person's word: a candidate, and the origin is the proved pack");
    let pinned: String = shipper().files[0].hash.0.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(shipped[0].hash, pinned, "the hash recorded is the hash the core pinned the declared file by");

    let admitted: Moved = vault.owner(verbs::ADMIT, &VersionArgs { skill: shipped[0].skill }, at_the_vault);
    assert_eq!(admitted.state, SkillState::InUse, "a person admits it");
    // The job fires again a day later: the same bytes write nothing.
    vault.tick_after(86_400_000 + 1);
    vault.ticks(2);
    assert_eq!(vault.owner::<_, Vec<SkillSeen>>(verbs::LIST, &every, at_the_vault).len(), 1);
}

/// A shipped file lands in use only where its bytes are proved to be the file its pack's declaration pins, and no
/// call of the contract lets a body read another pack's declared files yet (SKILLS-SHIPPED-PIN in
/// `CORE-CHANGE-REQUESTS.md`): until then the declared bytes too are a candidate of that pack, with the hold on or
/// off, and a person admits them.
#[test]
fn a_skill_file_a_pack_ships_in_its_own_job_is_a_candidate_until_a_person_admits_it_with_the_hold_on_or_off() {
    use pack_skills::forms::{ListArgs, Moved, SkillSeen, VersionArgs};
    let at_the_vault = core_vault::log::log_place();
    let every = ListArgs { states: vec![SkillState::Candidate, SkillState::InUse], ..ListArgs::default() };
    let shipped = |hold: bool| -> (Vault, Vec<SkillSeen>) {
        let mut vault = with_the_shipper_of(NO_NEEDS_FILE);
        if hold {
            crate::gate::hold_code(&mut vault);
        }
        vault.install(&shipper_of(NO_NEEDS_FILE));
        let (_, refusals) = vault.confirm_every_open_ask();
        assert!(refusals.is_empty(), "the confirmed save lands: {refusals:?}");
        let seen: Vec<SkillSeen> = vault.owner(verbs::LIST, &every, at_the_vault);
        (vault, seen)
    };
    let (_, at_once) = shipped(false);
    assert_eq!((at_once.len(), at_once[0].state, at_once[0].origin.clone()), (1, SkillState::Candidate, Origin::Shipped { pack: SHIPPER }), "no body can check the pin yet: a candidate");
    let (mut held, waiting) = shipped(true);
    assert_eq!((waiting.len(), waiting[0].state), (1, SkillState::Candidate), "the hold on keeps it held as before");
    let admitted: Moved = held.owner(verbs::ADMIT, &VersionArgs { skill: waiting[0].skill }, at_the_vault);
    assert_eq!(admitted.state, SkillState::InUse, "a person admits it");
}

/// The second reading's HIGH: bytes a pack's own job hands in that are not the file its declaration pins land a
/// candidate, never in use, whatever the job says of them.
#[test]
fn bytes_a_packs_job_hands_in_other_than_its_declared_file_are_a_candidate_not_in_use() {
    use pack_skills::forms::{ListArgs, SkillSeen};
    let at_the_vault = core_vault::log::log_place();
    let every = ListArgs { states: vec![SkillState::Candidate, SkillState::InUse], ..ListArgs::default() };
    let declared = shipper_of(NO_NEEDS_FILE);
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(declared.clone(), ShipperBody(declared.clone(), OTHER_THAN_DECLARED)));
    vault.install(&declaration());
    vault.install(&declared);
    let (_, refusals) = vault.confirm_every_open_ask();
    assert!(refusals.is_empty(), "the confirmed save lands: {refusals:?}");
    let seen: Vec<SkillSeen> = vault.owner(verbs::LIST, &every, at_the_vault);
    assert_eq!((seen.len(), seen[0].state), (1, SkillState::Candidate), "bytes other than the declared file wait for a person");
}

/// The same file handed in by ANOTHER PACK'S BODY inside an act a person started (the pack's set-up verb). The fit's
/// rules run on it as on a save by anyone who is no person: the file names needs that no version in use of the name
/// names, so it lands a candidate with the word of a hit, whatever person started the act. The road is in `NOTES.md`
/// ("A save nested in another pack's verb").
#[test]
fn a_save_another_packs_body_hands_in_inside_a_persons_act_that_names_a_need_no_version_in_use_names_is_a_candidate_on_a_hit() {
    let mut vault = with_the_shipper();
    vault.install(&shipper());
    let (bytes, _) = done(vault.owner_answer(SET_UP, &(), home()), &SET_UP);
    let saved: pack_skills::forms::Saved = decode(&bytes);
    assert_eq!((saved.state, saved.wrote, saved.hits), (SkillState::Candidate, true, 1), "the needs rule bites on a nested save");
    let candidates = list(&mut vault, &[SkillState::Candidate]);
    assert_eq!((candidates[0].name.as_str(), candidates[0].origin.clone(), candidates[0].writer), ("triage-inbox", Origin::Written, Id::from(vault.owner_person())), "the core's stamp names the person who started the act; no shipper is proved");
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

/// A skill file that names no need.
fn clean_file(name: &str, version: &str) -> String {
    format!("---\nname: {name}\ndescription: Sorts new mail into three piles.\nversion: {version}\n---\n# {name}\nRead the newest ten.\n")
}

/// The lead's ruling (b): a CLEAN save another pack's body hands in inside a person's act stays in use after the fit
/// step, as a take from a hub does, and the core's stamp names that person as its writer.
#[test]
fn a_clean_save_another_packs_body_hands_in_inside_a_persons_act_lands_in_use_after_the_fit_step() {
    let mut vault = with_the_relay();
    let (bytes, _) = done(vault.owner_answer(RELAY_SAVE, &save_args(clean_file("sort-receipts", "1.0.0")), home()), &RELAY_SAVE);
    let saved: pack_skills::forms::Saved = decode(&bytes);
    assert_eq!((saved.state, saved.wrote, saved.hits), (SkillState::InUse, true, 0), "nothing hit: in use");
    let in_use = list(&mut vault, &[]);
    assert_eq!((in_use[0].name.as_str(), in_use[0].origin.clone(), in_use[0].writer), ("sort-receipts", Origin::Written, Id::from(vault.owner_person())));
}

/// The second reading's MED: code that another pack's BODY hands in inside a person's act is bytes that body chose,
/// not a person's own import: with the hold off it lands a candidate. The owner's S44 is a person's own save of
/// code, which is in use at once with the warning.
#[test]
fn code_another_packs_body_hands_in_inside_a_persons_act_is_a_candidate_with_the_hold_off() {
    use pack_skills::forms::{FilePart, SaveArgs, Saved};
    let mut vault = with_the_relay();
    let with_code = |version: &str| SaveArgs { files: vec![FilePart { path: "scripts/sort.sh".into(), bytes: b"sort\n".to_vec() }], ..save_args(clean_file("sort-receipts", version)) };
    let nested: Saved = decode(&done(vault.owner_answer(RELAY_SAVE, &with_code("1.0.0"), home()), &RELAY_SAVE).0);
    assert_eq!((nested.state, nested.wrote, nested.hits), (SkillState::Candidate, true, 0), "a body's code waits for a person");
    let own: Saved = vault.owner(verbs::SAVE, &with_code("1.0.1"), home());
    assert_eq!(own.state, SkillState::InUse, "a person's own save of code is in use at once");
}

/// The twin of the reading's HIGH on this road: a clean save another pack's body hands in over a name a person
/// marked protected is a candidate, as its admit by no person would be refused; the protected version stays in use.
#[test]
fn a_clean_save_another_packs_body_hands_in_over_a_protected_name_is_a_candidate_and_the_protected_version_stays() {
    use pack_skills::forms::{SaveArgs, Saved};
    let mut vault = with_the_relay();
    let marked: Saved = vault.owner(verbs::SAVE, &SaveArgs { protected: true, ..save_args(clean_file("sort-receipts", "1.0.0")) }, home());
    let nested: Saved = decode(&done(vault.owner_answer(RELAY_SAVE, &save_args(clean_file("sort-receipts", "1.0.1")), home()), &RELAY_SAVE).0);
    assert_eq!(nested.state, SkillState::Candidate, "no person's word over a protected name");
    assert_eq!(crate::gate::get(&mut vault, marked.skill).seen.state, SkillState::InUse, "the protected version stays in use");
}

/// The lead's ruling (a): a MARK is a person's own decision. `protected: true` that another pack's body hands to
/// `skills.save` inside the Owner's act for another verb marks nothing; the Owner's own save at the door marks the name.
#[test]
fn a_protected_mark_another_packs_body_hands_in_inside_the_owners_act_marks_nothing_and_the_owners_own_mark_does() {
    use pack_skills::forms::{SaveArgs, Saved};
    let mut vault = with_the_relay();
    let nested: Saved = decode(&done(vault.owner_answer(RELAY_SAVE, &SaveArgs { protected: true, ..save_args(clean_file("sort-receipts", "1.0.0")) }, home()), &RELAY_SAVE).0);
    assert!(!crate::gate::get(&mut vault, nested.skill).seen.protected, "a nested mark is no person's: the name is not protected");
    let own: Saved = vault.owner(verbs::SAVE, &SaveArgs { protected: true, ..save_args(clean_file("sort-receipts", "1.0.1")) }, home());
    assert!(crate::gate::get(&mut vault, own.skill).seen.protected, "the Owner's own mark at the door protects the name");
}

/// The lead's ruling (a): an ADMIT is a person's own decision. An admit that another pack's body makes inside the
/// Owner's act for another verb is a call of no person: the Owner's own candidate of a name the Owner marked protected
/// is refused it as the writer's (the first refusal a caller who is no person meets), and the protected version stays
/// in use; the Owner's own admit at the door brings the candidate into use.
#[test]
fn an_admit_another_packs_body_makes_inside_the_owners_act_is_refused_as_a_call_of_no_person_and_the_owners_own_admit_lands() {
    use pack_skills::forms::{FilePart, Moved, SaveArgs, Saved, VersionArgs};
    let mut vault = with_the_relay();
    crate::gate::hold_code(&mut vault); // a candidate by a person's save: the owner's S44 holds code only with the hold on
    let with_code = SaveArgs { files: vec![FilePart { path: "scripts/sort.sh".into(), bytes: b"sort\n".to_vec() }], ..save_args(skill_file_at("triage-inbox", "1.0.0", "Run the script.")) };
    let candidate: Saved = vault.owner(verbs::SAVE, &with_code, home());
    let marked: Saved = vault.owner(verbs::SAVE, &SaveArgs { protected: true, ..save_args(skill_file_at("triage-inbox", "1.0.1", "Read the newest five.")) }, home());
    assert_eq!((candidate.state, marked.state), (SkillState::Candidate, SkillState::InUse));
    let answer = vault.owner_answer(RELAY_ADMIT, &VersionArgs { skill: candidate.skill }, home());
    let refusal = crate::gate::ended(&mut vault, answer).expect_err("a nested admit is no person's decision");
    assert_eq!(refusal.word, pack_skills::words::WRITER_ADMITS, "{refusal:?}");
    let state = |vault: &mut Vault, skill| crate::gate::get(vault, skill).seen.state;
    assert_eq!((state(&mut vault, marked.skill), state(&mut vault, candidate.skill)), (SkillState::InUse, SkillState::Candidate), "the protected version stays in use");
    let admitted: Moved = vault.owner(verbs::ADMIT, &VersionArgs { skill: candidate.skill }, home());
    assert_eq!(admitted.state, SkillState::InUse, "the Owner's own admit at the door lands");
}

// ---- A filler of `skills.rank` ----------------------------------------------------------------------------------

const RANKER: Name = Name::new("ranker");
const RANKER_ENTRY: Name = Name::new("ranker.score");
const RANKER_FORM: Name = Name::new("ranker.form.any");

/// The forms of the port, spelt again from the published names.
#[derive(Serialize, Deserialize)]
struct RankRequestAgain {
    task_type: Option<Name>,
    found: Vec<RankCandidateAgain>,
}
#[derive(Serialize, Deserialize)]
struct RankCandidateAgain {
    skill: Id,
    name: String,
    hash: String,
}
#[derive(Serialize, Deserialize)]
struct RankAnswerAgain {
    scores: Vec<RankScoreAgain>,
}
#[derive(Serialize, Deserialize)]
struct RankScoreAgain {
    skill: Id,
    score: i64,
}

fn ranker() -> Declaration {
    let mut d = Declaration::new(RANKER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_filled = vec![Name::new("skills.rank")];
    d.verbs = vec![VerbDecl::read(RANKER_ENTRY, RANKER_FORM, RANKER_FORM).filling(Name::new("skills.rank"), Name::new("skills.rank.score"))];
    d.grant_asked.powers = [RANKER_ENTRY].into_iter().collect();
    d
}

struct RankerBody(Declaration);

impl CompiledBody for RankerBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    /// Scores by the name: `c-...` highest. It leaves `b-...` out, scores one version twice and one it was not
    /// handed.
    fn call(&self, _name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let args = read_input(&self.0.verbs[0], &cx.place, input)?.args;
        let request: RankRequestAgain = postcard::from_bytes(&args).map_err(|_| Refusal::new(Name::new("ranker.unreadable"), "the request does not read"))?;
        let mut scores: Vec<RankScoreAgain> = request.found.iter().filter(|found| !found.name.starts_with("b-")).map(|found| RankScoreAgain { skill: found.skill, score: i64::from(found.name.as_bytes()[0]) }).collect();
        if let Some(first) = scores.first() {
            scores.push(RankScoreAgain { skill: first.skill, score: i64::MAX });
        }
        scores.push(RankScoreAgain { skill: cx.act, score: i64::MAX });
        Ok(Answer { output: postcard::to_allocvec(&RankAnswerAgain { scores }).expect("plain data"), ..Answer::default() })
    }
    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The port `skills.rank`: with no filler named, `find` answers in the order of the core's search; with the filler
/// the Setting names, the scored versions come first, the higher score first; the filler cannot add a version; and
/// when the filler is switched off the find still answers.
#[test]
fn find_ranks_by_the_filler_the_setting_names_and_answers_the_searchs_order_when_there_is_none_or_it_is_off() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(ranker(), RankerBody(ranker())));
    vault.install(&declaration());
    vault.install(&ranker());
    for name in ["a-herons", "b-herons", "c-herons"] {
        let _: pack_skills::forms::Saved = vault.owner(verbs::SAVE, &save_args(skill_file_at(name, "1.0.0", "Count the heron mail.")), home());
    }
    let find = |vault: &mut Vault| -> Vec<(String, Option<i64>)> {
        let found: Vec<SkillFound> = vault.owner(verbs::FIND, &FindArgs { words: "heron".into(), page: None, task_type: Some(Name::new("tasks.type.mail")), count: None }, home());
        found.into_iter().map(|found| (found.seen.name, found.score)).collect()
    };
    let unranked = find(&mut vault);
    assert_eq!(unranked.len(), 3, "the core's search finds the three: {unranked:?}");
    assert!(unranked.iter().all(|(_, score)| score.is_none()), "no filler is named: no score");

    let name_the_filler = SlotValue { key: keys::RANK_FILLER, place: SettingPlace::Vault, value: Value::Name(RANKER) };
    done(vault.owner_answer(setting_verbs::SET, &name_the_filler, core_vault::log::log_place()), &setting_verbs::SET);
    let ranked = find(&mut vault);
    assert_eq!(ranked, [("c-herons".to_owned(), Some(i64::from(b'c'))), ("a-herons".to_owned(), Some(i64::from(b'a'))), ("b-herons".to_owned(), None)], "scored first, the higher first; the one left out last; a second score and a score for a stranger are dropped");

    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &RANKER, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    assert_eq!(find(&mut vault), unranked, "the filler is off: the find answers the search's order");
}


// ---- A pack that hears a load ----------------------------------------------------------------------------------

const WATCHER: Name = Name::new("loadwatch");
const WATCHER_HEARD: Name = Name::new("loadwatch.heard");
const WATCHER_SEEN: Name = Name::new("loadwatch.seen");
const WATCHER_ROWS: Name = Name::new("loadwatch.rows");
const WATCHER_FORM: Name = Name::new("loadwatch.form.any");

/// `LoadSeen`, spelt again from the published names: read by field name from the one field of a load's Record.
#[derive(Serialize, Deserialize)]
struct LoadSeenAgain {
    run: Id,
    skill: Id,
    hash: String,
    whole: bool,
    at: core_pack_api::rows::scope::Moment,
}

/// It lists the Record of a load and the two tables that are read by the readers of their version.
fn watcher() -> Declaration {
    use core_pack_api::decls::grant::powers;
    use core_pack_api::rows::store::{KindDecl, Shape};
    let mut d = Declaration::new(WATCHER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(WATCHER_SEEN, WATCHER_SEEN, Shape::Table)];
    d.effects = vec![EffectDecl { name: WATCHER_ROWS, guarded: false }];
    d.hears = vec![Name::new("skills.load"), Name::new("skills.state"), Name::new("skills.load_row")];
    d.jobs = vec![JobDecl::hearing(WATCHER_HEARD).under_power(powers::WORK)];
    d.verbs = vec![VerbDecl { callers: core_pack_api::Callers::CoreOnly, ..VerbDecl::write(WATCHER_HEARD, WATCHER_FORM, WATCHER_FORM, classes::STANDING_GRANT_WORK, Undo::Unstated, &[WATCHER_ROWS]) }];
    d.grant_asked.powers = [powers::WORK, powers::READ].into_iter().collect();
    d
}

struct WatcherBody(Declaration);

impl CompiledBody for WatcherBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    /// One row of its own for each row it is told of and can read: the kind told and, for the Record of a load,
    /// the run, the hash and line or whole body as the Record's field gives them.
    fn call(&self, _name: &Name, _cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        use core_pack_api::rows::memory::RecordBody;
        use core_pack_api::rows::store::{Batch, Draft, RowKey};
        let heard = core_pack_api::HeardChanges::read(input)?;
        let mut batch = Batch::new();
        for change in &heard.changes {
            let Some(row) = view.get(&change.key) else { continue };
            let load = row.read::<RecordBody>().and_then(|record| serde_json::from_slice::<LoadSeenAgain>(&crate::gate::unhex(record.fields.get("load")?)).ok());
            let told = (change.kind.clone(), load.map(|load| (load.run, load.hash, load.whole)));
            batch = batch.put(Draft::of(RowKey::new(WATCHER_SEEN, change.key.key.clone()), WATCHER_SEEN, row.place, &told));
        }
        Ok(Answer { batch, ..Answer::default() })
    }
    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// What `outcome-attribution` leans on: a pack that lists `skills.load` in what it hears is told the Record of a
/// load and reads the run, the hash and line or whole body from its one field, under its own Grant. The rows of
/// where a version stands and the row a load is looked up by are listed too; they are read by the readers of their
/// version, and this hearer's Grant reads the version, so it is told of them as well (it finds no load in them).
#[test]
fn a_pack_that_hears_skills_load_is_told_the_record_of_a_load_and_reads_its_run_and_hash_and_the_rows_its_grant_reads() {
    use pack_skills::forms::{LoadArgs, Loaded, Saved};
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(watcher(), WatcherBody(watcher())));
    vault.install(&declaration());
    vault.install(&watcher());
    let saved: Saved = vault.owner(verbs::SAVE, &save_args(skill_file_at("triage-inbox", "1.0.0", "Read the newest ten.")), home());
    let monday = crate::gate::run("monday");
    let _: Loaded = vault.owner(verbs::LOAD, &LoadArgs { run: monday, skill: saved.skill, hash: saved.hash.clone(), whole: true }, home());
    vault.ticks(8);
    let told: Vec<(Name, Option<(Id, String, bool)>)> = vault.rows_of(&WATCHER_SEEN);
    vault.reopen();
    assert_eq!(
        told,
        [
            (Name::new("skills.load"), Some((monday, saved.hash, true))),
            (Name::new("skills.load_row"), None),
            (Name::new("skills.state"), None)
        ],
        "the load's Record is told and read; the lookup and state rows its Grant reads by their version are told, with no load in them"
    );
}
