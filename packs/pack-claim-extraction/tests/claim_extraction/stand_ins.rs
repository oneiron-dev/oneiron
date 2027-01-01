//! Synthetic settlement outcomes beside a claim written through Memory.

use super::support::{answer, probe};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::memory::{
    EntityId, KIND_ARCHIVE_MARK, KIND_LINEAGE, NewClaim, NewEntity, Source, Stake, TABLE_CLAIM,
    TABLE_ENTITY, WriteContext,
};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::{Indexed, KindDecl, Shape};
use core_pack_api::{
    Answer, BodyForm, CompiledBody, Declaration, EffectDecl, HookOutcome, HookPoint, Undo,
    VerbDecl, Version, read_input,
};

pub const STATE: Name = Name::new("fact.state");
const TOPIC: Name = Name::new("fact.topic");
const CLAIM: Name = Name::new("fact.claim");
const ROWS: Name = Name::new("fact.rows");

pub fn fact() -> (Declaration, impl CompiledBody) {
    let mut d = Declaration::new(Name::new("fact"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let mut topic = KindDecl::new(TOPIC, TABLE_ENTITY, Shape::Entity { document: None });
    topic.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let mut claim = KindDecl::new(CLAIM, TABLE_CLAIM, Shape::Claim);
    claim.indexed = Indexed {
        words: true,
        vector: false,
        graph: false,
    };
    claim.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    d.kinds = vec![topic.clone(), claim.clone()];
    d.effects = vec![EffectDecl {
        name: ROWS,
        guarded: false,
    }];
    d.verbs = vec![VerbDecl::write(
        STATE,
        Name::new("fact.form.state"),
        Name::new("fact.form.stated"),
        classes::REVERSIBLE_WORK,
        Undo::Unstated,
        &[ROWS],
    )];
    let state = d.verbs[0].clone();
    let body = probe(&d, move |call| {
        assert_eq!(call.name, &STATE);
        let cx = call.cx;
        let frame = read_input(&state, &cx.place, call.input)?;
        let (label, value): (String, String) = proofs_host::decode(&frame.args);
        let memory = call.core.memory();
        let writer = WriteContext {
            writer: memory
                .writer()
                .expect("the Gate provides this act's writer"),
            at: cx.at,
        };
        let entity = NewEntity {
            origin: format!("topic/{label}").into_bytes(),
            place: cx.place,
            label,
            fields: Default::default(),
            level: level::PRIVATE,
            document: None,
            source: Source::UserStated,
            written_from: Vec::new(),
        };
        let fact = NewClaim {
            subject: EntityId(proofs_host::models::id("replaced-by-entity")),
            predicate: Name::new("fact.says"),
            value,
            holds: Window::ALWAYS,
            place: cx.place,
            source: Source::UserStated,
            stake: Stake::Ordinary,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: cx.act.to_stored().to_vec(),
        };
        let (EntityId(topic), claims, batch) = memory.put_entity_with_claims(
            call.view,
            &topic,
            &writer,
            entity,
            vec![(&claim, fact)],
        )?;
        let [claim] = claims.as_slice() else {
            panic!("expected one claim")
        };
        Ok(Answer {
            batch,
            ..answer(&(topic, claim.0))
        })
    });
    (d, body)
}

fn settlement() -> Declaration {
    let mut d = Declaration::new(Name::new("consolidate"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let effect = Name::new("consolidate.belief");
    d.effects.push(EffectDecl {
        name: effect.clone(),
        guarded: false,
    });
    d.verbs.push(VerbDecl::write(
        pack_claim_extraction::theirs::CONSOLIDATE_SETTLE,
        Name::new("consolidate.form.settle_asked"),
        Name::new("consolidate.form.settled"),
        classes::REVERSIBLE_WORK,
        Undo::Unstated,
        &[effect],
    ));
    d
}

pub fn install_supporter(v: &mut proofs_host::Vault) {
    use core_pack_api::rows::store::RowKey;
    use pack_claim_extraction::forms::{ItemOutcome, ItemSettled, SettleAsked, Settled};
    let d = settlement();
    let body = probe(&d, |call| {
        let asked: SettleAsked = call.args();
        assert_eq!(asked.candidates.len(), 1);
        let head = RowKey::by_id(TABLE_CLAIM, proofs_host::models::id("settled-head"));
        let item = ItemSettled {
            candidate: 0,
            outcome: ItemOutcome::Supported { head },
        };
        Ok(answer(&Settled {
            round: None,
            items: vec![item],
        }))
    });
    v.build = v.build.clone().with_pack(d.clone(), body);
    v.reopen();
    v.install(&d);
}

/// The settlement wire with a real claim written by `fact.state`. Gate runs the declared
/// hooks and dispatches the two pieces of work; only the round's decisions are scripted.
pub fn install_settler(vault: &mut proofs_host::Vault) {
    use core_pack_api::rows::memory::{ClaimId, claim_key};
    use core_pack_api::{InnerCall, Phase};
    use pack_claim_extraction::{forms::*, hooks, verbs};
    use proofs_host::openings::plain;
    use proofs_host::{decode, models::encode};

    let mut d = settlement();
    d.grant_asked.powers.insert(STATE);
    let stage = probe(&d, |call| {
        let asked: SettleAsked = call.args();
        let (cx, view) = (call.cx, call.view);
        let args = plain(&("survey", &asked.candidates[0].value));
        let result = call.core.call_verb(&STATE, &args.encode());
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
            verb: call.name.clone(),
            phase: Phase::After,
            args: call.input.to_vec(),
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
        Ok(Answer {
            output,
            ..Answer::default()
        })
    });
    vault.build = vault.build.clone().with_pack(d.clone(), stage);
    vault.reopen();
    vault.install(&d);
}
