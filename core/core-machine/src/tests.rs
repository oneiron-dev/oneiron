//! Tests of Machine: one per invariant that can be shown inside this crate (MA-1 to MA-5, GR-8 as
//! far as Machine carries it), and the pairing, the home pick, the residence level, a temporary
//! machine and a restored copy.

use crate::acts::*;
use crate::pairing::*;
use crate::rows::*;
use crate::settings::*;
use crate::*;
use core_base::fingerprint::{Id, check_purposes_distinct};
use core_grant::fold::{FirstGrants, Give, act_kinds as grant_kinds};
use core_decls::grant::Holder;
use core_grant::{GrantPart, Reach, default_role_table, judge, lapse_due};
use core_people::{ActDraft, PeoplePart, PersonId, PersonKind, Power, Rooting};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_scope::ParentChain;
use core_secret::{KeyHandle, Keystore, PublicKey};
use core_decls::setting::Value;
use core_setting::{KeyTable, ReadAt, SettingPlace, value_in_force};
use core_rows::store::{Batch, Change, Stamp};
use core_store::{Store, WriteHandle};
use core_vault::checkpoint::{PairingPin, QuorumPolicy};
use core_vault::{ActId, Ancestry, SignedAct, VaultId};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn place() -> Place {
    Place::whole_world(Id::of(core_base::fingerprint::Purpose::new("test.machine"), &[b"vault"]))
}
pub(crate) fn work_world() -> Place {
    Place::whole_world(Id::of(core_base::fingerprint::Purpose::new("test.machine"), &[b"work"]))
}
pub(crate) fn stamp() -> Stamp {
    let x = Id::of(core_base::fingerprint::Purpose::new("test.machine"), &[b"x"]);
    Stamp { who: x, when: Moment(1), basis: x, machine: x }
}
pub(crate) fn apply(w: &mut WriteHandle, b: Batch) -> Result<(), Refusal> {
    w.apply(Change::from_batch(b, &stamp())).map(|_| ())
}
pub(crate) fn word<T: std::fmt::Debug>(r: Result<T, Refusal>) -> Name {
    r.unwrap_err().word
}

/// The values the Gate hands down, beside the parts.
#[derive(Clone, Copy)]
pub(crate) struct Extra {
    pub(crate) power: Power,
    pub(crate) joined: bool,
}
pub(crate) const PLAIN: Extra = Extra { power: Power::Lacks, joined: false };

/// One vault under test: keys, the log so far, and the three parts.
pub(crate) struct World {
    pub(crate) ks: Keystore,
    pub(crate) vault: VaultId,
    pub(crate) seqs: BTreeMap<PublicKey, u64>,
    pub(crate) acts: Vec<SignedAct>,
    pub(crate) head: Option<ActId>,
    pub(crate) rooting: Rooting,
    pub(crate) people: PeoplePart,
    pub(crate) grants: GrantPart,
    pub(crate) part: MachinePart,
    pub(crate) owner: PersonId,
    pub(crate) owner_key: KeyHandle,
    pub(crate) home: MachineId,
    pub(crate) home_key: KeyHandle,
    pub(crate) store: Store,
    pub(crate) wh: WriteHandle,
}

impl World {
    /// Start A: the owner's key roots the vault; the first person is Owner; the first machine is
    /// the owner's own, with a Grant on the whole vault.
    pub(crate) fn start_a() -> World {
        let mut ks = Keystore::in_memory();
        let owner_key = ks.generate();
        let owner_pub = ks.public(&owner_key).unwrap();
        World::with(ks, owner_key, Rooting::SelfHosted { root: owner_pub }, MachineClass::Yours)
    }

    pub(crate) fn with(mut ks: Keystore, owner_key: KeyHandle, rooting: Rooting, class: MachineClass) -> World {
        let owner_pub = ks.public(&owner_key).unwrap();
        let owner = PersonId::of(&[b"owner"]);
        let mut people = PeoplePart::default();
        people.admit(owner, PersonKind::Human);
        people.bind_key(owner, owner_pub);
        let home_key = ks.generate();
        let home = MachineId::of_key(&ks.public(&home_key).unwrap());
        let (store, wh) = Store::open_in_memory();
        let mut w = World {
            ks,
            vault: VaultId::of(&[b"vault"]),
            seqs: BTreeMap::new(),
            acts: Vec::new(),
            head: None,
            rooting,
            people,
            grants: GrantPart::default(),
            part: MachinePart::default(),
            owner,
            owner_key,
            home,
            home_key,
            store,
            wh,
        };
        let first = ActDraft::of(grant_kinds::FIRST_GRANTS, &FirstGrants { first_person: owner, defaults: vec![], build_table: [0; 32] });
        let a = w.sign_next(&w.owner_key.clone(), first);
        w.fold_grant(&a).unwrap();
        let root = match rooting {
            Rooting::Hosted { .. } => return w,
            _ => w.owner_key.clone(),
        };
        let fm = first_machine_draft(&w.ks, &w.home_key, w.vault, owner, class).unwrap();
        let a = w.sign_next(&root, fm);
        w.fold(&a, PLAIN).unwrap();
        let give = ActDraft::of(grant_kinds::GIVE, &pairing_give(w.home, Reach::Vault, None));
        let a = w.sign_next(&w.owner_key.clone(), give);
        w.fold_grant(&a).unwrap();
        w
    }

    pub(crate) fn public(&self, h: &KeyHandle) -> PublicKey {
        self.ks.public(h).unwrap()
    }
    pub(crate) fn sign(&mut self, h: &KeyHandle, draft: ActDraft, parents: Vec<ActId>, at: u64) -> SignedAct {
        let signer = self.public(h);
        let seq = self.seqs.entry(signer).or_insert(0);
        *seq += 1;
        SignedAct::sign(draft.body(Some(self.vault), signer, *seq, parents, Moment(at)), &self.ks, h).unwrap()
    }
    /// Signs on the last act folded.
    pub(crate) fn sign_next(&mut self, h: &KeyHandle, draft: ActDraft) -> SignedAct {
        let parents = self.head.into_iter().collect();
        self.sign(h, draft, parents, 10)
    }
    pub(crate) fn ancestry_with(&self, act: &SignedAct) -> Ancestry {
        Ancestry::of(self.acts.iter().chain(std::iter::once(act)))
    }
    pub(crate) fn fold(&mut self, act: &SignedAct, extra: Extra) -> Result<(), Refusal> {
        let ancestry = self.ancestry_with(act);
        let h = Handed { power: extra.power, signer_joined: extra.joined, signer_acts_as_owner: self.acts_as_owner(act), ..Handed::new(self.rooting, &self.people, &self.grants, &ancestry) };
        fold_act(&mut self.part, act, &h)?;
        self.seen(act);
        Ok(())
    }
    /// The Gate's verdict for the act's signer (`Handed::signer_acts_as_owner`), as this world
    /// stands in for it: every key bound to a person here is owner-grade, and on a log folded in
    /// line the Grants folded so far are the Grants at the act's parents. A test of acts made
    /// apart from a Grant hands the verdict itself.
    pub(crate) fn acts_as_owner(&self, act: &SignedAct) -> bool {
        self.people.person_of_key(&act.body.signer).is_some_and(|p| core_grant::is_owner(p, &self.grants, &self.people))
    }
    /// Folds an end with Replica's proof handed in that `full` keeps a full copy at the act's parents.
    pub(crate) fn fold_with_full_copy(&mut self, act: &SignedAct, full: MachineId) -> Result<(), Refusal> {
        let ancestry = self.ancestry_with(act);
        let copies = ProvedFullCopies { at: act.body.parents.iter().copied().collect(), machines: [full].into() };
        let h = Handed { full_copies: Some(&copies), ..Handed::new(self.rooting, &self.people, &self.grants, &ancestry) };
        fold_act(&mut self.part, act, &h)?;
        self.seen(act);
        Ok(())
    }
    pub(crate) fn fold_grant(&mut self, act: &SignedAct) -> Result<(), Refusal> {
        let ancestry = self.ancestry_with(act);
        let history = ancestry.ancestors(&act.id());
        core_grant::fold_act(&mut self.grants, act, &self.people, &default_role_table(), &ParentChain::default(), &history)?;
        self.seen(act);
        Ok(())
    }
    pub(crate) fn seen(&mut self, act: &SignedAct) {
        self.acts.push(act.clone());
        self.head = Some(act.id());
    }
    pub(crate) fn pin(&self) -> PairingPin {
        PairingPin { vault: self.vault, checkpoint: None, quorum: QuorumPolicy::owner_roots([self.public(&self.owner_key)]) }
    }
    pub(crate) fn show(&mut self, n: u8, reach: Reach, answer: Option<LinkAnswer>, temporary: Option<TemporaryUse>) -> PairingLink {
        let (link, batch) = show_link(&self.store.snapshot(), &self.part, self.home, [n; 32], self.pin(), reach, answer, temporary, Moment(5), place()).unwrap();
        apply(&mut self.wh, batch).unwrap();
        link
    }
    /// Shows a link, has a new machine answer it, redeems it on the home machine, and folds the
    /// pairing commit signed by the Owner's key. Gives the new machine's id, key and the acts.
    pub(crate) fn pair(&mut self, n: u8, reach: Reach, answer: Option<LinkAnswer>, temporary: Option<TemporaryUse>) -> (MachineId, KeyHandle, Vec<SignedAct>) {
        let link = self.show(n, reach, answer, temporary);
        let key = self.ks.generate();
        let reply = answer_pin(&self.ks, &key, &link.offer()).unwrap();
        let redeemed = redeem(&self.store.snapshot(), self.home, &reply).unwrap();
        apply(&mut self.wh, redeemed.batch).unwrap();
        let mut signed = Vec::new();
        for draft in redeemed.acts {
            let kind = draft.kind.clone();
            let a = self.sign_next(&self.owner_key.clone(), draft);
            if kind == grant_kinds::GIVE { self.fold_grant(&a).unwrap() } else { self.fold(&a, PLAIN).unwrap() }
            signed.push(a);
        }
        (redeemed.machine, key, signed)
    }
    pub(crate) fn profile(machine: MachineId, owner: PersonId, class: MachineClass, revision: u64) -> ActDraft {
        ActDraft::of(KIND_PROFILE, &ProfileAnswer { machine, owner, class, revision })
    }
    pub(crate) fn member(&mut self, name: &[u8], kind: PersonKind) -> (PersonId, KeyHandle) {
        let p = PersonId::of(&[name]);
        let k = self.ks.generate();
        self.people.admit(p, kind);
        self.people.bind_key(p, self.public(&k));
        (p, k)
    }
    /// A second key of the Owner (a second owner device).
    pub(crate) fn second_owner_key(&mut self) -> KeyHandle {
        let k = self.ks.generate();
        self.people.bind_key(self.owner, self.public(&k));
        k
    }
}

#[test]
fn machine_life_has_no_faults() {
    assert!(MACHINE_LIFE.faults(INVARIANTS).is_empty(), "{:?}", MACHINE_LIFE.faults(INVARIANTS));
    for row in MACHINE_LIFE.rows {
        assert!(!row.keeps.is_empty() || row.by == MachineMove::LetDrop, "{row:?} names no invariant");
    }
    assert!(MACHINE_LIFE.is_end(MachineState::Removed), "removed, for good");
}

/// Old-fix property MA1, MA16 (brief 12): admission leaves a request without proof unknown and checks each proof with the live machine key; a machine's own key admits no machine and mints no binding.
#[test]
fn ma_1_a_machine_joins_only_on_the_owners_yes() {
    let mut w = World::start_a();
    assert_eq!(w.part.state(&w.home), MachineState::Answered);
    let link = w.show(1, Reach::Vault, None, None);
    let key = w.ks.generate();
    let reply = answer_pin(&w.ks, &key, &link.offer()).unwrap();
    let redeemed = redeem(&w.store.snapshot(), w.home, &reply).unwrap();
    let paired = redeemed.acts[0].clone();
    // A member who is no Owner, and the joining machine itself, cannot say yes.
    let (_, member_key) = w.member(b"member", PersonKind::Human);
    let by_member = w.sign_next(&member_key, paired.clone());
    assert_eq!(word(w.fold(&by_member, PLAIN)), words::NOT_AN_OWNER);
    let by_itself = w.sign_next(&key, paired.clone());
    assert_eq!(word(w.fold(&by_itself, PLAIN)), words::NOT_AN_OWNER);
    assert_eq!(w.part.state(&redeemed.machine), MachineState::New);
    // The Owner's key: paired, not yet answered, with no class.
    let by_owner = w.sign_next(&w.owner_key.clone(), paired);
    w.fold(&by_owner, PLAIN).unwrap();
    assert_eq!(w.part.state(&redeemed.machine), MachineState::Paired);
    assert_eq!(w.part.class_in_force(&redeemed.machine), None);
    assert!(w.part.is_in(&redeemed.machine));
    // A member cannot answer for it either.
    let answer = w.sign_next(&member_key, World::profile(redeemed.machine, w.owner, MachineClass::Yours, 1));
    assert_eq!(word(w.fold(&answer, PLAIN)), words::SIGNER_NOT_ALLOWED);
}

#[test]
fn ma_2_removal_is_final_whichever_branch_wins() {
    let mut w = World::start_a();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, Some(LinkAnswer { owner: w.owner, class: MachineClass::Work }), None);
    assert_eq!(w.part.class_in_force(&laptop), Some(MachineClass::Work));
    let base = w.head.unwrap();
    let removal = w.sign(&w.owner_key.clone(), ActDraft::of(KIND_REMOVED, &Removal { machine: laptop, reason: RemovalReason::ByOwner }), vec![base], 20);
    let second = w.second_owner_key();
    let change = w.sign(&second, World::profile(laptop, w.owner, MachineClass::Yours, 2), vec![base], 20);
    let (people, grants, part, acts) = (w.people.clone(), w.grants.clone(), w.part.clone(), w.acts.clone());
    let all = Ancestry::of(acts.iter().chain([&removal, &change]));
    let h = Handed::new(w.rooting, &people, &grants, &all);
    // Branch one: the removal first; the concurrent change counts for nothing.
    let mut one = part.clone();
    fold_act(&mut one, &removal, &h).unwrap();
    assert_eq!(word(fold_act(&mut one, &change, &h)), words::REMOVED);
    // Branch two: the change first, then the removal.
    let mut two = part.clone();
    fold_act(&mut two, &change, &h).unwrap();
    fold_act(&mut two, &removal, &h).unwrap();
    for p in [&one, &two] {
        assert_eq!(p.state(&laptop), MachineState::Removed);
        assert!(!p.is_in(&laptop));
        assert_eq!(p.class_in_force(&laptop), None);
    }
    // For good: the same key never pairs again, and a second removal changes nothing.
    w.part = one;
    w.acts.extend([removal.clone()]);
    w.head = Some(removal.id());
    let again = w.sign_next(&w.owner_key.clone(), ActDraft::of(KIND_REMOVED, &Removal { machine: laptop, reason: RemovalReason::ByOwner }));
    let before = w.part.clone();
    w.fold(&again, PLAIN).unwrap();
    assert_eq!(w.part, before);
    let link = w.show(9, Reach::Vault, None, None);
    let reply = answer_pin(&w.ks, &laptop_key, &link.offer()).unwrap();
    let redeemed = redeem(&w.store.snapshot(), w.home, &reply).unwrap();
    let paired = w.sign_next(&w.owner_key.clone(), redeemed.acts[0].clone());
    assert_eq!(word(w.fold(&paired, PLAIN)), words::REMOVED);
}

// A removed machine's unseen act must not count for it.
#[test]
fn a_proved_removal_end_reaches_a_concurrent_act_of_the_removed_machine() {
    let mut w = World::start_a();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, Some(LinkAnswer { owner: w.owner, class: MachineClass::Work }), None);
    let base = w.head.unwrap();
    let seen = w.sign(&laptop_key, World::profile(laptop, w.owner, MachineClass::Yours, 2), vec![base], 20);
    let removal = w.sign(&w.owner_key.clone(), ActDraft::of(KIND_REMOVED, &Removal { machine: laptop, reason: RemovalReason::ByOwner }), vec![seen.id()], 20);
    let concurrent = w.sign(&laptop_key, World::profile(laptop, w.owner, MachineClass::Yours, 2), vec![base], 20);
    let ancestry = Ancestry::of(w.acts.iter().chain([&seen, &removal, &concurrent]));
    let mut part = w.part.clone();
    part.hold_end(laptop, removal.id());
    assert!(!part.stood_for(&laptop, &concurrent.id(), &concurrent.body.parents, &ancestry));
    assert!(part.stood_for(&laptop, &seen.id(), &seen.body.parents, &ancestry));
}

// A spent pairing link must not admit a second machine in the log.
#[test]
fn a_pairing_link_admits_no_second_machine_in_the_log() {
    let mut w = World::start_a();
    let link = w.show(1, Reach::Vault, None, None);
    let key = w.ks.generate();
    let reply = answer_pin(&w.ks, &key, &link.offer()).unwrap();
    let redeemed = redeem(&w.store.snapshot(), w.home, &reply).unwrap();
    apply(&mut w.wh, redeemed.batch).unwrap();
    let first = w.sign_next(&w.owner_key.clone(), redeemed.acts[0].clone());
    w.fold(&first, PLAIN).unwrap();
    let other = w.ks.generate();
    let other_reply = answer_pin(&w.ks, &other, &link.offer()).unwrap();
    let other_machine = MachineId::of_key(&other_reply.key);
    let replay = Paired {
        key: other_reply.key,
        link: link.id,
        challenge: link.challenge,
        pin_print: link.offer().print(),
        possession: other_reply.possession,
        admitted_on: w.home,
        temporary: None,
        device: DeviceClass::Computer,
    };
    let second = w.sign_next(&w.owner_key.clone(), ActDraft::of(KIND_PAIRED, &replay));
    assert_eq!(word(w.fold(&second, PLAIN)), words::LINK_USED);
    assert_eq!(w.part.state(&other_machine), MachineState::New);
}

// A pairing link must not be redeemed by a machine that did not show it.
#[test]
fn a_pairing_link_is_admitted_only_on_the_machine_that_showed_it() {
    let mut w = World::start_a();
    let link = w.show(1, Reach::Vault, None, None);
    let key = w.ks.generate();
    let reply = answer_pin(&w.ks, &key, &link.offer()).unwrap();
    let elsewhere = MachineId::of(&[b"elsewhere"]);
    assert_eq!(word(redeem(&w.store.snapshot(), elsewhere, &reply)), words::LINK_NOT_HERE);
    assert!(redeem(&w.store.snapshot(), w.home, &reply).is_ok());
}

/// Old-fix property MA2 (brief 12): the joiner gains no root and no power from the pin.
#[test]
fn ma_4_pairing_alone_never_makes_a_machine_run_work() {
    let mut w = World::start_a();
    let link = w.show(1, Reach::Vault, None, None);
    let key = w.ks.generate();
    let reply = answer_pin(&w.ks, &key, &link.offer()).unwrap();
    let redeemed = redeem(&w.store.snapshot(), w.home, &reply).unwrap();
    // The pairing commit holds the machine's identity and one give, nothing else.
    let kinds: Vec<Name> = redeemed.acts.iter().map(|d| d.kind.clone()).collect();
    assert_eq!(kinds, vec![KIND_PAIRED, grant_kinds::GIVE]);
    let give: Give = postcard::from_bytes(&redeemed.acts[1].payload).unwrap();
    assert_eq!(give.holder, Holder::machine(redeemed.machine.0));
    assert!(give.role.is_none() && give.line_maxima.is_empty() && give.widens.is_none());
    assert_eq!(give.powers, PAIRING_GIVES.iter().cloned().collect::<BTreeSet<_>>());
    for not in [NotGivenByPairing::RunWork, NotGivenByPairing::HomeMachine, NotGivenByPairing::NamedForAgent, NotGivenByPairing::SpendOnALine] {
        assert!(PAIRING_DOES_NOT_GIVE.contains(&not));
    }
    // Folded, the Grant gives the machine the power to hold, and no other power.
    let (laptop, _, _) = w.pair(2, Reach::Vault, None, None);
    let me = Holder::machine(laptop.0);
    let yes = |power: &Name, w: &World| {
        judge(&me, power, &Reach::Vault, &w.grants, &default_role_table(), &w.people, &ParentChain::default(), Moment(100)).is_yes()
    };
    assert!(yes(&powers::HOLD, &w));
    assert!(!yes(&Name::new("memory.write"), &w));
    assert!(!yes(&Name::new("line.billing"), &w));
    assert_eq!(w.part.home(), None, "pairing picks no home machine");
    assert!(w.part.named.keys().all(|(_, m)| *m != laptop), "pairing names the machine for no agent");
    assert_eq!(w.part.class_in_force(&laptop), None, "pairing gives no class");
}

// Pairing alone must not let a fresh machine judge yes for work.
#[test]
fn pairing_alone_gives_a_machine_only_the_power_to_hold() {
    let mut w = World::start_a();
    let (laptop, _, signed) = w.pair(1, Reach::Vault, None, None);
    let give: Give = postcard::from_bytes(&signed[1].body.payload).unwrap();
    assert_eq!(give.powers, [powers::HOLD].into_iter().collect::<BTreeSet<_>>());
    let me = Holder::machine(laptop.0);
    let yes = |power: &Name| judge(&me, power, &Reach::Vault, &w.grants, &default_role_table(), &w.people, &ParentChain::default(), Moment(100)).is_yes();
    assert!(yes(&powers::HOLD), "pairing gives the power to hold");
    assert!(!yes(&Name::new("memory.write")), "pairing alone gives no work power");
}

/// Old-fix property MA6 (brief 12): a machine gains no authority from a role until the Owner answers whose machine it is.
#[test]
fn a_carried_answer_is_held_until_an_owner_confirms_it_and_a_machine_cannot_answer_over_an_owner() {
    let mut w = World::start_a();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    // The machine carries an answer that it is the owner's: held, with no class.
    let carried = w.sign_next(&laptop_key, World::profile(laptop, w.owner, MachineClass::Yours, 1));
    w.fold(&carried, PLAIN).unwrap();
    assert_eq!(w.part.state(&laptop), MachineState::Held);
    assert_eq!(w.part.class_in_force(&laptop), None);
    // A member cannot confirm; an Owner can.
    let (_, member_key) = w.member(b"member", PersonKind::Human);
    let confirm = ActDraft::of(KIND_ANSWER_CONFIRMED, &AnswerRef { machine: laptop, answer: carried.id() });
    let by_member = w.sign_next(&member_key, confirm.clone());
    assert_eq!(word(w.fold(&by_member, PLAIN)), words::NOT_AN_OWNER);
    let by_owner = w.sign_next(&w.owner_key.clone(), confirm);
    w.fold(&by_owner, PLAIN).unwrap();
    assert_eq!(w.part.class_in_force(&laptop), Some(MachineClass::Yours));
    // Once answered, the machine cannot say of itself what it is.
    let over = w.sign_next(&laptop_key, World::profile(laptop, w.owner, MachineClass::Work, 2));
    assert_eq!(word(w.fold(&over, PLAIN)), words::CARRIED_OVER_ANSWER);
    // A second machine's carried answer is let drop: paired, with no class.
    let (tablet, tablet_key, _) = w.pair(2, Reach::Vault, None, None);
    let carried = w.sign_next(&tablet_key, World::profile(tablet, w.owner, MachineClass::Yours, 1));
    w.fold(&carried, PLAIN).unwrap();
    let drop = w.sign_next(&w.owner_key.clone(), ActDraft::of(KIND_ANSWER_DROPPED, &AnswerRef { machine: tablet, answer: carried.id() }));
    w.fold(&drop, PLAIN).unwrap();
    assert_eq!(w.part.state(&tablet), MachineState::Paired);
}

/// Old-fix property MA12 (brief 12): a hosted root starts its own machine and vouches for no Owner's machine.
#[test]
fn the_first_machine_is_signed_by_the_root_and_our_hosts_key_answers_only_for_a_hosted_machine() {
    let mut ks = Keystore::in_memory();
    let owner_key = ks.generate();
    let host = ks.generate();
    let host_pub = ks.public(&host).unwrap();
    let mut w = World::with(ks, owner_key, Rooting::Hosted { host: host_pub }, MachineClass::Hosted);
    let yours = first_machine_draft(&w.ks, &w.home_key, w.vault, w.owner, MachineClass::Yours).unwrap();
    let a = w.sign_next(&host, yours);
    assert_eq!(word(w.fold(&a, PLAIN)), words::CUSTODIAL_CLASS);
    let hosted = first_machine_draft(&w.ks, &w.home_key, w.vault, w.owner, MachineClass::Hosted).unwrap();
    let not_root = w.sign_next(&w.owner_key.clone(), hosted.clone());
    assert_eq!(word(w.fold(&not_root, PLAIN)), words::NOT_THE_ROOT);
    let a = w.sign_next(&host, hosted.clone());
    w.fold(&a, PLAIN).unwrap();
    assert_eq!(w.part.class_in_force(&w.home), Some(MachineClass::Hosted));
    let again = w.sign_next(&host, hosted);
    assert_eq!(word(w.fold(&again, PLAIN)), words::FIRST_MACHINE_TWICE);
    // While the vault never held an owner key, our host signs the owner's yes to a pairing.
    let give = ActDraft::of(grant_kinds::GIVE, &pairing_give(w.home, Reach::Vault, None));
    let g = w.sign_next(&w.owner_key.clone(), give);
    w.fold_grant(&g).unwrap();
    let link = w.show(3, Reach::Vault, None, None);
    let key = w.ks.generate();
    let reply = answer_pin(&w.ks, &key, &link.offer()).unwrap();
    let redeemed = redeem(&w.store.snapshot(), w.home, &reply).unwrap();
    let paired = w.sign_next(&host, redeemed.acts[0].clone());
    w.fold(&paired, PLAIN).unwrap();
    assert_eq!(w.part.state(&redeemed.machine), MachineState::Paired);
    // Our host's answer for it is carried: held.
    let answer = w.sign_next(&host, World::profile(redeemed.machine, w.owner, MachineClass::Yours, 1));
    w.fold(&answer, PLAIN).unwrap();
    assert_eq!(w.part.state(&redeemed.machine), MachineState::Held);
}

#[test]
fn a_vault_with_no_root_folds_no_machine_act_and_pairs_no_machine() {
    let mut w = World::start_a();
    w.rooting = Rooting::None;
    let a = w.sign_next(&w.owner_key.clone(), ActDraft::of(KIND_HOME_PICKED, &HomePick { machine: w.home }));
    assert_eq!(word(w.fold(&a, PLAIN)), words::NO_ROOT);
    let empty = MachinePart::default();
    let r = show_link(&w.store.snapshot(), &empty, w.home, [1; 32], w.pin(), Reach::Vault, None, None, Moment(1), place());
    assert_eq!(word(r), words::NO_ROOT);
}

#[test]
fn a_removed_machines_grants_are_taken_back_in_the_same_commit() {
    let mut w = World::start_a();
    let (laptop, _, _) = w.pair(1, Reach::Vault, None, None);
    let me = Holder::machine(laptop.0);
    assert_eq!(w.grants.standing_of(&me).len(), 1);
    assert!(holder_stands(&w.part, &me));
    for draft in removal_drafts(&w.grants, laptop, RemovalReason::ByOwner) {
        let kind = draft.kind.clone();
        let a = w.sign_next(&w.owner_key.clone(), draft);
        if kind == grant_kinds::TAKE_BACK { w.fold_grant(&a).unwrap() } else { w.fold(&a, PLAIN).unwrap() }
    }
    assert!(w.grants.standing_of(&me).is_empty());
    assert!(!holder_stands(&w.part, &me));
    assert_eq!(w.part.standing_acts(&laptop).1, w.acts.iter().find(|a| a.body.kind == KIND_REMOVED).map(|a| a.id()));
}

#[test]
fn a_temporary_machines_grant_ends_at_its_jobs_cutoff() {
    let mut w = World::start_a();
    let job = TemporaryUse {
        job: Some(Id::of(core_base::fingerprint::Purpose::new("test.machine"), &[b"job"])),
        cutoff: Moment(1_000),
    };
    let (rented, _, _) = w.pair(1, Reach::Vault, Some(LinkAnswer { owner: w.owner, class: MachineClass::Rented }), Some(job));
    assert_eq!(w.part.temporary_use(&rented), Some(job));
    let me = Holder::machine(rented.0);
    let grant = w.grants.standing_of(&me)[0].clone();
    assert_eq!(grant.kind, core_grant::GrantKind::ComputePermit { ends: Moment(1_000) });
    let holds = |now: u64, w: &World| {
        judge(&me, &powers::HOLD, &Reach::Vault, &w.grants, &default_role_table(), &w.people, &ParentChain::default(), Moment(now))
    };
    assert!(holds(999, &w).is_yes());
    assert!(!holds(1_000, &w).is_yes());
    assert!(!lapse_due(&w.grants, &grant.id, Moment(999)));
    assert!(lapse_due(&w.grants, &grant.id, Moment(1_000)));
    assert_eq!(residence_ceiling(&w.grants, &rented, Moment(1_000)), None);
}

#[test]
fn a_temporary_link_with_no_job_ends_at_its_cutoff_and_refuses_past_end_and_job_end() {
    let mut w = World::start_a();
    // Showing a link whose cutoff is already past (at <= Moment(100)) is refused and writes nothing.
    let past = TemporaryUse { job: None, cutoff: Moment(100) };
    let err = show_link(
        &w.store.snapshot(),
        &w.part,
        w.home,
        [99u8; 32],
        w.pin(),
        Reach::Vault,
        None,
        Some(past),
        Moment(100),
        place(),
    )
    .unwrap_err();
    assert_eq!(err.word, core_grant::words::END_NOT_ALLOWED);

    // Showing a link with no job and a future cutoff succeeds; redeeming after the cutoff refuses without deleting the link.
    let temp = TemporaryUse { job: None, cutoff: Moment(1_000) };
    let link = w.show(
        1,
        Reach::Vault,
        Some(LinkAnswer { owner: w.owner, class: MachineClass::Rented }),
        Some(temp),
    );
    let key = w.ks.generate();
    let ans = answer_pin(&w.ks, &key, &link.offer()).unwrap();
    let late = crate::pairing::redeem_at(&w.store.snapshot(), w.home, &ans, Moment(1_000))
        .unwrap_err();
    assert_eq!(late.word, core_grant::words::END_NOT_ALLOWED);

    // Redeeming before the cutoff succeeds and grants a ComputePermit ending at cutoff.
    let redeemed =
        crate::pairing::redeem_at(&w.store.snapshot(), w.home, &ans, Moment(200)).unwrap();
    let (rented, _, _) = w.pair(
        2,
        Reach::Vault,
        Some(LinkAnswer { owner: w.owner, class: MachineClass::Rented }),
        Some(temp),
    );
    assert_eq!(w.part.temporary_use(&rented), Some(temp));
    let me = Holder::machine(rented.0);
    let grant = w.grants.standing_of(&me)[0].clone();
    assert_eq!(grant.kind, core_grant::GrantKind::ComputePermit { ends: Moment(1_000) });
    assert!(judge(
        &me,
        &powers::HOLD,
        &Reach::Vault,
        &w.grants,
        &default_role_table(),
        &w.people,
        &ParentChain::default(),
        Moment(999),
    ).is_yes());
    assert!(!judge(
        &me,
        &powers::HOLD,
        &Reach::Vault,
        &w.grants,
        &default_role_table(),
        &w.people,
        &ParentChain::default(),
        Moment(1_000),
    ).is_yes());
    assert!(lapse_due(&w.grants, &grant.id, Moment(1_000)));
    // A no-job temporary machine refuses machine.job_ended / job_end_drafts.
    let fake_job = Id::of(core_base::fingerprint::Purpose::new("test.machine"), &[b"fake"]);
    let fake_try = Id::of(core_base::fingerprint::Purpose::new("test.machine"), &[b"try"]);
    assert_eq!(
        word(crate::job_end_drafts(&w.part, &w.grants, rented, fake_job, fake_try, RemovalReason::GaveUp)),
        words::NOT_TEMPORARY
    );
    // And Paired::from_bytes still decodes a legacy payload whose TemporaryUse carried a non-optional job Id.
    #[derive(serde::Serialize)]
    struct LegacyTemp {
        job: Id,
        cutoff: Moment,
    }
    #[derive(serde::Serialize)]
    struct LegacyPairedBytes {
        key: core_secret::PublicKey,
        link: PairingLinkId,
        challenge: [u8; 32],
        pin_print: Id,
        possession: core_secret::Signature,
        admitted_on: MachineId,
        temporary: Option<LegacyTemp>,
        device: DeviceClass,
    }
    let legacy = LegacyPairedBytes {
        key: ans.key,
        link: link.id,
        challenge: link.challenge,
        pin_print: link.offer().print(),
        possession: ans.possession.clone(),
        admitted_on: w.home,
        temporary: Some(LegacyTemp { job: fake_job, cutoff: Moment(1_000) }),
        device: DeviceClass::Computer,
    };
    let encoded = postcard::to_allocvec(&legacy).unwrap();
    let decoded = Paired::from_bytes(&encoded).expect("legacy Paired decodes");
    assert_eq!(
        decoded.temporary,
        Some(TemporaryUse { job: Some(fake_job), cutoff: Moment(1_000) }),
    );
    assert_eq!(redeemed.machine, MachineId::of_key(&ans.key));
}

#[test]
fn a_full_copy_needs_a_grant_on_the_whole_vault() {
    let mut w = World::start_a();
    let (work, _, _) = w.pair(1, Reach::At(work_world()), Some(LinkAnswer { owner: w.owner, class: MachineClass::Work }), None);
    let now = Moment(100);
    assert_eq!(word(residence_within_grant(ResidenceLevel::FullCopy, &w.grants, &work, now)), words::GRANT_NOT_WHOLE_VAULT);
    residence_within_grant(ResidenceLevel::Shallow, &w.grants, &work, now).unwrap();
    residence_within_grant(ResidenceLevel::Predicted, &w.grants, &work, now).unwrap();
    assert_eq!(residence_in_force(&Value::Int(6), &w.grants, &work, now), Some(ResidenceLevel::Predicted));
    assert_eq!(residence_in_force(&Value::Text("x".into()), &w.grants, &work, now), Some(ResidenceLevel::Thin));
    residence_within_grant(ResidenceLevel::FullCopy, &w.grants, &w.home, now).unwrap();
    let nobody = MachineId::of(&[b"nobody"]);
    assert_eq!(word(residence_within_grant(ResidenceLevel::Thin, &w.grants, &nobody, now)), words::HOLDS_NOTHING);
    // A machine whose Grant reaches less than the vault can never be picked as the home machine.
    let pick = w.sign_next(&w.owner_key.clone(), ActDraft::of(KIND_HOME_PICKED, &HomePick { machine: work }));
    assert_eq!(word(w.fold(&pick, PLAIN)), words::GRANT_NOT_WHOLE_VAULT);
    assert_eq!(word(ResidenceLevel::of(Residence(7))), words::RESIDENCE_UNKNOWN);
}

#[test]
fn the_two_keys_are_settings_at_a_machine() {
    let mut w = World::start_a();
    let (laptop, _, _) = w.pair(1, Reach::Vault, None, None);
    let keys = key_table();
    apply(&mut w.wh, core_setting::first_commit(&keys)).unwrap();
    let set = core_setting::set(&w.store.snapshot(), &keys, &KEY_RESIDENCE, SettingPlace::Machine(laptop.0), ResidenceLevel::FullCopy.value()).unwrap();
    apply(&mut w.wh, set).unwrap();
    let at = |m: MachineId| ReadAt { machine: Some(m.0), ..ReadAt::vault() };
    let read = |m: MachineId, key: &Name, w: &World| value_in_force(&w.store.snapshot(), &keys, key, &at(m)).unwrap().value;
    assert_eq!(read(laptop, &KEY_RESIDENCE, &w), Value::Int(6));
    assert_eq!(read(w.home, &KEY_RESIDENCE, &w), Value::Int(2), "shallow is the default");
    assert_eq!(residence_in_force(&read(laptop, &KEY_RESIDENCE, &w), &w.grants, &laptop, Moment(1)), Some(ResidenceLevel::FullCopy));
    // The keys sit at a machine and nowhere else.
    let at_vault = core_setting::set(&w.store.snapshot(), &keys, &KEY_RESIDENCE, SettingPlace::Vault, Value::Int(3));
    assert!(at_vault.is_err());
    // Strict ordered ceilings apply to ordinary ordered keys too: the machine's ordinary Value row (6)
    // stays clamped to the stricter default (2), while an explicit Pin widens to 6 and clearing restores 2.
    let ordered = KeyTable::build(
        [core_decls::setting::KeyDecl::new(KEY_RESIDENCE, Value::Int(2), Value::Int(1), core_decls::setting::CompareRule::SmallerIsStricter)
            .at(&[core_decls::setting::PlaceKind::Machine])]
        .into_iter()
        .map(|k| (Name::new("machine"), k)),
    )
    .unwrap();
    let met = value_in_force(&w.store.snapshot(), &ordered, &KEY_RESIDENCE, &at(laptop)).unwrap();
    assert_eq!(
        met.value,
        Value::Int(2),
        "ordinary ordered Value row stays clamped to the stricter default"
    );
    let pin = core_setting::pin_as(
        &w.store.snapshot(),
        &ordered,
        &KEY_RESIDENCE,
        SettingPlace::Machine(laptop.0),
        Value::Int(6),
        core_decls::setting::ChangeSigner::Owner,
        None,
    )
    .unwrap();
    apply(&mut w.wh, pin).unwrap();
    let pinned =
        value_in_force(&w.store.snapshot(), &ordered, &KEY_RESIDENCE, &at(laptop)).unwrap();
    assert_eq!(
        (pinned.value, pinned.source),
        (
            Value::Int(6),
            core_setting::Source::Pin(SettingPlace::Machine(laptop.0))
        )
    );
    let unpin = core_setting::clear_pin_as(
        &w.store.snapshot(),
        &ordered,
        &KEY_RESIDENCE,
        SettingPlace::Machine(laptop.0),
        core_decls::setting::ChangeSigner::Owner,
        None,
    )
    .unwrap();
    apply(&mut w.wh, unpin).unwrap();
    let restored =
        value_in_force(&w.store.snapshot(), &ordered, &KEY_RESIDENCE, &at(laptop)).unwrap();
    assert_eq!(restored.value, Value::Int(2));
    // The home pick's value is written from Machine's part.
    let (at_home, picked) = (SettingPlace::Machine(w.home.0), w.part.home() == Some(w.home));
    let (snapshot, pick) = (w.store.snapshot(), Value::Bool(picked));
    let home_pick = core_setting::set(&snapshot, &keys, &KEY_HOME_PICK, at_home, pick).unwrap();
    apply(&mut w.wh, home_pick).unwrap();
    assert_eq!(read(w.home, &KEY_HOME_PICK, &w), Value::Bool(false), "no pick yet");
}

/// Old-fix property MA8 (brief 12): a removed, held or conflicted machine is not picked.
#[test]
fn the_home_pick_needs_a_class_and_the_later_of_two_picks_stands() {
    let mut w = World::start_a();
    let (laptop, _, _) = w.pair(1, Reach::Vault, None, None);
    let pick = |m: MachineId| ActDraft::of(KIND_HOME_PICKED, &HomePick { machine: m });
    let a = w.sign_next(&w.owner_key.clone(), pick(laptop));
    assert_eq!(word(w.fold(&a, PLAIN)), words::NO_CLASS);
    let a = w.sign_next(&w.owner_key.clone(), pick(w.home));
    w.fold(&a, PLAIN).unwrap();
    assert_eq!(w.part.home(), Some(w.home));
    let c = home_candidate(&w.part, &w.grants, Moment(1)).unwrap();
    assert!(c.trusted && c.grant_reaches_vault && c.picked_by == Some(a.id()));
    // Answer the laptop, then two picks made apart: the later in the fold's order stands.
    let answer = w.sign_next(&w.owner_key.clone(), World::profile(laptop, w.owner, MachineClass::Yours, 1));
    w.fold(&answer, PLAIN).unwrap();
    let base = w.head.unwrap();
    let second = w.second_owner_key();
    let to_laptop = w.sign(&w.owner_key.clone(), pick(laptop), vec![base], 30);
    let to_home = w.sign(&second, pick(w.home), vec![base], 30);
    w.fold(&to_home, PLAIN).unwrap();
    w.fold(&to_laptop, PLAIN).unwrap();
    assert_eq!(w.part.home(), Some(laptop));
    // A removed pick is no home machine.
    let rm = w.sign_next(&w.owner_key.clone(), ActDraft::of(KIND_REMOVED, &Removal { machine: laptop, reason: RemovalReason::ByOwner }));
    w.fold_with_full_copy(&rm, w.home).unwrap();
    assert_eq!(w.part.home(), None);
    assert!(!home_candidate(&w.part, &w.grants, Moment(1)).unwrap().trusted);
}

#[test]
fn gr_8_an_agents_grant_counts_on_a_machine_only_where_that_machine_is_named_for_it() {
    let mut w = World::start_a();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours }), None);
    let (agent, _) = w.member(b"agent", PersonKind::Agent);
    let (human, human_key) = w.member(b"human", PersonKind::Human);
    // The vault's Setting machine.agent_reach_default is named_only: the naming decides.
    let named_only = AgentReachDefault::NamedOnly;
    let reach = |w: &World, who: &PersonId, m: MachineId| {
        agent_reach(&w.part, &w.people, &w.rooting, named_only, who, Some(m))
    };
    assert_eq!(reach(&w, &agent, laptop), AgentReach::Proposes);
    assert_eq!(reach(&w, &human, laptop), AgentReach::Acts, "a human's Grant needs no naming");
    assert_eq!(
        agent_reach(&w.part, &w.people, &Rooting::None, named_only, &agent, None),
        AgentReach::Acts,
        "with no root, named by definition"
    );
    let name = |agent: PersonId, machine: MachineId, moved_from: Option<MachineId>| {
        ActDraft::of(KIND_AGENT_NAMED, &AgentNamed { agent, machine, moved_from })
    };
    // Someone with no power, and the machine itself, cannot name it.
    let a = w.sign_next(&human_key, name(agent, laptop, None));
    assert_eq!(word(w.fold(&a, PLAIN)), words::LACKS_POWER);
    let a = w.sign_next(&laptop_key, name(agent, laptop, None));
    assert_eq!(word(w.fold(&a, PLAIN)), words::LACKS_POWER);
    // A holder of the power names it.
    let a = w.sign_next(&human_key, name(agent, laptop, None));
    w.fold(&a, Extra { power: Power::Holds, joined: false }).unwrap();
    assert_eq!(reach(&w, &agent, laptop), AgentReach::Acts);
    assert_eq!(reach(&w, &agent, w.home), AgentReach::Proposes);
    // Only an agent is named.
    let a = w.sign_next(&w.owner_key.clone(), name(human, laptop, None));
    assert_eq!(word(w.fold(&a, PLAIN)), words::NOT_AN_AGENT);
    // The move act: the naming goes with it.
    let a = w.sign_next(&w.owner_key.clone(), name(agent, w.home, Some(laptop)));
    w.fold(&a, PLAIN).unwrap();
    assert_eq!(reach(&w, &agent, laptop), AgentReach::Proposes);
    assert_eq!(reach(&w, &agent, w.home), AgentReach::Acts);
    assert!(w.part.is_named(&agent, &w.home) && !w.part.is_named(&agent, &laptop));
    // A naming counts only while the machine is in.
    let a = w.sign_next(&w.owner_key.clone(), name(agent, laptop, None));
    w.fold(&a, PLAIN).unwrap();
    let rm = w.sign_next(&w.owner_key.clone(), ActDraft::of(KIND_REMOVED, &Removal { machine: laptop, reason: RemovalReason::ByOwner }));
    w.fold(&rm, PLAIN).unwrap();
    assert_eq!(reach(&w, &agent, laptop), AgentReach::Proposes);
}

/// Setting's part after the Owner's signed set of `machine.agent_reach_default` to `word` at the vault.
fn agent_reach_default_set_to(w: &mut World, word: &str) -> core_setting::SettingPart {
    use core_rows::act::FoldRule;
    use core_setting::{
        ActProofs, Actor, Doubt, SettingActPayload, SettingFold, SettingHanded, SlotWrite,
    };
    let mut setting = core_setting::SettingPart::default();
    let val = Value::Text(word.into());
    let write = SlotWrite::set(KEY_AGENT_REACH_DEFAULT, SettingPlace::Vault, &val, Vec::new());
    let payload = SettingActPayload { writes: vec![write] }.encode();
    let draft = ActDraft { kind: core_setting::ACT_SET, payload };
    let act = w.sign_next(&w.owner_key.clone(), draft);
    let keys = key_table();
    let by_owner = ActProofs {
        decider: Some(Actor::Person(w.owner.0)),
        power_live: true,
        doubt: Doubt::None,
        kin: Default::default(),
    };
    let handed = SettingHanded {
        keys: &keys,
        proofs: &by_owner,
        signer_is_owner: true,
        owner_grants: &[],
        ancestors: &Default::default(),
        rows: &Default::default(),
        rootings_batch: false,
    };
    SettingFold.fold_act(&mut setting, &act.parts().unwrap(), &handed).unwrap();
    setting
}

/// The owner's ask of 29 Dec 2026 (fluid work across machines, a backup that takes over): by default an agent of a
/// rooted vault acts on every machine that is in, with no naming; a removed machine, a machine the vault does not hold
/// and an act on no machine stay "propose".
#[test]
fn gr_8_by_default_an_agent_acts_on_every_machine_that_is_in_the_vault() {
    let mut w = World::start_a();
    let yours = LinkAnswer { owner: w.owner, class: MachineClass::Yours };
    let (laptop, _, _) = w.pair(1, Reach::Vault, Some(yours), None);
    let (agent, _) = w.member(b"agent", PersonKind::Agent);
    let default = agent_reach_default(&core_setting::SettingPart::default());
    assert_eq!(
        default,
        AgentReachDefault::AnyAdmittedMachine,
        "no act on the slot reads the default"
    );
    let reach = |w: &World, m: Option<MachineId>| {
        agent_reach(&w.part, &w.people, &w.rooting, default, &agent, m)
    };
    assert!(!w.part.is_named(&agent, &laptop) && !w.part.is_named(&agent, &w.home));
    assert_eq!(reach(&w, Some(w.home)), AgentReach::Acts, "the first machine, not named");
    assert_eq!(reach(&w, Some(laptop)), AgentReach::Acts, "a paired machine, not named");
    assert_eq!(reach(&w, None), AgentReach::Proposes, "an act on no machine");
    let p = core_base::fingerprint::Purpose::new("test.machine");
    let stranger = MachineId(Id::of(p, &[b"not in the vault"]));
    assert_eq!(reach(&w, Some(stranger)), AgentReach::Proposes, "a machine not in the vault");
    let rm_draft = ActDraft::of(
        KIND_REMOVED,
        &Removal { machine: laptop, reason: RemovalReason::ByOwner },
    );
    let rm = w.sign_next(&w.owner_key.clone(), rm_draft);
    w.fold(&rm, PLAIN).unwrap();
    assert_eq!(reach(&w, Some(laptop)), AgentReach::Proposes, "a removed machine");
    assert_eq!(reach(&w, Some(w.home)), AgentReach::Acts);
    // The Owner's set of the default word reads the same.
    let setting = agent_reach_default_set_to(&mut w, "any_admitted_machine");
    assert_eq!(agent_reach_default(&setting), AgentReachDefault::AnyAdmittedMachine);
}

/// The onboarding trap (single-machine default): under `named_only`, an agent of a rooted vault whose only machine
/// that is in is the one asked about acts there with no naming; once a second machine is in, an agent not named
/// proposes on both, until a naming.
#[test]
fn gr_8_under_named_only_the_one_machine_of_a_vault_counts_as_named_until_a_second_is_paired() {
    let mut w = World::start_a();
    let (agent, _) = w.member(b"agent", PersonKind::Agent);
    let setting = agent_reach_default_set_to(&mut w, "named_only");
    let named_only = agent_reach_default(&setting);
    assert_eq!(named_only, AgentReachDefault::NamedOnly);
    let reach = |w: &World, m: MachineId| {
        agent_reach(&w.part, &w.people, &w.rooting, named_only, &agent, Some(m))
    };
    assert!(w.part.is_only_machine_in(&w.home));
    assert_eq!(reach(&w, w.home), AgentReach::Acts, "the vault's one machine counts as named");
    let yours = LinkAnswer { owner: w.owner, class: MachineClass::Yours };
    let (laptop, _, _) = w.pair(1, Reach::Vault, Some(yours), None);
    assert!(!w.part.is_only_machine_in(&w.home) && !w.part.is_only_machine_in(&laptop));
    assert_eq!(
        (reach(&w, w.home), reach(&w, laptop)),
        (AgentReach::Proposes, AgentReach::Proposes),
        "two machines in: the naming decides"
    );
    let named = AgentNamed { agent, machine: laptop, moved_from: None };
    let a = w.sign_next(&w.owner_key.clone(), ActDraft::of(KIND_AGENT_NAMED, &named));
    w.fold(&a, PLAIN).unwrap();
    assert_eq!((reach(&w, w.home), reach(&w, laptop)), (AgentReach::Proposes, AgentReach::Acts));
    // The same vault under the default: the agent acts on both.
    let any = AgentReachDefault::AnyAdmittedMachine;
    let home_reach = agent_reach(&w.part, &w.people, &w.rooting, any, &agent, Some(w.home));
    assert_eq!(home_reach, AgentReach::Acts);
}

/// `machine.agent_reach_default` is a risky vault key with two words: any other word is refused, and what does not
/// read reads as the narrower `named_only`.
#[test]
fn the_agent_reach_default_is_a_risky_vault_key_that_refuses_any_other_word() {
    use core_decls::setting::{CompareRule, PlaceKind, SetBy};
    let decl = setting_keys()
        .into_iter()
        .find(|k| k.name == KEY_AGENT_REACH_DEFAULT)
        .expect("declared");
    assert_eq!(
        (decl.places.as_slice(), decl.set_by, decl.rule),
        (&[PlaceKind::Vault][..], SetBy::Risky, CompareRule::NotComparable)
    );
    assert_eq!(
        (decl.default, decl.strictest),
        (Value::Text("any_admitted_machine".into()), Value::Text("named_only".into()))
    );
    for word in [AgentReachDefault::AnyAdmittedMachine, AgentReachDefault::NamedOnly] {
        assert_eq!(AgentReachDefault::from_setting(word.setting()), Some(word));
    }
    assert_eq!(AgentReachDefault::from_setting("everywhere"), None);
    let mut w = World::start_a();
    let keys = key_table();
    apply(&mut w.wh, core_setting::first_commit(&keys)).unwrap();
    let set = |w: &World, value: Value| {
        core_setting::set(
            &w.store.snapshot(),
            &keys,
            &KEY_AGENT_REACH_DEFAULT,
            SettingPlace::Vault,
            value,
        )
    };
    let bad = [
        Value::Text("everywhere".into()),
        Value::Text("Named_Only".into()),
        Value::Text(String::new()),
    ];
    for refused in bad {
        assert_eq!(word(set(&w, refused)), words::AGENT_REACH_DEFAULT_UNKNOWN);
    }
    assert_eq!(
        word(set(&w, Value::Bool(true))),
        core_setting::words::WRONG_TYPE,
        "a value of another type"
    );
    set(&w, Value::Text("named_only".into())).expect("one of the two words");
    // A machine's own slot takes no value of the key.
    let at_machine = core_setting::set(
        &w.store.snapshot(),
        &keys,
        &KEY_AGENT_REACH_DEFAULT,
        SettingPlace::Machine(w.home.0),
        Value::Text("named_only".into()),
    );
    assert!(at_machine.is_err());
}

#[test]
fn a_restored_copy_joins_through_a_joined_machine_and_never_through_a_copy_of_its_own_image() {
    let mut w = World::start_a();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours }), None);
    let copy_one = w.ks.generate();
    let copy_two = w.ks.generate();
    let join = |w: &World, key: &KeyHandle| {
        let (public, image_of) = (w.public(key), Some(w.home));
        let message = restored_copy_message(Some(w.vault), &public, &image_of);
        let possession = w.ks.sign(key, PURPOSE_PAIRING_POSSESSION, &message).unwrap();
        ActDraft::of(KIND_RESTORED_COPY_JOINED, &RestoredCopyJoined { key: public, possession, image_of })
    };
    let joined = Extra { power: Power::Lacks, joined: true };
    // A copy that has not joined vouches for no other (RP-15).
    let d = join(&w, &copy_one);
    let a = w.sign_next(&laptop_key, d);
    assert_eq!(word(w.fold(&a, PLAIN)), words::SIGNER_NOT_JOINED);
    // Through a machine that is joined.
    let d = join(&w, &copy_one);
    let a = w.sign_next(&laptop_key, d);
    w.fold(&a, joined).unwrap();
    let one = MachineId::of_key(&w.public(&copy_one));
    assert_eq!(w.part.state(&one), MachineState::Paired);
    // Two copies of one image cannot join each other, even after one has joined.
    let d = join(&w, &copy_two);
    let a = w.sign_next(&copy_one, d);
    assert_eq!(word(w.fold(&a, joined)), words::SAME_IMAGE);
    // On the owner's word.
    let d = join(&w, &copy_two);
    let a = w.sign_next(&w.owner_key.clone(), d);
    w.fold(&a, PLAIN).unwrap();
    assert!(w.part.is_in(&MachineId::of_key(&w.public(&copy_two))));
    assert!(w.part.is_in(&laptop));
}

#[test]
fn a_machine_stands_for_an_act_only_when_its_pairing_is_among_the_acts_ancestors() {
    let mut w = World::start_a();
    let (laptop, laptop_key, signed) = w.pair(1, Reach::Vault, None, None);
    let paired = signed[0].id();
    let sees = w.sign(&laptop_key, World::profile(laptop, w.owner, MachineClass::Yours, 1), vec![w.head.unwrap()], 20);
    assert!(w.part.stood_for(&laptop, &sees.id(), &sees.body.parents, &w.ancestry_with(&sees)));
    assert!(w.part.stood_at(&laptop, &sees.body.parents, &w.ancestry_with(&sees)), "the form the Gate still calls");
    // An act that did not see the pairing: the laptop's key speaks for no machine there.
    let first = w.acts[0].id();
    let blind = w.sign(&laptop_key, World::profile(laptop, w.owner, MachineClass::Yours, 1), vec![first], 20);
    assert!(!w.part.stood_for(&laptop, &blind.id(), &[first], &w.ancestry_with(&blind)));
    assert!(!w.part.stood_at(&laptop, &[first], &w.ancestry_with(&blind)));
    assert_eq!(word(w.fold(&blind, PLAIN)), words::SIGNER_NOT_ALLOWED);
    assert_eq!(w.part.standing_acts(&laptop), (Some(paired), None));
}

/// Old-fix property MA2 (brief 12): the pairing carries the binding and the pin to the joiner.
#[test]
fn the_joining_machine_checks_the_pairing_act_against_what_it_answered() {
    let mut w = World::start_a();
    let link = w.show(1, Reach::Vault, None, None);
    let key = w.ks.generate();
    let offer = link.offer();
    let reply = answer_pin(&w.ks, &key, &offer).unwrap();
    let redeemed = redeem(&w.store.snapshot(), w.home, &reply).unwrap();
    let act = w.sign_next(&w.owner_key.clone(), redeemed.acts[0].clone());
    check_own_pairing(&offer, &w.public(&key), &act).unwrap();
    assert_eq!(word(check_own_pairing(&offer, &w.public(&w.home_key), &act)), words::PIN_MISMATCH);
    let other_pin = ChallengeBoundPin { pin: PairingPin { checkpoint: None, quorum: QuorumPolicy::owner_roots([]), vault: w.vault }, ..offer.clone() };
    assert_eq!(word(check_own_pairing(&other_pin, &w.public(&key), &act)), words::PIN_MISMATCH);
}

#[test]
fn the_machine_rows_are_a_view_of_the_part() {
    let mut w = World::start_a();
    let (laptop, _, _) = w.pair(1, Reach::Vault, Some(LinkAnswer { owner: w.owner, class: MachineClass::Work }), None);
    let batch = rewrite_rows(&w.store.snapshot(), &w.part, &place());
    apply(&mut w.wh, batch).unwrap();
    let row = read_machine_row(&w.store.snapshot(), &laptop).unwrap();
    assert_eq!(Some(row.clone()), machine_row(&w.part, &laptop));
    assert_eq!(row.class_in_force, Some(MachineClass::Work));
    assert!(rewrite_rows(&w.store.snapshot(), &w.part, &place()).is_empty(), "a second rewrite writes nothing");
    let rm = w.sign_next(&w.owner_key.clone(), ActDraft::of(KIND_REMOVED, &Removal { machine: laptop, reason: RemovalReason::ByOwner }));
    w.fold(&rm, PLAIN).unwrap();
    apply(&mut w.wh, rewrite_rows(&w.store.snapshot(), &w.part, &place())).unwrap();
    assert_eq!(read_machine_row(&w.store.snapshot(), &laptop).unwrap().state, MachineState::Removed);
}

#[test]
fn words_kinds_and_purposes_are_declared_once() {
    let words = words();
    assert_eq!(words.iter().collect::<BTreeSet<_>>().len(), words.len());
    assert!(words.iter().all(|w| w.as_str().starts_with("machine.")));
    assert_eq!(ACT_KINDS.iter().collect::<BTreeSet<_>>().len(), ACT_KINDS.len());
    assert!(ACT_KINDS.iter().all(|k| k.as_str().starts_with("machine.")));
    for k in kinds() {
        assert!(k.name.as_str().starts_with("machine.") && k.table.as_str().starts_with("machine."));
        assert!(!k.travels(), "{} stays on one machine", k.name);
    }
    check_purposes_distinct(&purposes()).unwrap();
    let keys = setting_keys();
    use core_decls::setting::PlaceKind;
    // The level, the home pick, and the host knobs sit at a machine; the switch for the removal of the last full copy
    // and the agents' reach are the vault's.
    let at_the_vault = [KEY_REMOVE_LAST_FULL_COPY, KEY_AGENT_REACH_DEFAULT];
    assert!(keys.iter().all(|k| {
        let place = if at_the_vault.contains(&k.name) {
            PlaceKind::Vault
        } else {
            PlaceKind::Machine
        };
        k.places == vec![place]
    }));
    let table = key_table();
    let stop_wait = table.require(&KEY_DOOR_STOP_WAIT_MS).expect("door_stop_wait_ms");
    assert_eq!(
        (&stop_wait.default, stop_wait.absent),
        (&Value::Absent, Some(core_decls::setting::AbsentEnd::Loosest))
    );
    assert_eq!(
        table.require(&KEY_CARD_TOOL_WAIT_MS).expect("card_tool_wait_ms").default,
        Value::Int(CARD_TOOL_WAIT_DEFAULT_MS)
    );
    assert_eq!(
        table.require(&KEY_START_SHOWN_CHARS).expect("start_shown_chars").default,
        Value::Int(START_SHOWN_DEFAULT_CHARS)
    );
}

#[test]
fn a_machine_act_that_does_not_read_counts_for_nothing() {
    let mut w = World::start_a();
    let before = w.part.clone();
    let bad = w.sign_next(&w.owner_key.clone(), ActDraft { kind: KIND_PROFILE, payload: vec![0xff, 0xff] });
    assert_eq!(word(w.fold(&bad, PLAIN)), words::PAYLOAD_UNREADABLE);
    let other = w.sign_next(&w.owner_key.clone(), ActDraft { kind: Name::new("grant.act.give"), payload: vec![] });
    assert_eq!(word(w.fold(&other, PLAIN)), words::NOT_MACHINE_KIND);
    assert_eq!(w.part, before);
}

#[test]
fn ws_listen_is_a_risky_machine_setting_with_loopback_ephemeral_default() {
    use core_decls::setting::{CompareRule, PlaceKind, SetBy, Sync};

    let decl = setting_keys()
        .into_iter()
        .find(|k| k.name == KEY_WS_LISTEN)
        .expect("machine.ws_listen is declared");
    assert_eq!(decl.places, vec![PlaceKind::Machine]);
    assert_eq!(decl.sync, Sync::Install);
    assert_eq!(decl.set_by, SetBy::Risky);
    assert_eq!(decl.rule, CompareRule::NotComparable);
    assert_eq!(decl.default, Value::Text(DEFAULT_WS_LISTEN.into()));
    assert_eq!(decl.strictest, Value::Text(DEFAULT_WS_LISTEN.into()));

    let mut w = World::start_a();
    let keys = key_table();
    apply(&mut w.wh, core_setting::first_commit(&keys)).unwrap();
    let at = ReadAt { machine: Some(w.home.0), ..ReadAt::vault() };
    assert_eq!(
        value_in_force(&w.store.snapshot(), &keys, &KEY_WS_LISTEN, &at).unwrap().value,
        Value::Text(DEFAULT_WS_LISTEN.into())
    );
    let set = core_setting::set(
        &w.store.snapshot(),
        &keys,
        &KEY_WS_LISTEN,
        SettingPlace::Machine(w.home.0),
        Value::Text("0.0.0.0:9000".into()),
    )
    .unwrap();
    apply(&mut w.wh, set).unwrap();
    assert_eq!(
        value_in_force(&w.store.snapshot(), &keys, &KEY_WS_LISTEN, &at).unwrap().value,
        Value::Text("0.0.0.0:9000".into())
    );
    assert!(core_setting::set(
        &w.store.snapshot(),
        &keys,
        &KEY_WS_LISTEN,
        SettingPlace::Vault,
        Value::Text("127.0.0.1:0".into()),
    )
    .is_err());
}

#[test]
fn ws_address_is_a_risky_machine_setting_empty_by_default() {
    use core_decls::setting::{CompareRule, PlaceKind, SetBy, Sync};

    let decl = setting_keys()
        .into_iter()
        .find(|k| k.name == KEY_WS_ADDRESS)
        .expect("machine.ws_address is declared");
    assert_eq!(decl.places, vec![PlaceKind::Machine]);
    assert_eq!(decl.sync, Sync::Install);
    assert_eq!(decl.set_by, SetBy::Risky);
    assert_eq!(decl.rule, CompareRule::NotComparable);
    assert_eq!(decl.default, Value::Text(String::new()));
    assert_eq!(decl.strictest, Value::Text(String::new()));

    let mut w = World::start_a();
    let keys = key_table();
    apply(&mut w.wh, core_setting::first_commit(&keys)).unwrap();
    let at = ReadAt { machine: Some(w.home.0), ..ReadAt::vault() };
    assert_eq!(
        value_in_force(&w.store.snapshot(), &keys, &KEY_WS_ADDRESS, &at).unwrap().value,
        Value::Text(String::new())
    );
    let set = core_setting::set(
        &w.store.snapshot(),
        &keys,
        &KEY_WS_ADDRESS,
        SettingPlace::Machine(w.home.0),
        Value::Text("127.0.0.1:9000".into()),
    )
    .unwrap();
    apply(&mut w.wh, set).unwrap();
    assert_eq!(
        value_in_force(&w.store.snapshot(), &keys, &KEY_WS_ADDRESS, &at).unwrap().value,
        Value::Text("127.0.0.1:9000".into())
    );
    assert!(core_setting::set(
        &w.store.snapshot(),
        &keys,
        &KEY_WS_ADDRESS,
        SettingPlace::Vault,
        Value::Text("127.0.0.1:9000".into()),
    )
    .is_err());
}

#[test]
fn ws_plain_beyond_loopback_is_a_risky_machine_setting_false_by_default() {
    use core_decls::setting::{CompareRule, PlaceKind, SetBy, Sync};

    let decl = setting_keys()
        .into_iter()
        .find(|k| k.name == KEY_WS_PLAIN_BEYOND_LOOPBACK)
        .expect("machine.ws_plain_beyond_loopback is declared");
    assert_eq!(decl.places, vec![PlaceKind::Machine]);
    assert_eq!(decl.sync, Sync::Install);
    assert_eq!(decl.set_by, SetBy::Risky);
    assert_eq!(decl.rule, CompareRule::NotComparable);
    assert_eq!(decl.default, Value::Bool(false));
    assert_eq!(decl.strictest, Value::Bool(false));

    let mut w = World::start_a();
    let keys = key_table();
    apply(&mut w.wh, core_setting::first_commit(&keys)).unwrap();
    let at = ReadAt {
        machine: Some(w.home.0),
        ..ReadAt::vault()
    };
    assert_eq!(
        value_in_force(
            &w.store.snapshot(),
            &keys,
            &KEY_WS_PLAIN_BEYOND_LOOPBACK,
            &at
        )
        .unwrap()
        .value,
        Value::Bool(false)
    );
    let set = core_setting::set(
        &w.store.snapshot(),
        &keys,
        &KEY_WS_PLAIN_BEYOND_LOOPBACK,
        SettingPlace::Machine(w.home.0),
        Value::Bool(true),
    )
    .unwrap();
    apply(&mut w.wh, set).unwrap();
    assert_eq!(
        value_in_force(
            &w.store.snapshot(),
            &keys,
            &KEY_WS_PLAIN_BEYOND_LOOPBACK,
            &at
        )
        .unwrap()
        .value,
        Value::Bool(true)
    );
    assert!(
        core_setting::set(
            &w.store.snapshot(),
            &keys,
            &KEY_WS_PLAIN_BEYOND_LOOPBACK,
            SettingPlace::Vault,
            Value::Bool(true),
        )
        .is_err()
    );
}

#[test]
fn peer_redial_ms_is_an_install_machine_setting_with_default() {
    use core_decls::setting::{CompareRule, PlaceKind, SetBy, Sync};

    let decl = setting_keys()
        .into_iter()
        .find(|k| k.name == KEY_PEER_REDIAL_MS)
        .expect("machine.peer_redial_ms is declared");
    assert_eq!(decl.places, vec![PlaceKind::Machine]);
    assert_eq!(decl.sync, Sync::Install);
    assert_eq!(decl.set_by, SetBy::Normal);
    assert_eq!(decl.rule, CompareRule::NotComparable);
    assert_eq!(decl.default, Value::Int(PEER_REDIAL_DEFAULT_MS));
    assert_eq!(decl.strictest, Value::Int(PEER_REDIAL_DEFAULT_MS));

    let mut w = World::start_a();
    let keys = key_table();
    apply(&mut w.wh, core_setting::first_commit(&keys)).unwrap();
    let at = ReadAt {
        machine: Some(w.home.0),
        ..ReadAt::vault()
    };
    assert_eq!(
        value_in_force(&w.store.snapshot(), &keys, &KEY_PEER_REDIAL_MS, &at)
            .unwrap()
            .value,
        Value::Int(PEER_REDIAL_DEFAULT_MS)
    );
    let set = core_setting::set(
        &w.store.snapshot(),
        &keys,
        &KEY_PEER_REDIAL_MS,
        SettingPlace::Machine(w.home.0),
        Value::Int(150),
    )
    .unwrap();
    apply(&mut w.wh, set).unwrap();
    assert_eq!(
        value_in_force(&w.store.snapshot(), &keys, &KEY_PEER_REDIAL_MS, &at)
            .unwrap()
            .value,
        Value::Int(150)
    );
    assert!(
        core_setting::set(
            &w.store.snapshot(),
            &keys,
            &KEY_PEER_REDIAL_MS,
            SettingPlace::Vault,
            Value::Int(150),
        )
        .is_err()
    );
}

#[test]
fn mcp_http_listen_is_a_risky_machine_setting_unset_by_default_and_loopback_only() {
    use core_decls::setting::{CompareRule, PlaceKind, SetBy, Sync};

    let decl = setting_keys()
        .into_iter()
        .find(|k| k.name == KEY_MCP_HTTP_LISTEN)
        .expect("machine.mcp_http_listen is declared");
    assert_eq!(decl.places, vec![PlaceKind::Machine]);
    assert_eq!(decl.sync, Sync::Install);
    assert_eq!(decl.set_by, SetBy::Risky);
    assert_eq!(decl.rule, CompareRule::NotComparable);
    assert_eq!(decl.default, Value::Text(String::new()));
    assert_eq!(decl.strictest, Value::Text(String::new()));

    assert_eq!(LoopbackListen::parse("").unwrap(), None);
    let v4 = LoopbackListen::parse("127.0.0.1:41234").unwrap().unwrap();
    assert_eq!(v4.addr().to_string(), "127.0.0.1:41234");
    let v6 = LoopbackListen::parse("[::1]:41234").unwrap().unwrap();
    assert_eq!(v6.addr().to_string(), "[::1]:41234");
    let eph = LoopbackListen::parse("127.0.0.1:0").unwrap().unwrap();
    assert!(eph.addr().ip().is_loopback());
    for bad in [
        "0.0.0.0:41234",
        "[::]:41234",
        "192.0.2.1:41234",
        "10.0.0.1:41234",
        "[::ffff:127.0.0.1]:41234",
        "localhost:41234",
        "example.com:41234",
        "/tmp/mcp.sock",
        "unix:/tmp/mcp.sock",
        "http://127.0.0.1:41234",
        " 127.0.0.1:41234",
        "127.0.0.1:41234 ",
    ] {
        assert_eq!(
            word(LoopbackListen::parse(bad)),
            words::MCP_HTTP_NOT_LOOPBACK,
            "expected refusal for {bad:?}"
        );
    }
    assert_eq!(
        word(LoopbackListen::of_value(&Value::Int(1))),
        words::MCP_HTTP_NOT_LOOPBACK
    );
}

#[test]
fn the_step_profile_is_off_by_default_and_says_all_or_names_verbs() {
    let keys = setting_keys();
    let decl = keys.iter().find(|k| k.name == KEY_STEP_PROFILE).expect("declared");
    assert_eq!(StepProfile::of_value(&decl.default), StepProfile::Off);
    let of = |text: &str| StepProfile::of_value(&Value::Text(text.into()));
    assert_eq!([of("off"), of(" "), StepProfile::of_value(&Value::Int(1))], [StepProfile::Off, StepProfile::Off, StepProfile::Off]);
    assert_eq!(of(STEP_PROFILE_ALL), StepProfile::All);
    let named = ["memory.search".to_string(), "recall.ask".to_string()];
    assert_eq!(of("memory.search, recall.ask"), StepProfile::Verbs(named.into()));
}

#[test]
fn mldsa87_provider_is_a_risky_machine_setting_defaulting_to_fastpq() {
    use core_decls::setting::{CompareRule, PlaceKind, SetBy, Sync};
    use core_secret::signing::MlDsa87ProviderId;

    let decl = setting_keys()
        .into_iter()
        .find(|k| k.name == KEY_MLDSA87_PROVIDER)
        .expect("machine.crypto.mldsa87_provider is declared");
    assert_eq!(decl.places, vec![PlaceKind::Machine]);
    assert_eq!(decl.sync, Sync::Install);
    assert_eq!(decl.set_by, SetBy::Risky);
    assert_eq!(decl.rule, CompareRule::NotComparable);
    assert_eq!(decl.default, Value::Text(MLDSA87_PROVIDER_FASTPQ.into()));
    assert_eq!(decl.strictest, Value::Text(MLDSA87_PROVIDER_ML_DSA.into()));

    assert_eq!(
        mldsa87_provider_of_value(&decl.default),
        MlDsa87ProviderId::FastPq
    );
    assert_eq!(
        mldsa87_provider_of_value(&decl.strictest),
        MlDsa87ProviderId::RustCrypto
    );
    assert_eq!(
        mldsa87_provider_of_value(&Value::Text("unknown".into())),
        MlDsa87ProviderId::RustCrypto
    );
    assert_eq!(
        mldsa87_provider_of_value(&Value::Int(1)),
        MlDsa87ProviderId::RustCrypto
    );

    let mut w = World::start_a();
    let keys = key_table();
    apply(&mut w.wh, core_setting::first_commit(&keys)).unwrap();
    let at = ReadAt {
        machine: Some(w.home.0),
        ..ReadAt::vault()
    };
    assert_eq!(
        value_in_force(&w.store.snapshot(), &keys, &KEY_MLDSA87_PROVIDER, &at)
            .unwrap()
            .value,
        Value::Text(MLDSA87_PROVIDER_FASTPQ.into())
    );
    let set = core_setting::set(
        &w.store.snapshot(),
        &keys,
        &KEY_MLDSA87_PROVIDER,
        SettingPlace::Machine(w.home.0),
        Value::Text(MLDSA87_PROVIDER_ML_DSA.into()),
    )
    .unwrap();
    apply(&mut w.wh, set).unwrap();
    assert_eq!(
        value_in_force(&w.store.snapshot(), &keys, &KEY_MLDSA87_PROVIDER, &at)
            .unwrap()
            .value,
        Value::Text(MLDSA87_PROVIDER_ML_DSA.into())
    );
    assert!(
        core_setting::set(
            &w.store.snapshot(),
            &keys,
            &KEY_MLDSA87_PROVIDER,
            SettingPlace::Vault,
            Value::Text(MLDSA87_PROVIDER_ML_DSA.into()),
        )
        .is_err()
    );
}

#[test]
fn unit_readable_paths_is_a_risky_machine_setting_empty_by_default() {
    use core_decls::setting::{CompareRule, PlaceKind, SetBy, Sync};
    use core_rows::store::Draft;
    use std::path::PathBuf;

    let decl = setting_keys()
        .into_iter()
        .find(|k| k.name == KEY_UNIT_READABLE_PATHS)
        .expect("machine.unit_readable_paths is declared");
    assert_eq!(decl.places, vec![PlaceKind::Machine]);
    assert_eq!(decl.sync, Sync::Install);
    assert_eq!(decl.set_by, SetBy::Risky);
    assert_eq!(decl.rule, CompareRule::NotComparable);
    assert_eq!(decl.default, Value::List(Vec::new()));
    assert_eq!(decl.strictest, Value::List(Vec::new()));

    // Non-list or mixed-type values cannot be read and collapse to empty (nothing more).
    assert!(unit_readable_paths_of_value(&Value::Int(1)).is_empty());
    assert!(unit_readable_paths_of_value(&Value::Text("/data".into())).is_empty());
    assert!(
        unit_readable_paths_of_value(&Value::List(vec![
            Value::Text("/data".into()),
            Value::Int(2),
        ]))
        .is_empty()
    );
    assert_eq!(
        unit_readable_paths_of_value(&Value::List(vec![
            Value::Text("/data/a".into()),
            Value::Text("/data/b".into()),
            Value::Text("/data/a".into()),
        ])),
        vec![PathBuf::from("/data/a"), PathBuf::from("/data/b")]
    );

    let mut w = World::start_a();
    let keys = key_table();
    apply(&mut w.wh, core_setting::first_commit(&keys)).unwrap();

    // Unset: empty (nothing more).
    assert!(unit_readable_paths_in_force(&w.store.snapshot(), &keys, &w.home).is_empty());

    // Missing key in table: cannot be read -> empty.
    let empty_keys = KeyTable::build([]).unwrap();
    assert!(unit_readable_paths_in_force(&w.store.snapshot(), &empty_keys, &w.home).is_empty());

    // Set at this machine: readable for this machine alone.
    let set = core_setting::set(
        &w.store.snapshot(),
        &keys,
        &KEY_UNIT_READABLE_PATHS,
        SettingPlace::Machine(w.home.0),
        Value::List(vec![Value::Text("/srv/shared".into())]),
    )
    .unwrap();
    apply(&mut w.wh, set).unwrap();
    assert_eq!(
        unit_readable_paths_in_force(&w.store.snapshot(), &keys, &w.home),
        vec![PathBuf::from("/srv/shared")]
    );
    let other_machine = MachineId(Id::of(
        core_base::fingerprint::Purpose::new("test.machine"),
        &[b"other"],
    ));
    assert!(unit_readable_paths_in_force(&w.store.snapshot(), &keys, &other_machine).is_empty());

    // Place Vault is refused.
    assert!(
        core_setting::set(
            &w.store.snapshot(),
            &keys,
            &KEY_UNIT_READABLE_PATHS,
            SettingPlace::Vault,
            Value::List(vec![Value::Text("/srv/shared".into())]),
        )
        .is_err()
    );

    // Corrupted/unreadable row in Store: collapses to empty (row 1's view).
    let slot_place = SettingPlace::Machine(w.home.0);
    let corrupt = Batch::new().put(Draft::new(
        core_setting::value_row_key(&KEY_UNIT_READABLE_PATHS, &slot_place),
        core_setting::KIND_VALUE,
        core_setting::store_place(&slot_place),
        vec![0xff, 0xff],
    ));
    apply(&mut w.wh, corrupt).unwrap();
    assert!(unit_readable_paths_in_force(&w.store.snapshot(), &keys, &w.home).is_empty());
}
