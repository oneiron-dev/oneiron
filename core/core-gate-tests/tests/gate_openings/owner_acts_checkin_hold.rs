//! A person or an agent who is no Owner calls one of the core's own Owner-gated writes: the call parks a Check-in that
//! shows the exact operands, and the Owner's answer runs that call, gives the standing power, or ends it. A read asks
//! nobody, and no root-custody act is asked for or allowed for good.

use crate::laboratory::*;
use core_base::register::Name;
use core_checkin::RiskCause;
use core_checkin::keys::{OPENING_REASK_MS, VETO_WINDOW_MS};
use core_checkin::words::{
    OPENING_ALREADY_OPEN, OPENING_ASKED_TOO_SOON, OPENING_KEY_INVALID, OPENING_REQUEST_WAITS,
    OTHER_ACT, PROOF_NOT_ACCEPTED,
};
use core_decls::grant::{GrantId, Holder, pack_holder, powers, roles};
use core_decls::setting::{SetBy, Slot, SlotStanding, SlotValue, Value, WriteMode};
use core_gate::call::read_held;
use core_gate::core_body::held_operands as shown;
use core_gate::core_body::part_a::memory::PUT_RECORD;
use core_gate::core_body::part_a::pack::{GIVE_GRANT, PackGrantArgs};
use core_gate::core_body::part_a::setting::{CLEAR, MOVE_MARK, MarkMove, SET};
use core_gate::core_body::part_b::checkin::{ANSWER, OPEN_ASKS, OpenAskSeen};
use core_gate::core_body::part_b::grant::{
    GIVE, GIVE_ROLE, MAKE_OWNER, RoleArgs, TAKE_BACK, TakeBack,
};
use core_gate::core_body::part_b::machine::{
    MachineArgs, READ as MACHINE_READ, REMOVE as MACHINE_REMOVE,
};
use core_gate::core_body::part_b::opening_request::OpeningOutcome;
use core_gate::core_body::part_b::people::{PUT_OUT, PutOutArgs};
use core_gate::core_body::part_b::vault;
use core_gate::open::vault_place;
use core_gate::tables::keys::HOLD_OUTSIDE_CLAIMS;
use core_gate::{CallReq, Gate, HeldId, Receipt};
use core_gate_read::opening::OpeningChoice::{ApproveAlways, ApproveOnce, Deny};
use core_gate_read::opening::{
    ENGINE_WARNING_ONCE_ONLY, ENGINE_WARNING_OWNER_COMMITS, ENGINE_WARNING_STALE, OpeningBinding,
    OpeningChoice, OpeningPreview, OpeningRequest, OpeningTarget, REQUEST_OPENING,
};
use core_grant::Reach;
use core_grant::words::MISSING_POWER;
use core_machine::MachineId;
use core_pack::verbs::{INSTALL, REMOVE, REPLACE, SWITCH_OFF, SWITCH_ON};
use core_pack_api::{BodyForm, Declaration, Pin, Version};
use core_people::acts::PutOutHow;
use core_people::person::{
    self, EDIT_ALIASES, EditAliasesArgs, Face, RENAME, RenameArgs, SET_OWN_FACE, SetFaceArgs,
};
use core_people::{PersonId, PersonKind};
use core_setting::{SettingPlace, SlotId, SlotRead};

const KIND_NOTE: Name = Name::new("laboratory.note");
const STARTS: [Rooting; 2] = [Rooting::Rooted, Rooting::Unrooted];

/// A pack that brings no code, so that this machine can install it, and asks `memory.read` for itself.
fn linked(name: &'static str, minor: u32) -> Declaration {
    let mut d = Declaration::new(Name::new(name), Version::new(1, minor, 0));
    d.body = BodyForm::None;
    d.grant_asked.powers = [powers::READ].into();
    d
}

fn vault_and_agent(start: Rooting) -> (Lab, Device) {
    let mut lab = Lab::open(start, vec![probe()]);
    lab.set(OPENING_REASK_MS, Value::Int(0));
    let agent = lab.let_in_agent("Eve", &[powers::READ]);
    (lab, agent)
}

/// A pack verb whose arguments are a declaration, as a caller sends it.
fn with_declaration(lab: &mut Lab, verb: Name, decl: &Declaration) -> CallReq {
    let frame = lab.frame(&verb, decl.encode(), vault_place());
    lab.request(verb, frame, vault_place())
}

/// The one ask the Owner is shown for `verb`.
#[track_caller]
fn one_ask(lab: &mut Lab, verb: &Name) -> (OpenAskSeen, OpeningPreview) {
    let seen: Vec<OpenAskSeen> = lab.asks(OWNER);
    let [ask] = seen.try_into().expect("one ask waits");
    assert_eq!(ask.verb.as_ref(), Some(verb));
    let preview = ask.opening.clone().expect("the ask shows its opening");
    (ask, preview)
}

/// What the ask shows under `what`.
fn operands(ask: &OpenAskSeen, what: &Name) -> Vec<String> {
    let of = ask.named.iter().filter(|n| n.key.table == *what);
    of.map(|n| String::from_utf8(n.key.key.clone()).unwrap())
        .collect()
}

fn choices(preview: &OpeningPreview) -> Vec<OpeningChoice> {
    let mut all: Vec<_> = preview.choices.iter().map(|c| c.choice).collect();
    all.dedup();
    all
}

fn installed(gate: &Gate, pin: &Pin) -> bool {
    core_pack::read_row(&gate.store.snapshot(), &pin.name)
        .unwrap()
        .is_some_and(|(_, row)| {
            row.state == core_pack::PackState::Active && row.pin_in_force().as_ref() == Some(pin)
        })
}

/// Runs what the Owner said yes to: by the tick, or by the requester's own device when the act needs its signature.
#[track_caller]
fn runs(lab: &mut Lab, held: HeldId, who: &Device, req: &CallReq) {
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    if read_held(&lab.rows(), &held).is_some() {
        done(lab.tell(who, req));
    }
    assert!(read_held(&lab.rows(), &held).is_none());
}

#[track_caller]
fn last_receipt(lab: &mut Lab, held: HeldId) -> Receipt {
    let call = read_held(&lab.rows(), &held).unwrap().0.call;
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    report
        .receipts
        .into_iter()
        .find(|r| r.call == call)
        .unwrap()
}

/// Loss: an agent asked to install a pack is told "a missing power is a missing verb" and the Owner is never asked.
#[test]
fn an_install_by_an_agent_waits_in_needs_you_and_one_yes_installs_that_pin_alone() {
    for start in STARTS {
        let (mut lab, agent) = vault_and_agent(start);
        let (asr, local) = (linked("speech", 0), linked("nearby", 0));
        let call = with_declaration(&mut lab, INSTALL, &asr);
        let (held_id, _) = held(lab.tell(&agent, &call));

        let (ask, preview) = one_ask(&mut lab, &INSTALL);
        assert_eq!(ask.asker, agent.person);
        assert!(ask.risky);
        let pin = asr.pin();
        assert_eq!(operands(&ask, &shown::TARGET_PACK), ["speech"]);
        assert_eq!(operands(&ask, &shown::TARGET_VERSION), ["1.0.0"]);
        assert_eq!(
            operands(&ask, &shown::TARGET_HASH),
            [core_base::hex::encode(&pin.hash.0)]
        );
        assert_eq!(
            operands(&ask, &shown::TARGET_ASKS),
            [powers::READ.to_string()]
        );
        assert_eq!(choices(&preview), [ApproveOnce, ApproveAlways, Deny]);
        assert_eq!(preview.key, INSTALL);
        assert!(!installed(&lab.gate, &pin));

        done(lab.choose(OWNER, &preview, ApproveOnce));
        runs(&mut lab, held_id, &agent, &call);
        assert!(installed(&lab.gate, &pin));
        if start == Rooting::Rooted {
            assert!(lab.gate.folded.pins[&pin.name].contains(&pin.hash.0));
            assert!(
                lab.gate
                    .folded
                    .once_yes
                    .for_ask(&preview.ask)
                    .unwrap()
                    .spent_by
                    .is_some()
            );
        }
        // The yes was for that pin: no power stands, and another pack is asked for again.
        let held_powers = lab.gate.folded.grant.standing_of(&agent.holder());
        assert!(held_powers.iter().all(|g| !g.powers.contains(&INSTALL)));
        let other = with_declaration(&mut lab, INSTALL, &local);
        held(lab.tell(&agent, &other));
        assert!(!installed(&lab.gate, &local.pin()));
        let (ask, _) = one_ask(&mut lab, &INSTALL);
        assert_eq!(operands(&ask, &shown::TARGET_PACK), ["nearby"]);
    }
}

#[test]
fn always_allow_gives_the_one_power_and_deny_leaves_nothing() {
    for start in STARTS {
        let (mut lab, agent) = vault_and_agent(start);
        // Denied: nothing is installed or given, and the same call is not asked again at once.
        lab.set(OPENING_REASK_MS, Value::Int(86_400_000));
        let refused_pack = linked("speech", 0);
        let call = with_declaration(&mut lab, INSTALL, &refused_pack);
        let (held_id, _) = held(lab.tell(&agent, &call));
        let (_, preview) = one_ask(&mut lab, &INSTALL);
        done(lab.choose(OWNER, &preview, Deny));
        assert!(lab.tick().refused.is_empty());
        assert!(read_held(&lab.rows(), &held_id).is_none());
        assert!(!installed(&lab.gate, &refused_pack.pin()));
        assert_eq!(lab.gate.folded.grant.standing_of(&agent.holder()).len(), 1);
        let again = with_declaration(&mut lab, INSTALL, &refused_pack);
        assert_eq!(
            refused(lab.tell(&agent, &again)).word,
            OPENING_ASKED_TOO_SOON
        );
        assert!(lab.asks(OWNER).is_empty());

        // Always: this call runs, the power stands, and it is that power alone.
        let first = linked("nearby", 0);
        let call = with_declaration(&mut lab, INSTALL, &first);
        let (held_id, _) = held(lab.tell(&agent, &call));
        let (_, preview) = one_ask(&mut lab, &INSTALL);
        done(lab.choose(OWNER, &preview, ApproveAlways));
        runs(&mut lab, held_id, &agent, &call);
        assert!(installed(&lab.gate, &first.pin()));
        let given = lab.gate.folded.grant.standing_of(&agent.holder());
        let given: Vec<_> = given
            .iter()
            .filter(|g| g.powers.contains(&INSTALL))
            .collect();
        assert_eq!(given.len(), 1);
        assert_eq!(given[0].powers, [INSTALL].into());

        let second = linked("resolve", 0);
        let call = with_declaration(&mut lab, INSTALL, &second);
        done(lab.tell(&agent, &call));
        assert!(installed(&lab.gate, &second.pin()));
        // Another verb of Pack's is asked for on its own.
        held(lab.call(&agent, SWITCH_OFF, &Name::new("nearby")));
        assert!(installed(&lab.gate, &first.pin()));
    }
}

/// Loss: a retrying agent fills "Needs you" with copies of one card, or a set of packs can be asked for one a day.
#[test]
fn the_same_call_is_one_ask_and_different_calls_are_bounded() {
    let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
    let call = with_declaration(&mut lab, INSTALL, &linked("speech", 0));
    let (held_id, _) = held(lab.tell(&agent, &call));
    assert_eq!(
        held(lab.tell(&agent, &call)).0,
        held_id,
        "told again, it is the same ask"
    );
    let copy = with_declaration(&mut lab, INSTALL, &linked("speech", 0));
    assert_eq!(refused(lab.tell(&agent, &copy)).word, OPENING_REQUEST_WAITS);
    assert_eq!(lab.asks(OWNER).len(), 1);

    for minor in 1..8 {
        let call = with_declaration(&mut lab, INSTALL, &linked("speech", minor));
        held(lab.tell(&agent, &call));
    }
    let ninth = with_declaration(&mut lab, INSTALL, &linked("speech", 9));
    assert_eq!(
        refused(lab.tell(&agent, &ninth)).word,
        OPENING_REQUEST_WAITS
    );
    assert_eq!(lab.asks(OWNER).len(), 8);
    // The bound is each requester's own.
    let other = lab.let_in("Rex", &[powers::READ]);
    let of_another = with_declaration(&mut lab, INSTALL, &linked("speech", 9));
    held(lab.tell(&other, &of_another));
    assert_eq!(lab.asks(OWNER).len(), 9);
}

/// Loss: an agent opens asks by looking around, or by calls no answer could ever run.
#[test]
fn a_read_a_content_write_and_a_call_that_cannot_run_ask_nobody() {
    let (mut lab, _) = vault_and_agent(Rooting::Rooted);
    let agent = lab.let_in_agent("Bot", &[]);
    let quiet = lab.footprint();
    assert_eq!(
        refused(lab.call(&agent, MACHINE_READ, &())).word,
        MISSING_POWER
    );
    assert_eq!(
        refused(lab.call(&agent, core_gate::core_body::part_b::grant::SHOW, &())).word,
        MISSING_POWER
    );
    refused(lab.call(&agent, INSTALL, &"no declaration"));
    refused(lab.call(&agent, REMOVE, &Name::new("nobody")));
    let gone = TakeBack {
        grant: GrantId(id("no such Grant")),
    };
    refused(lab.call(&agent, TAKE_BACK, &gone));
    assert_eq!(lab.footprint(), quiet);
    // A move the pack's state does not allow, a value the key does not take.
    lab.install(&linked("speech", 0));
    let quiet = lab.footprint();
    refused(lab.call(&agent, core_pack::verbs::SWITCH_ON, &Name::new("speech")));
    let wrong = SlotValue {
        key: VETO_WINDOW_MS,
        place: SettingPlace::Vault,
        value: Value::Bool(true),
    };
    refused(lab.call(&agent, SET, &wrong));
    let note = record_input(KIND_NOTE, "a note", 1);
    assert_eq!(
        refused(lab.call(&agent, PUT_RECORD, &note)).word,
        MISSING_POWER
    );
    assert_eq!(lab.footprint(), quiet);
    assert!(lab.asks(OWNER).is_empty());
}

/// Loss: an agent asks away the vault, or an Owner's own standing; or a tap on "Always allow" gives such an act for good.
#[test]
fn root_custody_is_never_asked_for() {
    let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
    let second = lab.second_owner("Bea");
    let owner_grant = lab.owner_grant();
    let mut eraser = linked("eraser", 0);
    eraser.grant_asked.powers.insert(powers::VAULT_ERASE);
    lab.install(&eraser);
    let table = core_grant::default_role_table();
    let quiet = lab.footprint();
    let refused_calls = [
        lab.call(&agent, vault::ERASE, &()),
        lab.call(&agent, vault::DELETE, &()),
        lab.call(&agent, MAKE_OWNER, &agent.holder()),
        lab.call(&agent, TAKE_BACK, &TakeBack { grant: owner_grant }),
        lab.call(
            &agent,
            PUT_OUT,
            &PutOutArgs {
                person: second.person,
                how: PutOutHow::Remove,
            },
        ),
        {
            let mut give = grant_of(agent.holder(), &[]);
            give.role = Some(roles::OWNER);
            lab.call(&agent, GIVE, &give)
        },
        // The same acts, one step away: a Grant that would let its holder do them.
        {
            let mut batch = builder_powers();
            batch.push(powers::VAULT_ERASE);
            lab.call(&agent, GIVE, &grant_of(agent.holder(), &batch))
        },
        lab.call(
            &agent,
            GIVE,
            &grant_of(agent.holder(), &[powers::SET_RECOVERY_ROOT]),
        ),
        {
            let mut give = grant_of(agent.holder(), &[]);
            give.role = Some(roles::DEPUTY);
            lab.call(&agent, GIVE, &give)
        },
        lab.call(
            &agent,
            GIVE_GRANT,
            &PackGrantArgs {
                pack: eraser.name.clone(),
                reach: Reach::Vault,
            },
        ),
        lab.call(
            &agent,
            SET,
            &SlotValue {
                key: core_grant::KEY_ROLE_TABLE,
                place: SettingPlace::Vault,
                value: table,
            },
        ),
        lab.call(&agent, GIVE_ROLE, &role_at_the_vault(&agent, roles::OWNER)),
        lab.call(&agent, GIVE_ROLE, &role_at_the_vault(&agent, roles::DEPUTY)),
    ];
    for answer in refused_calls {
        assert_eq!(refused(answer).word, MISSING_POWER);
    }
    assert_eq!(lab.footprint(), quiet);
    assert!(lab.asks(OWNER).is_empty());
}

/// An Always said by the very call that the full card would have offered for it is refused, and the ask stays open.
#[track_caller]
fn assert_no_always(lab: &mut Lab, preview: &OpeningPreview) {
    let forged = lab.answer_to(preview, ApproveAlways);
    let binding = OpeningBinding {
        vault: lab.gate.folded.vault.vault(),
        machine: lab.gate.machine(),
        ask: preview.ask,
        owner: lab.owner,
        owner_kind: PersonKind::Human,
        requester: preview.requester,
        fork: None,
        place: preview.place,
        reach: preview.reach,
        source: preview.source.clone(),
        proposal: read_held_of(lab, preview).call,
        request: OpeningRequest {
            key: preview.key.clone(),
            requester_reason: preview.requester_reason.clone(),
            target: Some(OpeningTarget {
                verb: preview.target.as_ref().unwrap().verb.clone(),
                frame: read_held_of(lab, preview).input,
            }),
        },
        effect: Some(forged.effect),
        named: Vec::new(),
    };
    let full = binding
        .preview_with(Some(preview.key.clone()), true, None)
        .unwrap();
    let call = lab.offered(&full, ApproveAlways, forged.proof);
    let once = lab.offered(&full, ApproveOnce, forged.proof);
    assert_eq!(
        once,
        lab.offered(preview, ApproveOnce, forged.proof),
        "the same card"
    );
    let grants = lab.gate.folded.grant.all().count();
    let word = refused(lab.answer_by(OWNER, preview, &forged, call)).word;
    assert_eq!(word, PROOF_NOT_ACCEPTED);
    assert_eq!(lab.gate.folded.grant.all().count(), grants);
    assert_eq!(lab.openings_asked(OWNER).len(), 1);
}

fn read_held_of(lab: &Lab, preview: &OpeningPreview) -> core_gate::call::HeldAct {
    let ask = core_checkin::read_ask(&lab.rows(), preview.ask).unwrap().0;
    read_held(&lab.rows(), &HeldId(ask.act.held_act)).unwrap().0
}

/// The ask of an act the Owner commits: Approve once and Deny alone, and a forged Always is refused.
#[track_caller]
fn owner_commits(lab: &mut Lab, verb: &Name) -> (OpenAskSeen, OpeningPreview) {
    let (ask, preview) = one_ask(lab, verb);
    let row = core_checkin::read_ask(&lab.rows(), preview.ask).unwrap().0;
    assert_eq!(row.power_cause(), Some(RiskCause::OwnerCommits));
    assert_eq!(choices(&preview), [ApproveOnce, Deny]);
    assert_eq!(preview.warning, ENGINE_WARNING_OWNER_COMMITS);
    (ask, preview)
}

/// Loss: an act only an Owner's signature carries is refused to an agent for ever, or its yes hands the agent the power.
#[test]
fn an_owner_signed_act_is_committed_as_the_owner_who_says_yes() {
    for start in STARTS {
        let (mut lab, agent) = vault_and_agent(start);
        let owner = Holder::person(lab.owner);
        let standing = |lab: &Lab, who: &Holder| lab.gate.folded.grant.standing_of(who).len();

        // A pack that holds a Grant of the Owner's: removing it ends that Grant.
        let speech = linked("speech", 0);
        lab.install(&speech);
        let its = pack_holder(&speech.name);
        assert_eq!(standing(&lab, &its), 1);
        let (held_id, _) = held(lab.call(&agent, REMOVE, &speech.name));
        let (ask, preview) = owner_commits(&mut lab, &REMOVE);
        assert_eq!(operands(&ask, &shown::TARGET_PACK), ["speech"]);
        assert_eq!(operands(&ask, &shown::TARGET_VERSION), ["1.0.0"]);
        let ends = format!("{} at vault", powers::READ);
        assert_eq!(operands(&ask, &shown::TARGET_ENDS_GRANT), [ends]);
        assert_eq!(standing(&lab, &its), 1, "nothing runs before the yes");
        done(lab.choose(OWNER, &preview, ApproveOnce));
        let receipt = last_receipt(&mut lab, held_id);
        assert_eq!(receipt.actor, owner);
        assert_eq!(standing(&lab, &its), 0);
        assert!(!installed(&lab.gate, &speech.pin()));

        // A Grant for somebody else, with what it gives in full.
        let dan = lab.let_in("Dan", &[]);
        let give = grant_of(dan.holder(), &[powers::READ]);
        let (held_id, _) = held(lab.call(&agent, GIVE, &give));
        let (ask, preview) = owner_commits(&mut lab, &GIVE);
        assert_eq!(
            operands(&ask, &shown::TARGET_POWER),
            [powers::READ.to_string()]
        );
        assert_eq!(operands(&ask, &shown::TARGET_REACH), ["vault"]);
        assert_eq!(
            operands(&ask, &shown::TARGET_HOLDER),
            [format!("person {}", dan.person.0.to_hex())]
        );
        done(lab.choose(OWNER, &preview, ApproveOnce));
        last_receipt(&mut lab, held_id);
        let given = lab.gate.folded.grant.standing_of(&dan.holder())[0].id;

        // Taking it back, denied: it stands.
        held(lab.call(&agent, TAKE_BACK, &TakeBack { grant: given }));
        let (ask, preview) = owner_commits(&mut lab, &TAKE_BACK);
        assert_eq!(
            operands(&ask, &shown::TARGET_POWER),
            [powers::READ.to_string()]
        );
        done(lab.choose(OWNER, &preview, Deny));
        assert!(lab.tick().refused.is_empty());
        assert_eq!(standing(&lab, &dan.holder()), 1);

        // The agent holds what it held.
        assert_eq!(standing(&lab, &agent.holder()), 1);
    }
}

const BUILDER: Name = Name::new("builder");

/// Twenty-four powers of one installed pack, as an agent that sets its tools up asks for them.
fn builder_powers() -> Vec<Name> {
    (1..=24)
        .map(|n| Name::parse(&format!("builder.step_{n:02}")).unwrap())
        .collect()
}

fn role_at_the_vault(who: &Device, role: Name) -> RoleArgs {
    RoleArgs {
        holder: who.holder(),
        role,
        reach: Reach::Vault,
    }
}

/// Loss: twenty-four powers are refused, or asked for on twenty-four cards, or one card names some of them and gives
/// others.
#[test]
fn a_batch_of_powers_is_one_ask_that_names_each_and_one_yes_gives_them_all_as_the_owner() {
    let batch = builder_powers();
    for start in STARTS {
        // For another person, and for the agent that asks.
        for for_itself in [false, true] {
            let pack = relaying(BUILDER, &batch);
            let mut lab = Lab::open(start, vec![pack.clone()]);
            lab.install(&pack.0);
            lab.set(OPENING_REASK_MS, Value::Int(0));
            let agent = lab.let_in_agent("Eve", &[powers::READ]);
            let dan = lab.let_in("Dan", &[powers::READ]);
            let to = if for_itself { &agent } else { &dan };
            let uses = |lab: &mut Lab, verb: &Name| {
                let frame = lab.frame(&MACHINE_READ, encode(&()), vault_place());
                lab.call(to, verb.clone(), &(MACHINE_READ.to_string(), frame))
            };
            assert_eq!(refused(uses(&mut lab, &batch[0])).word, MISSING_POWER);

            let give = grant_of(to.holder(), &batch);
            let (held_id, _) = held(lab.call(&agent, GIVE, &give));
            let (ask, preview) = owner_commits(&mut lab, &GIVE);
            let named: Vec<String> = batch.iter().map(Name::to_string).collect();
            assert_eq!(operands(&ask, &shown::TARGET_POWER), named);
            assert_eq!(operands(&ask, &shown::TARGET_REACH), ["vault"]);
            assert_eq!(
                operands(&ask, &shown::TARGET_HOLDER),
                [format!("person {}", to.person.0.to_hex())]
            );
            // Asked again while it waits, it is no second card.
            let again = lab.call(&agent, GIVE, &give);
            assert_eq!(refused(again).word, OPENING_REQUEST_WAITS);
            assert_eq!(lab.asks(OWNER).len(), 1);
            let standing = |lab: &Lab, who: &Device| {
                let all = lab.gate.folded.grant.standing_of(&who.holder());
                all.into_iter().cloned().collect::<Vec<_>>()
            };
            let before = standing(&lab, to);

            done(lab.choose(OWNER, &preview, ApproveOnce));
            let receipt = last_receipt(&mut lab, held_id);
            assert_eq!(receipt.actor, Holder::person(lab.owner));
            let after = standing(&lab, to);
            let new: Vec<_> = after.iter().filter(|g| !before.contains(g)).collect();
            assert_eq!(new.len(), 1, "one Grant");
            assert_eq!(new[0].powers, batch.iter().cloned().collect());
            assert_eq!(new[0].role, None);
            for verb in &batch {
                done(uses(&mut lab, verb));
            }
            // The yes was for that call: the agent may give nothing by itself.
            if !for_itself {
                assert_eq!(standing(&lab, &agent).len(), 1);
            }
            assert!(lab.asks(OWNER).is_empty());
            let more = grant_of(to.holder(), &[powers::WORK]);
            held(lab.call(&agent, GIVE, &more));
            let (ask, _) = owner_commits(&mut lab, &GIVE);
            assert_eq!(
                operands(&ask, &shown::TARGET_POWER),
                [powers::WORK.to_string()]
            );
        }
    }
}

/// The batch denied gives nothing, and a role is asked for and given the same way.
#[test]
fn a_denied_batch_gives_nothing_and_a_role_is_given_by_one_yes() {
    for start in STARTS {
        let batch = builder_powers();
        let pack = relaying(BUILDER, &batch);
        let mut lab = Lab::open(start, vec![pack.clone()]);
        lab.install(&pack.0);
        let agent = lab.let_in_agent("Eve", &[powers::READ]);
        let dan = lab.let_in("Dan", &[]);
        let (held_id, _) = held(lab.call(&agent, GIVE, &grant_of(dan.holder(), &batch)));
        let (_, preview) = owner_commits(&mut lab, &GIVE);
        done(lab.choose(OWNER, &preview, Deny));
        assert!(lab.tick().refused.is_empty());
        assert!(read_held(&lab.rows(), &held_id).is_none());
        assert!(
            lab.gate
                .folded
                .grant
                .standing_of(&dan.holder())
                .iter()
                .all(|g| g.powers.is_empty())
        );

        for role in [roles::MEMBER, roles::ADMIN] {
            let args = role_at_the_vault(&dan, role.clone());
            let (held_id, _) = held(lab.call(&agent, GIVE_ROLE, &args));
            let (ask, preview) = owner_commits(&mut lab, &GIVE_ROLE);
            assert_eq!(operands(&ask, &shown::TARGET_ROLE), [role.to_string()]);
            assert_eq!(operands(&ask, &shown::TARGET_REACH), ["vault"]);
            assert_eq!(
                operands(&ask, &shown::TARGET_HOLDER),
                [format!("person {}", dan.person.0.to_hex())]
            );
            done(lab.choose(OWNER, &preview, ApproveOnce));
            let receipt = last_receipt(&mut lab, held_id);
            assert_eq!(receipt.actor, Holder::person(lab.owner));
            let held_roles = lab.gate.folded.grant.standing_of(&dan.holder());
            assert!(held_roles.iter().any(|g| g.role.as_ref() == Some(&role)));
        }
        assert_eq!(lab.gate.folded.grant.standing_of(&agent.holder()).len(), 1);
    }
}

/// Loss: a yes to a risky Setting takes the agent's signature for the Owner's, or opens the key to the agent.
#[test]
fn a_risky_setting_is_set_by_the_owner_who_says_yes_and_a_normal_one_by_the_requester() {
    let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
    let mut peer = lab.pair_in_full();
    let value_on = |gate: &Gate, key: &Name| {
        let slot = SlotId {
            key: key.clone(),
            place: SettingPlace::Vault,
        };
        gate.folded
            .setting
            .read(&slot, &gate.tables.keys, &SlotRead::Value(Value::Absent))
    };
    let set = |key: &Name, value: Value| SlotValue {
        key: key.clone(),
        place: SettingPlace::Vault,
        value,
    };
    let risky = set(&VETO_WINDOW_MS, Value::Int(1_000));
    let (held_id, _) = held(lab.call(&agent, SET, &risky));
    let (ask, preview) = owner_commits(&mut lab, &SET);
    assert_eq!(
        operands(&ask, &shown::TARGET_KEY),
        [VETO_WINDOW_MS.to_string()]
    );
    assert_eq!(operands(&ask, &shown::TARGET_AT), ["vault"]);
    assert_eq!(operands(&ask, &shown::TARGET_VALUE), ["1000"]);
    done(lab.choose(OWNER, &preview, ApproveOnce));
    let receipt = last_receipt(&mut lab, held_id);
    assert_eq!(receipt.actor, Holder::person(lab.owner));
    let settled = Some((SlotRead::Value(Value::Int(1_000)), SlotStanding::Settled));
    assert_eq!(value_on(&lab.gate, &VETO_WINDOW_MS), settled);
    lab.exchange(&mut peer);
    assert_eq!(
        value_on(&peer, &VETO_WINDOW_MS),
        settled,
        "it counts on every machine"
    );

    // Holding `setting.set` is not enough for that key either: it is asked for the same way.
    lab.give(agent.holder(), &[SET]);
    held(lab.call(&agent, SET, &set(&VETO_WINDOW_MS, Value::Int(2_000))));
    let (_, preview) = owner_commits(&mut lab, &SET);
    done(lab.choose(OWNER, &preview, Deny));
    lab.tick();

    // The mark of a key is the Owner's alone.
    let mark = MarkMove {
        key: HOLD_OUTSIDE_CLAIMS,
        to: SetBy::Risky,
    };
    let (held_id, _) = held(lab.call(&agent, MOVE_MARK, &mark));
    let (_, preview) = owner_commits(&mut lab, &MOVE_MARK);
    done(lab.choose(OWNER, &preview, ApproveOnce));
    last_receipt(&mut lab, held_id);
    assert_eq!(
        lab.gate.folded.setting.mark(&HOLD_OUTSIDE_CLAIMS),
        Some(SetBy::Risky)
    );

    // A normal key, by somebody with no `setting.set`: his own act, once or for good.
    let rex = lab.let_in("Rex", &[powers::READ]);
    let normal = core_gate::core_body::part_a::setting::SET;
    held(lab.call(&rex, normal, &set(&OPENING_REASK_MS, Value::Int(5))));
}

/// Loss: the pack an Owner let an agent replace, or the Grant an agent asks for a pack, keeps its old rights.
#[test]
fn a_pack_is_replaced_and_given_its_grant_by_the_owner_who_says_yes() {
    let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
    let once = linked("speech", 0);
    let call = with_declaration(&mut lab, INSTALL, &once);
    let (held_id, _) = held(lab.tell(&agent, &call));
    let (_, preview) = one_ask(&mut lab, &INSTALL);
    done(lab.choose(OWNER, &preview, ApproveOnce));
    runs(&mut lab, held_id, &agent, &call);
    let its = pack_holder(&once.name);
    // An agent gives a pack nothing it may not give itself.
    assert!(lab.gate.folded.grant.standing_of(&its).is_empty());

    let args = PackGrantArgs {
        pack: once.name.clone(),
        reach: Reach::Vault,
    };
    let (held_id, _) = held(lab.call(&agent, GIVE_GRANT, &args));
    let (ask, preview) = owner_commits(&mut lab, &GIVE_GRANT);
    assert_eq!(
        operands(&ask, &shown::TARGET_ASKS),
        [powers::READ.to_string()]
    );
    done(lab.choose(OWNER, &preview, ApproveOnce));
    last_receipt(&mut lab, held_id);
    let given = lab.gate.folded.grant.standing_of(&its);
    assert_eq!(given[0].powers, [powers::READ].into());

    // Only a candidate is replaced: a replace of a pack in force could never run, so nobody is asked.
    let call = with_declaration(&mut lab, REPLACE, &linked("speech", 1));
    assert_eq!(refused(lab.tell(&agent, &call)).word, MISSING_POWER);

    let mut lab = Lab::bare(Rooting::Rooted, vec![probe()]);
    let agent = lab.let_in_agent("Eve", &[powers::READ]);
    let untested = core_decls::pack::keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS;
    lab.set(untested, Value::Bool(true));
    let mut decl = probe().0;
    lab.install_without_tick(&decl);
    let (_, row) = core_pack::read_row(&lab.rows(), &decl.name)
        .unwrap()
        .unwrap();
    assert_eq!(row.state, core_pack::PackState::Candidate);
    decl.version.minor += 1;
    let call = with_declaration(&mut lab, REPLACE, &decl);
    let (held_id, _) = held(lab.tell(&agent, &call));
    let (ask, preview) = owner_commits(&mut lab, &REPLACE);
    assert_eq!(
        operands(&ask, &shown::TARGET_VERSION),
        [decl.version.to_string()]
    );
    done(lab.choose(OWNER, &preview, ApproveOnce));
    // Before the tick, which runs the test the candidate still owes.
    assert_eq!(done(lab.resume(held_id)).1.actor, Holder::person(lab.owner));
    let (_, row) = core_pack::read_row(&lab.rows(), &decl.name)
        .unwrap()
        .unwrap();
    assert_eq!(row.choice.pin, decl.pin());
}

/// Loss: a yes outlives the Owner who gave it.
#[test]
fn the_yes_of_an_owner_who_is_one_no_more_runs_nothing() {
    let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
    lab.people_move_without_an_ask();
    let peer = lab.pair_in_full();
    let machine = MachineId(peer.machine());
    let second = lab.second_owner("Bea");
    let (held_id, _) = held(lab.call(&agent, MACHINE_REMOVE, &MachineArgs { machine }));
    // An Owner whose key is on another device cannot sign the act here: he is told so and the ask stays.
    let of_second = lab.openings_asked(&second);
    assert_eq!(of_second.len(), 1);
    let word = refused(lab.choose(&second, &of_second[0], ApproveOnce)).word;
    assert_eq!(word, core_gate::words::NO_KEY_HERE);
    let (_, preview) = owner_commits(&mut lab, &MACHINE_REMOVE);
    // `Always` is not on the card, and saying it anyway gives nothing.
    assert_no_always(&mut lab, &preview);
    done(lab.choose(OWNER, &preview, ApproveOnce));
    let first = lab.owner_grant();
    done(lab.call(&second, TAKE_BACK, &TakeBack { grant: first }));
    let report = lab.tick();
    assert!(read_held(&lab.rows(), &held_id).is_none(), "{report:?}");
    assert!(core_machine::pairing::holder_stands(
        &lab.gate.folded.machine,
        &Holder::machine(machine.0)
    ));
}

#[test]
fn a_standing_power_of_a_core_write_is_asked_for_by_its_name() {
    for start in STARTS {
        let (mut lab, agent) = vault_and_agent(start);
        let ask_for = |lab: &mut Lab, key: Name, target: Option<OpeningTarget>| {
            let request = OpeningRequest {
                key,
                requester_reason: REASON.into(),
                target,
            };
            let frame = lab.frame(&REQUEST_OPENING, encode(&request), vault_place());
            lab.request(REQUEST_OPENING, frame, vault_place())
        };
        // What is no standing power is not asked for so: an act the Owner signs, root custody, a read.
        for key in [REMOVE, GIVE, vault::ERASE, MACHINE_READ, OPEN_ASKS] {
            let request = ask_for(&mut lab, key, None);
            assert_eq!(
                refused(lab.tell(&agent, &request)).word,
                OPENING_KEY_INVALID
            );
        }
        // With the act: the same card as the direct call, and the requester's own words.
        let speech = linked("speech", 0);
        let target = OpeningTarget {
            verb: INSTALL,
            frame: lab.frame(&INSTALL, speech.encode(), vault_place()),
        };
        let request = ask_for(&mut lab, INSTALL, Some(target));
        let (held_id, _) = held(lab.tell(&agent, &request));
        let (ask, preview) = one_ask(&mut lab, &INSTALL);
        assert_eq!(preview.requester_reason, REASON);
        assert_eq!(operands(&ask, &shown::TARGET_PACK), ["speech"]);
        assert_eq!(choices(&preview), [ApproveOnce, ApproveAlways, Deny]);
        done(lab.choose(OWNER, &preview, ApproveOnce));
        runs(&mut lab, held_id, &agent, &request);
        assert!(installed(&lab.gate, &speech.pin()));

        // The power alone: for good or not at all.
        let request = ask_for(&mut lab, INSTALL, None);
        held(lab.tell(&agent, &request));
        let [preview] = lab.openings_asked(OWNER).try_into().unwrap();
        assert_eq!(choices(&preview), [ApproveAlways, Deny]);
        done(lab.choose(OWNER, &preview, ApproveAlways));
        assert!(lab.tick().refused.is_empty());
        let outcome: OpeningOutcome = decode(&done(lab.tell(&agent, &request)).0);
        assert!(matches!(outcome, OpeningOutcome::KeyOpened { key, .. } if key == INSTALL));
        let call = with_declaration(&mut lab, INSTALL, &linked("nearby", 0));
        done(lab.tell(&agent, &call));
        let request = ask_for(&mut lab, INSTALL, None);
        assert_eq!(
            refused(lab.tell(&agent, &request)).word,
            OPENING_ALREADY_OPEN
        );
    }
}

/// An act on a person is asked once at a time: no Always allow, on the card or behind it.
#[test]
fn putting_a_person_out_is_allowed_once_and_never_for_good() {
    let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
    lab.people_move_without_an_ask();
    let dan = lab.let_in("Dan", &[powers::READ]);
    let args = PutOutArgs {
        person: dan.person,
        how: PutOutHow::Remove,
    };
    let frame = lab.frame(&PUT_OUT, encode(&args), vault_place());
    let call = lab.request(PUT_OUT, frame, vault_place());
    let (held_id, _) = held(lab.tell(&agent, &call));
    let (ask, preview) = one_ask(&mut lab, &PUT_OUT);
    assert_eq!(
        operands(&ask, &shown::TARGET_PERSON),
        [dan.person.0.to_hex()]
    );
    assert_eq!(choices(&preview), [ApproveOnce, Deny]);
    assert_eq!(preview.warning, ENGINE_WARNING_ONCE_ONLY);
    assert_no_always(&mut lab, &preview);
    done(lab.choose(OWNER, &preview, ApproveOnce));
    runs(&mut lab, held_id, &agent, &call);
    assert!(!lab.gate.folded.people.is_in(&dan.person));
    assert_eq!(lab.gate.folded.grant.standing_of(&agent.holder()).len(), 1);
}

/// Loss: an agent that works in a project asks for an install the vault's fold then counts for nothing.
#[test]
fn a_vault_level_act_called_from_a_project_is_asked_for_and_run_at_the_vault() {
    let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
    let mut peer = lab.pair_in_full();
    let speech = linked("speech", 0);
    let away = world("a project's world");
    let frame = lab.frame(&INSTALL, speech.encode(), away);
    let call = lab.request(INSTALL, frame, away);
    let (held_id, _) = held(lab.tell(&agent, &call));
    let (_, preview) = one_ask(&mut lab, &INSTALL);
    assert_eq!(
        (preview.reach, preview.place),
        (Reach::Vault, vault_place())
    );
    done(lab.choose(OWNER, &preview, ApproveOnce));
    runs(&mut lab, held_id, &agent, &call);
    assert!(installed(&lab.gate, &speech.pin()));
    lab.exchange(&mut peer);
    assert!(peer.folded.pins[&Name::new("speech")].contains(&speech.pin().hash.0));
}

/// Loss: on a vault our host signs its Owner in to, or for an agent that may only propose here, no ask can be answered.
#[test]
fn it_holds_on_a_hosted_vault_and_for_an_agent_not_named_here() {
    let mut lab = Lab::open(Rooting::Hosted, vec![probe()]);
    lab.open_sudo();
    lab.set(OPENING_REASK_MS, Value::Int(0));
    let agent = lab.let_in_agent("Eve", &[powers::READ]);
    let speech = linked("speech", 0);
    let call = with_declaration(&mut lab, INSTALL, &speech);
    let (held_id, _) = held(lab.tell(&agent, &call));
    let (_, preview) = one_ask(&mut lab, &INSTALL);
    done(lab.choose(OWNER, &preview, ApproveOnce));
    runs(&mut lab, held_id, &agent, &call);
    assert!(installed(&lab.gate, &speech.pin()));
    let (held_id, _) = held(lab.call(&agent, REMOVE, &speech.name));
    let (_, preview) = owner_commits(&mut lab, &REMOVE);
    done(lab.choose(OWNER, &preview, ApproveOnce));
    last_receipt(&mut lab, held_id);
    assert!(!installed(&lab.gate, &speech.pin()));

    let mut lab = Lab::rooted();
    let unnamed = lab.let_in_unnamed_agent("Ivy", &[powers::READ]);
    let call = with_declaration(&mut lab, INSTALL, &speech);
    let (held_id, _) = held(lab.tell(&unnamed, &call));
    let (_, preview) = one_ask(&mut lab, &INSTALL);
    done(lab.choose(OWNER, &preview, ApproveOnce));
    runs(&mut lab, held_id, &unnamed, &call);
    assert!(installed(&lab.gate, &speech.pin()));
}

/// An act that waits by itself when an Owner makes it is not settled by the one yes: he is told so at the answer, the
/// ask stays, and nothing runs.
#[test]
fn a_yes_never_stands_for_a_wait_of_the_owners_own_act() {
    use core_checkin::{Mode, Subject, Whom, classes};
    let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
    lab.second_owner("Bea");
    let give = grant_of(agent.holder(), &[powers::WORK]);
    let owner = lab.owner;
    let class = Subject::Class(classes::WIDEN_OTHERS_GRANT);
    lab.mode(Whom::Person(owner), class, Mode::AlwaysAsk);
    let direct = lab.call(OWNER, GIVE, &give);
    assert!(
        matches!(direct, core_gate::CallAnswer::Held { .. }),
        "the Owner's own give waits here"
    );
    let grants = lab.gate.folded.grant.standing_of(&agent.holder()).len();
    held(lab.call(&agent, GIVE, &give));
    let preview = lab.asked_for_verb(OWNER, &GIVE);
    let refusal = refused(lab.choose(OWNER, &preview, ApproveOnce));
    assert_eq!(refusal.word, OTHER_ACT);
    assert_eq!(
        lab.gate.folded.grant.standing_of(&agent.holder()).len(),
        grants
    );
    assert!(
        lab.openings_asked(OWNER)
            .iter()
            .any(|p| p.ask == preview.ask)
    );
}

/// Loss: the Owner says yes to removing the pack he was shown, and another version of it goes.
#[test]
fn a_yes_ends_with_the_pack_it_was_shown_for() {
    let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
    let speech = linked("speech", 0);
    lab.install(&speech);
    let (held_id, _) = held(lab.call(&agent, REMOVE, &speech.name));
    let (_, preview) = owner_commits(&mut lab, &REMOVE);
    lab.owner(SWITCH_OFF, &speech.name);
    // The card says so, and the yes of the card before is refused.
    let (_, now) = one_ask(&mut lab, &REMOVE);
    assert_eq!(choices(&now), [Deny]);
    assert_eq!(now.warning, ENGINE_WARNING_STALE);
    refused(lab.choose(OWNER, &preview, ApproveOnce));
    done(lab.choose(OWNER, &preview, Deny));
    lab.tick();
    assert!(read_held(&lab.rows(), &held_id).is_none());
    let (_, row) = core_pack::read_row(&lab.rows(), &speech.name)
        .unwrap()
        .unwrap();
    assert_eq!(row.state, core_pack::PackState::Off);
}

/// Loss: an ask about one Grant goes stale because another was given meanwhile.
#[test]
fn a_grant_is_taken_back_though_another_was_given_meanwhile() {
    for start in STARTS {
        let (mut lab, agent) = vault_and_agent(start);
        let [dan, rex] = ["Dan", "Rex"].map(|name| lab.let_in(name, &[powers::READ]));
        let grant = lab.gate.folded.grant.standing_of(&dan.holder())[0].id;
        let (held_id, _) = held(lab.call(&agent, TAKE_BACK, &TakeBack { grant }));
        lab.give(rex.holder(), &[powers::WORK]);
        let (_, preview) = owner_commits(&mut lab, &TAKE_BACK);
        done(lab.choose(OWNER, &preview, ApproveOnce));
        last_receipt(&mut lab, held_id);
        assert!(lab.gate.folded.grant.standing_of(&dan.holder()).is_empty());
        assert_eq!(lab.gate.folded.grant.standing_of(&rex.holder()).len(), 2);
    }
}

#[track_caller]
fn profile_card(
    lab: &mut Lab,
    verb: &Name,
    target: &Device,
    label: &str,
) -> (OpenAskSeen, OpeningPreview) {
    let (ask, preview) = owner_commits(lab, verb);
    assert_eq!(
        operands(&ask, &shown::TARGET_PERSON),
        [target.person.0.to_hex()]
    );
    assert_eq!(operands(&ask, &shown::TARGET_CURRENT_LABEL), [label]);
    assert_no_always(lab, &preview);
    (ask, preview)
}

#[track_caller]
fn approve_profile(lab: &mut Lab, held: HeldId, preview: &OpeningPreview, caller: &Device) {
    let grants = lab.gate.folded.grant.all().count();
    done(lab.choose(OWNER, preview, ApproveOnce));
    let receipt = last_receipt(lab, held);
    assert_eq!(receipt.actor, Holder::person(lab.owner));
    assert_eq!(receipt.under, [lab.owner_grant().0]);
    assert!(lab.gate.folded.once_yes.for_ask(&preview.ask).is_none());
    assert_eq!(lab.gate.folded.grant.all().count(), grants);
    let standing = lab.gate.folded.grant.standing_of(&caller.holder());
    assert!(
        standing
            .iter()
            .all(|g| !g.powers.contains(&person::RENAME_OTHERS))
    );
    assert!(!core_grant::is_owner(
        caller.person,
        &lab.gate.folded.grant,
        &lab.gate.folded.people,
    ));
    assert!(lab.asks(OWNER).is_empty());
}

fn face(person: PersonId, face: Option<Face>) -> SetFaceArgs {
    SetFaceArgs {
        person: Some(person),
        face,
    }
}

#[test]
fn a_number_face_waits_for_one_owner_and_a_denied_clear_keeps_it() {
    let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
    let bob = lab.let_in("Bob", &[]);
    let number = Some(Face::Number(47));
    let (h, _) = held(lab.call(&agent, SET_OWN_FACE, &face(bob.person, number)));
    let (ask, card) = profile_card(&mut lab, &SET_OWN_FACE, &bob, "Bob");
    assert_eq!(operands(&ask, &shown::TARGET_FACE), ["47"]);
    assert_eq!(person::read_face(&lab.rows(), &bob.person), None);
    approve_profile(&mut lab, h, &card, &agent);
    assert_eq!(person::read_face(&lab.rows(), &bob.person), number);
    held(lab.call(&agent, SET_OWN_FACE, &face(bob.person, None)));
    let (ask, card) = owner_commits(&mut lab, &SET_OWN_FACE);
    assert_eq!(operands(&ask, &shown::TARGET_FACE), ["clear"]);
    lab.deny_ask(card.ask);
    assert_eq!(person::read_face(&lab.rows(), &bob.person), number);
}

#[test]
fn the_owner_pins_the_exact_readable_picture_edition() {
    use core_gate::core_body::part_b::people::{FaceSeen, READ, WhoIsInForm};
    let (mut lab, alice, _, file) = portrait();
    let bob = lab.let_in("Bob", &[]);
    let picture = Some(Face::File { file, version: 1 });
    let (h, _) = held(lab.call(&alice, SET_OWN_FACE, &face(bob.person, picture)));
    let (ask, card) = profile_card(&mut lab, &SET_OWN_FACE, &bob, "Bob");
    assert_eq!(operands(&ask, &shown::TARGET_FILE), [file.to_hex()]);
    assert_eq!(operands(&ask, &shown::TARGET_VERSION), ["1"]);
    assert_eq!(person::read_face(&lab.rows(), &bob.person), None);
    approve_profile(&mut lab, h, &card, &alice);
    assert_eq!(person::read_face(&lab.rows(), &bob.person), picture);
    let seen: WhoIsInForm = lab.read(&alice, READ, &());
    assert_eq!(
        seen.faces,
        [(
            bob.person,
            FaceSeen::File {
                file,
                version: 1,
                place: vault_place()
            }
        )]
    );
    let reader = lab.let_in("Reader", &[powers::READ]);
    assert!(
        lab.read::<_, WhoIsInForm>(&reader, READ, &())
            .faces
            .is_empty()
    );
}

#[test]
fn a_rename_and_an_alias_edit_are_separate_exact_acts_of_the_owner() {
    let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
    let bob = lab.let_in("Bob", &[]);
    let person = bob.person;
    let rename = RenameArgs {
        person,
        label: "Robin".into(),
    };
    let aliases = EditAliasesArgs {
        person,
        add: vec!["Rob".into(), "R, B".into()],
        remove: vec!["Bob".into()],
    };
    let (h, _) = held(lab.call(&agent, RENAME, &rename));
    let (ask, card) = profile_card(&mut lab, &RENAME, &bob, "Bob");
    assert_eq!(operands(&ask, &shown::TARGET_LABEL), ["Robin"]);
    assert_eq!(
        person::read_person(&lab.rows(), &person).unwrap().label,
        "Bob"
    );
    approve_profile(&mut lab, h, &card, &agent);
    assert_eq!(
        person::read_person(&lab.rows(), &person).unwrap().label,
        "Robin"
    );
    assert_eq!(person::read_aliases(&lab.rows(), &person), ["Bob"]);
    let (h, _) = held(lab.call(&agent, EDIT_ALIASES, &aliases));
    let (ask, card) = profile_card(&mut lab, &EDIT_ALIASES, &bob, "Robin");
    assert_eq!(operands(&ask, &shown::TARGET_ADD), [r#"["Rob", "R, B"]"#]);
    assert_eq!(operands(&ask, &shown::TARGET_REMOVE), [r#"["Bob"]"#]);
    approve_profile(&mut lab, h, &card, &agent);
    let before = person::read_person_with_aliases(&lab.rows(), &person).unwrap();
    assert_eq!(before.1, ["R, B", "Rob"]);
    let next = RenameArgs {
        person,
        label: "Robert".into(),
    };
    held(lab.call(&agent, RENAME, &next));
    let (_, card) = owner_commits(&mut lab, &RENAME);
    lab.deny_ask(card.ask);
    let undo = EditAliasesArgs {
        person,
        add: aliases.remove,
        remove: aliases.add,
    };
    held(lab.call(&agent, EDIT_ALIASES, &undo));
    let (_, card) = owner_commits(&mut lab, &EDIT_ALIASES);
    lab.deny_ask(card.ask);
    assert_eq!(
        person::read_person_with_aliases(&lab.rows(), &person),
        Some(before)
    );
}

#[track_caller]
fn stale_profile(lab: &mut Lab, verb: &Name, old: &OpeningPreview) {
    let (_, now) = one_ask(lab, verb);
    assert_eq!(choices(&now), [Deny]);
    assert_eq!(now.warning, ENGINE_WARNING_STALE);
    refused(lab.choose(OWNER, old, ApproveOnce));
    lab.deny_ask(now.ask);
}

#[test]
fn a_changed_person_file_or_edition_leaves_only_deny() {
    use core_rows::memory::{EntityId, entity_draft, read_entity};
    use core_rows::store::Batch;
    let (mut lab, alice, pack, file) = portrait();
    lab.set(OPENING_REASK_MS, Value::Int(0));
    let bob = lab.let_in("Bob", &[]);
    let person = bob.person;
    let rename = RenameArgs {
        person,
        label: "Robert".into(),
    };
    held(lab.call(&alice, RENAME, &rename));
    let (_, card) = owner_commits(&mut lab, &RENAME);
    done(lab.call(&bob, SET_OWN_FACE, &face(person, Some(Face::Number(4)))));
    stale_profile(&mut lab, &RENAME, &card);
    assert_eq!(
        person::read_person(&lab.rows(), &person).unwrap().label,
        "Bob"
    );
    let picture = face(person, Some(Face::File { file, version: 1 }));
    held(lab.call(&alice, SET_OWN_FACE, &picture));
    let (_, card) = owner_commits(&mut lab, &SET_OWN_FACE);
    let (row, mut body) = read_entity(&lab.rows(), &EntityId(file)).unwrap();
    body.label = "changed.png".into();
    lab.plant(Batch::new().put(entity_draft(EntityId(file), row.place, &body)));
    stale_profile(&mut lab, &SET_OWN_FACE, &card);
    assert_eq!(
        person::read_face(&lab.rows(), &person),
        Some(Face::Number(4))
    );

    held(lab.call(&alice, SET_OWN_FACE, &picture));
    let (_, card) = owner_commits(&mut lab, &SET_OWN_FACE);
    done(lab.call(&alice, pack.archive_verb, &(file, 1u64)));
    stale_profile(&mut lab, &SET_OWN_FACE, &card);
    assert_eq!(
        person::read_face(&lab.rows(), &person),
        Some(Face::Number(4))
    );
}

#[test]
fn unknown_people_and_missing_or_unreadable_pictures_never_open_an_ask() {
    let (mut lab, alice, _, file) = portrait();
    let bob = lab.let_in("Bob", &[powers::READ]);
    let person = PersonId(id("missing person"));
    let quiet = lab.footprint();
    refused(lab.call(
        &alice,
        RENAME,
        &RenameArgs {
            person,
            label: "Nobody".into(),
        },
    ));
    refused(lab.call(
        &alice,
        EDIT_ALIASES,
        &EditAliasesArgs {
            person,
            add: vec!["Alias".into()],
            remove: vec![],
        },
    ));
    refused(lab.call(&alice, SET_OWN_FACE, &face(person, None)));
    for (caller, target, file, version) in [
        (&alice, bob.person, file, 0),
        (&alice, bob.person, file, 2),
        (&alice, bob.person, id("missing picture"), 1),
        (&bob, alice.person, file, 1),
    ] {
        let args = face(target, Some(Face::File { file, version }));
        assert_eq!(
            refused(lab.call(caller, SET_OWN_FACE, &args)).word,
            MISSING_POWER
        );
    }
    assert_eq!(lab.footprint(), quiet);
    assert!(lab.asks(OWNER).is_empty());
}

#[test]
fn self_and_bound_companion_profile_edits_need_no_check_in() {
    use core_people::acts::{BIND_COMPANION, BindCompanionArgs};
    let mut lab = Lab::rooted();
    let bob = lab.let_in("Bob", &[]);
    let pip = lab.let_in_agent("Pip", &[]);
    lab.owner(
        BIND_COMPANION,
        &BindCompanionArgs {
            agent: pip.person,
            behind: bob.person,
        },
    );
    let before = lab.footprint();
    for (person, name) in [(bob.person, "Rob"), (pip.person, "Scout")] {
        let rename = RenameArgs {
            person,
            label: name.into(),
        };
        let aliases = EditAliasesArgs {
            person,
            add: vec!["Pal".into()],
            remove: vec![],
        };
        let number = Some(Face::Number(8));
        done(lab.call(&bob, RENAME, &rename));
        done(lab.call(&bob, EDIT_ALIASES, &aliases));
        done(lab.call(&bob, SET_OWN_FACE, &face(person, number)));
        let (row, picture, names) =
            person::read_person_with_face_and_aliases(&lab.rows(), &person).unwrap();
        assert_eq!(row.label, name);
        assert_eq!(picture, number);
        assert!(names.contains(&"Pal".to_string()));
    }
    assert_eq!(lab.footprint()[..2], before[..2]);
    assert!(lab.asks(OWNER).is_empty());
}

/// Loss: `checkin.request_opening` with an attached risky Setting write or Pin downgrades `OwnerCommits`
/// to `MissingPower`, letting non-Owner holders of `setting.set` answer or granting standing power.
#[test]
fn attached_risky_setting_and_pin_openings_stay_owner_commits() {
    let ask_attached = |lab: &mut Lab, verb: Name, args: Vec<u8>| {
        let request = OpeningRequest {
            key: SET,
            requester_reason: REASON.into(),
            target: Some(OpeningTarget {
                verb: verb.clone(),
                frame: lab.frame(&verb, args, vault_place()),
            }),
        };
        let frame = lab.frame(&REQUEST_OPENING, encode(&request), vault_place());
        lab.request(REQUEST_OPENING, frame, vault_place())
    };

    let assert_non_owner_holder_cannot_answer =
        |lab: &mut Lab, setter: &Device, preview: &OpeningPreview| {
            let row = core_checkin::read_ask(&lab.rows(), preview.ask).unwrap().0;
            assert_eq!(row.rungs[0].people, [lab.owner]);
            assert!(!on_a_rung(&row, setter.person));
            assert!(lab.asks(setter).is_empty());

            let forged = lab.answer_to(preview, ApproveOnce);
            let binding = OpeningBinding {
                vault: lab.gate.folded.vault.vault(),
                machine: lab.gate.machine(),
                ask: preview.ask,
                owner: setter.person,
                owner_kind: PersonKind::Human,
                requester: preview.requester,
                fork: None,
                place: preview.place,
                reach: preview.reach,
                source: preview.source.clone(),
                proposal: read_held_of(lab, preview).call,
                request: OpeningRequest {
                    key: preview.key.clone(),
                    requester_reason: preview.requester_reason.clone(),
                    target: Some(OpeningTarget {
                        verb: preview.target.as_ref().unwrap().verb.clone(),
                        frame: read_held_of(lab, preview).input,
                    }),
                },
                effect: Some(forged.effect),
                named: Vec::new(),
            };
            let full = binding
                .preview_with(Some(preview.key.clone()), true, None)
                .unwrap();
            let call = lab.offered(&full, ApproveOnce, forged.proof);
            refused(lab.answer_by(setter, preview, &forged, call));
            assert_eq!(lab.openings_asked(OWNER).len(), 1);
        };

    let run_case = |lab: &mut Lab, agent: &Device, setter: &Device, verb: Name, args: Vec<u8>| {
        let grants_before = lab.gate.folded.grant.all().count();
        let req = ask_attached(lab, verb.clone(), args);
        let (held_id, _) = held(lab.tell(agent, &req));
        let (_, preview) = owner_commits(lab, &verb);
        assert_non_owner_holder_cannot_answer(lab, setter, &preview);
        assert_no_always(lab, &preview);
        done(lab.choose(OWNER, &preview, ApproveOnce));
        let (out, receipt) = done(lab.resume(held_id));
        assert_eq!(receipt.actor, Holder::person(lab.owner));
        let outcome: OpeningOutcome = decode(&out);
        assert!(matches!(
            outcome,
            OpeningOutcome::TargetDone { verb: ref v, grant: None, .. } if *v == verb
        ));
        assert_eq!(lab.gate.folded.grant.all().count(), grants_before);
        assert!(
            lab.gate
                .folded
                .grant
                .standing_of(&agent.holder())
                .iter()
                .all(|g| !g.powers.contains(&SET))
        );
        assert!(lab.asks(OWNER).is_empty());
    };

    for start in STARTS {
        let (mut lab, agent) = vault_and_agent(start);
        let setter = lab.let_in("Setter", &[powers::READ, SET, ANSWER]);
        let value_in_force = |lab: &Lab, key: &Name| {
            core_setting::value_in_force(
                &lab.rows(),
                &lab.gate.tables.keys,
                key,
                &core_setting::ReadAt::vault(),
            )
            .unwrap()
            .value
        };
        let pin_slot = |lab: &Lab, key: &Name| {
            let decl = lab.gate.tables.keys.get(key).unwrap();
            core_setting::read_pin_slot(&lab.rows(), decl, &SettingPlace::Vault)
        };

        // 1. Attached `setting.set` on a risky key (`SetBy::Risky`).
        let risky_set = SlotValue {
            key: VETO_WINDOW_MS,
            place: SettingPlace::Vault,
            value: Value::Int(5_000),
        };
        run_case(&mut lab, &agent, &setter, SET, encode(&risky_set));
        assert_eq!(value_in_force(&lab, &VETO_WINDOW_MS), Value::Int(5_000));

        // 2. Attached `setting.clear` on that risky key.
        let risky_clear = Slot {
            key: VETO_WINDOW_MS,
            place: SettingPlace::Vault,
        };
        run_case(&mut lab, &agent, &setter, CLEAR, encode(&risky_clear));
        assert_eq!(value_in_force(&lab, &VETO_WINDOW_MS), Value::Int(0));

        // 3. Attached `setting.set` on a normal key with `WriteMode::Pin`.
        let pin_set = SlotValue {
            key: HOLD_OUTSIDE_CLAIMS,
            place: SettingPlace::Vault,
            value: Value::Bool(true),
        }
        .with_mode(WriteMode::Pin);
        run_case(&mut lab, &agent, &setter, SET, encode(&pin_set));
        assert_eq!(
            pin_slot(&lab, &HOLD_OUTSIDE_CLAIMS),
            (SlotRead::Value(Value::Bool(true)), SlotStanding::Settled)
        );

        // 4. Attached `setting.clear` on that normal-key Pin.
        let pin_clear = Slot {
            key: HOLD_OUTSIDE_CLAIMS,
            place: SettingPlace::Vault,
        }
        .with_mode(WriteMode::Pin);
        run_case(&mut lab, &agent, &setter, CLEAR, encode(&pin_clear));
        assert_eq!(
            pin_slot(&lab, &HOLD_OUTSIDE_CLAIMS),
            (SlotRead::NoRow, SlotStanding::Empty)
        );
    }
}

/// Loss: a stale `RunsAsRequester` pack ask lets `ApproveAlways` commit a standing Grant or
/// `ApproveOnce` commit a signed `checkin.once_yes` after the bound pack catalogue row drifted.
#[test]
fn stale_bound_selection_refuses_approve_always_and_approve_once_on_requester_run_ask() {
    for start in STARTS {
        let (mut lab, agent) = vault_and_agent(start);
        let speech = linked("speech", 0);
        lab.install(&speech);

        // Case A: bound pack catalogue row version drifts while pack stays Active.
        let (held_id, _) = held(lab.call(&agent, SWITCH_OFF, &speech.name));
        let (_, preview) = one_ask(&mut lab, &SWITCH_OFF);
        assert_eq!(choices(&preview), [ApproveOnce, ApproveAlways, Deny]);

        lab.owner(SWITCH_OFF, &speech.name);
        lab.owner(SWITCH_ON, &speech.name);

        let (_, now) = one_ask(&mut lab, &SWITCH_OFF);
        assert_eq!(choices(&now), [Deny]);
        assert_eq!(now.warning, ENGINE_WARNING_STALE);

        let grants = lab.gate.folded.grant.all().count();
        assert_eq!(
            refused(lab.choose(OWNER, &preview, ApproveAlways)).word,
            OTHER_ACT
        );
        assert_eq!(lab.gate.folded.grant.all().count(), grants);
        assert!(
            lab.gate
                .folded
                .grant
                .standing_of(&agent.holder())
                .iter()
                .all(|g| !g.powers.contains(&SWITCH_OFF))
        );
        assert!(
            lab.openings_asked(OWNER)
                .iter()
                .any(|p| p.ask == preview.ask)
        );

        assert_eq!(
            refused(lab.choose(OWNER, &preview, ApproveOnce)).word,
            OTHER_ACT
        );
        assert!(lab.gate.folded.once_yes.for_ask(&preview.ask).is_none());
        assert!(
            lab.openings_asked(OWNER)
                .iter()
                .any(|p| p.ask == preview.ask)
        );

        done(lab.choose(OWNER, &preview, Deny));
        assert!(lab.tick().refused.is_empty());
        assert!(read_held(&lab.rows(), &held_id).is_none());
        assert!(installed(&lab.gate, &speech.pin()));
        assert_eq!(lab.gate.folded.grant.all().count(), grants);
        assert!(lab.gate.folded.once_yes.for_ask(&preview.ask).is_none());

        // Case B: bound pack catalogue row disappears completely.
        let (held_id, _) = held(lab.call(&agent, SWITCH_OFF, &speech.name));
        let (_, preview) = one_ask(&mut lab, &SWITCH_OFF);
        lab.owner(REMOVE, &speech.name);

        let (_, now) = one_ask(&mut lab, &SWITCH_OFF);
        assert_eq!(choices(&now), [Deny]);
        assert_eq!(now.warning, ENGINE_WARNING_STALE);

        assert_eq!(
            refused(lab.choose(OWNER, &preview, ApproveAlways)).word,
            OTHER_ACT
        );
        assert_eq!(
            refused(lab.choose(OWNER, &preview, ApproveOnce)).word,
            OTHER_ACT
        );
        assert_eq!(lab.gate.folded.grant.all().count(), grants);
        assert!(lab.gate.folded.once_yes.for_ask(&preview.ask).is_none());

        done(lab.choose(OWNER, &preview, Deny));
        assert!(lab.tick().refused.is_empty());
        assert!(read_held(&lab.rows(), &held_id).is_none());
    }
}

/// Loss: re-submitting a previously denied core-write call (`Slot::Released(at)`) bypasses
/// `ASKS_WAITING_AT_ONCE` once `reask_ms` elapses (or when `OPENING_REASK_MS == 0`).
#[test]
fn released_slot_resubmission_cannot_exceed_waiting_core_write_cap() {
    for reask_ms in [0i64, 60_000] {
        let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
        lab.set(OPENING_REASK_MS, Value::Int(reask_ms));

        let denied_pack = linked("denied", 0);
        let first = with_declaration(&mut lab, INSTALL, &denied_pack);
        let (held_id, _) = held(lab.tell(&agent, &first));
        let (_, preview) = one_ask(&mut lab, &INSTALL);
        done(lab.choose(OWNER, &preview, Deny));
        assert!(lab.tick().refused.is_empty());
        assert!(read_held(&lab.rows(), &held_id).is_none());
        assert!(lab.asks(OWNER).is_empty());

        for minor in 0..8 {
            let call = with_declaration(&mut lab, INSTALL, &linked("queued", minor));
            held(lab.tell(&agent, &call));
        }
        assert_eq!(lab.asks(OWNER).len(), 8);

        if reask_ms > 0 {
            let too_soon = with_declaration(&mut lab, INSTALL, &denied_pack);
            let r = refused(lab.tell(&agent, &too_soon));
            assert_eq!(r.word, OPENING_ASKED_TOO_SOON);
            assert!(
                r.why.contains("from Moment("),
                "expected exact retry moment despite full waiting queue, got: {}",
                r.why
            );
            assert_eq!(lab.asks(OWNER).len(), 8);
            lab.later(reask_ms as u64);
        }

        let resubmitted = with_declaration(&mut lab, INSTALL, &denied_pack);
        assert_eq!(
            refused(lab.tell(&agent, &resubmitted)).word,
            OPENING_REQUEST_WAITS
        );
        assert_eq!(lab.asks(OWNER).len(), 8);

        // Once one of the 8 waiting asks is cleared, the released slot may wait again (staying <= 8).
        let one_waiting = lab.openings_asked(OWNER)[0].clone();
        done(lab.choose(OWNER, &one_waiting, Deny));
        assert!(lab.tick().refused.is_empty());
        assert_eq!(lab.asks(OWNER).len(), 7);

        let now_fits = with_declaration(&mut lab, INSTALL, &denied_pack);
        held(lab.tell(&agent, &now_fits));
        assert_eq!(lab.asks(OWNER).len(), 8);
    }
}
