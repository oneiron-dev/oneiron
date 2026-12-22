//! The evidence of a lane's attempt, `tools/lane/day_capture.py`: kept whole in the vault's folder before the scratch
//! tree may go, once an attempt, and nothing is kept, and the tree held, while it is not complete and plain.
use proofs_host::program::{Home, fed, program, said, text};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::Command;

fn digest(words: &str) -> String {
    said(fed(&mut Command::new("sha256sum"), words.as_bytes()))
        .split_whitespace()
        .next()
        .unwrap()
        .to_string()
}

struct Lane {
    home: Home,
}

impl Lane {
    fn finish(&self, attempt: &Value, tree: Option<&Path>, observations: &Value) -> Value {
        let request = json!({"attempt": attempt, "frontier": tree, "observations": observations});
        let tool = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tools/lane/day_capture.py"
        );
        let mut capture = Command::new("python3");
        capture
            .args(["-I", "-B", tool])
            .env("ONEIRON_DOOR", &self.home.door)
            .env("M1_PROGRAM", program())
            .env_remove("ONEIRON_AS")
            .env_remove("ONEIRON_SESSION");
        serde_json::from_str(&said(fed(&mut capture, request.to_string().as_bytes()))).unwrap()
    }

    fn read(&self, handle: &Value, path: &str) -> String {
        let read = self.home.owner(
            "workspace.folder.read",
            json!({"area": handle["area"], "path": path}),
        );
        text(&read["file"]["text"]).to_string()
    }
}

#[test]
fn lane_piece() {
    let lane = Lane {
        home: Home::with(&["code", "workspace"]),
    };
    let tree = lane.home.file("tree");
    fs::create_dir(&tree).unwrap();
    let write = |name: &str, bytes: &[u8]| fs::write(tree.join(name), bytes).unwrap();
    let replay = json!({"row": "build", "task": "compile", "revision": 3, "parent": "base", "stack": ["fix"], "inputs": ["src"]});
    let attempt = |number: u32| {
        proofs_host::program::with(
            &replay,
            json!({"attempt": number, "scope": {"place": lane.home.place.to_string()}, "model": "requested", "effort": "high", "slot": 4}),
        )
    };
    let sealed = concat!("sealed_", "p", "roof");
    let seen = json!({"model": "actual", "effort": "high", "reason": "failed", "receipt": 9, (sealed): "a".repeat(64)});
    let held = json!({"retention_hold": true});
    let files = [
        ("transcript", "first"),
        ("stdout", "λ\r\n"),
        ("diff", ""),
        ("code", "1"),
    ];
    files
        .iter()
        .for_each(|(name, words)| write(name, words.as_bytes()));

    let finish = |number: u32| lane.finish(&attempt(number), Some(&tree), &seen);
    assert_eq!(finish(1), held, "no word that it is complete");
    write("complete", b"1");
    for bytes in [&b"\xff"[..], b"a\0b", b"PRIVATE KEY-----"] {
        write("code", bytes);
        assert_eq!(finish(1), held);
    }
    fs::remove_file(tree.join("code")).unwrap();
    std::os::unix::fs::symlink("transcript", tree.join("code")).unwrap();
    assert_eq!(finish(1), held);
    fs::remove_file(tree.join("code")).unwrap();
    write("code", b"1");

    let first = finish(1);
    assert_eq!(
        (&first["replay"], &finish(1)),
        (&replay, &first),
        "kept once"
    );
    write("complete", b"2");
    write("transcript", b"second");
    let second = finish(2);
    assert_ne!(first["handle"]["area"], second["handle"]["area"]);
    fs::remove_dir_all(&tree).unwrap();
    let manifest = lane.read(&first["handle"], "manifest.json");
    assert_eq!(first["handle"]["sha256"], digest(&manifest));
    let kept: Value = serde_json::from_str(&manifest).unwrap();
    assert_eq!(
        (&kept["attempt"], &kept["observations"]),
        (&attempt(1), &seen)
    );
    for (name, words) in files {
        assert_eq!(kept["payloads"][name], digest(words));
        assert_eq!(
            lane.read(&first["handle"], &format!("sha256/{}", digest(words))),
            words
        );
    }

    // A verdict is bound to the evidence of its own attempt.
    let verdict = |attempt: &Value, handle: &Value| {
        lane.finish(
            attempt,
            None,
            &json!({"handle": handle, "verdict": "refused"}),
        )
    };
    assert_eq!(verdict(&attempt(2), &first["handle"]), held);
    let mut other = first["handle"].clone();
    other["sha256"] = second["handle"]["sha256"].clone();
    assert_eq!(verdict(&attempt(1), &other), held);
    let receipt = verdict(&attempt(1), &first["handle"]);
    let kept: Value =
        serde_json::from_str(&lane.read(&receipt["handle"], "manifest.json")).unwrap();
    assert_eq!(
        kept,
        json!({"attempt": attempt(1), "handle": first["handle"], "verdict": "refused"})
    );
}
