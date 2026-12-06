//! Three example packs for HELD ACTS IN DEPTH (the packs' needs TAG-N10, CHAN-R1, MR-5, H2D), modelled on a pack
//! that calls a model through the model-routing pack under the default asking policy:
//!
//! - [`asker`]: the CALLER. Its verb `asker.ask` names a verb of the hub and a text, calls that verb from its body,
//!   waits on it when it is held, and keeps the reply in a row of its own. `asker.post` posts the same ask as a piece
//!   of the pack's own work, whose try calls the hub's verb or its port (`asker.dispatch`).
//! - [`hub`]: the HUB. `hub.tag` is a one-way send, so a member's call of it is held for its own ask; its body calls
//!   the hub's one-way attempt `hub.attempt` (a send too), which calls the port `hub.slot` filled by the pack the
//!   request names. `hub.tag_sending` does the same through `hub.send`, a verb of ANOTHER class (a legal send).
//!   `hub.note` answers alone. `hub.order` keeps a member's order, and the hub's own job `hub.loop` carries it out
//!   by a nested call of the hub's OWN attempt.
//! - [`serving`]: the FILLER. Its entry for `hub.slot.serve` is a one-way send: every request it serves is counted in
//!   a row of its own (the request that "leaves"). Made under any pack name, with a kept or an unkept answer.
//!
//! Every level writes into the reply whether the core says it was called by a body (`CoreCalls::called_by_a_body`).

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, Version};
use serde::{Deserialize, Serialize};

/// What the caller asks: the hub's verb to call, the filler the hub's port is filled by, and the text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub verb: Name,
    pub filler: Name,
    pub text: String,
}

/// The reply at every level: the words served, and for each level from the innermost out whether the core said it
/// was called by a body.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub answer: String,
    pub by_a_body: Vec<bool>,
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn args_of<T: serde::de::DeserializeOwned>(input: &[u8], word: &Name) -> Result<T, Refusal> {
    let frame: ActInput = postcard::from_bytes(input).map_err(|_| Refusal::new(word.clone(), "the frame does not read"))?;
    postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(word.clone(), "the arguments do not read as their form"))
}

fn framed<T: Serialize>(args: &T) -> Vec<u8> {
    ActInput { args: encode(args), ..ActInput::default() }.encode()
}

/// One level's end: the inner reply with this level's own mark, kept as the answer; a held inner act is waited on.
fn level(inner: Result<Vec<u8>, Option<core_pack_api::HeldAct>>, core: &dyn CoreCalls, word: &Name, batch: Batch) -> Result<Answer, Refusal> {
    match inner {
        Ok(bytes) => {
            let mut reply: Reply = postcard::from_bytes(&bytes).map_err(|_| Refusal::new(word.clone(), "the inner reply does not read"))?;
            reply.by_a_body.push(core.called_by_a_body());
            Ok(Answer { output: encode(&reply), batch, ..Answer::default() })
        }
        Err(Some(held)) => Ok(Answer::waiting_on(held)),
        Err(None) => Err(Refusal::new(word.clone(), "the inner act is done and its answer is not at hand")),
    }
}

fn inner_of(call: InnerCall) -> Result<Result<Vec<u8>, Option<core_pack_api::HeldAct>>, Refusal> {
    match call {
        InnerCall::Done(bytes) => Ok(Ok(bytes)),
        InnerCall::Held(held) => Ok(Err(Some(held))),
        InnerCall::DoneNotAtHand(_) => Ok(Err(None)),
        InnerCall::Refused(refusal) => Err(refusal),
    }
}

/// A port's answer as one level reads it: the bytes, a held fill to wait on, or an answer not at hand.
fn served_by_port(answer: PortAnswer) -> Result<Result<Vec<u8>, Option<core_pack_api::HeldAct>>, Refusal> {
    match answer {
        PortAnswer::Answered(bytes) => Ok(Ok(bytes)),
        PortAnswer::Held(held) => Ok(Err(Some(held))),
        PortAnswer::DoneNotAtHand(_) => Ok(Err(None)),
        other => Err(other.answered().err().unwrap_or_else(|| Refusal::new(Name::new("hub.unreadable"), "the port's answer"))),
    }
}

pub mod asker {
    use super::*;
    pub const PACK: Name = Name::new("asker");
    pub const ASK: Name = Name::new("asker.ask");
    pub const REPLIES: Name = Name::new("asker.replies");
    pub const UNREADABLE: Name = Name::new("asker.unreadable");
    /// A member posts one piece of the pack's own work: an [`Ask`] carried out later by the kind [`DISPATCH`].
    pub const POST: Name = Name::new("asker.post");
    /// The kind of work: a try calls the hub's verb the ask names, or (for `hub.slot.serve`) the hub's port itself,
    /// filled by the pack the ask names, and waits on a held act (a try cannot wait: it fails, and the core tries
    /// again after the word below).
    pub const DISPATCH: Name = Name::new("asker.dispatch");
    /// The same as `ASK` with the words of a page the caller is shown: the input is a [`Quote`]. The body names no
    /// row to the hub; the Gate's own record of what this act read travels with every act below it.
    pub const QUOTE: Name = Name::new("asker.quote");

    /// The input of `QUOTE`: the hub's verb, the filler, and the page (a Memory record) whose words are sent.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Quote {
        pub verb: Name,
        pub filler: Name,
        pub page: core_pack_api::base::fingerprint::Id,
    }
    const ROWS: Name = Name::new("asker.rows");

    pub fn declaration() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(REPLIES, REPLIES, Shape::Table)];
        d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
        let (form_ask, form_reply) = (Name::new("asker.form.ask"), Name::new("asker.form.reply"));
        let dispatch = VerbDecl::write(DISPATCH, form_ask.clone(), form_reply.clone(), classes::STANDING_GRANT_WORK, Undo::Unstated, &[ROWS]).calling(super::hub::SLOT, super::hub::SERVE);
        d.verbs = vec![
            VerbDecl::write(ASK, form_ask.clone(), form_reply.clone(), classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
            VerbDecl::write(POST, form_ask.clone(), form_reply.clone(), classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
            VerbDecl::write(QUOTE, form_ask, form_reply, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
            VerbDecl { callers: core_pack_api::Callers::CoreOnly, ..dispatch },
        ];
        d.work = vec![core_pack_api::WorkDecl::new(DISPATCH).may_be_taken_again(&[Name::new("gate.work_entry_guarded")])];
        // The pack holds the powers of the hub's verbs it calls, beside its caller.
        d.grant_asked.powers = [ASK, POST, QUOTE, DISPATCH, core_pack_api::decls::grant::powers::WORK, super::hub::TAG, super::hub::TAG_SENDING, super::hub::TAG_TWICE, super::hub::NOTE, super::hub::ATTEMPT, super::hub::SEND, super::hub::RELAY_CLEAN, super::hub::HAND_KEY].into_iter().collect();
        d.words.error_words = vec![UNREADABLE];
        d.words.role_presets = vec![RolePreset { role: core_pack_api::decls::grant::roles::MEMBER, powers: vec![ASK, POST, QUOTE] }];
        d
    }

    pub struct Body(Declaration);
    pub fn body() -> Body {
        Body(declaration())
    }

    impl CompiledBody for Body {
        fn pin(&self) -> Pin {
            self.0.pin()
        }
        fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
            if name == &DISPATCH {
                // One try: the ask it carries goes to the hub's port, filled by the pack the ask names.
                let handed = core_pack_api::WorkTry::read(input)?;
                let ask: Ask = postcard::from_bytes(&handed.bytes).map_err(|_| Refusal::new(UNREADABLE, "the work's bytes"))?;
                let inner = match ask.verb == super::hub::SERVE {
                    false => inner_of(core.call_verb(&ask.verb.clone(), &framed(&ask)))?,
                    true => served_by_port(core.call_port(&PortCall::new(super::hub::SLOT, super::hub::SERVE).filled_by(ask.filler.clone()), &encode(&ask), None))?,
                };
                let Ok(bytes) = &inner else { return level(inner, core, &UNREADABLE, Batch::new()) };
                let reply: Reply = postcard::from_bytes(bytes).map_err(|_| Refusal::new(UNREADABLE, "the reply does not read"))?;
                let row = Draft::of(RowKey::new(REPLIES, handed.key), REPLIES, cx.place, &reply);
                return level(inner, core, &UNREADABLE, Batch::new().put(row));
            }
            let ask: Ask = match name == &QUOTE {
                false => args_of(input, &UNREADABLE)?,
                true => {
                    let Quote { verb, filler, page } = args_of(input, &UNREADABLE)?;
                    let key = core_pack_api::rows::memory::record_key(core_pack_api::rows::memory::RecordId(page));
                    let text = view.get(&key).and_then(|row| row.read::<core_pack_api::rows::memory::RecordBody>()).ok_or_else(|| Refusal::new(UNREADABLE, "a page this act is not shown"))?.text;
                    Ask { verb, filler, text }
                }
            };
            if name == &POST {
                return Ok(Answer { output: encode(&Reply { answer: String::new(), by_a_body: Vec::new() }), ..Answer::default() }.enqueuing(DISPATCH, ask.text.as_bytes(), encode(&ask)));
            }
            let inner = inner_of(core.call_verb(&ask.verb.clone(), &framed(&ask)))?;
            let Ok(bytes) = inner else { return level(inner, core, &UNREADABLE, Batch::new()) };
            let reply: Reply = postcard::from_bytes(&bytes).map_err(|_| Refusal::new(UNREADABLE, "the reply does not read"))?;
            let row = Draft::of(RowKey::by_id(REPLIES, cx.act), REPLIES, cx.place, &reply);
            level(Ok(bytes), core, &UNREADABLE, Batch::new().put(row))
        }
        fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }
}

pub mod hub {
    use super::*;
    pub const PACK: Name = Name::new("hub");
    /// A one-way send: a member's call is held for its own ask under the default asking policy. Calls `ATTEMPT`.
    pub const TAG: Name = Name::new("hub.tag");
    /// The same, through `SEND`: an act of another class below the yes.
    pub const TAG_SENDING: Name = Name::new("hub.tag_sending");
    /// The same as `TAG`, with TWO attempts for two requests (the text, and the text again): one yes covers one.
    pub const TAG_TWICE: Name = Name::new("hub.tag_twice");
    /// One-way, and calls nothing: its reply carries what the core says of its caller.
    pub const NOTE: Name = Name::new("hub.note");
    /// The hub's one-way attempt: calls the port, filled by the pack the request names.
    pub const ATTEMPT: Name = Name::new("hub.attempt");
    /// The same as a legal send: another class, and its answer is NOT kept (a paid call whose words must not stay).
    pub const SEND: Name = Name::new("hub.send");
    pub const SLOT: Name = Name::new("hub.slot");
    pub const SERVE: Name = Name::new("hub.slot.serve");
    pub const FORM_ASK: Name = Name::new("hub.form.ask");
    pub const FORM_REPLY: Name = Name::new("hub.form.reply");
    pub const UNREADABLE: Name = Name::new("hub.unreadable");
    /// A member's order, kept in a row of the hub's own and carried out later by the hub's own job `LOOP`.
    pub const ORDER: Name = Name::new("hub.order");
    /// The hub's job: a firing for one order calls the hub's OWN one-way `ATTEMPT` (the packs' need GPU-N1).
    pub const LOOP: Name = Name::new("hub.loop");
    pub const ORDERS: Name = Name::new("hub.orders");
    /// One row per order carried out: the reply.
    pub const CARRIED_OUT: Name = Name::new("hub.carried_out");
    /// A member's draft: an [`Ask`] kept in the hub's one row [`DRAFTS`]`/draft`; a second call writes it again (an
    /// edit, at a new revision).
    pub const DRAFT: Name = Name::new("hub.draft");
    pub const DRAFTS: Name = Name::new("hub.drafts");
    /// A one-way send of the draft (CHAN-R1): its body reads the draft and fills the port BOUND to the draft's row at
    /// the version its view read (`BoundEnvelope::of_row`).
    pub const SEND_DRAFT: Name = Name::new("hub.send_draft");
    /// The run's own put of the draft: reads it and writes it again as it reads (a status flag kept, the content
    /// kept, a new revision).
    pub const MARK: Name = Name::new("hub.mark");
    /// A one-way send that calls `MARK` and then `SEND_DRAFT`: the draft it sends is the one the run itself put.
    /// Deletes the draft's row; `DRAFT` then writes a new row at the same key.
    pub const DROP_DRAFT: Name = Name::new("hub.drop_draft");
    pub const MARK_AND_SEND: Name = Name::new("hub.mark_and_send");
    /// Merge-queue's case (need MQ-N9): ordinary work whose body calls the one-way `SEND_DRAFT` with a frame that
    /// names the draft's row as the row its run will bind (`ActInput::binds`); the held send is waited on.
    pub const SEND_NAMED: Name = Name::new("hub.send_named");
    /// The draft's row: the one row of [`DRAFTS`].
    pub fn draft_key() -> RowKey {
        RowKey::new(DRAFTS, b"draft".to_vec())
    }
    /// The same as `TAG` through the caller's `asker.ask`, a verb of ANOTHER pack that goes with no ask, whose body
    /// calls the hub's attempt the request names.
    pub const TAG_VIA_ASKER: Name = Name::new("hub.tag_via_asker");
    /// A one-way verb that holds the amount its frame names on the line of its place, in [`CREDIT`]; its body calls
    /// `PAID_FIRST` and then `PAID_SECOND`, two one-way verbs that each hold the same amount.
    pub const TAG_PAID: Name = Name::new("hub.tag_paid");
    pub const PAID_FIRST: Name = Name::new("hub.paid_first");
    pub const PAID_SECOND: Name = Name::new("hub.paid_second");
    pub const CREDIT: Name = Name::new("proofs.credit");
    /// Need MR-8: an attempt of ordinary work that first reads the fill its act already started
    /// (`CoreCalls::fill_outcome`) and calls the port only when it started none. It keeps the reply in
    /// [`CARRIED_OUT`] under the ask's text, its answer marked with what the read found.
    pub const ATTEMPT_READ: Name = Name::new("hub.attempt_read");
    /// Need MR-8: reads the fill its act started and calls nothing; answers "none" or "some".
    pub const PEEK: Name = Name::new("hub.peek");
    /// For the scan's doors (need SKILL-N4): a verb that goes with no ask and calls `NOTE` with a CLEAN text of its
    /// own, whatever text it was handed, and waits on it when it is held.
    pub const RELAY_CLEAN: Name = Name::new("hub.relay_clean");
    /// For the scan's doors: a one-way send whose answer is not kept, and which answers a key-shaped value made at
    /// run time, whatever text it was handed.
    pub const HAND_KEY: Name = Name::new("hub.hand_key");
    /// A key-shaped value made at run time, so that no literal of one stands in the repository.
    pub fn key_shaped() -> String {
        format!("AKIA{}", "Q".repeat(16))
    }
    const SENT: Name = Name::new("hub.request_sent");
    const ROWS: Name = Name::new("hub.rows");

    pub fn declaration() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl { name: SENT, guarded: false }, EffectDecl { name: ROWS, guarded: false }];
        d.kinds = vec![KindDecl::new(ORDERS, ORDERS, Shape::Table), KindDecl::new(CARRIED_OUT, CARRIED_OUT, Shape::Table), KindDecl::new(DRAFTS, DRAFTS, Shape::Table)];
        // A pack of another's may name the draft's row in a held call of the hub's verb (need MR-11); no other kind.
        d.named_by_callers = vec![DRAFTS];
        d.jobs = vec![core_pack_api::decls::schedule::JobDecl::new(LOOP, core_pack_api::decls::schedule::When::PerArming).at_its_subject().under_power(core_pack_api::decls::grant::powers::WORK)];
        d.ports_offered = vec![PortDecl::new(SLOT, FORM_ASK, FORM_REPLY).with(PortOperation::new(SERVE, Reach::Inside, FORM_ASK, FORM_REPLY))];
        let one_way = |name: Name, class: Name| VerbDecl::write(name, FORM_ASK, FORM_REPLY, class, Undo::OneWay, &[SENT]);
        let paid = |name: Name| VerbDecl { losses: vec![core_pack_api::decls::setting::Loss::MoneyLeaving], money: Some(core_pack_api::MoneyOut { quote: core_pack_api::Quote::Input { unit: CREDIT }, payer: core_pack_api::PayerLine::OfPlace }), ..one_way(name, classes::OUTBOUND_SEND) };
        d.verbs = vec![
            one_way(TAG, classes::OUTBOUND_SEND),
            one_way(TAG_SENDING, classes::OUTBOUND_SEND),
            one_way(NOTE, classes::OUTBOUND_SEND),
            one_way(TAG_TWICE, classes::OUTBOUND_SEND),
            one_way(TAG_VIA_ASKER, classes::OUTBOUND_SEND),
            paid(TAG_PAID),
            paid(PAID_FIRST),
            paid(PAID_SECOND),
            one_way(SEND_DRAFT, classes::OUTBOUND_SEND).calling(SLOT, SERVE),
            VerbDecl::write(DRAFT, FORM_ASK, FORM_REPLY, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
            VerbDecl::write(MARK, FORM_ASK, FORM_REPLY, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
            one_way(MARK_AND_SEND, classes::OUTBOUND_SEND),
            VerbDecl::write(DROP_DRAFT, FORM_ASK, FORM_REPLY, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
            VerbDecl::write(SEND_NAMED, FORM_ASK, FORM_REPLY, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
            one_way(ATTEMPT, classes::OUTBOUND_SEND).calling(SLOT, SERVE),
            VerbDecl { answer_not_kept: true, ..one_way(SEND, classes::LEGAL_SEND).calling(SLOT, SERVE) },
            VerbDecl::write(ORDER, FORM_ASK, FORM_REPLY, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
            VerbDecl::write(LOOP, FORM_ASK, FORM_REPLY, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
            VerbDecl::write(ATTEMPT_READ, FORM_ASK, FORM_REPLY, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]).calling(SLOT, SERVE),
            VerbDecl::write(PEEK, FORM_ASK, FORM_REPLY, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]).calling(SLOT, SERVE),
            VerbDecl::write(RELAY_CLEAN, FORM_ASK, FORM_REPLY, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
            VerbDecl { answer_not_kept: true, ..one_way(HAND_KEY, classes::LEGAL_SEND) },
        ];
        d.grant_asked.powers = [ATTEMPT, SEND, NOTE, super::asker::ASK, PAID_FIRST, PAID_SECOND, MARK, SEND_DRAFT, core_pack_api::decls::grant::powers::WORK].into_iter().collect();
        d.words.error_words = vec![UNREADABLE];
        d.words.role_presets = vec![RolePreset { role: core_pack_api::decls::grant::roles::MEMBER, powers: vec![TAG, TAG_SENDING, TAG_TWICE, TAG_VIA_ASKER, NOTE, ATTEMPT, SEND, ORDER, DRAFT, SEND_DRAFT, TAG_PAID, PAID_FIRST, PAID_SECOND, MARK, MARK_AND_SEND, DROP_DRAFT, SEND_NAMED, ATTEMPT_READ, PEEK, RELAY_CLEAN, HAND_KEY] }];
        d
    }

    pub struct Body(Declaration);
    pub fn body() -> Body {
        Body(declaration())
    }

    impl CompiledBody for Body {
        fn pin(&self) -> Pin {
            self.0.pin()
        }
        fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
            if name == &LOOP {
                // The firing for one order: the hub's own attempt, waited on when it is held; the reply kept.
                let key = core_pack_api::armed_about(input)?;
                let ask: Ask = view.get(&key).and_then(|row| row.read()).ok_or_else(|| Refusal::new(UNREADABLE, "the order is gone"))?;
                let inner = inner_of(core.call_verb(&ATTEMPT, &framed(&ask)))?;
                let Ok(bytes) = &inner else { return level(inner, core, &UNREADABLE, Batch::new()) };
                let reply: Reply = postcard::from_bytes(bytes).map_err(|_| Refusal::new(UNREADABLE, "the reply does not read"))?;
                let row = Draft::of(RowKey::new(CARRIED_OUT, key.key), CARRIED_OUT, cx.place, &reply);
                return level(inner, core, &UNREADABLE, Batch::new().put(row));
            }
            let ask: Ask = args_of(input, &UNREADABLE)?;
            if name == &ATTEMPT_READ || name == &PEEK {
                let call = PortCall::new(SLOT, SERVE).filled_by(ask.filler.clone());
                let outcome = core.fill_outcome(&call);
                let found = match &outcome {
                    None => "none",
                    Some(PortAnswer::Answered(_)) => "answered",
                    Some(PortAnswer::Held(_)) => "held",
                    Some(_) => "other",
                };
                if name == &PEEK {
                    return Ok(Answer { output: encode(&Reply { answer: found.into(), by_a_body: Vec::new() }), ..Answer::default() });
                }
                let inner = served_by_port(outcome.unwrap_or_else(|| core.call_port(&call, &encode(&ask), None)))?;
                let Ok(bytes) = &inner else { return level(inner, core, &UNREADABLE, Batch::new()) };
                let mut reply: Reply = postcard::from_bytes(bytes).map_err(|_| Refusal::new(UNREADABLE, "the reply does not read"))?;
                reply.answer = format!("{found}: {}", reply.answer);
                let row = Draft::of(RowKey::new(CARRIED_OUT, ask.text.clone().into_bytes()), CARRIED_OUT, cx.place, &reply);
                return Ok(Answer { output: encode(&reply), batch: Batch::new().put(row), ..Answer::default() });
            }
            let draft = draft_key();
            if name == &SEND_NAMED {
                let frame = ActInput { args: encode(&ask), binds: vec![draft], ..ActInput::default() };
                let inner = inner_of(core.call_verb(&SEND_DRAFT, &frame.encode()))?;
                return level(inner, core, &UNREADABLE, Batch::new());
            }
            if name == &DRAFT {
                let expected = view.get(&draft).map_or(Expected::Absent, |row| Expected::Version(row.version()));
                let batch = Batch::new().expect(draft.clone(), expected).put(Draft::of(draft, DRAFTS, cx.place, &ask));
                return Ok(Answer { output: encode(&Reply { answer: String::new(), by_a_body: Vec::new() }), batch, ..Answer::default() });
            }
            if name == &SEND_DRAFT {
                let row = view.get(&draft).ok_or_else(|| Refusal::new(UNREADABLE, "no draft"))?;
                let kept: Ask = row.read().ok_or_else(|| Refusal::new(UNREADABLE, "the draft does not read"))?;
                let bound = core_pack_api::BoundEnvelope::of_row(draft, row.version(), cx.actor.id);
                let inner = served_by_port(core.call_port(&PortCall::new(SLOT, SERVE).filled_by(kept.filler.clone()), &encode(&kept), Some(&bound)))?;
                return level(inner, core, &UNREADABLE, Batch::new());
            }
            if name == &MARK {
                let row = view.get(&draft).ok_or_else(|| Refusal::new(UNREADABLE, "no draft"))?;
                let kept: Ask = row.read().ok_or_else(|| Refusal::new(UNREADABLE, "the draft does not read"))?;
                let batch = Batch::new().expect(draft.clone(), Expected::Version(row.version())).put(Draft::of(draft, DRAFTS, cx.place, &kept));
                return Ok(Answer { output: encode(&Reply { answer: String::new(), by_a_body: Vec::new() }), batch, ..Answer::default() });
            }
            if name == &DROP_DRAFT {
                let row = view.get(&draft).ok_or_else(|| Refusal::new(UNREADABLE, "no draft"))?;
                let batch = Batch::new().expect(draft.clone(), Expected::Version(row.version())).delete(draft);
                return Ok(Answer { output: encode(&Reply { answer: String::new(), by_a_body: Vec::new() }), batch, ..Answer::default() });
            }
            if name == &MARK_AND_SEND {
                let marked = inner_of(core.call_verb(&MARK, &framed(&ask)))?;
                let Ok(_) = &marked else { return level(marked, core, &UNREADABLE, Batch::new()) };
                let inner = inner_of(core.call_verb(&SEND_DRAFT, &framed(&ask)))?;
                return level(inner, core, &UNREADABLE, Batch::new());
            }
            if name == &ORDER {
                let key = RowKey::new(ORDERS, ask.text.clone().into_bytes());
                let answer = Answer { output: encode(&Reply { answer: String::new(), by_a_body: Vec::new() }), batch: Batch::new().put(Draft::of(key.clone(), ORDERS, cx.place, &ask)), ..Answer::default() };
                return Ok(answer.arming(LOOP, key, cx.at));
            }
            let inner = if [NOTE, PAID_FIRST, PAID_SECOND].contains(name) {
                Ok(encode(&Reply { answer: ask.text.clone(), by_a_body: Vec::new() }))
            } else if name == &TAG_PAID {
                // Each verb below is called with the amount this act's own frame named; a held one is waited on.
                let amount = postcard::from_bytes::<ActInput>(input).map_err(|_| Refusal::new(UNREADABLE, "the frame does not read"))?.amount;
                let mut answers = Vec::new();
                for verb in [PAID_FIRST, PAID_SECOND] {
                    match inner_of(core.call_verb(&verb, &ActInput { args: encode(&ask), amount, ..ActInput::default() }.encode()))? {
                        Ok(bytes) => answers.push(postcard::from_bytes::<Reply>(&bytes).map_err(|_| Refusal::new(UNREADABLE, "a reply"))?.answer),
                        held => return level(held, core, &UNREADABLE, Batch::new()),
                    }
                }
                Ok(encode(&Reply { answer: answers.join(" | "), by_a_body: Vec::new() }))
            } else if name == &TAG_TWICE {
                let again = Ask { text: format!("{} again", ask.text), ..ask.clone() };
                let first = inner_of(core.call_verb(&ATTEMPT, &framed(&ask)))?;
                let second = inner_of(core.call_verb(&ATTEMPT, &framed(&again)))?;
                match (first, second) {
                    (Ok(a), Ok(b)) => {
                        let (a, b): (Reply, Reply) = (postcard::from_bytes(&a).map_err(|_| Refusal::new(UNREADABLE, "a reply"))?, postcard::from_bytes(&b).map_err(|_| Refusal::new(UNREADABLE, "a reply"))?);
                        Ok(encode(&Reply { answer: format!("{} | {}", a.answer, b.answer), by_a_body: a.by_a_body }))
                    }
                    (Err(held), _) | (_, Err(held)) => Err(held),
                }
            } else if name == &TAG || name == &TAG_SENDING {
                let below = if name == &TAG { ATTEMPT } else { SEND };
                inner_of(core.call_verb(&below, &framed(&ask)))?
            } else if name == &RELAY_CLEAN {
                inner_of(core.call_verb(&NOTE, &framed(&Ask { text: "a clean text".into(), ..ask })))?
            } else if name == &HAND_KEY {
                Ok(encode(&Reply { answer: key_shaped(), by_a_body: Vec::new() }))
            } else if name == &TAG_VIA_ASKER {
                // The caller's verb keeps the reply in its own row and answers it: the request it makes is this one.
                inner_of(core.call_verb(&super::asker::ASK, &framed(&ask)))?
            } else {
                served_by_port(core.call_port(&PortCall::new(SLOT, SERVE).filled_by(ask.filler.clone()), &encode(&ask), None))?
            };
            level(inner, core, &UNREADABLE, Batch::new())
        }
        fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }
}

pub mod serving {
    use super::*;

    /// The table (and the kind) of the filler's one row: how many requests it served.
    pub fn served(pack: &str) -> Name {
        Name::parse(&format!("{pack}.served")).expect("a name under the pack's own")
    }

    /// The filler `pack`; `unkept`: its entry's answer is not kept (a paid call whose words must not stay).
    pub fn filler(pack: &'static str, unkept: bool) -> (Declaration, Filler) {
        let under = |last: &str| Name::parse(&format!("{pack}.{last}")).expect("a name under the pack's own");
        let mut d = Declaration::new(Name::new(pack), Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(served(pack), served(pack), Shape::Table)];
        d.effects = vec![EffectDecl { name: under("rows"), guarded: false }];
        let entry = VerbDecl { answer_not_kept: unkept, ..VerbDecl::write(under("serve"), super::hub::FORM_ASK, super::hub::FORM_REPLY, classes::OUTBOUND_SEND, Undo::OneWay, &[under("rows")]) };
        d.verbs = vec![entry.filling(super::hub::SLOT, super::hub::SERVE)];
        d.ports_filled = vec![super::hub::SLOT];
        d.grant_asked.powers = [under("serve")].into_iter().collect();
        d.words.error_words = vec![under("unreadable")];
        (d.clone(), Filler(d))
    }

    pub struct Filler(Declaration);

    impl CompiledBody for Filler {
        fn pin(&self) -> Pin {
            self.0.pin()
        }
        fn call(&self, _name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
            let pack = self.0.name.as_str();
            let word = Name::parse(&format!("{pack}.unreadable")).expect("a name");
            let ask: Ask = args_of(input, &word)?;
            let key = RowKey::new(served(pack), b"count".to_vec());
            let before = view.get(&key);
            let count = before.as_ref().and_then(|row| row.read::<u64>()).unwrap_or(0) + 1;
            let expected = before.map_or(Expected::Absent, |row| Expected::Version(row.version()));
            let batch = Batch::new().expect(key.clone(), expected).put(Draft::of(key, served(pack), cx.place, &count));
            let reply = Reply { answer: format!("{pack} served: {}", ask.text), by_a_body: vec![core.called_by_a_body()] };
            Ok(Answer { output: encode(&reply), batch, ..Answer::default() })
        }
        fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }
}
