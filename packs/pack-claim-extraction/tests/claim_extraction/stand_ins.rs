//! Synthetic settlement outcomes beside a claim written through Memory.

use super::support::{answer, probe};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::memory::TABLE_CLAIM;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{
    BodyForm, CompiledBody, Declaration, EffectDecl, HookPoint, Phase, Undo, VerbDecl, Version,
};
use pack_claim_extraction::forms::{ItemOutcome, ItemSettled, SettleAsked, Settled};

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

pub fn install_settler(vault: &mut proofs_host::Vault, claim: RowKey) {
    use pack_claim_extraction::{forms::HeldWhy, hooks, verbs};
    let d = settlement();
    let stage = probe(&d, move |call| {
        let asked: SettleAsked = call.args();
        assert_eq!(asked.candidates.len(), 3);
        // The second span is both supported and held. Deliver the outcomes out of order.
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
        let reply = answer(&settled);
        let point = HookPoint {
            verb: call.name.clone(),
            phase: Phase::After,
            args: call.input.to_vec(),
            result: Some(reply.output.clone()),
        };
        let hints = pack_claim_extraction::body()
            .hook(&hooks::HINTS_AFTER_SETTLE, call.cx, call.view, &point)
            .unwrap();
        assert_eq!(
            hints,
            vec![core_pack_api::HookOutcome::Enqueue {
                verb: verbs::SETTLE_HINTS_WORK,
                input: proofs_host::models::encode(&vec![claim.clone()]),
            }]
        );
        // The settling pack cannot read extract.owed. Gate supplies extract's view later.
        let read_outcomes = pack_claim_extraction::body()
            .hook(&hooks::READ_AFTER_SETTLE, call.cx, call.view, &point)
            .unwrap();
        assert!(read_outcomes.is_empty(), "{read_outcomes:?}");
        Ok(reply)
    });
    vault.build = vault.build.clone().with_pack(d.clone(), stage);
    vault.reopen();
    vault.install(&d);
}
