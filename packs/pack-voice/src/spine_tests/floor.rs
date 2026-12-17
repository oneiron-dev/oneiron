//! Doors of the spine on the bench of `spine_tests`: the floor: cuts, stops, holds and who can hear.

use super::*;

#[test]
fn speech_held_for_the_cut_hold_with_a_word_stops_the_player_and_the_agents_turn_holds_only_what_was_played() {
    let mut call = Call::new(Script::default());
    call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(30));
    call.part(0, start());
    call.part(1_000, utterance(500));
    call.script.made.borrow_mut().clear();
    // The first clause was played whole and a part of the second, then the person cuts in.
    assert_eq!(call.part(1_500, PartIn::Played { epoch: 1, samples: samples_of(FIRST) + 7 }), (Vec::new(), None));
    assert_eq!(call.part(2_000, speaking("")), (Vec::new(), None), "speech starts: nothing yet");
    let (parts, word) = call.part(2_130, speaking("wait stop"));
    assert_eq!(parts, [PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_SPEAKER }]);
    assert_eq!(word, Some(receipt_words::CUT_BY_SPEAKER), "the receipt ends in the cut's word");
    // The cut waited on nothing: the person's turn is written at once. What the person HEARD waits for the
    // player's acknowledgement of the stop (FIX 4899), which names the samples it played.
    assert_eq!(call.made(), [turn("what is the plan", TurnEnd::Complete)]);
    assert_eq!(call.part(2_200, PartIn::Played { epoch: 1, samples: samples_of(FIRST) + 9 }), (Vec::new(), None));
    assert_eq!(call.made()[1..], [turn(FIRST.trim(), TurnEnd::Incomplete)], "the agent's turn holds what was PLAYED, marked incomplete");
    // Late parts of the retired reply change nothing, wherever they arrive (VOICE-I3): a second count, a drain,
    // a failed player.
    assert_eq!(call.part(2_250, PartIn::Played { epoch: 1, samples: 1_000_000 }), (Vec::new(), None));
    assert_eq!(call.part(2_300, PartIn::Drained { epoch: 1 }), (Vec::new(), None));
    assert_eq!(call.part(2_400, PartIn::OutputFailed { epoch: 1 }), (Vec::new(), None));
    assert_eq!(call.made().len(), 2, "each turn is written once");
    // The next reply's model is told what the person heard of the reply before.
    call.part(3_000, utterance(500));
    let made = call.made();
    let Made::Reply { messages } = &made[3] else { panic!("{made:?}") };
    assert_eq!(messages[0].0, Role::System);
    assert!(messages[0].1.starts_with("What the person heard of the answer above") && messages[0].1.contains("1 of the 2 sentences"), "{}", messages[0].1);
    assert_eq!(messages[1], (Role::User, "what is the plan".to_string()));
}

#[test]
fn a_stop_the_player_never_acknowledges_settles_on_the_count_it_reported_before_when_the_call_ends() {
    // FIX 4899 of the old speech driver: a count reported BEFORE the stop stands when no acknowledgement follows;
    // the end of the call settles it. (With no count at all nothing is recorded as said: the test of reading
    // line 9, above.)
    let mut call = Call::answering(Script::default());
    call.part(1_500, PartIn::Played { epoch: 1, samples: samples_of(FIRST) });
    call.part(2_000, speaking(""));
    call.part(2_700, speaking(""));
    let (parts, word) = call.part(3_000, PartIn::HangUp);
    assert_eq!((parts, word), (vec![PartOut::Ended], Some(receipt_words::ENDED)));
    assert_eq!(call.made(), [turn("what is the plan", TurnEnd::Complete), turn(FIRST, TurnEnd::Incomplete)]);
}

#[test]
fn a_listeners_sound_of_any_length_changes_nothing() {
    // VOICE-I5, and the brief's reading of the sustained hold (CHOICE[VOICE-sustained]).
    let mut call = Call::answering(Script { heard: vec!["what is the plan", "yeah yeah"], ..Script::default() });
    for (at, words) in [(2_000, "mm"), (2_130, "mm-hmm"), (2_700, "mm-hmm"), (9_000, "mm-hmm yeah")] {
        assert_eq!(call.part(at, speaking(words)), (Vec::new(), None), "at {at} ms");
    }
    // An utterance of three seconds whose words are a listener's sound: it is told, and nothing else follows.
    let (parts, word) = call.part(12_000, utterance(3_000));
    assert_eq!((parts, word), (vec![PartOut::Heard { text: "yeah yeah".into() }], None));
    assert_eq!(call.made(), [Made::Hear { wav_bytes: 44 + RATE as usize * 2 * 3 }], "no reply, no speech, no turn");
    // The reply still plays: its drain ends it whole.
    call.part(13_000, PartIn::Drained { epoch: 1 });
    assert!(matches!(call.made().last(), Some(Made::Turn { end: TurnEnd::Complete, .. })));
}

#[test]
fn speech_held_for_the_sustained_hold_takes_the_floor_with_no_clear_word() {
    let mut call = Call::answering(Script::default());
    assert_eq!(call.part(2_000, speaking("")), (Vec::new(), None));
    assert_eq!(call.part(2_599, speaking("")), (Vec::new(), None), "one millisecond short of voice.cut.sustained");
    assert_eq!(call.part(2_600, speaking("")).0, [PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_SPEAKER }]);
    assert_eq!(call.part(2_900, speaking("")), (Vec::new(), None), "one cut for one run of speech");
}

#[test]
fn someone_who_enters_during_a_reply_stops_it_and_the_receipt_ends_in_the_roster_word() {
    let guest = [Audience::Contact(id("guest"))];
    let mut call = Call::answering(Script::default());
    let (parts, word) = call.part_heard_by(2_000, PartIn::Roster, &guest).unwrap();
    assert_eq!(parts, [PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_ROSTER_CHANGED }]);
    assert_eq!(word, Some(receipt_words::CUT_ROSTER_CHANGED));
    // The next reply is made for the new audience: what was said to the old one is not carried into it.
    call.script.made.borrow_mut().clear();
    call.part_heard_by(3_000, utterance(500), &guest).unwrap();
    let made = call.made();
    assert!(made.contains(&Made::Reply { messages: vec![(Role::User, "what is the plan".into())] }), "{made:?}");
    // The same roster again changes nothing; the guest leaving is a change too.
    assert_eq!(call.part_heard_by(3_100, PartIn::Roster, &guest).unwrap(), (Vec::new(), None));
    // (A stop retires its reply's number, so the reply after the cut of reply 1 is reply 3.)
    assert_eq!(call.part(3_200, PartIn::Roster).0, [PartOut::StopPlaying { epoch: 3, word: receipt_words::CUT_ROSTER_CHANGED }]);
}

#[test]
fn a_cut_hold_outside_100_to_150_ms_is_refused_and_the_refusal_names_the_key() {
    let mut call = Call::started(Script::default());
    call.settings.insert(keys::CUT_HOLD, Value::Int(99));
    let refusal = call.part_heard_by(1_000, speaking(""), &[]).unwrap_err();
    assert_eq!(refusal.word, words::SETTING_REFUSED);
    assert!(refusal.why.contains("voice.cut.hold") && refusal.why.contains("100 to 150"), "{refusal}");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    // VOICE-I3 and "one floor" over any order of parts: nothing of a stopped reply is given out after its stop, a
    // stop names the reply that plays, a new reply starts only when none plays, every part is taken, and the state
    // a caller carries is the sound not heard yet and a small rest that does not grow with the call.
    #[test]
    fn whatever_parts_arrive_a_stopped_reply_gives_no_more_sound_and_one_reply_plays_at_a_time(steps in prop::collection::vec((0_u8..10, 1_u64..700, 0_usize..4), 1..48)) {
        let heard = vec!["what is the plan", "yeah", "no stop that", "mm-hmm", "and then what"];
        let mut call = Call::started(Script { heard, ..Script::default() });
        let guests = [Audience::Contact(id("guest-a")), Audience::Person(id("guest-b"))];
        let (mut at_ms, mut plays, mut newest, mut stopped, mut unheard) = (0_u64, None::<u64>, 0_u64, BTreeSet::new(), 0_usize);
        for (kind, later, pick) in steps {
            at_ms += later;
            let said = ["", "wait", "mm-hmm", "no stop that"][pick];
            let mut audience: &[Audience] = &[];
            let part = match kind {
                0 | 1 => PartIn::Sound { pcm: vec![0; later as usize * 32], stopped: true },
                2 => PartIn::Sound { pcm: vec![0; later as usize * 32], stopped: false },
                3 | 4 => speaking(said),
                5 => PartIn::Speaking { speaking: false, words: String::new() },
                6 => PartIn::Played { epoch: newest.saturating_sub(pick as u64 % 2), samples: later * 97 },
                7 => PartIn::Drained { epoch: newest.saturating_sub(pick as u64 % 2) },
                8 => {
                    audience = &guests[..pick.min(2)];
                    PartIn::Roster
                }
                _ => PartIn::OutputFailed { epoch: newest },
            };
            let sound = if let PartIn::Sound { pcm, .. } = &part { pcm.len() } else { 0 };
            let drains = matches!(part, PartIn::Drained { epoch } if Some(epoch) == plays);
            let ends_an_utterance = matches!(part, PartIn::Sound { stopped: true, .. });
            let keeps_roster = !matches!(part, PartIn::Roster);
            // A part that does not change the roster is heard by the roster of the part before it.
            let audience: Vec<Audience> = if keeps_roster { call.roster.clone() } else { audience.to_vec() };
            let (mut parts, _) = call.part_heard_by(at_ms, part, &audience).expect("every part of a live call is taken");
            // A part that told a stop leaves the reply to its words for the part sent next: the caller sends it.
            if let Some(PartOut::NotDone { word, .. }) = parts.last().filter(|out| matches!(out, PartOut::NotDone { word, .. } if *word == words::LEFT_FOR_THE_NEXT_PART)) {
                prop_assert_eq!(word, &words::LEFT_FOR_THE_NEXT_PART);
                parts.pop();
                parts.extend(call.part_heard_by(at_ms, PartIn::Sound { pcm: Vec::new(), stopped: true }, &audience).expect("the part sent next is taken").0);
            }
            call.roster = audience;
            if drains {
                plays = None;
            }
            for out in parts {
                match out {
                    PartOut::StopPlaying { epoch, .. } => {
                        prop_assert_eq!(Some(epoch), plays, "a stop names the reply that plays");
                        stopped.insert(epoch);
                        plays = None;
                    }
                    PartOut::Sound { epoch, .. } | PartOut::ReplyRendered { epoch } => {
                        prop_assert!(!stopped.contains(&epoch), "sound of the stopped reply {epoch}");
                        prop_assert!(epoch >= newest && (epoch == newest || plays.is_none()), "reply {epoch} starts while reply {plays:?} plays");
                        (plays, newest) = (Some(epoch), epoch);
                    }
                    PartOut::Heard { .. } => {}
                    PartOut::Ended => prop_assert!(false, "nobody hung up"),
                    PartOut::NotDone { word, why } => prop_assert!(false, "no nested call is refused here: {word} {why}"),
                    PartOut::TranscriptionAnnounced => prop_assert!(false, "announced later"),
                }
            }
            // The state carries the sound of an utterance that has not ended (the caller chose to hand it in before
            // its end) and, beside it, a small rest that does not grow with the call.
            unheard = if ends_an_utterance { 0 } else { unheard + sound };
            let carried = call.state.as_ref().map_or(0, Vec::len);
            prop_assert!(carried < unheard + 2_000, "the state is {carried} bytes with {unheard} bytes of sound not heard yet");
        }
    }
}

// Reading line 3: the sound of a reply is released clause by clause, and only while the roster is the one the
// reply was made for. A join or a leave cuts the queue FIRST: the clause that would have followed is never spoken.
#[test]
fn a_replys_sound_is_handed_out_one_clause_a_part_and_a_join_or_a_leave_before_the_next_clause_cuts_the_reply_first_and_speaks_no_more_of_it() {
    let (guest, joined) = ([Audience::Contact(id("guest"))], [Audience::Contact(id("guest")), Audience::Contact(id("newcomer"))]);
    let sounds = |parts: &[PartOut]| parts.iter().filter_map(|out| if let PartOut::Sound { sound, .. } = out { Some(sound.clause) } else { None }).collect::<Vec<_>>();
    let speaks = |call: &Call| call.made().into_iter().filter_map(|made| if let Made::Speak { text, .. } = made { Some(text) } else { None }).collect::<Vec<_>>();
    let one_clause_out = || {
        let mut call = Call::new(Script::default());
        call.asks_for_more = false;
        call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(30));
        call.part_heard_by(0, start(), &guest).unwrap();
        let (parts, _) = call.part_heard_by(1_000, utterance(500), &guest).unwrap();
        assert_eq!((sounds(&parts), parts.last().is_some_and(|out| matches!(out, PartOut::Sound { .. }))), (vec![0], true), "the part that makes the reply hands out its first clause and no more: {parts:?}");
        assert_eq!(speaks(&call), [FIRST], "and only that clause was spoken");
        call
    };
    // The same people still hear: the next clause, then the end of the reply.
    let mut call = one_clause_out();
    let (parts, _) = call.part_heard_by(1_200, PartIn::More { epoch: 1 }, &guest).unwrap();
    assert_eq!((sounds(&parts), parts.last()), (vec![1], Some(&PartOut::ReplyRendered { epoch: 1 })));
    assert_eq!(call.part_heard_by(1_300, PartIn::More { epoch: 1 }, &guest).unwrap(), (Vec::new(), None), "nothing is left to hand out");
    // Someone joined before the next clause, and in another call the guest left: the reply is cut first, and
    // the second clause is never spoken.
    for now in [&joined[..], &[][..]] {
        let mut call = one_clause_out();
        let (parts, word) = call.part_heard_by(1_200, PartIn::More { epoch: 1 }, now).unwrap();
        assert_eq!((parts, word), (vec![PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_ROSTER_CHANGED }], Some(receipt_words::CUT_ROSTER_CHANGED)));
        assert_eq!(speaks(&call), [FIRST], "no clause was spoken for the changed roster");
        assert_eq!(call.part_heard_by(1_300, PartIn::More { epoch: 1 }, now).unwrap(), (Vec::new(), None), "and none follows");
    }
}

// Reading line 4: a stop to the player and the end of a call are answered BEFORE any work that can fail. The old
// spine put them in the answer of a part that was then refused as a whole, and they were lost.
#[test]
fn a_join_told_with_a_sound_part_whose_hearing_is_refused_still_stops_the_player_and_the_part_sent_again_is_heard() {
    let joined = [Audience::Contact(id("newcomer"))];
    let mut call = Call::answering(Script::default());
    // The part that told the stop asks no hearing after it (a hearing call can be held, and a held inner act of
    // an answered part would stand with the sound): the hearing is left for the part sent next.
    let (parts, word) = call.part_heard_by(2_000, utterance(500), &joined).expect("the stop is answered");
    let [PartOut::StopPlaying { epoch: 1, word: stop }, PartOut::NotDone { word: not_done, why }] = &parts[..] else { panic!("{parts:?}") };
    assert_eq!((stop, not_done, word.as_ref()), (&receipt_words::CUT_ROSTER_CHANGED, &words::LEFT_FOR_THE_NEXT_PART, Some(&receipt_words::CUT_ROSTER_CHANGED)));
    assert!(why.contains("hearing"), "{why}");
    assert!(call.made().iter().all(|made| matches!(made, Made::Turn { .. })), "no nested call but a turn's post after the stop: {:?}", call.made());
    // Nothing else of the part was taken: the same part sent again is heard and answered.
    let (parts, _) = call.part_heard_by(2_100, utterance(500), &joined).unwrap();
    assert_eq!(parts.first(), Some(&PartOut::Heard { text: "what is the plan".into() }));
    assert!(matches!(parts.last(), Some(PartOut::ReplyRendered { epoch: 3 })), "{parts:?}");
}

#[test]
fn a_cut_by_the_speaker_stands_when_the_reply_to_their_words_is_refused_and_an_ended_sound_of_no_bytes_asks_for_it_again_without_hearing_twice() {
    let mut call = Call::answering(Script::default());
    call.script.refuses = Some(names::MODEL_GENERATE_UNKEPT);
    // The person speaks over the reply for 700 ms and stops: the reply is cut, the words are heard, and the reply
    // is left for the part sent next (a part that told a stop asks no nested call that can be held).
    let (parts, word) = call.part_heard_by(2_000, utterance(700), &[]).expect("the stop is answered");
    let [PartOut::StopPlaying { epoch: 1, word: stop }, PartOut::Heard { text }, PartOut::NotDone { word: not_done, .. }] = &parts[..] else { panic!("{parts:?}") };
    assert_eq!((stop, text.as_str(), not_done, word), (&receipt_words::CUT_BY_SPEAKER, "what is the plan", &words::LEFT_FOR_THE_NEXT_PART, Some(receipt_words::CUT_BY_SPEAKER)));
    // The ended sound of no bytes asks for the reply; its model call is refused, and with it the whole part.
    let refusal = call.part_heard_by(2_050, PartIn::Sound { pcm: Vec::new(), stopped: true }, &[]).unwrap_err();
    assert_eq!(refusal.word, words::CALL_REFUSED);
    call.script.refuses = None;
    call.script.made.borrow_mut().clear();
    let (parts, _) = call.part(2_100, PartIn::Sound { pcm: Vec::new(), stopped: true });
    assert!(matches!(parts.first(), Some(PartOut::Sound { .. })) && matches!(parts.last(), Some(PartOut::ReplyRendered { .. })), "the words are answered and not told twice: {parts:?}");
    assert!(call.made().iter().all(|made| !matches!(made, Made::Hear { .. })), "nothing is heard twice: {:?}", call.made());
    assert!(call.made().contains(&Made::Reply { messages: vec![(Role::User, "what is the plan".into())] }), "{:?}", call.made());
}

// Reading line 23 (VOICE-I5 over parts): a listener's sound handed in in parts, before its end, is sound whose
// words are not known yet. The old spine counted it as speech and cut the reply at the sustained hold.
#[test]
fn a_listeners_sound_handed_in_in_parts_before_its_end_takes_the_floor_by_no_hold() {
    let mut call = Call::answering(Script { heard: vec!["what is the plan", "yeah yeah"], ..Script::default() });
    let second = PartIn::Sound { pcm: vec![0; RATE as usize * 2], stopped: false };
    assert_eq!(call.part(3_000, second.clone()), (Vec::new(), None), "one second of sound not heard yet");
    assert_eq!(call.part(4_000, second), (Vec::new(), None), "two seconds: past voice.cut.sustained, and no cut");
    let (parts, word) = call.part(5_000, PartIn::Sound { pcm: vec![0; RATE as usize * 2], stopped: true });
    assert_eq!((parts, word), (vec![PartOut::Heard { text: "yeah yeah".into() }], None), "its words are a listener's sound: nothing follows");
    // Words that are not a listener's sound still cut at the end of the sound that carried them.
    let mut call = Call::answering(Script::default());
    call.part(3_000, PartIn::Sound { pcm: vec![0; RATE as usize * 2], stopped: false });
    let (parts, _) = call.part(4_000, PartIn::Sound { pcm: vec![0; RATE as usize * 2], stopped: true });
    assert_eq!(parts[..2], [PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_SPEAKER }, PartOut::Heard { text: "what is the plan".into() }]);
}
