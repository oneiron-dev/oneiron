//! The declaration and the pure parts on their own.

use crate::declaration;

/// The order of the queued proposals under holds on symbols (the brief's MQ-I4 and its gate's third sentence, on
/// values): a hold orders and refuses nobody.
mod order {
    use crate::body::order::{order};
    use crate::forms::{HoldRow, ProposalRow, ProposalState};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::scope::Moment;

    const TEST: Purpose = Purpose::new("queue.unit_test");

    fn id(kind: &str, n: u8) -> Id {
        Id::of(TEST, &[kind.as_bytes(), &[n]])
    }

    /// The symbols as `queue.enter` and `queue.hold.declare` store them: sorted, none twice.
    fn stored(symbols: &[u8]) -> Vec<Id> {
        let mut ids: Vec<Id> = symbols.iter().map(|symbol| id("symbol", *symbol)).collect();
        ids.sort();
        ids.dedup();
        ids
    }

    fn proposal(n: u8, entered_at: u64, by_try: Option<u8>, symbols: &[u8]) -> ProposalRow {
        ProposalRow {
            proposal: id("proposal", n),
            repository: id("repository", 0),
            change: id("change", n),
            base: id("commit", 0),
            files: Vec::new(),
            symbols: stored(symbols),
            made_by_try: by_try.map(|n| id("try", n)),
            entered_by: id("person", 0),
            entered_at: Moment(entered_at),
            state: ProposalState::Queued,
            batch: None,
            returned_with: None,
            held_for: Vec::new(),
        }
    }

    fn hold(by_try: u8, declared_at: u64, symbols: &[u8]) -> HoldRow {
        HoldRow { repository: id("repository", 0), held_by_try: id("try", by_try), symbols: stored(symbols), declared_at: Moment(declared_at), ends_at: Moment(u64::MAX), held: true, task: None }
    }

    #[test]
    fn two_tries_hold_symbols_that_overlap_the_second_proposal_is_ordered_behind_the_first_and_neither_is_refused() {
        // The second try's change entered first; the first try holds a symbol it names.
        let (first, second) = (proposal(1, 20, Some(1), &[7]), proposal(2, 10, Some(2), &[7, 8]));
        let holds = [hold(1, 5, &[7]), hold(2, 6, &[8])];
        let ordered = order(vec![second.clone(), first.clone()], &holds, &[]);
        assert_eq!(ordered.staged, vec![first.clone(), second.clone()], "behind the holder's change, though it entered earlier");
        assert!(ordered.waiting.is_empty(), "neither is refused and neither waits");
        // When the first try's hold is gone, the order is worked out again: by the moment each entered.
        assert_eq!(order(vec![first.clone(), second.clone()], &holds[1..], &[]).staged, vec![second.clone(), first]);
        // While the holder has queued no change, the proposal waits behind the hold; it is not refused.
        let alone = order(vec![second.clone()], &holds, &[]);
        assert_eq!((alone.staged, alone.waiting), (Vec::new(), vec![second.proposal]));
        // Once a change of the holding try was staged or landed, it is in front: the proposal waits no longer.
        let behind = order(vec![second.clone()], &holds, &[id("try", 1)]);
        assert_eq!((behind.staged, behind.waiting), (vec![second.clone()], Vec::new()));
    }
}

/// The agreement of a batch's paths (the old invariants MQ-I3, MQ-I5, MQ-I6): all must pass, in any order; a
/// missing verdict holds by name and is no red verdict; could not run and no verdict are no pass; a verdict stands
/// for a check only when it is bound to the same tree, item, phase and inputs.
mod checks {
    use crate::checks::{BoundVerdict, OwedCheck, PathsAgree, all_paths_pass, verdict_for};
    use crate::forms::{CheckOutcome, CheckPhase};
    use crate::staging::speculative_masks;
    use core_pack_api::base::fingerprint::{Id, Purpose};

    const TEST: Purpose = Purpose::new("queue.unit_test");

    fn id(kind: &str, n: u64) -> Id {
        Id::of(TEST, &[kind.as_bytes(), &n.to_le_bytes()])
    }

    /// One fast check `unit` owed on every staged path of a batch of `count`.
    fn owed(count: usize) -> Vec<OwedCheck> {
        speculative_masks(count, 6).into_iter().map(|mask| OwedCheck { mask, tree: id("tree", mask), item: "checker:unit".to_owned(), phase: CheckPhase::Fast, inputs: id("inputs", mask) }).collect()
    }

    fn verdict(check: &OwedCheck, outcome: CheckOutcome) -> BoundVerdict {
        BoundVerdict { verdict: id("verdict", check.mask), tree: check.tree, item: check.item.clone(), phase: check.phase, inputs: check.inputs, outcome, stands: true }
    }

    fn agree(count: usize, owed: &[OwedCheck], verdicts: &[BoundVerdict]) -> PathsAgree {
        all_paths_pass(count, 6, &speculative_masks(count, 6), owed, verdicts)
    }

    #[test]
    fn a_missing_verdict_holds_by_name_and_only_a_verdict_bound_to_the_same_tree_item_phase_and_inputs_stands_for_a_check() {
        let owed = owed(2);
        let all: Vec<BoundVerdict> = owed.iter().map(|check| verdict(check, CheckOutcome::Pass)).collect();
        assert_eq!(agree(2, &owed, &all), PathsAgree::AllPass);
        assert_eq!(agree(2, &owed, &all[..2]), PathsAgree::Waiting { missing: vec![owed[2].clone()] }, "a missing verdict is named, and it is no red verdict");
        let unbound: Vec<Box<dyn Fn(&mut BoundVerdict)>> = vec![
            Box::new(|v| v.tree = id("tree", 99)),
            Box::new(|v| v.item = "checker:other".to_owned()),
            Box::new(|v| v.phase = CheckPhase::Slow),
            Box::new(|v| v.inputs = id("inputs", 99)),
            Box::new(|v| v.stands = false),
        ];
        for change in unbound {
            let mut other = all.clone();
            change(&mut other[2]);
            assert!(verdict_for(&owed[2], &other).is_none());
            assert_eq!(agree(2, &owed, &other), PathsAgree::Waiting { missing: vec![owed[2].clone()] });
        }
        // A path that is not staged yet is no agreement, whatever passed.
        assert_eq!(all_paths_pass(2, 6, &[1, 2], &owed[..2], &all[..2]), PathsAgree::Waiting { missing: Vec::new() });
    }

    /// One failure is red; a check that could not run, or gave no verdict, is never a pass.
    #[test]
    fn all_paths_agree_only_when_every_check_passed() {
        let owed = owed(2);
        let with = |last| {
            let mut all: Vec<BoundVerdict> = owed.iter().map(|check| verdict(check, CheckOutcome::Pass)).collect();
            *all.last_mut().unwrap() = verdict(owed.last().unwrap(), last);
            agree(2, &owed, &all)
        };
        assert_eq!(with(CheckOutcome::Pass), PathsAgree::AllPass);
        assert!(matches!(with(CheckOutcome::Fail), PathsAgree::Red { .. }));
        for unjudged in [CheckOutcome::CouldNotRun, CheckOutcome::NoVerdict] {
            assert!(matches!(with(unjudged), PathsAgree::NotJudged { .. }));
        }
    }
}

/// The order of commits the queue's two pointers are read by: batches in the order they were formed, and the
/// batches of one split request (formed in one act, at one moment) in the order of their links.
mod commit_order {
    use crate::body::step::newest_landed;
    use crate::forms::{BatchRow, BatchState};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::scope::Moment;

    const TEST: Purpose = Purpose::new("queue.unit_test");

    fn id(kind: &str, n: u8) -> Id {
        Id::of(TEST, &[kind.as_bytes(), &[n]])
    }

    fn batch(n: u8, formed_at: u64, follows: Option<u8>, state: BatchState) -> BatchRow {
        BatchRow { batch: id("batch", n), repository: id("repository", 0), base: id("commit", 0), proposals: Vec::new(), paths: Vec::new(), state, follows: follows.map(|n| id("batch", n)), landed: Some(id("landed", n)), landed_through: 0, decisions: Vec::new(), quarantine: None, survivors: None, formed_at: Moment(formed_at), owes: Default::default(), moving: None }
    }

    #[test]
    fn of_two_batches_formed_in_one_act_the_one_that_follows_the_other_is_the_newer_head_whatever_their_ids() {
        // Every pair of ids: the follower's landed commit is the head, never the batch whose id sorts last.
        for (first, second) in [(1_u8, 2_u8), (2, 1), (7, 3), (3, 7)] {
            let batches = vec![batch(second, 10, Some(first), BatchState::Green), batch(first, 10, None, BatchState::Green)];
            assert_eq!(newest_landed(&batches, &[BatchState::Landed, BatchState::Green]), Some(id("landed", second)));
            let mut turned = batches.clone();
            turned.reverse();
            assert_eq!(newest_landed(&turned, &[BatchState::Green]), Some(id("landed", second)), "the same rows give the same answer");
        }
        // A batch formed later is newer than both; a batch that is not landed or green names no head.
        let later = vec![batch(1, 10, None, BatchState::Green), batch(2, 10, Some(1), BatchState::Landed), batch(0, 11, None, BatchState::RolledBack)];
        assert_eq!(newest_landed(&later, &[BatchState::Landed, BatchState::Green]), Some(id("landed", 2)));
        assert_eq!(newest_landed(&later, &[BatchState::Green]), Some(id("landed", 1)), "green is not the landed head");
        assert_eq!(newest_landed(&later[2..], &[BatchState::Landed, BatchState::Green]), None);
    }
}

fn undo_of_withdraw(d: &core_pack_api::Declaration) -> Option<core_pack_api::Undo> {
    match &d.verbs.iter().find(|verb| verb.name == crate::verbs::WITHDRAW).expect("declared").access {
        core_pack_api::Access::Write { undo, .. } => Some(undo.clone()),
        core_pack_api::Access::Read => None,
    }
}

/// What the declaration says of itself, as a second reader asks it: one risky key, every verb called at the
/// repository's project, the work's entry only the core's, nothing declared that no code ends in.
#[test]
fn the_declaration_has_one_risky_key_calls_every_verb_at_the_input_place_and_keeps_the_works_entry_to_the_core() {
    use crate::{WORK_STEP, keys, port, verbs, words};
    use core_pack_api::{Access, Callers, PlaceFrom, Undo};
    let d = declaration();
    let risky: Vec<_> = d.keys.iter().filter(|key| !key.set_by.is_normal()).map(|key| key.name.clone()).collect();
    assert_eq!(risky, vec![keys::CHECK_NETWORK], "the network of a repository's own command is the one risky key");
    assert_eq!(
        d.keys.len(),
        16,
        "the key `queue.hold.lasts` is gone, for a hold's caller hands its time; \
         `queue.review.filler` names the review's filler; \
         `queue.speculation.window_max` stands where a ceiling in code did"
    );
    let jobs = [crate::jobs::HOLD_ENDS, crate::jobs::TRY_ENDS, crate::jobs::STEP_DUE];
    assert!(d.verbs.iter().filter(|verb| !jobs.contains(&verb.name)).all(|verb| verb.place == PlaceFrom::Input), "every verb a caller calls is called at the repository's project");
    assert!(d.jobs.iter().map(|job| &job.name).eq(jobs.iter()) && jobs.iter().all(|job| d.grant_asked.powers.contains(job)), "two jobs under the pack's Grant: a hold's end, fired at the hold's own place, and the one entry that hears");
    // The Grant the pack asks for itself names the read a filler makes inside the queue's own check, and the read
    // that proves who holds a try.
    assert!(d.grant_asked.powers.contains(&verbs::CONTRACT_OUTPUT) && d.grant_asked.powers.contains(&crate::leaned::TASKS_GET));
    assert_eq!(undo_of_withdraw(&d), Some(Undo::Unstated), "a withdrawn change a batch listed is not queued again by any verb");
    let undo_of = |name: &core_pack_api::base::register::Name| match &d.verbs.iter().find(|verb| &verb.name == name).expect("declared").access {
        Access::Write { undo, .. } => Some(undo.clone()),
        Access::Read => None,
    };
    let step = d.verbs.iter().find(|verb| verb.name == verbs::STEP).expect("the work's entry");
    assert_eq!((step.callers.clone(), undo_of(&verbs::STEP)), (Callers::CoreOnly, Some(Undo::Unstated)));
    assert_eq!(d.work.iter().map(|work| (work.name.clone(), work.tried_again_on.iter().map(|word| word.to_string()).collect::<Vec<_>>())).collect::<Vec<_>>(), vec![(WORK_STEP, vec![]), (crate::WORK_MOVE, vec!["gate.work_entry_guarded".to_owned()])], "a held move of a pointer is found again by the same work's next try");
    let a_move = d.verbs.iter().find(|verb| verb.name == verbs::MOVE).expect("the entry of a pointer's move");
    assert_eq!((a_move.callers.clone(), undo_of(&verbs::MOVE)), (Callers::CoreOnly, Some(Undo::Unstated)));
    assert!(d.grant_asked.powers.contains(&verbs::STEP) && d.grant_asked.powers.contains(&verbs::MOVE), "the pack asks for its own work's entries");
    // The landing by hand and the step by hand name the one verb that takes a landing back.
    for landing in [verbs::DRIVE, verbs::LAND_REVIEWED] {
        assert_eq!(undo_of(&landing), Some(Undo::ByVerb { verb: verbs::DRIVE }));
    }
    assert_eq!(undo_of(&verbs::STATUS), None, "the status is a read");
    assert_eq!(d.ports_offered.iter().map(|port| (port.name.clone(), port.operations.len())).collect::<Vec<_>>(), vec![(port::CHECK, 1)]);
    assert!(d.hears == vec![crate::leaned::TASKS_RESULT, crate::leaned::TASKS_REPORT] && d.hooks.is_empty() && d.requests.shapes.is_empty(), "it hears the results and the reports of the pack tasks (a give-back is a report); no hook, no outside request");
    assert!(d.words.error_words.contains(&words::RED) && d.words.error_words.contains(&words::WIDTH_OVER_CEILING));
    // The Member's preset is the design's: a member enters a change and reads the queue, and nothing else.
    let presets: Vec<_> = d.words.role_presets.iter().map(|preset| (preset.role.clone(), preset.powers.clone())).collect();
    assert_eq!(presets, vec![(core_pack_api::decls::grant::roles::MEMBER, vec![verbs::ENTER, verbs::WITHDRAW, verbs::STATUS, verbs::CONTRACT_OUTPUT])]);
}

/// `share_one` (the symbols of a change against those of a hold; the files of two changes) walks both lists once:
/// it answers what a search of one list for each item of the other answers, and compares at most as often as both
/// lists are long. A search inside the loop would compare 65,536 times 65,536 times for two long lists.
mod share_one {
    use crate::body::order::share_one;
    use std::cell::Cell;
    use std::cmp::Ordering;

    thread_local! {
        static COMPARED: Cell<usize> = const { Cell::new(0) };
    }

    #[derive(PartialEq, Eq)]
    struct Counted(u32);

    impl PartialOrd for Counted {
        fn partial_cmp(&self, other: &Counted) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }

    impl Ord for Counted {
        fn cmp(&self, other: &Counted) -> Ordering {
            COMPARED.with(|count| count.set(count.get() + 1));
            self.0.cmp(&other.0)
        }
    }

    #[test]
    fn two_lists_at_the_ceiling_that_share_nothing_are_compared_once_each_and_not_one_against_every_other() {
        let ceiling = 65_536_u32;
        let evens: Vec<Counted> = (0..ceiling).map(|n| Counted(2 * n)).collect();
        let odds: Vec<Counted> = (0..ceiling).map(|n| Counted(2 * n + 1)).collect();
        COMPARED.with(|count| count.set(0));
        assert!(!share_one(&evens, &odds));
        let compared = COMPARED.with(Cell::get);
        assert!(compared <= 2 * ceiling as usize, "{compared} comparisons for two lists of {ceiling}");
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.3.0 a64c2f573d0eee111e5e4cdf4188b394ab9170d574353f55c101ecf995b55860");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

mod land_reviewed_by_a_nested_body {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::grant::{GrantBasis, GrantId, Holder};
    use core_pack_api::rows::memory::MemoryCalls;
    use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
    use core_pack_api::rows::store::{BlobHash, ByteRange, Row, RowKey, View};
    use core_pack_api::{ActContext, ActInput, BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall};
    use crate::{body, verbs, words};
    use crate::forms::ProposalRef;

    const TEST: Purpose = Purpose::new("queue.test.nested");

    fn test_id(text: &str) -> Id {
        Id::of(TEST, &[text.as_bytes()])
    }

    struct EmptyView;

    impl View for EmptyView {
        fn get(&self, _: &RowKey) -> Option<Row> {
            None
        }
        fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
            Vec::new()
        }
        fn seq(&self) -> u64 {
            0
        }
    }

    /// A core whose call came from the Gate's door or from another body, with the Owner access named.
    struct TestCore {
        nested: bool,
        access: GrantBasis,
    }

    impl CoreCalls for TestCore {
        fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
            InnerCall::Refused(Refusal::new(Name::new("test.no_call"), format!("no verb {verb} in this test")))
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
        fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            PortAnswer::Refused(Refusal::new(Name::new("test.no_call"), format!("no port {} in this test", call.port)))
        }
        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            Err(Refusal::new(Name::new("test.no_call"), "no bytes in this test"))
        }
        fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(Name::new("test.no_call"), "no bytes in this test"))
        }
        fn memory(&self) -> &dyn MemoryCalls {
            unreachable!("this check reaches no Memory move")
        }
        fn owners(&self) -> Result<Vec<Id>, Refusal> {
            Ok(Vec::new())
        }
        fn called_by_a_body(&self) -> bool {
            self.nested
        }
        fn grant_basis(&self) -> GrantBasis {
            self.access.clone()
        }
    }

    fn context(actor: Id, place: Place) -> ActContext {
        let holder = Holder::person(actor);
        ActContext { actor: holder, for_whom: holder, place, settings: Default::default(), at: Moment(1), act: test_id("act"), scope: ScopeValue::nothing(actor, Moment(1)) }
    }

    // Another body's nested call must not land in a person's name.
    #[test]
    fn a_body_nested_in_a_persons_act_cannot_land_a_reviewed_change() {
        let place = Place::whole_world(test_id("world"));
        let cx = context(test_id("person"), place);
        let asked = ProposalRef { repository: test_id("repository"), proposal: test_id("proposal") };
        let frame = ActInput { place: Some(place), args: postcard::to_allocvec(&asked).expect("plain data"), ..ActInput::default() }.encode();
        let nested = TestCore { nested: true, access: GrantBasis::Owner { grant: GrantId(test_id("grant")) } };
        let refused = body().call(&verbs::LAND_REVIEWED, &cx, &EmptyView, &frame, &nested).unwrap_err();
        assert_eq!(refused.word, words::NOT_READY, "{}", refused.why);
        let direct = TestCore { nested: false, access: GrantBasis::Owner { grant: GrantId(test_id("grant")) } };
        let through = body().call(&verbs::LAND_REVIEWED, &cx, &EmptyView, &frame, &direct).unwrap_err();
        assert_eq!(through.word, words::NO_SUCH_ROW, "a person's own call goes past this check to the repository: {}", through.why);
    }
}
