//! The example of a pack that OFFERS a port between packs (need G1), modelled on the channels pack's
//! `channels.platform`: `platforms` sends a text through the platform a person chose, and each platform is a pack of
//! its own that fills the port (`platform_filler`).
//!
//! What it shows: the port with two operations inside the vault; the row of its own that says WHICH pack fills for a
//! person (the core keeps no default filler and calls no "every filler"); the call that names that one pack; and the
//! four answers of such a call. The names and the forms of the port are here, in the offering pack: a filler spells
//! them again, because a pack's crate names no other pack's crate.
//!
//! A FILL BOUND TO A ROW: `send_page` sends the words of a page it is shown and hands `call_port` the envelope that
//! names that page at the version read. A fill that is held for an ask is then bound to the page: when the page is
//! erased or changed, the held fill ends refused and what the Gate kept of its request leaves with the erase.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::memory::{RecordBody, RecordId, record_key};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, BoundEnvelope, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, Version, read_input};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("platforms");

/// The port other packs fill, and its two operations. Both answer inside the vault, while the caller's body runs.
pub mod port {
    use core_pack_api::base::register::Name;
    pub const PLATFORM: Name = Name::new("platforms.platform");
    /// What the platform is: request nothing, answer [`super::Described`].
    pub const DESCRIBE: Name = Name::new("platforms.platform.describe");
    /// A text as the platform frames it: request [`super::EncodeRequest`], answer [`super::Encoded`].
    pub const ENCODE: Name = Name::new("platforms.platform.encode");
    pub const FORM_NOTHING: Name = Name::new("platforms.form.nothing");
    pub const FORM_DESCRIBED: Name = Name::new("platforms.form.described");
    pub const FORM_ENCODE_REQUEST: Name = Name::new("platforms.form.encode_request");
    pub const FORM_ENCODED: Name = Name::new("platforms.form.encoded");
}

pub mod verbs {
    use core_pack_api::base::register::Name;
    /// A person chooses the platform their texts go through: the row that names the filler.
    pub const CHOOSE: Name = Name::new("platforms.identity.choose");
    /// What a platform says of itself, by the pack's name.
    pub const DESCRIBE: Name = Name::new("platforms.describe");
    /// A text, framed by the platform the caller chose.
    pub const SEND_TEXT: Name = Name::new("platforms.send_text");
    /// The words of one page the caller is shown, by the page's id, framed by the platform the caller chose.
    pub const SEND_PAGE: Name = Name::new("platforms.send_page");
    /// The same words of one page, handed to the platform with NO envelope: the body names no row its request was
    /// made from. The Gate's own record of what this act's view served is then all that ties the fill to the page.
    pub const QUOTE_PAGE: Name = Name::new("platforms.quote_page");
    /// A text that is sent now or not at all: when the platform's entry is held for an ask, this verb does not
    /// wait on it, it ends refused with the pack's own word.
    pub const SEND_NOW: Name = Name::new("platforms.send_now");
    /// A text that is sent if the platform takes it now: when the platform's entry is held for an ask, this verb
    /// does not wait on it, it ends done and says that nothing was framed. The held entry is left to the Owner.
    pub const SEND_IF_FREE: Name = Name::new("platforms.send_if_free");
}

pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One row per person: the pack that fills the port for them. An id and a name, no content.
    pub const IDENTITY: Name = Name::new("platforms.identity");
    /// One row per text sent: which platform framed it and how long the frame was. No word of the text.
    pub const SENT: Name = Name::new("platforms.sent");
}

pub mod words {
    use core_pack_api::base::register::Name;
    /// The caller chose no platform at this place: `platforms.identity.choose` first.
    pub const NO_IDENTITY: Name = Name::new("platforms.no_identity");
    pub const UNREADABLE: Name = Name::new("platforms.unreadable");
    pub const NO_SUCH_ENTRY: Name = Name::new("platforms.no_such_entry");
    /// The platform's entry is held for an ask and the verb does not wait.
    pub const WOULD_WAIT: Name = Name::new("platforms.would_wait");
}

const EFFECT_ROWS: Name = Name::new("platforms.rows");
const FORM_CHOICE: Name = Name::new("platforms.form.choice");
const FORM_TEXT: Name = Name::new("platforms.form.text");
const FORM_SENT: Name = Name::new("platforms.form.sent");
const FORM_PAGE: Name = Name::new("platforms.form.page");

/// The input of `choose` and of `describe`, and the body of an identity row: a platform, by its pack's name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub platform: Name,
}

/// The input of `send_text`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Text {
    pub text: String,
}

/// The output of `send_text`, and the body of a sent row. A write's answer is kept by the Gate: a name and a count.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sent {
    /// The platform, as the filler named itself in its answer.
    pub platform: Name,
    pub frame_bytes: u64,
}

/// The port's forms: what `describe` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Described {
    pub platform: Name,
    pub longest_text: u64,
}

/// The port's forms: the request of `encode`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncodeRequest {
    pub text: String,
}

/// The port's forms: what `encode` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Encoded {
    pub platform: Name,
    pub frame: Vec<u8>,
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(kinds::IDENTITY, kinds::IDENTITY, Shape::Table), KindDecl::new(kinds::SENT, kinds::SENT, Shape::Table)];
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    // The port: one operation per thing a filler can be asked, each with its reach. `Reach::Inside`: a pack fills it.
    d.ports_offered = vec![PortDecl::new(port::PLATFORM, port::FORM_ENCODE_REQUEST, port::FORM_ENCODED)
        .with(PortOperation::new(port::DESCRIBE, Reach::Inside, port::FORM_NOTHING, port::FORM_DESCRIBED))
        .with(PortOperation::new(port::ENCODE, Reach::Inside, port::FORM_ENCODE_REQUEST, port::FORM_ENCODED))];
    d.verbs = vec![
        // A second choice replaces the first, but no verb takes the FIRST choice back: the undo is not stated.
        VerbDecl::write(verbs::CHOOSE, FORM_CHOICE, FORM_CHOICE, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_ROWS]),
        // A verb lists every operation its body may call; the line names no filler.
        VerbDecl::read(verbs::DESCRIBE, FORM_CHOICE, port::FORM_DESCRIBED).calling(port::PLATFORM, port::DESCRIBE),
        // Nothing leaves the vault in this verb: it frames a text and keeps a row. A platform that really sends is a
        // filler whose entry is declared a send, and a member's act is then held with it.
        VerbDecl::write(verbs::SEND_TEXT, FORM_TEXT, FORM_SENT, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_ROWS]).calling(port::PLATFORM, port::ENCODE),
        VerbDecl::write(verbs::SEND_PAGE, FORM_PAGE, FORM_SENT, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_ROWS]).calling(port::PLATFORM, port::ENCODE),
        VerbDecl::write(verbs::QUOTE_PAGE, FORM_PAGE, FORM_SENT, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_ROWS]).calling(port::PLATFORM, port::ENCODE),
        VerbDecl::write(verbs::SEND_NOW, FORM_TEXT, FORM_SENT, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_ROWS]).calling(port::PLATFORM, port::ENCODE),
        VerbDecl::write(verbs::SEND_IF_FREE, FORM_TEXT, FORM_SENT, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_ROWS]).calling(port::PLATFORM, port::ENCODE),
    ];
    d.words.error_words = vec![words::NO_IDENTITY, words::UNREADABLE, words::NO_SUCH_ENTRY, words::WOULD_WAIT];
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: vec![verbs::CHOOSE, verbs::DESCRIBE, verbs::SEND_TEXT, verbs::SEND_PAGE, verbs::QUOTE_PAGE, verbs::SEND_NOW, verbs::SEND_IF_FREE] }];
    d
}

pub fn body() -> PlatformsBody {
    PlatformsBody(declaration())
}

pub struct PlatformsBody(Declaration);

/// The identity row of the caller: keyed by who calls.
fn identity_key(cx: &ActContext) -> RowKey {
    RowKey::by_id(kinds::IDENTITY, cx.actor.id)
}

fn unreadable(what: &str) -> Refusal {
    Refusal::new(words::UNREADABLE, format!("{what} does not read as its form"))
}

fn read<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| unreadable(what))
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

impl CompiledBody for PlatformsBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| Refusal::new(words::NO_SUCH_ENTRY, format!("the platforms pack has no verb {name}")))?;
        let args = read_input(verb, &cx.place, input)?.args;
        if name == &verbs::CHOOSE {
            let choice: Choice = read(&args, "the choice")?;
            let row = Draft::in_form(identity_key(cx), kinds::IDENTITY, cx.place, &choice).map_err(|_| unreadable("the identity row"))?;
            return Ok(Answer { output: encode(&choice), batch: Batch::new().put(row), ..Answer::default() });
        }
        if name == &verbs::DESCRIBE {
            let asked: Choice = read(&args, "the platform asked for")?;
            // A read: the filler's entry is a read too, so nothing waits and nothing is kept.
            let to = PortCall::new(port::PLATFORM, port::DESCRIBE).filled_by(asked.platform);
            return Ok(Answer { output: core.call_port(&to, &[], None).answered()?, ..Answer::default() });
        }
        // The text itself, or the words of a page this act is shown. For a page the fill is BOUND to it: the envelope
        // of one row names the row and the version read. A quoted page is handed on with no envelope.
        let (text, bound) = if name == &verbs::SEND_PAGE || name == &verbs::QUOTE_PAGE {
            let key = record_key(RecordId(read::<Id>(&args, "the page")?));
            let page = view.get(&key).ok_or_else(|| unreadable("a page that is not shown here"))?;
            let text = page.read::<RecordBody>().ok_or_else(|| unreadable("the page"))?.text;
            (text, (name == &verbs::SEND_PAGE).then(|| BoundEnvelope::of_row(key, page.version(), cx.actor.id)))
        } else {
            (read::<Text>(&args, "the text")?.text, None)
        };
        // WHICH pack fills is read from a row of this pack's own, cut to the call's place by this body: the view does
        // not narrow a pack's own tables. A row out of reach answers as a row that is not there.
        let chosen = view.get(&identity_key(cx)).filter(|row| row.place.is_inside(&cx.place)).and_then(|row| row.read_in_form::<Choice>().ok());
        let Some(Choice { platform }) = chosen else { return Err(Refusal::new(words::NO_IDENTITY, format!("no platform is chosen here: call {} first", verbs::CHOOSE))) };
        let to = PortCall::new(port::PLATFORM, port::ENCODE).filled_by(platform);
        // A quote answers with the words it quoted: a write's answer is kept by the Gate, here with a row's words.
        let quoted = (name == &verbs::QUOTE_PAGE).then(|| text.clone());
        let encoded: Encoded = match core.call_port(&to, &encode(&EncodeRequest { text }), bound.as_ref()) {
            PortAnswer::Answered(bytes) => read(&bytes, "the filler's answer")?,
            // Two verbs that do not wait on a held filler: one ends refused, one ends done with nothing framed.
            PortAnswer::Held(_) if name == &verbs::SEND_NOW => return Err(Refusal::new(words::WOULD_WAIT, "the platform's entry is held for an ask, and this verb sends now or not at all")),
            PortAnswer::Held(_) if name == &verbs::SEND_IF_FREE => return Ok(Answer { output: encode(&Sent { platform: PACK, frame_bytes: 0 }), ..Answer::default() }),
            // The filler's act waits for an ask: this act waits on it, and this body runs again when it is decided.
            PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
            // Refused (the word says what is missing), or done with no answer at hand: the caller is told as it is.
            other => return Err(other.answered().err().unwrap_or_else(|| unreadable("the port's answer"))),
        };
        let sent = Sent { platform: encoded.platform, frame_bytes: encoded.frame.len() as u64 };
        let row = Draft::in_form(RowKey::by_id(kinds::SENT, cx.act), kinds::SENT, cx.place, &sent).map_err(|_| unreadable("the sent row"))?;
        let output = quoted.map_or_else(|| encode(&sent), |words| encode(&(&sent, words)));
        Ok(Answer { output, batch: Batch::new().put(row), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
