//! Backup and restore against each linked program. A live backup must work with keys copied before it ran.

use proofs_host::output_of;
use proofs_host::program::{Home, said};
use serde_json::{Value, json};
use std::{fs, path::Path};

pub fn copy_keys(keys: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for file in fs::read_dir(keys).unwrap() {
        let file = file.unwrap();
        if file.file_type().unwrap().is_file() {
            fs::copy(file.path(), to.join(file.file_name())).unwrap();
        }
    }
}

pub fn round_trip(live: bool) {
    let (mut home, made) = Home::of_a_making(&[]);
    assert!(made.contains("made vault ") && home.status["rooted"] == true);
    let data = home.machine.data();
    let keys = home.machine.keys();
    let copied = home.file("copied-keys");
    let image = home.file(if live { "live-backup" } else { "backup" });
    if live {
        copy_keys(&keys, &copied);
    } else {
        home.stop();
    }
    let command = |home: &Home, verb: &str, keys: &Path| -> Value {
        let output = output_of(
            home.program()
                .args(["host", verb])
                .arg(&data)
                .arg(keys)
                .arg(&image),
        );
        serde_json::from_str(&said(output)).unwrap()
    };
    let backup = command(&home, "backup", &keys);
    assert_eq!(backup["form"], "Backup");
    assert_eq!(backup["image"], json!(image));
    assert_eq!(backup["bytes"], fs::metadata(&image).unwrap().len());
    assert!(backup["seq"].as_u64().unwrap() > 0);
    for entry in fs::read_dir(&keys).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        assert!(
            !(name.starts_with("backup-") && name.ends_with(".key-name")),
            "unexpected {name}"
        );
    }
    if live {
        assert_eq!(
            home.ask("status", json!({}))["result"]["vault"],
            home.status["vault"]
        );
        home.stop();
        fs::rename(&keys, home.file("original-keys")).unwrap();
    }
    fs::rename(&data, home.file("original-data")).unwrap();
    fs::create_dir(&data).unwrap();
    let restored = command(&home, "restore", if live { &copied } else { &keys });
    assert_eq!(restored["mode"], "empty");
    for id in [
        &backup["storage"],
        &backup["content"],
        &restored["storage"],
        &restored["brought_back"],
    ] {
        assert!(core_pack_api::base::hex::decode::<33>(id.as_str().unwrap()).is_some());
    }
    for count in ["seq", "taken", "acts_added"] {
        assert!(restored[count].as_u64().unwrap() > 0);
    }
    assert_eq!(restored["kept_live"], 0);
    if live {
        fs::rename(&copied, &keys).unwrap();
    }
    home.open();
    let status = home.ask("status", json!({}));
    assert_eq!(status["result"]["rooted"], true);
    assert_eq!(status["result"]["vault"], home.status["vault"]);
    home.stop();
}
