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

pub(crate) struct World {
    pub(crate) ks: Keystore,
    pub(crate) vault: VaultId,
    pub(crate) seqs: BTreeMap<PublicKey, u64>,
    pub(crate) acts: Vec<SignedAct>,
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
        let mut w = Self::rooted(ks, owner_key, Rooting::SelfHosted { root: owner_pub });
        let first = first_machine_draft(&w.ks, &w.home_key, w.vault, w.owner, MachineClass::Yours).unwrap();
        w.approve(first);
        w.grant_home();
        w
    }

    pub(crate) fn hosted() -> (World, KeyHandle) {
        let mut ks = Keystore::in_memory();
        let owner_key = ks.generate();
        let host = ks.generate();
        let rooting = Rooting::Hosted { host: ks.public(&host).unwrap() };
        (Self::rooted(ks, owner_key, rooting), host)
    }

    fn rooted(mut ks: Keystore, owner_key: KeyHandle, rooting: Rooting) -> World {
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
        w.approve(first);
        w
    }

    pub(crate) fn grant_home(&mut self) {
        self.approve(ActDraft::of(grant_kinds::GIVE, &pairing_give(self.home, Reach::Vault, None)));
    }

    pub(crate) fn paired() -> (Self, MachineId, KeyHandle) {
        let mut world = Self::start_a();
        let (machine, key, _) = world.pair(1, Reach::Vault, None, None);
        (world, machine, key)
    }

    pub(crate) fn approve(&mut self, draft: ActDraft) -> SignedAct {
        let act = self.owner_act(draft);
        if core_grant::fold::ACT_KINDS.contains(&act.body.kind) {
            self.fold_grant(&act).unwrap();
        } else {
            self.fold(&act).unwrap();
        }
        act
    }

    pub(crate) fn submit(&mut self, key: &KeyHandle, draft: ActDraft) -> Result<SignedAct, Refusal> {
        let act = self.sign_next(key, draft);
        self.fold(&act)?;
        Ok(act)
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
    pub(crate) fn sign_next(&mut self, h: &KeyHandle, draft: ActDraft) -> SignedAct {
        let parents = self.acts.last().map(SignedAct::id).into_iter().collect();
        self.sign(h, draft, parents, 10)
    }
    pub(crate) fn ancestry_with(&self, act: &SignedAct) -> Ancestry {
        Ancestry::of(self.acts.iter().chain(std::iter::once(act)))
    }
    pub(crate) fn owner_act(&mut self, draft: ActDraft) -> SignedAct {
        self.sign_next(&self.owner_key.clone(), draft)
    }

    pub(crate) fn fold(&mut self, act: &SignedAct) -> Result<(), Refusal> {
        self.fold_with(act, |_| {})
    }

    fn fold_with(
        &mut self,
        act: &SignedAct,
        verdict: impl FnOnce(&mut Handed<'_>),
    ) -> Result<(), Refusal> {
        let ancestry = self.ancestry_with(act);
        let mut h = Handed::new(self.rooting, &self.people, &self.grants, &ancestry);
        h.signer_acts_as_owner = self.acts_as_owner(act);
        verdict(&mut h);
        fold_act(&mut self.part, act, &h)?;
        self.seen(act);
        Ok(())
    }

    // These fixtures bind owner-grade keys. Concurrent grants supply their own verdict.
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
    }
    pub(crate) fn head(&self) -> ActId {
        self.acts.last().unwrap().id()
    }
    pub(crate) fn pin(&self) -> PairingPin {
        PairingPin { vault: self.vault, checkpoint: None, quorum: QuorumPolicy::owner_roots([self.public(&self.owner_key)]) }
    }
    pub(crate) fn show(&mut self, n: u8, reach: Reach, answer: Option<LinkAnswer>, temporary: Option<TemporaryUse>) -> PairingLink {
        let (link, batch) = show_link(&self.store.snapshot(), &self.part, self.home, [n; 32], self.pin(), reach, answer, temporary, Moment(5), place()).unwrap();
        apply(&mut self.wh, batch).unwrap();
        link
    }
    fn answer(&mut self, link: &PairingLink) -> (KeyHandle, PairingAnswer) {
        let key = self.ks.generate();
        let reply = answer_pin(&self.ks, &key, &link.offer()).unwrap();
        (key, reply)
    }
    pub(crate) fn pair(&mut self, n: u8, reach: Reach, answer: Option<LinkAnswer>, temporary: Option<TemporaryUse>) -> (MachineId, KeyHandle, Vec<SignedAct>) {
        let link = self.show(n, reach, answer, temporary);
        let (key, reply) = self.answer(&link);
        let redeemed = redeem(&self.store.snapshot(), self.home, &reply).unwrap();
        apply(&mut self.wh, redeemed.batch).unwrap();
        let signed = redeemed.acts.into_iter().map(|draft| self.approve(draft)).collect();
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
    let (key, reply) = w.answer(&link);
    let redeemed = redeem(&w.store.snapshot(), w.home, &reply).unwrap();
    let paired = redeemed.acts[0].clone();
    let (_, member_key) = w.member(b"member", PersonKind::Human);
    assert_eq!(word(w.submit(&member_key, paired.clone())), words::NOT_AN_OWNER);
    assert_eq!(word(w.submit(&key, paired.clone())), words::NOT_AN_OWNER);
    assert_eq!(w.part.state(&redeemed.machine), MachineState::New);
    w.approve(paired);
    assert_eq!(w.part.state(&redeemed.machine), MachineState::Paired);
    assert_eq!(w.part.class_in_force(&redeemed.machine), None);
    assert!(w.part.is_in(&redeemed.machine));
    let answer = w.sign_next(&member_key, World::profile(redeemed.machine, w.owner, MachineClass::Yours, 1));
    assert_eq!(word(w.fold(&answer)), words::SIGNER_NOT_ALLOWED);
}

#[test]
fn ma_2_removal_is_final_whichever_branch_wins() {
    let mut w = World::start_a();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, Some(LinkAnswer { owner: w.owner, class: MachineClass::Work }), None);
    assert_eq!(w.part.class_in_force(&laptop), Some(MachineClass::Work));
    let base = w.head();
    let removal = w.sign(&w.owner_key.clone(), ActDraft::of(KIND_REMOVED, &Removal { machine: laptop, reason: RemovalReason::ByOwner }), vec![base], 20);
    let second = w.second_owner_key();
    let change = w.sign(&second, World::profile(laptop, w.owner, MachineClass::Yours, 2), vec![base], 20);
    let all = Ancestry::of(w.acts.iter().chain([&removal, &change]));
    let h = Handed::new(w.rooting, &w.people, &w.grants, &all);
    let mut one = w.part.clone();
    fold_act(&mut one, &removal, &h).unwrap();
    assert_eq!(word(fold_act(&mut one, &change, &h)), words::REMOVED);
    let mut two = w.part.clone();
    fold_act(&mut two, &change, &h).unwrap();
    fold_act(&mut two, &removal, &h).unwrap();
    for p in [&one, &two] {
        assert_eq!(p.state(&laptop), MachineState::Removed);
        assert!(!p.is_in(&laptop));
        assert_eq!(p.class_in_force(&laptop), None);
    }
    w.part = one;
    w.seen(&removal);
    let again = w.owner_act(ActDraft::of(KIND_REMOVED, &Removal { machine: laptop, reason: RemovalReason::ByOwner }));
    let before = w.part.clone();
    w.fold(&again).unwrap();
    assert_eq!(w.part, before);
    let link = w.show(9, Reach::Vault, None, None);
    let reply = answer_pin(&w.ks, &laptop_key, &link.offer()).unwrap();
    let redeemed = redeem(&w.store.snapshot(), w.home, &reply).unwrap();
    let paired = w.owner_act(redeemed.acts[0].clone());
    assert_eq!(word(w.fold(&paired)), words::REMOVED);
}

#[test]
fn a_proved_removal_end_reaches_a_concurrent_act_of_the_removed_machine() {
    let mut w = World::start_a();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, Some(LinkAnswer { owner: w.owner, class: MachineClass::Work }), None);
    let base = w.head();
    let seen = w.sign(&laptop_key, World::profile(laptop, w.owner, MachineClass::Yours, 2), vec![base], 20);
    let removal = w.sign(&w.owner_key.clone(), ActDraft::of(KIND_REMOVED, &Removal { machine: laptop, reason: RemovalReason::ByOwner }), vec![seen.id()], 20);
    let concurrent = w.sign(&laptop_key, World::profile(laptop, w.owner, MachineClass::Yours, 2), vec![base], 20);
    let ancestry = Ancestry::of(w.acts.iter().chain([&seen, &removal, &concurrent]));
    let mut part = w.part.clone();
    part.hold_end(laptop, removal.id());
    assert!(!part.stood_for(&laptop, &concurrent.id(), &concurrent.body.parents, &ancestry));
    assert!(part.stood_for(&laptop, &seen.id(), &seen.body.parents, &ancestry));
}

#[test]
fn a_pairing_link_admits_no_second_machine_in_the_log() {
    let mut w = World::start_a();
    let link = w.show(1, Reach::Vault, None, None);
    let (_, reply) = w.answer(&link);
    let (_, other) = w.answer(&link);
    let view = w.store.snapshot();
    let first = redeem(&view, w.home, &reply).unwrap();
    let replay = redeem(&view, w.home, &other).unwrap();
    apply(&mut w.wh, first.batch).unwrap();
    w.approve(first.acts[0].clone());
    assert_eq!(word(redeem(&w.store.snapshot(), w.home, &other)), words::LINK_USED);
    let second = w.owner_act(replay.acts[0].clone());
    assert_eq!(word(w.fold(&second)), words::LINK_USED);
    assert_eq!(w.part.state(&replay.machine), MachineState::New);
}

#[test]
fn a_pairing_link_is_admitted_only_on_the_machine_that_showed_it() {
    let mut w = World::start_a();
    let link = w.show(1, Reach::Vault, None, None);
    let (_, reply) = w.answer(&link);
    let elsewhere = MachineId::of(&[b"elsewhere"]);
    assert_eq!(word(redeem(&w.store.snapshot(), elsewhere, &reply)), words::LINK_NOT_HERE);
    assert!(redeem(&w.store.snapshot(), w.home, &reply).is_ok());
}

/// Old-fix property MA2 (brief 12): the joiner gains no root and no power from the pin.
#[test]
fn ma_4_pairing_alone_never_makes_a_machine_run_work() {
    let mut w = World::start_a();
    let link = w.show(1, Reach::Vault, None, None);
    let (_, reply) = w.answer(&link);
    let redeemed = redeem(&w.store.snapshot(), w.home, &reply).unwrap();
    let kinds: Vec<Name> = redeemed.acts.iter().map(|d| d.kind.clone()).collect();
    assert_eq!(kinds, vec![KIND_PAIRED, grant_kinds::GIVE]);
    let give: Give = postcard::from_bytes(&redeemed.acts[1].payload).unwrap();
    assert_eq!(give.holder, Holder::machine(redeemed.machine.0));
    assert!(give.role.is_none() && give.line_maxima.is_empty() && give.widens.is_none());
    assert_eq!(give.powers, PAIRING_GIVES.iter().cloned().collect::<BTreeSet<_>>());
    for not in [NotGivenByPairing::RunWork, NotGivenByPairing::HomeMachine, NotGivenByPairing::NamedForAgent, NotGivenByPairing::SpendOnALine] {
        assert!(PAIRING_DOES_NOT_GIVE.contains(&not));
    }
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
    let (mut w, laptop, laptop_key) = World::paired();
    let carried = w.submit(&laptop_key, World::profile(laptop, w.owner, MachineClass::Yours, 1)).unwrap();
    assert_eq!(w.part.state(&laptop), MachineState::Held);
    assert_eq!(w.part.class_in_force(&laptop), None);
    let (_, member_key) = w.member(b"member", PersonKind::Human);
    let confirm = ActDraft::of(KIND_ANSWER_CONFIRMED, &AnswerRef { machine: laptop, answer: carried.id() });
    assert_eq!(word(w.submit(&member_key, confirm.clone())), words::NOT_AN_OWNER);
    w.approve(confirm);
    assert_eq!(w.part.class_in_force(&laptop), Some(MachineClass::Yours));
    let over = w.sign_next(&laptop_key, World::profile(laptop, w.owner, MachineClass::Work, 2));
    assert_eq!(word(w.fold(&over)), words::CARRIED_OVER_ANSWER);
    let (tablet, tablet_key, _) = w.pair(2, Reach::Vault, None, None);
    let carried = w.submit(&tablet_key, World::profile(tablet, w.owner, MachineClass::Yours, 1)).unwrap();
    w.approve(ActDraft::of(KIND_ANSWER_DROPPED, &AnswerRef { machine: tablet, answer: carried.id() }));
    assert_eq!(w.part.state(&tablet), MachineState::Paired);
}

/// Old-fix property MA12 (brief 12): a hosted root starts its own machine and vouches for no Owner's machine.
#[test]
fn the_first_machine_is_signed_by_the_root_and_our_hosts_key_answers_only_for_a_hosted_machine() {
    let (mut w, host) = World::hosted();
    let yours = first_machine_draft(&w.ks, &w.home_key, w.vault, w.owner, MachineClass::Yours).unwrap();
    assert_eq!(word(w.submit(&host, yours)), words::CUSTODIAL_CLASS);
    let hosted = first_machine_draft(&w.ks, &w.home_key, w.vault, w.owner, MachineClass::Hosted).unwrap();
    let not_root = w.owner_act(hosted.clone());
    assert_eq!(word(w.fold(&not_root)), words::NOT_THE_ROOT);
    w.submit(&host, hosted.clone()).unwrap();
    assert_eq!(w.part.class_in_force(&w.home), Some(MachineClass::Hosted));
    assert_eq!(word(w.submit(&host, hosted)), words::FIRST_MACHINE_TWICE);
    // While the vault never held an owner key, our host signs the owner's yes to a pairing.
    w.grant_home();
    let link = w.show(3, Reach::Vault, None, None);
    let (_, reply) = w.answer(&link);
    let redeemed = redeem(&w.store.snapshot(), w.home, &reply).unwrap();
    w.submit(&host, redeemed.acts[0].clone()).unwrap();
    assert_eq!(w.part.state(&redeemed.machine), MachineState::Paired);
    w.submit(&host, World::profile(redeemed.machine, w.owner, MachineClass::Yours, 1)).unwrap();
    assert_eq!(w.part.state(&redeemed.machine), MachineState::Held);
}

#[test]
fn a_vault_with_no_root_folds_no_machine_act_and_pairs_no_machine() {
    let mut w = World::start_a();
    w.rooting = Rooting::None;
    let a = w.owner_act(ActDraft::of(KIND_HOME_PICKED, &HomePick { machine: w.home }));
    assert_eq!(word(w.fold(&a)), words::NO_ROOT);
    let empty = MachinePart::default();
    let r = show_link(&w.store.snapshot(), &empty, w.home, [1; 32], w.pin(), Reach::Vault, None, None, Moment(1), place());
    assert_eq!(word(r), words::NO_ROOT);
}

#[test]
fn a_removed_machines_grants_are_taken_back_in_the_same_commit() {
    let (mut w, laptop, _) = World::paired();
    let me = Holder::machine(laptop.0);
    assert_eq!(w.grants.standing_of(&me).len(), 1);
    assert!(holder_stands(&w.part, &me));
    for draft in removal_drafts(&w.grants, laptop, RemovalReason::ByOwner) {
        w.approve(draft);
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
    check_permit(&w, rented, job);
}

fn check_permit(w: &World, rented: MachineId, temporary: TemporaryUse) {
    assert_eq!(w.part.temporary_use(&rented), Some(temporary));
    let holder = Holder::machine(rented.0);
    let grant = w.grants.standing_of(&holder)[0].clone();
    assert_eq!(grant.kind, core_grant::GrantKind::ComputePermit { ends: temporary.cutoff });
    for (now, live) in [(Moment(999), true), (Moment(1_000), false)] {
        let held = judge(
            &holder, &powers::HOLD, &Reach::Vault, &w.grants, &default_role_table(),
            &w.people, &ParentChain::default(), now,
        );
        assert_eq!(held.is_yes(), live);
        assert_eq!(lapse_due(&w.grants, &grant.id, now), !live);
    }
    assert_eq!(residence_ceiling(&w.grants, &rented, temporary.cutoff), None);
}

#[test]
fn a_temporary_link_with_no_job_ends_at_its_cutoff_and_refuses_past_end_and_job_end() {
    let mut w = World::start_a();
    let past = TemporaryUse { job: None, cutoff: Moment(100) };
    let invalid = show_link(
        &w.store.snapshot(), &w.part, w.home, [99; 32], w.pin(), Reach::Vault,
        None, Some(past), past.cutoff, place(),
    );
    assert_eq!(word(invalid), core_grant::words::END_NOT_ALLOWED);
    let temp = TemporaryUse { job: None, cutoff: Moment(1_000) };
    let answer = Some(LinkAnswer { owner: w.owner, class: MachineClass::Rented });
    let link = w.show(1, Reach::Vault, answer, Some(temp));
    let (_, ans) = w.answer(&link);
    let at = |now| redeem_at(&w.store.snapshot(), w.home, &ans, Moment(now));
    assert_eq!(word(at(1_000)), core_grant::words::END_NOT_ALLOWED);
    assert_eq!(at(200).unwrap().machine, MachineId::of_key(&ans.key));

    let (rented, _, _) = w.pair(2, Reach::Vault, answer, Some(temp));
    check_permit(&w, rented, temp);
    let fake_job = Id::of(core_base::fingerprint::Purpose::new("test.machine"), &[b"fake"]);
    let fake_try = Id::of(core_base::fingerprint::Purpose::new("test.machine"), &[b"try"]);
    assert_eq!(
        word(crate::job_end_drafts(&w.part, &w.grants, rented, fake_job, fake_try, RemovalReason::GaveUp)),
        words::NOT_TEMPORARY
    );
    // The legacy postcard tuple had a required job Id inside TemporaryUse.
    let encoded = postcard::to_allocvec(&(
        ans.key, link.id, link.challenge, link.offer().print(), ans.possession,
        w.home, Some((fake_job, temp.cutoff)), DeviceClass::Computer,
    )).unwrap();
    let decoded = Paired::from_bytes(&encoded).expect("legacy Paired decodes");
    assert_eq!(
        decoded.temporary,
        Some(TemporaryUse { job: Some(fake_job), cutoff: Moment(1_000) }),
    );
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
    let pick = w.owner_act(ActDraft::of(KIND_HOME_PICKED, &HomePick { machine: work }));
    assert_eq!(word(w.fold(&pick)), words::GRANT_NOT_WHOLE_VAULT);
    assert_eq!(word(ResidenceLevel::of(Residence(7))), words::RESIDENCE_UNKNOWN);
}

#[test]
fn the_two_keys_are_settings_at_a_machine() {
    let (mut w, laptop, _) = World::paired();
    let keys = key_table();
    apply(&mut w.wh, core_setting::first_commit(&keys)).unwrap();
    let set = core_setting::set(&w.store.snapshot(), &keys, &KEY_RESIDENCE, SettingPlace::Machine(laptop.0), ResidenceLevel::FullCopy.value()).unwrap();
    apply(&mut w.wh, set).unwrap();
    let at = |m: MachineId| ReadAt { machine: Some(m.0), ..ReadAt::vault() };
    let read = |m: MachineId, key: &Name, w: &World| value_in_force(&w.store.snapshot(), &keys, key, &at(m)).unwrap().value;
    assert_eq!(read(laptop, &KEY_RESIDENCE, &w), Value::Int(6));
    assert_eq!(read(w.home, &KEY_RESIDENCE, &w), Value::Int(2), "shallow is the default");
    assert_eq!(residence_in_force(&read(laptop, &KEY_RESIDENCE, &w), &w.grants, &laptop, Moment(1)), Some(ResidenceLevel::FullCopy));
    let at_vault = core_setting::set(&w.store.snapshot(), &keys, &KEY_RESIDENCE, SettingPlace::Vault, Value::Int(3));
    assert!(at_vault.is_err());
    // For an ordered key the ordinary row remains clamped, but the owner's pin widens it.
    use core_decls::setting::{ChangeSigner::Owner, CompareRule, KeyDecl, PlaceKind};
    let key = KEY_RESIDENCE;
    let decl = KeyDecl::new(key.clone(), Value::Int(2), Value::Int(1), CompareRule::SmallerIsStricter)
        .at(&[PlaceKind::Machine]);
    let ordered = KeyTable::build([(Name::new("machine"), decl)]).unwrap();
    let level = || value_in_force(&w.store.snapshot(), &ordered, &key, &at(laptop)).unwrap();
    assert_eq!(level().value, Value::Int(2));
    let slot = SettingPlace::Machine(laptop.0);
    let pin = core_setting::pin_as(&w.store.snapshot(), &ordered, &key, slot.clone(), Value::Int(6), Owner, None);
    apply(&mut w.wh, pin.unwrap()).unwrap();
    let pinned = level();
    assert_eq!(pinned.value, Value::Int(6));
    assert_eq!(pinned.source, core_setting::Source::Pin(slot.clone()));
    let clear = core_setting::clear_pin_as(&w.store.snapshot(), &ordered, &key, slot, Owner, None);
    apply(&mut w.wh, clear.unwrap()).unwrap();
    assert_eq!(level().value, Value::Int(2));
    let (at_home, picked) = (SettingPlace::Machine(w.home.0), w.part.home() == Some(w.home));
    let (snapshot, pick) = (w.store.snapshot(), Value::Bool(picked));
    let home_pick = core_setting::set(&snapshot, &keys, &KEY_HOME_PICK, at_home, pick).unwrap();
    apply(&mut w.wh, home_pick).unwrap();
    assert_eq!(read(w.home, &KEY_HOME_PICK, &w), Value::Bool(false), "no pick yet");
}

/// Old-fix property MA8 (brief 12): a removed, held or conflicted machine is not picked.
#[test]
fn the_home_pick_needs_a_class_and_the_later_of_two_picks_stands() {
    let (mut w, laptop, _) = World::paired();
    let pick = |m: MachineId| ActDraft::of(KIND_HOME_PICKED, &HomePick { machine: m });
    let unclassified = w.owner_act(pick(laptop));
    assert_eq!(word(w.fold(&unclassified)), words::NO_CLASS);
    let selected = w.approve(pick(w.home));
    assert_eq!(w.part.home(), Some(w.home));
    let candidate = home_candidate(&w.part, &w.grants, Moment(1)).unwrap();
    assert!(candidate.trusted && candidate.grant_reaches_vault);
    assert_eq!(candidate.picked_by, Some(selected.id()));
    // Answer the laptop, then two picks made apart: the later in the fold's order stands.
    w.approve(World::profile(laptop, w.owner, MachineClass::Yours, 1));
    let base = w.head();
    let second = w.second_owner_key();
    let to_laptop = w.sign(&w.owner_key.clone(), pick(laptop), vec![base], 30);
    let to_home = w.sign(&second, pick(w.home), vec![base], 30);
    w.fold(&to_home).unwrap();
    w.fold(&to_laptop).unwrap();
    assert_eq!(w.part.home(), Some(laptop));
    let rm = w.owner_act(ActDraft::of(KIND_REMOVED, &Removal { machine: laptop, reason: RemovalReason::ByOwner }));
    w.fold_with_full_copy(&rm, w.home).unwrap();
    assert_eq!(w.part.home(), None);
    assert!(!home_candidate(&w.part, &w.grants, Moment(1)).unwrap().trusted);
}

#[test]
fn gr_8_an_agents_grant_counts_on_a_machine_only_where_that_machine_is_named_for_it() {
    use AgentReach::{Acts, Proposes};
    let mut w = World::start_a();
    let (agent, _) = w.member(b"agent", PersonKind::Agent);
    let default = agent_reach_default(&core_setting::SettingPart::default());
    let mode = |w: &mut World, text: &str| {
        agent_reach_default(&owner_setting(w, KEY_AGENT_REACH_DEFAULT, Value::Text(text.into())))
    };
    let named = mode(&mut w, "named_only");
    assert_eq!(default, AgentReachDefault::AnyAdmittedMachine);
    assert_eq!(named, AgentReachDefault::NamedOnly);
    let check = |w: &World, machine, expected| {
        let reach = |mode| agent_reach(&w.part, &w.people, &w.rooting, mode, &agent, machine);
        assert_eq!((reach(default), reach(named)), expected, "{machine:?}");
    };
    assert!(w.part.is_only_machine_in(&w.home));
    check(&w, Some(w.home), (Acts, Acts));
    let yours = LinkAnswer { owner: w.owner, class: MachineClass::Yours };
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, Some(yours), None);
    let (human, human_key) = w.member(b"human", PersonKind::Human);
    for machine in [laptop, w.home] {
        assert!(!w.part.is_only_machine_in(&machine));
        assert!(!w.part.is_named(&agent, &machine));
        check(&w, Some(machine), (Acts, Proposes));
    }
    for missing in [None, Some(MachineId::of(&[b"stranger"]))] {
        check(&w, missing, (Proposes, Proposes));
    }
    assert_eq!(agent_reach(&w.part, &w.people, &w.rooting, named, &human, Some(laptop)), Acts);
    assert_eq!(agent_reach(&w.part, &w.people, &Rooting::None, named, &agent, None), Acts);

    let name = |agent, machine, moved_from| {
        ActDraft::of(KIND_AGENT_NAMED, &AgentNamed { agent, machine, moved_from })
    };
    for signer in [&human_key, &laptop_key] {
        assert_eq!(word(w.submit(signer, name(agent, laptop, None))), words::LACKS_POWER);
    }
    let act = w.sign_next(&human_key, name(agent, laptop, None));
    w.fold_with(&act, |h| h.power = Power::Holds).unwrap();
    check(&w, Some(laptop), (Acts, Acts));
    check(&w, Some(w.home), (Acts, Proposes));
    let act = w.owner_act(name(human, laptop, None));
    assert_eq!(word(w.fold(&act)), words::NOT_AN_AGENT);

    w.approve(name(agent, w.home, Some(laptop)));
    check(&w, Some(laptop), (Acts, Proposes));
    check(&w, Some(w.home), (Acts, Acts));
    assert!(w.part.is_named(&agent, &w.home) && !w.part.is_named(&agent, &laptop));
    w.approve(name(agent, laptop, None));
    check(&w, Some(laptop), (Acts, Acts));
    let remove = Removal { machine: laptop, reason: RemovalReason::ByOwner };
    w.approve(ActDraft::of(KIND_REMOVED, &remove));
    check(&w, Some(laptop), (Proposes, Proposes));
    check(&w, Some(w.home), (Acts, Acts));
    assert_eq!(mode(&mut w, "any_admitted_machine"), default);
}

pub(crate) fn owner_setting(w: &mut World, key: Name, value: Value) -> core_setting::SettingPart {
    use core_rows::act::FoldRule;
    use core_setting::{ActProofs, Actor, Doubt, SettingActPayload, SettingFold, SettingHanded, SlotWrite};
    let write = SlotWrite::set(key, SettingPlace::Vault, &value, Vec::new());
    let payload = SettingActPayload { writes: vec![write] }.encode();
    let act = w.owner_act(ActDraft { kind: core_setting::ACT_SET, payload });
    let proofs = ActProofs {
        decider: Some(Actor::Person(w.owner.0)),
        power_live: true,
        doubt: Doubt::None,
        kin: Default::default(),
    };
    let handed = SettingHanded {
        keys: &key_table(),
        proofs: &proofs,
        signer_is_owner: true,
        owner_grants: &[],
        ancestors: &Default::default(),
        rows: &Default::default(),
        rootings_batch: false,
    };
    let mut setting = core_setting::SettingPart::default();
    SettingFold.fold_act(&mut setting, &act.parts().unwrap(), &handed).unwrap();
    setting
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
    let joined = |h: &mut Handed| h.signer_joined = true;
    // A copy that has not joined vouches for no other (RP-15).
    let d = join(&w, &copy_one);
    assert_eq!(word(w.submit(&laptop_key, d)), words::SIGNER_NOT_JOINED);
    let d = join(&w, &copy_one);
    let a = w.sign_next(&laptop_key, d);
    w.fold_with(&a, joined).unwrap();
    let one = MachineId::of_key(&w.public(&copy_one));
    assert_eq!(w.part.state(&one), MachineState::Paired);
    let d = join(&w, &copy_two);
    let a = w.sign_next(&copy_one, d);
    assert_eq!(word(w.fold_with(&a, joined)), words::SAME_IMAGE);
    let d = join(&w, &copy_two);
    w.approve(d);
    assert!(w.part.is_in(&MachineId::of_key(&w.public(&copy_two))));
    assert!(w.part.is_in(&laptop));
}

#[test]
fn a_machine_stands_for_an_act_only_when_its_pairing_is_among_the_acts_ancestors() {
    let mut w = World::start_a();
    let (laptop, laptop_key, signed) = w.pair(1, Reach::Vault, None, None);
    let paired = signed[0].id();
    let sees = w.sign(&laptop_key, World::profile(laptop, w.owner, MachineClass::Yours, 1), vec![w.head()], 20);
    assert!(w.part.stood_for(&laptop, &sees.id(), &sees.body.parents, &w.ancestry_with(&sees)));
    assert!(w.part.stood_at(&laptop, &sees.body.parents, &w.ancestry_with(&sees)), "the form the Gate still calls");
    let first = w.acts[0].id();
    let blind = w.sign(&laptop_key, World::profile(laptop, w.owner, MachineClass::Yours, 1), vec![first], 20);
    assert!(!w.part.stood_for(&laptop, &blind.id(), &[first], &w.ancestry_with(&blind)));
    assert!(!w.part.stood_at(&laptop, &[first], &w.ancestry_with(&blind)));
    assert_eq!(word(w.fold(&blind)), words::SIGNER_NOT_ALLOWED);
    assert_eq!(w.part.standing_acts(&laptop), (Some(paired), None));
}

/// Old-fix property MA2 (brief 12): the pairing carries the binding and the pin to the joiner.
#[test]
fn the_joining_machine_checks_the_pairing_act_against_what_it_answered() {
    let mut w = World::start_a();
    let link = w.show(1, Reach::Vault, None, None);
    let offer = link.offer();
    let (key, reply) = w.answer(&link);
    let redeemed = redeem(&w.store.snapshot(), w.home, &reply).unwrap();
    let act = w.owner_act(redeemed.acts[0].clone());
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
    w.approve(ActDraft::of(KIND_REMOVED, &Removal { machine: laptop, reason: RemovalReason::ByOwner }));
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
    let bad = w.owner_act(ActDraft { kind: KIND_PROFILE, payload: vec![0xff, 0xff] });
    assert_eq!(word(w.fold(&bad)), words::PAYLOAD_UNREADABLE);
    let other = w.owner_act(ActDraft { kind: Name::new("grant.act.give"), payload: vec![] });
    assert_eq!(word(w.fold(&other)), words::NOT_MACHINE_KIND);
    assert_eq!(w.part, before);
}

#[test]
fn naming_by_a_member_requires_an_opening_and_their_own_key_without_a_frame_actor() {
    let mut w = World::start_a();
    let (member, key) = w.member(b"member", PersonKind::Human);
    let named = NameSet { machine: w.home, name: DisplayName::try_from("  desk ".to_owned()).unwrap() };
    let act = w.sign_next(&key, ActDraft::of(KIND_NAME_SET, &named));
    let mut body = act.body.clone();
    body.actor = Some(member.0);
    let framed = SignedAct::sign(body, &w.ks, &key).unwrap();
    let by_machine = w.sign_next(&w.home_key.clone(), ActDraft::of(KIND_NAME_SET, &named));
    let opened = |h: &mut Handed| h.name_set_opened = true;
    let before = w.part.clone();
    assert_eq!(word(w.fold(&act)), words::NOT_AN_OWNER);
    for denied in [&framed, &by_machine] {
        assert_eq!(word(w.fold_with(denied, opened)), words::NOT_AN_OWNER);
    }
    assert_eq!(w.part, before);
    w.fold_with(&act, opened).unwrap();
    assert_eq!(w.part.display_name(&w.home), Some("desk"));
}
