//! The asker waits on the hub. A relay sends clean input to a child,
//! while each paid child asks for its parent's entire amount.

use super::{Act, Example, answer};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape};
use core_pack_api::{
    ActInput, Answer, BodyForm, Declaration, EffectDecl, InnerCall, PortDecl, PortOperation, Reach, RolePreset, Undo,
    VerbDecl, Version,
};
use proofs_host::openings::plain;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub verb: Name,
    pub filler: Name,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Reply {
    pub answer: String,
    pub by_a_body: Vec<bool>,
}

fn request(input: &[u8], word: Name) -> Result<(Ask, Option<u64>), Refusal> {
    let frame: ActInput =
        postcard::from_bytes(input).map_err(|_| Refusal::new(word.clone(), "the frame does not read"))?;
    let ask =
        postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(word, "the arguments do not read as their form"))?;
    Ok((ask, frame.amount))
}

fn pending(inner: InnerCall, word: Name) -> Result<Answer, Refusal> {
    match inner {
        InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
        InnerCall::Refused(refusal) => Err(refusal),
        InnerCall::DoneNotAtHand(_) => Err(Refusal::new(word, "the inner act is done and its answer is not at hand")),
        InnerCall::Done(_) => unreachable!("a completed child has a reply"),
    }
}

pub mod asker {
    use super::*;
    pub const PACK: Name = Name::new("asker");
    pub const ASK: Name = Name::new("asker.ask");
    pub const REPLIES: Name = Name::new("asker.replies");
    pub const UNREADABLE: Name = Name::new("asker.unreadable");
    pub const POST: Name = Name::new("asker.post");
    pub const DISPATCH: Name = Name::new("asker.dispatch");
    pub const QUOTE: Name = Name::new("asker.quote");
    const ROWS: Name = Name::new("asker.rows");

    pub fn declaration() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(REPLIES, REPLIES, Shape::Table)];
        d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
        let (form_ask, form_reply) = (Name::new("asker.form.ask"), Name::new("asker.form.reply"));
        let dispatch = VerbDecl::write(
            DISPATCH,
            form_ask.clone(),
            form_reply.clone(),
            classes::STANDING_GRANT_WORK,
            Undo::Unstated,
            &[ROWS],
        )
        .calling(super::hub::SLOT, super::hub::SERVE);
        d.verbs = vec![
            VerbDecl::write(
                ASK,
                form_ask.clone(),
                form_reply.clone(),
                classes::REVERSIBLE_WORK,
                Undo::Unstated,
                &[ROWS],
            ),
            VerbDecl::write(
                POST,
                form_ask.clone(),
                form_reply.clone(),
                classes::REVERSIBLE_WORK,
                Undo::Unstated,
                &[ROWS],
            ),
            VerbDecl::write(QUOTE, form_ask, form_reply, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
            VerbDecl { callers: core_pack_api::Callers::CoreOnly, ..dispatch },
        ];
        d.work =
            vec![core_pack_api::WorkDecl::new(DISPATCH).may_be_taken_again(&[Name::new("gate.work_entry_guarded")])];
        // The pack holds the powers of the hub's verbs it calls, beside its caller.
        d.grant_asked.powers = [
            ASK,
            POST,
            QUOTE,
            DISPATCH,
            core_pack_api::decls::grant::powers::WORK,
            super::hub::TAG,
            super::hub::TAG_SENDING,
            super::hub::TAG_TWICE,
            super::hub::NOTE,
            super::hub::ATTEMPT,
            super::hub::SEND,
            super::hub::RELAY_CLEAN,
            super::hub::HAND_KEY,
        ]
        .into_iter()
        .collect();
        d.words.error_words = vec![UNREADABLE];
        d.words.role_presets = vec![RolePreset {
            role: core_pack_api::decls::grant::roles::MEMBER,
            powers: vec![ASK, POST, QUOTE],
        }];
        d
    }

    pub(super) fn call(Act { name, cx, core, input, .. }: Act<'_>) -> Result<Answer, Refusal> {
        assert_eq!(name, &ASK);
        let (ask, _) = request(input, UNREADABLE)?;
        let inner = core.call_verb(&ask.verb, &plain(&ask).encode());
        let InnerCall::Done(bytes) = inner else {
            return pending(inner, UNREADABLE);
        };
        let mut reply: Reply =
            postcard::from_bytes(&bytes).map_err(|_| Refusal::new(UNREADABLE, "the reply does not read"))?;
        let row = Draft::of(RowKey::by_id(REPLIES, cx.act), REPLIES, cx.place, &reply);
        reply.by_a_body.push(core.called_by_a_body());
        Ok(answer(&reply, Batch::new().put(row)))
    }
}

pub mod hub {
    use super::*;
    pub const PACK: Name = Name::new("hub");
    pub const TAG: Name = Name::new("hub.tag");
    pub const TAG_SENDING: Name = Name::new("hub.tag_sending");
    pub const TAG_TWICE: Name = Name::new("hub.tag_twice");
    pub const NOTE: Name = Name::new("hub.note");
    pub const ATTEMPT: Name = Name::new("hub.attempt");
    pub const SEND: Name = Name::new("hub.send");
    pub const SLOT: Name = Name::new("hub.slot");
    pub const SERVE: Name = Name::new("hub.slot.serve");
    pub const FORM_ASK: Name = Name::new("hub.form.ask");
    pub const FORM_REPLY: Name = Name::new("hub.form.reply");
    pub const UNREADABLE: Name = Name::new("hub.unreadable");
    pub const ORDER: Name = Name::new("hub.order");
    pub const LOOP: Name = Name::new("hub.loop");
    pub const ORDERS: Name = Name::new("hub.orders");
    pub const CARRIED_OUT: Name = Name::new("hub.carried_out");
    pub const DRAFT: Name = Name::new("hub.draft");
    pub const DRAFTS: Name = Name::new("hub.drafts");
    pub const SEND_DRAFT: Name = Name::new("hub.send_draft");
    pub const MARK: Name = Name::new("hub.mark");
    pub const DROP_DRAFT: Name = Name::new("hub.drop_draft");
    pub const MARK_AND_SEND: Name = Name::new("hub.mark_and_send");
    pub const SEND_NAMED: Name = Name::new("hub.send_named");
    pub const TAG_VIA_ASKER: Name = Name::new("hub.tag_via_asker");
    pub const TAG_PAID: Name = Name::new("hub.tag_paid");
    pub const PAID_FIRST: Name = Name::new("hub.paid_first");
    pub const PAID_SECOND: Name = Name::new("hub.paid_second");
    pub const CREDIT: Name = Name::new("proofs.credit");
    pub const ATTEMPT_READ: Name = Name::new("hub.attempt_read");
    pub const PEEK: Name = Name::new("hub.peek");
    pub const RELAY_CLEAN: Name = Name::new("hub.relay_clean");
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
        d.effects = vec![
            EffectDecl { name: SENT, guarded: false },
            EffectDecl { name: ROWS, guarded: false },
        ];
        d.kinds = vec![
            KindDecl::new(ORDERS, ORDERS, Shape::Table),
            KindDecl::new(CARRIED_OUT, CARRIED_OUT, Shape::Table),
            KindDecl::new(DRAFTS, DRAFTS, Shape::Table),
        ];
        // A pack of another's may name the draft's row in a held call of the hub's verb (need MR-11); no other kind.
        d.named_by_callers = vec![DRAFTS];
        d.jobs = vec![
            core_pack_api::decls::schedule::JobDecl::new(LOOP, core_pack_api::decls::schedule::When::PerArming)
                .at_its_subject()
                .under_power(core_pack_api::decls::grant::powers::WORK),
        ];
        d.ports_offered = vec![PortDecl::new(SLOT, FORM_ASK, FORM_REPLY).with(PortOperation::new(
            SERVE,
            Reach::Inside,
            FORM_ASK,
            FORM_REPLY,
        ))];
        let one_way =
            |name: Name, class: Name| VerbDecl::write(name, FORM_ASK, FORM_REPLY, class, Undo::OneWay, &[SENT]);
        let write =
            |name| VerbDecl::write(name, FORM_ASK, FORM_REPLY, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]);
        let paid = |name: Name| VerbDecl {
            losses: vec![core_pack_api::decls::setting::Loss::MoneyLeaving],
            money: Some(core_pack_api::MoneyOut {
                quote: core_pack_api::Quote::Input { unit: CREDIT },
                payer: core_pack_api::PayerLine::OfPlace,
            }),
            ..one_way(name, classes::OUTBOUND_SEND)
        };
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
            write(DRAFT),
            write(MARK),
            one_way(MARK_AND_SEND, classes::OUTBOUND_SEND),
            write(DROP_DRAFT),
            write(SEND_NAMED),
            one_way(ATTEMPT, classes::OUTBOUND_SEND).calling(SLOT, SERVE),
            VerbDecl {
                answer_not_kept: true,
                ..one_way(SEND, classes::LEGAL_SEND).calling(SLOT, SERVE)
            },
            write(ORDER),
            write(LOOP),
            write(ATTEMPT_READ).calling(SLOT, SERVE),
            write(PEEK).calling(SLOT, SERVE),
            write(RELAY_CLEAN),
            VerbDecl { answer_not_kept: true, ..one_way(HAND_KEY, classes::LEGAL_SEND) },
        ];
        d.grant_asked.powers = [
            ATTEMPT,
            SEND,
            NOTE,
            super::asker::ASK,
            PAID_FIRST,
            PAID_SECOND,
            MARK,
            SEND_DRAFT,
            core_pack_api::decls::grant::powers::WORK,
        ]
        .into_iter()
        .collect();
        d.words.error_words = vec![UNREADABLE];
        d.words.role_presets = vec![RolePreset {
            role: core_pack_api::decls::grant::roles::MEMBER,
            powers: vec![
                TAG,
                TAG_SENDING,
                TAG_TWICE,
                TAG_VIA_ASKER,
                NOTE,
                ATTEMPT,
                SEND,
                ORDER,
                DRAFT,
                SEND_DRAFT,
                TAG_PAID,
                PAID_FIRST,
                PAID_SECOND,
                MARK,
                MARK_AND_SEND,
                DROP_DRAFT,
                SEND_NAMED,
                ATTEMPT_READ,
                PEEK,
                RELAY_CLEAN,
                HAND_KEY,
            ],
        }];
        d
    }

    pub(super) fn call(Act { name, core, input, .. }: Act<'_>) -> Result<Answer, Refusal> {
        let (ask, amount) = request(input, UNREADABLE)?;
        let mut reply = if name == &TAG_PAID {
            let frame = ActInput { amount, ..plain(&ask) }.encode();
            let mut answers = Vec::new();
            for verb in [PAID_FIRST, PAID_SECOND] {
                let inner = core.call_verb(&verb, &frame);
                let InnerCall::Done(bytes) = inner else {
                    return pending(inner, UNREADABLE);
                };
                let reply: Reply = postcard::from_bytes(&bytes).map_err(|_| Refusal::new(UNREADABLE, "a reply"))?;
                answers.push(reply.answer);
            }
            Reply { answer: answers.join(" | "), by_a_body: Vec::new() }
        } else if name == &RELAY_CLEAN {
            let clean = Ask { text: "a clean text".into(), ..ask };
            let inner = core.call_verb(&NOTE, &plain(&clean).encode());
            let InnerCall::Done(bytes) = inner else {
                return pending(inner, UNREADABLE);
            };
            postcard::from_bytes(&bytes).map_err(|_| Refusal::new(UNREADABLE, "the inner reply does not read"))?
        } else {
            assert!([NOTE, PAID_FIRST, PAID_SECOND].contains(name), "unexpected hub call: {name}");
            Reply { answer: ask.text, by_a_body: Vec::new() }
        };
        reply.by_a_body.push(core.called_by_a_body());
        Ok(answer(&reply, Batch::new()))
    }
}

const SERVER: Name = Name::new("server");
const SERVED: Name = Name::new("server.served");
const ROWS: Name = Name::new("server.rows");
const SERVE: Name = Name::new("server.serve");
const UNREADABLE: Name = Name::new("server.unreadable");

fn server() -> Declaration {
    let mut d = Declaration::new(SERVER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(SERVED, SERVED, Shape::Table)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    let entry = VerbDecl::write(SERVE, hub::FORM_ASK, hub::FORM_REPLY, classes::OUTBOUND_SEND, Undo::OneWay, &[ROWS]);
    d.verbs = vec![entry.filling(hub::SLOT, hub::SERVE)];
    d.ports_filled = vec![hub::SLOT];
    d.grant_asked.powers = [SERVE].into_iter().collect();
    d.words.error_words = vec![UNREADABLE];
    d
}

fn serve(Act { cx, view, input, core, .. }: Act<'_>) -> Result<Answer, Refusal> {
    let (ask, _) = request(input, UNREADABLE)?;
    let key = RowKey::new(SERVED, b"count".to_vec());
    let before = view.get(&key);
    let count = before.as_ref().map_or(0, |row| row.read::<u64>().expect("a count")) + 1;
    let expected = before.map_or(Expected::Absent, |row| Expected::Version(row.version()));
    let batch = Batch::new()
        .expect(key.clone(), expected)
        .put(Draft::of(key, SERVED, cx.place, &count));
    let reply = Reply {
        answer: format!("server served: {}", ask.text),
        by_a_body: vec![core.called_by_a_body()],
    };
    Ok(answer(&reply, batch))
}

pub fn vault() -> proofs_host::Vault {
    let (asker, hub, server) = (asker::declaration(), hub::declaration(), server());
    let build = proofs_host::Build::default()
        .with_pack(asker.clone(), Example(asker.clone(), asker::call))
        .with_pack(hub.clone(), Example(hub.clone(), hub::call))
        .with_pack(server.clone(), Example(server.clone(), serve));
    let mut vault = proofs_host::Vault::open(build);
    for declaration in [hub, server, asker] {
        vault.install(&declaration);
    }
    vault
}
