//! A caller's own key at the door (run 3, piece 3b): `key new <folder>` makes it, the Owner enrols it with
//! `people.enrol_key` on his side of the door, and `--as <folder>` proves the caller's calls with it on the seats'
//! side, signing each act the Gate asks of it first and telling the call again. Each step is the real program.

use super::{Folders, PROGRAM, json, stop, text};
use core_checkin::{Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom, classes, mode_row_id};
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput, READ_ROW, SearchQuery, SeenRow};
use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_gate::core_body::part_b::checkin::{ANSWER, AnswerArgs, ModeChange, OPEN_ASKS, OpenAskSeen, WRITE_MODE_ROW};
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::core_body::part_b::people::{ACCEPT, ENROL_KEY, INVITE, InvitationArgs, InviteArgs, Invited};
use core_gate::tables::keys::RECOVERY_WAIT_MS;
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::Place;
use core_people::{PersonId, PersonKind};
use core_setting::SettingPlace;
use host_node::door::ask;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json as j};
use std::path::Path;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

fn hex<T: Serialize>(args: &T) -> String {
    core_base::hex::encode(&postcard::to_allocvec(args).expect("plain data"))
}

/// The commit number the door says.
fn commit(f: &Folders) -> u64 {
    ask(&f.door(), "status", &j!({})).expect("the door answers")["result"]["commit"].as_u64().expect("a commit number")
}

/// One call of the Owner on his side of the door, proved by this machine's key: the answer as it came.
fn owner<T: Serialize>(f: &Folders, verb: Name, args: &T) -> Value {
    ask(&f.door(), "call", &j!({"verb": verb.as_str(), "args_raw": hex(args)})).expect("the door answers")
}

/// The output of a call that is done, read as its form.
fn done<O: DeserializeOwned>(answer: &Value) -> O {
    assert_eq!(answer["result"]["answer"], "done", "{answer}");
    let raw = core_base::hex::decode_vec_any_case(answer["result"]["output_raw"].as_str().expect("the output")).expect("hex");
    postcard::from_bytes(&raw).expect("the output reads as its form")
}

/// An act of the Owner's that is done, or held for his own confirm: every open ask is confirmed on his side of the
/// door, and the host's own loop resumes the held act.
fn done_or_confirmed(f: &Folders, answer: Value) {
    match answer["result"]["answer"].as_str() {
        Some("done") => {}
        Some("held") => {
            let before = commit(f);
            let asks: Vec<OpenAskSeen> = done(&owner(f, OPEN_ASKS, &()));
            assert!(!asks.is_empty(), "the held act opened an ask: {answer}");
            for seen in asks {
                let confirm = AnswerArgs { ask: seen.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: seen.effect };
                let _: () = done(&owner(f, ANSWER, &confirm));
            }
            // The confirm is one commit; the held act, resumed by the host's own tick, is the next.
            let start = Instant::now();
            while commit(f) < before + 2 {
                assert!(start.elapsed() < Duration::from_secs(20), "the confirmed act is resumed by the host's loop within 20 s");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        _ => panic!("the Owner's act is done or held for his confirm: {answer}"),
    }
}

/// A person the Owner lets in at his side of the door (invited and accepted), whose own key `key new` makes in
/// `folder`, and whose key the Owner enrols with the arguments `key new` printed.
fn let_in_with_own_key(f: &Folders, kind: PersonKind, label: &str, folder: &Path) -> PersonId {
    let invited: Invited = done(&owner(f, INVITE, &InviteArgs { kind, label: label.into(), lasts: 86_400_000, by_link: false, asks_account: false }));
    let _: () = done(&owner(f, ACCEPT, &InvitationArgs { invitation: invited.invitation }));
    let person = serde_json::to_value(invited.person).expect("an id");
    let made = seat(f, &["key", "new", folder.to_str().expect("a path"), "--person", person.as_str().expect("an id in text")]);
    assert!(made.status.success(), "key new: {}", text(&made.stderr));
    let made = json(&made);
    assert!(made["key"].is_string() && made["enrol_key"]["person"] == person, "{made}");
    assert!(std::fs::metadata(folder.join("machine.key")).is_ok(), "the key is kept in a sealed keystore of its own");
    let enrol = ask(&f.door(), "call", &j!({"verb": ENROL_KEY.as_str(), "args_raw": made["args_raw"]})).expect("the door answers");
    done_or_confirmed(f, enrol);
    invited.person
}

/// The Owner writes his row "reversible work never asks", for everyone, at the vault.
fn never_ask_for_reversible_work(f: &Folders) {
    let owner_id: PersonId = serde_json::from_value(ask(&f.door(), "status", &j!({})).expect("the door answers")["result"]["first_person"].clone()).expect("the Owner");
    let (about, whom, author) = (Subject::Class(classes::REVERSIBLE_WORK), Whom::Everyone, Author::PolicyHolder(owner_id));
    let row = ModeRow { id: mode_row_id(&about, &Reach::Vault, &whom, &author), about, at: Reach::Vault, whom, mode: Mode::NeverAsk, author };
    done_or_confirmed(f, owner(f, WRITE_MODE_ROW, &ModeChange::Put(row)));
}

/// The program as a client of the seats' side of the door.
fn seat(f: &Folders, args: &[&str]) -> Output {
    proofs_host::output_of(Command::new(PROGRAM).args(args).env("ONEIRON_DOOR", f.seats()))
}

/// The receipt of a done call names `person` as its actor.
fn acted_as(answer: &Value, person: PersonId) -> bool {
    let person = serde_json::to_value(person).expect("an id");
    answer["receipt"]["actor"].to_string().contains(person.as_str().expect("an id in text"))
}

/// 3b: the Owner lets an agent in and enrols the key the agent's seat made with `key new`; the agent then writes,
/// from the seats' side, a row the Gate takes as the agent's own. Before its key is enrolled the same call is
/// refused with People's word, and the seats' side lends nobody this machine's key.
#[test]
fn an_agent_whose_key_the_owner_enrolled_writes_as_the_agent_from_the_seats_side() {
    let f = Folders::new();
    f.make();
    let host = f.run_with_seats();
    let home: Place = serde_json::from_str(&host_node::door::new_world_place()).expect("a place");
    let place = serde_json::to_string(&home).expect("a place");
    let record = PutRecordInput {
        kind: Name::new("memory.record"),
        text: "the heirloom tomatoes ripen in august".into(),
        fields: Default::default(),
        source: Source::Generated,
        level: 0,
        written_from: Vec::new(),
        origin: b"scout's first note".to_vec(),
    };
    let write = |folder: &Path| seat(&f, &["--as", folder.to_str().expect("a path"), "call", PUT_RECORD.as_str(), "--args-raw", &hex(&record), "--place", &place]);

    // The seats' side never lends this machine's key, and nothing reaches the Gate.
    let before = super::text_forms::quiet_commit(&f);
    let lent = seat(&f, &["call", "people.read", "null"]);
    assert_eq!(lent.status.code(), Some(1), "{}", text(&lent.stdout));
    assert_eq!(json(&lent)["data"]["word"], "host.door_not_the_owners_side", "{}", text(&lent.stdout));
    assert_eq!(commit(&f), before, "nothing was written");

    // A key nobody enrolled is refused with People's word.
    let stranger = f.dir.path().join("stranger");
    let made = seat(&f, &["key", "new", stranger.to_str().expect("a path")]);
    assert!(made.status.success(), "key new: {}", text(&made.stderr));
    let refused = write(&stranger);
    assert_eq!(refused.status.code(), Some(1), "{}", text(&refused.stdout));
    assert_eq!(json(&refused)["data"]["word"], "people.key_not_bound", "{}", text(&refused.stdout));

    // The agent, let in with its own key and given a member's role at the place.
    let folder = f.dir.path().join("scout");
    let scout = let_in_with_own_key(&f, PersonKind::Agent, "Scout", &folder);
    done_or_confirmed(&f, owner(&f, GIVE, &Give::new(Holder::person(scout), Some(roles::MEMBER), Default::default(), Reach::At(home), GrantKind::Ordinary)));
    let found = |f: &Folders| {
        let query = SearchQuery { words: Some("heirloom".into()), vector: None, tables: Vec::new(), limit: 10 };
        let answer = ask(&f.door(), "call", &j!({"verb": "memory.search", "args_raw": hex(&query), "place": home})).expect("the door answers");
        assert_eq!(answer["result"]["answer"], "done", "the Owner's search: {answer}");
        answer["result"]["output_raw"].as_str().expect("the output").contains(&core_base::hex::encode(b"heirloom"))
    };
    let written = write(&folder);
    assert!(written.status.success(), "the agent's write: {} {}", text(&written.stdout), text(&written.stderr));
    let answer = json(&written);
    assert!(acted_as(&answer, scout), "the receipt names the agent as its actor, proved by its own key: {answer}");
    // The core asks a person's yes for every write of an agent: the Owner gives it on his side of the door, and the
    // host's own loop lands the agent's act.
    assert!(matches!(answer["answer"].as_str(), Some("done" | "held")), "{answer}");
    if answer["answer"] == "held" {
        assert!(!found(&f), "a held write is not in the vault yet");
        done_or_confirmed(&f, j!({"result": answer}));
    }
    assert!(found(&f), "the agent's row is found in the vault");
    stop(&f, host);
}

/// A seat's key signs in any number of holders at once (its hooks, its MCP server, a read): the folder's lock guards
/// the making of the key, not the life of one that signs with it. A second making over it is still refused.
#[test]
fn a_key_of_ones_own_is_open_in_several_holders_at_once() {
    use host_node::door::OwnKey;
    let f = Folders::new();
    let folder = f.dir.path().join("seat");
    let made = OwnKey::make(&folder).expect("the key is made");
    let (one, two) = (OwnKey::open(&folder).expect("a first holder beside the maker"), OwnKey::open(&folder).expect("a second holder beside the first"));
    assert!(made.public() == one.public() && one.public() == two.public(), "each holds the one key");
    assert!(OwnKey::make(&folder).is_err_and(|e| e.starts_with("host.key_here")), "nothing is made over a key");
}

/// 3b: a person's own change of a Setting is an act her own key must sign: the Gate answers the first telling
/// `gate.sign_this_first`, the program signs the act it was asked, hands it in and tells the same call again, and
/// the change lands as hers.
#[test]
fn a_call_the_gate_asks_the_device_to_sign_is_signed_and_told_again() {
    let f = Folders::new();
    f.make();
    let host = f.run_with_seats();
    let folder = f.dir.path().join("mia");
    let mia = let_in_with_own_key(&f, PersonKind::Human, "Mia", &folder);
    let powers = [SET, core_grant::judge::setting_key_power(&RECOVERY_WAIT_MS).expect("a key's power")];
    done_or_confirmed(&f, owner(&f, GIVE, &Give::new(Holder::person(mia), None, powers.into_iter().collect(), Reach::Vault, GrantKind::Ordinary)));
    never_ask_for_reversible_work(&f);

    let set = SlotValue { key: RECOVERY_WAIT_MS, place: SettingPlace::Vault, value: SettingValue::Int(86_400_000) };
    let told = seat(&f, &["--as", folder.to_str().expect("a path"), "call", SET.as_str(), "--args-raw", &hex(&set), "--call", "mia's own set"]);
    assert!(told.status.success(), "her set: {} {}", text(&told.stdout), text(&told.stderr));
    assert!(text(&told.stderr).contains("signed 1 act"), "the Gate asked her key to sign one act first: {}", text(&told.stderr));
    let answer = json(&told);
    assert_eq!(answer["answer"], "done", "{answer}");
    assert!(acted_as(&answer, mia), "the receipt names her as its actor: {answer}");

    // Told again under the same name: the call's first answer, and nothing more to sign.
    let again = seat(&f, &["--as", folder.to_str().expect("a path"), "call", SET.as_str(), "--args-raw", &hex(&set), "--call", "mia's own set"]);
    assert!(again.status.success() && !text(&again.stderr).contains("signed"), "{} {}", text(&again.stdout), text(&again.stderr));
    assert_eq!(json(&again)["receipt"], answer["receipt"], "the same call's same answer");
    stop(&f, host);
}

/// M2-04: a pending signing request is read by the seat that asked for it, and by nobody else. Mia's set is answered
/// `gate.sign_this_first`; the frame waiting for her call is read with her key's proof over the challenge of that
/// call. Without a proof (on either side of the door), with Jules's proof for the same call, or with her key's proof
/// over another call's challenge, the readout gives the empty answer any other call gives. Her program then reads,
/// signs and lands the same call.
#[test]
fn a_pending_signing_request_is_read_by_the_seat_that_asked_for_it_alone() {
    use host_node::door::{OwnKey, proofs_as};
    let f = Folders::new();
    f.make();
    let host = f.run_with_seats();
    let mut seats = Vec::new();
    for name in ["Mia", "Jules"] {
        let folder = f.dir.path().join(name);
        let person = let_in_with_own_key(&f, PersonKind::Human, name, &folder);
        let powers = [SET, core_grant::judge::setting_key_power(&RECOVERY_WAIT_MS).expect("a key's power")];
        done_or_confirmed(&f, owner(&f, GIVE, &Give::new(Holder::person(person), None, powers.into_iter().collect(), Reach::Vault, GrantKind::Ordinary)));
        let key = OwnKey::open(&folder).expect("the seat's key");
        seats.push((folder, key));
    }
    never_ask_for_reversible_work(&f);
    let [(folder, mia), (_, jules)] = seats.as_slice() else { panic!("two seats") };
    let proof = |key: &OwnKey, call: &str| proofs_as(&f.seats(), key, &[call.to_string()]).expect("the door gives a challenge").remove(0);
    let read = |side: &Path, params: Value| -> Vec<Value> {
        let answer = ask(side, "acts_to_sign", &params).expect("the door answers");
        answer["result"]["acts"].as_array().cloned().unwrap_or_else(|| panic!("a readout answers its acts: {answer}"))
    };

    let name = "mia's set, waiting for her key";
    let set = SlotValue { key: RECOVERY_WAIT_MS, place: SettingPlace::Vault, value: SettingValue::Int(86_400_000) };
    let told = ask(&f.seats(), "call", &j!({"verb": SET.as_str(), "as": proof(mia, name), "call": name, "args_raw": hex(&set)})).expect("the door answers");
    assert_eq!(told["error"]["data"]["word"], "gate.sign_this_first", "her key must sign her act first: {told}");

    // Not the asking seat: the empty answer.
    assert!(read(&f.seats(), j!({"call": name})).is_empty(), "a readout with no proof reads nothing on the seats' side");
    assert!(read(&f.door(), j!({"call": name})).is_empty(), "nor on the Owner's side: the frame is no key's of this machine");
    assert!(read(&f.seats(), j!({"call": name, "as": proof(jules, name)})).is_empty(), "another seat's proof for her call reads nothing");
    assert!(read(&f.seats(), j!({"call": name, "as": proof(mia, "another call")})).is_empty(), "her key's proof over another call's challenge reads nothing");
    let bad = ask(&f.seats(), "acts_to_sign", &j!({"call": name, "as": {"key": "not a key"}})).expect("the door answers");
    assert_eq!(bad["error"]["code"], -32602, "an `as` that does not read is the frame's error, as at `call`: {bad}");

    // The asking seat: her frame, hers to sign.
    let hers = read(&f.seats(), j!({"call": name, "as": proof(mia, name)}));
    assert_eq!(hers.len(), 1, "one act waits for her key: {hers:?}");
    assert_eq!(hers[0]["signer"], serde_json::to_value(mia.public()).expect("a key"), "the frame is her key's to sign: {hers:?}");

    // Her program reads it as hers, signs it and lands the same call.
    let landed = seat(&f, &["--as", folder.to_str().expect("a path"), "call", SET.as_str(), "--args-raw", &hex(&set), "--call", name]);
    assert!(landed.status.success() && text(&landed.stderr).contains("signed"), "her call lands, signed by her key: {} {}", text(&landed.stdout), text(&landed.stderr));
    assert_eq!(json(&landed)["answer"], "done", "{}", text(&landed.stdout));
    assert!(read(&f.seats(), j!({"call": name, "as": proof(mia, name)})).is_empty(), "nothing waits once it landed");
    stop(&f, host);
}

// M2 review: the two calls below are *allowed* independent seat operations.
// M2-08's booked check, copied unchanged but for q48: since M2-04 the readout answers only to the proof of the key that
// must sign, so each seat presents its OWN proof in it (host_node::door::proofs_as, as its call already does).
#[test]
fn m2_read_each_signing_prompt_while_both_seats_are_waiting() {
    let f = Folders::new(); f.make(); let host = f.run_with_seats();
    let mut seats = vec![];
    for name in ["Mia", "Jules"] {
        let folder = f.dir.path().join(name);
        let person = let_in_with_own_key(&f, PersonKind::Human, name, &folder);
        let powers = [SET, core_grant::judge::setting_key_power(&RECOVERY_WAIT_MS).unwrap()];
        done_or_confirmed(&f, owner(&f, GIVE, &Give::new(Holder::person(person), None, powers.into_iter().collect(), Reach::Vault, GrantKind::Ordinary)));
        seats.push((name, host_node::door::OwnKey::open(&folder).unwrap()));
    }
    never_ask_for_reversible_work(&f);
    let arg = SlotValue { key: RECOVERY_WAIT_MS, place: SettingPlace::Vault, value: SettingValue::Int(86_400_000) };
    for (name, key) in &seats {
        let proof = host_node::door::proofs_as(&f.seats(), key, &[name.to_string()]).unwrap();
        let req = j!({"verb":SET.as_str(), "as":proof[0], "call":name, "args_raw":hex(&arg)});
        let r = ask(&f.seats(), "call", &req).unwrap();
        assert_eq!(r["error"]["data"]["word"], "gate.sign_this_first");
    }
    let counts: Vec<_> = seats.iter().map(|(name, key)| {
        let proof = host_node::door::proofs_as(&f.seats(), key, &[name.to_string()]).unwrap();
        ask(&f.seats(), "acts_to_sign", &j!({"call":name, "as":proof[0]})).unwrap()["result"]["acts"].as_array().unwrap().len()
    }).collect();
    stop(&f, host);
    assert_eq!(counts, [1,1], "each seat's promised frame is waiting for its own call");
}

/// M2-08, the piece: two authorized writes waiting to be signed at once are both signed. Mia and Jules may each set a
/// Setting their own key must sign; both calls are answered `gate.sign_this_first` before either is signed, so a
/// frame waits for each call at once. Their two programs then run at the same moment, each reading, signing and
/// handing in its own frames and telling its own call again: both calls land, signed by the key of each, and nothing
/// waits for either call afterwards.
#[test]
fn two_authorized_writes_waiting_to_be_signed_at_once_are_both_signed() {
    use host_node::door::{OwnKey, proofs_as};
    let f = Folders::new();
    f.make();
    let host = f.run_with_seats();
    let mut seats = Vec::new();
    for name in ["Mia", "Jules"] {
        let folder = f.dir.path().join(name);
        let person = let_in_with_own_key(&f, PersonKind::Human, name, &folder);
        let powers = [SET, core_grant::judge::setting_key_power(&RECOVERY_WAIT_MS).expect("a key's power")];
        done_or_confirmed(&f, owner(&f, GIVE, &Give::new(Holder::person(person), None, powers.into_iter().collect(), Reach::Vault, GrantKind::Ordinary)));
        let key = OwnKey::open(&folder).expect("the seat's key");
        seats.push((format!("{name}'s set, waiting with the other's"), folder, person, key));
    }
    never_ask_for_reversible_work(&f);
    let set = SlotValue { key: RECOVERY_WAIT_MS, place: SettingPlace::Vault, value: SettingValue::Int(86_400_000) };
    let waiting = |name: &str, key: &OwnKey| -> usize {
        let proof = proofs_as(&f.seats(), key, &[name.to_string()]).expect("the door gives a challenge").remove(0);
        let answer = ask(&f.seats(), "acts_to_sign", &j!({"call": name, "as": proof})).expect("the door answers");
        answer["result"]["acts"].as_array().unwrap_or_else(|| panic!("a readout answers its acts: {answer}")).len()
    };

    // Both writes wait for their keys at once.
    for (name, _, _, key) in &seats {
        let proof = proofs_as(&f.seats(), key, &[name.clone()]).expect("the door gives a challenge").remove(0);
        let told = ask(&f.seats(), "call", &j!({"verb": SET.as_str(), "as": proof, "call": name, "args_raw": hex(&set)})).expect("the door answers");
        assert_eq!(told["error"]["data"]["word"], "gate.sign_this_first", "{name}: the key must sign the act first: {told}");
    }
    for (name, _, _, key) in &seats {
        assert_eq!(waiting(name, key), 1, "{name}: one frame waits for this call while the other call's waits too");
    }

    // Both programs at the same moment: each signs its own frames and lands its own call.
    let barrier = std::sync::Barrier::new(seats.len());
    let landed: Vec<Output> = std::thread::scope(|scope| {
        let jobs: Vec<_> = seats
            .iter()
            .map(|(name, folder, _, _)| {
                let (barrier, set) = (&barrier, &set);
                let f = &f;
                scope.spawn(move || {
                    barrier.wait();
                    seat(f, &["--as", folder.to_str().expect("a path"), "call", SET.as_str(), "--args-raw", &hex(set), "--call", name])
                })
            })
            .collect();
        jobs.into_iter().map(|job| job.join().expect("a seat's program")).collect()
    });
    for ((name, _, person, key), told) in seats.iter().zip(&landed) {
        assert!(told.status.success() && text(&told.stderr).contains("signed"), "{name}: the call lands, signed by its own key: {} {}", text(&told.stdout), text(&told.stderr));
        let answer = json(told);
        assert_eq!(answer["answer"], "done", "{name}: {answer}");
        assert!(acted_as(&answer, *person), "{name}: the receipt names its own seat: {answer}");
        assert_eq!(waiting(name, key), 0, "{name}: nothing waits once it landed");
    }
    stop(&f, host);
}

/// Several calls in one request at the door (`calls`, the challenges of all of them asked in one request before):
/// each is proved by the caller's own key over its own challenge and answered as `call` answers it. One of them that
/// names no key is not carried on the seats' side, and the others are.
#[test]
fn several_calls_in_one_request_are_each_proved_and_each_answered() {
    let f = Folders::new();
    f.make();
    let host = f.run_with_seats();
    let folder = f.dir.path().join("mia");
    let mia = let_in_with_own_key(&f, PersonKind::Human, "Mia", &folder);
    done_or_confirmed(&f, owner(&f, GIVE, &Give::new(Holder::person(mia), Some(roles::MEMBER), Default::default(), Reach::Vault, GrantKind::Ordinary)));
    let key = host_node::door::OwnKey::open(&folder).expect("her key");
    let names = ["mia's first".to_string(), "mia's second".to_string()];
    let proofs = host_node::door::proofs_as(&f.seats(), &key, &names).expect("the door answers");
    let calls = [
        j!({"verb": OPEN_ASKS.as_str(), "args": null, "call": names[0], "as": proofs[0]}).to_string(),
        j!({"verb": OPEN_ASKS.as_str(), "args": null}).to_string(),
        j!({"verb": OPEN_ASKS.as_str(), "args": null, "call": names[1], "as": proofs[1]}).to_string(),
    ];
    let answers = host_node::door::ask_calls(&f.seats(), &calls).expect("the door answers");
    for proved in [&answers[0], &answers[2]] {
        assert_eq!(proved["result"]["answer"], "done", "{proved}");
        assert!(acted_as(&proved["result"], mia), "the receipt names her as its actor: {proved}");
    }
    assert_eq!(answers[1]["error"]["data"]["word"], "host.door_not_the_owners_side", "{}", answers[1]);
    stop(&f, host);
}

/// The start hook prints each open ask with its identifier, and the identifier is no secret: the Gate's judgement of
/// the caller protects an ask. A second person with a key of their own (a human, then an agent; each a member at the
/// vault) who holds the identifier and the effect of an ask of the Owner's is not shown it (by `checkin.open_asks`,
/// by the start hook, by the row's key) and does not answer it; the ask stays open for the Owner, whose own start
/// hook prints it with its identifier and its effect, and whose answer settles it.
#[test]
fn an_ask_is_kept_from_a_second_person_by_the_gates_judgement_not_by_a_secret_identifier() {
    let place = host_node::door::new_world_place();
    let hook = |command: &mut Command| proofs_host::output_of(command.args(["hook", "start"]).env_remove("ONEIRON_AS").env_remove("ONEIRON_PLACE").env_remove("ONEIRON_ROOM"));
    // Each in a vault of their own: the Owner is then the one person an agent's held act can ask.
    for (kind, label) in [(PersonKind::Human, "mia"), (PersonKind::Agent, "scout")] {
        let f = Folders::new();
        f.make();
        let host = f.run_with_seats();
        let folder = f.dir.path().join(label);
        let agent = matches!(kind, PersonKind::Agent);
        let second = let_in_with_own_key(&f, kind, label, &folder);
        done_or_confirmed(&f, owner(&f, GIVE, &Give::new(Holder::person(second), Some(roles::MEMBER), Default::default(), Reach::Vault, GrantKind::Ordinary)));
        let folder = folder.to_str().expect("a path");

        // An ask of the Owner's: one more key of that person, whose enrolment is held for the Owner's own confirm.
        let person = serde_json::to_value(second).expect("an id");
        let more = f.dir.path().join(format!("{label}-more"));
        let made = seat(&f, &["key", "new", more.to_str().expect("a path"), "--person", person.as_str().expect("an id in text")]);
        assert!(made.status.success(), "key new: {}", text(&made.stderr));
        let enrol = ask(&f.door(), "call", &j!({"verb": ENROL_KEY.as_str(), "args_raw": json(&made)["args_raw"]})).expect("the door answers");
        assert_eq!(enrol["result"]["answer"], "held", "the enrolment of a key is held for the Owner's confirm: {enrol}");
        let asks: Vec<OpenAskSeen> = done(&owner(&f, OPEN_ASKS, &()));
        let [seen] = asks.as_slice() else { panic!("the Owner has one open ask: {asks:?}") };
        let (id, effect) = (serde_json::to_value(seen.ask).expect("an id"), serde_json::to_value(seen.effect).expect("an id"));
        let (id, effect) = (id.as_str().expect("an id in text"), effect.as_str().expect("an id in text"));

        // The Owner's start hook prints the ask with its identifier and the effect `checkin.answer` takes.
        let owners = hook(Command::new(PROGRAM).env("ONEIRON_DOOR", f.door()));
        let printed = text(&owners.stdout);
        assert!(owners.status.success() && printed.contains(&format!("- open ask {id} (")) && printed.contains(effect), "{label}: the Owner's hook: {printed} {}", text(&owners.stderr));

        // The second person is not shown it: not among their open asks, not by their start hook, not by the row's key.
        let listed = seat(&f, &["--as", folder, "call", OPEN_ASKS.as_str(), "null"]);
        assert!(listed.status.success(), "{label}: their open asks: {} {}", text(&listed.stdout), text(&listed.stderr));
        let theirs: Vec<OpenAskSeen> = done(&j!({"result": json(&listed)}));
        assert!(theirs.iter().all(|a| a.ask != seen.ask), "{label} is shown an ask that is not addressed to them: {theirs:?}");
        let hooked = hook(Command::new(PROGRAM).args(["--as", folder]).env("ONEIRON_DOOR", f.seats()));
        assert!(hooked.status.success() && !text(&hooked.stdout).contains(id), "{label}: their hook: {} {}", text(&hooked.stdout), text(&hooked.stderr));
        let row = seat(&f, &["--as", folder, "call", READ_ROW.as_str(), "--args-raw", &hex(&core_checkin::ask::ask_key(seen.ask)), "--place", &place]);
        assert!(row.status.success(), "{label}: the row by its key: {} {}", text(&row.stdout), text(&row.stderr));
        let row: Option<SeenRow> = done(&j!({"result": json(&row)}));
        assert!(row.is_none(), "{label} reads the ask's row by its key: {row:?}");

        // With the identifier and the effect in hand, their answer is refused. An agent's act first waits for a
        // person's yes (it is held, with an ask of its own): the Owner says yes to it, the host's loop runs it, and
        // the same call told again says its refusal.
        let confirm = AnswerArgs { ask: seen.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: seen.effect };
        let call = format!("the answer of {label}");
        let answer = || seat(&f, &["--as", folder, "call", ANSWER.as_str(), "--args-raw", &hex(&confirm), "--call", &call]);
        let mut answered = answer();
        if agent {
            assert_eq!(json(&answered)["answer"], "held", "{label}: an agent's act waits for a person's yes: {}", text(&answered.stdout));
            let open: Vec<OpenAskSeen> = done(&owner(&f, OPEN_ASKS, &()));
            let [its] = open.iter().filter(|a| a.ask != seen.ask).collect::<Vec<_>>()[..] else { panic!("{label}: one ask of the held act: {open:?}") };
            let yes = AnswerArgs { ask: its.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: its.effect };
            let _: () = done(&owner(&f, ANSWER, &yes));
            let start = Instant::now();
            while answered.status.success() && json(&answered)["answer"] == "held" {
                assert!(start.elapsed() < Duration::from_secs(20), "{label}: the held act ends within 20 s of the Owner's yes: {}", text(&answered.stdout));
                std::thread::sleep(Duration::from_millis(50));
                answered = answer();
            }
        }
        assert_eq!(answered.status.code(), Some(1), "{label}: their answer is refused: {} {}", text(&answered.stdout), text(&answered.stderr));
        assert!(json(&answered)["data"]["word"].is_string(), "{label}: refused in the Gate's word: {}", text(&answered.stdout));
        let still: Vec<OpenAskSeen> = done(&owner(&f, OPEN_ASKS, &()));
        assert!(still.iter().any(|a| a.ask == seen.ask), "{label}: the ask stays open for the Owner: {still:?}");

        // The Owner's answer settles it, and his hook prints it no more.
        let _: () = done(&owner(&f, ANSWER, &confirm));
        let after = hook(Command::new(PROGRAM).env("ONEIRON_DOOR", f.door()));
        assert!(after.status.success() && !text(&after.stdout).contains(id), "{label}: the Owner's hook after his answer: {}", text(&after.stdout));
        stop(&f, host);
    }
}

// M2-20 of the batch read of M2, its booked check copied unchanged: the holder of a Grant gives it up with no power
// over anyone else's (DEC-0006 invariant 9, P-GATE-010).
#[test]
fn m2_member_can_renounce_its_own_grant() {
    use core_gate::core_body::part_b::grant::{Shown, SHOW, TAKE_BACK};
    let f = Folders::new(); f.make(); let host = f.run_with_seats();
    let folder = f.dir.path().join("mia");
    let mia = let_in_with_own_key(&f, PersonKind::Human, "Mia", &folder);
    done_or_confirmed(&f, owner(&f, GIVE, &Give::new(Holder::person(mia), Some(roles::MEMBER), Default::default(), Reach::Vault, GrantKind::Ordinary)));
    never_ask_for_reversible_work(&f);
    let shown = seat(&f, &["--as", folder.to_str().unwrap(), "call", SHOW.as_str(), "null"]);
    let grants: Shown = done(&j!({"result": json(&shown)}));
    let grant = grants.grants.iter().find(|(g,_)| g.holder == Holder::person(mia)).unwrap().0.id;
    let res = seat(&f, &["--as", folder.to_str().unwrap(), "call", TAKE_BACK.as_str(), "--args-raw", &hex(&core_grant::fold::TakeBack {grant})]);
    let word = json(&res).pointer("/data/word").cloned();
    stop(&f, host);
    assert!(res.status.success(), "a grantee renounces its own member grant: {word:?}");
}

/// M2-20, what the take-back of one's own reaches: a member gives up its OWN Grant and nobody else's. Mia's take-back
/// of Jules's Grant is refused for the power she does not hold, and his Grant stands; her take-back of her own is
/// done, its receipt names her as the actor, the Owner's `grant.show` shows her Grant ended and his standing, and she
/// holds nothing after it (her next read is refused).
#[test]
fn a_member_gives_up_its_own_grant_and_nobody_elses() {
    use core_gate::core_body::part_b::grant::{SHOW, Shown, TAKE_BACK};
    use core_grant::GrantState;
    let f = Folders::new();
    f.make();
    let host = f.run_with_seats();
    let mut members = Vec::new();
    for name in ["Mia", "Jules"] {
        let folder = f.dir.path().join(name);
        let person = let_in_with_own_key(&f, PersonKind::Human, name, &folder);
        done_or_confirmed(&f, owner(&f, GIVE, &Give::new(Holder::person(person), Some(roles::MEMBER), Default::default(), Reach::Vault, GrantKind::Ordinary)));
        members.push((folder, person));
    }
    never_ask_for_reversible_work(&f);
    let [(folder, mia), (_, jules)] = members.as_slice() else { panic!("two members") };
    let folder = folder.to_str().expect("a path");
    let shown = || -> Shown { done(&owner(&f, SHOW, &())) };
    let grant_of = |who: PersonId| shown().grants.iter().find(|(g, _)| g.holder == Holder::person(who)).map(|(g, s)| (g.id, *s)).expect("a Grant of the member");
    let state_of = |who: PersonId| shown().grants.iter().find(|(g, _)| g.holder == Holder::person(who)).map(|(_, s)| *s).expect("a Grant of the member");
    let ((hers, _), (his, _)) = (grant_of(*mia), grant_of(*jules));
    let take_back = |grant| seat(&f, &["--as", folder, "call", TAKE_BACK.as_str(), "--args-raw", &hex(&core_grant::fold::TakeBack { grant })]);

    let refused = take_back(his);
    assert!(!refused.status.success(), "a member does not take back another member's Grant: {}", text(&refused.stdout));
    assert_eq!(json(&refused).pointer("/data/word").and_then(Value::as_str), Some("grant.missing_power"), "{}", text(&refused.stdout));
    assert_eq!(state_of(*jules), GrantState::Standing, "his Grant stands");

    let given_up = take_back(hers);
    assert!(given_up.status.success(), "she gives up her own: {} {}", text(&given_up.stdout), text(&given_up.stderr));
    let answer = json(&given_up);
    assert_eq!(answer["answer"], "done", "{answer}");
    assert!(acted_as(&answer, *mia), "the act is recorded as hers: {answer}");
    assert_eq!(state_of(*mia), GrantState::Ended, "her Grant is ended");
    assert_eq!(state_of(*jules), GrantState::Standing, "his Grant still stands");
    let after = seat(&f, &["--as", folder, "call", SHOW.as_str(), "null"]);
    assert!(!after.status.success(), "she holds nothing after it: {}", text(&after.stdout));
    stop(&f, host);
}

/// q58 (row held-write-yes-lands): a held write the Owner approved lands when its seat tells it again. Two agent seats,
/// with no mode row of the Owner's that lets their work go with no ask, each tell `setting.set` over a Setting their
/// own key must sign: both are held for the Owner's yes. He answers the first yes once (ApproveOnce, by hand) and the
/// second no. The first seat's program tells the SAME call again: it is the approved act, its own key signs it, it
/// lands once as that seat, and the value reads back; the same call told again gives its first answer. Told a third
/// time (a new call of the same act) it is a new ask and the value stands as it landed. The second seat's call stays
/// refused after the no. The first seat's act told by the second seat is an ask of its own and lands nothing.
#[test]
fn a_held_write_the_owner_approved_lands_once_when_its_seat_tells_it_again() {
    use core_gate::core_body::part_a::setting::READ as SETTING_READ;
    use core_pack_api::decls::setting::ValueInForce;
    use host_node::door::{OwnKey, proofs_as};
    let f = Folders::new();
    f.make();
    let host = f.run_with_seats();
    let mut seats = Vec::new();
    for (name, value) in [("Scout", 86_401_000), ("Heron", 86_402_000)] {
        let folder = f.dir.path().join(name);
        let person = let_in_with_own_key(&f, PersonKind::Agent, name, &folder);
        let powers = [SET, core_grant::judge::setting_key_power(&RECOVERY_WAIT_MS).expect("a key's power")];
        done_or_confirmed(&f, owner(&f, GIVE, &Give::new(Holder::person(person), None, powers.into_iter().collect(), Reach::Vault, GrantKind::Ordinary)));
        let key = OwnKey::open(&folder).expect("the seat's key");
        seats.push((folder, person, key, value, format!("{name}'s held set")));
    }
    let set = |value: i64| SlotValue { key: RECOVERY_WAIT_MS, place: SettingPlace::Vault, value: SettingValue::Int(value) };
    // One telling at the seats' side, proved by the seat's own key: the answer line as it came.
    let tell = |key: &OwnKey, name: &str, value: i64| -> Value {
        let proof = proofs_as(&f.seats(), key, &[name.to_string()]).expect("the door gives a challenge").remove(0);
        ask(&f.seats(), "call", &j!({"verb": SET.as_str(), "as": proof, "call": name, "args_raw": hex(&set(value))})).expect("the door answers")
    };
    let program = |folder: &Path, name: &str, value: i64| seat(&f, &["--as", folder.to_str().expect("a path"), "call", SET.as_str(), "--args-raw", &hex(&set(value)), "--call", name]);
    let value_now = || done::<ValueInForce>(&owner(&f, SETTING_READ, &RECOVERY_WAIT_MS)).value;
    let asks_of = |person: PersonId| done::<Vec<OpenAskSeen>>(&owner(&f, OPEN_ASKS, &())).into_iter().filter(|a| a.asker == person).collect::<Vec<_>>();
    let before = value_now();
    let [(scout_folder, scout, scout_key, scout_value, scout_call), (_, heron, heron_key, heron_value, heron_call)] = seats.as_slice() else { panic!("two seats") };

    for (_, person, key, value, name) in &seats {
        let told = tell(key, name, *value);
        assert_eq!(told["result"]["answer"], "held", "{name}: an agent's change of a vault Setting waits for a person's yes: {told}");
        assert_eq!(asks_of(*person).len(), 1, "{name}: one ask of its held call");
    }
    let (yes, no) = (asks_of(*scout).remove(0), asks_of(*heron).remove(0));
    for (seen, reply) in [(&yes, Reply::ApproveOnce), (&no, Reply::Deny)] {
        let _: () = done(&owner(&f, ANSWER, &AnswerArgs { ask: seen.ask, reply, proof: ProofKind::ConfirmByHand, effect: seen.effect }));
    }

    // The approved act, told again by its seat under the same call: signed by its own key, it lands once.
    let landed = program(scout_folder, scout_call, *scout_value);
    assert!(landed.status.success() && text(&landed.stderr).contains("signed"), "the approved set lands, signed by its seat's own key: {} {}", text(&landed.stdout), text(&landed.stderr));
    let answer = json(&landed);
    assert_eq!(answer["answer"], "done", "{answer}");
    assert!(acted_as(&answer, *scout), "the receipt names the seat as its actor: {answer}");
    assert_eq!(value_now(), SettingValue::Int(*scout_value), "the value the seat set reads back");
    let again = program(scout_folder, scout_call, *scout_value);
    assert!(again.status.success() && !text(&again.stderr).contains("signed"), "{} {}", text(&again.stdout), text(&again.stderr));
    assert_eq!(json(&again)["receipt"], answer["receipt"], "the same call's same answer: it landed once");

    // Told a third time, as a new call of the same act: the yes is used up, so it is a new ask.
    let third = tell(scout_key, &format!("{scout_call}, a third time"), *scout_value);
    assert_eq!(third["result"]["answer"], "held", "the same act told again after it landed is a new ask: {third}");
    let new_asks = asks_of(*scout);
    assert!(new_asks.len() == 1 && new_asks[0].ask != yes.ask, "one new ask of the seat, not the spent one: {:?}", new_asks.iter().map(|a| a.ask).collect::<Vec<_>>());
    assert_eq!(value_now(), SettingValue::Int(*scout_value), "the value stands as it landed, once");

    // The second seat's call after the Owner's no: refused, never done (held until the host's loop drops it).
    let start = Instant::now();
    let refused = loop {
        let told = tell(heron_key, heron_call, *heron_value);
        assert_ne!(told["result"]["answer"], "done", "a call the Owner said no to never lands: {told}");
        if told.get("error").is_some() {
            break told;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "the refused call is dropped by the host's loop within 20 s: {told}");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(refused["error"]["data"]["word"], "gate.ask_denied",
        "after the no the same act stays refused: {refused}");
    let refused_by_program = program(&seats[1].0, heron_call, *heron_value);
    assert!(!refused_by_program.status.success(), "its program lands nothing either: {}", text(&refused_by_program.stdout));

    // The first seat's act told by the second seat: an ask of its own, and the first seat's yes is not used for it.
    let theirs = tell(heron_key, "Heron tells Scout's set", *scout_value);
    assert_eq!(theirs["result"]["answer"], "held", "another seat's telling of the same act asks for itself: {theirs}");
    let heron_asks = asks_of(*heron);
    assert!(heron_asks.len() == 1 && heron_asks[0].ask != yes.ask && heron_asks[0].ask != no.ask, "an ask of its own: {:?}", heron_asks.iter().map(|a| a.ask).collect::<Vec<_>>());
    assert_eq!(value_now(), SettingValue::Int(*scout_value));
    assert_ne!(before, SettingValue::Int(*scout_value), "the value changed only by the landing");
    stop(&f, host);
}
