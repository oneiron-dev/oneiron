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
use crate::Gate;
use bench_b::*;
use core_decls::grant::Holder;
use core_grant::Reach;
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer, PairingAnswer};
use core_machine::{MachineClass, MachineId};
use core_people::PersonId;
use core_secret::{KeyHandle, Keystore};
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
