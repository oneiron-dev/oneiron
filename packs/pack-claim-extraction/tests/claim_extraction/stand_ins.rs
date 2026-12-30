//! A small test pack in the place of the pack whose claims the hints hang on (`memory-consolidation` is not
//! built): it states one claim about a topic by Memory's own move, as a settled candidate would land.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::memory::{EntityId, KIND_ARCHIVE_MARK, KIND_LINEAGE, NewClaim, NewEntity, Source, Stake, TABLE_CLAIM, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::{Indexed, KindDecl, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version, read_input};

pub const STATE: Name = Name::new("fact.state");
const TOPIC: Name = Name::new("fact.topic");
const CLAIM: Name = Name::new("fact.claim");
const ROWS: Name = Name::new("fact.rows");

pub fn fact() -> (Declaration, FactBody) {
    let mut d = Declaration::new(Name::new("fact"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let mut topic = KindDecl::new(TOPIC, TABLE_ENTITY, Shape::Entity { document: None });
    topic.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let mut claim = KindDecl::new(CLAIM, TABLE_CLAIM, Shape::Claim);
    claim.indexed = Indexed { words: true, vector: false, graph: false };
    claim.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    d.kinds = vec![topic, claim];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    d.verbs = vec![VerbDecl::write(STATE, Name::new("fact.form.state"), Name::new("fact.form.stated"), classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS])];
    let pin = d.pin();
    (d.clone(), FactBody { d, pin })
}

pub struct FactBody {
    d: Declaration,
    pin: Pin,
}

impl CompiledBody for FactBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let frame = read_input(&self.d.verbs[0], &cx.place, input)?;
        let (topic, value): (String, String) = postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(Name::new("fact.unreadable"), "args"))?;
        assert_eq!(name, &STATE);
        let kind = |n: &Name| self.d.kinds.iter().find(|k| &k.name == n).expect("declared");
        let writer = WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Human }), at: cx.at };
        let entity = NewEntity { origin: format!("topic/{topic}").into_bytes(), place: cx.place, label: topic, fields: Default::default(), level: level::PRIVATE, document: None, source: Source::UserStated, written_from: Vec::new() };
        let claim = NewClaim { subject: EntityId(Id::of(core_pack_api::base::fingerprint::Purpose::new("fact.none"), &[])), predicate: Name::new("fact.says"), value, holds: Window::ALWAYS, place: cx.place, source: Source::UserStated, stake: Stake::Ordinary, level: level::PRIVATE, written_from: Vec::new(), origin: cx.act.to_stored().to_vec() };
        let (EntityId(topic), claims, batch) = core.memory().put_entity_with_claims(view, kind(&TOPIC), &writer, entity, vec![(kind(&CLAIM), claim)])?;
        Ok(Answer { output: postcard::to_allocvec(&(topic, claims[0].0)).expect("plain"), batch, ..Answer::default() })
    }

    fn hook(&self, hook: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(Name::new("fact.no_hook"), format!("{hook}")))
    }
}

/// The settlement wire with a real claim written by `fact.state`. Gate runs the declared
/// hooks and dispatches the two pieces of work; only the round's decisions are scripted.
pub fn install_settler(vault: &mut proofs_host::Vault) {
    use core_pack_api::rows::memory::{ClaimId, claim_key};
    use core_pack_api::{ActInput, InnerCall, Phase};
    use pack_claim_extraction::{forms::*, hooks, theirs, verbs};
    use proofs_host::openings::{overlaid, plain};
    use proofs_host::{decode, models::encode};

    let mut d = Declaration::new(Name::new("consolidate"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let effect = Name::new("consolidate.belief");
    d.effects.push(EffectDecl {
        name: effect.clone(),
        guarded: false,
    });
    d.verbs.push(VerbDecl::write(
        theirs::CONSOLIDATE_SETTLE,
        Name::new("consolidate.form.settle_asked"),
        Name::new("consolidate.form.settled"),
        classes::REVERSIBLE_WORK,
        Undo::Unstated,
        &[effect],
    ));
    d.grant_asked.powers.insert(STATE);
    let (_, caller) = proofs_host::calling_pack::calling_any([]);
    let stage = overlaid(&d, caller, |_, verb, cx, view, input, core| {
        let frame: ActInput = decode(input);
        let asked: SettleAsked = decode(&frame.args);
        let args = plain(&("survey", &asked.candidates[0].value));
        let result = core.call_verb(&STATE, &args.encode());
        let InnerCall::Done(bytes) = result else {
            panic!("{result:?}")
        };
        let (topic, id): (Id, Id) = decode(&bytes);
        let claim = claim_key(EntityId(topic), ClaimId(id));
        // Items deliberately out of order: the second span is supported AND held.
        let settled = Settled {
            round: None,
            items: vec![
                ItemSettled {
                    candidate: 2,
                    outcome: ItemOutcome::Held {
                        why: HeldWhy::Soaking,
                    },
                },
                ItemSettled {
                    candidate: 0,
                    outcome: ItemOutcome::NewClaim {
                        claim: claim.clone(),
                    },
                },
                ItemSettled {
                    candidate: 1,
                    outcome: ItemOutcome::Supported {
                        head: claim.clone(),
                    },
                },
            ],
        };
        let output = encode(&settled);
        let point = HookPoint {
            verb: verb.clone(),
            phase: Phase::After,
            args: input.to_vec(),
            result: Some(output.clone()),
        };
        let hints_outcomes = pack_claim_extraction::body()
            .hook(&hooks::HINTS_AFTER_SETTLE, cx, view, &point)
            .unwrap();
        assert_eq!(
            hints_outcomes,
            vec![HookOutcome::Enqueue {
                verb: verbs::SETTLE_HINTS_WORK,
                input: encode(&vec![claim]),
            }]
        );
        // `view` here belongs to `consolidate` and cannot see `extract.owed`, so calling
        // `READ_AFTER_SETTLE` with it fails closed; Gate invokes the hook with `extract`'s own
        // view right after this call returns, and the test asserts `SETTLE_READ_WORK` lands.
        let read_outcomes = pack_claim_extraction::body()
            .hook(&hooks::READ_AFTER_SETTLE, cx, view, &point)
            .unwrap();
        assert!(read_outcomes.is_empty(), "{read_outcomes:?}");
        Some(Ok(Answer {
            output,
            ..Answer::default()
        }))
    });
    vault.build = vault.build.clone().with_pack(d.clone(), stage);
    vault.reopen();
    vault.install(&d);
}
