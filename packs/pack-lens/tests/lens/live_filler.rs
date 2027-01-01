//! A filler of the port `lens.live` of the tests' own: it answers the version a person chose for a slot. It
//! stands where the adoption pack stands, and answers in the port's published forms.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, RolePreset, Undo, VerbDecl, Version,
};
use core_pack_api::{PortCall, PortDecl, PortOperation, Reach};
use pack_lens::forms::{LiveAnswer, LiveRequest, Slot, names as form};
use pack_lens::{HUB_TAKER, HUB_TAKER_TAKE, port};
use proofs_host::Vault;

pub const PACK: Name = Name::new("hubs");
/// A person chooses the live version of a slot: the row the entry answers from.
pub const CHOOSE: Name = Name::new("hubs.choose");
pub const HAND_OVER: Name = Name::new("hubs.hand_over");
const LIVE: Name = Name::new("hubs.live");
const CHOICE: Name = Name::new("hubs.choice");
const EFFECT: Name = Name::new("hubs.rows");
const UNREADABLE: Name = Name::new("hubs.unreadable");

fn choice_key(slot: &Slot) -> RowKey {
    RowKey::new(CHOICE, format!("{}/{}", slot.pack, slot.view).into_bytes())
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(CHOICE, CHOICE, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: EFFECT,
        guarded: false,
    }];
    let take = PortOperation::new(HUB_TAKER_TAKE, Reach::Inside, form::FETCHED, form::TAKEN);
    d.ports_offered = vec![PortDecl::new(HUB_TAKER, form::FETCHED, form::TAKEN).with(take)];
    d.verbs = vec![
        VerbDecl::write(
            HAND_OVER,
            form::FETCHED,
            form::TAKEN,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[EFFECT],
        )
        .calling(HUB_TAKER, HUB_TAKER_TAKE),
        VerbDecl::write(
            CHOOSE,
            Name::new("hubs.form.choice"),
            Name::new("hubs.form.nothing"),
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[EFFECT],
        ),
        VerbDecl::read(LIVE, form::LIVE_REQUEST, form::LIVE_ANSWER)
            .filling(port::LIVE, port::LIVE_VERSION),
    ];
    d.ports_filled = vec![port::LIVE];
    d.grant_asked.powers = [LIVE].into_iter().collect();
    d.words.error_words = vec![UNREADABLE];
    d.words.role_presets = vec![RolePreset {
        role: roles::MEMBER,
        powers: vec![CHOOSE],
    }];
    d
}

pub struct LiveFiller;

impl CompiledBody for LiveFiller {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, "the request does not read as its form");
        let args = postcard::from_bytes::<ActInput>(input)
            .map_err(|_| unreadable())?
            .args;
        if name == &HAND_OVER {
            let taker = PortCall::new(HUB_TAKER, HUB_TAKER_TAKE).filled_by(pack_lens::PACK);
            return Ok(Answer {
                output: core.call_port(&taker, &args, None).answered()?,
                ..Answer::default()
            });
        }
        if name == &CHOOSE {
            let (slot, version): (Slot, Id) =
                postcard::from_bytes(&args).map_err(|_| unreadable())?;
            return Ok(Answer {
                output: postcard::to_allocvec(&()).expect("plain data"),
                batch: Batch::new().put(Draft::of(choice_key(&slot), CHOICE, cx.place, &version)),
                ..Answer::default()
            });
        }
        let request: LiveRequest = postcard::from_bytes(&args).map_err(|_| unreadable())?;
        let version = view
            .get(&choice_key(&request.slot))
            .filter(|row| row.place.is_inside(&cx.place))
            .and_then(|row| row.read::<Id>());
        Ok(Answer {
            output: postcard::to_allocvec(&LiveAnswer { version }).expect("plain data"),
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

pub fn vault() -> Vault {
    let mut v = crate::set_up::with_pack(declaration(), LiveFiller);
    v.put_setting(
        pack_lens::keys::LIVE_FILLER,
        core_pack_api::decls::setting::Value::Text(PACK.as_str().into()),
    );
    v
}
