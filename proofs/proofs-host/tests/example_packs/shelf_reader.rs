//! The example of a pack that HEARS a row and then asks FOR IT AT THE ROW'S OWN PLACE (the packs' needs C-9 and
//! TASK-FILL-PLACE): `shelfreader` hears the library's shelves; for each it calls the library's read of that shelf
//! and a platform's fill, both NAMED AT A PLACE, and keeps what each answered.
//!
//! What it shows: the entry that hears runs at the vault's level; its inner call names the heard row's place in
//! the frame (`ActInput::place`) and its port call names it with `PortCall::at`; each is judged there under this
//! pack's own Grant. The same two calls made by the pack's own verb `relay`, which acts at the place it is called
//! at, show what stays refused: a place outside that place, and any other place when a person called.

use super::library::verbs::LOAN_DAYS;
use super::platforms::{EncodeRequest, Encoded, port};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, HeardChanges, HookOutcome, HookPoint, InnerCall, Pin, PortAnswer, PortCall, Undo, VerbDecl, Version};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("shelfreader");
pub const HEARD_SHELF: Name = Name::new("library.shelf");
/// The entry that hears.
pub const HEARD: Name = Name::new("shelfreader.heard");
/// The pack's own verb: the two calls for one shelf, named at the place its input says. Input [`Relay`].
pub const RELAY: Name = Name::new("shelfreader.relay");
pub const KIND_KEPT: Name = Name::new("shelfreader.kept");
/// An answer did not read, or an act waits: never met in the tests' good paths.
pub const UNREADABLE: Name = Name::new("shelfreader.unreadable");
/// The platform every fill of this pack names.
pub const FILLER: Name = Name::new("platform-a");

const EFFECT_ROWS: Name = Name::new("shelfreader.rows");
const FORM: Name = Name::new("shelfreader.form.any");

/// What the pack keeps for a heard shelf, under the shelf's key and at its place: what its two calls answered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    /// The library's read of the shelf's loan days: the days, or the word it was refused with.
    pub days: Result<i64, Name>,
    /// The fill of the platform's `encode`: the platform that framed, or the word it was refused with.
    pub framed: Result<Name, Name>,
}

/// The input of [`RELAY`]: the shelf, and the place the two calls name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relay {
    pub shelf: Vec<u8>,
    pub at: Place,
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(KIND_KEPT, KIND_KEPT, Shape::Table)];
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.hears = vec![HEARD_SHELF];
    d.jobs = vec![JobDecl::hearing(HEARD).under_power(powers::WORK)];
    let heard = VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(HEARD, FORM, FORM, classes::STANDING_GRANT_WORK, Undo::Unstated, &[EFFECT_ROWS]) };
    d.verbs = vec![heard.calling(port::PLATFORM, port::ENCODE), VerbDecl::read(RELAY, FORM, FORM).calling(port::PLATFORM, port::ENCODE)];
    // The Grant the pack asks for itself: its job's power, the read that reaches a row's place, and the two verbs
    // its entry calls (the library's read and its own relay).
    d.grant_asked.powers = [powers::WORK, powers::READ, LOAN_DAYS, RELAY].into_iter().collect();
    d.words.error_words = vec![UNREADABLE];
    d
}

pub fn body(far: Place) -> ShelfReaderBody {
    ShelfReaderBody(declaration(), far)
}

/// The second value: the other place the entry names for a shelf whose key starts with `far` or `relay`.
pub struct ShelfReaderBody(Declaration, Place);

fn frame<T: Serialize>(at: Place, args: &T) -> Vec<u8> {
    ActInput { place: Some(at), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }.encode()
}

/// The two calls for `shelf`, both named at `at`.
fn both(core: &dyn CoreCalls, shelf: &[u8], at: Place) -> Kept {
    let days = match core.call_verb(&LOAN_DAYS, &frame(at, &shelf.to_vec())) {
        InnerCall::Done(output) => postcard::from_bytes(&output).map_err(|_| UNREADABLE),
        InnerCall::Refused(refusal) => Err(refusal.word),
        _ => Err(UNREADABLE),
    };
    let request = postcard::to_allocvec(&EncodeRequest { text: "a shelf".into() }).expect("plain data");
    let framed = match core.call_port(&PortCall::new(port::PLATFORM, port::ENCODE).filled_by(FILLER).at(at), &request, None) {
        PortAnswer::Answered(output) => postcard::from_bytes::<Encoded>(&output).map(|encoded| encoded.platform).map_err(|_| UNREADABLE),
        PortAnswer::Refused(refusal) => Err(refusal.word),
        _ => Err(UNREADABLE),
    };
    Kept { days, framed }
}

impl CompiledBody for ShelfReaderBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, "the input does not read");
        if name == &RELAY {
            let relay: Relay = postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args).map_err(|_| unreadable())?;
            return Ok(Answer { output: postcard::to_allocvec(&both(core, &relay.shelf, relay.at)).expect("plain data"), ..Answer::default() });
        }
        let heard = HeardChanges::read(input)?;
        let mut batch = Batch::new();
        for change in &heard.changes {
            // The heard row, read through this act's own view: its place is where the two calls are named.
            let Some(row) = view.get(&change.key) else { continue };
            let shelf = &change.key.key;
            let kept = if shelf.starts_with(b"relay") {
                // This pack's own verb, called at the row's place; its two calls then name the other place.
                match core.call_verb(&RELAY, &frame(row.place, &Relay { shelf: shelf.clone(), at: self.1 })) {
                    InnerCall::Done(output) => postcard::from_bytes(&output).map_err(|_| unreadable())?,
                    _ => return Err(unreadable()),
                }
            } else {
                both(core, shelf, if shelf.starts_with(b"far") { self.1 } else { row.place })
            };
            batch = batch.put(Draft::of(RowKey::new(KIND_KEPT, shelf.clone()), KIND_KEPT, row.place, &kept));
        }
        Ok(Answer { output: postcard::to_allocvec(&(heard.changes.len() as u64)).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
