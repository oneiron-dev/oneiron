mod an_invited_person_comes_in_by_one_line;
mod http;
#[path = "../node_clients/socket.rs"]
mod socket;
mod the_door_shows_a_views_read_answers_in_their_own_forms;
mod the_kept_secrets_of_a_place_are_listed_never_a_value;
mod the_outside_door_proves_its_machine_and_seals_what_is_said;

use core_gate::call::HandedValue;
use core_gate::core_body::part_b::people;
use core_gate::types::{CallId, CallReq};
use core_people::{PersonId, PersonKind, Presented};
use host_node::{
    Host,
    door::{InviteLine, OwnKey, ws_client::Wire},
};
use proofs_host::{
    decode, done, frame,
    program::{Home, program_is},
};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::{net::TcpStream, time::Duration};

const PROGRAM: &str = env!("CARGO_BIN_EXE_host-node");
const IO_TIMEOUT: Duration = Duration::from_secs(30);
const DAY_MS: u64 = 86_400_000;

fn rooted_home() -> Home {
    program_is(PROGRAM);
    let home = Home::with(&[]);
    assert_eq!(home.status["rooted"], json!(true), "vault must be rooted");
    assert!(
        home.status["vault"].is_string(),
        "rooted vault must carry a vault id"
    );
    home
}

fn invite_by_link(home: &Home, label: &str, lasts: u64) -> Value {
    home.owner_act(
        &Value::Null,
        "people.invite",
        json!({
            "kind": "Human",
            "label": label,
            "lasts": lasts,
            "by_link": true,
            "asks_account": false,
        }),
    )
}

fn roster_count(home: &Home) -> usize {
    home.owner("people.read", Value::Null)["people"]
        .as_array()
        .expect("people.read people array")
        .len()
}

fn connect(addr: &str) -> TcpStream {
    let stream = TcpStream::connect(addr).expect("connect outside door");
    stream.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
    stream.set_write_timeout(Some(IO_TIMEOUT)).unwrap();
    stream
}

fn ws_call<S: Read + Write>(wire: &mut Wire<S>, key: &OwnKey, id: u64, req: &Value) -> Value {
    let bytes = wire
        .call_reply(key, id, req.to_string().as_bytes())
        .expect("WebSocket RPC reply");
    serde_json::from_slice(&bytes).expect("JSON-RPC reply")
}

fn invite_unrooted(host: &mut Host, label: &str, call: CallId) -> (PersonId, String) {
    let standing = host.gate().standing();
    assert!(!standing.rooted && standing.vault.is_none());
    let invite = people::InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: DAY_MS,
        by_link: true,
        asks_account: false,
    };
    let reply = host.call(CallReq {
        call,
        verb: people::INVITE,
        input: frame(postcard::to_allocvec(&invite).unwrap()),
        presented: Presented::OneMachine,
        for_whom: None,
        place: core_vault::log::log_place(),
    });
    let handed: HandedValue = decode(&done(reply, &people::INVITE).0);
    let invited: people::Invited = decode(&handed.answer);
    let secret = handed.value.try_into().expect("32-byte invitation secret");
    let line = InviteLine::new(
        None,
        None,
        host.gate().machine(),
        invited.invitation,
        secret,
    );
    (invited.person, line.encode())
}
