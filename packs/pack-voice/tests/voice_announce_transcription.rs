//! `voice.transcripts.announce` through a real, rooted vault and the Gate, with this pack installed
//! by the core's own verb. The start of a transcribed call that anyone but the caller hears opens
//! with `PartOut::TranscriptionAnnounced`, once; a call that only its caller hears opens with no
//! notice; the key switched off takes the notice away and nothing else; and
//! `voice.transcripts.keep` still refuses a call on its own.

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::{ActInput, Audience};
use pack_voice::forms::{CallStart, PartIn, PartOut, SessionPart, SessionParts};
use pack_voice::{keys, verbs, words};
use proofs_host::{Build, Vault, refused};

/// The place the calls are made at: one whole world.
fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("voice.tests"), &[b"home"]))
}

/// A rooted vault on a new machine with this pack compiled in and installed, and no other pack.
fn vault() -> Vault {
    let build = Build::default().with_pack(pack_voice::declaration(), pack_voice::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_voice::declaration());
    vault
}

/// The Owner sets a key of this pack at the vault, with the core's own verb.
fn set(vault: &mut Vault, key: Name, value: Value) {
    let answer = vault.set(None, key, value);
    assert!(
        matches!(answer, CallAnswer::Done { .. }),
        "the Owner sets the key: {answer:?}"
    );
}

/// Another person of the vault, let in as a member at `home()`, as a frame's audience names them.
fn guest(vault: &mut Vault, label: &str) -> Audience {
    Audience::Person(vault.let_in(label, Some(home())).person.into())
}

/// The caller, the Owner, as a frame's audience names him.
fn caller(vault: &mut Vault) -> Audience {
    Audience::Person(vault.owner_person().into())
}

fn start() -> PartIn {
    PartIn::Start(CallStart {
        sample_rate: 16_000,
        channels: 1,
        language: "en".to_string(),
        thread: None,
        voice: None,
    })
}

/// The Gate's answer to one part of a call by the Owner, heard by `audience`.
fn answer(
    vault: &mut Vault,
    state: Option<Vec<u8>>,
    at_ms: u64,
    part: PartIn,
    audience: &[Audience],
) -> CallAnswer {
    let args = postcard::to_allocvec(&SessionPart { state, at_ms, part }).expect("plain data");
    let frame = ActInput {
        args,
        audience: audience.to_vec(),
        ..ActInput::default()
    };
    vault.owner_frame(verbs::SESSION, frame, home())
}

/// One part of a call that is done: the parts out, and the state for the next part.
fn part(
    vault: &mut Vault,
    state: Option<Vec<u8>>,
    at_ms: u64,
    part: PartIn,
    audience: &[Audience],
) -> SessionParts {
    match answer(vault, state, at_ms, part, audience) {
        CallAnswer::Done { output, .. } => proofs_host::decode(&output),
        other => panic!("the Owner's part is done: {other:?}"),
    }
}

/// How many times the parts out tell the notice.
fn notices(parts: &[PartOut]) -> usize {
    parts
        .iter()
        .filter(|out| **out == PartOut::TranscriptionAnnounced)
        .count()
}

#[test]
fn a_call_another_person_hears_opens_with_the_notice_once_and_no_later_part_tells_it() {
    let mut vault = vault();
    let (guest, newcomer) = (guest(&mut vault, "guest-a"), guest(&mut vault, "guest-b"));
    let started = part(&mut vault, None, 0, start(), &[guest]);
    assert_eq!(
        started.parts,
        [PartOut::TranscriptionAnnounced],
        "the start tells it once"
    );
    // The same roster again, then someone who joins, then the end: no later part tells it again.
    let same = part(
        &mut vault,
        Some(started.state),
        500,
        PartIn::Roster,
        &[guest],
    );
    assert_eq!(notices(&same.parts), 0, "{:?}", same.parts);
    let joined = part(
        &mut vault,
        Some(same.state),
        600,
        PartIn::Roster,
        &[guest, newcomer],
    );
    assert_eq!(notices(&joined.parts), 0, "{:?}", joined.parts);
    let ended = part(
        &mut vault,
        Some(joined.state),
        700,
        PartIn::HangUp,
        &[guest, newcomer],
    );
    assert_eq!(
        ended.parts,
        [PartOut::Ended],
        "the end of the call does not tell it either"
    );
}

#[test]
fn a_call_its_caller_hears_beside_another_person_opens_with_the_notice_too() {
    let mut vault = vault();
    let (owner, guest) = (caller(&mut vault), guest(&mut vault, "guest-a"));
    let started = part(&mut vault, None, 0, start(), &[owner, guest]);
    assert_eq!(started.parts, [PartOut::TranscriptionAnnounced]);
}

#[test]
fn with_the_announcement_off_a_call_others_hear_starts_and_opens_with_no_notice() {
    let mut vault = vault();
    let with = [guest(&mut vault, "guest-a")];
    set(&mut vault, keys::TRANSCRIPTS_ANNOUNCE, Value::Bool(false));
    // `voice.transcripts.keep` is left on, so the start is served: with keeping off it is refused.
    let started = part(&mut vault, None, 0, start(), &with);
    assert_eq!(notices(&started.parts), 0, "{:?}", started.parts);
    assert!(
        started.parts.is_empty() && !started.state.is_empty(),
        "the call starts cleanly"
    );
    let ended = part(&mut vault, Some(started.state), 500, PartIn::HangUp, &with);
    assert_eq!(ended.parts, [PartOut::Ended]);
}

#[test]
fn a_call_that_only_its_caller_hears_opens_with_no_notice() {
    let mut vault = vault();
    let owner = caller(&mut vault);
    // Nobody named, then the caller alone: the key is on by default, and nobody else hears.
    for audience in [Vec::new(), vec![owner]] {
        let started = part(&mut vault, None, 0, start(), &audience);
        assert!(
            started.parts.is_empty(),
            "{audience:?}: {:?}",
            started.parts
        );
        let ended = part(
            &mut vault,
            Some(started.state),
            500,
            PartIn::HangUp,
            &audience,
        );
        assert_eq!(ended.parts, [PartOut::Ended], "{audience:?}");
    }
    // The same vault tells the notice to a call a guest hears: the audience made the difference.
    let with = [guest(&mut vault, "guest-a")];
    let started = part(&mut vault, None, 0, start(), &with);
    assert_eq!(started.parts, [PartOut::TranscriptionAnnounced]);
}

#[test]
fn with_keeping_off_a_start_is_refused_as_before_though_the_announcement_is_on() {
    let mut vault = vault();
    let with = [guest(&mut vault, "guest-a")];
    set(&mut vault, keys::TRANSCRIPTS_ANNOUNCE, Value::Bool(true));
    set(&mut vault, keys::TRANSCRIPTS_KEEP, Value::Bool(false));
    let refusal = refused(answer(&mut vault, None, 0, start(), &with));
    assert_eq!(refusal.word, words::KEEPING_OFF_NOT_SERVED, "{refusal}");
    assert!(
        refusal.why.contains("voice.transcripts.keep"),
        "the refusal names the key: {refusal}"
    );
    // Keeping on again: the same start is served, and the notice is told.
    set(&mut vault, keys::TRANSCRIPTS_KEEP, Value::Bool(true));
    let started = part(&mut vault, None, 0, start(), &with);
    assert_eq!(started.parts, [PartOut::TranscriptionAnnounced]);
}
