//! A picture in a turn at the home: a program keeps it and posts it, two calls of one run, and whoever reads the room
//! reads its bytes at the home's door.

use crate::code::program;
use crate::pages_host_http_e2e::check_turn_media;
use crate::project::members;
use proofs_host::program::{Home, read};
use proofs_host::shows;
use serde_json::json;

const PROGRAM: &str = r#"
    const call = globalThis.__callVerb;
    const { room, bytes } = JSON.parse(input);
    const picture = { name: 'heron.png', media_type: 'image/png', bytes };
    const { new_version, ...pin } = await call('artifacts.upload', picture);
    const file = { ...pin, width: 2, height: 3 };
    const parts = [{ text: 'The heron is back.' }, { file }];
    const placing = { room, addressed: [] };
    finish(JSON.stringify(await call('talk.turn.post', { placing, parts, end: 'Complete' })));
"#;

#[test]
fn a_program_keeps_a_picture_and_posts_it_in_one_run_and_a_reader_at_the_home_reads_its_bytes() {
    let home = Home::with(&["talk", "artifacts", "codemode"]);
    home.never_ask();
    let [maker, reader] = members(&home, ["maker", "reader"]);
    let room = home.room(&[&maker, &reader]);
    let picture = b"\x89PNG\r\n\x1a\nthe heron at the weir".to_vec();

    let input = json!({"room": room, "bytes": picture}).to_string();
    let imports = ["artifacts.upload", "talk.turn.post"];
    let mut program = program(PROGRAM, "javascript", &imports);
    program["input"] = json!(input.as_bytes());
    let run = home.by(&maker, "codemode.execute", program);
    shows!(run, {"state": "Finished", "calls": 2});
    let said: Vec<u8> = read(&run["output"]);
    let said: serde_json::Value = serde_json::from_slice(&said).expect("JSON");

    let turn = json!({"room": room, "turn": said["turn"]});
    let read_back = home.by(&reader, "talk.read.turn", turn);
    let part = &read_back["turn_files"][0]["parts"][0];
    let facts = json!({"name": "heron.png", "media_type": "image/png", "width": 2, "height": 3});
    shows!(part["file"]["Shown"], facts);
    let stretch = |from: usize, len: Option<usize>| -> Vec<u8> {
        let ask = json!({
            "room": room, "turn": said["turn"], "part": part["part"], "from": from, "len": len,
        });
        read(&home.by(&reader, "talk.read.turn_file", ask)["bytes"])
    };
    assert_eq!([stretch(0, Some(8)), stretch(8, None)].concat(), picture);
    check_turn_media(&home, &room, &said["turn"], &part["part"], &picture);
}
