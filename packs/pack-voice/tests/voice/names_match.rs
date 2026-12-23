//! The names of other packs, and the forms of those without a crate of forms, that this crate spells again
//! (`src/called.rs`), compared with those packs' own, the forms byte for byte: a pack's crate cannot name another pack's
//! crate, so only a test can hold them together.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use pack_voice::called as mine;
use serde::Serialize;

fn bytes<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

/// The hub's forms are its own here (the crate `forms-model-call` keeps their bytes): what this crate still spells of
/// the hub are the names of its verbs and of a kind of row, and what it reads of an answer is its words and its sound.
#[test]
fn the_hubs_verbs_are_named_as_it_names_them_and_its_answers_words_and_sound_are_read() {
    use mine::names;
    use pack_model_routing::verbs;
    assert_eq!(
        [
            names::MODEL_TRANSCRIBE_UNKEPT,
            names::MODEL_SPEAK_UNKEPT,
            names::MODEL_GENERATE_UNKEPT,
            names::MODEL_BIND,
            names::MODEL_ATTEMPT_FREE_UNKEPT,
            names::MODEL_OFFERS,
        ],
        [
            verbs::TRANSCRIBE_UNKEPT,
            verbs::SPEAK_UNKEPT,
            verbs::GENERATE_UNKEPT,
            verbs::BIND,
            verbs::ATTEMPT_FREE_UNKEPT,
            verbs::OFFERS,
        ]
    );
    assert_eq!(
        names::MODEL_FILL,
        pack_model_routing::kinds::FILL,
        "the row a caller held first names"
    );
    let answered = mine::CallAnswered {
        parts: vec![
            mine::Part::Text {
                text: "heard words".to_string(),
                signature: Some("s".to_string()),
            },
            mine::Part::Audio {
                media_type: "audio/wav".to_string(),
                data: "UklGRg==".to_string(),
            },
        ],
        finish: mine::Finish::Stop,
        usage: None,
        served: mine::ServedBy {
            offer: "offer-b".to_string(),
            model: "family/model".to_string(),
            locality: mine::Locality::ThirdParty,
            passed_over: Vec::new(),
            cost: None,
            attempt: Id::of(Purpose::new("voice.tests"), &[b"attempt"]),
            model_answered: None,
        },
        partial: None,
    };
    let words: Vec<_> = mine::texts(&answered).collect();
    assert_eq!(words, ["heard words"]);
    assert_eq!(mine::first_audio(&answered), Some("UklGRg=="));
}

#[test]
fn the_verdict_of_egress_policy_and_the_voice_of_agent_voices_are_read_byte_for_byte_as_those_packs_write_them() {
    let about = Some(RowKey::new(Name::new("talk.turn"), vec![1, 2, 3]));
    assert_eq!(bytes(&mine::JudgeArgs { text: "a clause".to_string(), about: about.clone() }), bytes(&pack_egress_policy::forms::JudgeArgs { text: "a clause".to_string(), about: about.clone() }));
    let verdict = pack_egress_policy::forms::Verdict { word: Name::new("egress.stopped"), rule: Some("a-rule".to_string()), deliver: false, matched: vec!["a-rule".to_string()], not_judged: vec!["b".to_string()], help: about };
    let read: mine::Verdict = postcard::from_bytes(&bytes(&verdict)).expect("this crate reads the verdict");
    assert_eq!(bytes(&read), bytes(&verdict));
    assert!(!read.deliver);
    assert_eq!(mine::names::EGRESS_JUDGE, pack_egress_policy::verbs::JUDGE);

    use pack_agent_voices::forms as voices;
    let ours = mine::VoiceFor { voice: "narrator".to_string(), provider: Name::new("provider"), clip_each_call: false, register: Some("calm".to_string()), include_generated: true };
    let theirs = voices::VoiceFor { voice: "narrator".to_string(), provider: Name::new("provider"), clip_each_call: false, register: Some("calm".to_string()), include_generated: true };
    assert_eq!(bytes(&ours), bytes(&theirs));
    let clip = voices::Clip { media_type: "audio/wav".to_string(), audio: vec![1, 2], words: "words".to_string() };
    for given in [voices::VoiceGiven::Target { provider_voice_id: "provider-voice-0001".to_string() }, voices::VoiceGiven::Clips { voice: "narrator".to_string(), register: "calm".to_string(), clips: vec![clip] }] {
        let read: mine::VoiceGiven = postcard::from_bytes(&bytes(&given)).expect("this crate reads the voice given");
        assert_eq!(bytes(&read), bytes(&given));
    }
    assert_eq!(mine::names::VOICE_FOR, pack_agent_voices::verbs::VOICE_FOR);
}

/// Every part of the ask and of a reply filled, a served row with its two times among them: the same bytes both ways.
#[test]
fn an_ask_of_recall_is_written_and_its_reply_read_byte_for_byte_as_recall_does() {
    use pack_recall_ranking::forms as recall;
    let id = Id::of(Purpose::new("voice.tests"), &[b"row"]);
    let key = RowKey::new(Name::new("memory.claim"), vec![1, 2, 3]);
    let ours = mine::AskArgs {
        question: "the plan".to_string(),
        vector: Some(vec![0.5]),
        vector_space: Some(id),
        kinds: vec![Name::new("memory.claim")],
        seeds: vec![key.clone()],
        window: Some(mine::TimeWindow {
            from_ms: Some(1),
            until_ms: Some(2),
            clock: mine::Clock::Both,
        }),
        effort: Some(mine::names::RECALL_EFFORT_CALL.to_string()),
        rows: Some(3),
        reader: Some("reader".to_string()),
        reader_tokens: Some(4),
        deadline_ms: Some(5),
        form: Some("txt".to_string()),
    };
    let theirs = recall::AskArgs {
        question: "the plan".to_string(),
        vector: Some(vec![0.5]),
        vector_space: Some(id),
        kinds: vec![Name::new("memory.claim")],
        seeds: vec![key.clone()],
        window: Some(recall::TimeWindow {
            from_ms: Some(1),
            until_ms: Some(2),
            clock: recall::Clock::Both,
        }),
        effort: Some("call".to_string()),
        rows: Some(3),
        reader: Some("reader".to_string()),
        reader_tokens: Some(4),
        deadline_ms: Some(5),
        form: Some("txt".to_string()),
        spread_stretches: None,
        plan: None,
    };
    assert_eq!(bytes(&ours), bytes(&theirs));

    let served = recall::Served {
        key: key.clone(),
        version: id,
        kind: Name::new("memory.claim"),
        place: Place::whole_world(id),
        sources: vec![key.clone()],
        sources_not_shown: 1,
        score: 0.5,
        parts: vec![recall::Part {
            signal: recall::Signal::Matched,
            value: 1.0,
        }],
        text: "the plan is to leave at nine".to_string(),
        occurred: Some(Moment(6)),
        learned: Moment(7),
    };
    let reply = recall::Reply {
        mark: recall::Mark::Partial,
        why: vec![recall::Why::RowsCeiling { at_most: 8 }],
        effort: "light".to_string(),
        rows: vec![served.clone(), served],
        cut: vec![recall::Cut {
            key,
            why: recall::CutWhy::NotApproved,
        }],
        withheld_by_floor: 9,
        empty: Some(recall::Empty {
            reason: "no_data".to_string(),
            hint: "a hint".to_string(),
        }),
        reads: vec![recall::ReadMade {
            read: recall::Read::Ladder,
            hits: 10,
        }],
        run: Some(id),
        text: Some("the text".to_string()),
        handle: Some(vec![11]),
        served_as: None,
        plan: None,
    };
    let read: mine::Reply =
        postcard::from_bytes(&bytes(&reply)).expect("this crate reads recall's reply");
    assert_eq!(bytes(&read), bytes(&reply));
    assert_eq!(
        (read.rows[1].occurred, read.rows[1].learned),
        (Some(Moment(6)), Moment(7))
    );
    assert_eq!(mine::names::RECALL_ASK, pack_recall_ranking::verbs::ASK);

    let whole = "memory.claim/010203".to_string();
    let texts = vec![recall::ServedText::Whole, recall::ServedText::Passage { whole }];
    let served_as = Some(recall::ServedAs { texts, spread_stretches: Some(12) });
    let reply = recall::Reply { served_as, ..reply };
    let read: (mine::Reply, Option<mine::ServedAs>) =
        postcard::from_bytes(&bytes(&reply)).expect("this crate reads the tail of recall's reply");
    assert!(read.1.is_some());
    assert_eq!(bytes(&read), bytes(&reply));
}

/// The end of a reply made by a plan, as recall writes it: after what it says of its passages, or that it says nothing.
#[test]
fn the_plan_a_reply_of_recall_was_made_by_reads_byte_for_byte() {
    use pack_recall_ranking::forms::{Reply, ServedAs, ServedText};
    use pack_recall_ranking::plan::{LegMade, NotRun, PlanRan, PlanVersion};
    let ran = PlanRan {
        name: "three links".to_string(),
        version: Some(PlanVersion {
            plan: Id::of(Purpose::new("voice.tests"), &[b"plan"]),
            version: 2,
            row: RowKey::new(Name::new("memory.record"), vec![4]),
        }),
        legs: vec![LegMade {
            round: 1,
            leg: "recall.arm.words".to_string(),
            hits: 3,
        }],
        not_run: vec![NotRun {
            round: 1,
            step: "process".to_string(),
            word: pack_recall_ranking::words::STEP_NOT_RUN,
        }],
    };
    let spread = ServedAs {
        texts: vec![ServedText::Whole],
        spread_stretches: Some(12),
    };
    for served_as in [None, Some(spread)] {
        let reply = Reply {
            served_as,
            plan: Some(ran.clone()),
            ..Reply::default()
        };
        let read: (mine::Reply, Option<mine::ServedAs>, Option<mine::PlanRan>) =
            postcard::from_bytes(&bytes(&reply)).expect("this crate reads the whole tail");
        assert_eq!(bytes(&read), bytes(&reply));
    }
}
