//! The sentences that lean on the pack `skills` (not on the branch): proved against a fixture of its published forms
//! (`skills_fixture.rs`); each sentence is reported NOT PASSED "waits for the pack skills" until the real pack lands.

use super::skills_fixture::{self, FIND, LoadSeen, SHOW};
use super::*;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use pack_outcome_attribution::forms::{LabelArgsFirst, Judged, RankAnswer, RankCandidate, RankRequest, RetireArgs, UseHow, WitnessArgs, Witnessed};
use pack_outcome_attribution::keys;
use pack_outcome_attribution::labels::OutcomeLabel;

pub fn open_with_skills() -> Vault {
    let mut vault = Vault::open(
        Build::default()
            .with_pack(skills_fixture::declaration(), skills_fixture::SkillsFixture::new())
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(declaration(), body()),
    );
    vault.install(&skills_fixture::declaration());
    vault.install(&pack_tasks::declaration());
    vault.install(&declaration());
    vault
}

pub fn version(word: &[u8]) -> Id {
    Id::of(Purpose::new("attribution.tests.skill"), &[word])
}

fn hash_of(skill: &Id) -> String {
    format!("{:0>64}", skill.to_stored().iter().take(8).map(|byte| format!("{byte:02x}")).collect::<String>())
}

/// The run of `task` is shown `skill` (a `skills.load` record) and the Owner witnesses the use; the load's key.
pub fn ride(vault: &mut Vault, task: Id, skill: Id) -> RowKey {
    ride_at(vault, task, skill, home())
}

/// As [`ride`], at `place`.
fn ride_at(vault: &mut Vault, task: Id, skill: Id, place: Place) -> RowKey {
    let shown: RowKey = vault.owner(SHOW, &LoadSeen { run: task, skill, hash: hash_of(&skill), whole: true, at: Moment(0) }, place);
    let _: Witnessed = vault.owner(verbs::WITNESS, &WitnessArgs { load: shown.clone(), how: UseHow::StepTaken }, place);
    shown
}

fn ranked(answer: &RankAnswer, skill: Id) -> i64 {
    answer.scores.iter().find(|score| score.skill == skill).expect("every version handed in is scored").score
}

pub fn request(skills: &[Id]) -> RankRequest {
    RankRequest { task_type: None, found: skills.iter().map(|skill| RankCandidate { skill: *skill, name: "a-skill".into(), hash: hash_of(skill) }).collect() }
}

/// Sentence 3, against the fixture of `skills`: after a judged defect of a skill, the rank through `skills.rank` puts
/// that version lower for that executor; another executor's rank is unchanged; credit goes to the version the run
/// used (by its id: one id per hash).
#[test]
fn after_a_judged_defect_of_a_skill_the_rank_through_skills_rank_puts_that_version_lower_for_that_executor() {
    let mut vault = open_with_skills();
    let doer = vault.let_in("Doer", Some(home()));
    let (weak, sound) = (version(b"weak"), version(b"sound"));
    a_try_riding(&mut vault, Some(doer.key), "a try on the weak version", true, |vault, task| {
        ride(vault, task, weak);
    });
    a_try_riding(&mut vault, Some(doer.key), "a try on the sound version", false, |vault, task| {
        ride(vault, task, sound);
    });
    vault.ticks(2);
    let failed = outcomes(&mut vault).into_iter().find(|outcome| !outcome.succeeded).expect("the failed try is judged");
    let _: Judged = vault.owner(verbs::LABEL, &LabelArgsFirst { judgment: failed.row, label: OutcomeLabel::SkillDefect }, home());
    // A version no run used scores the prior: the weak one falls under it, the sound one rises over it.
    let unseen = version(b"unseen");
    let by_doer: RankAnswer = decoded(vault.call_as(&doer.key, FIND, &request(&[weak, unseen, sound]), home()), &FIND);
    assert!(ranked(&by_doer, weak) < ranked(&by_doer, unseen), "the defect ranks the weak version lower: {by_doer:?}");
    assert!(ranked(&by_doer, unseen) < ranked(&by_doer, sound), "the win ranks the sound version higher: {by_doer:?}");
    let by_owner: RankAnswer = vault.owner(FIND, &request(&[weak, sound]), home());
    assert_eq!(ranked(&by_owner, weak), ranked(&by_owner, sound), "another executor's rank is not moved: {by_owner:?}");
}

/// The witness of a use (the brief's PORT row, FIX 3611, 3103, 1877): the doer of the run a load names does not
/// witness a use of it, nor retract one, so a failed run's doer cannot move the share already judged to another
/// version; the Owner, who is not its doer, witnesses it.
#[test]
fn the_doer_of_a_run_neither_witnesses_nor_retracts_a_use_of_it() {
    let mut vault = open_with_skills();
    let doer = vault.let_in("Doer", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(doer.person), Some(core_pack_api::decls::grant::roles::STEWARD), &[], core_grant::Reach::At(home()));
    let weak = version(b"weak");
    a_try_riding(&mut vault, Some(doer.key), "a try on the weak version", true, |vault, task| {
        let shown: RowKey = vault.owner(SHOW, &LoadSeen { run: task, skill: weak, hash: hash_of(&weak), whole: true, at: Moment(0) }, home());
        let own = proofs_host::refused(vault.call_as(&doer.key, verbs::WITNESS, &WitnessArgs { load: shown.clone(), how: UseHow::StepTaken }, home()));
        assert_eq!(own.word, pack_outcome_attribution::words::DOER_JUDGES, "{}", own.why);
        let witnessed: Witnessed = vault.owner(verbs::WITNESS, &WitnessArgs { load: shown, how: UseHow::StepTaken }, home());
        let retract = pack_outcome_attribution::forms::RetractArgs { use_row: witnessed.use_row };
        let own = proofs_host::refused(vault.call_as(&doer.key, verbs::WITNESS_RETRACT, &retract, home()));
        assert_eq!(own.word, pack_outcome_attribution::words::DOER_JUDGES, "{}", own.why);
    });
}

/// Sentence 9 (second half), against the fixture of `skills`: under the floor ONE question goes to the Owners
/// through `tasks.ask`, and nothing is archived; with fewer outcomes than `attribution.retire.after` none goes.
#[test]
fn under_the_floor_one_question_goes_to_the_owners_and_nothing_is_archived() {
    let mut vault = open_with_skills();
    let doer = vault.let_in("Doer", Some(home()));
    let weak = version(b"weak");
    a_try_riding(&mut vault, Some(doer.key), "a try on the weak version", true, |vault, task| {
        ride(vault, task, weak);
    });
    vault.ticks(2);
    let failed = outcomes(&mut vault).remove(0);
    let _: Judged = vault.owner(verbs::LABEL, &LabelArgsFirst { judgment: failed.row, label: OutcomeLabel::SkillDefect }, home());
    let args = RetireArgs { skill: weak, executor: doer.person.into(), work_type: None };
    let asks_before = asks(&mut vault);
    let asked: pack_outcome_attribution::forms::RetireAsked = vault.owner(verbs::RETIRE_PROPOSE, &args, home());
    assert!(!asked.asked, "one outcome is fewer than the five the key asks for");
    assert_eq!(asks(&mut vault), asks_before);
    let set = vault.set(None, keys::RETIRE_AFTER, Value::Int(1));
    assert!(matches!(set, CallAnswer::Done { .. }), "{set:?}");
    let answer = vault.owner_answer(verbs::RETIRE_PROPOSE, &args, home());
    vault.done_or_confirmed(answer, &verbs::RETIRE_PROPOSE);
    assert_eq!(asks(&mut vault), asks_before + 1, "one question to the Owners");
    let again: pack_outcome_attribution::forms::RetireAsked = vault.owner(verbs::RETIRE_PROPOSE, &args, home());
    assert!(!again.asked, "no second question on the same evidence");
    assert_eq!(asks(&mut vault), asks_before + 1, "still one question");
    // A second crossing while the ask is open is the same question (old `skill_reliability/floor.rs`: "Returns the
    // EXISTING proposal while one is open"), even when the evidence grows.
    a_try_riding(&mut vault, Some(doer.key), "a second try on the weak version", true, |vault, task| {
        ride(vault, task, weak);
    });
    vault.ticks(2);
    let second = outcomes(&mut vault).into_iter().find(|outcome| outcome.state == pack_outcome_attribution::forms::OutcomeState::Unclear).expect("the second failure is held unclear");
    let _: Judged = vault.owner(verbs::LABEL, &LabelArgsFirst { judgment: second.row, label: OutcomeLabel::SkillDefect }, home());
    let grown = vault.owner_answer(verbs::RETIRE_PROPOSE, &args, home());
    vault.done_or_confirmed(grown, &verbs::RETIRE_PROPOSE);
    assert_eq!(asks(&mut vault), asks_before + 1, "no second question while the first is open");
    assert!(skills_rows_unchanged(&mut vault), "nothing is archived");
}

/// The asks of `tasks` stored in the vault (entities of `tasks.task` whose role is an ask).
pub fn asks(vault: &mut Vault) -> usize {
    let count = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, row)| key.table == core_pack_api::rows::memory::TABLE_ENTITY && row.kind == Name::new("tasks.task"))
        .filter(|(_, row)| row.read::<core_pack_api::rows::memory::EntityBody>().is_some_and(|entity| entity.fields.get("role").map(String::as_str) == Some("ask")))
        .count();
    vault.reopen();
    count
}

/// No row of the fixture's pack but its loads: this pack calls no archive and holds no power to.
fn skills_rows_unchanged(vault: &mut Vault) -> bool {
    let rows = vault.stored_rows();
    vault.reopen();
    !rows.iter().any(|(_, row)| row.kind.as_str().starts_with("skills.") && row.kind != skills_fixture::LOAD_KIND)
        && !declaration().grant_asked.powers.iter().any(|power| power.as_str() == "skills.archive")
}

/// Sentence 6 (second half), against the fixture of `skills`: the erase of a version's load (the pack `skills` erases a
/// version's loads with the version) takes the witnessed use with this pack switched off; after it no stored row of
/// this pack holds the version's id, and the rank reads the version again as one no run used.
#[test]
fn an_erase_of_a_versions_load_takes_its_use_and_no_row_of_this_pack_names_the_version_after() {
    let mut vault = open_with_skills();
    let doer = vault.let_in("Doer", Some(home()));
    let (used, unseen) = (version(b"used"), version(b"unseen"));
    let mut shown = None;
    a_try_riding(&mut vault, Some(doer.key), "a try on a version", false, |vault, task| shown = Some(ride(vault, task, used)));
    vault.ticks(2);
    let before: RankAnswer = decoded(vault.call_as(&doer.key, FIND, &request(&[used, unseen]), home()), &FIND);
    assert!(ranked(&before, used) > ranked(&before, unseen), "the win counts before the erase: {before:?}");
    // Where the version's id sits before the erase: the use row of this pack.
    let ours = |tables: Vec<String>| tables.into_iter().filter(|table| table.starts_with("attribution.")).collect::<Vec<_>>();
    let needle = [used.to_stored().to_vec(), postcard::to_allocvec(&used).expect("plain data")]
        .into_iter()
        .find(|form| !ours(vault.tables_holding(form)).is_empty())
        .expect("a row of this pack holds the version's id before the erase");
    vault.reopen();
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_outcome_attribution::PACK, vault_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&shown.expect("the try was shown a version"), home());
    assert_eq!(rows_in(&mut vault, &pack_outcome_attribution::kinds::USE), 0, "the use went with its load");
    let left = ours(vault.tables_holding(&needle));
    vault.reopen();
    assert!(left.is_empty(), "no row of this pack holds the version's id: {left:?}");
    done(vault.owner_answer(core_pack::verbs::SWITCH_ON, &pack_outcome_attribution::PACK, vault_place()), &core_pack::verbs::SWITCH_ON);
    vault.ticks(2);
    let after: RankAnswer = decoded(vault.call_as(&doer.key, FIND, &request(&[used, unseen]), home()), &FIND);
    assert_eq!(ranked(&after, used), ranked(&after, unseen), "the version reads as one no run used: {after:?}");
}

/// Two failed tries on `weak` by `doer`, each labelled a skill defect by the Owner; the tasks, in order.
pub fn two_judged_defects(vault: &mut Vault, doer: &KeyHandle, weak: Id) -> Vec<Id> {
    two_judged_defects_at(vault, doer, weak, home())
}

/// As [`two_judged_defects`], with both tries at `place`.
fn two_judged_defects_at(vault: &mut Vault, doer: &KeyHandle, weak: Id, place: Place) -> Vec<Id> {
    let mut tasks = Vec::new();
    for line in ["a first try on the weak version", "a second try on the weak version"] {
        tasks.push(a_try_riding_at(vault, Some(doer.clone()), line, true, place, |vault, task| {
            ride_at(vault, task, weak, place);
        }));
        vault.ticks(2);
        let unclear = outcomes(vault).into_iter().find(|outcome| outcome.state == pack_outcome_attribution::forms::OutcomeState::Unclear).expect("the failure is held unclear");
        let _: Judged = vault.owner(verbs::LABEL, &LabelArgsFirst { judgment: unclear.row, label: OutcomeLabel::SkillDefect }, home());
    }
    tasks
}

/// The HIGH of the second reading (retire.rs 61): the question rests on no judgment row, so the erase of ONE judged
/// try leaves the question's row standing with no erase mark at its key; a propose after it is answered, never
/// refused `memory.row_erased` for that version, executor and type.
#[test]
fn an_erase_of_one_judged_try_leaves_the_question_of_that_version_askable() {
    let mut vault = open_with_skills();
    let doer = vault.let_in("Doer", Some(home()));
    let weak = version(b"weak");
    let tasks = two_judged_defects(&mut vault, &doer.key, weak);
    let set = vault.set(None, keys::RETIRE_AFTER, Value::Int(1));
    assert!(matches!(set, CallAnswer::Done { .. }), "{set:?}");
    let args = RetireArgs { skill: weak, executor: doer.person.into(), work_type: None };
    let asks_before = asks(&mut vault);
    let answer = vault.owner_answer(verbs::RETIRE_PROPOSE, &args, home());
    vault.done_or_confirmed(answer, &verbs::RETIRE_PROPOSE);
    assert_eq!(asks(&mut vault), asks_before + 1, "one question to the Owners");
    vault.erase(&key_of_task(tasks[0]), home());
    assert_eq!(rows_in(&mut vault, &pack_outcome_attribution::kinds::RETIRE), 1, "the question's row stands after the erase of one judged try");
    let again = vault.owner_answer(verbs::RETIRE_PROPOSE, &args, home());
    let again: pack_outcome_attribution::forms::RetireAsked = decoded(again, &verbs::RETIRE_PROPOSE);
    assert!(!again.asked, "the standing question is the one question");
}

/// An admin of the pack at home, let in and given the role by the Owner (the Owner's own question is not held).
fn an_admin(vault: &mut Vault) -> KeyHandle {
    let admin = vault.let_in_agent("Admin", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(admin.person), Some(core_pack_api::decls::grant::roles::ADMIN), &[], core_grant::Reach::At(home()));
    admin.key
}

/// The agent admin's propose, held first as the agent's reversible work (the Owner's yes), then at its
/// `tasks.ask`; that ask climbs checkin's ladder to the Owner (a day passes) and is left open.
fn propose_held_at_the_question(vault: &mut Vault, admin: &KeyHandle, args: &RetireArgs) {
    let CallAnswer::Held { held, .. } = vault.call_as(admin, verbs::RETIRE_PROPOSE, args, home()) else { panic!("the agent's propose is held") };
    vault.answer_the_ask_of(held);
    vault.ticks(8);
    vault.tick_after(86_400_000);
    assert!(!vault.open_asks().is_empty(), "the resumed propose is held at its question, which reaches the Owner");
}

/// The Owner's yes to one open ask, then the ticks: how many questions `tasks.ask` stored, and the words refused.
fn owner_says_yes_to(vault: &mut Vault, ask: &core_gate::core_body::part_b::checkin::OpenAskSeen) -> (usize, Vec<String>) {
    use core_gate::core_body::part_b::checkin::{ANSWER, AnswerArgs};
    let yes = AnswerArgs { ask: ask.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: ask.effect };
    done(vault.owner_answer(ANSWER, &yes, vault_place()), &ANSWER);
    let (receipts, refused) = vault.ticks_and_refusals(8);
    let asked = receipts.iter().filter(|receipt| receipt.verb == pack_tasks::verbs::ASK && receipt.end == core_gate::types::ReceiptEnd::Applied).count();
    let words = receipts.iter().filter_map(|receipt| receipt.word.as_ref().map(|word| word.to_string())).chain(refused.into_iter().map(|refusal| refusal.word.to_string()));
    (asked, words.collect())
}

/// Landing 61 (the second reading's MED at retire.rs 72): two proposes held at once at their `tasks.ask` name the
/// question's row, absent at both asks. Once the first one's yes has put it, the second one's yes runs nothing
/// (`gate.envelope_changed`) and one question stands. (The evidence rows wait for need BIND-CALLER-VIEW.)
#[test]
fn of_two_held_proposes_the_second_yes_runs_nothing_once_the_first_ones_question_stands() {
    let mut vault = open_with_skills();
    let doer = vault.let_in("Doer", Some(home()));
    let weak = version(b"weak");
    two_judged_defects(&mut vault, &doer.key, weak);
    let set = vault.set(None, keys::RETIRE_AFTER, Value::Int(1));
    assert!(matches!(set, CallAnswer::Done { .. }), "{set:?}");
    let args = RetireArgs { skill: weak, executor: doer.person.into(), work_type: None };
    let admin = an_admin(&mut vault);
    propose_held_at_the_question(&mut vault, &admin, &args);
    propose_held_at_the_question(&mut vault, &admin, &args);
    let [first, second] = vault.open_asks().try_into().expect("two open asks, one per question");
    let (asked, _) = owner_says_yes_to(&mut vault, &first);
    assert_eq!(asked, 1, "the first yes asks the question");
    assert_eq!(rows_in(&mut vault, &pack_outcome_attribution::kinds::RETIRE), 1, "the first question stands");
    let (asked, words) = owner_says_yes_to(&mut vault, &second);
    assert!(words.contains(&"gate.envelope_changed".to_string()), "the second yes ran nothing: {words:?}");
    assert_eq!(asked, 0, "one question stands");
}

/// The third reading's MED at retire.rs 124: after the stored ask is withdrawn, an agent admin's re-ask is held at its
/// `tasks.ask` and the Owner's yes asks the new question. Every question's row is absent at its own ask (the next
/// one's key names the ask it follows), so the held call is never refused `gate.named_row_not_seen`.
#[test]
fn an_agents_held_re_ask_after_a_withdrawn_ask_is_asked_and_not_refused_for_its_named_row() {
    let mut vault = open_with_skills();
    let doer = vault.let_in("Doer", Some(home()));
    let weak = version(b"weak");
    two_judged_defects(&mut vault, &doer.key, weak);
    let set = vault.set(None, keys::RETIRE_AFTER, Value::Int(1));
    assert!(matches!(set, CallAnswer::Done { .. }), "{set:?}");
    let args = RetireArgs { skill: weak, executor: doer.person.into(), work_type: None };
    let first: pack_outcome_attribution::forms::RetireAsked = vault.owner(verbs::RETIRE_PROPOSE, &args, home());
    assert!(first.asked);
    let ask = stored_question(&mut vault).ask.expect("the question's row names its ask");
    let withdrawn = vault.owner_answer(pack_tasks::verbs::ASK_WITHDRAW, &pack_tasks::forms::TaskRef { task: ask }, home());
    vault.done_or_confirmed(withdrawn, &pack_tasks::verbs::ASK_WITHDRAW);
    let admin = an_admin(&mut vault);
    propose_held_at_the_question(&mut vault, &admin, &args);
    let [open] = vault.open_asks().try_into().expect("one open ask: the re-ask's question");
    let (asked, words) = owner_says_yes_to(&mut vault, &open);
    assert!(!words.contains(&"gate.named_row_not_seen".to_string()), "the held re-ask is not refused for its named row: {words:?}");
    assert_eq!(asked, 1, "the Owner's yes asks the new question");
    assert_eq!(stored_questions(&mut vault).len(), 2, "the new question stands at its own row");
}

/// Two judged defects of a version under the floor (`attribution.retire.after` 1), and the propose's arguments.
fn under_the_floor() -> (Vault, RetireArgs) {
    let mut vault = open_with_skills();
    let doer = vault.let_in("Doer", Some(home()));
    let weak = version(b"weak");
    two_judged_defects(&mut vault, &doer.key, weak);
    let set = vault.set(None, keys::RETIRE_AFTER, Value::Int(1));
    assert!(matches!(set, CallAnswer::Done { .. }), "{set:?}");
    (vault, RetireArgs { skill: weak, executor: doer.person.into(), work_type: None })
}

/// The stored rows of `kind`, by key.
fn keys_of(vault: &mut Vault, kind: &Name) -> Vec<core_pack_api::rows::store::RowKey> {
    let keys = vault.stored_rows().into_iter().filter(|(key, _)| &key.table == kind).map(|(key, _)| key).collect();
    vault.reopen();
    keys
}

/// Landing 70 (need BIND-CALLER-VIEW): an agent's propose held at its `tasks.ask` names the rows its request is made
/// from, and the ask SHOWS each as this pack's view gave it: every judgment of the evidence and every use that selects
/// it, beside the question's row (absent at its ask).
#[test]
fn an_agents_held_propose_shows_its_judgments_and_their_uses_on_the_ask() {
    let (mut vault, args) = under_the_floor();
    let admin = an_admin(&mut vault);
    propose_held_at_the_question(&mut vault, &admin, &args);
    let [open] = vault.open_asks().try_into().expect("one open ask: the question");
    let judgments = keys_of(&mut vault, &pack_outcome_attribution::kinds::JUDGMENT);
    let uses = keys_of(&mut vault, &pack_outcome_attribution::kinds::USE);
    assert_eq!(judgments.len(), 2, "two judged tries");
    assert!(!uses.is_empty(), "the uses that select them");
    for key in judgments.iter().chain(&uses) {
        let named = open.named.iter().find(|named| &named.key == key).unwrap_or_else(|| panic!("the ask shows {key:?}: {:?}", open.named));
        assert!(named.shown.is_some() && named.through.is_none(), "shown as the pack's own view gave it: {named:?}");
    }
    let question = open.named.iter().find(|named| named.key.table == pack_outcome_attribution::kinds::RETIRE).expect("the question's row is named");
    assert_eq!(question.shown, None, "the question's row is absent at its ask");
}

/// Landing 70: a judgment of the evidence labelled again between the held ask and the Owner's yes: the yes runs no
/// question on evidence that moved.
#[test]
fn a_judgment_labelled_again_between_the_held_ask_and_the_yes_sends_no_question() {
    let (mut vault, args) = under_the_floor();
    let admin = an_admin(&mut vault);
    propose_held_at_the_question(&mut vault, &admin, &args);
    let [open] = vault.open_asks().try_into().expect("one open ask: the question");
    let judgment = keys_of(&mut vault, &pack_outcome_attribution::kinds::JUDGMENT).remove(0);
    let _: Judged = vault.owner(verbs::LABEL, &LabelArgsFirst { judgment, label: OutcomeLabel::Environment }, home());
    let (asked, words) = owner_says_yes_to(&mut vault, &open);
    assert_eq!(asked, 0, "no question goes out on evidence that moved: {words:?}");
    assert!(stored_questions(&mut vault).is_empty(), "no question's row stands");
}

/// Landing 70: a judgment of the evidence withdrawn between the held ask and the Owner's yes: the yes runs no
/// question on evidence that moved.
#[test]
fn a_judgment_withdrawn_between_the_held_ask_and_the_yes_sends_no_question() {
    let (mut vault, args) = under_the_floor();
    let admin = an_admin(&mut vault);
    propose_held_at_the_question(&mut vault, &admin, &args);
    let [open] = vault.open_asks().try_into().expect("one open ask: the question");
    let judgment = keys_of(&mut vault, &pack_outcome_attribution::kinds::JUDGMENT).remove(0);
    let _: Judged = vault.owner(verbs::JUDGE_WITHDRAW, &pack_outcome_attribution::forms::WithdrawArgs { judgment }, home());
    let (asked, words) = owner_says_yes_to(&mut vault, &open);
    assert_eq!(asked, 0, "no question goes out on evidence that moved: {words:?}");
    assert!(stored_questions(&mut vault).is_empty(), "no question's row stands");
}

/// The first reading's MED at retire.rs 60 (one question, and a new one after it is settled): while the stored ask
/// waits no second question goes out; once its asker withdrew it (an ask that settled reads the same way), the next
/// propose asks again and the question's row names the new ask.
#[test]
fn after_the_stored_ask_is_withdrawn_a_new_propose_asks_a_new_question() {
    let mut vault = open_with_skills();
    let doer = vault.let_in("Doer", Some(home()));
    let weak = version(b"weak");
    two_judged_defects(&mut vault, &doer.key, weak);
    let set = vault.set(None, keys::RETIRE_AFTER, Value::Int(1));
    assert!(matches!(set, CallAnswer::Done { .. }), "{set:?}");
    let args = RetireArgs { skill: weak, executor: doer.person.into(), work_type: None };
    let asks_before = asks(&mut vault);
    let asked: pack_outcome_attribution::forms::RetireAsked = vault.owner(verbs::RETIRE_PROPOSE, &args, home());
    assert!(asked.asked);
    let waiting: pack_outcome_attribution::forms::RetireAsked = vault.owner(verbs::RETIRE_PROPOSE, &args, home());
    assert!(!waiting.asked, "no second question while the stored ask waits");
    let ask = stored_question(&mut vault).ask.expect("the question's row names its ask");
    let withdrawn = vault.owner_answer(pack_tasks::verbs::ASK_WITHDRAW, &pack_tasks::forms::TaskRef { task: ask }, home());
    vault.done_or_confirmed(withdrawn, &pack_tasks::verbs::ASK_WITHDRAW);
    let again: pack_outcome_attribution::forms::RetireAsked = vault.owner(verbs::RETIRE_PROPOSE, &args, home());
    assert!(again.asked, "a new question once the stored ask is withdrawn");
    assert_eq!(asks(&mut vault), asks_before + 2);
    assert!(a_row_names_a_new_ask(&mut vault, ask), "a row names the new ask");
}

/// The third reading's HIGH (retire.rs 75): an ask that is GONE is not one that stands. Once the Owner withdrew the
/// stored ask and then archived or erased it, `tasks.get` gives it to nobody; the Owner (an answerer of every such ask)
/// proposes again and the question goes out again.
fn after_the_stored_ask_is_withdrawn_and_gone_the_owner_asks_again(take_away: fn(&mut Vault, Id)) {
    let mut vault = open_with_skills();
    let doer = vault.let_in("Doer", Some(home()));
    let weak = version(b"weak");
    two_judged_defects(&mut vault, &doer.key, weak);
    let set = vault.set(None, keys::RETIRE_AFTER, Value::Int(1));
    assert!(matches!(set, CallAnswer::Done { .. }), "{set:?}");
    let args = RetireArgs { skill: weak, executor: doer.person.into(), work_type: None };
    let first: pack_outcome_attribution::forms::RetireAsked = vault.owner(verbs::RETIRE_PROPOSE, &args, home());
    assert!(first.asked);
    let ask = stored_question(&mut vault).ask.expect("the question's row names its ask");
    let withdrawn = vault.owner_answer(pack_tasks::verbs::ASK_WITHDRAW, &pack_tasks::forms::TaskRef { task: ask }, home());
    vault.done_or_confirmed(withdrawn, &pack_tasks::verbs::ASK_WITHDRAW);
    take_away(&mut vault, ask);
    let asks_before = asks(&mut vault);
    let again: pack_outcome_attribution::forms::RetireAsked = vault.owner(verbs::RETIRE_PROPOSE, &args, home());
    assert!(again.asked, "the Owner's propose asks again once the stored ask is gone");
    assert_eq!(asks(&mut vault), asks_before + 1, "tasks stored the new question");
    assert!(a_row_names_a_new_ask(&mut vault, ask), "a row names the new ask");
}

#[test]
fn after_the_stored_ask_is_withdrawn_and_archived_the_owners_propose_asks_again() {
    after_the_stored_ask_is_withdrawn_and_gone_the_owner_asks_again(|vault, ask| {
        let frame = core_pack_api::ActInput { place: Some(home()), ..frame(&key_of_task(ask)) };
        let archived = vault.call(None, Name::new("memory.archive"), frame, home());
        vault.done_or_confirmed(archived, &Name::new("memory.archive"));
        vault.ticks(2);
    });
}

#[test]
fn after_the_stored_ask_is_withdrawn_and_erased_the_owners_propose_asks_again() {
    after_the_stored_ask_is_withdrawn_and_gone_the_owner_asks_again(|vault, ask| {
        vault.erase(&key_of_task(ask), home());
    });
}

/// The fourth reading's HIGH (retire.rs 91) and the LOW that caused it (retire.rs 63): the question's key holds the
/// call's place, where its row and its ask stand, so a question is found and asked for ITS place: one for home and one
/// for a facet inside home whose own judged tries cross the floor, each asked once. The facet's propose never reads
/// home's standing ask as gone, and home's next question follows home's own ask, not the facet's.
#[test]
fn the_owners_question_at_home_and_at_a_facet_inside_it_is_asked_once_for_each_place_and_follows_its_own_ask() {
    let mut vault = open_with_skills();
    let doer = vault.let_in("Doer", Some(home()));
    let weak = version(b"weak");
    two_judged_defects_at(&mut vault, &doer.key, weak, home());
    two_judged_defects_at(&mut vault, &doer.key, weak, facet());
    let set = vault.set(None, keys::RETIRE_AFTER, Value::Int(1));
    assert!(matches!(set, CallAnswer::Done { .. }), "{set:?}");
    let args = RetireArgs { skill: weak, executor: doer.person.into(), work_type: None };
    let asks_before = asks(&mut vault);
    let at_home: pack_outcome_attribution::forms::RetireAsked = vault.owner(verbs::RETIRE_PROPOSE, &args, home());
    assert!(at_home.asked, "home's question");
    let home_ask = stored_question(&mut vault).ask.expect("the question's row names its ask");
    let at_facet: pack_outcome_attribution::forms::RetireAsked = vault.owner(verbs::RETIRE_PROPOSE, &args, facet());
    assert!(at_facet.asked, "the facet's own question");
    for place in [facet(), home(), facet()] {
        let again: pack_outcome_attribution::forms::RetireAsked = vault.owner(verbs::RETIRE_PROPOSE, &args, place);
        assert!(!again.asked, "each place's question stands: no second one");
    }
    assert_eq!(asks(&mut vault), asks_before + 2, "one question for each place");
    let withdrawn = vault.owner_answer(pack_tasks::verbs::ASK_WITHDRAW, &pack_tasks::forms::TaskRef { task: home_ask }, home());
    vault.done_or_confirmed(withdrawn, &pack_tasks::verbs::ASK_WITHDRAW);
    let next: pack_outcome_attribution::forms::RetireAsked = vault.owner(verbs::RETIRE_PROPOSE, &args, home());
    assert!(next.asked, "home's next question follows home's withdrawn ask, not the facet's standing one");
    let facet_again: pack_outcome_attribution::forms::RetireAsked = vault.owner(verbs::RETIRE_PROPOSE, &args, facet());
    assert!(!facet_again.asked, "the facet's question still stands");
    assert_eq!(asks(&mut vault), asks_before + 3, "tasks stored home's next question only");
}

/// The one question's row.
fn stored_question(vault: &mut Vault) -> pack_outcome_attribution::forms::RetireRow {
    let [row] = stored_questions(vault).try_into().expect("one question's row");
    row
}

/// Every question's row of the pack.
fn stored_questions(vault: &mut Vault) -> Vec<pack_outcome_attribution::forms::RetireRow> {
    let rows: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == pack_outcome_attribution::kinds::RETIRE).collect();
    vault.reopen();
    rows.into_iter().map(|(_, row)| row.read_in_form().expect("the question's row reads")).collect()
}

/// Whether a question's row names an ask other than `old`.
fn a_row_names_a_new_ask(vault: &mut Vault, old: Id) -> bool {
    stored_questions(vault).iter().any(|row| row.ask.is_some_and(|ask| ask != old))
}
