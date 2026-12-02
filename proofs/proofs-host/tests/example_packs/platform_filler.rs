//! The example of a pack that FILLS a port between packs (need G1): one platform of the `platforms` pack. A test
//! makes as many as it needs, each under a pack name of its own (`platform-a`, `platform-b`): every one answers
//! with its own name, so two fillers answer differently.
//!
//! What it shows: ONE VERB PER OPERATION it fills (`.filling`, which makes it an entry only the core calls), the
//! port's name in `ports_filled`, the entries' powers asked for the pack itself (no role preset: the declared port
//! line is the leave to reach an entry), and what an entry is handed: the caller's request as the `args` of a frame
//! the Gate made. It is not told who called, and it sees nothing of the caller pack's rows.

use super::platforms::{Described, EncodeRequest, Encoded, port};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PortAnswer, PortCall, Undo, VerbDecl, Version};

/// What the entry for `encode` is, which is the filler's own choice: the operation's declaration does not say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encodes {
    /// A read: it keeps no answer and runs again whenever the caller's body runs again.
    Reading,
    /// Reversible work: it counts what it encoded in a row of its own. Done once per call of the caller's act.
    Counting,
    /// The same count, declared as a send: a member's call of it is held for the Owner.
    Sending,
    /// A send whose verb says its answer is NOT KEPT (a paid call whose words must not stay): held for the Owner
    /// like every send; its answer is handed once to the act that waits on it.
    SendingUnkept,
    /// A relay: reversible work that hands the text on to the platform of this name through the same port, and
    /// waits on that platform's entry when it is held.
    RelayingTo(&'static str),
}

pub struct Filler {
    declaration: Declaration,
    describe: Name,
    counts: bool,
    relays_to: Option<Name>,
}

/// The longest text every example platform takes.
pub const LONGEST_TEXT: u64 = 280;

/// The names a filler declares, under its own pack's name.
pub fn name_under(pack: &str, last: &str) -> Name {
    Name::parse(&format!("{pack}.{last}")).expect("a name under the pack's own")
}

/// The table (and the kind) of the one row a counting filler keeps: how many texts it encoded.
pub fn table_encoded(pack: &str) -> Name {
    name_under(pack, "encoded")
}

/// The declaration and the body of the platform `pack`: hand both to `Build::with_pack`.
pub fn filler(pack: &'static str, encodes: Encodes) -> (Declaration, Filler) {
    let (describe, encode, effect) = (name_under(pack, "describe"), name_under(pack, "encode"), name_under(pack, "encoded_rows"));
    let mut d = Declaration::new(Name::new(pack), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let entry = match encodes {
        Encodes::Reading => VerbDecl::read(encode.clone(), port::FORM_ENCODE_REQUEST, port::FORM_ENCODED),
        Encodes::Counting => VerbDecl::write(encode.clone(), port::FORM_ENCODE_REQUEST, port::FORM_ENCODED, classes::REVERSIBLE_WORK, Undo::Unstated, &[effect.clone()]),
        Encodes::Sending => VerbDecl::write(encode.clone(), port::FORM_ENCODE_REQUEST, port::FORM_ENCODED, classes::OUTBOUND_SEND, Undo::OneWay, &[effect.clone()]),
        Encodes::SendingUnkept => VerbDecl { answer_not_kept: true, ..VerbDecl::write(encode.clone(), port::FORM_ENCODE_REQUEST, port::FORM_ENCODED, classes::OUTBOUND_SEND, Undo::OneWay, &[effect.clone()]) },
        // An entry that calls the port again lists the operation, as every verb that calls one does.
        Encodes::RelayingTo(_) => VerbDecl::write(encode.clone(), port::FORM_ENCODE_REQUEST, port::FORM_ENCODED, classes::REVERSIBLE_WORK, Undo::Unstated, &[effect.clone()]).calling(port::PLATFORM, port::ENCODE),
    };
    let relays_to = match encodes {
        Encodes::RelayingTo(next) => Some(Name::new(next)),
        _ => None,
    };
    if entry.is_write() {
        d.kinds = vec![KindDecl::new(table_encoded(pack), table_encoded(pack), Shape::Table)];
        d.effects = vec![EffectDecl { name: effect, guarded: false }];
    }
    let counts = entry.is_write();
    // One verb per operation filled; the port by its name; the entries' powers for the pack itself.
    d.verbs = vec![VerbDecl::read(describe.clone(), port::FORM_NOTHING, port::FORM_DESCRIBED).filling(port::PLATFORM, port::DESCRIBE), entry.filling(port::PLATFORM, port::ENCODE)];
    d.ports_filled = vec![port::PLATFORM];
    d.grant_asked.powers = [describe.clone(), encode].into_iter().collect();
    d.words.error_words = vec![name_under(pack, "unreadable")];
    (d.clone(), Filler { declaration: d, describe, counts, relays_to })
}

impl CompiledBody for Filler {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let pack = self.declaration.name.clone();
        let unreadable = || Refusal::new(name_under(pack.as_str(), "unreadable"), format!("the request of {name} does not read as the port's form"));
        // The entry's own name says the operation. The request is the `args` of the frame; nothing else is in it.
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        if name == &self.describe {
            return Ok(Answer { output: postcard::to_allocvec(&Described { platform: pack, longest_text: LONGEST_TEXT }).expect("plain data"), ..Answer::default() });
        }
        if let Some(next) = &self.relays_to {
            // The relay: the request goes on as it came; an entry that is held there is waited on by this one.
            return match core.call_port(&PortCall::new(port::PLATFORM, port::ENCODE).filled_by(next.clone()), &request, None) {
                PortAnswer::Answered(output) => Ok(Answer { output, ..Answer::default() }),
                PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
                other => Err(other.answered().err().unwrap_or_else(|| unreadable())),
            };
        }
        let EncodeRequest { text } = postcard::from_bytes(&request).map_err(|_| unreadable())?;
        let encoded = Encoded { frame: format!("{pack}:{text}").into_bytes(), platform: pack.clone() };
        let mut batch = Batch::new();
        if self.counts {
            // A row of the filler's own, in its own act's batch: read through its own view, written as it expects it.
            let key = RowKey::new(table_encoded(pack.as_str()), b"count".to_vec());
            let before = view.get(&key);
            let count = before.as_ref().and_then(|row| row.read::<u64>()).unwrap_or(0) + 1;
            let expected = before.map_or(Expected::Absent, |row| Expected::Version(row.version()));
            batch = batch.expect(key.clone(), expected).put(Draft::of(key, table_encoded(pack.as_str()), cx.place, &count));
        }
        Ok(Answer { output: postcard::to_allocvec(&encoded).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
