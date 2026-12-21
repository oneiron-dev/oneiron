//! Machine's verbs (DESIGN.md 3.4; step 3, 1.9; "What a bare node can do" item 4): show a pairing
//! link; redeem it (the machine's Grant is given in the same act); say whose a paired machine is
//! and what it is for (the owner's answer given later, a change of its role, the settling of two
//! answers); remove a machine (with the take-backs of its Grants in the same act); pick the home
//! machine; set a machine's residence level (in a rooted vault a signed Setting act, so that it
//! travels); set its display name; name a machine for an agent; read the machines.
//!
//! A machine joins only on the owner's yes, and pairing alone never makes it run work (DESIGN.md
//! part 5): `redeem` gives `machine.hold` and nothing else (MA-4, Machine's `PAIRING_GIVES`).

use super::{act, args, draft, effects, needs_root, output, read, this_machine, write, words};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_checkin::classes;
use core_decls::grant::powers as grant_powers;
use core_grant::Reach;
use core_machine::acts::{AgentNamed, HomePick, KIND_AGENT_NAMED, KIND_HOME_PICKED, KIND_PROFILE, ProfileAnswer, RemovalReason};
use core_machine::acts::{KIND_NAME_SET, NameSet};
use core_machine::{DeviceClass, DisplayName};
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer, PairingAnswer, TemporaryUse};
use core_gate_read::crypto_policy::Inventory;
use core_machine::{KeyRecordRef, KeyStated, MachineClass, MachineId, ResidenceLevel, powers};
use core_pack_api::{ActContext, Undo};
use core_people::PersonId;
use core_base::register::{Name, Refusal};
use core_decls::setting::Loss;
use core_setting::SettingPlace;
use core_rows::store::{Batch, View};
use core_vault::checkpoint::{PairingPin, QuorumPolicy};
use serde::{Deserialize, Serialize};

pub const SHOW_LINK: Name = Name::new("machine.show_link");
pub const REDEEM: Name = Name::new("machine.redeem");
pub const ANSWER: Name = Name::new("machine.answer");
pub const REMOVE: Name = Name::new("machine.remove");
pub const PICK_HOME: Name = Name::new("machine.pick_home");
pub const SET_RESIDENCE: Name = Name::new("machine.set_residence");
pub const SET_NAME: Name = Name::new("machine.set_name");
pub const NAME_AGENT: Name = Name::new("machine.name_agent");
pub const READ: Name = Name::new("machine.read");
/// The three verbs of a recipient's key record (the encryption switch's piece 6; `core_machine::key_records`).
pub const PUBLISH_KEY_RECORD: Name = Name::new("machine.publish_key_record");
pub const ACTIVATE_KEY_RECORD: Name = Name::new("machine.activate_key_record");
pub const RETIRE_KEY_RECORD: Name = Name::new("machine.retire_key_record");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShowLinkArgs {
    pub reach: Reach,
    pub answer: Option<LinkAnswer>,
    pub temporary: Option<TemporaryUse>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineArgs {
    pub machine: MachineId,
}

/// `machine.answer`: whose the machine is and what it is for (table 1.9, "say whose it is and what
/// it is for"; "change its role"; "settle").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerArgs {
    pub machine: MachineId,
    pub owner: PersonId,
    pub class: MachineClass,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResidenceArgs {
    pub machine: MachineId,
    pub level: ResidenceLevel,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameArgs {
    pub machine: MachineId,
    pub name: String,
}

/// One machine as `machine.read` gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(remote = "Self")]
pub struct MachineSeen {
    pub machine: MachineId,
    /// The class in force: only an answered machine has one (MA-3).
    pub class: Option<MachineClass>,
    pub home: bool,
    pub device: DeviceClass,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl Serialize for MachineSeen {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            return Self::serialize(self, s);
        }
        // Postcard is positional: retain the Option tag even for an unnamed machine,
        // or the decoder would read the start of the next machine as this one's name.
        (self.machine, self.class, self.home, self.device, &self.name).serialize(s)
    }
}

impl<'de> Deserialize<'de> for MachineSeen {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::deserialize(d)
    }
}

pub(crate) fn verbs() -> Vec<CoreVerb> {
    let machines = [effects::MACHINES];
    // A new machine is a computer that data and secrets go to (DESIGN.md part 5).
    let to_a_machine = [Loss::SecretLeaving];
    vec![
        CoreVerb {
            decl: write(SHOW_LINK, "machine.show_link_args", "machine.challenge_bound_pin", classes::MEMBER_ADD, Undo::Unstated, &machines, &to_a_machine, SHOW_LINK),
            run: show_link,
        },
        CoreVerb {
            decl: write(REDEEM, "machine.pairing_answer", "machine.machine_id", classes::MEMBER_ADD, Undo::ByVerb { verb: REMOVE }, &[effects::MACHINES, effects::GRANTS], &to_a_machine, REDEEM),
            run: redeem,
        },
        // Only an answered machine has a class (MA-3); "yours" lets data and secrets go to it.
        CoreVerb {
            decl: write(ANSWER, "machine.answer_args", "machine.nothing", classes::MEMBER_ADD, Undo::ByVerb { verb: ANSWER }, &machines, &to_a_machine, ANSWER),
            run: answer,
        },
        CoreVerb {
            decl: write(REMOVE, "machine.machine_args", "machine.nothing", classes::MEMBER_REMOVE, Undo::OneWay, &[effects::MACHINES, effects::GRANTS], &[], REMOVE),
            run: remove,
        },
        // Only a full copy can become the home machine (DESIGN.md part 5: data with no copy).
        CoreVerb {
            decl: write(PICK_HOME, "machine.machine_args", "machine.nothing", classes::REVERSIBLE_WORK, Undo::ByVerb { verb: PICK_HOME }, &machines, &[Loss::DataWithNoCopy], PICK_HOME),
            run: pick_home,
        },
        CoreVerb {
            decl: write(SET_RESIDENCE, "machine.residence_args", "machine.nothing", classes::REVERSIBLE_WORK, Undo::ByVerb { verb: SET_RESIDENCE }, &machines, &[Loss::DataWithNoCopy], SET_RESIDENCE),
            run: set_residence,
        },
        CoreVerb {
            decl: write(
                SET_NAME,
                "machine.name_args",
                "machine.nothing",
                classes::REVERSIBLE_WORK,
                Undo::ByVerb { verb: SET_NAME },
                &machines,
                &[Loss::DataWithNoCopy],
                SET_NAME,
            ),
            run: set_name,
        },
        // An agent acts on a machine only when that machine is named for it (GR-8).
        CoreVerb {
            decl: write(NAME_AGENT, "machine.agent_named", "machine.nothing", classes::REVERSIBLE_WORK, Undo::ByVerb { verb: NAME_AGENT }, &machines, &to_a_machine, powers::NAME_AGENT),
            run: name_agent,
        },
        CoreVerb { decl: read(READ, "machine.nothing", "machine.machines_seen", grant_powers::READ), run: read_machines },
        // A recipient's key is a signed record, one for each algorithm (the encryption switch's design, rule R3).
        // A published record is staged: no sender takes it, so publishing reaches no loss.
        CoreVerb {
            decl: write(PUBLISH_KEY_RECORD, "machine.key_record_published", "machine.key_record_id", classes::REVERSIBLE_WORK, Undo::ByVerb { verb: RETIRE_KEY_RECORD }, &machines, &[], PUBLISH_KEY_RECORD),
            run: publish_key_record,
        },
        // From its activation on, senders seal to this key: a key that secrets go to.
        CoreVerb {
            decl: write(ACTIVATE_KEY_RECORD, "machine.key_record_ref", "machine.nothing", classes::REVERSIBLE_WORK, Undo::OneWay, &machines, &to_a_machine, ACTIVATE_KEY_RECORD),
            run: activate_key_record,
        },
        CoreVerb {
            decl: write(RETIRE_KEY_RECORD, "machine.key_record_ref", "machine.nothing", classes::REVERSIBLE_WORK, Undo::OneWay, &machines, &[], RETIRE_KEY_RECORD),
            run: retire_key_record,
        },
    ]
}

/// The pin a joining machine receives: the vault, the exact checkpoint of the history this machine
/// holds when the link is shown (Vault's `of_history`: every act of its log, made again by any
/// machine that holds that history), and the quorum of the root that is in force. A machine that
/// takes the whole log from the first act checks the first act against the vault; a checkpoint it
/// is handed instead is taken only if it is this one.
// TRIAL[verbs-b-12]: no notion keeps the pairing pin's eligible roots as a value the Gate hands down; built from Vault's part: the one root key in force.
fn pin_of(view: &dyn View, facts: &CoreFacts<'_>) -> Result<PairingPin, Refusal> {
    let vault = facts.folded.vault.vault().ok_or_else(|| Refusal::new(words::NEEDS_ROOT, "a vault with no root has no id to pin"))?;
    let root = facts.folded.vault.root().ok_or_else(|| Refusal::new(words::NEEDS_ROOT, "the vault has no root key"))?;
    let quorum = match facts.folded.vault.rooted_by() {
        Some(core_vault::RootedBy::OurHost) => QuorumPolicy::our_host(root.key),
        _ => QuorumPolicy::owner_roots([root.key]),
    };
    let held = core_vault::checkpoint::of_history(vault, &core_vault::log::acts(view), quorum.clone());
    Ok(PairingPin { vault, checkpoint: Some(held.header.id()), quorum })
}

fn show_link(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    needs_root(&SHOW_LINK, facts)?;
    let a: ShowLinkArgs = args(&SHOW_LINK, input)?;
    let (link, batch) = core_machine::pairing::show_link(
        view,
        &facts.folded.machine,
        this_machine(facts),
        super::bytes_of_act(cx),
        pin_of(view, facts)?,
        a.reach,
        a.answer,
        a.temporary,
        cx.at,
        cx.place,
    )?;
    let offer: ChallengeBoundPin = link.offer();
    Ok(CoreAnswer { output: output(&offer), batch, acts: Vec::new() })
}

/// The redeem's commit: the link's row removed (MA-5), and the drafts `machine.paired`, Grant's
/// give to the machine, and the owner's answer when the link carried one, in that order.
// TRIAL[verbs-b-13]: the drafts depend on each other (the give names the machine `machine.paired` admits); the Gate must sign them in order with the acting Owner's key, chain each to the one before, and fold each before the next in one commit, else the give is folded for a holder the fold has not seen.
fn redeem(_cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    needs_root(&REDEEM, facts)?;
    let a: PairingAnswer = args(&REDEEM, input)?;
    let r = core_machine::pairing::redeem(view, this_machine(facts), &a)?;
    Ok(CoreAnswer { output: output(&r.machine), batch: r.batch, acts: r.acts.into_iter().map(act).collect() })
}

/// The owner's answer about a machine that is in, as Machine's signed profile at a revision above
/// every answer this machine has folded about it: a paired machine is answered (the owner's yes
/// given after the pairing), an answered one changes its role, two answers at one revision are
/// settled (the act's parents are this machine's heads, so it saw every answer folded here).
fn answer(_cx: &ActContext, _view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    needs_root(&ANSWER, facts)?;
    let a: AnswerArgs = args(&ANSWER, input)?;
    if !facts.folded.machine.is_in(&a.machine) {
        return Err(Refusal::new(words::MACHINE_NOT_IN, "the machine is not a machine of the vault"));
    }
    let revision = facts.folded.machine.answers(&a.machine).iter().map(|x| x.revision).max().unwrap_or(0) + 1;
    let profile = ProfileAnswer { machine: a.machine, owner: a.owner, class: a.class, revision };
    Ok(CoreAnswer { output: Vec::new(), batch: Batch::new(), acts: vec![draft(KIND_PROFILE, &profile)] })
}

/// A removal by the Owner: Machine's checked plan (the removal and the take-back of every Grant the machine holds), after
/// Machine's guard before a removal that can leave data with no other copy (`machine.last_full_copy`; the risky Setting
/// `machine.remove_last_full_copy` lets it through). The body asks the guard exactly as the fold of the log will ask it
/// of the signed removal: with NO proof of a full copy. The fold decides without this machine's records of a compare
/// (they are rows of one machine and no acts, and the fold is a function of the log), so a removal the body let through
/// on such a record would count for nothing on every machine. So the home leaves only with the risky Setting on, or
/// after its hand-over (`machine.pick_home` names another machine); any other machine leaves freely. The level in force
/// says what a machine is to hold, not what it holds.
// TRIAL[join-machine-full-copies]: only the home is guarded, and no compare lets it leave: until Replica gives its proof as a value of the log (the removal carries the id of the compare's record, or the compare is an act), this body reads no record, so that it is never looser than the fold.
// TRIAL[join-machine-home-now]: "the home, at first the machine that made the vault" is read here as Machine's guard reads it (`home`, else `first_machine`); Machine gives no one function for it.
fn remove(_cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    needs_root(&REMOVE, facts)?;
    let a: MachineArgs = args(&REMOVE, input)?;
    let f = facts.folded;
    if !f.machine.is_in(&a.machine) {
        return Err(Refusal::new(words::MACHINE_NOT_IN, "the machine is not a machine of the vault"));
    }
    // Machine's one guard, with what the fold hands it: none proved, at the heads this removal is signed on.
    let heads = core_vault::log::heads(view);
    let none_proved = core_machine::ProvedFullCopies::default();
    core_machine::removal_leaves_a_full_copy(&f.machine, &none_proved, &heads, core_machine::settings::allows_removing_last_full_copy(&f.setting), &a.machine)?;
    let drafts = core_machine::removal_plan(&f.machine, &f.grant, a.machine, RemovalReason::ByOwner)?;
    Ok(CoreAnswer { output: Vec::new(), batch: Batch::new(), acts: drafts.into_iter().map(act).collect() })
}

fn pick_home(_cx: &ActContext, _view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    needs_root(&PICK_HOME, facts)?;
    let a: MachineArgs = args(&PICK_HOME, input)?;
    if !facts.folded.machine.is_in(&a.machine) {
        return Err(Refusal::new(words::MACHINE_NOT_IN, "the machine is not a machine of the vault"));
    }
    Ok(CoreAnswer { output: Vec::new(), batch: Batch::new(), acts: vec![draft(KIND_HOME_PICKED, &HomePick { machine: a.machine })] })
}

/// The residence is a Setting at the machine's slot (`machine.residence`, a key that travels with
/// the vault), capped by the machine's Grant: a full copy needs a Grant on the whole vault
/// (Machine's check). In a rooted vault Setting changes a key that travels only by a signed act
/// (its notes; Machine's notes machine-13, machine-14), so the level is Setting's own act for the
/// machine's slot, seeing the slot's heads: every machine folds it, the paired machine learns
/// what it is to hold and a third machine what to send it. With no root the vault is one machine
/// and the level is Setting's row.
fn set_residence(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: ResidenceArgs = args(&SET_RESIDENCE, input)?;
    let f = facts.folded;
    if !f.rooted {
        core_machine::residence_within_grant(a.level, &f.grant, &a.machine, cx.at)?;
        core_machine::home_keeps_everything(&f.machine, &a.machine, a.level)?;
        let batch = core_setting::set(view, &facts.tables.keys, &core_machine::KEY_RESIDENCE, SettingPlace::Machine(a.machine.0), a.level.value())?;
        return Ok(CoreAnswer { output: Vec::new(), batch, acts: Vec::new() });
    }
    // Machine's one draft of a level: the machine is in, the level is within its Grant, and the picked home keeps
    // everything (RP-8). It is Setting's act on the machine's slot, seeing the slot's heads.
    // TRIAL[gate-jb-1]: the Owner sets ANOTHER machine's slot here; part A's `setting.set` refuses that (`core_body/setting.rs` `slot_fits`: `SettingPlace::Machine(id) => *id == facts.machine`), Setting's fold (`core_setting::slot::fold_act`) has no rule on whose slot, so Machine's verb is the one door to a machine's level.
    let d = core_machine::residence_draft(&f.machine, &f.setting, &f.grant, a.machine, a.level, cx.at)?;
    Ok(CoreAnswer { output: Vec::new(), batch: Batch::new(), acts: vec![act(d)] })
}

fn set_name(
    cx: &ActContext,
    _view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    needs_root(&SET_NAME, facts)?;
    let _ = super::person_of(cx)?;
    let NameArgs { machine, name } = args(&SET_NAME, input)?;
    if !facts.owner_access().is_open() {
        return Err(facts.deny_opening(Refusal::new(
            words::OWNERS_ONLY,
            "only an Owner may name a machine",
        )));
    }
    if !facts.folded.machine.is_in(&machine) {
        return Err(Refusal::new(
            words::MACHINE_NOT_IN,
            "the machine is not a machine of the vault",
        ));
    }
    let name = DisplayName::try_from(name)
        .map_err(|why| Refusal::new(words::INPUT_UNREADABLE, why))?;
    Ok(CoreAnswer {
        output: Vec::new(),
        batch: Batch::new(),
        acts: vec![draft(KIND_NAME_SET, &NameSet { machine, name })],
    })
}

fn name_agent(_cx: &ActContext, _view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    needs_root(&NAME_AGENT, facts)?;
    let a: AgentNamed = args(&NAME_AGENT, input)?;
    if !facts.folded.machine.is_in(&a.machine) {
        return Err(Refusal::new(words::MACHINE_NOT_IN, "the machine is not a machine of the vault"));
    }
    Ok(CoreAnswer { output: Vec::new(), batch: Batch::new(), acts: vec![draft(KIND_AGENT_NAMED, &a)] })
}

/// `machine.publish_key_record`: the draft of `machine.key_record_published` for the record the input states; the
/// record enters STAGED, and the answer is its id. Refused at the door when the record names another vault than
/// this one, an algorithm the catalogue does not hold, or key bytes of another length than that algorithm's key.
/// Who may state a recipient's key (the trust path of its kind) and its generation are the fold's to judge, in the
/// commit of the act, with the Owner's verdict the fold hands: the same answer on every machine. It can NOT make a
/// record active: a staged key is chosen by no sender.
fn publish_key_record(_cx: &ActContext, _view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    needs_root(&PUBLISH_KEY_RECORD, facts)?;
    let stated: KeyStated = args(&PUBLISH_KEY_RECORD, input)?;
    if facts.folded.vault.vault() != Some(stated.vault) {
        return Err(Refusal::new(core_machine::words::KEY_RECORD_OTHER_VAULT, "the key record names another vault than this one"));
    }
    let of_the_catalogue = core_secret::rule::catalogue_facts().into_iter().find(|algorithm| algorithm.id == stated.algorithm);
    if of_the_catalogue.is_none_or(|algorithm| algorithm.sizes.public_key as u64 != stated.material.length()) {
        return Err(Refusal::new(core_machine::words::KEY_RECORD_OTHER_ALGORITHM, "the key record states an algorithm the catalogue does not hold, or a key of another length than that algorithm's"));
    }
    Ok(CoreAnswer { output: output(&stated.id()), batch: Batch::new(), acts: vec![act(core_machine::key_record_draft(&stated))] })
}

/// `machine.activate_key_record`: the draft of `machine.key_record_activated`. The fold judges it: only a staged
/// record, by its recipient's trust path or an Owner, and a machine's later generation on the Owner's act alone.
fn activate_key_record(_cx: &ActContext, _view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    needs_root(&ACTIVATE_KEY_RECORD, facts)?;
    let named: KeyRecordRef = args(&ACTIVATE_KEY_RECORD, input)?;
    Ok(CoreAnswer { output: Vec::new(), batch: Batch::new(), acts: vec![act(core_machine::key_activation_draft(named.record))] })
}

/// `machine.retire_key_record`: the draft of `machine.key_record_retired`, refused while a live capsule names the
/// record. THE GUARD IS THE FOLD'S (`core-gate-read`, `fold.rs`): a capsule's naming of key records is a signed act,
/// and every machine judges the retirement by the namings and releases it saw. This door reads the same answer at
/// this machine's head, so the caller is told before anything is signed, and it reads the stored registrations
/// too: one that READS and names the record refuses with the same word. A row of the inventory that does not read
/// refuses NOTHING here: it names no record anybody can read, and one bad row from any copy must not stop every
/// retirement; it stays in the question's answer (`Inventory::unreadable`). It reads registrations, which hold no
/// key byte, and opens nothing. The Gate runs it over the WHOLE snapshot (`core-gate`, `call.rs`).
pub fn retire_key_record(_cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    needs_root(&RETIRE_KEY_RECORD, facts)?;
    let named: KeyRecordRef = args(&RETIRE_KEY_RECORD, input)?;
    let in_the_log = facts.folded.machine.live_capsules_now().records.contains(&named.record);
    if in_the_log || Inventory::read(view).live.iter().any(|registration| registration.key_records.contains(&named.record.0)) {
        return Err(Refusal::new(core_machine::words::KEY_RECORD_NAMED_BY_LIVE_CAPSULE, "a live capsule still names this key record: what it holds is wrapped again and proven first"));
    }
    Ok(CoreAnswer { output: Vec::new(), batch: Batch::new(), acts: vec![act(core_machine::key_retirement_draft(named.record))] })
}

fn read_machines(_cx: &ActContext, _view: &dyn View, _input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let part = &facts.folded.machine;
    // Card T13: the home in force (the pick; with none, the machine that made the vault while it is in).
    let home = part.effective_home();
    let seen: Vec<MachineSeen> = part
        .everyone_in()
        .into_iter()
        .map(|m| MachineSeen {
            machine: m,
            class: part.class_in_force(&m),
            home: home == Some(m),
            device: part.device_class(&m).unwrap_or_default(),
            name: part.display_name(&m).map(str::to_owned),
        })
        .collect();
    Ok(CoreAnswer { output: output(&seen), batch: Batch::new(), acts: Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use core_decls::grant::Holder;
    use core_machine::{MachineRecord, MachineStanding, Residence};

    /// Machine's dial and Replica's are one table read by both halves (Machine's notes, second
    /// pass): only the Gate sees both, so the Gate compares them row by row (number, name, what a
    /// level holds, whether it may become the home; each level's own name, as the two enums differ).
    #[test]
    fn machines_residence_levels_and_replicas_agree_row_by_row() {
        let (m, r) = (core_machine::RESIDENCE_LEVELS, core_replica::RESIDENCE_LEVELS);
        assert_eq!(m.len(), r.len(), "the same number of levels");
        for (a, b) in m.iter().zip(r) {
            assert_eq!((a.number, a.name, a.holds, a.may_become_home), (b.number, b.name, b.holds, b.may_become_home), "level {}", a.number);
            assert_eq!(format!("{:?}", a.level), format!("{:?}", b.level), "level {}", a.number);
        }
    }

    fn machine_in(bed: &mut Bed, ks: &mut core_secret::Keystore) -> MachineId {
        let h = ks.generate();
        let key = ks.public(&h).unwrap();
        let m = MachineId::of_key(&key);
        bed.folded.machine.admit(MachineRecord { id: m, key, class: MachineClass::Yours, residence: Residence(2), standing: MachineStanding::In });
        m
    }

    /// The machine's pairing Grant on the whole vault: given by hand to the part, as the fold would have.
    fn pairing_grant(bed: &mut Bed, m: MachineId, act: &str) {
        let payload = core_grant::fold::payload(&core_machine::pairing::pairing_give(m, Reach::Vault, None));
        let (next, _) = core_grant::rows::apply_on_one_machine(
            &bed.store.snapshot(),
            &bed.folded.grant,
            Some(person("ann")),
            &core_grant::act_kinds::GIVE,
            &payload,
            id(act),
            core_rows::scope::Moment(5),
            &bed.folded.people,
            &core_grant::default_role_table(),
            &core_scope::ParentChain::alone(super::super::vault_place()),
            &super::super::vault_place(),
        )
        .expect("the pairing Grant");
        bed.folded.grant = next;
    }

    #[test]
    fn removing_a_machine_drafts_its_removal_and_the_take_backs_of_its_grants() {
        let mut bed = Bed::with_owner("ann");
        bed.folded.rooted = true;
        let mut ks = core_secret::Keystore::in_memory();
        let m = machine_in(&mut bed, &mut ks);
        pairing_grant(&mut bed, m, "give");
        assert_eq!(bed.folded.grant.standing_of(&Holder::machine(m.0)).len(), 1);

        let a = bed.run(&verb("machine.remove"), person("ann"), "rm", &MachineArgs { machine: m }).expect("the removal");
        let kinds: Vec<Name> = a.acts.iter().map(|d| d.kind.clone()).collect();
        assert_eq!(kinds, vec![core_machine::acts::KIND_REMOVED, core_grant::act_kinds::TAKE_BACK]);
    }

    /// A guard before a loss that cannot be undone (Machine's last full copy), asked as the fold of the log asks it:
    /// the home does not leave, whatever level another machine is set to hold, and ALSO not when a machine that stays
    /// has compared full with it and this machine kept the record (the fold reads no such record, so the body must not
    /// let through what every machine's fold would make count for nothing). A machine that is not the home leaves
    /// freely, and the home of before leaves after its hand-over.
    #[test]
    fn the_home_leaves_only_when_a_machine_that_stays_has_compared_full_with_it() {
        use core_replica::copies::{compare_with_home, countersign_compare, keep_compare, point_at_home};
        fn full_copy(bed: &mut Bed, ks: &mut core_secret::Keystore, act: &str) -> (MachineId, core_secret::KeyHandle) {
            let handle = ks.generate();
            let key = ks.public(&handle).unwrap();
            let m = MachineId::of_key(&key);
            let everything = Residence(ResidenceLevel::FullCopy.value().as_int().expect("a level is a number") as u8);
            bed.folded.machine.admit(MachineRecord { id: m, key, class: MachineClass::Yours, residence: everything, standing: MachineStanding::In });
            pairing_grant(bed, m, act);
            (m, handle)
        }
        let mut bed = Bed::with_owner("ann");
        bed.folded.rooted = true;
        let mut ks = core_secret::Keystore::in_memory();
        let (home, home_key) = full_copy(&mut bed, &mut ks, "the home's Grant");
        let (copy, copy_key) = full_copy(&mut bed, &mut ks, "the copy's Grant");
        bed.folded.machine.set_home(home);
        let remove = |bed: &Bed, m: MachineId| bed.run(&verb("machine.remove"), person("ann"), "rm", &MachineArgs { machine: m });
        assert_eq!(word(remove(&bed, home)), core_machine::words::LAST_FULL_COPY, "set to hold everything is no proof of the rows");
        remove(&bed, copy).expect("a machine that is not the home leaves: the home keeps everything");

        let whole = bed.store.snapshot();
        let point = point_at_home(&whole, &[], home, core_rows::scope::Moment(bed.at));
        let by_copy = compare_with_home(&whole, &[], &point, copy, &ks, &copy_key).expect("the copy lacks no row of the point");
        let by_both = countersign_compare(&point, &by_copy, &bed.folded.machine, &ks, &home_key).expect("the home signs too");
        bed.apply(keep_compare(&by_both));
        assert_eq!(word(remove(&bed, home)), core_machine::words::LAST_FULL_COPY, "a record this machine keeps is no value of the log");
        bed.folded.machine.set_home(copy);
        let a = remove(&bed, home).expect("the home was handed over: the machine that was the home leaves");
        assert_eq!(a.acts.first().map(|d| d.kind.clone()), Some(core_machine::acts::KIND_REMOVED));
    }

    #[test]
    fn a_machine_not_in_is_neither_removed_nor_picked_as_home() {
        let mut bed = Bed::with_owner("ann");
        bed.folded.rooted = true;
        let stranger = MachineId(id("stranger"));
        assert_eq!(word(bed.run(&verb("machine.remove"), person("ann"), "rm", &MachineArgs { machine: stranger })), words::MACHINE_NOT_IN);
        assert_eq!(word(bed.run(&verb("machine.pick_home"), person("ann"), "pick", &MachineArgs { machine: stranger })), words::MACHINE_NOT_IN);
    }

    #[test]
    fn with_no_root_no_machine_pairs() {
        let bed = Bed::with_owner("ann");
        let r = bed.run(&verb("machine.show_link"), person("ann"), "link", &ShowLinkArgs { reach: Reach::Vault, answer: None, temporary: None });
        assert_eq!(word(r), words::NEEDS_ROOT);
    }

    #[test]
    fn a_full_copy_needs_a_grant_on_the_whole_vault() {
        let mut bed = Bed::with_owner("ann");
        let mut ks = core_secret::Keystore::in_memory();
        let m = machine_in(&mut bed, &mut ks);
        let r = bed.run(&verb("machine.set_residence"), person("ann"), "res", &ResidenceArgs { machine: m, level: ResidenceLevel::FullCopy });
        assert!(r.is_err(), "a machine with no Grant holds nothing");
    }

    /// RP-8 (the second reader's finding on this verb): the picked home keeps everything. The verb
    /// goes through Machine's guard with a root (Machine's own draft) and without one.
    #[test]
    fn the_level_of_the_picked_home_is_not_lowered_by_the_verb() {
        let mut bed = Bed::with_owner("ann");
        let mut ks = core_secret::Keystore::in_memory();
        let m = machine_in(&mut bed, &mut ks);
        pairing_grant(&mut bed, m, "give");
        bed.folded.machine.set_home(m);
        let lower = ResidenceArgs { machine: m, level: ResidenceLevel::Thin };
        assert_eq!(word(bed.run(&verb("machine.set_residence"), person("ann"), "lower", &lower)), core_machine::words::HOME_KEEPS_EVERYTHING);
        bed.folded.rooted = true;
        assert_eq!(word(bed.run(&verb("machine.set_residence"), person("ann"), "lower", &lower)), core_machine::words::HOME_KEEPS_EVERYTHING);
        let other = machine_in(&mut bed, &mut ks);
        pairing_grant(&mut bed, other, "give other");
        let a = bed.run(&verb("machine.set_residence"), person("ann"), "other", &ResidenceArgs { machine: other, level: ResidenceLevel::Thin }).expect("another machine's level moves");
        assert_eq!(a.acts.iter().map(|d| d.kind.clone()).collect::<Vec<_>>(), vec![core_setting::ACT_SET]);
    }

    #[test]
    fn read_lists_the_machines_in() {
        let mut bed = Bed::with_owner("ann");
        let mut ks = core_secret::Keystore::in_memory();
        let m = machine_in(&mut bed, &mut ks);
        let a = bed.run(&verb("machine.read"), person("ann"), "read", &()).unwrap();
        let seen: Vec<MachineSeen> = postcard::from_bytes(&a.output).unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].machine, m);
    }
}

#[cfg(test)]
#[path = "machine_retire_tests.rs"]
mod machine_retire_tests;

/// The forms of this notion's verbs, once each (the FormWalker seam, `crate::forms`).
pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<()>(Name::new("machine.nothing"));
    w.form::<ShowLinkArgs>(Name::new("machine.show_link_args"));
    w.form::<ChallengeBoundPin>(Name::new("machine.challenge_bound_pin"));
    w.form::<PairingAnswer>(Name::new("machine.pairing_answer"));
    w.form::<MachineId>(Name::new("machine.machine_id"));
    w.form::<AnswerArgs>(Name::new("machine.answer_args"));
    w.form::<MachineArgs>(Name::new("machine.machine_args"));
    w.form::<ResidenceArgs>(Name::new("machine.residence_args"));
    w.form::<NameArgs>(Name::new("machine.name_args"));
    w.form::<AgentNamed>(Name::new("machine.agent_named"));
    w.form::<Vec<MachineSeen>>(Name::new("machine.machines_seen"));
    w.form::<KeyStated>(Name::new("machine.key_record_published"));
    w.form::<core_machine::KeyRecordId>(Name::new("machine.key_record_id"));
    w.form::<KeyRecordRef>(Name::new("machine.key_record_ref"));
}
