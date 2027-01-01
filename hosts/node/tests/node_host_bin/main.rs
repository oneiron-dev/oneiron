mod an_invited_person_comes_in_by_one_line;
mod the_door_shows_a_views_read_answers_in_their_own_forms;
mod the_kept_secrets_of_a_place_are_listed_never_a_value;
mod the_outside_door_proves_its_machine_and_seals_what_is_said;

use proofs_host::program::{Home, program_is};
use serde_json::{Value, json};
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
