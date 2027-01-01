//! Legacy vault openings and per-holder keys translate into revocable grants on replay.

use crate::laboratory::*;
use core_decls::grant::{EndChoice, GrantId, GrantKind, Holder, Reach, powers, roles};
use core_decls::setting::Value;
use core_gate::core_body::part_b::grant::{GIVE, TAKE_BACK};
use core_gate::core_body::part_b::machine::{NameArgs, REDEEM, SET_NAME, SHOW_LINK, ShowLinkArgs};
use core_gate::core_body::part_b::people::{ACCEPT, INVITE, InvitationArgs, InviteArgs, Invited};
use core_gate::open::{Start, vault_place};
use core_gate::{CallAnswer, Gate};
use core_gate_read::fold;
use core_gate_read::folded::{FoldContext, Folded};
use core_grant::fold::{Narrow, TakeBack, act_kinds, payload};
use core_grant::judge::setting_key_power;
use core_grant::rows::{GrantRow, TABLE_GRANT, read_body, translated_grant_row_key};
use core_grant::{
    ActPowerContext, ActPowerQuery, ActPowerRoute, ActPowerSource, AgentReach, Giver, GrantState,
};
use core_machine::acts::{KIND_NAME_SET, NameSet};
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
use core_machine::rows::TABLE_DISPLAY_NAME;
use core_machine::{DeviceClass, DisplayName, MachineClass, MachineId};
use core_people::{PersonId, PersonKind};
use core_replica::{Unit, encode as encode_unit};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, RowKey, View};
use core_scope::ParentChain;
use core_setting::{SettingActPayload, SettingPlace, SlotId, SlotWrite};
use core_vault::{SignedAct, Verdict, log};
use tempfile::TempDir;

fn power(gate: &Gate, person: PersonId, ms: u64) -> Option<ActPowerSource> {
    let descriptor = gate
        .folded
        .act_power_descriptor(&gate.tables, &SET_NAME)
        .unwrap();
    let judgement = gate.folded.act_power_at(&ActPowerQuery {
        descriptor: &descriptor,
        holder: Holder::person(person),
        reach: &Reach::Vault,
        chain: &ParentChain::default(),
        route: ActPowerRoute::Direct {
            direct_owner_eligible: true,
            machine_reach: AgentReach::Acts,
            run_grants: None,
        },
        context: ActPowerContext::Live {
            authority_now: Moment(ms),
            recording_now: Moment(ms),
            pause_after: &Value::Absent,
            last_use_of: &|_| None,
        },
        role_presets: Some(gate.verbs.role_presets()),
    });
    judgement
        .allowed()
        .map(|a| a.primary().expect("allowed without a grant").clone())
}

fn source(gate: &Gate, who: &Device, ms: u64) -> GrantId {
    power(gate, who.person, ms)
        .expect("missing power")
        .grant_id()
}

// Historical setting writes have to arrive as signed acts. The modern door uses grant.set_power.
fn legacy_setting(lab: &mut Lab, open: bool) -> SignedAct {
    let key = opening_of(&SET_NAME).0;
    let place = SettingPlace::Vault;
    let seen = lab.gate.folded.setting.heads(&SlotId {
        key: key.clone(),
        place,
    });
    let change = SlotWrite::set(key, place, &Value::Bool(open), seen);
    let bytes = SettingActPayload {
        writes: vec![change],
    }
    .encode();
    let act = lab.this_machine_signs(core_setting::ACT_SET, bytes);
    assert_eq!(log::verdict(&lab.rows(), &act), Some(Verdict::Counted));
    log::act(&lab.rows(), &act).unwrap()
}

fn rename(lab: &mut Lab, who: &Device, machine: MachineId, name: &str) -> CallAnswer {
    lab.call(
        who,
        SET_NAME,
        &NameArgs {
            machine,
            name: name.into(),
        },
    )
}

#[track_caller]
fn assert_name(gate: &Gate, phone: MachineId, name: &str) {
    let key = RowKey::by_id(TABLE_DISPLAY_NAME, phone.0);
    let row = gate.store.snapshot().get(&key).unwrap();
    let label: String = row.read_in_form().unwrap();
    assert_eq!(label, name);
    assert_eq!(gate.folded.machine.display_name(&phone), Some(name));
}

fn pin(lab: &mut Lab) -> ChallengeBoundPin {
    let link = ShowLinkArgs {
        reach: Reach::Vault,
        answer: Some(LinkAnswer {
            owner: lab.owner,
            class: MachineClass::Work,
        }),
        temporary: None,
    };
    lab.read(OWNER, SHOW_LINK, &link)
}

fn paired() -> (Lab, TempDir, Gate, MachineId) {
    let mut lab = Lab::open(Rooting::Rooted, vec![]);
    let dir = TempDir::new().unwrap();
    let mut peer = reopen_peer_in_folder(&dir, &[], lab.next());
    let reply = peer
        .answer_pairing_as(&pin(&mut lab), DeviceClass::Phone, lab.next())
        .unwrap();
    let phone: MachineId = lab.read(OWNER, REDEEM, &reply);
    assert_eq!(phone, MachineId(peer.machine()));
    (lab, dir, peer, phone)
}

fn ordered(lab: &Lab) -> Vec<SignedAct> {
    let rows = lab.rows();
    lab.gate
        .folded
        .order()
        .iter()
        .map(|id| log::act(&rows, id).unwrap())
        .collect()
}

fn replay<'a>(
    pin: &ChallengeBoundPin,
    acts: impl IntoIterator<Item = &'a SignedAct>,
    mut ms: u64,
) -> (TempDir, Gate) {
    let dir = TempDir::new().unwrap();
    let mut gate = reopen_peer_in_folder(&dir, &[], at(ms));
    gate.answer_pairing_as(pin, DeviceClass::Phone, at(ms + 1))
        .unwrap();
    let peer = MachineId(id("replay-peer"));
    for act in acts {
        ms += 10;
        let report = gate.receive(peer, vec![encode_unit(&Unit::Act(act.clone()))], at(ms));
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
    (dir, gate)
}

#[test]
fn openings_after_refold() {
    let (mut lab, _dir, mut peer, phone) = paired();
    let (key, power_name) = opening_of(&SET_NAME);
    let maya = lab.let_in("Maya", &[]);
    let noah = lab.let_in("Noah", &[]);
    let tessa = lab.let_in("Tessa", &[]);
    let holders = [&maya, &noah].map(|who| (who, lab.give(who.holder(), &[SET_NAME])));
    let desc = lab
        .gate
        .folded
        .act_power_descriptor(&lab.gate.tables, &SET_NAME)
        .unwrap();
    assert_eq!(desc.branch_power(), &power_name);
    assert_eq!(desc.ordinary_power(), &SET_NAME);
    assert_eq!(desc.legacy_key(), Some(&key));
    assert!(desc.role_defaults().contains(&roles::ADMIN));
    assert!(desc.role_defaults().contains(&roles::DEPUTY));
    assert!(!desc.role_defaults().contains(&roles::MEMBER));
    for (who, _) in holders {
        assert_eq!(power(&lab.gate, who.person, 5_000), None);
    }

    legacy_setting(&mut lab, true);
    assert_eq!(power(&lab.gate, tessa.person, 5_000), None);
    let grant = source(&lab.gate, &maya, 5_000);
    let row = lab
        .rows()
        .get(&RowKey::by_id(TABLE_GRANT, grant.0))
        .unwrap();
    let Some(GrantRow::LegacyOpening(opening)) = read_body::<GrantRow>(&row) else {
        panic!("missing legacy grant")
    };
    assert_eq!(opening.id, grant);
    assert_eq!(opening.state, GrantState::Standing);
    assert!(!opening.source_ids.is_empty());
    for (who, ordinary) in holders {
        assert_eq!(
            power(&lab.gate, who.person, 5_000),
            Some(ActPowerSource::LegacyVaultOpening {
                grant,
                giver: Giver::Person(lab.owner),
                reach: Reach::Vault,
                legacy_key: key.clone(),
                source_ids: opening.source_ids.clone(),
                ordinary_grants: vec![ordinary],
            })
        );
    }

    let liam = lab.let_in("Liam", &[SET_NAME]);
    assert_eq!(source(&lab.gate, &liam, 6_000), grant);
    for (who, label) in [(&maya, "Harbor"), (&noah, "Lighthouse")] {
        done(rename(&mut lab, who, phone, label));
        assert_name(&lab.gate, phone, label);
    }
    let read = lab.gate.read_state(at(lab.clock));
    let folded = Folded::from_log(&read.snapshot, &FoldContext::of(&read)).unwrap();
    let (derived, state) = folded.grant.legacy_opening(&grant).unwrap();
    assert_eq!(state, GrantState::Standing);
    assert_eq!(derived.source_ids, opening.source_ids);

    let mut lab = lab.reopen();
    assert_name(&lab.gate, phone, "Lighthouse");
    for who in [&maya, &noah] {
        assert_eq!(source(&lab.gate, who, 10_000), grant);
    }
    lab.exchange(&mut peer);
    let acts = ordered(&lab);
    let (_other_dir, replayed) = replay(&pin(&mut lab), &acts, 20_000);
    for gate in [&peer, &replayed] {
        assert_name(gate, phone, "Lighthouse");
        for who in [&maya, &noah] {
            assert_eq!(source(gate, who, 25_000), grant);
        }
    }

    lab.take_back(grant);
    for who in [&maya, &noah, &liam] {
        assert_eq!(power(&lab.gate, who.person, 30_000), None);
    }
    let closed = |lab: &Lab| {
        assert_eq!(
            lab.gate.folded.grant.legacy_opening(&grant).unwrap().1,
            GrantState::Ended
        );
    };
    closed(&lab);
    held(rename(&mut lab, &maya, phone, "AfterTakeBack"));
    let mut lab = lab.reopen();
    closed(&lab);
    assert_eq!(power(&lab.gate, maya.person, 35_000), None);
    held(rename(&mut lab, &noah, phone, "StillClosed"));
    assert_name(&lab.gate, phone, "Lighthouse");
}

#[test]
fn only_standing_legacy_openings_survive_rooting() {
    for revoked in [false, true] {
        let mut lab = Lab::open(Rooting::Unrooted, vec![]);
        let invite = InviteArgs {
            kind: PersonKind::Human,
            label: "Holder".into(),
            lasts: 86_400_000,
            by_link: false,
            asks_account: false,
        };
        let invited: Invited = lab.read(OWNER, INVITE, &invite);
        done(lab.call(
            OWNER,
            ACCEPT,
            &InvitationArgs {
                invitation: invited.invitation,
            },
        ));
        let who = invited.person;
        lab.give(Holder::person(who), &[SET_NAME]);

        // Unrooted vaults before the migration stored a value row without a signed log.
        let key = opening_of(&SET_NAME).0;
        let row = core_setting::ValueRow {
            key: key.clone(),
            place: SettingPlace::Vault,
            value: core_setting::RowValue::Set(Value::Bool(true)),
            standing: core_decls::setting::SlotStanding::Settled,
        };
        let row_key = core_setting::value_row_key(&key, &SettingPlace::Vault);
        let batch = Batch::new().put(Draft::of(
            row_key,
            core_setting::KIND_VALUE,
            vault_place(),
            &row,
        ));
        let t = lab.next();
        let plan = core_gate::open::plan_of(
            core_gate::CallId::of(&[b"legacy-unrooted-set", &t.recording.0.to_le_bytes()]),
            core_gate::core_body::part_a::setting::SET,
            Holder::person(lab.owner),
            core_gate::Origin::Host,
            core_gate::ReceiptEnd::Applied,
            batch,
        );
        core_gate::commit::commit_at(&mut lab.gate, plan, t).unwrap();
        let read = lab.gate.read_state(t);
        lab.gate.folded = std::sync::Arc::new(
            Folded::from_rows(&read.snapshot, &FoldContext::of(&read)).unwrap(),
        );
        let grant = power(&lab.gate, who, 10_000).unwrap().grant_id();
        if revoked {
            lab.take_back(grant);
        }
        let mut lab = lab.reopen();
        assert_eq!(
            power(&lab.gate, who, 15_000).map(|s| s.grant_id()),
            (!revoked).then_some(grant)
        );
        let t = lab.next();
        lab.gate.root(Start::OwnersKey, t).unwrap();
        assert_eq!(
            lab.gate
                .folded
                .grant
                .legacy_opening_for_verb(&SET_NAME)
                .is_some(),
            !revoked
        );
    }
}

#[test]
fn translated_key_shares_grant_identity_expiry_and_revocation() {
    let (mut lab, _dir, _peer, phone) = paired();
    let (key, branch_power) = opening_of(&SET_NAME);
    let sk_power = setting_key_power(&key).unwrap();
    let clara = lab.let_in("Clara", &[]);
    let ordinary = lab.give(clara.holder(), &[SET_NAME]);
    let diego = lab.let_in("Diego", &[SET_NAME]);
    let grant = lab.give(clara.holder(), std::slice::from_ref(&sk_power));
    let mut lab = lab.reopen();
    let row = lab.rows().get(&translated_grant_row_key(grant)).unwrap();
    assert!(matches!(
        read_body::<GrantRow>(&row),
        Some(GrantRow::TranslatedGrant { grant: id, powers }) if id == grant && powers.contains_key(&branch_power)
    ));
    assert_eq!(
        power(&lab.gate, clara.person, 10_000),
        Some(ActPowerSource::Explicit {
            grant,
            giver: Giver::Person(lab.owner),
            reach: Reach::Vault,
            translated_from: Some(key),
            base_power_grant: Some(ordinary),
            proposal_only: false
        })
    );
    assert_eq!(power(&lab.gate, diego.person, 10_000), None);
    done(rename(&mut lab, &clara, phone, "Beacon"));
    assert_name(&lab.gate, phone, "Beacon");
    held(rename(&mut lab, &diego, phone, "DiegoDenied"));
    lab.take_back(grant);
    assert_eq!(power(&lab.gate, clara.person, 15_000), None);
    held(rename(&mut lab, &clara, phone, "ClaraAfterRevoke"));

    let mut give = grant_of(diego.holder(), std::slice::from_ref(&sk_power));
    give.kind = GrantKind::OrdinaryEnding {
        end: EndChoice::At(Moment(50_000)),
    };
    let expiring = granted(&done(lab.call(OWNER, GIVE, &give)).1);
    assert_eq!(source(&lab.gate, &diego, 49_999), expiring);
    assert_eq!(power(&lab.gate, diego.person, 50_000), None);
    let narrow = Narrow {
        grant: expiring,
        at: Reach::Vault,
        removes: [sk_power].into(),
        lower_maxima: Default::default(),
    };
    let act = lab.this_machine_signs(act_kinds::NARROW, payload(&narrow));
    assert_eq!(log::verdict(&lab.rows(), &act), Some(Verdict::Proved));
    assert_eq!(power(&lab.gate, diego.person, 49_000), None);
    let lab = lab.reopen();
    for who in [&clara, &diego] {
        assert_eq!(power(&lab.gate, who.person, 49_000), None);
    }
    assert_name(&lab.gate, phone, "Beacon");
}

#[test]
fn concurrent_revocation_preserves_prior_rename_and_independent_grant() {
    for take_back in [true, false] {
        let (mut lab, _dir, _peer, phone) = paired();
        let maya = lab.let_in("Maya", &[SET_NAME]);
        let noah = lab.let_in("Noah", &[SET_NAME]);
        let eli = lab.let_in("Eli", &[powers::GIVE, powers::READ]);
        let tessa = lab.let_in("Tessa", &[]);
        legacy_setting(&mut lab, true);
        let grant = source(&lab.gate, &maya, 10_000);
        let prefix = ordered(&lab);
        let heads = log::heads(&lab.rows());
        let receipt = done(rename(&mut lab, &maya, phone, "Granite")).1;
        let prior = log::act(&lab.rows(), &receipt.acts[0]).unwrap();
        assert_name(&lab.gate, phone, "Granite");
        let removal = if take_back {
            let receipt = done(lab.call(OWNER, TAKE_BACK, &TakeBack { grant })).1;
            log::act(&lab.rows(), &receipt.acts[0]).unwrap()
        } else {
            legacy_setting(&mut lab, false)
        };
        let independent = lab.sign(
            &eli,
            act_kinds::GIVE,
            payload(&grant_of(tessa.holder(), &[powers::READ])),
            Some(heads.clone()),
        );
        let independent_grant = GrantId::of(&[&independent.id().0.to_stored()]);
        let stale = lab.sign(
            &noah,
            KIND_NAME_SET,
            encode(&NameSet {
                machine: phone,
                name: DisplayName::try_from("StaleFork".to_string()).unwrap(),
            }),
            Some(heads),
        );

        // Removal depends on the rename. Place each concurrent act in every legal gap.
        let mut orders = vec![vec![&prior, &removal]];
        for act in std::iter::once(&independent).chain(take_back.then_some(&stale)) {
            let mut next = Vec::new();
            for order in orders {
                for at in 0..=order.len() {
                    let mut interleaved = order.clone();
                    interleaved.insert(at, act);
                    next.push(interleaved);
                }
            }
            orders = next;
        }
        assert_eq!(orders.len(), if take_back { 12 } else { 3 });
        let pin = pin(&mut lab);
        let mut grants = None;
        for tail in orders {
            let (_dir, gate) = replay(&pin, prefix.iter().chain(tail), 80_000);
            assert_name(&gate, phone, "Granite");
            if take_back {
                assert!(matches!(
                    log::verdict(&gate.store.snapshot(), &stale.id()),
                    Some(Verdict::CountsForNothing(_))
                ));
                assert_eq!(
                    gate.folded.grant.legacy_opening(&grant).unwrap().1,
                    GrantState::Ended
                );
            } else {
                assert!(
                    gate.folded
                        .grant
                        .legacy_opening_for_verb(&SET_NAME)
                        .is_none()
                );
            }
            assert!(
                gate.folded
                    .grant
                    .standing_of(&tessa.holder())
                    .iter()
                    .any(|g| g.id == independent_grant)
            );
            for who in [&maya, &noah] {
                assert_eq!(power(&gate, who.person, 90_000), None);
            }
            let refold = fold::refold(&gate.read_state(at(95_000)), 0).unwrap();
            assert_eq!(refold.next.grant, gate.folded.grant);
            assert_eq!(refold.next.machine.display_name(&phone), Some("Granite"));
            assert_eq!(
                grants.get_or_insert_with(|| gate.folded.grant.clone()),
                &gate.folded.grant
            );
        }
    }
}
