//! The ask of a person for an opening of the Owner's (`checkin.request_opening`): a pack whose verbs are the Owner's,
//! the request, and the Owner's answer by the call the ask itself offers.

use super::{
    Device, Lab, Pack, Rooting, declared, encode, pack_of, pack_with_select_power, table, writes,
};
use core_base::register::{Name, Refusal};
use core_checkin::{ProofKind, Reply};
use core_decls::grant::{EndChoice, GrantId, GrantKind, Holder, Reach};
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_gate::call::{hold_call_for_power, hold_direct_for_power, resume_held};
use core_gate::core_body::part_b::checkin::{ANSWER, AnswerArgs};
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::open::vault_place;
use core_gate::{CallAnswer, CallReq, HeldId};
use core_gate_read::opening::{
    OpeningChoice, OpeningPreview, OpeningRequest, OpeningTarget, REQUEST_OPENING,
};
use core_grant::fold::Give;
use core_pack_api::{ActInput, Answer};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, RowKey};

pub const DOOR: Name = Name::new("door");
/// Three writes that answer the Owner alone, each opened by a key of its own: they keep a row by the tag they are
/// handed ([`Lab::marked`]). The last has a guarded effect.
pub const WRITE: Name = Name::new("door.write");
pub const SECOND: Name = Name::new("door.second");
pub const GUARDED: Name = Name::new("door.guarded");
/// A read that says "closed" to whom the Owner's branch is closed, and how many rows are kept to the Owner.
pub const COUNT: Name = Name::new("door.count");
pub const MARKER: Name = Name::new("door.marker");
pub const GUARDED_EFFECT: Name = Name::new("door.guarded_effect");

/// The declaration of the risky key by which the Owner opens `verb`.
pub fn owner_key(verb: &Name) -> KeyDecl {
    let (no, rule) = (Value::Bool(false), CompareRule::FalseIsStricter);
    let key = super::opening_of(verb).0;
    KeyDecl::new(key, no.clone(), no, rule)
        .at(&[PlaceKind::Vault])
        .risky()
}

pub fn marker(tag: &str) -> RowKey {
    RowKey::new(MARKER, tag.as_bytes().to_vec())
}

/// The declaration of [`door`].
pub fn door_declaration() -> core_pack_api::Declaration {
    let mut d = declared(DOOR, &[COUNT]);
    d.kinds = vec![table(&MARKER)];
    d.named_by_callers.push(MARKER);
    let mut guarded = writes(&DOOR, &GUARDED);
    guarded.effects = [GUARDED_EFFECT].into();
    d.effects.push(core_pack_api::EffectDecl {
        name: GUARDED_EFFECT,
        guarded: true,
    });
    d.verbs
        .extend([writes(&DOOR, &WRITE), writes(&DOOR, &SECOND), guarded]);
    d.act_powers = [WRITE, SECOND, GUARDED, COUNT]
        .into_iter()
        .map(|verb| {
            core_pack_api::ActPowerDecl::shut(verb, core_decls::setting::Loss::SecretLeaving)
        })
        .collect();
    d.words.error_words = vec![Name::new("door.closed")];
    d
}

/// The pack whose verbs are the Owner's.
pub fn door() -> Pack {
    pack_with_select_power(
        door_declaration(),
        |run| {
            let open = run.core.grant_basis().is_granted();
            if *run.verb == COUNT {
                let kept = run.view.scan(&MARKER, b"").len();
                return Ok(super::says(&open.then_some(kept)));
            }
            if !open {
                return Err(Refusal::new(Name::new("door.closed"), "the Owner's alone"));
            }
            let input: ActInput = super::decode(run.input);
            for bound in &input.binds {
                let _ = run.view.get(bound);
            }
            let tag: String = run.args();
            let row = Draft::of(marker(&tag), MARKER, run.cx.place, &run.cx.actor);
            Ok(Answer {
                output: encode(&tag),
                batch: Batch::new().put(row),
                ..Answer::default()
            })
        },
        |verb, _, _, _, _| {
            if *verb == COUNT {
                Ok(core_pack_api::PowerRequirement::optional_act_power())
            } else {
                Ok(core_pack_api::PowerRequirement::act_power())
            }
        },
    )
}

impl Lab {
    /// A vault of this start with [`door`] installed.
    pub fn with_door(start: Rooting) -> Lab {
        Lab::open(start, vec![door()])
    }

    /// The same on a hosted vault: its Owner signs in afresh to install a pack that names risky keys.
    pub fn hosted_with_door() -> Lab {
        let mut lab = Lab::bare(Rooting::Hosted, vec![door()]);
        lab.open_sudo();
        lab.install(&door_declaration());
        lab
    }

    /// The request that the Owner open `verb`: for the act with this tag, or for the key alone.
    pub fn opening_request(&mut self, verb: &Name, tag: Option<&str>, place: Place) -> CallReq {
        let target = tag.map(|tag| OpeningTarget {
            verb: verb.clone(),
            frame: self.frame(verb, encode(&tag), place),
        });
        self.opening_request_of(verb, target, place)
    }

    pub fn opening_request_of(
        &mut self,
        verb: &Name,
        target: Option<OpeningTarget>,
        place: Place,
    ) -> CallReq {
        let request = OpeningRequest {
            key: super::opening_of(verb).0,
            requester_reason: REASON.into(),
            target,
        };
        let frame = self.frame(&REQUEST_OPENING, encode(&request), place);
        self.request(REQUEST_OPENING, frame, place)
    }

    /// `who` asks that the Owner open `verb` at the vault: the request, held.
    #[track_caller]
    pub fn asks_opening(
        &mut self,
        who: &Device,
        verb: &Name,
        tag: Option<&str>,
    ) -> (CallReq, HeldId) {
        let request = self.opening_request(verb, tag, vault_place());
        let held = super::held(self.tell(who, &request)).0;
        (request, held)
    }

    /// `who` asks that the Owner open `verb` at `place` with an attached write carrying `args`.
    #[track_caller]
    pub fn asks_opening_at<T: serde::Serialize>(
        &mut self,
        who: &Device,
        verb: &Name,
        args: &T,
        place: Place,
    ) -> (CallReq, HeldId) {
        let target = OpeningTarget {
            verb: verb.clone(),
            frame: self.frame(verb, encode(args), place),
        };
        let request = self.opening_request_of(verb, Some(target), place);
        let held = super::held(self.tell(who, &request)).0;
        (request, held)
    }

    /// The asks for an opening that wait, as `who` is shown them.
    pub fn openings_asked<'a>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
    ) -> Vec<OpeningPreview> {
        let asks = self.asks(who).into_iter();
        asks.filter_map(|ask| ask.opening).collect()
    }

    /// Parks a direct write call for a missing power through `hold_for_power` with raw frame
    /// arguments (e.g. `pack.install` carrying raw `Declaration::encode()` bytes).
    #[track_caller]
    pub fn hold_direct_power_raw(
        &mut self,
        who: &Device,
        verb: Name,
        args: Vec<u8>,
        place: Place,
    ) -> (CallReq, HeldId) {
        let frame = self.frame(&verb, args, place);
        let mut req = self.request(verb, frame, place);
        let t = self.next();
        req.presented = who.present(&self.gate, req.call, t);
        let held = super::held(hold_direct_for_power(
            &mut self.gate,
            req.clone(),
            t,
            Some(REASON),
        ))
        .0;
        (req, held)
    }

    /// Parks a direct write call for a missing power through `hold_for_power` at `place`.
    #[track_caller]
    pub fn hold_direct_power_at<T: serde::Serialize>(
        &mut self,
        who: &Device,
        verb: Name,
        args: &T,
        place: Place,
    ) -> (CallReq, HeldId) {
        self.hold_direct_power_raw(who, verb, encode(args), place)
    }

    /// Parks a direct write call for a missing power through `hold_for_power` at the vault place.
    #[track_caller]
    pub fn hold_direct_power<T: serde::Serialize>(
        &mut self,
        who: &Device,
        verb: Name,
        args: &T,
    ) -> (CallReq, HeldId) {
        self.hold_direct_power_at(who, verb, args, vault_place())
    }

    /// The last ask for an opening of `verb`, as the Owner is shown it.
    #[track_caller]
    pub fn asked(&mut self, verb: &Name) -> OpeningPreview {
        let (legacy_key, act_power) = super::opening_of(verb);
        let of_verb = |p: &OpeningPreview| p.key == act_power || p.key == legacy_key;
        self.openings_asked(super::OWNER)
            .into_iter()
            .rfind(of_verb)
            .unwrap()
    }

    /// The last missing-power ask targeting `verb` (by attached target verb name), as `who` is
    /// shown it.
    #[track_caller]
    pub fn asked_for_verb<'a>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
        verb: &Name,
    ) -> OpeningPreview {
        self.openings_asked(who)
            .into_iter()
            .rfind(|p| p.target.as_ref().is_some_and(|t| t.verb == *verb))
            .unwrap()
    }

    /// The arguments of an answer to this ask.
    pub fn answer_to(&self, asked: &OpeningPreview, choice: OpeningChoice) -> AnswerArgs {
        let row = core_checkin::read_ask(&self.rows(), asked.ask).unwrap().0;
        AnswerArgs {
            ask: asked.ask,
            reply: choice,
            proof: self.owner_proof(),
            effect: row.act.effect,
        }
    }

    /// What an Owner proves a yes with here: his key where he has one, his hand where he has none.
    fn owner_proof(&self) -> ProofKind {
        match self.start {
            Rooting::Rooted => ProofKind::HolderKey,
            _ => ProofKind::ConfirmByHand,
        }
    }

    /// The call the ask offers an Owner for this choice with this proof.
    #[track_caller]
    pub fn offered(
        &self,
        asked: &OpeningPreview,
        choice: OpeningChoice,
        proof: ProofKind,
    ) -> core_gate::CallId {
        let mut choices = asked.choices.iter();
        let of_choice = choices.find(|c| c.choice == choice && c.proof == proof);
        of_choice.unwrap().call_id
    }

    /// The answer of an Owner by the very call the ask offers him for this choice.
    #[track_caller]
    pub fn choose<'a>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
        asked: &OpeningPreview,
        choice: OpeningChoice,
    ) -> CallAnswer {
        let who = who.into();
        let mut args = self.answer_to(asked, choice);
        if self.start == Rooting::Hosted && who.is_some() {
            args.proof = ProofKind::HolderKey;
        }
        let call = self.offered(asked, choice, args.proof);
        self.answer_by(who, asked, &args, call)
    }

    /// An answer to an ask for an opening, made under this call's id.
    pub fn answer_by<'a>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
        asked: &OpeningPreview,
        args: &AnswerArgs,
        call: core_gate::CallId,
    ) -> CallAnswer {
        let frame = self.frame(&ANSWER, encode(args), asked.place);
        let mut req = self.request(ANSWER, frame, asked.place);
        req.call = call;
        self.tell(who, &req)
    }

    /// The held act run again now, as a tick runs it once its ask is answered.
    pub fn resume(&mut self, held: HeldId) -> CallAnswer {
        let t = self.next();
        resume_held(&mut self.gate, held, t)
    }

    /// An act of the Owner's that is done, or confirmed by him and run at once, with nothing else that waits.
    #[track_caller]
    pub fn settled_alone(&mut self, answer: CallAnswer) {
        if let CallAnswer::Held { held, .. } = answer {
            super::done(self.answer(super::OWNER, held, Reply::ApproveOnce));
            super::done(self.resume(held));
        } else {
            super::done(answer);
        }
    }

    /// Who wrote the row of this tag, if it is there.
    pub fn marked(&self, tag: &str) -> Option<core_decls::grant::Holder> {
        core_rows::store::View::get(&self.rows(), &marker(tag))?.read()
    }

    /// Whether the reason of a request for an opening is still kept anywhere on this machine.
    pub fn keeps_the_reason(&self) -> bool {
        let bytes = REASON.as_bytes();
        let rows = self.rows();
        let mut rows = rows.raw_rows();
        rows.any(|(_, row)| row.body.windows(bytes.len()).any(|w| w == bytes))
    }
}

/// The reason every request for an opening gives.
pub const REASON: &str = "a private reason, for report 42";

pub const SHELF: Name = Name::new("shelf");
/// Non-risky pack writes (no `owner_open` key, unguarded effect) for direct `hold_for_power` tests.
pub const SHELF_WRITE: Name = Name::new("shelf.write");
pub const SHELF_DELETE: Name = Name::new("shelf.delete");
pub const SHELF_NOTE: Name = Name::new("shelf.note");

pub fn shelf_row_key(tag: &str) -> RowKey {
    RowKey::new(SHELF_NOTE, tag.as_bytes().to_vec())
}

pub fn shelf_declaration() -> core_pack_api::Declaration {
    let mut d = declared(SHELF, &[]);
    d.kinds = vec![table(&SHELF_NOTE)];
    d.named_by_callers.push(SHELF_NOTE);
    d.verbs
        .extend([writes(&SHELF, &SHELF_WRITE), writes(&SHELF, &SHELF_DELETE)]);
    d
}

pub fn shelf() -> Pack {
    pack_of(shelf_declaration(), |run| {
        if *run.verb == SHELF_DELETE {
            let tag: String = run.args();
            return Ok(Answer {
                output: encode(&tag),
                batch: Batch::new().delete(shelf_row_key(&tag)),
                ..Answer::default()
            });
        }
        let input: ActInput = super::decode(run.input);
        for bound in &input.binds {
            let _ = run.view.get(bound);
        }
        let (tag, body): (String, String) = run.args();
        let row = Draft::of(shelf_row_key(&tag), SHELF_NOTE, run.cx.place, &body);
        Ok(Answer {
            output: encode(&body),
            batch: Batch::new().put(row),
            ..Answer::default()
        })
    })
}

impl Lab {
    /// A vault of this start with the non-risky [`shelf`] pack installed.
    pub fn with_shelf(start: Rooting) -> Lab {
        Lab::open(start, vec![shelf()])
    }

    /// The body written to `shelf.note` at `tag`, if present.
    pub fn shelf_note(&self, tag: &str) -> Option<String> {
        core_rows::store::View::get(&self.rows(), &shelf_row_key(tag))?.read()
    }

    /// A `shelf.write` call request carrying optional `ActInput::binds` named rows.
    pub fn shelf_write_request(
        &mut self,
        tag: &str,
        body: &str,
        binds: Vec<RowKey>,
        place: Place,
    ) -> CallReq {
        let input = ActInput {
            args: encode(&(tag.to_string(), body.to_string())),
            binds,
            ..ActInput::default()
        };
        self.request(SHELF_WRITE, input.encode(), place)
    }

    /// Parks one direct missing-power call through `hold_call_for_power`.
    pub fn hold_for_power<'a>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
        req: &CallReq,
    ) -> CallAnswer {
        let who = who.into();
        let t = self.next();
        let mut req = req.clone();
        req.presented = self.proof(who, req.call, t);
        hold_call_for_power(&mut self.gate, req, Some(REASON.into()), t)
    }

    /// The Owner's proposal-only Grant (`GrantKind::Proposal`) of these powers over the whole vault.
    pub fn give_proposal(&mut self, holder: Holder, powers: &[Name]) -> GrantId {
        let give = Give::new(
            holder,
            None,
            powers.iter().cloned().collect(),
            Reach::Vault,
            GrantKind::Proposal {
                end: EndChoice::Never,
            },
        );
        let receipt = self.owner(GIVE, &give);
        super::granted(&receipt)
    }
}
