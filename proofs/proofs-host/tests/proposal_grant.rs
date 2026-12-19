//! End-to-end tests for `GrantKind::Proposal { end: EndChoice }` through the base host's door
//! on fresh rooted vaults: allowed reads stay reads, named-machine writes under a proposal Grant
//! wait (`Held`) for an independent Check-in even under "reversible work never asks" / standing
//! rows / outer `Cover` yeses, signed re-folding preserves the proposal Grant, passing on is
//! refused, and independent ordinary authority is preserved.

use core_checkin::{Author, Mode, ModeRow, Subject, Whom, classes, mode_row_id};
use core_gate::core_body::part_b::checkin as checkin_verbs;
use core_gate::core_body::part_b::grant as grant_verbs;
use core_gate::core_body::part_b::machine as machine_verbs;
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_grant::fold::{Give, TakeBack};
use core_grant::{EndChoice, GrantId, GrantKind, GrantState, Reach};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{
    AGENT_ACCESS_PAUSES_AFTER_UNUSED_DEFAULT_MS, Holder, keys, powers, roles,
};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
};
use core_people::PersonId;
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use std::collections::BTreeSet;

const DAY_MS: u64 = core_pack_api::decls::schedule::DAY_MS;
const SIX_MONTHS_MS: u64 = AGENT_ACCESS_PAUSES_AFTER_UNUSED_DEFAULT_MS as u64;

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

#[test]
fn proposal_grant_forbids_role_non_agent_and_passing_on() {
    let mut vault = open_with_sketch();
    let place = test_world();
    let scout = vault.let_in_agent("Scout", None);
    let ben = vault.let_in("Ben", None);
    name_this_machine_for(&mut vault, scout.person);
    vault.never_ask_for_reversible_work();

    // Role on GrantKind::Proposal is refused.
    let with_role = give_grant(
        &mut vault,
        Holder::person(scout.person),
        Some(roles::MEMBER),
        &[],
        Reach::At(place),
        GrantKind::Proposal {
            end: EndChoice::Default,
        },
    );
    assert!(
        matches!(with_role, CallAnswer::Refused { .. }),
        "role on proposal grant must be refused: {with_role:?}"
    );

    // Human holder on GrantKind::Proposal is refused.
    let for_human = give_grant(
        &mut vault,
        Holder::person(ben.person),
        None,
        &[VERB_JOT],
        Reach::At(place),
        GrantKind::Proposal {
            end: EndChoice::Default,
        },
    );
    assert!(
        matches!(for_human, CallAnswer::Refused { .. }),
        "human holder on proposal grant must be refused: {for_human:?}"
    );

    // Give Scout a Proposal grant with GIVE + VERB_JOT; Scout cannot pass VERB_JOT on as Ordinary.
    let given = give_grant(
        &mut vault,
        Holder::person(scout.person),
        None,
        &[powers::GIVE, VERB_JOT, VERB_PEEK],
        Reach::At(place),
        GrantKind::Proposal {
            end: EndChoice::Never,
        },
    );
    vault.done_or_confirmed(given, &grant_verbs::GIVE);

    let pass_on = Give::new(
        Holder::person(ben.person),
        None,
        BTreeSet::from([VERB_JOT]),
        Reach::At(place),
        GrantKind::Ordinary,
    );
    let refused_pass = refused(vault.call_as(&scout.key, grant_verbs::GIVE, &pass_on, place));
    assert_eq!(refused_pass.word, core_grant::words::GIVER_LACKS_POWER);

    // Even if Scout also holds an Ordinary grant for grant.give, Scout still cannot pass on VERB_JOT.
    vault.give(
        Holder::person(scout.person),
        None,
        &[powers::GIVE],
        Reach::Vault,
    );
    let refused_pass2 = refused(vault.call_as(&scout.key, grant_verbs::GIVE, &pass_on, place));
    assert_eq!(refused_pass2.word, core_grant::words::GIVER_LACKS_POWER);

    // Confirm Ben received no Grant.
    let shown: grant_verbs::Shown = vault.owner(grant_verbs::SHOW, &(), vault_place());
    assert!(
        !shown
            .grants
            .iter()
            .any(|(g, s)| g.holder == Holder::person(ben.person) && *s == GrantState::Standing),
        "Ben must hold no standing grant"
    );
}

#[test]
fn proposal_grant_default_end_pause_resume_and_take_back() {
    // Part 1: Default end resolution from grant.person_access_ends_after_ms and expiry binding.
    {
        let mut vault = open_with_sketch();
        let place = test_world();
        let scout = vault.let_in_agent("Scout", None);
        name_this_machine_for(&mut vault, scout.person);
        let set = vault.set(
            None,
            keys::PERSON_ACCESS_ENDS_AFTER_MS,
            Value::Int((30 * DAY_MS) as i64),
        );
        vault.done_or_confirmed(set, &Name::new("setting.set"));
        let start = vault.now();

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
        let props = standing_proposal_grants(&mut vault, scout.person);
        assert_eq!(props.len(), 1);
        let end = props[0].kind.ends().expect("default end resolved to At");
        assert!(end > Moment(start) && end <= Moment(start + 31 * DAY_MS));

        vault.tick_after(29 * DAY_MS);
        assert!(peek_as(&mut vault, &scout, place).is_empty());
        vault.tick_after(2 * DAY_MS);
        let expired = refused(vault.call_as(&scout.key, VERB_PEEK, &(), place));
        assert_eq!(expired.word, core_grant::words::MISSING_POWER);
    }

    // Part 2: Unused pause (`grant.paused`), Owner `grant.resume`, and `grant.take_back`.
    {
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
                end: EndChoice::Never,
            },
        );
        vault.done_or_confirmed(given, &grant_verbs::GIVE);
        let grant_id: GrantId = standing_proposal_grants(&mut vault, scout.person)[0].id;

        vault.tick_after(SIX_MONTHS_MS + 1);
        let paused = refused(vault.call_as(&scout.key, VERB_PEEK, &(), place));
        assert_eq!(paused.word, core_grant::words::PAUSED);

        let resumed = vault.owner_answer(grant_verbs::RESUME, &grant_id, vault_place());
        vault.done_or_confirmed(resumed, &grant_verbs::RESUME);

        // After resume, reads work and writes still wait as proposals.
        assert!(peek_as(&mut vault, &scout, place).is_empty());
        assert!(matches!(
            vault.call_as(&scout.key, VERB_JOT, &"after resume".to_string(), place),
            CallAnswer::Held { .. }
        ));

        // Revoking removes both read and write power.
        let taken = vault.owner_answer(
            grant_verbs::TAKE_BACK,
            &TakeBack { grant: grant_id },
            vault_place(),
        );
        vault.done_or_confirmed(taken, &grant_verbs::TAKE_BACK);
        assert_eq!(
            refused(vault.call_as(&scout.key, VERB_PEEK, &(), place)).word,
            core_grant::words::MISSING_POWER
        );
        assert_eq!(
            refused(vault.call_as(&scout.key, VERB_JOT, &"revoked".to_string(), place)).word,
            core_grant::words::MISSING_POWER
        );
    }
}

#[test]
fn proposal_grant_blocks_standing_row_and_outer_cover_while_preserving_ordinary_authority() {
    let mut vault = open_with_sketch();
    let place = test_world();
    let scout = vault.let_in_agent("Scout", None);
    name_this_machine_for(&mut vault, scout.person);
    vault.never_ask_for_reversible_work();
    let owner = vault.owner_person();

    // Add a per-person standing NeverAsk row for Scout at place + AlwaysAsk for sketch.relays.
    let standing_row = ModeRow {
        id: mode_row_id(
            &Subject::Class(classes::REVERSIBLE_WORK),
            &Reach::At(place),
            &Whom::Person(scout.person),
            &Author::PolicyHolder(owner),
        ),
        about: Subject::Class(classes::REVERSIBLE_WORK),
        at: Reach::At(place),
        whom: Whom::Person(scout.person),
        mode: Mode::NeverAsk,
        author: Author::PolicyHolder(owner),
    };
    let ans = vault.owner_answer(
        checkin_verbs::WRITE_MODE_ROW,
        &checkin_verbs::ModeChange::Put(standing_row),
        vault_place(),
    );
    vault.done_or_confirmed(ans, &checkin_verbs::WRITE_MODE_ROW);

    let relay_asks = ModeRow {
        id: mode_row_id(
            &Subject::Effect(EFFECT_RELAYS),
            &Reach::Vault,
            &Whom::Everyone,
            &Author::PolicyHolder(owner),
        ),
        about: Subject::Effect(EFFECT_RELAYS),
        at: Reach::Vault,
        whom: Whom::Everyone,
        mode: Mode::AlwaysAsk,
        author: Author::PolicyHolder(owner),
    };
    let ans = vault.owner_answer(
        checkin_verbs::WRITE_MODE_ROW,
        &checkin_verbs::ModeChange::Put(relay_asks),
        vault_place(),
    );
    vault.done_or_confirmed(ans, &checkin_verbs::WRITE_MODE_ROW);

    // Give Scout Ordinary for sketch.relay, and Proposal for sketch.jot + sketch.peek.
    vault.give(
        Holder::person(scout.person),
        None,
        &[VERB_RELAY],
        Reach::At(place),
    );
    let prop_give = give_grant(
        &mut vault,
        Holder::person(scout.person),
        None,
        &[VERB_JOT, VERB_PEEK],
        Reach::At(place),
        GrantKind::Proposal {
            end: EndChoice::Never,
        },
    );
    vault.done_or_confirmed(prop_give, &grant_verbs::GIVE);

    // Direct write STILL waits despite per-person standing NeverAsk row.
    assert!(matches!(
        vault.call_as(
            &scout.key,
            VERB_JOT,
            &"blocked by proposal".to_string(),
            place
        ),
        CallAnswer::Held { .. }
    ));

    // Outer yes for sketch.relay (Ordinary grant) creates a Cover for pack sketch / REVERSIBLE_WORK,
    // but Cover::covers MUST NOT cover the nested sketch.jot under Scout's Proposal grant.
    let CallAnswer::Held {
        held: outer_held,
        receipt: outer_receipt,
    } = vault.call_as(
        &scout.key,
        VERB_RELAY,
        &"via outer cover".to_string(),
        place,
    )
    else {
        panic!("sketch.relay must hold under its AlwaysAsk mode row");
    };
    vault.answer_the_ask_of(outer_held);
    vault.ticks(8);
    assert!(
        peek_as(&mut vault, &scout, place).is_empty(),
        "outer Cover must NOT execute nested proposal-basis sketch.jot without its own Check-in"
    );

    // Confirm the nested sketch.jot ask is now open in Check-in; approving it commits the row.
    let inner_ask = vault
        .open_asks()
        .into_iter()
        .find(|a| {
            a.verb == Some(VERB_JOT)
                && a.ask
                    != core_checkin::AskId::of(&[&outer_held.0.to_stored(), &a.effect.to_stored()])
        })
        .expect("nested sketch.jot opened its own independent Check-in ask");
    let _ = inner_ask;
    let (receipts, _) = vault.confirm_every_open_ask();
    assert!(
        receipts
            .iter()
            .any(|r| r.call == outer_receipt.call && r.end == ReceiptEnd::Applied),
        "outer relay finishes after inner proposal approval: {receipts:?}"
    );
    assert!(
        peek_as(&mut vault, &scout, place).contains(&"via outer cover".to_string()),
        "nested proposal row lands once explicitly approved"
    );

    // Independent genuinely sufficient Ordinary authority lets Scout write automatically.
    let ord_ans = give_grant(
        &mut vault,
        Holder::person(scout.person),
        None,
        &[VERB_JOT],
        Reach::At(place),
        GrantKind::Ordinary,
    );
    vault.done_or_confirmed(ord_ans, &grant_verbs::GIVE);

    let auto_write = vault.call_as(&scout.key, VERB_JOT, &"ordinary auto".to_string(), place);
    done(auto_write, &VERB_JOT);
    assert!(peek_as(&mut vault, &scout, place).contains(&"ordinary auto".to_string()));

    // Revoking ONLY the Ordinary grant for VERB_JOT returns Scout to proposal-only holding.
    let shown: grant_verbs::Shown = vault.owner(grant_verbs::SHOW, &(), vault_place());
    let ord_jot_id = shown
        .grants
        .into_iter()
        .find(|(g, s)| {
            g.holder == Holder::person(scout.person)
                && *s == GrantState::Standing
                && g.kind.is_ordinary()
                && g.powers.contains(&VERB_JOT)
        })
        .map(|(g, _)| g.id)
        .expect("ordinary jot grant");
    let taken = vault.owner_answer(
        grant_verbs::TAKE_BACK,
        &TakeBack { grant: ord_jot_id },
        vault_place(),
    );
    vault.done_or_confirmed(taken, &grant_verbs::TAKE_BACK);

    assert!(matches!(
        vault.call_as(&scout.key, VERB_JOT, &"back to proposal".to_string(), place),
        CallAnswer::Held { .. }
    ));

    // Also verify postcard round-trip of Give with Proposal { Default | At | Never } using PersonId::of.
    let synthetic = Holder::person(PersonId::of(&[b"synthetic-agent"]));
    for end in [
        EndChoice::Default,
        EndChoice::At(Moment(99_999)),
        EndChoice::Never,
    ] {
        let g = Give::new(
            synthetic,
            None,
            BTreeSet::from([VERB_JOT]),
            Reach::At(place),
            GrantKind::Proposal { end },
        );
        let bytes = postcard::to_allocvec(&g).expect("encode give");
        let back: Give = postcard::from_bytes(&bytes).expect("decode give");
        assert_eq!(back, g);
    }
}
