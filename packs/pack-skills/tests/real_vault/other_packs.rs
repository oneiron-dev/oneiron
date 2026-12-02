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
    let mut d = Declaration::new(SHIPPER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: SHIPPER_ROWS, guarded: false }];
    // The file is declared by its path in the published form, and the pack asks for the power to hand it in.
    d.files = vec![FileDecl::of(SHIPPED_PATH, SHIPPED_FILE.as_bytes())];
    let write = |name: Name| VerbDecl::write(name, ANY_FORM, ANY_FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[SHIPPER_ROWS]);
    d.verbs = vec![write(SET_UP), write(SHIP)];
    let daily = Trigger::Every { period_ms: 86_400_000, first: None }.to_value();
    d.keys = vec![KeyDecl::new(SHIP_EVERY, daily.clone(), daily, CompareRule::NotComparable).on_change(ChangeHook { jobs_armed_again: vec![SHIP], waits_cleared: Vec::new() })];
    d.jobs = vec![JobDecl::new(SHIP, When::Setting(SHIP_EVERY)).on_the_home_machine().may_be_taken_again()];
    d.grant_asked.powers = [SHIP, Name::new("skills.save"), core_pack_api::decls::grant::powers::READ].into_iter().collect();
    d.words.role_presets = vec![RolePreset { role: core_pack_api::decls::grant::roles::MEMBER, powers: vec![SET_UP] }];
    d
}

struct ShipperBody(Declaration);

impl CompiledBody for ShipperBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    /// Both entries hand the declared file's bytes to `skills.save` in one nested call.
    fn call(&self, _name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let args = SaveArgsAgain { file: SHIPPED_FILE.to_owned(), files: Vec::new(), protected: false, shipped_by: Some(SHIPPER) };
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
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(shipper(), ShipperBody(shipper())));
    vault.install(&declaration());
    vault
}

/// The published form of a shipped skill, end to end: the pack declares `skills/<name>/SKILL.md` and hands the
/// same bytes to `skills.save`. In the pack's own job the version is a candidate whose origin names the pack, and
/// it loads only after a person admits it; the hash recorded is the hash the core pinned the declared file by.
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

/// The same file handed in by ANOTHER PACK'S BODY inside an act a person started (the pack's set-up verb). The
/// bytes are that body's choice, not the person's writing: a person's word for another verb brings nothing into
/// use. The version is a candidate until the person admits it, and its origin is not the pack's: an act that is
/// not the pack's own proves no shipper.
#[test]
fn a_skill_file_another_packs_body_hands_in_inside_a_persons_act_is_a_candidate_until_the_person_admits_it() {
    use pack_skills::forms::{Moved, VersionArgs};
    let mut vault = with_the_shipper();
    vault.install(&shipper());
    let (bytes, _) = done(vault.owner_answer(SET_UP, &(), home()), &SET_UP);
    let saved: pack_skills::forms::Saved = decode(&bytes);
    assert_eq!((saved.state, saved.wrote), (SkillState::Candidate, true), "bytes another body chose are not in use on a person's word for another verb");
    assert!(list(&mut vault, &[]).is_empty(), "nothing is in use");
    let waiting = list(&mut vault, &[SkillState::Candidate]);
    assert_eq!((waiting[0].name.as_str(), waiting[0].origin.clone()), ("triage-inbox", Origin::Written));
    let admitted: Moved = vault.owner(verbs::ADMIT, &VersionArgs { skill: saved.skill }, home());
    assert_eq!(admitted.state, SkillState::InUse, "the person's own admit brings it into use");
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

