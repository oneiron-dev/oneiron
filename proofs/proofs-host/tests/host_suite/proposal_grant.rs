use super::runs::read;
use core_checkin::classes;
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_grant::{EndChoice, GrantKind, Reach};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
};
use proofs_host::{Build, Vault, refused};

const PACK_SKETCH: Name = Name::new("sketch");
const KIND_NOTES: Name = Name::new("sketch.notes");
const EFFECT_WRITES: Name = Name::new("sketch.writes");
const EFFECT_RELAYS: Name = Name::new("sketch.relays");
const VERB_JOT: Name = Name::new("sketch.jot");
const VERB_PEEK: Name = Name::new("sketch.peek");
const VERB_RELAY: Name = Name::new("sketch.relay");

struct SketchPack(Pin);

fn sketch_pack() -> (Declaration, SketchPack) {
    let mut d = Declaration::new(PACK_SKETCH, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(KIND_NOTES, KIND_NOTES, Shape::Table)];
    d.effects = [EFFECT_WRITES, EFFECT_RELAYS]
        .into_iter()
        .map(|name| EffectDecl {
            name,
            guarded: false,
        })
        .collect();
    let action = |verb, effect| {
        VerbDecl::write(
            verb,
            Name::new("sketch.text"),
            Name::new("sketch.nothing"),
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[effect],
        )
    };
    d.verbs = vec![
        action(VERB_JOT, EFFECT_WRITES),
        VerbDecl::read(
            VERB_PEEK,
            Name::new("sketch.nothing"),
            Name::new("sketch.list"),
        ),
        action(VERB_RELAY, EFFECT_RELAYS),
    ];
    d.grant_asked = GrantAsked {
        powers: [VERB_JOT, VERB_PEEK, VERB_RELAY].into(),
    };
    let body = SketchPack(d.pin());
    (d, body)
}

impl CompiledBody for SketchPack {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = read::<ActInput>(input, "bad sketch frame")?.args;
        if *name == VERB_JOT {
            let text: String = read(&args, "bad note text")?;
            let key = RowKey::new(KIND_NOTES, cx.act.to_stored().to_vec());
            let batch = Batch::new().put(Draft::of(key, KIND_NOTES, cx.place, &text));
            return Ok(Answer {
                batch,
                ..Answer::default()
            });
        }
        if *name == VERB_PEEK {
            let mut notes: Vec<String> = view
                .scan(&KIND_NOTES, &[])
                .into_iter()
                .map(|(_, row)| row.read::<String>().expect("stored sketch note"))
                .collect();
            notes.sort();
            return Ok(Answer {
                output: postcard::to_allocvec(&notes).expect("encode notes"),
                ..Answer::default()
            });
        }
        if *name == VERB_RELAY {
            let inner = core.call_verb(
                &VERB_JOT,
                &ActInput {
                    args,
                    ..ActInput::default()
                }
                .encode(),
            );
            return match inner {
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(Answer::default()),
                InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
                InnerCall::Refused(r) => Err(r),
            };
        }
        Err(Refusal::new(Name::new("gate.no_such_verb"), "unknown verb"))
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

#[test]
fn agent_proposal_survives_refold() {
    let (decl, body) = sketch_pack();
    let mut vault = Vault::open(Build::default().with_pack(decl.clone(), body));
    vault.install(&decl);
    let place = Place::whole_world(Id::of(Purpose::new("proofs.proposal_grant"), &[b"world"]));
    let scout = vault.agent("Scout");
    let holder = Holder::person(scout.person);
    vault.never_ask_for_reversible_work();
    let grant = vault.give_of_kind(
        holder.clone(),
        None,
        &[VERB_JOT, VERB_PEEK],
        Reach::At(place),
        GrantKind::Proposal {
            end: EndChoice::Default,
        },
    );

    let peek =
        |vault: &mut Vault| vault.done_by::<_, Vec<String>>(Some(scout.key), VERB_PEEK, &(), place);
    let mut notes = Vec::new();
    for proposal in ["first proposal", "second proposal"] {
        let grants: Vec<_> = vault
            .standing_grants()
            .into_iter()
            .filter(|g| g.holder == holder && g.kind.is_proposal())
            .collect();
        let [standing] = grants.as_slice() else {
            panic!("expected one proposal: {grants:?}")
        };
        assert_eq!(standing.id, grant);
        assert_eq!(standing.role, None);
        assert_eq!(
            standing.kind,
            GrantKind::Proposal {
                end: EndChoice::Never
            }
        );
        assert_eq!(peek(&mut vault), notes);
        let missing = refused(vault.call_as(&scout.key, VERB_RELAY, &"denied", place));
        assert_eq!(missing.word, core_grant::words::MISSING_POWER);

        let call = vault.call_as(&scout.key, VERB_JOT, &proposal, place);
        let CallAnswer::Held { held, receipt } = call else {
            panic!("agent proposal must be held: {call:?}");
        };
        assert_eq!(receipt.end, ReceiptEnd::Held);
        assert_eq!(peek(&mut vault), notes, "proposal applied before approval");
        let asks = vault.open_asks();
        let ask = asks
            .iter()
            .find(|a| {
                a.ask == core_checkin::AskId::of(&[&held.0.to_stored(), &a.effect.to_stored()])
            })
            .expect("owner sees the ask of this held act");
        assert_eq!(ask.verb, Some(VERB_JOT));

        vault.answer_the_ask_of(held);
        let applied = vault
            .ticks(8)
            .into_iter()
            .filter(|r| r.call == receipt.call && r.end == ReceiptEnd::Applied)
            .count();
        assert_eq!(applied, 1);
        notes.push(proposal.to_string());
        assert_eq!(peek(&mut vault), notes);
        vault.reopen();
    }
    assert_eq!(peek(&mut vault), notes);
}
