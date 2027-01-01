use crate::sandbox::{field, pack, record};
use core_pack_api::FormShape::{Optional, Text, U64};
use core_pack_api::base::{hex, register::Name};
use core_pack_api::decls::grant::powers;
use core_pack_api::{ContentHash, FileDecl, VerbDecl};
use host_home::linked::linked;
use proofs_host::program::{Home, said, text};
use proofs_host::seats::{Served, runs_programs};
use serde_json::{Value, json};
use std::{fs, path::Path};
use tempfile::TempDir;

fn write_file(root: &Path, rel: &str, bytes: impl AsRef<[u8]>) {
    let full = root.join(rel);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    fs::write(full, bytes).unwrap();
}

fn install(folder: &TempDir) -> [&str; 3] {
    ["install", "--from", folder.path().to_str().unwrap()]
}

fn receipts(home: &Home) -> [usize; 3] {
    let receipts = home.receipts();
    ["pack.install", "artifacts.upload", "hubs.take_shipped"].map(|verb| {
        receipts
            .iter()
            .filter(|row| text(&row["verb"]) == verb)
            .count()
    })
}

fn call(home: &Home, verb: &str, args: Value) -> Value {
    let raw = hex::encode(args.to_string().as_bytes());
    let answer = home.ask(
        "call",
        json!({"verb":verb,"args_raw":raw,"place":home.place}),
    );
    assert_eq!(answer["result"]["answer"], "done", "{verb}: {answer}");
    let bytes = hex::decode_vec(text(&answer["result"]["output_raw"])).unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn hub(version: &str, entry_src: &[u8]) -> TempDir {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    let hash = |bytes: &[u8]| hex::encode(&ContentHash::of(bytes).0);
    let skill = b"# Correction Record\nRecord factual corrections.\n";
    write_file(root, "PACK.md", b"# Correction Record\nHub pack prose.\n");
    write_file(root, "body/index.ts", entry_src);
    write_file(root, "skills/record/SKILL.md", skill);
    let declaration = json!({
        "name":"correction-record", "version":version,
        "intent":"Records factual corrections made after a model response.",
        "body":{"form":"sandboxed","entry":"body/index.ts","content_hash_sha256":hash(entry_src)},
        "kinds":[{
            "name":"correction-record.entry","table":"correction-record.entry",
            "shape":"Table","reader_rule":"AnyoneInThePlace"
        }],
        "effects":[{"name":"correction-record.write","guarded":false}],
        "verbs":[
            {
                "name":"correction-record.inspect", "access":"read",
                "input_form":"correction-record.inspect_in","output_form":"correction-record.inspect_out"
            },
            {
                "name":"correction-record.record","access":"write",
                "input_form":"correction-record.record_in","output_form":"correction-record.record_out",
                "class":"checkin.class.reversible_work","undo":"one_way","effects":["correction-record.write"]
            }
        ],
        "keys":[], "grant_asked":{"powers":["memory.read"]},
        "words":{
            "purposes":["correction-record.id"],
            "receipt_words":["correction-record.recorded"],
            "error_words":["correction-record.empty"],
            "role_presets":{
                "member":["correction-record.inspect","correction-record.record"],
                "delegate":["correction-record.inspect"]
            }
        },
        "files":[{"path":"skills/record/SKILL.md","len":skill.len(),"sha256":hash(skill)}],
        "forms":{
            "correction-record.inspect_in":{
                "subject":"Id","before":"string","after":"string","weight":"U64"
            },
            "correction-record.inspect_out":{
                "verb":"string","subject":"Id","changed":"boolean","score":"U64","summary":"string"
            },
            "correction-record.record_in":{"subject":"Id","note":"string"},
            "correction-record.record_out":{"ok":"boolean"}
        }
    });
    write_file(root, "declaration.json", declaration.to_string());
    dir
}

#[test]
fn b7_install_from_folder_hub_pack_twice_and_calls_sandboxed_verb() {
    let home = Served::changed(linked, "artifacts", runs_programs);

    let entry_src = br#"
        interface InspectArgs {
            subject: string;
            before: string;
            after: string;
            weight: number;
        }
        const args: InspectArgs = JSON.parse(input);
        finish({
            verb,
            subject: args.subject,
            changed: args.before !== args.after,
            score: args.weight * 3,
            summary: `${args.before} -> ${args.after}`,
        });
    "#;
    let folder = hub("1.0.0", entry_src);
    let run = || home.run(install(&folder));
    assert!(said(run()).contains("correction-record: installed"));
    let args = json!({"subject":"claim-42","before":"mars","after":"venus","weight":14});
    let computed = call(&home, "correction-record.inspect", args);
    assert_eq!(
        computed,
        json!({
            "verb":"correction-record.inspect", "subject":"claim-42",
            "changed":true, "score":42, "summary":"mars -> venus"
        })
    );
    let before = receipts(&home);
    assert!(said(run()).contains("correction-record: already installed (1.0.0)"));
    assert_eq!(receipts(&home), before);

    let tampered = hub("1.0.0", entry_src);
    let manifest = tampered.path().join("declaration.json");
    let mut decl: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    decl["body"]["content_hash_sha256"] = json!("f".repeat(64));
    fs::write(manifest, decl.to_string()).unwrap();
    let changed = hub("1.0.0", entry_src);
    write_file(changed.path(), "body/index.ts", b"finish({});");
    for bad in [&tampered, &changed] {
        let result = home.run(install(bad));
        assert!(!result.status.success(), "{result:?}");
        assert_eq!(receipts(&home), before);
    }

    let conflict = home.run(install(&hub("2.0.0", entry_src)));
    assert!(!conflict.status.success(), "{conflict:?}");
    let reason = "correction-record: in force in another version (1.0.0)";
    assert!(
        String::from_utf8_lossy(&conflict.stdout).contains(reason),
        "{conflict:?}"
    );
    assert_eq!(receipts(&home), before);
}

#[test]
fn b7_install_from_folder_canonical_pack_md_and_non_owner_refused() {
    const INPUT: Name = Name::new("canon-math.in");
    const OUTPUT: Name = Name::new("canon-math.out");
    let dir = TempDir::new().expect("tempdir");
    let entry_src = br#"
        interface Listed { name: string; owner: string }
        const rows = await oneiron.call<Listed[]>("pack.list_verbs", null);
        const own = rows.find(row => row.name === verb);
        const { n }: { n: number } = JSON.parse(input);
        finish({ owner: own?.owner ?? null, answer: n * 7 });
    "#;
    let note_bytes = b"canonical pack skill text\n";
    let mut decl = pack(
        Name::new("canon-math"),
        entry_src,
        vec![VerbDecl::read(Name::new("canon-math.mul7"), INPUT, OUTPUT)],
        vec![
            record(INPUT, vec![field("n", U64)]),
            record(
                OUTPUT,
                vec![
                    field("owner", Optional(Box::new(Text))),
                    field("answer", U64),
                ],
            ),
        ],
    );
    decl.grant_asked.powers.insert(powers::READ);
    decl.files.push(FileDecl::of("skills/math.md", note_bytes));

    let Value::Object(fields) = serde_json::to_value(&decl).expect("declaration json") else {
        panic!("declaration must serialize as object");
    };
    let mut md = String::from("---\ndescription: Canonical PACK.md sandboxed pack.\n");
    for (k, v) in fields {
        let line = match k.as_str() {
            "name" => decl.name.to_string(),
            "version" => decl.version.to_string(),
            _ => v.to_string(),
        };
        md.push_str(&format!("{k}: {line}\n"));
    }
    md.push_str("---\n\n# Canon Math\n");

    write_file(dir.path(), "PACK.md", md.as_bytes());
    write_file(dir.path(), "body/index.ts", entry_src);
    write_file(dir.path(), "skills/math.md", note_bytes);
    let home = Served::changed(linked, "artifacts", runs_programs);
    let seat = home.seat("member");
    home.member(&seat);
    let denied = home.run_as(&seat, install(&dir));
    assert_eq!(denied.status.code(), Some(1), "{denied:?}");
    let catalogue = home.owner("pack.list_catalogue", Value::Null);
    let packs = catalogue["packs"].as_array().unwrap();
    assert!(packs.iter().all(|pack| pack["name"] != "canon-math"));
    assert!(said(home.run(install(&dir))).contains("canon-math: installed"));
    let result = call(&home, "canon-math.mul7", json!({"n":6}));
    assert_eq!(result, json!({"owner":"canon-math","answer":42}));
}

#[test]
fn up2b_install_from_folder_hands_shipped_skill_and_lens_through_hubs_taker() {
    let mut home = Served::with(linked, "artifacts hubs skills lens");
    let folder = TempDir::new().expect("pack folder");
    let skill = "skills/triage/SKILL.md";
    let lens = "lenses/about/about.lens.json";
    let decl = json!({"name": "demo-pack", "version": "1.0.0", "files": [skill, lens]});
    write_file(folder.path(), "declaration.json", decl.to_string());
    write_file(
        folder.path(),
        skill,
        b"---\nname: triage\ndescription: Sort mail.\n---\nSort by date.\n",
    );
    write_file(folder.path(), lens, pack_lens::builtin::SHIPPED[0].bytes);

    said(home.run(install(&folder)));
    let catalogue = home.owner_at(&Value::Null, "pack.list_catalogue", Value::Null);
    assert!(
        catalogue["packs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| { p["name"] == "demo-pack" && !p["pin_in_force"].is_null() })
    );
    let skills = home.owner_at(
        &Value::Null,
        "skills.list",
        json!({"name": "triage", "states": ["Candidate", "InUse"], "count": null}),
    );
    assert_eq!(skills.as_array().unwrap().len(), 1, "{skills}");
    assert_eq!(skills[0]["state"], "Candidate");
    assert_eq!(
        skills[0]["origin"],
        json!({"Shipped": {"pack": "demo-pack"}})
    );
    let lenses = home.owner_at(
        &Value::Null,
        "lens.list",
        json!({"slot": {"pack": "lens", "view": "about"}, "after": null, "count": null}),
    );
    assert_eq!(lenses["versions"].as_array().unwrap().len(), 1, "{lenses}");

    let before = receipts(&home);
    assert_eq!(before[2], 2);
    said(home.run(install(&folder)));
    assert_eq!(receipts(&home), before);
    // A listed lens is not necessarily live. Its taker's receipt records the proposal.
    let receipts = core_gate::commit::every_receipt(&home.stop().gate().store_snapshot());
    assert!(receipts.iter().any(|r| {
        r.verb == pack_lens::fills::TAKE_FETCHED && r.word == Some(pack_lens::words::PROPOSED)
    }));
}

#[test]
fn up2b_install_from_folder_fails_when_the_skill_taker_refuses() {
    let home = Served::changed(linked, "artifacts hubs skills", runs_programs);
    // B7's sample ships a SKILL.md without frontmatter. Here the taker is installed.
    let result = home.run(install(&hub("1.0.0", b"finish({});")));
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert_eq!(result.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("hubs.take_shipped") && stderr.contains("skills.file_unreadable"),
        "{stderr}"
    );
}
