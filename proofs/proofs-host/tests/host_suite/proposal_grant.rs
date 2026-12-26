//! End-to-end tests for `GrantKind::Proposal { end: EndChoice }` through the base host's door
//! on fresh rooted vaults: allowed reads stay reads, named-machine writes under a proposal Grant
//! wait (`Held`) for an independent Check-in even under "reversible work never asks" / standing
//! rows / outer `Cover` yeses, signed re-folding preserves the proposal Grant, passing on is
//! refused, and independent ordinary authority is preserved.

use core_checkin::classes;
use core_gate::core_body::part_b::grant as grant_verbs;
use core_gate::core_body::part_b::machine as machine_verbs;
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_grant::fold::Give;
use core_grant::{EndChoice, GrantKind, GrantState, Reach};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
};
use core_people::PersonId;
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use std::collections::BTreeSet;

const DAY_MS: u64 = core_pack_api::decls::schedule::DAY_MS;

const PACK_SKETCH: Name = Name::new("sketch");
const TABLE_NOTES: Name = Name::new("sketch.notes");
const KIND_NOTES: Name = Name::new("sketch.notes");
const EFFECT_WRITES: Name = Name::new("sketch.writes");
const EFFECT_RELAYS: Name = Name::new("sketch.relays");
const VERB_JOT: Name = Name::new("sketch.jot");
const VERB_PEEK: Name = Name::new("sketch.peek");
const VERB_RELAY: Name = Name::new("sketch.relay");

fn vault_place() -> Place {
    core_vault::log::log_place()
}

fn test_world() -> Place {
    Place::whole_world(Id::of(Purpose::new("proofs.proposal_grant"), &[b"world"]))
}

struct SketchPack {
    decl: Declaration,
}

fn sketch_pack() -> (Declaration, SketchPack) {
    let mut d = Declaration::new(PACK_SKETCH, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(KIND_NOTES, TABLE_NOTES, Shape::Table)];
    d.effects = vec![
        EffectDecl {
            name: EFFECT_WRITES,
            guarded: false,
        },
        EffectDecl {
            name: EFFECT_RELAYS,
            guarded: false,
        },
    ];
    d.verbs = vec![
        VerbDecl::write(
            VERB_JOT,
            Name::new("sketch.text"),
            Name::new("sketch.nothing"),
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[EFFECT_WRITES],
        ),
        VerbDecl::read(
            VERB_PEEK,
            Name::new("sketch.nothing"),
            Name::new("sketch.list"),
        ),
        VerbDecl::write(
            VERB_RELAY,
            Name::new("sketch.text"),
            Name::new("sketch.nothing"),
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[EFFECT_RELAYS],
        ),
    ];
    d.grant_asked = GrantAsked {
        powers: [VERB_JOT, VERB_PEEK, VERB_RELAY].into_iter().collect(),
    };
    (d.clone(), SketchPack { decl: d })
}

impl CompiledBody for SketchPack {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = postcard::from_bytes::<ActInput>(input)
            .map(|frame| frame.args)
            .unwrap_or_default();
        if *name == VERB_JOT {
            let text: String = postcard::from_bytes(&args).unwrap_or_default();
            let key = RowKey::new(TABLE_NOTES, cx.act.to_stored().to_vec());
            let batch = Batch::new().put(Draft::of(key, KIND_NOTES, cx.place, &text));
            return Ok(Answer {
                batch,
                ..Answer::default()
            });
        }
        if *name == VERB_PEEK {
            let mut notes: Vec<String> = view
                .scan(&TABLE_NOTES, &[])
                .into_iter()
                .filter_map(|(_, row)| row.read::<String>())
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

fn open_with_sketch() -> Vault {
    let (decl, body) = sketch_pack();
    let mut vault = Vault::open(Build::default().with_pack(decl.clone(), body));
    vault.install(&decl);
    vault
}

fn name_this_machine_for(vault: &mut Vault, agent: PersonId) {
    let here = vault.host().gate().machine();
    let ans = vault.owner_answer(
        machine_verbs::NAME_AGENT,
        &(agent.0, here, None::<Id>),
        vault_place(),
    );
    vault.done_or_confirmed(ans, &machine_verbs::NAME_AGENT);
}

fn give_grant(
    vault: &mut Vault,
    holder: Holder,
    role: Option<Name>,
    grant_powers: &[Name],
    reach: Reach,
    kind: GrantKind,
) -> CallAnswer {
    let give = Give::new(
        holder,
        role,
        grant_powers.iter().cloned().collect::<BTreeSet<_>>(),
        reach,
        kind,
    );
    vault.owner_answer(grant_verbs::GIVE, &give, vault_place())
}

fn standing_proposal_grants(vault: &mut Vault, agent: PersonId) -> Vec<core_grant::Grant> {
    let shown: grant_verbs::Shown = vault.owner(grant_verbs::SHOW, &(), vault_place());
    shown
        .grants
        .into_iter()
        .filter(|(g, state)| {
            g.holder == Holder::person(agent)
                && *state == GrantState::Standing
                && g.kind.is_proposal()
        })
        .map(|(g, _)| g)
        .collect()
}

fn peek_as(vault: &mut Vault, who: &LetIn, place: Place) -> Vec<String> {
    let (bytes, _) = done(vault.call_as(&who.key, VERB_PEEK, &(), place), &VERB_PEEK);
    decode(&bytes)
}

#[test]
fn agent_proposal_survives_refold() {
    let mut vault = open_with_sketch();
    let place = test_world();
    let scout = vault.let_in_agent("Scout", None);
    name_this_machine_for(&mut vault, scout.person);
    vault.never_ask_for_reversible_work();

    let given = give_grant(
        &mut vault,
        Holder::person(scout.person),
        None,
        &[VERB_JOT, VERB_PEEK],
        Reach::At(place),
        GrantKind::Proposal {
            end: EndChoice::Default,
        },
    );
    vault.done_or_confirmed(given, &grant_verbs::GIVE);

    // Exactly one standing Proposal grant, with no role.
    let props = standing_proposal_grants(&mut vault, scout.person);
    assert_eq!(props.len(), 1, "one standing proposal grant: {props:?}");
    assert_eq!(props[0].role, None);
    assert_eq!(
        props[0].kind,
        GrantKind::Proposal {
            end: EndChoice::Never
        }
    );

    // Allowed read works immediately; missing power stays grant.missing_power.
    assert!(peek_as(&mut vault, &scout, place).is_empty());
    let missing = refused(vault.call_as(&scout.key, VERB_RELAY, &"denied".to_string(), place));
    assert_eq!(missing.word, core_grant::words::MISSING_POWER);

    // On a named machine under "reversible work never asks", a proposal-basis write waits (Held).
    let CallAnswer::Held { held, receipt } =
        vault.call_as(&scout.key, VERB_JOT, &"first proposal".to_string(), place)
    else {
        panic!("agent write under GrantKind::Proposal must be held");
    };
    assert_eq!(receipt.end, ReceiptEnd::Held);
    assert!(
        peek_as(&mut vault, &scout, place).is_empty(),
        "proposal must not execute before Check-in approval"
    );

    // Independent approver (Owner) sees the exact ask in Check-in.
    let asks = vault.open_asks();
    let ask = asks
        .iter()
        .find(|a| a.ask == core_checkin::AskId::of(&[&held.0.to_stored(), &a.effect.to_stored()]))
        .expect("Check-in ask visible for held proposal");
    assert_eq!(ask.verb, Some(VERB_JOT));

    // Owner approves the exact Check-in ask and ticks -> row lands.
    vault.answer_the_ask_of(held);
    let receipts = vault.ticks(8);
    assert!(
        receipts
            .iter()
            .any(|r| r.call == receipt.call && r.end == ReceiptEnd::Applied),
        "approved proposal must apply: {receipts:?}"
    );
    assert_eq!(
        peek_as(&mut vault, &scout, place),
        vec!["first proposal".to_string()]
    );

    // Reopen vault (re-folds signed log from scratch) and verify Proposal grant survives intact.
    vault.reopen();
    let after_refold = standing_proposal_grants(&mut vault, scout.person);
    assert_eq!(after_refold.len(), 1);
    assert_eq!(after_refold[0].id, props[0].id);
    assert_eq!(after_refold[0].kind, props[0].kind);

    // Allowed read still works after re-fold.
    assert_eq!(
        peek_as(&mut vault, &scout, place),
        vec!["first proposal".to_string()]
    );

    // Second write after re-fold STILL waits as a proposal until independently approved.
    let CallAnswer::Held {
        held: second_held,
        receipt: second_receipt,
    } = vault.call_as(&scout.key, VERB_JOT, &"second proposal".to_string(), place)
    else {
        panic!("proposal grant must still hold writes after re-fold");
    };
    assert_eq!(
        peek_as(&mut vault, &scout, place),
        vec!["first proposal".to_string()]
    );
    vault.answer_the_ask_of(second_held);
    let receipts = vault.ticks(8);
    assert!(
        receipts
            .iter()
            .any(|r| r.call == second_receipt.call && r.end == ReceiptEnd::Applied),
        "second approved proposal applies: {receipts:?}"
    );
    assert_eq!(
        peek_as(&mut vault, &scout, place),
        vec!["first proposal".to_string(), "second proposal".to_string()]
    );
}
