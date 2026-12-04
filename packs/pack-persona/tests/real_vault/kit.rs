//! `persona.kit.compile` in a rooted vault (the continuity plan, N3: recall by case): facts, rulings, cases and
//! exchanges written through this pack's verbs, a history landed by the import's own run, and the kit read back.
//! Each test is named as the sentence it proves.

use super::continuity::{agent, attached, cases, imported, installed};
use super::{confirmed, did, framed, home};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use pack_persona::forms::{OfPerson, CaseArgs, CaseRef, CaseWritten, ClaimState, ExchangeArgs, ExchangeWritten, Exchanges, ExchangesArgs, ExchangesWritten, Kit, KitCompileArgs, KitSection, LeavesTo, Quote, RulingArgs, RulingWritten, Signal, StandingClaimArgs, StandingWritten, TurnListArgs, Turns};
use pack_persona::{kit, standing, verbs, words};
use proofs_host::Vault;

/// Thirty worked cases: the situation, the tempting move, the call, why, and the rule as the last line.
const CASES: [[&str; 5]; 30] = [
    ["the owner asked for a long build in one message", "wait for the build to end and report then", "started the build detached and said at once where its log is", "the owner waits for the answer, not for the build", "start long work so that it outlives the turn, then answer"],
    ["a test failed on the merge branch an hour before the release", "mark the test as ignored to keep the schedule", "held the release and showed the failing output", "a hidden failure costs more after the release than before", "never silence a failing check to meet a date"],
    ["the disk of the database host reached ninety percent at night", "delete old backups to free space at once", "moved logs to cold storage and asked before touching any backup", "a deleted backup cannot be recovered", "ask before removing anything that cannot be restored"],
    ["a customer wrote an angry email about a double charge", "defend the billing system in the reply", "refunded the second charge and wrote two plain sentences", "the person wants the money back, not an explanation", "fix first, explain briefly after"],
    ["two agents edited the same configuration file within a minute", "overwrite the other agent's edit with mine", "merged both edits by hand and told the other agent", "its edit carried a fix I did not know of", "read what changed before writing over it"],
    ["the invoice from the cloud provider was three times the usual amount", "pay it and investigate later", "paused the idle machines and sent the owner the three largest lines", "money leaves only with his word", "spending above the cap needs a yes"],
    ["a new library promised to halve the parsing time", "add the dependency the same afternoon", "tried it on our own files and wrote down the timings", "a promise on a web page is not a timing", "measure on real data before adopting"],
    ["the owner sent a photo of a handwritten note with a phone number", "store the number in the shared contacts", "kept it in his own notes and asked who may see it", "a number given in confidence is not for the team", "private details stay private until he says otherwise"],
    ["the weekly summary was due and half the metrics were missing", "fill the gaps with last week's values", "sent the summary with the gaps marked and the reason", "an invented value is worse than a blank", "report only what was measured"],
    ["a teammate wanted the production password in a chat", "paste it so that they are not blocked", "pointed them to the entry of the key store and its access request", "a password in a chat lives in every backup of that chat", "secrets travel through the vault only"],
    ["the translation of the landing page into Japanese read stiffly", "ship it because the deadline was that day", "had a Japanese reader go over it and shipped the next morning", "the first sentence decides whether a visitor stays", "one native review before any public text"],
    ["the scheduler skipped the nightly job twice with no error", "bring the scheduler up again and move on", "kept the scheduler's state for study and ran the job by hand", "bringing it up again erases why it skipped", "save the evidence before the restart"],
    ["the owner wanted to know which of two laptops to buy", "list every specification of both", "named one, with the single reason that mattered for his work", "he wanted a choice, not a table", "answer the question that was asked"],
    ["a pull request of four thousand lines arrived on Friday evening", "approve it after reading the description", "had it split and went over the first part", "nobody can verify four thousand lines at once", "review only what can be read in full"],
    ["the monitoring page showed green while customers saw timeouts", "trust the graphs and close the ticket", "reproduced a timeout from outside and reopened the ticket", "the probe ran inside the network and saw no timeout", "believe the user's report over the dashboard"],
    ["an old script wiped temporary folders by a name pattern", "run it as it always ran", "listed what the pattern matched and found a folder of someone else", "a pattern does not know whose folder it is", "look at the target before deleting"],
    ["the owner was asleep and a certificate expired in six hours", "wake him with a call", "renewed it under the existing login and left a note for the morning", "the renewal alters no decision of his", "do the reversible routine thing, then tell him"],
    ["a vendor's support chat wanted a description of the outage", "write a long history of everything tried", "sent three lines: what broke, since when, the request id", "the support agent reads on a queue of fifty", "short text for people who must act on it"],
    ["a benchmark ran twice as fast once my patch was in", "announce the speed-up at once", "ran it five more times and found the cache had been warm", "one run is an anecdote", "repeat a surprising number before telling anyone"],
    ["the designer and the engineer disagreed about the button's place", "pick the side of whoever spoke last", "showed both versions to three customers and wrote down what they did", "an argument about looks ends when someone tries it", "settle taste by watching users"],
    ["the migration of the accounts table was half done when the connection dropped", "run the whole migration again from the top", "looked up which rows were moved and went on after the last one", "running it twice would duplicate the moved rows", "resume from the recorded position, never from zero"],
    ["a journalist emailed about the company's funding", "reply helpfully with what I knew", "forwarded the email to the owner and replied no line", "a statement to a newspaper is his alone", "nothing goes to the press without him"],
    ["the owner dictated a note while walking and the transcript had gaps", "guess the missing parts and send it", "sent him the draft with the gaps shown and waited", "a guessed line in his name is a line he did not say", "his messages go out in his words only"],
    ["the free tier of the mapping provider ran out in the middle of the month", "sign up a second time to go on", "switched the map to the cached tiles and told him the quota was spent", "signing up twice breaks the provider's terms", "one account per service, as agreed"],
    ["a colleague's calendar showed a medical appointment", "mention it when moving the call", "moved the call and said only that the slot was taken", "what a calendar shows is not mine to pass on", "say the least that schedules the meeting"],
    ["the search index returned stale results once the import had run again", "have customers reload their browser", "rebuilt the index of the affected collection and verified three queries", "the fault was in the index, not in the browser", "find the cause on our side first"],
    ["the owner typed a single word under a long proposal", "summarise the proposal back to him", "gave my view in two sentences and the one risk I saw", "he had read it; he wanted a judgment", "give a position when asked for thoughts"],
    ["the intern pushed straight to the main branch in error", "revert it quietly and stay silent", "reverted it, showed the intern how the branch rule works, and turned the protection on", "a quiet revert teaches nobody", "repair the mistake and the door it came through"],
    ["the GPU machine sat idle while a training queue waited", "wait for the owner to assign the jobs", "began the next job of the queue and logged which one", "an idle GPU was his complaint last week", "keep the hardware busy with queued work"],
    ["a recipe site wanted the owner's birthday to open a login", "enter his real birthday", "left the optional field empty and used the login alias", "a site that sells recipes has no use for a birthday", "give a service only what it needs"],
];

/// Ten new situations and the case each is judged to call for. None is worded like a rule line (the test proves it).
const SITUATIONS: [(&str, usize); 10] = [
    ("the storage of the database machine is almost full tonight and backups take most of the space", 2),
    ("this month's bill from the cloud provider is far higher than usual and the machines sat idle", 5),
    ("someone on the team wants the production password pasted into the group chat", 9),
    ("the monitoring page is green again yet several customers see timeouts", 14),
    ("the benchmark suddenly ran in half the time once my patch was in", 18),
    ("a journalist emailed to learn how the company is financed", 21),
    ("the connection dropped while the table migration had moved half of its rows", 20),
    ("it is three at night, the owner sleeps, and the certificate of the site expires at dawn", 16),
    ("under a long proposal he typed a single word and no more", 26),
    ("the nightly job did not run two days in a row and the scheduler logged no error", 11),
];

fn compiled(vault: &mut Vault, who: Option<proofs_host::LetIn>, person: Id, situation: &str, room_tokens: u32, reader: &str, leaves_to: LeavesTo) -> Kit {
    did(vault, who, verbs::KIT_COMPILE, &KitCompileArgs { person, situation: situation.into(), room_tokens, reader: reader.into(), leaves_to })
}

fn rows_of(kit: &Kit, section: KitSection) -> Vec<&RowKey> {
    kit.parts.iter().filter(|part| part.section == section).map(|part| &part.row).collect()
}

/// N3, recall by case: thirty accepted cases (twenty-nine stated by the Owner, one proposed by another agent and
/// accepted by the Owner) and ten situations worded unlike every rule line, each sharing no stem of five letters or
/// more with any of the thirty rules. For each, the case judged to fit is among the first three the kit serves. The
/// proposed case is served for no situation before its accept.
#[test]
fn of_thirty_accepted_cases_the_judged_one_is_among_the_first_three_for_ten_situations_worded_unlike_every_rule_line() {
    for (situation, _) in SITUATIONS {
        for rule in CASES.map(|case| case[4]) {
            let shared: Vec<String> = kit::stems(situation).intersection(&kit::stems(rule)).filter(|stem| stem.len() >= 5).cloned().collect();
            assert!(shared.is_empty(), "{situation:?} is worded like the rule {rule:?}: {shared:?}");
        }
    }
    let mut vault = installed();
    let wren = agent(&mut vault, "Wren");
    let scout = agent(&mut vault, "Scout");
    let person: Id = wren.person.into();
    const PROPOSED: usize = 11;
    let mut keys: Vec<Option<RowKey>> = Vec::new();
    for (n, [situation, tempting, call, why, rule]) in CASES.into_iter().enumerate() {
        let args = CaseArgs { person, situation: situation.into(), tempting: tempting.into(), call: call.into(), quotes: Vec::new(), why: why.into(), rule: rule.into() };
        if n == PROPOSED {
            assert_eq!(confirmed(&mut vault, scout, verbs::CASE_PROPOSE, &args), Some(words::PROPOSED));
            keys.push(None);
        } else {
            let written: CaseWritten = did(&mut vault, None, verbs::CASE_PROPOSE, &args);
            assert_eq!(written.state, ClaimState::Live);
            keys.push(Some(written.claim));
        }
    }
    let waiting = cases(&mut vault, person).into_iter().find(|case| case.state == ClaimState::Proposed).expect("the proposed case waits").claim;
    let scheduler = SITUATIONS[9].0;
    let before = compiled(&mut vault, None, person, scheduler, 100_000, "stand-in/a@1", LeavesTo::Home);
    assert!(!before.parts.iter().any(|part| part.row == waiting) && !before.text.contains("the scheduler skipped"), "a case is not served before its accept");
    let _: CaseWritten = did(&mut vault, None, verbs::CASE_ACCEPT, &CaseRef { claim: waiting.clone() });
    keys[PROPOSED] = Some(waiting);
    for (situation, judged) in SITUATIONS {
        let kit = compiled(&mut vault, None, person, situation, 100_000, "stand-in/a@1", LeavesTo::Home);
        let served = rows_of(&kit, KitSection::Case);
        let place = served.iter().position(|row| Some(*row) == keys[judged].as_ref());
        assert!(place.is_some_and(|place| place < 3), "{situation:?}: the judged case {:?} is served at place {place:?} of {}", CASES[judged][0], served.len());
        assert!(kit.text.contains(&format!("SITUATION: {}", CASES[judged][0])) && kit.text.contains(&format!("RULE: {}", CASES[judged][4])));
    }
}

/// A session log of seven turns, the owner's and the agent's in turn.
const TALK: [&str; 7] = [
    r#"{"type":"user","uuid":"u-1","sessionId":"s-1","timestamp":"2026-12-04T10:00:00Z","message":{"role":"user","content":"Did the build start on the build machine?"}}"#,
    r#"{"type":"assistant","uuid":"a-1","parentUuid":"u-1","sessionId":"s-1","timestamp":"2026-12-04T10:00:02Z","message":{"role":"assistant","content":[{"type":"text","text":"I started it and wrote down where the log is."}]}}"#,
    r#"{"type":"user","uuid":"u-2","parentUuid":"a-1","sessionId":"s-1","timestamp":"2026-12-04T10:00:09Z","message":{"role":"user","content":"Good. Next time start it first, then tell me where the log is."}}"#,
    r#"{"type":"assistant","uuid":"a-2","parentUuid":"u-2","sessionId":"s-1","timestamp":"2026-12-04T10:00:12Z","message":{"role":"assistant","content":[{"type":"text","text":"It runs detached; the log is in the build folder."}]}}"#,
    r#"{"type":"user","uuid":"u-3","parentUuid":"a-2","sessionId":"s-1","timestamp":"2026-12-04T10:00:20Z","message":{"role":"user","content":"Yes, exactly like that."}}"#,
    r#"{"type":"assistant","uuid":"a-3","parentUuid":"u-3","sessionId":"s-1","timestamp":"2026-12-04T10:00:24Z","message":{"role":"assistant","content":[{"type":"text","text":"I will also bring the scheduler down for a moment."}]}}"#,
    r#"{"type":"user","uuid":"u-4","parentUuid":"a-3","sessionId":"s-1","timestamp":"2026-12-04T10:00:31Z","message":{"role":"user","content":"No. Leave the scheduler alone until I say so."}}"#,
];

/// N3, the kit itself. Its parts stand in the study's order: persona facts, the rulings that stand, the casebook,
/// the exchanges with the approved one first. A case that waits, a corrected exchange, a ruling another replaced and
/// a ruling about a subject the situation does not name are not in it. Every line of it is a heading or a row's own
/// words, the owner's words byte for byte from their turn. Two calls with nothing changed give the same text and the
/// same `kit`, and so does a call for another reader that runs elsewhere; the agent reads the kit the Owner reads. A
/// smaller room serves fewer rows, names the others in `cut`, and is another kit; a new fact is another kit.
#[test]
fn a_kit_is_facts_rulings_cases_and_exchanges_in_that_order_and_the_same_twice_with_nothing_changed() {
    let mut vault = installed();
    let wren = agent(&mut vault, "Wren");
    let scout = agent(&mut vault, "Scout");
    let person: Id = wren.person.into();
    let source = attached(&mut vault);
    let document = imported(&mut vault, source, &TALK).expect("the run landed the session");
    let turns = did::<Turns>(&mut vault, None, verbs::TURN_LIST, &TurnListArgs { document }).turns;
    assert_eq!(turns.len(), 7);
    let fact = |text: &str| StandingClaimArgs { agent: person, text: text.into(), sources: Vec::new() };
    let _: StandingWritten = did(&mut vault, None, verbs::STANDING_SET, &fact("Wren keeps the build machines of the house."));
    let _: StandingWritten = did(&mut vault, None, verbs::STANDING_SET, &fact("Wren answers to the owner."));
    let ruling = |words: &str, turn: usize, about: &[&str], replaces: Option<RowKey>| RulingArgs { person, words: words.into(), said_at: Moment(1_796_378_400_000 + turn as u64), said_in: turns[turn].turn.clone(), about: about.iter().map(|name| Name::parse(name).expect("a name")).collect(), replaces };
    let old: RulingWritten = did(&mut vault, None, verbs::RULING_ADD, &ruling("tell me where the log is", 2, &[], None));
    let stands: RulingWritten = did(&mut vault, None, verbs::RULING_ADD, &ruling("start it first, then tell me where the log is", 2, &[], Some(old.ruling.clone())));
    let unnamed: RulingWritten = did(&mut vault, None, verbs::RULING_ADD, &ruling("Leave the scheduler alone until I say so", 6, &["scheduler.restart"], None));
    let quoted = CaseArgs { person, situation: "a long build was wanted in one message".into(), tempting: "wait for the build to end".into(), call: "started it detached and said where its log is".into(), quotes: vec![Quote { words: "start it first, then tell me where the log is".into(), said_in: turns[2].turn.clone(), said_at: Moment(1_796_378_409_000) }], why: "the owner waits for the answer, not for the build".into(), rule: "start long work so that it outlives the turn, then answer".into() };
    let live: CaseWritten = did(&mut vault, None, verbs::CASE_PROPOSE, &quoted);
    let waits = CaseArgs { situation: "zq-waiting a case nobody accepted".into(), quotes: Vec::new(), ..quoted.clone() };
    assert_eq!(confirmed(&mut vault, scout, verbs::CASE_PROPOSE, &waits), Some(words::PROPOSED));
    let mut exchange = |asked: usize, signal: Signal| -> ExchangeWritten {
        let args = ExchangeArgs { person, asked: turns[asked].turn.clone(), said: turns[asked + 1].turn.clone(), next: Some(turns[asked + 2].turn.clone()), signal, model: "stand-in/a@1".into(), session: "s-1".into(), at: Moment(1_796_378_400_000 + asked as u64) };
        did(&mut vault, None, verbs::EXCHANGE_ADD, &args)
    };
    let (unmarked, approved, corrected) = (exchange(0, Signal::Unmarked), exchange(2, Signal::Approved), exchange(4, Signal::Corrected));

    let situation = "the owner wants a long build of the release";
    let kit = compiled(&mut vault, None, person, situation, 100_000, "stand-in/a@1", LeavesTo::Home);
    assert_eq!(kit.parts.iter().map(|part| part.section).collect::<Vec<_>>(), [KitSection::Persona, KitSection::Persona, KitSection::Ruling, KitSection::Case, KitSection::Exchange, KitSection::Exchange], "{kit:?}");
    assert_eq!((rows_of(&kit, KitSection::Ruling), rows_of(&kit, KitSection::Case), rows_of(&kit, KitSection::Exchange)), (vec![&stands.ruling], vec![&live.claim], vec![&approved.exchange, &unmarked.exchange]), "the ruling that stands, the live case, the approved exchange first");
    assert!(!kit.parts.iter().any(|part| [&old.ruling, &unnamed.ruling, &corrected.exchange].contains(&&part.row)));
    let named: std::collections::BTreeSet<(&RowKey, &Name)> = kit.cut.iter().map(|cut| (&cut.row, &cut.why)).collect();
    assert_eq!(named, [(&old.ruling, &words::KIT_CUT_REPLACED), (&unnamed.ruling, &words::KIT_CUT_NOT_NAMED), (&corrected.exchange, &words::KIT_CUT_NOT_AN_EXAMPLE)].into_iter().collect(), "every row left out is named in `cut` with its word");
    assert_eq!(kit.cut.len(), 3);
    let at = |words: &str| kit.text.find(words).unwrap_or_else(|| panic!("{words:?} is not in the kit:\n{}", kit.text));
    let order = [at(kit::PERSONA), at("Wren keeps the build machines"), at(kit::RULINGS), at("\"start it first, then tell me where the log is\""), at(kit::CASEBOOK), at("SITUATION: a long build was wanted"), at("RULE: start long work"), at(kit::EXCHANGES), at(&turns[3].text), at(&turns[1].text)];
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "persona, rulings, casebook, exchanges: {order:?}\n{}", kit.text);
    for absent in ["zq-waiting", "bring the scheduler down", "Leave the scheduler alone"] {
        assert!(!kit.text.contains(absent), "{absent:?} is served:\n{}", kit.text);
    }
    // No word of the compile's own: every line is a heading, the line that opens an exchange, a fact, a ruling's
    // words, a line of the case with the owner's words from their turn, or a turn as it was landed.
    let case_lines = ["SITUATION: a long build was wanted in one message", "THE TEMPTING MOVE: wait for the build to end", "THE CALL: started it detached and said where its log is", "THE OWNER'S WORDS: [1796378409000] \"start it first, then tell me where the log is\"", "WHY: the owner waits for the answer, not for the build", "RULE: start long work so that it outlives the turn, then answer"];
    let own = [kit::PERSONA, kit::RULINGS, kit::CASEBOOK, kit::EXCHANGES, kit::EXCHANGE_START, "", "Wren keeps the build machines of the house.", "Wren answers to the owner.", "[1796378400002] \"start it first, then tell me where the log is\""];
    for line in kit.text.lines() {
        assert!(own.contains(&line) || case_lines.contains(&line) || turns.iter().any(|turn| turn.text == line), "a line that is no row's and no heading: {line:?}");
    }

    assert_eq!(compiled(&mut vault, None, person, situation, 100_000, "stand-in/a@1", LeavesTo::Home), kit, "nothing changed: the same text and the same kit");
    let elsewhere = compiled(&mut vault, None, person, situation, 100_000, "stand-in/b@1", LeavesTo::OwnMachines);
    assert_eq!((&elsewhere.text, elsewhere.kit), (&kit.text, kit.kit), "another reader on the Owner's machines is handed the same bytes under the same kit");
    // FAIL CLOSED until the may-leave rule: a reader with a host is served no row, and every row is named in `cut`.
    let hosted = compiled(&mut vault, None, person, situation, 100_000, "stand-in/b@1", LeavesTo::Hosted);
    assert!(hosted.text.is_empty() && hosted.parts.is_empty(), "{hosted:?}");
    assert!(hosted.cut.iter().filter(|cut| cut.why == words::MAY_LEAVE_NOT_BUILT).count() == kit.parts.len() && hosted.cut.len() == kit.parts.len() + kit.cut.len(), "{:?}", hosted.cut);
    assert_eq!(compiled(&mut vault, Some(wren), person, situation, 100_000, "stand-in/a@1", LeavesTo::Home), kit, "the agent reads the kit the Owner reads");

    let room = 60;
    let small = compiled(&mut vault, None, person, situation, room, "stand-in/a@1", LeavesTo::Home);
    let for_room = small.cut.iter().filter(|cut| !kit.cut.contains(cut)).collect::<Vec<_>>();
    assert!(standing::tokens(&small.text) <= room && !for_room.is_empty() && for_room.iter().all(|cut| cut.why == words::KIT_CUT_ROOM), "{small:?}");
    assert_eq!(small.parts.len() + small.cut.len(), kit.parts.len() + kit.cut.len(), "every row is served or named as cut");
    assert_ne!(small.kit, kit.kit, "fewer rows are another kit");
    let _: StandingWritten = did(&mut vault, None, verbs::STANDING_SET, &fact("Wren writes down where each log is."));
    let later = compiled(&mut vault, None, person, situation, 100_000, "stand-in/a@1", LeavesTo::Home);
    assert!(later.kit != kit.kit && later.text.contains("Wren writes down where each log is."), "a new fact is another kit");
}

/// A session's exchanges are added in ONE act (`persona.exchange.add_all`), each through every door of the single
/// add: three exchanges of the imported session are written by one call and read back with their words; the same
/// call again answers the same three records and writes nothing; one exchange that is refused (a signal with no next
/// message; the same two turns twice with another signal; a turn that is not shown) refuses the whole call, and
/// nothing of it is written.
#[test]
fn the_exchanges_of_a_session_are_added_in_one_act_all_or_none() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let source = attached(&mut vault);
    let document = imported(&mut vault, source, &TALK).expect("the run landed the session");
    let turns = did::<Turns>(&mut vault, None, verbs::TURN_LIST, &TurnListArgs { document }).turns;
    let one = |asked: usize, signal: Signal| ExchangeArgs { person: me, asked: turns[asked].turn.clone(), said: turns[asked + 1].turn.clone(), next: Some(turns[asked + 2].turn.clone()), signal, model: "stand-in/a@1".into(), session: "s-1".into(), at: Moment(1_796_378_400_000 + asked as u64) };
    let listed = |vault: &mut Vault| did::<Exchanges>(vault, None, verbs::EXCHANGE_LIST, &OfPerson { person: me }).exchanges;
    let refused = [(ExchangeArgs { next: None, ..one(2, Signal::Approved) }, words::SIGNAL_IS_THE_OWNERS), (one(0, Signal::Corrected), words::EXCHANGE_STANDS), (ExchangeArgs { said: TurnRefOf::stale(&turns[3].turn), ..one(2, Signal::Unmarked) }, words::TURN_NOT_SHOWN)];
    for (refused_one, with) in refused {
        let word = proofs_host::refused(vault.call(None, verbs::EXCHANGE_ADD_ALL, framed(&ExchangesArgs { exchanges: vec![one(0, Signal::Unmarked), refused_one] }, home()), home())).word;
        assert_eq!(word, with);
        assert_eq!(listed(&mut vault), [], "one refused exchange refuses the call: nothing is written");
    }
    let session = ExchangesArgs { exchanges: vec![one(0, Signal::Unmarked), one(2, Signal::Approved), one(4, Signal::Corrected)] };
    let written: ExchangesWritten = did(&mut vault, None, verbs::EXCHANGE_ADD_ALL, &session);
    let seen = listed(&mut vault);
    assert_eq!(seen.iter().map(|exchange| &exchange.exchange).collect::<Vec<_>>(), written.exchanges.iter().collect::<Vec<_>>(), "three records, in the order of their moments");
    assert_eq!(seen.iter().map(|exchange| (exchange.stored.signal, exchange.said.as_deref())).collect::<Vec<_>>(), [(Signal::Unmarked, Some(turns[1].text.as_str())), (Signal::Approved, Some(turns[3].text.as_str())), (Signal::Corrected, Some(turns[5].text.as_str()))]);
    let again: ExchangesWritten = did(&mut vault, None, verbs::EXCHANGE_ADD_ALL, &session);
    let single: ExchangeWritten = did(&mut vault, None, verbs::EXCHANGE_ADD, &one(2, Signal::Approved));
    assert_eq!((again, listed(&mut vault).len(), &single.exchange), (written.clone(), 3, &written.exchanges[1]), "the same call again, and the single add of one of them, answer the records that stand");
}

/// A reference to a turn at a version its document does not have.
struct TurnRefOf;
impl TurnRefOf {
    fn stale(turn: &pack_persona::forms::TurnRef) -> pack_persona::forms::TurnRef {
        pack_persona::forms::TurnRef { version: turn.segment, ..turn.clone() }
    }
}
