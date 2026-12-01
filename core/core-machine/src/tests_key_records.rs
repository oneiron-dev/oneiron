//! A recipient's key is a signed record, one per algorithm (the encryption switch, piece 6): the
//! refusals of the swap drill's rule R3, the window, the retirement, the trust path of each kind
//! of recipient, and one set of records in every order of folding.

use crate::acts::*;
use crate::pairing::receiving_key_draft;
use crate::tests::{PLAIN, World, word};
use crate::*;
use core_base::register::{Name, Refusal, WORD_NO_SUCH_MOVE};
use core_grant::Reach;
use core_people::{ActDraft, PersonKind, Rooting};
use core_secret::{AlgorithmId, Keystore};
use core_vault::{ActId, Ancestry, SignedAct, VaultId};
use std::collections::BTreeSet;

/// A made-up id of a third part: Machine knows no algorithm by its id.
pub(crate) const THIRD_PART: AlgorithmId = AlgorithmId(0x0901);

pub(crate) fn kept() -> Name {
    Name::new("test.kept_for_years")
}

pub(crate) fn escrow() -> Recipient {
    Recipient { role: RecipientRole::Escrow, id: MachineId::of(&[b"the escrow holder"]).0 }
}

pub(crate) fn stated(w: &World, recipient: Recipient, algorithm: AlgorithmId, generation: u64, key: &[u8]) -> KeyStated {
    KeyStated { vault: w.vault, recipient, purpose: kept(), algorithm, material: KeyMaterial::Bytes(key.to_vec()), generation }
}

/// Folds with the inventory's answer handed in at the act's parents: the records a live capsule names.
pub(crate) fn fold_with_live(w: &mut World, act: &SignedAct, named: &[KeyRecordId]) -> Result<(), Refusal> {
    let ancestry = w.ancestry_with(act);
    let live = LiveCapsules { at: act.body.parents.iter().copied().collect(), records: named.iter().copied().collect() };
    let h = Handed { live_capsules: Some(&live), signer_acts_as_owner: w.acts_as_owner(act), ..Handed::new(w.rooting, &w.people, &w.grants, &ancestry) };
    fold_act(&mut w.part, act, &h)?;
    w.seen(act);
    Ok(())
}

pub(crate) fn state(w: &World, record: &KeyStated) -> KeyRecordState {
    w.part.key_record(&record.id()).map(|r| r.state).unwrap_or(KeyRecordState::NotPublished)
}

#[test]
fn the_key_record_life_has_no_faults_and_ends_at_retired() {
    assert!(KEY_RECORD_LIFE.faults(KEY_RECORD_INVARIANTS).is_empty(), "{:?}", KEY_RECORD_LIFE.faults(KEY_RECORD_INVARIANTS));
    assert!(KEY_RECORD_LIFE.rows.iter().all(|row| !row.keeps.is_empty()));
    assert!(KEY_RECORD_LIFE.is_end(KeyRecordState::Retired));
    // No row leads back: a record never returns to staged or to active from a later state.
    let rank = |s: KeyRecordState| [KeyRecordState::NotPublished, KeyRecordState::Staged, KeyRecordState::Active, KeyRecordState::OpeningOnly, KeyRecordState::Retired].iter().position(|x| *x == s);
    assert!(KEY_RECORD_LIFE.rows.iter().all(|row| rank(row.from) < rank(row.to)));
}

/// The check of rule R3: "A record is refused for: a wrong signature; a key from another vault,
/// recipient or purpose; ... a generation that conflicts", and "a staged key is never chosen".
#[test]
fn r3_a_key_record_is_refused_for_a_wrong_signature_another_vault_recipient_purpose_or_algorithm_and_a_conflicting_generation() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let (_, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let first = stated(&w, escrow(), THIRD_PART, 1, b"the escrow holder's key");
    // A wrong signature: bytes changed after signing fail Vault's check of the frame, and a key
    // that is not the recipient's trust path signs nothing that counts.
    let signed = w.sign_next(&owner, key_record_draft(&first));
    let mut changed = signed.clone();
    changed.body.payload = key_record_draft(&stated(&w, escrow(), THIRD_PART, 1, b"another key")).payload;
    assert!(signed.verify() && !changed.verify());
    // Submitted as every act is: Vault's frame checks the signature before any kind's rule is
    // called, and refuses. Machine's rule never sees the act, and no record is there.
    assert_eq!(word(core_vault::fold_frame(&mut core_vault::VaultPart::made(), &changed)), core_vault::words::BAD_SIGNATURE);
    assert!(w.part.key_records_of(&escrow()).is_empty());
    let by_a_machine = w.sign_next(&laptop_key, key_record_draft(&first));
    assert_eq!(word(w.fold(&by_a_machine, PLAIN)), words::KEY_SIGNER_NOT_ON_TRUST_PATH);
    // Another vault.
    let elsewhere = KeyStated { vault: VaultId::of(&[b"another vault"]), ..first.clone() };
    let a = w.sign_next(&owner, key_record_draft(&elsewhere));
    assert_eq!(word(w.fold(&a, PLAIN)), words::KEY_RECORD_OTHER_VAULT);
    // The record counts: it is staged, and a staged key is never chosen.
    w.fold(&signed, PLAIN).unwrap();
    assert_eq!(state(&w, &first), KeyRecordState::Staged);
    assert_eq!(w.part.active_key_record(&escrow(), &kept(), THIRD_PART), None);
    // A generation that conflicts: another key at the same generation, the same one again, a lower one.
    let second_claim = w.sign_next(&owner, key_record_draft(&stated(&w, escrow(), THIRD_PART, 1, b"another key")));
    assert_eq!(word(w.fold(&second_claim, PLAIN)), words::KEY_GENERATION_CONFLICT);
    let again = w.sign_next(&owner, key_record_draft(&first));
    assert_eq!(word(w.fold(&again, PLAIN)), words::KEY_GENERATION_NOT_HIGHER);
    let zero = w.sign_next(&owner, key_record_draft(&stated(&w, escrow(), THIRD_PART, 0, b"a key")));
    assert_eq!(word(w.fold(&zero, PLAIN)), words::KEY_GENERATION_NOT_HIGHER);
    let unknown = w.sign_next(&owner, key_activation_draft(stated(&w, escrow(), THIRD_PART, 7, b"never published").id()));
    assert_eq!(word(w.fold(&unknown, PLAIN)), words::UNKNOWN_KEY_RECORD);
    // An act of another vault moves no record of this one.
    let here = std::mem::replace(&mut w.vault, VaultId::of(&[b"another vault"]));
    let from_elsewhere = w.sign_next(&owner, key_activation_draft(first.id()));
    w.vault = here;
    assert_eq!(word(w.fold(&from_elsewhere, PLAIN)), words::KEY_RECORD_OTHER_VAULT);
    // Active, the record is chosen for its own recipient, purpose and algorithm and for no other.
    let active = w.sign_next(&owner, key_activation_draft(first.id()));
    w.fold(&active, PLAIN).unwrap();
    let record = w.part.active_key_record(&escrow(), &kept(), THIRD_PART).unwrap();
    assert_eq!((record.state, record.authorised_by, &record.stated), (KeyRecordState::Active, signed.id(), &first));
    let other = Recipient { role: RecipientRole::OutsideIntake, id: escrow().id };
    assert_eq!(w.part.active_key_record(&other, &kept(), THIRD_PART), None);
    assert_eq!(w.part.active_key_record(&escrow(), &Name::new("test.between_machines"), THIRD_PART), None, "a record of another purpose");
    assert_eq!(w.part.active_key_record(&escrow(), &kept(), AlgorithmId::X25519), None);
    record.answers(&w.vault, &escrow(), &kept(), THIRD_PART).unwrap();
    assert_eq!(word(record.answers(&VaultId::of(&[b"another vault"]), &escrow(), &kept(), THIRD_PART)), words::KEY_RECORD_OTHER_VAULT);
    assert_eq!(word(record.answers(&w.vault, &other, &kept(), THIRD_PART)), words::KEY_RECORD_OTHER_RECIPIENT);
    assert_eq!(word(record.answers(&w.vault, &escrow(), &Name::new("test.between_machines"), THIRD_PART)), words::KEY_RECORD_OTHER_PURPOSE);
    assert_eq!(word(record.answers(&w.vault, &escrow(), &kept(), AlgorithmId::X25519)), words::KEY_RECORD_OTHER_ALGORITHM);
    assert_eq!(record.reference()[..], record.id.0.as_bytes()[..16]);
    // A large key travels as its length and digest: only the bytes it binds are that key.
    let large = KeyMaterial::Digest { length: 3, digest: core_base::fingerprint::file_hash(b"key") };
    assert!(large.is_of(b"key") && !large.is_of(b"kex") && !large.is_of(b"keys"));
}

/// The rule "a machine joins once" as generations, and the window: the key a machine stated is
/// generation 1 of X25519 and of ML-KEM-1024; a new key is a higher generation, staged until it is
/// made active, and then the older one only opens.
#[test]
fn during_a_window_a_recipient_holds_an_active_generation_and_an_older_one_that_only_opens() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let me = Recipient::machine(laptop);
    let key = Keystore::in_memory().receiving_key().unwrap();
    let said = w.sign_next(&laptop_key, receiving_key_draft(laptop, key.clone()));
    w.fold(&said, PLAIN).unwrap();
    // Generation 1 of both parts, made active by the act that stated the key; together they are its bytes.
    let first = w.part.key_records_of(&me);
    assert_eq!(first.iter().map(|r| r.stated.algorithm).collect::<Vec<_>>(), vec![AlgorithmId::X25519, AlgorithmId::ML_KEM_1024]);
    assert!(first.iter().all(|r| r.stated.generation == 1 && r.state == KeyRecordState::Active && r.authorised_by == said.id() && r.stated.vault == w.vault));
    let bytes = |r: &KeyRecord| match &r.stated.material {
        KeyMaterial::Bytes(b) => b.clone(),
        KeyMaterial::Digest { .. } => Vec::new(),
    };
    assert_eq!([bytes(&first[1]), bytes(&first[0])].concat(), key.as_bytes());
    let old = w.part.active_key_record(&me, &PURPOSE_RECEIVES_SEALED, AlgorithmId::ML_KEM_1024).unwrap();
    // Staged: the machine publishes generation 2 of one part. Nothing a sender takes has changed.
    let next = KeyStated { purpose: PURPOSE_RECEIVES_SEALED, ..stated(&w, me, AlgorithmId::ML_KEM_1024, 2, b"a new ML-KEM-1024 key") };
    let by_owner = w.sign_next(&owner, key_record_draft(&next));
    assert_eq!(word(w.fold(&by_owner, PLAIN)), words::KEY_SIGNER_NOT_ON_TRUST_PATH, "the Owner does not say which key a machine receives with");
    let staged = w.sign_next(&laptop_key, key_record_draft(&next));
    w.fold(&staged, PLAIN).unwrap();
    assert_eq!(state(&w, &next), KeyRecordState::Staged);
    assert_eq!(w.part.active_key_record(&me, &PURPOSE_RECEIVES_SEALED, AlgorithmId::ML_KEM_1024), Some(old.clone()), "the active record, not the newest");
    assert_eq!(w.part.receiving_key(&laptop), Some(&key));
    // A machine's key is replaced only on the Owner's yes: its own key does not make a successor active.
    let by_itself = w.sign_next(&laptop_key, key_activation_draft(next.id()));
    assert_eq!(word(w.fold(&by_itself, PLAIN)), words::KEY_SIGNER_NOT_ON_TRUST_PATH);
    // The window: generation 2 is active, generation 1 only opens; the other part is untouched.
    let open = w.sign_next(&owner, key_activation_draft(next.id()));
    w.fold(&open, PLAIN).unwrap();
    let chosen = w.part.active_key_record(&me, &PURPOSE_RECEIVES_SEALED, AlgorithmId::ML_KEM_1024).unwrap();
    assert_eq!((chosen.id, chosen.state), (next.id(), KeyRecordState::Active));
    let older = w.part.key_record(&old.id).unwrap();
    assert_eq!(older.state, KeyRecordState::OpeningOnly);
    assert!(older.opens(&LiveCapsules::default()) && chosen.opens(&LiveCapsules::default()));
    assert_eq!(w.part.active_key_record(&me, &PURPOSE_RECEIVES_SEALED, AlgorithmId::X25519).map(|r| r.stated.generation), Some(1));
    assert_eq!(w.part.receiving_key(&laptop), None, "the stated key is no longer what a sender takes as one key");
    // The older generation does not come back, and an active record is not made active again.
    let back = w.sign_next(&owner, key_activation_draft(old.id));
    assert_eq!(word(w.fold(&back, PLAIN)), words::KEY_RECORD_NOT_STAGED);
    let restated = w.sign_next(&laptop_key, receiving_key_draft(laptop, key));
    assert_eq!(word(w.fold(&restated, PLAIN)), words::KNOWN_KEY);
    let lower = KeyStated { purpose: PURPOSE_RECEIVES_SEALED, ..stated(&w, me, AlgorithmId::ML_KEM_1024, 2, b"one more key") };
    let a = w.sign_next(&laptop_key, key_record_draft(&lower));
    assert_eq!(word(w.fold(&a, PLAIN)), words::KEY_GENERATION_CONFLICT);
    // A removed machine is sealed nothing, whatever its records say.
    let end = w.sign_next(&owner, ActDraft::of(KIND_REMOVED, &Removal { machine: laptop, reason: RemovalReason::ByOwner }));
    w.fold(&end, PLAIN).unwrap();
    assert_eq!(w.part.active_key_record(&me, &PURPOSE_RECEIVES_SEALED, AlgorithmId::ML_KEM_1024), None);
    assert_eq!(w.part.key_record(&next.id()).map(|r| r.state), Some(KeyRecordState::Active), "the record is kept for what was sealed to it");
}

#[test]
fn retiring_a_record_that_a_live_capsule_still_names_is_refused() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let (one, two) = (stated(&w, escrow(), THIRD_PART, 1, b"key one"), stated(&w, escrow(), THIRD_PART, 2, b"key two"));
    for draft in [key_record_draft(&one), key_activation_draft(one.id()), key_record_draft(&two), key_activation_draft(two.id())] {
        let a = w.sign_next(&owner, draft);
        w.fold(&a, PLAIN).unwrap();
    }
    assert_eq!((state(&w, &one), state(&w, &two)), (KeyRecordState::OpeningOnly, KeyRecordState::Active));
    // A live capsule names it; nothing was handed in; the answer was judged at other parents.
    let retire = w.sign_next(&owner, key_retirement_draft(one.id()));
    assert_eq!(word(fold_with_live(&mut w, &retire, &[one.id()])), words::KEY_RECORD_NAMED_BY_LIVE_CAPSULE);
    assert_eq!(word(w.fold(&retire, PLAIN)), words::KEY_RECORD_INVENTORY_NOT_HANDED, "nobody looked: the refusal does not say a capsule names it");
    let ancestry = w.ancestry_with(&retire);
    let elsewhere = LiveCapsules::default();
    let h = Handed { live_capsules: Some(&elsewhere), signer_acts_as_owner: true, ..Handed::new(w.rooting, &w.people, &w.grants, &ancestry) };
    assert_eq!(word(fold_act(&mut w.part, &retire, &h)), words::KEY_RECORD_INVENTORY_NOT_HANDED);
    assert_eq!(state(&w, &one), KeyRecordState::OpeningOnly);
    // Wrapped again and proven: no live capsule names it, and it is retired. It opens nothing more.
    fold_with_live(&mut w, &retire, &[two.id()]).unwrap();
    let gone = w.part.key_record(&one.id()).unwrap();
    assert!(gone.state == KeyRecordState::Retired && !gone.opens(&LiveCapsules::default()));
    assert_eq!(w.part.active_key_record(&escrow(), &kept(), THIRD_PART).map(|r| r.id), Some(two.id()));
    let back = w.sign_next(&owner, key_activation_draft(one.id()));
    assert_eq!(word(w.fold(&back, PLAIN)), words::KEY_RECORD_NOT_STAGED);
    // R3: "a revoked predecessor presented again" is refused.
    let again = w.sign_next(&owner, key_record_draft(&one));
    assert_eq!(word(w.fold(&again, PLAIN)), words::KEY_GENERATION_NOT_HIGHER);
    // An algorithm that is withdrawn (the drill, step 7b): its active record has no successor and
    // is retired only after the last capsule that names it was wrapped again; "an earlier
    // retirement is refused". Then nothing is chosen, and the retired generation 1 does not return.
    let withdraw = w.sign_next(&owner, key_retirement_draft(two.id()));
    assert_eq!(word(fold_with_live(&mut w, &withdraw, &[two.id()])), words::KEY_RECORD_NAMED_BY_LIVE_CAPSULE);
    assert_eq!(state(&w, &two), KeyRecordState::Active);
    fold_with_live(&mut w, &withdraw, &[]).unwrap();
    assert_eq!((state(&w, &one), state(&w, &two)), (KeyRecordState::Retired, KeyRecordState::Retired));
    assert_eq!(w.part.active_key_record(&escrow(), &kept(), THIRD_PART), None);
    // A staging taken back is never chosen afterwards, and making it active changes nothing.
    let three = stated(&w, escrow(), THIRD_PART, 3, b"key three");
    for draft in [key_record_draft(&three), key_retirement_draft(three.id())] {
        let a = w.sign_next(&owner, draft);
        fold_with_live(&mut w, &a, &[]).unwrap();
    }
    let late = w.sign_next(&owner, key_activation_draft(three.id()));
    assert_eq!(word(w.fold(&late, PLAIN)), words::KEY_RECORD_NOT_STAGED);
    assert_eq!(w.part.active_key_record(&escrow(), &kept(), THIRD_PART), None);
}

/// The trust path of each kind of recipient: who binds key bytes, and who makes a record active.
#[test]
fn a_key_record_is_signed_by_the_trust_path_of_its_recipients_kind() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let home_key = w.home_key.clone();
    let (_, member_key) = w.member(b"a member", PersonKind::Human);
    let root = w.public(&owner).id();
    let refused = |w: &mut World, key, record: &KeyStated| {
        let a = w.sign_next(key, key_record_draft(record));
        word(w.fold(&a, PLAIN))
    };
    // The recovery root: the key that roots the vault signs the record of its own id.
    let recovery = stated(&w, Recipient { role: RecipientRole::RecoveryRoot, id: root }, THIRD_PART, 1, b"a recovery key");
    assert_eq!(refused(&mut w, &home_key, &recovery), words::KEY_SIGNER_NOT_ON_TRUST_PATH);
    let not_the_root = stated(&w, Recipient { role: RecipientRole::RecoveryRoot, id: escrow().id }, THIRD_PART, 1, b"a recovery key");
    assert_eq!(refused(&mut w, &owner, &not_the_root), words::KEY_SIGNER_NOT_ON_TRUST_PATH);
    let a = w.sign_next(&owner, key_record_draft(&recovery));
    w.fold(&a, PLAIN).unwrap();
    // The host's key: no such recipient on a vault the owner roots.
    let host_here = stated(&w, Recipient { role: RecipientRole::HostKey, id: root }, THIRD_PART, 1, b"a host key");
    assert_eq!(refused(&mut w, &owner, &host_here), words::KEY_SIGNER_NOT_ON_TRUST_PATH);
    // An escrow holder and an outside key: an Owner signs; a member and a machine do not.
    for role in [RecipientRole::Escrow, RecipientRole::OutsideIntake] {
        let record = stated(&w, Recipient { role, id: escrow().id }, THIRD_PART, 1, b"a key handed over");
        assert_eq!(refused(&mut w, &member_key, &record), words::KEY_SIGNER_NOT_ON_TRUST_PATH);
        assert_eq!(refused(&mut w, &home_key, &record), words::KEY_SIGNER_NOT_ON_TRUST_PATH);
        let a = w.sign_next(&owner, key_record_draft(&record));
        w.fold(&a, PLAIN).unwrap();
        // Making it active is an Owner's too, never a member's.
        let by_member = w.sign_next(&member_key, key_activation_draft(record.id()));
        assert_eq!(word(w.fold(&by_member, PLAIN)), words::KEY_SIGNER_NOT_ON_TRUST_PATH);
    }
    // A machine: its own signing key binds its key; a machine that is not in the vault has no record.
    let home = Recipient::machine(w.home);
    let own = stated(&w, home, THIRD_PART, 1, b"the home machine's key");
    assert_eq!(refused(&mut w, &owner, &own), words::KEY_SIGNER_NOT_ON_TRUST_PATH);
    let nobody = stated(&w, Recipient::machine(MachineId::of(&[b"nobody"])), THIRD_PART, 1, b"a key");
    assert_eq!(refused(&mut w, &home_key, &nobody), words::UNKNOWN_MACHINE);
    let a = w.sign_next(&home_key, key_record_draft(&own));
    w.fold(&a, PLAIN).unwrap();
    let a = w.sign_next(&home_key, key_activation_draft(own.id()));
    w.fold(&a, PLAIN).unwrap();
    assert_eq!(state(&w, &own), KeyRecordState::Active);

    // On a vault our host roots, the host's key signs the record of its own id.
    let mut ks = Keystore::in_memory();
    let owner_key = ks.generate();
    let host = ks.generate();
    let host_pub = ks.public(&host).unwrap();
    let mut hosted = World::with(ks, owner_key.clone(), Rooting::Hosted { host: host_pub }, MachineClass::Hosted);
    let held = stated(&hosted, Recipient { role: RecipientRole::HostKey, id: host_pub.id() }, THIRD_PART, 1, b"the host's key");
    assert_eq!(refused(&mut hosted, &owner_key, &held), words::KEY_SIGNER_NOT_ON_TRUST_PATH);
    let a = hosted.sign_next(&host, key_record_draft(&held));
    hosted.fold(&a, PLAIN).unwrap();
    assert_eq!(state(&hosted, &held), KeyRecordState::Staged);
}

/// Every order of `n` things.
fn orders(n: usize) -> Vec<Vec<usize>> {
    if n == 0 {
        return vec![Vec::new()];
    }
    let shorter = orders(n - 1);
    (0..n).flat_map(|at| shorter.iter().map(move |o| [&o[..at], &[n - 1], &o[at..]].concat())).collect()
}

/// Folds `acts` over the world's part in every order that keeps an act after its parents, with the
/// inventory's answer "no live capsule" at each act's parents. Gives the one part, the acts refused
/// and the number of orders folded. No act is ever refused by the life table: the table has a row
/// for every change the facts can make, or an act would count in one order and not in another.
pub(crate) fn fold_in_every_order(w: &World, acts: &[&SignedAct]) -> (MachinePart, BTreeSet<usize>, usize) {
    let all = Ancestry::of(w.acts.iter().chain(acts.iter().copied()));
    let mut ends: Vec<(MachinePart, BTreeSet<usize>)> = Vec::new();
    for order in orders(acts.len()) {
        let parents_first = order.iter().enumerate().all(|(at, i)| {
            let earlier: BTreeSet<_> = order[..at].iter().map(|j| acts[*j].id()).collect();
            acts[*i].body.parents.iter().all(|p| earlier.contains(p) || !acts.iter().any(|a| a.id() == *p))
        });
        if !parents_first {
            continue;
        }
        let mut part = w.part.clone();
        let mut refused = BTreeSet::new();
        for i in order {
            let live = LiveCapsules { at: acts[i].body.parents.iter().copied().collect(), records: BTreeSet::new() };
            let h = Handed { live_capsules: Some(&live), signer_acts_as_owner: w.acts_as_owner(acts[i]), ..Handed::new(w.rooting, &w.people, &w.grants, &all) };
            if let Err(r) = fold_act(&mut part, acts[i], &h) {
                assert_ne!(r.word, WORD_NO_SUCH_MOVE, "{r:?}");
                refused.insert(i);
            }
        }
        ends.push((part, refused));
    }
    assert!(ends.windows(2).all(|e| e[0] == e[1]), "one part and one set of refused acts in every order");
    let orders = ends.len();
    let (part, refused) = ends.swap_remove(0);
    (part, refused, orders)
}

#[test]
fn two_machines_fold_the_same_acts_in_every_order_to_the_same_records() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let second = w.second_owner_key();
    let one = stated(&w, escrow(), THIRD_PART, 1, b"key one");
    for draft in [key_record_draft(&one), key_activation_draft(one.id())] {
        let a = w.sign_next(&owner, draft);
        w.fold(&a, PLAIN).unwrap();
    }
    let base = w.head.unwrap();
    // Two owner machines act apart, each with a key of the Owner's own: each states a different key
    // of generation 2, one makes its own active and retires generation 1; the other, having seen
    // both claims, tries to make its own claim of generation 2 active, then states generation 3
    // and makes it active. Every act has its signer's last act among its ancestors, so a stored
    // log can hold these acts in each of these orders (Vault refuses an act off its signer's chain).
    let (two, also_two, three) = (stated(&w, escrow(), THIRD_PART, 2, b"key two"), stated(&w, escrow(), THIRD_PART, 2, b"another key two"), stated(&w, escrow(), THIRD_PART, 3, b"key three"));
    let claim = w.sign(&owner, key_record_draft(&two), vec![base], 20);
    let other_claim = w.sign(&second, key_record_draft(&also_two), vec![base], 20);
    let open = w.sign(&owner, key_activation_draft(two.id()), vec![claim.id()], 21);
    let retire = w.sign(&owner, key_retirement_draft(one.id()), vec![open.id()], 22);
    let open_conflicted = w.sign(&second, key_activation_draft(also_two.id()), vec![claim.id(), other_claim.id()], 22);
    let settle = w.sign(&second, key_record_draft(&three), vec![open_conflicted.id()], 23);
    let open_three = w.sign(&second, key_activation_draft(three.id()), vec![settle.id()], 24);
    let (part, refused, orders) = fold_in_every_order(&w, &[&claim, &other_claim, &open, &retire, &settle, &open_three, &open_conflicted]);
    assert_eq!(orders, 25, "the orders that keep each act after its parents");
    assert_eq!(refused, BTreeSet::from([6]), "only the act that saw two records of one generation is refused");
    let states: Vec<_> = [&one, &two, &also_two, &three].iter().map(|r| part.key_record(&r.id()).unwrap().state).collect();
    assert_eq!(states, vec![KeyRecordState::Retired, KeyRecordState::OpeningOnly, KeyRecordState::Staged, KeyRecordState::Active]);
    assert_eq!(part.active_key_record(&escrow(), &kept(), THIRD_PART).map(|r| r.id), Some(three.id()));

    // Without the settling generation, two records of one generation leave no active record: the
    // one made active only opens, and generation 1 does not come back.
    let (part, refused, _) = fold_in_every_order(&w, &[&claim, &other_claim, &open]);
    assert!(refused.is_empty());
    assert_eq!(part.active_key_record(&escrow(), &kept(), THIRD_PART), None);
    assert_eq!(part.key_record(&two.id()).unwrap().state, KeyRecordState::OpeningOnly);
    assert_eq!(part.key_record(&one.id()).unwrap().state, KeyRecordState::OpeningOnly);

    // Two staged generations made active apart: the higher one is active whichever arrives first,
    // the lower one only opens (something may be sealed to it) and is retired like any other.
    // A proof of the fold alone: one key signs acts apart here (the two retirements, the late
    // activation), and no stored log can hold that order, since Vault refuses an act off its
    // signer's chain.
    let (lower, higher) = (stated(&w, escrow(), AlgorithmId::X25519, 1, b"the lower key"), stated(&w, escrow(), AlgorithmId::X25519, 2, b"the higher key"));
    for draft in [key_record_draft(&lower), key_record_draft(&higher)] {
        let a = w.sign_next(&owner, draft);
        w.fold(&a, PLAIN).unwrap();
    }
    let base = w.head.unwrap();
    let open_lower = w.sign(&owner, key_activation_draft(lower.id()), vec![base], 40);
    let open_higher = w.sign(&second, key_activation_draft(higher.id()), vec![base], 40);
    let retire_lower = w.sign(&owner, key_retirement_draft(lower.id()), vec![open_lower.id(), open_higher.id()], 41);
    let retire_alone = w.sign(&owner, key_retirement_draft(lower.id()), vec![open_lower.id()], 41);
    let back_to_lower = w.sign(&owner, key_activation_draft(lower.id()), vec![open_higher.id()], 41);
    let (part, refused, _) = fold_in_every_order(&w, &[&open_lower, &open_higher, &retire_lower, &retire_alone, &back_to_lower]);
    assert_eq!(refused, BTreeSet::from([4]), "an act that saw the higher generation active does not bring the lower one in");
    assert_eq!(part.key_record(&lower.id()).unwrap().state, KeyRecordState::Retired);
    assert_eq!(part.active_key_record(&escrow(), &kept(), AlgorithmId::X25519).map(|r| r.id), Some(higher.id()));
    let (part, _, _) = fold_in_every_order(&w, &[&open_lower, &open_higher]);
    assert_eq!(part.key_record(&lower.id()).unwrap().state, KeyRecordState::OpeningOnly);

    // A machine that states two receiving keys apart: two records of generation 1, in either order.
    // A proof of the fold alone, as above: one machine's key signs both, and no stored log can
    // hold that order (Vault refuses an act off its signer's chain).
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let base = w.head.unwrap();
    let keys = [Keystore::in_memory().receiving_key().unwrap(), Keystore::in_memory().receiving_key().unwrap()];
    let said = keys.clone().map(|key| w.sign(&laptop_key, receiving_key_draft(laptop, key), vec![base], 30));
    let (part, refused, _) = fold_in_every_order(&w, &[&said[0], &said[1]]);
    assert!(refused.is_empty());
    assert_eq!(part.receiving_key(&laptop), None);
    assert_eq!(part.active_key_record(&Recipient::machine(laptop), &PURPOSE_RECEIVES_SEALED, AlgorithmId::X25519), None);
    assert_eq!(part.key_records_of(&Recipient::machine(laptop)).len(), 4);
}

/// KR-5 and KR-1 over drawn logs: six acts on one slot (a record of generation 2 or 3 with one of
/// two keys is published; a record named before is made active or retired), each written on a
/// drawn set of the acts before it, most of them in one log and half of them in the next. Every
/// order that keeps an act after its parents gives one part, and at most one record is active.
/// The draw is fixed, and the run must have met each side: two records of one generation, a
/// record that only opens, a retirement that counted, and logs with several orders.
/// A proof of the fold alone: one key signs every act, many of them apart, and no stored log can
/// hold such an order (Vault refuses an act off its signer's chain); the fold must give one part
/// whatever it is handed.
#[test]
fn drawn_logs_of_key_record_acts_give_one_set_of_records_in_every_order() {
    let (mut conflicts, mut only_opens, mut retirements, mut several_orders) = (0, 0, 0, 0);
    for seed in 1..=100u64 {
        let mut w = World::start_a();
        let owner = w.owner_key.clone();
        let mut named = vec![stated(&w, escrow(), THIRD_PART, 1, b"one key")];
        for draft in [key_record_draft(&named[0]), key_activation_draft(named[0].id())] {
            let a = w.sign_next(&owner, draft);
            w.fold(&a, PLAIN).unwrap();
        }
        let base = w.head.unwrap();
        let mut next = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut draw = |n: u64| {
            next ^= next << 13;
            next ^= next >> 7;
            next ^= next << 17;
            (next >> 11) % n
        };
        let sees_one_in = if seed % 2 == 0 { 2 } else { 8 };
        let mut acts: Vec<SignedAct> = Vec::new();
        for _ in 0..6 {
            let pick = named[draw(named.len() as u64) as usize].id();
            let draft = match draw(3) {
                0 => {
                    named.push(stated(&w, escrow(), THIRD_PART, 2 + draw(3) / 2, if draw(2) == 0 { b"one key" } else { b"another key" }));
                    key_record_draft(&named[named.len() - 1])
                }
                1 => key_activation_draft(pick),
                _ => key_retirement_draft(pick),
            };
            let mut parents: Vec<ActId> = acts.iter().filter(|_| draw(sees_one_in) != 0).map(|a| a.id()).collect();
            if parents.is_empty() {
                parents.push(base);
            }
            acts.push(w.sign(&owner, draft, parents, 50));
        }
        let (part, _, orders) = fold_in_every_order(&w, &acts.iter().collect::<Vec<_>>());
        let records = part.key_records_of(&escrow());
        assert!(records.iter().filter(|r| r.state == KeyRecordState::Active).count() <= 1, "KR-1 in the log of seed {seed}");
        let generations: BTreeSet<u64> = records.iter().map(|r| r.stated.generation).collect();
        conflicts += usize::from(generations.len() < records.len());
        only_opens += usize::from(records.iter().any(|r| r.state == KeyRecordState::OpeningOnly));
        retirements += usize::from(records.iter().any(|r| r.state == KeyRecordState::Retired));
        several_orders += usize::from(orders > 1);
    }
    assert!(conflicts > 2 && only_opens > 2 && retirements > 2 && several_orders > 2, "{conflicts} {only_opens} {retirements} {several_orders}");
}
