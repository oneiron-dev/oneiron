//! `keepsake.talk` through the installed Gate. The host's end of the model slot is a recorder
//! around local inference's codec: it keeps what it is handed and answers as a test says.

mod support;

use core_gate::core_body::part_a::scope::{self, History, Nothing, RoomAdd};
use core_gate::core_body::part_a::setting;
use core_gate::core_body::part_b::people::{self, PutOutArgs};
use core_gate::types::{CallId, CallReq, LocalPort, ReceiptEnd};
use core_gate::words::NOT_AVAILABLE_HERE;
use core_grant::Reach;
use core_grant::words::MISSING_POWER;
use core_pack::verbs::{SWITCH_OFF, SWITCH_ON};
use core_pack::words::ROUTE_HALTED;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{BlobHash, Row, RowKey};
use core_pack_api::{ActInput, HookAt};
use core_people::acts::PutOutHow;
use host_node::forms::Forms;
use pack_keepsake::forms::{
    Branch, BranchesReply, CopyReply, Finish, ListReply, PlaceArgs, ReadReply, Reply, ReplyState,
    TalkArgs, WhichArgs, names,
};
use pack_keepsake::{MAX_BRANCHES, MAX_OUTPUT_TOKENS, body, declaration, verbs, words};
use pack_local_inference::vault_bytes::{
    self as peer, BranchFinish, ContinuationReply, ContinuationRequest,
};
use pack_model_routing::{continuation as routing, port};
use proofs_host::calling_pack::{self, Called};
use proofs_host::{Build, Machine, Vault, decode, done, host_account, refused};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use support::{decision, gguf_v3, proposal, require_yes};

const PREFIX: &str = "  The winter we kept you,\n";
const SUFFIX: &str = " it snowed until March";

type Answers = fn(&ContinuationRequest) -> Result<Vec<u8>, Refusal>;

/// The host's end of the slot.
struct Slot {
    heard: Mutex<Vec<Vec<u8>>>,
    answers: Mutex<Answers>,
}

impl Slot {
    fn answering(&self, answers: Answers) {
        *self.answers.lock().unwrap() = answers;
    }

    /// The frames handed over since the last look.
    fn heard(&self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.heard.lock().unwrap())
    }
}

impl LocalPort for Slot {
    fn call(&self, operation: &Name, frame: &[u8]) -> Result<Vec<u8>, Refusal> {
        let request = peer::decode_request(operation, frame).expect("the peer admits the frame");
        self.heard.lock().unwrap().push(frame.to_vec());
        let answers = *self.answers.lock().unwrap();
        answers(&request)
    }
}

/// One branch for each seed in order. All but the second are the same empty draw.
fn draws(request: &ContinuationRequest) -> ContinuationReply {
    let mut seed = request.seed;
    let mut branches = Vec::new();
    for i in 0..request.n {
        let second = i == 1;
        branches.push(peer::Branch {
            seed,
            text: if second { SUFFIX } else { "" }.into(),
            finish: if second {
                BranchFinish::Length
            } else {
                BranchFinish::Stop
            },
        });
        seed = if seed == u32::MAX - 1 { 0 } else { seed + 1 };
    }
    ContinuationReply {
        hash: request.hash,
        branches,
    }
}

fn every_branch(request: &ContinuationRequest) -> Result<Vec<u8>, Refusal> {
    Ok(peer::encode_answer(request, &draws(request)).expect("a whole answer"))
}

/// What `every_branch` is to the caller of a talk.
fn branches(id: Id, seeds: &[u32]) -> BranchesReply {
    let branch = |(i, &seed): (usize, &u32)| Branch {
        seed,
        text: if i == 1 { SUFFIX } else { "" }.into(),
        finish: if i == 1 { Finish::Length } else { Finish::Stop },
    };
    BranchesReply {
        id,
        branches: seeds.iter().enumerate().map(branch).collect(),
    }
}

fn home() -> Place {
    core_vault::log::log_place()
}

fn test_id(label: &str) -> Id {
    Id::of(Purpose::new("keepsake.branches_test"), &[label.as_bytes()])
}

fn room() -> Place {
    Place {
        relationship: Axis::One(test_id("room")),
        ..home()
    }
}

/// The two packs a talk needs, with a recorder at the host's end of the slot.
fn open() -> (Vault, Arc<Slot>) {
    let model = pack_model_routing::declaration();
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(model.clone(), pack_model_routing::body());
    let mut vault = Vault::open(build);
    vault.install(&declaration());
    vault.install(&model);
    vault.never_ask_for_reversible_work();
    let slot = Arc::new(Slot {
        heard: Mutex::default(),
        answers: Mutex::new(every_branch),
    });
    link(&mut vault, &slot);
    (vault, slot)
}

/// Opens the vault again with `slot` behind the port. The shared build has no local ports, so the
/// host is opened here, and one of another machine stands in while the folder is free.
fn link(vault: &mut Vault, slot: &Arc<Slot>) {
    let aside = Machine::new();
    std::mem::replace(vault.host(), aside.open()).close();
    let mut opening = vault.machine.opening();
    opening.compiled = vault.build.compiled.clone();
    opening.bodies = vault.build.bodies.clone();
    opening.ports.local.insert(port::SLOT, slot.clone());
    std::mem::replace(vault.host(), proofs_host::open(opening)).close();
}

fn file() -> Vec<u8> {
    gguf_v3(b"whole model\0\xff")
}

fn keep(vault: &mut Vault, parents: Vec<Id>, place: Place) -> Id {
    let kept: Reply = vault.owner(
        verbs::PROPOSE,
        &proposal("Snowdrop", parents, file()),
        place,
    );
    assert_eq!(kept.state, ReplyState::Kept);
    kept.id
}

fn keep_own(vault: &mut Vault) -> Id {
    let owner = vault.owner_person().0;
    keep(vault, vec![owner], home())
}

fn ask(id: Id) -> TalkArgs {
    TalkArgs {
        id,
        text: PREFIX.into(),
        temperature: 0.75,
        top_k: 40,
        top_p: 0.9,
        max_output_tokens: 32,
        seed: 7,
        n: 3,
    }
}

fn talk(vault: &mut Vault, args: &TalkArgs) -> BranchesReply {
    vault.owner(verbs::TALK, args, home())
}

fn refuse(vault: &mut Vault, args: &TalkArgs) -> Refusal {
    refused(vault.owner_answer(verbs::TALK, args, home()))
}

fn set(vault: &mut Vault, key: Name, value: i64) {
    let answer = vault.set(None, key, Value::Int(value));
    vault.done_or_confirmed(answer, &setting::SET);
}

fn read(vault: &mut Vault, id: Id) -> ReadReply {
    vault.owner(verbs::READ, &WhichArgs { id }, home())
}

/// Every stored row. The vault is closed to read them, then opened again with its slot.
fn rows(vault: &mut Vault, slot: &Arc<Slot>) -> BTreeMap<RowKey, Row> {
    let rows = vault.stored_rows().into_iter().collect();
    vault.reopen();
    link(vault, slot);
    rows
}

fn naming(rows: &BTreeMap<RowKey, Row>, what: &[u8]) -> Vec<RowKey> {
    let holds = |bytes: &[u8]| bytes.windows(what.len()).any(|at| at == what);
    let named = rows
        .iter()
        .filter(|(key, row)| holds(&key.key) || holds(&row.body));
    named.map(|(key, _)| key.clone()).collect()
}

#[test]
fn the_slot_hears_the_file_and_text_once_and_every_branch_comes_back_in_seed_order() {
    let (mut vault, slot) = open();
    let id = keep_own(&mut vault);
    let last = 4_294_967_294;
    for (text, seed, drawn) in [
        (PREFIX, 7, vec![7, 8, 9]),
        ("", last - 1, vec![last - 1, last, 0, 1]),
        (" \t\n", last, vec![last]),
    ] {
        let args = TalkArgs {
            text: text.into(),
            seed,
            n: drawn.len() as u32,
            ..ask(id)
        };
        assert_eq!(talk(&mut vault, &args), branches(id, &drawn));
        // The model pack's own form, so the two packs agree on every byte.
        let wire = routing::ContinuationRequest {
            hash: BlobHash::of(&file()),
            size: file().len() as u64,
            bytes: file(),
            text: text.into(),
            temperature: 0.75,
            top_k: 40,
            top_p: 0.9,
            max_output_tokens: 32,
            seed,
            n: args.n,
        };
        assert_eq!(slot.heard(), [postcard::to_allocvec(&wire).unwrap()]);
    }
}

#[test]
fn the_talk_forms_have_one_shape_in_json_and_one_order_in_postcard() {
    let core = core_gate::tables::core_decl().expect("core declaration");
    let forms = Forms::of(&core, &[declaration()], &[pack_keepsake::forms]);
    let request = |json: Json| forms.rpc_request_bytes(&verbs::TALK, json).unwrap();
    let id = test_id("model");
    let object = json!({
        "id": id.to_hex(), "text": PREFIX, "temperature": 0.75, "top_k": 40, "top_p": 0.5,
        "max_output_tokens": 32, "seed": 4_294_967_294_u32, "n": 3
    });
    let positional = (
        id,
        PREFIX,
        0.75_f32,
        40_u32,
        0.5_f32,
        32_u32,
        4_294_967_294_u32,
        3_u32,
    );
    let wire = request(object.clone()).expect("the form reads");
    assert_eq!(wire, postcard::to_allocvec(&positional).unwrap());
    let args: TalkArgs = decode(&wire);
    assert_eq!(serde_json::to_value(&args).unwrap(), object);

    // Every field is asked for, by name, in its own type.
    for (field, value) in object.as_object().unwrap() {
        let mut without = object.clone();
        without.as_object_mut().unwrap().remove(field);
        assert!(request(without).is_err(), "{field} is asked for");
        let mut other = object.clone();
        other[field] = json!([value]);
        assert!(request(other).is_err(), "{field} has one type");
    }
    let mut more = object.clone();
    more["model"] = json!("a-model");
    let by_position = serde_json::to_value(positional).unwrap();
    for bad in [more, by_position, json!(null)] {
        assert!(request(bad).is_err());
    }
    // A model is shown each of those fields, and may name the id by the short one it knows.
    let schema = forms.schema(&names::TALK).expect("the form is walked");
    let shown = schema["properties"].as_object().unwrap();
    assert!(shown.keys().eq(object.as_object().unwrap().keys()));
    assert_eq!(schema["required"].as_array().unwrap().len(), shown.len());
    let known = Arc::new(move |short: &str| (short == "m3").then_some(id));
    let to_model = forms.clone().with_model_ids(known, Arc::new(|_| None));
    let mut by_short_id = object.clone();
    by_short_id["id"] = json!("m3");
    let written_out = to_model.rpc_request_bytes(&verbs::TALK, by_short_id);
    assert_eq!(written_out.unwrap(), Ok(wire));

    let positional = (id, vec![(9_u32, "", 0_u32), (0, SUFFIX, 1)]);
    let wire = postcard::to_allocvec(&positional).unwrap();
    let object = json!({"id": id.to_hex(), "branches": [
        {"seed": 9, "text": "", "finish": "stop"},
        {"seed": 0, "text": SUFFIX, "finish": "length"},
    ]});
    let shown = forms.rpc_result_value(&verbs::TALK, &wire).unwrap();
    assert_eq!(shown, object);
    let reply: BranchesReply = serde_json::from_value(shown).unwrap();
    assert_eq!(reply, branches(id, &[9, 0]));
    assert_eq!(postcard::to_allocvec(&reply).unwrap(), wire);
    for (at, bad) in [
        ("", json!([id.to_hex(), []])),
        ("/branches/0", json!([9, "", "stop"])),
        ("/branches/0/finish", json!({"stop": null})),
        ("/branches/0/finish", json!("Stop")),
        ("/branches/0/finish", json!("cancelled")),
        ("/branches/0/seed", json!(-1)),
        ("/branches/1", json!({"seed": 0, "text": SUFFIX})),
    ] {
        let mut changed = object.clone();
        *changed.pointer_mut(at).unwrap() = bad;
        assert!(serde_json::from_value::<BranchesReply>(changed).is_err());
    }
    let schema = forms.schema(&names::BRANCHES).expect("the form is walked");
    let shown = &schema["properties"]["branches"]["items"];
    assert_eq!(shown["required"], json!(["seed", "text", "finish"]));
    assert_eq!(
        shown["properties"]["finish"],
        json!({"type": "string", "description": "stop or length"})
    );
}

#[test]
fn a_request_no_draw_can_use_is_refused_and_the_edges_of_the_domain_are_not() {
    let (mut vault, slot) = open();
    let id = keep_own(&mut vault);
    let changes: [fn(&mut TalkArgs); 10] = [
        |args| args.temperature = -0.1,
        |args| args.temperature = f32::NAN,
        |args| args.temperature = f32::INFINITY,
        |args| args.top_p = 0.0,
        |args| args.top_p = -0.5,
        |args| args.top_p = 1.1,
        |args| args.top_p = f32::NAN,
        |args| args.max_output_tokens = 0,
        |args| args.seed = u32::MAX,
        |args| args.n = 0,
    ];
    for change in changes {
        let mut args = ask(id);
        change(&mut args);
        let denial = refuse(&mut vault, &args);
        assert_eq!(denial.word, words::INVALID, "{args:?}");
    }
    let whole = postcard::to_allocvec(&ask(id)).unwrap();
    let (_, short) = whole.split_last().unwrap();
    for args in [[&whole[..], &[0]].concat(), short.to_vec(), vec![]] {
        let frame = ActInput {
            args,
            ..ActInput::default()
        };
        let denial = refused(vault.owner_frame(verbs::TALK, frame, home()));
        assert_eq!(denial.word, words::INVALID);
    }
    assert!(slot.heard().is_empty());

    for (temperature, top_k, top_p) in [(0.0, 0, 1.0), (f32::MAX, u32::MAX, f32::MIN_POSITIVE)] {
        let args = TalkArgs {
            temperature,
            top_k,
            top_p,
            max_output_tokens: 1,
            n: 1,
            ..ask(id)
        };
        assert_eq!(talk(&mut vault, &args), branches(id, &[7]));
        assert_eq!(slot.heard().len(), 1);
    }
}

#[test]
fn a_grant_at_the_exact_place_lets_a_person_talk_and_nothing_else_does() {
    let (mut vault, slot) = open();
    let in_room = |args: Vec<u8>| ActInput {
        place: Some(room()),
        args,
        ..ActInput::default()
    };
    let nothing = in_room(postcard::to_allocvec(&Nothing).unwrap());
    let made = vault.owner_frame(scope::MAKE_ROOM, nothing, room());
    let made: Id = decode(&done(made, &scope::MAKE_ROOM).0);
    // A parent of both models who is on the room's roster and holds no Grant.
    let parent = vault.let_in("Vale", None);
    let add = RoomAdd {
        room: made,
        who: parent.person.0,
        history: History::Full,
        role: None,
    };
    let add = in_room(postcard::to_allocvec(&add).unwrap());
    let added = vault.owner_frame(scope::ADD_TO_ROOM, add, room());
    vault.done_or_confirmed(added, &scope::ADD_TO_ROOM);
    let at_home = keep(&mut vault, vec![parent.person.0], home());
    let in_the_room = keep(&mut vault, vec![parent.person.0], room());
    let denied = |vault: &mut Vault, id: Id, place: Place| {
        refused(vault.call_as(&parent.key, verbs::TALK, &ask(id), place)).word
    };
    for (id, place) in [(at_home, home()), (in_the_room, room())] {
        assert_eq!(denied(&mut vault, id, place), MISSING_POWER);
    }

    // The power is enough by role or by name, for a human or an agent who is no parent.
    let member = vault.let_in("Wren", Some(home()));
    let agent = vault.let_in_agent("Robin", Some(home()));
    let named = vault.let_in("Lark", None);
    let by_name = [powers::READ, verbs::TALK];
    vault.give(
        Holder::person(named.person),
        None,
        &by_name,
        Reach::At(home()),
    );
    for who in [&member, &agent, &named] {
        let answer = vault.call_as(&who.key, verbs::TALK, &ask(at_home), home());
        let reply: BranchesReply = decode(&done(answer, &verbs::TALK).0);
        assert_eq!(reply, branches(at_home, &[7, 8, 9]));
    }
    assert_eq!(slot.heard().len(), 3);

    // One place's power opens no other place, and reading a model is another power.
    for (powers, reach) in [
        (vec![verbs::TALK], room()),
        (vec![powers::READ, verbs::READ], home()),
    ] {
        vault.give(
            Holder::person(parent.person),
            None,
            &powers,
            Reach::At(reach),
        );
    }
    assert_eq!(denied(&mut vault, at_home, home()), MISSING_POWER);
    assert_eq!(denied(&mut vault, at_home, room()), words::UNAVAILABLE);
    assert!(slot.heard().is_empty());
    let answer = vault.call_as(&parent.key, verbs::TALK, &ask(in_the_room), room());
    done(answer, &verbs::TALK);
    assert_eq!(slot.heard().len(), 1);

    // The Grant of a person who was put out opens nothing.
    let out = PutOutArgs {
        person: member.person,
        how: PutOutHow::Remove,
    };
    let out = vault.owner_answer(people::PUT_OUT, &out, home());
    vault.done_or_confirmed(out, &people::PUT_OUT);
    refused(vault.call_as(&member.key, verbs::TALK, &ask(at_home), home()));
    assert!(slot.heard().is_empty());
}

#[test]
fn neither_a_body_nor_a_proxy_talks_for_a_person() {
    let (caller, calls) = calling_pack::calling(verbs::TALK);
    let model = pack_model_routing::declaration();
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(model.clone(), pack_model_routing::body())
        .with_pack(caller.clone(), calls);
    let mut vault = Vault::open_hosted(build);
    for pack in [&declaration(), &model, &caller] {
        vault.install(pack);
    }
    vault.never_ask_for_reversible_work();
    let alice = vault.let_in_by_account("Alice", Some(home()));
    let proxy = vault.let_in_by_account("Proxy", Some(home()));
    let calls = [calling_pack::CALL];
    vault.give(Holder::person(alice), None, &calls, Reach::At(home()));
    let id = keep(&mut vault, vec![alice.0], home());

    // Alice's own call gets as far as the slot, which this host does not fill.
    let own = refused(vault.signed_in(alice, verbs::TALK, &ask(id), home()));
    assert_eq!(own.word, NOT_AVAILABLE_HERE);

    let answer = vault.signed_in(alice, calling_pack::CALL, &ask(id), home());
    let called: Called = decode(&done(answer, &calling_pack::CALL).0);
    assert_eq!(called.refused.as_deref(), Some(words::UNAVAILABLE.as_str()));

    let call = CallId::of(&[b"proxy"]);
    let challenge = vault.host().challenge(call);
    let gate = vault.host().gate();
    let presented = gate.vouch_for_sign_in(&challenge, proxy, host_account("Proxy"));
    let frame = ActInput {
        args: postcard::to_allocvec(&ask(id)).unwrap(),
        ..ActInput::default()
    };
    let answer = vault.host().call(CallReq {
        call,
        verb: verbs::TALK,
        input: frame.encode(),
        presented: presented.unwrap(),
        for_whom: Some(Holder::person(alice)),
        place: home(),
    });
    assert_eq!(refused(answer).word, words::UNAVAILABLE);
}

#[test]
fn only_an_active_kept_model_of_this_very_place_talks() {
    let (mut vault, slot) = open();
    let id = keep_own(&mut vault);
    let which = WhichArgs { id };
    assert_eq!(talk(&mut vault, &ask(id)), branches(id, &[7, 8, 9]));
    let active = slot.heard();
    for _ in 0..2 {
        let _: WhichArgs = vault.owner(verbs::ARCHIVE, &which, home());
        assert_eq!(refuse(&mut vault, &ask(id)).word, words::UNAVAILABLE);
        assert!(slot.heard().is_empty());
        let _: WhichArgs = vault.owner(verbs::RESTORE, &which, home());
        assert_eq!(talk(&mut vault, &ask(id)), branches(id, &[7, 8, 9]));
        assert_eq!(slot.heard(), active);
    }
    let elsewhere = refused(vault.owner_answer(verbs::TALK, &ask(id), room()));
    assert_eq!(elsewhere.word, words::UNAVAILABLE);
    require_yes(&mut vault);
    let owner = vault.owner_person().0;
    let draft = proposal("Draft", vec![owner], file());
    let draft: Reply = vault.owner(verbs::PROPOSE, &draft, home());
    assert_eq!(draft.state, ReplyState::Proposed);
    for other in [draft.id, test_id("no model")] {
        assert_eq!(refuse(&mut vault, &ask(other)).word, words::UNAVAILABLE);
    }
    assert!(slot.heard().is_empty());
    let yes = decision(draft.id, "Stay.");
    let kept: Reply = vault.owner(verbs::YES, &yes, home());
    assert_eq!(kept.state, ReplyState::Kept);
    let reply = talk(&mut vault, &ask(draft.id));
    assert_eq!(reply, branches(draft.id, &[7, 8, 9]));
    assert_eq!(slot.heard(), active, "the slot is not told which model");

    // A file that no longer verifies reaches nobody.
    let sealed = vault.machine.data().join("blobs");
    let sealed = sealed.join(BlobHash::of(&file()).to_hex());
    let mut bytes = std::fs::read(&sealed).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(&sealed, &bytes).unwrap();
    assert_eq!(refuse(&mut vault, &ask(id)).word, words::UNAVAILABLE);
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(&sealed, &bytes).unwrap();
    assert_eq!(talk(&mut vault, &ask(id)), branches(id, &[7, 8, 9]));
    assert_eq!(slot.heard(), active);

    let gone = vault.owner_answer(verbs::DELETE, &which, home());
    vault.done_or_confirmed(gone, &verbs::DELETE);
    assert_eq!(refuse(&mut vault, &ask(id)).word, words::UNAVAILABLE);
    assert!(slot.heard().is_empty());
}

#[test]
fn both_limits_are_asked_live_and_a_request_over_one_is_refused_whole() {
    let (mut vault, slot) = open();
    let id = keep_own(&mut vault);
    let asked = |id, n, max_output_tokens| TalkArgs {
        n,
        max_output_tokens,
        ..ask(id)
    };
    let admits = |vault: &mut Vault, id, n, tokens| {
        let reply = talk(vault, &asked(id, n, tokens));
        assert_eq!(reply.branches.len(), n as usize);
        let [frame] = &slot.heard()[..] else {
            panic!("one request")
        };
        let told: routing::ContinuationRequest = decode(frame);
        assert_eq!((told.n, told.max_output_tokens), (n, tokens));
    };
    let refuses = |vault: &mut Vault, n, tokens, word: Name, key: &Name| {
        let denial = refuse(vault, &asked(id, n, tokens));
        assert_eq!(denial.word, word);
        assert!(denial.why.contains(key.as_str()), "{denial}");
        assert!(slot.heard().is_empty());
    };
    // Eight branches of 256 tokens to start with, then less, then more.
    for (branches, tokens) in [(8, 256), (2, 16), (9, 300)] {
        if branches != 8 {
            set(&mut vault, MAX_BRANCHES, branches.into());
            set(&mut vault, MAX_OUTPUT_TOKENS, tokens.into());
        }
        admits(&mut vault, id, branches, tokens);
        for over in [branches + 1, u32::MAX] {
            refuses(&mut vault, over, 1, words::INVALID, &MAX_BRANCHES);
        }
        for over in [tokens + 1, u32::MAX] {
            refuses(&mut vault, 1, over, words::INVALID, &MAX_OUTPUT_TOKENS);
        }
    }
    // Zero for either turns talk off, whatever is asked, and a keep freezes neither.
    for (key, most) in [(MAX_BRANCHES, 9), (MAX_OUTPUT_TOKENS, 300)] {
        set(&mut vault, key.clone(), 0);
        for (n, tokens) in [(1, 1), (u32::MAX, u32::MAX)] {
            refuses(&mut vault, n, tokens, words::UNAVAILABLE, &key);
        }
        let kept_while_off = keep_own(&mut vault);
        let frozen = read(&mut vault, kept_while_off).settings_at_keep.unwrap();
        assert!(!frozen.contains_key(&MAX_BRANCHES) && !frozen.contains_key(&MAX_OUTPUT_TOKENS));
        set(&mut vault, key, most);
        admits(&mut vault, kept_while_off, 9, 300);
    }
}

#[test]
fn a_slot_that_fails_or_gives_less_than_every_branch_is_one_fixed_refusal() {
    fn changed(
        request: &ContinuationRequest,
        change: fn(&mut ContinuationReply),
    ) -> Result<Vec<u8>, Refusal> {
        let mut reply = draws(request);
        change(&mut reply);
        Ok(postcard::to_allocvec(&reply).unwrap())
    }
    fn bytes(request: &ContinuationRequest, change: fn(&mut Vec<u8>)) -> Result<Vec<u8>, Refusal> {
        let mut whole = every_branch(request)?;
        change(&mut whole);
        Ok(whole)
    }
    let broken: [Answers; 14] = [
        |_| Err(Refusal::new(Name::new("local.no_memory"), PREFIX)),
        |_| Err(Refusal::new(Name::new("model.no_answer"), SUFFIX)),
        |_| Err(Refusal::new(words::UNAVAILABLE, "a word of this pack")),
        |_| Ok(vec![]),
        |request| changed(request, |reply| drop(reply.branches.pop())),
        |request| changed(request, |reply| reply.branches.clear()),
        |request| {
            changed(request, |reply| {
                reply.branches.push(reply.branches[2].clone())
            })
        },
        |request| changed(request, |reply| reply.branches.swap(0, 1)),
        |request| changed(request, |reply| reply.branches[2].seed = 8),
        |request| changed(request, |reply| reply.branches[0].seed = u32::MAX),
        |request| changed(request, |reply| reply.hash.0[0] ^= 1),
        |request| bytes(request, |whole| whole.push(0)),
        |request| bytes(request, |whole| whole.truncate(whole.len() - 1)),
        // The last byte is how the last branch ended: there is no third way.
        |request| bytes(request, |whole| *whole.last_mut().unwrap() = 2),
    ];
    let (mut vault, slot) = open();
    let id = keep_own(&mut vault);
    let mut denials = Vec::new();
    for answers in broken {
        slot.answering(answers);
        denials.push(refuse(&mut vault, &ask(id)));
        assert_eq!(slot.heard().len(), 1, "asked once and never again");
    }
    let fixed = denials[0].clone();
    assert_eq!(fixed.word, words::CANNOT_CONTINUE);
    assert!(!fixed.why.contains(PREFIX) && !fixed.why.contains(SUFFIX));
    assert!(denials.iter().all(|denial| *denial == fixed));
    slot.answering(every_branch);
    assert_eq!(talk(&mut vault, &ask(id)), branches(id, &[7, 8, 9]));
}

#[test]
fn the_gates_own_refusal_of_the_slot_comes_back_as_it_is() {
    let (mut vault, slot) = open();
    let id = keep_own(&mut vault);
    let switch = |vault: &mut Vault, verb: Name| {
        let answer = vault.owner_answer(verb.clone(), &pack_model_routing::PACK, home());
        done(answer, &verb);
    };
    switch(&mut vault, SWITCH_OFF);
    assert_eq!(refuse(&mut vault, &ask(id)).word, ROUTE_HALTED);
    switch(&mut vault, SWITCH_ON);
    talk(&mut vault, &ask(id));
    assert_eq!(slot.heard().len(), 1);
    // The shared build fills no local port.
    vault.reopen();
    let denial = refuse(&mut vault, &ask(id));
    assert_eq!(denial.word, NOT_AVAILABLE_HERE);
    assert!(denial.why.contains(port::SLOT.as_str()));
}

#[test]
fn a_talk_leaves_nothing_and_a_reopened_vault_draws_afresh() {
    let (mut vault, slot) = open();
    let member = vault.let_in("Wren", Some(home()));
    let id = keep(&mut vault, vec![member.person.0], home());
    let before = rows(&mut vault, &slot);
    let answer = vault.call_as(&member.key, verbs::TALK, &ask(id), home());
    let (first, receipt) = done(answer, &verbs::TALK);
    let after = rows(&mut vault, &slot);

    let who = Holder::person(member.person);
    assert_eq!(receipt.verb, verbs::TALK);
    assert_eq!((receipt.actor, receipt.for_whom), (who, who));
    assert_eq!((receipt.place, receipt.end), (home(), ReceiptEnd::Applied));
    assert!(receipt.changed.is_empty() && receipt.acts.is_empty());
    assert_eq!((&receipt.word, &receipt.outer), (&None, &None));
    assert_eq!((&receipt.made_with, &receipt.cost), (&None, &None));
    let added = after
        .iter()
        .filter(|&(key, row)| before.get(key) != Some(row));
    let added: Vec<&str> = added.map(|(key, _)| key.table.as_str()).collect();
    assert!(added.is_empty(), "a plain read leaves no row: {added:?}");
    assert_eq!(after.len(), before.len() + added.len());
    for text in [PREFIX, SUFFIX] {
        assert_eq!(naming(&after, text.as_bytes()), []);
        assert!(vault.large_bytes_holding(text.as_bytes()).is_empty());
        vault.reopen();
    }
    for name in [id.to_stored().as_slice(), id.to_hex().as_bytes()] {
        assert_eq!(naming(&after, name), naming(&before, name));
    }

    link(&mut vault, &slot);
    assert_eq!(slot.heard().len(), 1);
    let answer = vault.call_as(&member.key, verbs::TALK, &ask(id), home());
    assert_eq!(done(answer, &verbs::TALK).0, first);
    assert_eq!(slot.heard().len(), 1, "the slot is asked again");
}

#[test]
fn custody_stands_without_the_model_pack_and_no_linked_hook_waits_on_a_talk() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    let id = keep_own(&mut vault);
    let which = WhichArgs { id };
    let kept = read(&mut vault, id);
    let denial = refuse(&mut vault, &ask(id));
    assert_eq!(denial.word, NOT_AVAILABLE_HERE);
    assert_eq!(read(&mut vault, id), kept);
    for (verb, archived) in [(verbs::ARCHIVE, true), (verbs::RESTORE, false)] {
        let _: WhichArgs = vault.owner(verb, &which, home());
        let listed: ListReply = vault.owner(verbs::LIST, &PlaceArgs { archived }, home());
        assert_eq!(listed.items, [kept.summary.clone()]);
        assert_eq!(read(&mut vault, id).archived, archived);
    }
    let copy: CopyReply = vault.owner(verbs::COPY, &which, home());
    assert_eq!(copy.bytes, file());
    let gone = vault.owner_answer(verbs::DELETE, &which, home());
    vault.done_or_confirmed(gone, &verbs::DELETE);
    let gone = refused(vault.owner_answer(verbs::READ, &which, home()));
    assert_eq!(gone.word, words::UNAVAILABLE);

    for pack in [
        core_gate::tables::core_decl().expect("core declaration"),
        declaration(),
        pack_model_routing::declaration(),
        pack_local_inference::declaration(),
    ] {
        for hook in &pack.hooks {
            let (HookAt::Before(on) | HookAt::After(on)) = &hook.at else {
                continue;
            };
            let waits = on.verbs.iter().any(|verb| verb.matches(&verbs::TALK));
            assert!(!waits, "{} of {}", hook.name, pack.name);
        }
    }
}
