//! Item 4 of "What a bare node can do": "Pair a machine on the owner's yes, set how much it holds,
//! pick the home machine, keep the copies in step through the base host's one driver, hand the
//! home over."
//!
//! Two Gates in one process, each in its own temporary folder: A made by start A, B opened with
//! `Start::Joining`. Since join B the pairing goes through the entries only (`bench_b.rs`): the
//! Owner's `machine.show_link` and `machine.redeem` through `call` on A, B's answer through B's
//! own `Gate::answer_pairing`; the copies meet through `receive::exchange_until_quiet` over
//! `MemoryPort`. The walk's first way (B's host answering the pin with Machine's `answer_pin`,
//! outside B's Gate) is kept below for items 6 and GA, and its fault is the finding test here.

#[path = "bench_b.rs"]
pub(super) mod bench_b;

use super::bench::*;
use crate::open::Start;
use crate::receive::exchange_until_quiet;
use crate::Gate;
use bench_b::*;
use core_decls::grant::Holder;
use core_grant::Reach;
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer, PairingAnswer};
use core_machine::{MachineClass, MachineId, ResidenceLevel};
use core_people::PersonId;
use core_secret::{KeyHandle, Keystore};
use core_rows::store::View;
use serde::Serialize;

#[derive(Serialize)]
struct ShowLinkArgs {
    reach: Reach,
    answer: Option<LinkAnswer>,
    temporary: Option<core_machine::pairing::TemporaryUse>,
}

/// Machine B as the walk first made it: a keystore with the machine's key made by its host, then
/// `open` with `Start::Joining`. Used by items 6 and GA, where B only calls A's Gate with its key.
pub(super) struct Joiner {
    /// Kept so that B's folders live as long as B.
    #[allow(dead_code)]
    pub folders: Folders,
    pub key: KeyHandle,
}

pub(super) fn joining(t: crate::Times) -> (Gate, Joiner) {
    let folders = Folders::new();
    let mut ks = Keystore::open(&folders.keys()).expect("B's keystore");
    let key = ks.generate();
    ks.save().expect("saved");
    let gate = opened(crate::Gate::open(args(crate::open::StoreAt::Folder(folders.store()), ks, Start::Joining, t)));
    (gate, Joiner { folders, key })
}

/// A's link, B's HOST's answer with Machine's `answer_pin` (not B's Gate), A's redeem: the machine
/// B as A's vault names it. A machine paired this way can call A's Gate with its key, and never
/// takes the vault in (the finding test below); a B that holds the vault is paired with
/// `bench_b::pair_through_the_entries`.
pub(super) fn pair_on_owners_yes(a: &mut Gate, b: &Gate, joiner: &Joiner, first: PersonId) -> MachineId {
    let me = owner(a);
    let link = ShowLinkArgs { reach: Reach::Vault, answer: Some(LinkAnswer { owner: first, class: MachineClass::Yours }), temporary: None };
    let offer: ChallengeBoundPin = done_as(call(a, me, "show link", "machine.show_link", &link, vault_place(), at(3_000)));
    let answer: PairingAnswer = core_machine::pairing::answer_pin(&b.keystore, &joiner.key, &offer).expect("B answers the pin");
    done_as(call(a, me, "redeem", "machine.redeem", &answer, vault_place(), at(3_010)))
}

/// 4.1 Pair a machine on a link that carries the owner's yes: the link is shown, B's Gate answers
/// its pin with B's own key and keeps the pin, the Owner redeems the answer, and the machine is a
/// machine of the vault, known on B by the same id. The link works once (MA-5).
#[test]
fn item_4_a_machine_is_paired_on_a_link_that_carries_the_owners_yes() {
    let mut a = start_a(&Folders::new());
    let mut b = joining_copy(at(2_900));
    let me = owner(&a);
    let link = ShowLinkArgs { reach: Reach::Vault, answer: yours(&a), temporary: None };
    let offer: ChallengeBoundPin = done_as(call(&mut a, me, "show link", "machine.show_link", &link, vault_place(), at(3_000)));
    assert_eq!(Some(offer.pin.vault), a.folded.vault.vault(), "the pin names the vault");
    let answer = b.gate.answer_pairing(&offer, at(3_005)).expect("B's Gate answers the pin");
    let m: MachineId = done_as(call(&mut a, me, "redeem", "machine.redeem", &answer, vault_place(), at(3_010)));
    assert_eq!(MachineId(b.gate.machine), m, "B knows itself as the machine A paired");
    assert_eq!(core_vault::log::identity(&b.gate.store.snapshot()).map(|i| i.vault), a.folded.vault.vault(), "B keeps the pin (VA-12)");
    assert!(a.folded.machine.is_in(&m), "B is a machine of the vault");
    assert!(machines_seen(&mut a, 3_015).iter().any(|s| s.machine == m));
    assert_eq!(word(call(&mut a, me, "redeem again", "machine.redeem", &answer, vault_place(), at(3_020))), core_machine::words::LINK_USED);
}

/// 4.2 The rest of the pairing commit: the machine's Grant and the owner's answer. The redeem's
/// commit holds "the drafts `machine.paired`, Grant's give to the machine, and the owner's answer
/// when the link carried one, in that order" (MA-1 "in one commit"; MA-4: pairing gives
/// `machine.hold` and nothing else). Each act of the receipt is in the log and counts.
#[test]
fn item_4_the_redeem_gives_the_machine_its_grant_and_the_owners_answer_in_its_one_commit() {
    let mut a = start_a(&Folders::new());
    let mut b = joining_copy(at(2_900));
    let answer = yours(&a);
    let m = pair_through_the_entries(&mut a, &mut b.gate, answer, Reach::Vault, 3_000);
    let view = a.store.snapshot();
    let redeem = receipts(&a).into_iter().find(|r| r.verb.as_str() == "machine.redeem").expect("the redeem's receipt");
    assert_eq!(redeem.acts.len(), 3, "machine.paired, the give, the owner's answer");
    for act in &redeem.acts {
        assert!(core_vault::log::act(&view, act).is_some(), "every act of the redeem is in the log");
        assert_eq!(core_vault::log::verdict(&view, act), Some(core_vault::log::Verdict::Counted), "and counts");
    }
    assert_eq!(a.folded.machine.class_in_force(&m), Some(MachineClass::Yours), "answered on the owner's yes");
    let held = a.folded.grant.standing_of(&Holder::machine(m.0));
    assert_eq!(held.iter().map(|g| g.powers.clone()).collect::<Vec<_>>(), vec![[core_machine::powers::HOLD].into_iter().collect()]);
    done(pick_home(&mut a, m, 3_200));
}

/// 4.3 Pair on the owner's yes given later: a link with no answer pairs the machine unanswered
/// (no class, MA-3); the Owner then says whose it is and what it is for (`machine.answer`, Machine's
/// signed profile, table 1.9 "say whose it is and what it is for"), and the machine is answered on
/// A and, after the exchange, on B.
#[test]
fn item_4_a_machine_paired_unanswered_is_given_the_owners_yes_later() {
    let mut a = start_a(&Folders::new());
    let mut b = joining_copy(at(2_900));
    let first = first_person(&a);
    let m = pair_through_the_entries(&mut a, &mut b.gate, None, Reach::Vault, 3_000);
    assert_eq!(machines_seen(&mut a, 3_010).iter().find(|s| s.machine == m).and_then(|s| s.class), None, "paired, not answered");
    assert_eq!(word(pick_home(&mut a, m, 3_015)), core_machine::words::NO_CLASS, "no class: never the home");
    // The Owner's yes, given later.
    let (_, receipt) = done(answer_machine(&mut a, m, first, MachineClass::Yours, 3_020));
    assert_eq!(receipt.acts.len(), 1, "one signed profile");
    assert_eq!(machines_seen(&mut a, 3_030).iter().find(|s| s.machine == m).and_then(|s| s.class), Some(MachineClass::Yours));
    // A change of its role: a later revision.
    done(answer_machine(&mut a, m, first, MachineClass::Work, 3_040));
    assert_eq!(a.folded.machine.class_in_force(&m), Some(MachineClass::Work));
    done(set_residence(&mut a, m, ResidenceLevel::FullCopy, 3_050));
    in_step(&mut a, &mut b.gate, 3_100);
    assert_eq!(b.gate.folded.machine.class_in_force(&m), Some(MachineClass::Work), "B folds the same answers");
}

/// 4.4 Set how much it holds: with the default level (shallow) B is sent the vault's structure and
/// no content; the Owner sets B to a full copy (`machine.set_residence`: in a rooted vault Setting's
/// own signed act for B's slot), the act travels with the log, every machine folds the level, and
/// B is then sent A's content.
#[test]
fn item_4_how_much_a_machine_holds_is_set_and_travels() {
    let mut a = start_a(&Folders::new());
    let mut b = joining_copy(at(2_900));
    let answer = yours(&a);
    let m = pair_through_the_entries(&mut a, &mut b.gate, answer, Reach::Vault, 3_000);
    let record = keep_record(&mut a, "a row of content on A", 3_050);
    in_step(&mut a, &mut b.gate, 3_060);
    assert!(b.gate.store.snapshot().get(&record).is_none(), "shallow: no content");
    assert!(b.gate.folded.rooted, "but the log, and with it the vault");
    // A full copy (B's Grant, from the redeem, reaches the whole vault).
    let (_, receipt) = done(set_residence(&mut a, m, ResidenceLevel::FullCopy, 3_100));
    assert_eq!(receipt.acts.len(), 1, "the level is one signed act");
    let act = core_vault::log::act(&a.store.snapshot(), &receipt.acts[0]).expect("in the log");
    assert_eq!(act.body.kind, core_setting::ACT_SET, "Setting's own act");
    in_step(&mut a, &mut b.gate, 3_200);
    assert_eq!(b.gate.store.snapshot().get(&record), a.store.snapshot().get(&record), "a full copy holds A's content");
    let slot = core_setting::SlotId { key: core_machine::KEY_RESIDENCE, place: core_setting::SettingPlace::Machine(m.0) };
    assert_eq!(b.gate.folded.setting.heads(&slot), a.folded.setting.heads(&slot), "B folds the level A set");
    // A level beyond the machine's Grant is refused: a world-wide Grant holds no full copy.
    let mut c = joining_copy(at(3_300));
    let mc = pair_through_the_entries(&mut a, &mut c.gate, None, Reach::At(home()), 3_400);
    assert_eq!(word(set_residence(&mut a, mc, ResidenceLevel::FullCopy, 3_500)), core_machine::words::GRANT_NOT_WHOLE_VAULT);
}

/// 4.5 Pick the home machine: the Owner picks B, a full copy in step with A, answered as his.
#[test]
fn item_4_the_home_machine_is_picked() {
    let f = Folders::new();
    let (mut a, mut b, m) = two_machines_in_step(&f);
    done(pick_home(&mut a, m, 4_000));
    let seen = machines_seen(&mut a, 4_010);
    assert!(seen.iter().any(|s| s.machine == m && s.home), "{seen:?}");
    assert_eq!(a.folded.machine.home(), Some(m));
    in_step(&mut a, &mut b.gate, 4_100);
    assert_eq!(b.gate.folded.machine.home(), Some(m), "B knows it is the home");
}

/// 4.6 Pick the home machine as `open` made the vault: its first machine, whose rooting gave it a
/// Grant to hold the vault and the level of a full copy (J3).
#[test]
fn item_4_the_machine_that_made_the_vault_is_picked_as_home() {
    let mut a = start_a(&Folders::new());
    let here = MachineId(a.machine);
    done(pick_home(&mut a, here, 3_200));
    assert_eq!(a.folded.machine.home(), Some(here));
}

/// 4.7 Keep the copies in step through the base host's one driver (step 2, 4.5 "A machine that
/// joins later": its first commit only as far as its own store row, then the vault arrives through
/// `receive`): after the rounds B holds A's log, the rows its level and Grant admit, its copy has
/// joined, and its folded state is A's part by part; a change on A reaches B in the next rounds.
#[test]
fn item_4_the_copies_are_kept_in_step_through_the_driver_in_memory() {
    let f = Folders::new();
    let (mut a, mut b, m) = two_machines_in_step(&f);
    assert_eq!(MachineId(b.gate.machine), m, "B knows itself as the machine A paired");
    assert_eq!(b.gate.folded.vault.vault(), a.folded.vault.vault(), "B holds A's vault");
    assert!(b.gate.copy.joined, "B's copy has joined");
    assert_eq!(core_vault::log::acts(&b.gate.store.snapshot()).len(), core_vault::log::acts(&a.store.snapshot()).len(), "the whole log");
    assert_same_fold(&a, &b.gate);
    // A change on A reaches B.
    let record = keep_record(&mut a, "written after the join", 4_000);
    let here = MachineId(a.machine);
    done(pick_home(&mut a, here, 4_010));
    let rounds = in_step(&mut a, &mut b.gate, 4_100);
    assert_eq!(b.gate.store.snapshot().get(&record), a.store.snapshot().get(&record));
    assert_eq!(b.gate.folded.machine.home(), a.folded.machine.home());
    assert_same_fold(&a, &b.gate);
    println!("JB-IN-STEP rounds_after_a_change={}", rounds.rounds);
}

/// Found on the way (not a sentence): the walk's first pairing, answered by B's host with Machine's
/// public `answer_pin` and not by B's Gate, is redeemed on A as a machine of the vault, yet B's
/// Gate never learns it was paired: B still names itself by its storage id and holds no pin, so
/// every act A sends it is refused (VA-12). A counts in a machine that can take nothing in.
/// TRIAL[gate-jb-2] (NOTES-JOIN-B.md).
#[test]
fn a_pairing_answered_outside_the_joining_gate_leaves_its_copy_unable_to_take_the_vault_in() {
    let mut a = start_a(&Folders::new());
    let (mut b, joiner) = joining(at(2_900));
    let first = first_person(&a);
    let m = pair_on_owners_yes(&mut a, &b, &joiner, first);
    assert!(a.folded.machine.is_in(&m), "A counts B in");
    assert_ne!(MachineId(b.machine), m, "B's Gate names itself by its storage id");
    assert!(core_vault::log::identity(&b.store.snapshot()).is_none(), "and holds no pin");
    let sent = a.units_for(m, at(3_100));
    assert!(!sent.is_empty(), "A sends B the log");
    let r = b.receive(MachineId(a.machine), sent, at(3_110));
    assert_eq!(r.taken, 0);
    let words: std::collections::BTreeSet<_> = r.refused.iter().map(|x| x.word.clone()).collect();
    assert_eq!(words, [core_vault::words::NOT_ROOTED, core_replica::words::SENDER_REMOVED].into_iter().collect(), "every act (no pin), every row (no machine known)");
    let _ = exchange_until_quiet(&mut a, &mut b, at(3_200), 2);
    assert!(!b.folded.rooted, "B never holds the vault");
}

/// 4.8 Hand the home over (step 3, 1.13 "The home machine": "The owner picks B. Replica judges that
/// B holds a full copy. A ... freezes, and seals what B needs ... B ... takes all of it in one
/// write and signs that it did").
///
/// WHAT: A is the home; the Owner hands the home to B, a full copy in step: B's Gate makes its
/// signed mark (`Gate::mark_full_copy`), the Owner calls `replica.hand_over_home` with
/// `HandOverArgs { to: B, mark }` on A; A freezes and gives the host the sealed image; B adopts it.
/// WHAT HAPPENS: the call is refused `gate.hands_not_built`: the route's step in `call/hands.rs`
/// (`Step::HandOverHome`, line 302) still refuses instead of calling
/// `core_body::part_b::replica::hand_over_step`, which join B built (its input form
/// `HandOverArgs`, the mark's source `Gate::mark_full_copy`, this machine's own key, the image's
/// file key). Behind the route, two more:
/// 1. Replica's `judge_full_copy` refuses B's mark, `replica.not_a_full_copy` on `gate.receipt`:
///    receipts of arrivals are rows of the travelling kind `gate.receipt` that never travel, so no
///    copy that has taken anything in matches the home's receipts (TRIAL[gate-jb-5]; the tests
///    `the_home_machines_half_...` and `two_copies_in_step_differ_...` below).
/// 2. B cannot adopt. The image is sealed under a file key of A's keystore, and Secret's `FileKey`
///    never leaves its keystore: no function of Secret wraps a file key for another machine's
///    public key (or agrees a key with it), so B has no key to open the image with, and Replica's
///    `copies::adopt` takes the `FileKey` that sealed it (TRIAL[gate-jb-3]).
/// WHERE: `call/hands.rs` `run`, `Step::HandOverHome`; `kinds.rs` (the receipt kind);
/// `core_secret` (no `wrap_file_key_for` / `unwrap_file_key`).
/// WHOSE: JOIN (call x part B, gate-j1-11 half mended; the lead's receipts x Replica) and GAP
/// (Secret: a file key handed to one machine).
#[test]
#[ignore = "JOIN call/hands Step::HandOverHome still refuses gate.hands_not_built (the step is core_body::part_b::replica::hand_over_step); JOIN receipts of arrivals x judge_full_copy (gate-jb-5); GAP Secret: no door hands the image's file key to the new home (gate-jb-3)"]
fn item_4_the_home_is_handed_over() {
    let f = Folders::new();
    let (mut a, mut b, m) = two_machines_in_step(&f);
    let here = MachineId(a.machine);
    done(pick_home(&mut a, here, 4_000));
    in_step(&mut a, &mut b.gate, 4_100);
    let mark = b.gate.mark_full_copy(at(4_200)).expect("B marks what it holds");
    let me = owner(&a);
    let args = crate::core_body::part_b::replica::HandOverArgs { to: m, mark };
    let image: Vec<u8> = done(call(&mut a, me, "hand over", "replica.hand_over_home", &args, vault_place(), at(4_300))).0;
    assert!(core_replica::copies::SavedImage::from_bytes(&image).is_some(), "the sealed image for B");
    assert!(!core_replica::copies::home_work_allowed(&a.store.snapshot(), &a.folded.machine, here), "A is frozen");
    // B adopts: no entry and no key for it (see above).
    in_step(&mut a, &mut b.gate, 4_400);
    assert!(core_replica::copies::home_work_allowed(&b.gate.store.snapshot(), &b.gate.folded.machine, m), "B is the home now");
}

/// The home machine's half of the hand-over, as join B built it for the route (not through `call`:
/// the route still refuses, 4.8): `hand_over_step` on A with B's signed mark judges B full against
/// A's own rows, seals the image, and gives Replica's record "sealed, not yet adopted"; landed
/// through the commit door, A stops doing work that needs the home machine (RP-9).
///
/// WHAT HAPPENS: B's mark is made and verifies, and Replica's `judge_full_copy` refuses it,
/// `replica.not_a_full_copy` "the copy does not hold what the home holds of gate.receipt": the
/// test below shows that receipts are the one table that differs, and only by the receipts of
/// arrivals, which `receive` writes on each machine for its own commits and never sends, under
/// the travelling kind `gate.receipt`. So no copy that has taken anything in is ever judged full.
/// WHERE: `kinds.rs` (the lead's): `KindDecl::new(KIND_RECEIPT, TABLE_RECEIPT, Shape::Table)`
/// declares every receipt as travelling; the door (`commit/receipt.rs`) writes the receipt of a
/// plan whose end is `Received` under it.
/// WHOSE: JOIN of the Gate's receipts (lead, G5) and Replica's full-copy mark (TRIAL[gate-jb-5];
/// gate-g7r-13: "a kind of its own for a receipt of an arrival, staying on one machine").
#[test]
fn the_home_machines_half_of_the_hand_over_judges_the_mark_seals_the_image_and_freezes_the_home() {
    let f = Folders::new();
    let (mut a, mut b, m) = two_machines_in_step(&f);
    let here = MachineId(a.machine);
    done(pick_home(&mut a, here, 4_000));
    in_step(&mut a, &mut b.gate, 4_100);
    let mark = b.gate.mark_full_copy(at(4_200)).expect("B marks what it holds");
    assert_eq!(mark.mark.machine, m);
    let input = frame(&crate::core_body::part_b::replica::HandOverArgs { to: m, mark }, None);
    let read = a.read_state(at(4_300));
    let ann = Holder::person(first_person(&a));
    // TRIAL[seam-T13]: the hand-made context carries no scope, as in the trial; brief 22.
    let cx = core_pack_api::ActContext { actor: ann, for_whom: ann, place: vault_place(), settings: Default::default(), at: core_rows::scope::Moment(4_300), act: id("hand over"), scope: core_rows::scope::ScopeValue::nothing(ann.id, core_rows::scope::Moment(4_300)) };
    let (answer, handed) = match crate::core_body::part_b::replica::hand_over_step(&mut a, &read, &cx, &input) {
        Ok(x) => x,
        Err(r) => panic!("the home judges B's mark and seals the image: {r}"),
    };
    assert_eq!((handed.record.from, handed.record.to, handed.record.state), (here, m, core_replica::copies::HomeState::SealedNotYetAdopted));
    assert!(handed.image.sealed_len() > 0);
    let plan = crate::open::plan_of(crate::CallId::of(&[b"hand over"]), crate::core_body::part_b::replica::HAND_OVER_HOME, ann, crate::types::Origin::Host, crate::types::ReceiptEnd::Applied, answer.batch);
    crate::commit::commit_at(&mut a, plan, at(4_310)).unwrap_or_else(|r| panic!("the record lands: {r}"));
    assert!(!core_replica::copies::home_work_allowed(&a.store.snapshot(), &a.folded.machine, here), "A is frozen");
}

/// The finding behind the test above (TRIAL[gate-jb-5]), shown as it stands: B's signed mark
/// (`Gate::mark_full_copy`) verifies against the key Machine's fold names for B; Replica's tables
/// of what each copy holds differ in `gate.receipt` alone; and without the receipts whose end is
/// `Received` the two machines hold the same receipts, one by one.
#[test]
fn two_copies_in_step_differ_in_what_the_vault_holds_only_by_their_receipts_of_arrivals() {
    let f = Folders::new();
    let (mut a, mut b, m) = two_machines_in_step(&f);
    let here = MachineId(a.machine);
    done(pick_home(&mut a, here, 4_000));
    in_step(&mut a, &mut b.gate, 4_100);
    let mark = b.gate.mark_full_copy(at(4_200)).expect("B marks what it holds");
    let key = a.folded.machine.record(&m).expect("B's record").key;
    assert_eq!(mark.signer, key, "signed with the key Machine names for B");
    let kinds: Vec<core_rows::store::KindDecl> = a.tables.kinds.iter().map(|d| d.what.clone()).collect();
    let on_a = core_replica::copies::what_the_vault_holds(&a.store.snapshot(), &kinds);
    let differ: Vec<String> = on_a.iter().filter(|(t, p)| mark.mark.tables.get(*t) != Some(*p)).map(|(t, _)| t.to_string()).collect();
    // Card T21: the receipt of an arrival is a row of a local kind of its own, so two copies in step differ in
    // nothing that travels and the mark is judged a full copy (the test's name says what it found before).
    assert!(differ.is_empty(), "{differ:?}");
    assert!(core_replica::copies::judge_full_copy(&a.store.snapshot(), &kinds, &a.folded.machine, &mark).is_ok(), "judged a full copy");
    let not_arrivals = |g: &Gate| -> std::collections::BTreeSet<_> {
        receipts(g).into_iter().filter(|r| r.end != crate::types::ReceiptEnd::Received).map(|r| r.id).collect()
    };
    assert_eq!(not_arrivals(&a), not_arrivals(&b.gate), "the same receipts once the receipts of arrivals are left out");
}

/// 4.1 in a hosted vault (start B: our host's key roots it; the Owner holds no key and is proved
/// by a sign-in our host vouches for): pair a machine on the owner's yes. Machine lets our host
/// sign the owner's yes "while the vault never held an owner key" (TRIAL[machine-3]).
///
/// WHAT HAPPENS: the link is shown and B's Gate answers it, and `machine.redeem` is refused
/// `gate.no_key_here` with its receipt, before any fold: `call` signs an act only with a key that
/// speaks for the actor (`call/sign.rs` `signer_for`: `person_of_key(our host's key) ==
/// Some(owner)`), and our host's key speaks for no person. The Owner cannot get a key either: his
/// first key's enrolment (`people.enrol_key`, a signed act) is refused with the same word. So in
/// start B no act of the authority log can be made through `call` at all. Behind it, had the Gate
/// signed with our host's key: Grant refuses a give whose signer speaks for no person
/// (`grant.signer_unknown`, seen at the rooting: TRIAL[gate-j3-2], gate-j3-13), and the redeem's
/// commit is refused whole.
/// WHERE: `call/sign.rs` `signer_for` x Machine's `paired` (our host may sign) x Grant's give (our
/// host may not) x People's enrolment (signed by the actor).
/// WHOSE: JOIN of `call` (the signer) with Machine and Grant, and DESIGN (machine-3, people-11:
/// the frame does not say for whom our host signed). TRIAL[gate-jb-9].
#[test]
fn item_4_a_machine_is_paired_on_the_owners_yes_in_a_hosted_vault() {
    let f = Folders::new();
    let mut a = opened(open_in(&f, Start::HostedFor { account: id("the sign-up") }, at(1_000)));
    let me = Caller::SignIn(first_person(&a));
    let mut b = joining_copy(at(2_900));
    let link = ShowLinkArgs { reach: Reach::Vault, answer: None, temporary: None };
    let offer: ChallengeBoundPin = done_as(call(&mut a, me, "show link", "machine.show_link", &link, vault_place(), at(3_000)));
    let answer = b.gate.answer_pairing(&offer, at(3_005)).expect("B's Gate answers the pin");
    let m: MachineId = done_as(call(&mut a, me, "redeem", "machine.redeem", &answer, vault_place(), at(3_010)));
    assert!(a.folded.machine.is_in(&m), "B is a machine of the hosted vault");
    assert!(!a.folded.grant.standing_of(&Holder::machine(m.0)).is_empty(), "with its Grant to hold");
}

/// 4.1 in a hosted vault, the Gate's half (start B, sentence 2): the link is shown through
/// `call`, B's Gate answers it, and the redeem's acts (Machine's `pairing::redeem`) are signed by
/// our host's key as the first person's and committed through the commit door. The fold counts
/// them (Grant's `person_signing`: our host's word is the Owner's while no owner key exists), so
/// B is in with its Grant to hold. The same through `call` is
/// `item_4_a_machine_is_paired_on_the_owners_yes_in_a_hosted_vault` (`call/sign.rs` `signer_for`
/// reads Grant's `person_signing` since the lead's join, gate-jb-9).
#[test]
fn item_4_a_machine_is_paired_on_the_owners_yes_in_a_hosted_vault_by_acts_our_host_signs() {
    let f = Folders::new();
    let mut a = opened(open_in(&f, Start::HostedFor { account: id("the sign-up") }, at(1_000)));
    let me = Caller::SignIn(first_person(&a));
    let mut b = joining_copy(at(2_900));
    let link = ShowLinkArgs { reach: Reach::Vault, answer: None, temporary: None };
    let offer: ChallengeBoundPin = done_as(call(&mut a, me, "show link", "machine.show_link", &link, vault_place(), at(3_000)));
    let answer = b.gate.answer_pairing(&offer, at(3_005)).expect("B's Gate answers the pin");
    let view = a.store.snapshot();
    let redeemed = core_machine::pairing::redeem(&view, MachineId(a.machine), &answer).expect("Machine redeems the answer");
    let key = a.signing_key.expect("our host's key");
    let signer = a.keystore.public(&key).expect("kept here");
    let vault = core_vault::log::identity(&view).expect("rooted").vault;
    let mut seq = core_vault::log::signer_seq(&view, &signer).map_or(0, |s| s.last);
    let mut parents = core_vault::log::heads(&view);
    parents.sort();
    let mut acts = Vec::new();
    for d in redeemed.acts {
        seq += 1;
        let body = core_vault::ActBody { vault: Some(vault), kind: d.kind, payload: d.payload, signer, seq, parents, at: core_rows::scope::Moment(3_010), actor: None };
        let act = core_vault::SignedAct::sign(body, &a.keystore, &key).expect("our host signs");
        parents = vec![act.id()];
        acts.push(act);
    }
    let first = first_person(&a);
    let mut plan = crate::open::plan_of(
        crate::CallId::of(&[b"start b", b"redeem"]),
        core_machine::acts::KIND_PAIRED,
        Holder::person(first),
        crate::types::Origin::Host,
        crate::types::ReceiptEnd::Applied,
        redeemed.batch,
    );
    plan.acts = acts;
    if let Err(r) = crate::commit::commit_at(&mut a, plan, at(3_010)) {
        panic!("the redeem's acts count: {r}");
    }
    let m = redeemed.machine;
    assert!(a.folded.machine.is_in(&m), "B is a machine of the hosted vault");
    assert!(!a.folded.grant.standing_of(&Holder::machine(m.0)).is_empty(), "with its Grant to hold");
}

/// Start C (Machine's second pass, MachinePart::one_machine): on a vault with no root the one
/// machine, named by this copy's storage id, is in and is the home; so a money line opened with
/// no issuer named has it as its issuer (step 3, 1.11: "the issuer, which is the home unless the
/// owner names another machine"), as item 7.4 shows on a rooted vault.
#[test]
fn start_c_the_one_machine_is_in_and_is_the_home_and_a_line_opens_with_it_as_issuer() {
    use crate::core_body::part_b::line::LineSeen;
    use core_line::{LineId, LineSpec, Unit, UnitClass};
    let f = Folders::new();
    let mut gate = opened(open_in(&f, Start::NoRootYet, at(1_000)));
    let here = MachineId(gate.machine);
    assert!(!gate.folded.rooted);
    assert_eq!(gate.folded.machine.everyone_in(), vec![here], "the one machine is in");
    assert_eq!(gate.folded.machine.home(), Some(here), "and is the home");
    let me = Caller::OneMachine;
    let spec = LineSpec { payer: first_person(&gate).0, unit: Unit::new(UnitClass::Credit, core_base::register::Name::new("test.credit")), place: home(), issuer: None };
    let line: LineId = done_as(call(&mut gate, me, "line", "line.open", &spec, vault_place(), at(1_200)));
    let seen: LineSeen = done_as(call(&mut gate, me, "read line", "line.read", &line, vault_place(), at(1_210)));
    assert_eq!(seen.line.issuer, here, "the one machine is the line's issuer");
}

/// Row joined-key-speaks (1), the core's half: a key the Owner enrols on A speaks for him on the joined B. The
/// Owner enrols a second key of his own on A (a device's, with its proof of possession; held for his one confirm,
/// card T10), A's commits are carried to B by the base host's one driver, B folds the enrolment, and a call on B
/// signed by that key is proved as the Owner: a read and a write of his at the home world.
#[test]
fn item_4_a_key_the_owner_enrols_on_the_first_machine_speaks_for_him_on_the_joined_copy() {
    use crate::core_body::part_b::people::EnrolKeyArgs;
    use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
    let f = Folders::new();
    let (mut a, mut b, _m) = two_machines_in_step(&f);
    let me = owner(&a);
    let first = first_person(&a);
    let device = Device::new();
    let key = device.keys.public(&device.key).expect("the device's key");
    let statement = possession_message(a.folded.vault.vault(), first, key, KeyClass::Device);
    let possession = device.keys.sign(&device.key, PURPOSE_KEY_POSSESSION, &statement).expect("the device proves it holds its key");
    let enrol = EnrolKeyArgs { person: first, key, class: KeyClass::Device, possession: Some(possession) };
    match call(&mut a, me, "enrol a second key", "people.enrol_key", &enrol, vault_place(), at(4_000)) {
        crate::CallAnswer::Done { .. } => {}
        crate::CallAnswer::Held { held, .. } => drop(confirm_own(&mut a, me, "confirm the second key", &held, at(4_001))),
        other => panic!("the Owner's enrolment is done or held for his confirm: {other:?}"),
    }
    assert_eq!(a.folded.people.person_of_key(&key), Some(first), "the key speaks for the Owner on A");
    in_step(&mut a, &mut b.gate, 4_100);
    assert_eq!(b.gate.folded.people.person_of_key(&key), Some(first), "B folds the enrolment carried from A");
    assert_same_fold(&a, &b.gate);
    let (_, receipt) = done(call_from_device(&mut b.gate, &device, "read on b", "people.read", &(), home(), at(4_200)));
    assert_eq!(receipt.actor, Holder::person(first), "proved on B as the Owner");
    let r = super::item_05_memory::record("written on b with the owner's second key", "b 1");
    let (_, receipt) = done(call_from_device(&mut b.gate, &device, "write on b", "memory.put_record", &r, home(), at(4_210)));
    assert_eq!((receipt.actor, receipt.end), (Holder::person(first), crate::types::ReceiptEnd::Applied), "the Owner's write on B");
}
