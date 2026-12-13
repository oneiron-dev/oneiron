//! The base host on a vault in a temporary folder, through the real Gate, by `open`, `call`, `tick` and `receive`
//! only. Each test proves a promise of the host or one of its doors.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_gate::tick::TickBudget;
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_gate::core_body::part_b::machine::ShowLinkArgs;
use core_gate::open::Start;
use core_grant::Reach;
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
use core_machine::{MachineClass, MachineId};
use core_people::{PersonId, PersonKind, Presented};
use core_replica::path::{MemoryPort, Port};
use core_rows::scope::Moment;
use core_secret::Keystore;
use host_node::outside::SharedPath;
use host_node::{Host, Opening};
use proofs_host::{Machine, frame, output_of, owner_call};
use std::path::Path;
use std::process::{Command, Output};

/// The supervisor where it starts children (procfs, the sealed copy, the group kill); elsewhere, its refusal.
#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
mod child;
#[cfg(not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))))]
mod child_elsewhere;
mod carriage;
mod declared_job;
mod door;
mod outside;
mod read_group_stop;
mod runner;

/// The Owner asks who is in the vault.
fn who_is_in(host: &mut Host, name: &str) -> Vec<u8> {
    owner_call(host, name, "people.read", &()).0
}

fn another_machine() -> MachineId {
    MachineId(Id::of(Purpose::new("test.host"), &[b"another machine"]))
}

/// The host's own program on `data` and `keys`, as a second process.
fn program(data: &Path, keys: &Path, turns: &str) -> Output {
    output_of(Command::new(env!("CARGO_BIN_EXE_host-node")).arg(data).arg(keys).arg(turns))
}

/// The promise: a vault is made in a folder, closed, opened again, and answers the same.
#[test]
fn a_vault_is_made_closed_opened_again_and_answers_the_same() {
    let m = Machine::new();
    let mut host = m.open();
    let made = host.gate().open_report().expect("the report of the open");
    assert!(made.vault.is_some() && made.rooted, "the open of an empty folder makes a rooted vault");
    m.at(1_100);
    let before = who_is_in(&mut host, "who before the close");
    assert!(!before.is_empty());
    let seq = host.gate().seq();
    host.close();

    m.at(2_000);
    let mut again = m.open();
    assert_eq!(again.gate().open_report().expect("the report of the open").vault, made.vault, "the same vault");
    assert_eq!(again.gate().seq(), seq, "a plain open writes nothing");
    m.at(2_100);
    assert_eq!(who_is_in(&mut again, "who after the open"), before, "the same answer after the close and the open");
}

/// The promise: the recovery kit of a vault made here is written where the Owner said, and its keys are not in the
/// keystore's folder. After a close the keystore opened again holds no key of the vault's recovery root, and the
/// kit's seed alone gives that key again. A later open makes no kit; a file that is there is not written over.
#[test]
fn the_recovery_kit_goes_where_the_owner_said_and_its_keys_are_not_in_the_keystore() {
    let m = Machine::new();
    let elsewhere = tempfile::tempdir().expect("another place");
    let at = elsewhere.path().join("kit");
    let mut host = Host::open(Opening { recovery_kit: vec![at.clone()], ..m.opening() }).unwrap_or_else(|r| panic!("the vault is made: {r}"));
    let root = host.gate().first_recovery_root().expect("start A has a recovery root");
    let text = std::fs::read_to_string(&at).expect("the kit is where the Owner said");
    assert_eq!(host.take_recovery_kit().map(|kit| kit.to_string()), Some(text.clone()), "the host hands the same kit, once");
    assert!(host.take_recovery_kit().is_none());
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some(host_node::RECOVERY_KIT_HEAD));
    let seed: [u8; 32] = core_base::hex::decode(lines.next().expect("the seed's line")).expect("64 hex characters");
    host.close();
    let mut keystore = Keystore::open(&m.keys()).expect("the keystore opens again");
    assert!(!keystore.holds(&core_secret::KeyHandle(root.id())), "the recovery root's key is not in the keystore's folder");
    assert_eq!(keystore.hold_kit(&seed).0, core_secret::KeyHandle(root.id()), "the kit's seed alone gives the recovery root's key");
    drop(keystore);

    let again = elsewhere.path().join("again");
    let mut host = Host::open(Opening { recovery_kit: vec![again.clone()], ..m.opening() }).unwrap_or_else(|r| panic!("the vault opens: {r}"));
    assert!(host.take_recovery_kit().is_none() && !again.exists(), "an open of a vault that is there makes no kit");
    assert_eq!(host.gate().first_recovery_root(), Some(root));

    let other = Machine::new();
    let refusal = Host::open(Opening { recovery_kit: vec![at.clone()], ..other.opening() }).err().expect("a kit file that is there is not written over");
    assert_eq!(refusal.word, host_node::RECOVERY_KIT_NOT_WRITTEN);
    assert_eq!(std::fs::read_to_string(&at).expect("the first kit"), text);
    assert!(std::fs::read_dir(other.data()).map_or(true, |mut entries| entries.next().is_none()), "no vault was made");
}

/// The promise: a tick with nothing due changes nothing.
#[test]
fn a_tick_with_nothing_due_changes_nothing() {
    let m = Machine::new();
    let mut host = m.open();
    m.at(1_100);
    let first = host.tick(TickBudget::default());
    assert!(!first.more && !host.gate().owes_work(), "the work the making of the vault left owed is done in one tick");
    let seq = host.gate().seq();
    m.at(1_200);
    let report = host.tick(TickBudget::default());
    assert_eq!(host.gate().seq(), seq, "no commit");
    assert!(report.receipts.is_empty() && report.refused.is_empty(), "no act ran and none was refused: {report:?}");
    assert_eq!(report.drained, 0);
    assert!(!report.more);
}

/// The promise: never two writers on one data folder. While one host holds the folder, the host's program run as a
/// second process is refused whichever keystore it brings: one of its own (Secret keeps no key of this folder there),
/// the first one's (the keystore's lock), or a copy of the first one's files (the Store's writer lock). The first
/// writer goes on, and after its close the same program opens the folder, turns its loop twice and closes.
#[test]
fn a_second_process_cannot_open_the_same_folder_as_a_writer() {
    let m = Machine::new();
    let mut host = m.open();
    let before = who_is_in(&mut host, "who before the second process");

    let copied = m.folder().join("keys copied");
    std::fs::create_dir(&copied).expect("a folder for the copy");
    for file in std::fs::read_dir(m.keys()).expect("the keystore's folder").flatten() {
        std::fs::copy(file.path(), copied.join(file.file_name())).expect("a file of the keystore is copied");
    }
    let refused = [
        (m.folder().join("keys of its own"), "secret.file_key_unknown"),
        (m.keys(), "secret.keystore_locked"),
        (copied, "store.writer_locked"),
    ];
    for (keys, word) in refused {
        let second = program(&m.data(), &keys, "0");
        assert_eq!(second.status.code(), Some(1), "refused: {second:?}");
        assert!(String::from_utf8_lossy(&second.stderr).contains(word), "refused with {word}: {second:?}");
    }

    assert_eq!(who_is_in(&mut host, "who after the second process"), before, "the first writer goes on");
    host.close();
    let after = program(&m.data(), &m.keys(), "2");
    assert_eq!(after.status.code(), Some(0), "the folder is free after the close: {after:?}");
    assert!(String::from_utf8_lossy(&after.stdout).starts_with("closed at commit "), "{after:?}");
}

/// The door of `call`: a caller outside signs the host's challenge, the call is carried in, and the Gate's answer is
/// carried out. A key no person of the vault holds is refused by the Gate, and nothing is written.
#[test]
fn a_call_is_carried_in_and_the_gates_refusal_is_carried_out() {
    let m = Machine::new();
    let mut host = m.open();
    let seq = host.gate().seq();
    let mut device = Keystore::in_memory();
    let key = device.generate();
    let call = CallId::of(&[b"a stranger's call"]);
    let challenge = host.challenge(call);
    assert_eq!(challenge.at, Moment(1_000), "the challenge carries the time the host read");
    let signature = device.sign(&key, core_people::proof::PURPOSE_CALLER_PROOF, &challenge.message()).expect("the device's key signs");
    m.at(1_500);
    let presented = Presented::Key { key: device.public(&key).expect("the device's key"), signature };
    let answer = host.call(CallReq { call, verb: Name::new("people.read"), input: frame(Vec::new()), presented, for_whom: None, place: core_vault::log::log_place() });
    assert!(matches!(answer, CallAnswer::Refused { .. }), "a key nobody of the vault holds is refused: {answer:?}");
    assert_eq!(host.gate().seq(), seq, "a refusal before anyone is proved writes nothing");
}

/// The door of `call` with no key: in a vault started with no root, on its one machine, the host presents its one
/// owner itself, the call is carried in and the answer is carried out.
#[test]
fn the_one_owner_of_a_vault_with_no_root_is_answered_without_a_key() {
    let m = Machine::new();
    let mut host = Host::open(Opening { start: Start::NoRootYet, ..m.opening() }).unwrap_or_else(|refusal| panic!("the vault opens: {refusal}"));
    assert!(!host.gate().open_report().expect("the report of the open").rooted);
    let call = CallReq {
        call: CallId::of(&[b"the one owner's call"]),
        verb: Name::new("people.read"),
        input: frame(Vec::new()),
        presented: Presented::OneMachine,
        for_whom: None,
        place: core_vault::log::log_place(),
    };
    match host.call(call) {
        CallAnswer::Done { output, .. } => {
            let people: Vec<(PersonId, PersonKind)> = postcard::from_bytes(&output).expect("who is in the vault");
            assert_eq!(people.len(), 1, "the first person");
        }
        other => panic!("the one owner reads who is in the vault: {other:?}"),
    }
}

/// The door of `receive`: what the path holds for this machine is handed to the Gate once, with its sender, and the
/// Gate's own judgement comes back (bytes that are no unit are refused with Replica's word and write nothing).
#[test]
fn what_arrives_from_another_machine_is_handed_to_receive() {
    let m = Machine::new();
    let mut path = SharedPath::new(MemoryPort::new());
    let mut host = Host::open(Opening { path: path.clone(), ..m.opening() }).unwrap_or_else(|refusal| panic!("the vault opens: {refusal}"));
    let seq = host.gate().seq();
    path.send(another_machine(), MachineId(host.gate().machine()), vec![b"no unit".to_vec()]).expect("the driver in memory takes it");

    let received = host.receive();
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].0, another_machine());
    assert_eq!(received[0].1.refused.len(), 1);
    assert_eq!(received[0].1.refused[0].word, core_replica::words::UNIT_FORMAT);
    assert_eq!(host.gate().seq(), seq);
    assert!(host.receive().is_empty(), "what arrived is handed in once");
}

/// The door of `receive` with a second machine: a machine that joins is paired (the Owner shows a link, the joining
/// host answers it, the Owner redeems the answer), each host sends the other what its Gate says it may, and what the
/// path holds is handed to `receive` until a round takes nothing in. The joining machine then holds the same vault.
#[test]
fn a_machine_that_joins_takes_the_vault_in_through_the_path_and_receive() {
    let path = SharedPath::new(MemoryPort::new());
    let (a, b) = (Machine::new(), Machine::new());
    let open = |opening: Opening| Host::open(opening).unwrap_or_else(|refusal| panic!("the vault opens: {refusal}"));
    let mut owners = open(Opening { path: path.clone(), ..a.opening() });
    let mut joining = open(Opening { path: path.clone(), start: Start::Joining, ..b.opening() });
    let vault = owners.gate().open_report().expect("the report of the open").vault;
    assert!(!joining.gate().open_report().expect("the report of the open").joined, "a copy that joins holds no vault yet");

    a.at(3_000);
    let people: Vec<(PersonId, PersonKind)> = postcard::from_bytes(&who_is_in(&mut owners, "who")).expect("who is in the vault");
    let link = ShowLinkArgs { reach: Reach::Vault, answer: Some(LinkAnswer { owner: people[0].0, class: MachineClass::Yours }), temporary: None };
    let shown = owner_call(&mut owners, "show link", "machine.show_link", &link).0;
    let offer: ChallengeBoundPin = postcard::from_bytes(&shown).expect("the offer");
    b.at(3_005);
    let answer = joining.answer_pairing(&offer).unwrap_or_else(|refusal| panic!("the joining machine answers: {refusal}"));
    a.at(3_010);
    let redeemed = owner_call(&mut owners, "redeem", "machine.redeem", &answer).0;
    let joined: MachineId = postcard::from_bytes(&redeemed).expect("the machine paired");
    assert_eq!(MachineId(joining.gate().machine()), joined, "the joining machine knows itself as the machine paired");

    a.at(3_100);
    b.at(3_100);
    let home = MachineId(owners.gate().machine());
    let mut rounds = 0;
    loop {
        owners.send_to(joined).expect("the path in memory carries it");
        joining.send_to(home).expect("the path in memory carries it");
        let received: Vec<_> = joining.receive().into_iter().chain(owners.receive()).collect();
        let refused: Vec<_> = received.iter().flat_map(|(_, report)| &report.refused).collect();
        assert!(refused.is_empty(), "nothing either sends is refused: {refused:?}");
        rounds += 1;
        if received.iter().all(|(_, report)| report.taken == 0) {
            break;
        }
        assert!(rounds < 8, "the copies come to rest");
    }
    assert!(rounds > 1, "something was taken in");
    let report = joining.gate().open_report().expect("the report of the joining copy");
    assert!(report.joined && report.vault == vault, "the joining machine holds the same vault");
}

/// The stand-in of the path between machines is honest: with no path, a send is refused with Replica's word and
/// nothing arrives.
#[test]
fn a_host_with_no_path_refuses_a_send_with_replicas_word() {
    let m = Machine::new();
    let mut host = m.open();
    let refusal = host.send_to(another_machine()).expect_err("no path, no send");
    assert_eq!(refusal.word, core_replica::words::PEER_UNREACHABLE);
    assert!(host.receive().is_empty());
}
