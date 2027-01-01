//! A host can pair a caller with a machine key. A replica must answer its own pairing
//! through the Gate to retain both the vault id and the machine id (VA-12).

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
use crate::core_body::part_b::machine::ShowLinkArgs;
use crate::core_body::part_b::replica::HandOverArgs;

pub(super) struct Joiner {
    _folders: Folders,
    pub key: KeyHandle,
}

pub(super) fn joining(t: crate::Times) -> (Gate, Joiner) {
    let folders = Folders::new();
    let mut ks = Keystore::open(&folders.keys()).expect("B's keystore");
    let key = ks.generate();
    ks.save().expect("saved");
    let gate = opened(crate::Gate::open(args(crate::open::StoreAt::Folder(folders.store()), ks, Start::Joining, t)));
    (gate, Joiner { _folders: folders, key })
}

pub(super) fn pair_on_owners_yes(a: &mut Gate, b: &Gate, joiner: &Joiner, first: PersonId) -> MachineId {
    let me = owner(a);
    let link = ShowLinkArgs { reach: Reach::Vault, answer: Some(LinkAnswer { owner: first, class: MachineClass::Yours }), temporary: None };
    let offer: ChallengeBoundPin = done_as(call(a, me, "show link", "machine.show_link", &link, vault_place(), at(3_000)));
    let answer: PairingAnswer = core_machine::pairing::answer_pin(&b.keystore, &joiner.key, &offer).expect("B answers the pin");
    done_as(call(a, me, "redeem", "machine.redeem", &answer, vault_place(), at(3_010)))
}

fn ready_for_handover(f: &Folders) -> (Gate, Joined, HandOverArgs) {
    let (mut a, mut b, to) = two_machines_in_step(f);
    let here = MachineId(a.machine);
    done(pick_home(&mut a, here, 4_000));
    in_step(&mut a, &mut b.gate, 4_100);
    let mark = b.gate.mark_full_copy(at(4_200)).expect("B marks what it holds");
    assert_eq!(mark.mark.machine, to);
    (a, b, HandOverArgs { to, mark })
}

#[test]
#[ignore = "JOIN call/hands Step::HandOverHome still refuses gate.hands_not_built (the step is core_body::part_b::replica::hand_over_step); JOIN receipts of arrivals x judge_full_copy (gate-jb-5); GAP Secret: no door hands the image's file key to the new home (gate-jb-3)"]
fn item_4_the_home_is_handed_over() {
    let f = Folders::new();
    let (mut a, mut b, args) = ready_for_handover(&f);
    let (here, m) = (MachineId(a.machine), args.to);
    let me = owner(&a);
    let image: Vec<u8> = done(call(&mut a, me, "hand over", "replica.hand_over_home", &args, vault_place(), at(4_300))).0;
    assert!(core_replica::copies::SavedImage::from_bytes(&image).is_some(), "the sealed image for B");
    assert!(!core_replica::copies::home_work_allowed(&a.store.snapshot(), &a.folded.machine, here), "A is frozen");
    in_step(&mut a, &mut b.gate, 4_400);
    assert!(core_replica::copies::home_work_allowed(&b.gate.store.snapshot(), &b.gate.folded.machine, m), "B is the home now");
}

/// RP-9 and TRIAL[gate-jb-5]. Local arrival receipts must not invalidate a full-copy mark.
#[test]
fn the_home_machines_half_of_the_hand_over_judges_the_mark_seals_the_image_and_freezes_the_home() {
    let f = Folders::new();
    let (mut a, _b, args) = ready_for_handover(&f);
    let (here, m) = (MachineId(a.machine), args.to);
    let input = frame(&args, None);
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

/// TRIAL[machine-3,gate-jb-9]. A hosted vault can pair on the owner's yes before
/// the owner has a key. The host vouches for the sign-in.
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
