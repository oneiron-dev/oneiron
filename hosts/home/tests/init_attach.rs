//! `oneiron host init --attach` names the seats' socket of a vault that serves there under this very id, and starts
//! or writes nothing else.
use proofs_host::program::{Home, said, text};
use serde_json::{Value, json};
use std::os::unix::fs::symlink;
use std::path::Path;

#[test]
fn attach_reuses_only_the_matching_serving_vault() {
    let home = Home::with(&[]);
    let id = text(&home.status["vault"]);
    let folder = home.file("served");
    std::fs::create_dir(&folder).unwrap();
    let attach = |folder: &Path, id: &str| {
        home.run([
            "host",
            "init",
            "--attach",
            folder.to_str().unwrap(),
            "--vault-id",
            id,
        ])
    };
    let refused = |folder: &Path, id: &str| {
        let ended = attach(folder, id);
        assert!(
            ended.status.code() == Some(1) && ended.stdout.is_empty() && !ended.stderr.is_empty(),
            "{ended:?}"
        );
    };
    refused(&folder, id);
    let door = folder.join("seats-door");
    symlink(&home.seats, &door).unwrap();
    refused(&folder, id);
    std::fs::remove_file(&door).unwrap();
    std::fs::hard_link(&home.seats, &door).unwrap();
    assert_eq!(said(attach(&folder, id)), format!("{}\n", door.display()));
    refused(&folder, text(&home.status["machine"]));
    refused(Path::new("served"), id);
    refused(&home.file("missing"), id);
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);

    let seat = home.seat("caller");
    let member = json!({"holder": seat.holder(), "role": "member", "reach": "Vault"});
    home.owner("grant.give_role", member);
    let read = said(
        home.program()
            .env("ONEIRON_DOOR", &door)
            .arg("--as")
            .arg(&seat.folder)
            .args(["call", "people.read_own", "null"])
            .output()
            .unwrap(),
    );
    let read: Value = serde_json::from_str(&read).unwrap();
    assert_eq!(
        (&read["output"], &read["receipt"]["machine"]),
        (&seat.id, &home.status["machine"])
    );
}
