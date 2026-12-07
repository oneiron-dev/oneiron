//! Tests of the core wave: the one name of a machine (card T26, MA-6), a removal as an end that
//! reaches every act it had not seen (card T2, VA-11, RP-14), People's one answer of whom a signer
//! proves (card T23), the two rows in the stored form, and the two Settings' marks.

use crate::acts::*;
use crate::pairing::*;
use crate::rows::*;
use crate::settings::*;
use crate::tests::{PLAIN, World, place, word};
use crate::*;
use core_grant::Reach;
use core_people::ActDraft;
use core_rows::scope::Moment;
use core_rows::store::{RowKey, View};
use core_secret::ReceivingKey;
use core_vault::{Ancestry, SignedAct};
use std::collections::BTreeSet;

/// A receiving key of a keystore of its own: each call gives another machine's.
fn receiving_key() -> ReceivingKey {
    core_secret::Keystore::in_memory().receiving_key().unwrap()
}

fn removal(machine: MachineId, reason: RemovalReason) -> ActDraft {
    ActDraft::of(KIND_REMOVED, &Removal { machine, reason })
}

/// Folds Machine's acts of the world's log again from nothing, then `more`, with these ends held
/// as proved from the start (the Gate's second pass of card T2). Gives the part and how many acts
/// counted for nothing.
fn fold_again(w: &World, held: &[(MachineId, &SignedAct)], more: &[&SignedAct]) -> (MachinePart, usize) {
    let all = Ancestry::of(w.acts.iter().chain(more.iter().copied()));
    let h = Handed::new(w.rooting, &w.people, &w.grants, &all);
    let mut part = MachinePart::default();
    for (machine, end) in held {
        part.hold_end(*machine, end.id());
    }
    let machines = w.acts.iter().chain(more.iter().copied()).filter(|a| ACT_KINDS.contains(&a.body.kind));
    let refused = machines.filter(|a| fold_act(&mut part, a, &h).is_err()).count();
    (part, refused)
}

/// Old-fix property MA7 (brief 12): a machine is this installation's own only by its key.
#[test]
fn a_vault_used_before_its_rooting_keeps_one_machine_name() {
    let w = World::start_a();
    let key = w.public(&w.home_key);
    // Before the rooting: the one machine is named by the signing key its keystore holds.
    let before = MachinePart::one_machine_of_key(&key);
    let name = before.the_one_machine().unwrap();
    assert_eq!(name, MachineId::of_key(&key));
    assert!(before.is_in(&name) && this_one_machine(&before, &name) && before.home() == Some(name));
    assert_eq!(before.machine_of_key(&key), Some(name), "one key names one machine, with a root or without");
    // The rooting signs the profile of that same name: what a line's issuer or a try's machine
    // named before is still in after.
    let first = w.acts.iter().find(|a| a.body.kind == KIND_FIRST_MACHINE).unwrap();
    let all = Ancestry::of(w.acts.iter());
    let h = Handed::new(w.rooting, &w.people, &w.grants, &all);
    let mut rooted = before.clone();
    fold_act(&mut rooted, first, &h).unwrap();
    assert!(rooted.the_one_machine().is_none() && rooted.is_in(&name));
    assert_eq!(rooted.record(&name).map(|r| r.key), Some(key));
    // A rooting that names another key for this machine counts for nothing here.
    let mut ks = core_secret::Keystore::in_memory();
    let other_key = ks.generate();
    let other = ks.public(&other_key).unwrap();
    let mut elsewhere = MachinePart::one_machine_of_key(&other);
    assert_eq!(word(fold_act(&mut elsewhere, first, &h)), words::NOT_THE_ONE_MACHINE);
    assert_eq!(elsewhere, MachinePart::one_machine_of_key(&other), "a refused act leaves the part as it was");
}

#[test]
fn a_removal_reaches_an_act_it_had_not_seen_in_both_orders_and_spares_one_it_saw() {
    let mut w = World::start_a();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    // The laptop says what it is (carried, so held); the Owner's removal is written after it.
    let seen = w.sign_next(&laptop_key, World::profile(laptop, w.owner, MachineClass::Work, 1));
    w.fold(&seen, PLAIN).unwrap();
    let base = w.head.unwrap();
    let end = w.sign(&w.owner_key.clone(), removal(laptop, RemovalReason::ByOwner), vec![base], 20);
    // Of the same moment, on the laptop: an act its remover had not seen.
    let unseen = w.sign(&laptop_key, World::profile(laptop, w.owner, MachineClass::Yours, 2), vec![base], 20);
    assert_eq!(ends(&end), Some(laptop));
    assert_eq!(ends(&unseen), None);

    let (act_first, refused_one) = fold_again(&w, &[(laptop, &end)], &[&unseen, &end]);
    let (end_first, refused_two) = fold_again(&w, &[(laptop, &end)], &[&end, &unseen]);
    assert_eq!((refused_one, refused_two), (1, 1), "the act of the same moment counts for nothing in both orders");
    assert_eq!(act_first, end_first, "one part in either order");
    let answers: Vec<_> = act_first.answers(&laptop).iter().map(|a| a.act).collect();
    assert_eq!(answers, vec![seen.id()], "the act the removal had seen keeps its standing; the other left no answer");
    assert_eq!(act_first.state(&laptop), MachineState::Removed);

    let all = Ancestry::of(w.acts.iter().chain([&end, &unseen]));
    assert!(act_first.stood_for(&laptop, &seen.id(), &seen.body.parents, &all));
    assert!(!act_first.stood_for(&laptop, &unseen.id(), &unseen.body.parents, &all));
    // RP-14: a write of the removed machine is taken in only when its remover had seen it.
    let (saw_it, saw_nothing) = (BTreeSet::from([end.id()]), BTreeSet::new());
    assert!(act_first.takes_write_of(&laptop, &saw_it) && !act_first.takes_write_of(&laptop, &saw_nothing));
    assert!(act_first.takes_write_of(&w.home, &saw_nothing), "a machine with no end held loses no write");
    // Its Grants end with it.
    assert_eq!(grants_ended_by_removal(&act_first, &w.grants).len(), 1);
}

#[test]
fn two_ends_of_the_same_moment_both_hold_in_both_orders() {
    let mut w = World::start_a();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let base = w.head.unwrap();
    let by_owner = w.sign(&w.owner_key.clone(), removal(laptop, RemovalReason::ByOwner), vec![base], 20);
    let gave_up = w.sign(&laptop_key, removal(laptop, RemovalReason::GaveUp), vec![base], 20);
    // Each was proved on its own branch (the laptop stood among its own removal's ancestors), so
    // neither is judged again against the other.
    let held = [(laptop, &by_owner), (laptop, &gave_up)];
    let (one, refused_one) = fold_again(&w, &held, &[&by_owner, &gave_up]);
    let (two, refused_two) = fold_again(&w, &held, &[&gave_up, &by_owner]);
    assert_eq!((refused_one, refused_two), (0, 0));
    assert_eq!(one, two);
    assert_eq!(one.ends_held(&laptop).count(), 2);
    // Not proved and not seen: the laptop's own removal, judged in order after the Owner's, is the
    // act of a machine that no longer stood.
    let (_, refused) = fold_again(&w, &[(laptop, &by_owner)], &[&by_owner, &gave_up]);
    assert_eq!(refused, 1);
}

#[test]
fn peoples_answer_says_whom_a_signer_proves_and_a_machines_word_is_never_possession() {
    let mut w = World::start_a();
    let link = w.show(1, Reach::Vault, None, None);
    let key = w.ks.generate();
    let reply = answer_pin(&w.ks, &key, &link.offer()).unwrap();
    let redeemed = redeem(&w.store.snapshot(), w.home, &reply).unwrap();
    let laptop = redeemed.machine;
    let by_owner_key = w.sign_next(&w.owner_key.clone(), redeemed.acts[0].clone());
    let by_home = w.sign_next(&w.home_key.clone(), redeemed.acts[0].clone());
    let all = Ancestry::of(w.acts.iter().chain([&by_owner_key, &by_home]));
    let handed = |proves| Handed { signer_proves: proves, ..Handed::new(w.rooting, &w.people, &w.grants, &all) };
    // People says the signer proves nobody: the key that People's part binds to the Owner is not asked.
    let mut part = w.part.clone();
    assert_eq!(word(fold_act(&mut part, &by_owner_key, &handed(SignerProves::Nobody))), words::NOT_AN_OWNER);
    // People says the home machine's word proves the Owner (a machine that may sign people in).
    assert_eq!(word(fold_act(&mut part, &by_home, &handed(SignerProves::NotAsked))), words::NOT_AN_OWNER);
    fold_act(&mut part, &by_home, &handed(SignerProves::Person(w.owner))).unwrap();
    assert!(part.is_in(&laptop));
    // The laptop's own key says "yours", and People says its sign-in proves the Owner: carried, held.
    let own = w.sign(&key, World::profile(laptop, w.owner, MachineClass::Yours, 1), vec![by_home.id()], 30);
    let all = Ancestry::of(w.acts.iter().chain([&by_home, &own]));
    let h = Handed { signer_proves: SignerProves::Person(w.owner), ..Handed::new(w.rooting, &w.people, &w.grants, &all) };
    fold_act(&mut part, &own, &h).unwrap();
    assert_eq!(part.state(&laptop), MachineState::Held);
    assert_eq!(part.class_in_force(&laptop), None);
}

#[test]
fn the_two_rows_are_written_in_the_stored_form_and_read_by_their_one_reader() {
    let mut w = World::start_a();
    let link = w.show(7, Reach::Vault, None, None);
    let row = w.store.snapshot().get(&RowKey::by_id(TABLE_LINK, link.id.0)).unwrap();
    assert_eq!(row.body[0], core_rows::form::FORM_V1);
    let link_id = link.id;
    assert_eq!(PairingLink::from_row(&row), Ok(link));
    let batch = rewrite_rows(&w.store.snapshot(), &w.part, &place());
    crate::tests::apply(&mut w.wh, batch).unwrap();
    let row = w.store.snapshot().get(&RowKey::by_id(TABLE_MACHINE, w.home.0)).unwrap();
    assert_eq!(row.body[0], core_rows::form::FORM_V1);
    assert_eq!(MachineRow::from_row(&row).ok(), machine_row(&w.part, &w.home));
    // A link row is not a machine row: the strict reader says so, it does not give an absent row.
    let link_row = w.store.snapshot().get(&RowKey::by_id(TABLE_LINK, link_id.0)).unwrap();
    assert!(MachineRow::from_row(&link_row).is_err());
}

/// The home keeps everything (RP-8; CROSS-ARCH-0024 `#my-network`), and the home is the effective one: with no
/// pick, the machine that made the vault (card T26), so its level is not lowered before any pick either (F32).
#[test]
fn the_home_keeps_everything_until_the_home_is_moved() {
    let mut w = World::start_a();
    let setting = core_setting::SettingPart::default();
    assert_eq!(w.part.home_pick(), None, "no pick yet");
    let initial = residence_draft(&w.part, &setting, &w.grants, w.home, ResidenceLevel::Shallow, Moment(1));
    assert_eq!(word(initial), words::HOME_KEEPS_EVERYTHING, "the machine that made the vault is the home with no pick");
    residence_draft(&w.part, &setting, &w.grants, w.home, ResidenceLevel::FullCopy, Moment(1)).unwrap();
    let pick = w.sign_next(&w.owner_key.clone(), ActDraft::of(KIND_HOME_PICKED, &HomePick { machine: w.home }));
    w.fold(&pick, PLAIN).unwrap();
    let lower = residence_draft(&w.part, &setting, &w.grants, w.home, ResidenceLevel::Shallow, Moment(1));
    assert_eq!(word(lower), words::HOME_KEEPS_EVERYTHING);
    residence_draft(&w.part, &setting, &w.grants, w.home, ResidenceLevel::FullCopy, Moment(1)).unwrap();
    // The way through: the Owner moves the home to another machine; the old home's level is then his to lower.
    let yours = Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours });
    let (laptop, _, signed) = w.pair(1, Reach::Vault, yours, None);
    w.fold_grant(&signed[1]).unwrap();
    let moved = w.sign_next(&w.owner_key.clone(), ActDraft::of(KIND_HOME_PICKED, &HomePick { machine: laptop }));
    w.fold(&moved, PLAIN).unwrap();
    residence_draft(&w.part, &setting, &w.grants, w.home, ResidenceLevel::Shallow, Moment(1)).unwrap();
    assert_eq!(word(residence_draft(&w.part, &setting, &w.grants, laptop, ResidenceLevel::Shallow, Moment(1))), words::HOME_KEEPS_EVERYTHING);
}

/// Old-fix property MA1, MA17 (brief 12): each proof is checked with the live machine key, and standing is read from the fold afresh at each call.
#[test]
fn a_machines_statement_is_signed_and_checked_through_one_key_path() {
    let mut w = World::start_a();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let receipt = core_base::fingerprint::Purpose::new("test.machine.receipt");
    let (named, signature) = sign_statement(&w.ks, &laptop_key, receipt, b"the job ended").unwrap();
    assert_eq!(named, laptop, "the signer's name is its key's: a statement cannot name another machine");
    check_statement(&w.part, &laptop, receipt, b"the job ended", &signature).unwrap();
    // Another statement, another purpose, another machine: each fails against the record's key.
    assert_eq!(word(check_statement(&w.part, &laptop, receipt, b"the job failed", &signature)), words::BAD_SIGNATURE);
    assert_eq!(word(check_statement(&w.part, &laptop, PURPOSE_PAIRING_POSSESSION, b"the job ended", &signature)), words::BAD_SIGNATURE);
    assert_eq!(word(check_statement(&w.part, &w.home, receipt, b"the job ended", &signature)), words::BAD_SIGNATURE);
    assert_eq!(word(check_statement(&w.part, &MachineId::of(&[b"nobody"]), receipt, b"the job ended", &signature)), words::UNKNOWN_MACHINE);
    // Checked against the part as it is now: a removed machine states nothing.
    let end = w.sign_next(&w.owner_key.clone(), removal(laptop, RemovalReason::ByOwner));
    w.fold(&end, PLAIN).unwrap();
    assert_eq!(word(check_statement(&w.part, &laptop, receipt, b"the job ended", &signature)), words::REMOVED);
}

#[test]
fn a_machine_states_its_receiving_key_itself_and_it_is_never_replaced() {
    let mut w = World::start_a();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let key = receiving_key();
    // The Owner cannot say which key a machine receives with: the machine's signing key binds it.
    let by_owner = w.sign_next(&w.owner_key.clone(), receiving_key_draft(laptop, key.clone()));
    assert_eq!(word(w.fold(&by_owner, PLAIN)), words::SIGNER_NOT_ALLOWED);
    let stated = w.sign_next(&laptop_key, receiving_key_draft(laptop, key.clone()));
    w.fold(&stated, PLAIN).unwrap();
    assert_eq!(w.part.receiving_key(&laptop), Some(&key), "what a hand-over seals for");
    let other = w.sign_next(&laptop_key, receiving_key_draft(laptop, receiving_key()));
    assert_eq!(word(w.fold(&other, PLAIN)), words::KNOWN_KEY);
    assert_eq!(w.part.receiving_key(&laptop), Some(&key));
    // The rule as generations: the stated key is generation 1 of its two parts' records, which this
    // kind of act never replaces; a new key is a new generation of a record (`tests_key_records`).
    let first = w.part.key_records_of(&Recipient::machine(laptop));
    assert!(first.len() == 2 && first.iter().all(|r| r.stated.generation == 1 && r.state == KeyRecordState::Active));
    // A removed machine is sealed nothing.
    let end = w.sign_next(&w.owner_key.clone(), removal(laptop, RemovalReason::ByOwner));
    w.fold(&end, PLAIN).unwrap();
    assert_eq!(w.part.receiving_key(&laptop), None);
}

/// Old-fix property MA4 (brief 12): its half that still holds: a fresh proof over this redemption.
#[test]
fn a_pairing_proof_holds_for_one_redemption_only() {
    let mut w = World::start_a();
    let first = w.show(1, Reach::Vault, None, None);
    let second = w.show(2, Reach::Vault, None, None);
    let key = w.ks.generate();
    let reply = answer_pin(&w.ks, &key, &first.offer()).unwrap();
    // Replayed onto another link at the showing machine's door.
    let replayed = PairingAnswer { link: second.id, ..reply.clone() };
    assert_eq!(word(redeem(&w.store.snapshot(), w.home, &replayed)), words::BAD_POSSESSION);
    // Replayed inside a signed act, at every machine's fold: the Owner's yes does not mend it.
    let offer = second.offer();
    let paired = Paired {
        key: reply.key,
        link: second.id,
        challenge: second.challenge,
        pin_print: offer.print(),
        possession: reply.possession.clone(),
        admitted_on: w.home,
        temporary: None,
        device: DeviceClass::Computer,
    };
    let act = w.sign_next(&w.owner_key.clone(), ActDraft::of(KIND_PAIRED, &paired));
    assert_eq!(word(w.fold(&act, PLAIN)), words::BAD_POSSESSION);
    assert_eq!(w.part.state(&MachineId::of_key(&reply.key)), MachineState::New);
}

#[test]
fn every_order_of_a_small_log_gives_one_part_once_its_ends_are_held() {
    let mut w = World::start_a();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let seen = w.sign_next(&laptop_key, World::profile(laptop, w.owner, MachineClass::Work, 1));
    w.fold(&seen, PLAIN).unwrap();
    let base = w.head.unwrap();
    // Four acts of the same moment: two ends (the Owner's, and the laptop's own, whose signer the
    // other end removes), and two acts of the laptop that neither end had seen.
    let by_owner = w.sign(&w.owner_key.clone(), removal(laptop, RemovalReason::ByOwner), vec![base], 20);
    let gave_up = w.sign(&laptop_key, removal(laptop, RemovalReason::GaveUp), vec![base], 20);
    let unseen = w.sign(&laptop_key, World::profile(laptop, w.owner, MachineClass::Yours, 2), vec![base], 20);
    let key = w.sign(&laptop_key, receiving_key_draft(laptop, receiving_key()), vec![base], 20);
    let acts = [&by_owner, &gave_up, &unseen, &key];
    let held = [(laptop, &by_owner), (laptop, &gave_up)];
    let mut parts = Vec::new();
    for order in 0..256usize {
        let at = [order & 3, order >> 2 & 3, order >> 4 & 3, order >> 6 & 3];
        if (0..4).any(|i| !at.contains(&i)) {
            continue;
        }
        let (part, refused) = fold_again(&w, &held, &[acts[at[0]], acts[at[1]], acts[at[2]], acts[at[3]]]);
        assert_eq!(refused, 2, "the two acts no end had seen count for nothing in the order {at:?}");
        parts.push(part);
    }
    assert_eq!(parts.len(), 24);
    assert!(parts.windows(2).all(|p| p[0] == p[1]), "one part in every order");
    let answers: Vec<_> = parts[0].answers(&laptop).iter().map(|a| a.act).collect();
    assert_eq!(answers, vec![seen.id()]);
    assert_eq!(parts[0].state(&laptop), MachineState::Removed);
}

/// Old-fix property MA12 (brief 12): a hosted root cannot demote or remove an Owner's machine.
#[test]
fn our_hosts_key_cannot_demote_or_remove_a_machine_the_owner_answered_for() {
    let mut ks = core_secret::Keystore::in_memory();
    let owner_key = ks.generate();
    let host = ks.generate();
    let host_pub = ks.public(&host).unwrap();
    let mut w = World::with(ks, owner_key, core_people::Rooting::Hosted { host: host_pub }, MachineClass::Hosted);
    let hosted = first_machine_draft(&w.ks, &w.home_key, w.vault, w.owner, MachineClass::Hosted).unwrap();
    let a = w.sign_next(&host, hosted);
    w.fold(&a, PLAIN).unwrap();
    let give = ActDraft::of(core_grant::fold::act_kinds::GIVE, &pairing_give(w.home, Reach::Vault, None));
    let g = w.sign_next(&w.owner_key.clone(), give);
    w.fold_grant(&g).unwrap();
    // The Owner's own laptop: paired and answered for with the Owner's key.
    let (laptop, _, _) = w.pair(4, Reach::Vault, Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours }), None);
    assert_eq!(w.part.class_in_force(&laptop), Some(MachineClass::Yours));
    // Our host's key: no new answer over the Owner's, and no removal under either reason.
    let demote = w.sign_next(&host, World::profile(laptop, w.owner, MachineClass::Rented, 2));
    assert_eq!(word(w.fold(&demote, PLAIN)), words::CARRIED_OVER_ANSWER);
    for reason in [RemovalReason::ByOwner, RemovalReason::GaveUp] {
        let remove = w.sign_next(&host, removal(laptop, reason));
        assert_eq!(word(w.fold(&remove, PLAIN)), words::NOT_AN_OWNER);
    }
    assert_eq!(w.part.class_in_force(&laptop), Some(MachineClass::Yours));
    assert!(w.part.is_in(&laptop) && w.part.ends_held(&laptop).next().is_none());
}
