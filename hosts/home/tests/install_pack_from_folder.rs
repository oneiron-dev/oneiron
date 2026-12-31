//! End-to-end tests for `oneiron [--as <folder>] install --from <folder>` (Wave B7).

use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::powers;
use core_pack_api::{
    BodyForm, ContentHash, Declaration, FieldDecl, FileDecl, FormDecl, FormShape, VerbDecl, Version,
};
use host_home::linked::linked;
use proofs_host::program::{Home, shown};
use proofs_host::seats::{Served, runs_programs};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn write_file(root: &Path, rel: &str, bytes: &[u8]) {
    let full = root.join(rel);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    fs::write(full, bytes).expect("write test file");
}

fn count_receipts(home: &Home, verb: &str) -> usize {
    let mut count = 0;
    let mut after: Option<Value> = None;
    loop {
        let ask = json!({"from": 0_u64, "to": u64::MAX, "after": after});
        let page = home.owner_at(&Value::Null, "vault.receipts", ask);
        if let Some(items) = page["receipts"].as_array() {
            count += items.iter().filter(|r| r["verb"] == verb).count();
        }
        let next = page["next"].clone();
        if next.is_null() {
            break;
        }
        after = Some(next);
    }
    count
}

fn call_sandboxed_json(home: &Home, verb: &str, args: Value) -> Value {
    let raw_in = hex::encode(args.to_string().as_bytes());
    let answer = home.ask(
        "call",
        json!({
            "verb": verb,
            "args_raw": raw_in,
            "place": home.place,
        }),
    );
    assert_eq!(
        answer["result"]["answer"],
        "done",
        "{verb}: {}",
        shown(&answer)
    );
    let raw_out = answer["result"]["output_raw"]
        .as_str()
        .and_then(hex::decode_vec)
        .expect("output_raw hex");
    serde_json::from_slice(&raw_out).expect("sandboxed JSON output")
}

fn make_hub_correction_record_folder(
    version: &str,
    entry_src: &[u8],
    hash_override: Option<&str>,
) -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    let entry_hash = ContentHash::of(entry_src);
    let entry_hex = hash_override
        .map(str::to_owned)
        .unwrap_or_else(|| hex::encode(&entry_hash.0));
    let skill_bytes = b"# Correction Record\nRecord factual corrections.\n";
    let skill_hex = hex::encode(&ContentHash::of(skill_bytes).0);

    write_file(
        dir.path(),
        "PACK.md",
        b"# Correction Record\nHub pack prose.\n",
    );
    write_file(dir.path(), "body/index.ts", entry_src);
    write_file(dir.path(), "skills/record/SKILL.md", skill_bytes);

    let decl_json = json!({
        "name": "correction-record",
        "version": version,
        "intent": "Records factual corrections made after a model response.",
        "body": {
            "form": "sandboxed",
            "entry": "body/index.ts",
            "content_hash_sha256": entry_hex,
        },
        "kinds": [
            {
                "name": "correction-record.entry",
                "table": "correction-record.entry",
                "shape": "Table",
                "reader_rule": "AnyoneInThePlace",
            }
        ],
        "effects": [
            { "name": "correction-record.write", "guarded": false }
        ],
        "verbs": [
            {
                "name": "correction-record.inspect",
                "access": "read",
                "input_form": "correction-record.inspect_in",
                "output_form": "correction-record.inspect_out",
            },
            {
                "name": "correction-record.record",
                "access": "write",
                "input_form": "correction-record.record_in",
                "output_form": "correction-record.record_out",
                "class": "checkin.class.reversible_work",
                "undo": "one_way",
                "effects": ["correction-record.write"],
            }
        ],
        "keys": [],
        "grant_asked": {
            "powers": ["memory.read"],
        },
        "words": {
            "purposes": ["correction-record.id"],
            "receipt_words": ["correction-record.recorded"],
            "error_words": ["correction-record.empty"],
            "role_presets": {
                "member": ["correction-record.inspect", "correction-record.record"],
                "delegate": ["correction-record.inspect"],
            },
        },
        "files": [
            {
                "path": "skills/record/SKILL.md",
                "len": skill_bytes.len(),
                "sha256": skill_hex,
            }
        ],
        "forms": {
            "correction-record.inspect_in": {
                "subject": "Id",
                "before": "string",
                "after": "string",
                "weight": "U64",
            },
            "correction-record.inspect_out": {
                "verb": "string",
                "subject": "Id",
                "changed": "boolean",
                "score": "U64",
                "summary": "string",
            },
            "correction-record.record_in": { "subject": "Id", "note": "string" },
            "correction-record.record_out": { "ok": "boolean" },
        },
    });
    write_file(
        dir.path(),
        "declaration.json",
        serde_json::to_vec_pretty(&decl_json)
            .expect("serialize declaration.json")
            .as_slice(),
    );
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
    let folder = make_hub_correction_record_folder("1.0.0", entry_src, None);
    let folder_str = folder.path().to_str().expect("utf8 path");

    // 1. First install succeeds and reports installed.
    let first = home.run(["install", "--from", folder_str]);
    let first_stdout = String::from_utf8_lossy(&first.stdout);
    let first_stderr = String::from_utf8_lossy(&first.stderr);
    assert!(
        first.status.success(),
        "first install failed:\nstdout: {first_stdout}\nstderr: {first_stderr}"
    );
    assert!(
        first_stdout.contains("correction-record: installed"),
        "unexpected stdout: {first_stdout}"
    );

    // 2. Call the installed sandboxed TS verb through the door and verify QuickJS computation.
    let computed = call_sandboxed_json(
        &home,
        "correction-record.inspect",
        json!({
            "subject": "claim-42",
            "before": "mars",
            "after": "venus",
            "weight": 14,
        }),
    );
    assert_eq!(
        computed,
        json!({
            "verb": "correction-record.inspect",
            "subject": "claim-42",
            "changed": true,
            "score": 42,
            "summary": "mars -> venus",
        })
    );

    // 3. Second install on the exact same folder is idempotent with zero new install or upload receipts.
    let installs_before = count_receipts(&home, "pack.install");
    let uploads_before = count_receipts(&home, "artifacts.upload");
    let second = home.run(["install", "--from", folder_str]);
    let second_stdout = String::from_utf8_lossy(&second.stdout);
    let second_stderr = String::from_utf8_lossy(&second.stderr);
    assert!(
        second.status.success(),
        "second install failed:\nstdout: {second_stdout}\nstderr: {second_stderr}"
    );
    assert!(
        second_stdout.contains("correction-record: already installed (1.0.0)"),
        "unexpected stdout: {second_stdout}"
    );
    assert_eq!(
        count_receipts(&home, "pack.install"),
        installs_before,
        "idempotent re-install must write zero new pack.install receipts"
    );
    assert_eq!(
        count_receipts(&home, "artifacts.upload"),
        uploads_before,
        "idempotent re-install must write zero new artifacts.upload receipts"
    );

    // 4. Tampered entry hash exits non-zero cleanly before touching the door.
    let bad_hex = "f".repeat(64);
    let tampered = make_hub_correction_record_folder("1.0.0", entry_src, Some(&bad_hex));
    let tampered_out = home.run([
        "install",
        "--from",
        tampered.path().to_str().expect("utf8 path"),
    ]);
    assert!(
        !tampered_out.status.success(),
        "tampered entry hash must fail"
    );

    // 5. Conflicting version folder exits non-zero and never silently overwrites 1.0.0.
    let v2 = make_hub_correction_record_folder("2.0.0", entry_src, None);
    let v2_out = home.run(["install", "--from", v2.path().to_str().expect("utf8 path")]);
    let v2_stdout = String::from_utf8_lossy(&v2_out.stdout);
    assert!(
        !v2_out.status.success(),
        "conflicting version must exit non-zero"
    );
    assert!(
        v2_stdout.contains("correction-record: in force in another version (1.0.0)"),
        "unexpected conflict stdout: {v2_stdout}"
    );
    assert_eq!(count_receipts(&home, "pack.install"), installs_before);
    assert_eq!(count_receipts(&home, "artifacts.upload"), uploads_before);
}

fn make_canonical_pack_md_folder() -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    let entry_src = br#"
        interface Listed { name: string; owner: string }
        const rows = await oneiron.call<Listed[]>("pack.list_verbs", null);
        const own = rows.find(row => row.name === verb);
        const { n }: { n: number } = JSON.parse(input);
        finish({ owner: own?.owner ?? null, answer: n * 7 });
    "#;
    let code = ContentHash::of(entry_src);
    let note_bytes = b"canonical pack skill text\n";

    let mut decl = Declaration::new(Name::new("canon-math"), Version::new(1, 0, 0));
    decl.body = BodyForm::Sandboxed { code };
    decl.grant_asked.powers.insert(powers::READ);
    decl.verbs.push(VerbDecl::read(
        Name::new("canon-math.mul7"),
        Name::new("canon-math.in"),
        Name::new("canon-math.out"),
    ));
    decl.forms = vec![
        FormDecl {
            name: Name::new("canon-math.in"),
            shape: FormShape::Record(vec![FieldDecl {
                name: "n".into(),
                shape: FormShape::U64,
            }]),
        },
        FormDecl {
            name: Name::new("canon-math.out"),
            shape: FormShape::Record(vec![
                FieldDecl {
                    name: "owner".into(),
                    shape: FormShape::Optional(Box::new(FormShape::Text)),
                },
                FieldDecl {
                    name: "answer".into(),
                    shape: FormShape::U64,
                },
            ]),
        },
    ];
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
    dir
}

#[test]
fn b7_install_from_folder_canonical_pack_md_and_non_owner_refused() {
    let home = Served::changed(linked, "artifacts", runs_programs);
    let folder = make_canonical_pack_md_folder();
    let folder_str = folder.path().to_str().expect("utf8 path");

    // 1. Non-Owner caller (`--as <seat>`) is refused with exit 1 and leaves nothing installed.
    let seat = home.seat("member");
    home.member(&seat);
    let denied = home.run_as(&seat, ["install", "--from", folder_str]);
    assert_eq!(
        denied.status.code(),
        Some(1),
        "non-Owner must exit 1:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&denied.stdout),
        String::from_utf8_lossy(&denied.stderr),
    );
    let catalogue_before = home.owner("pack.list_catalogue", Value::Null);
    let installed_before = catalogue_before["packs"]
        .as_array()
        .expect("packs array")
        .iter()
        .any(|p| p["name"] == "canon-math");
    assert!(
        !installed_before,
        "non-Owner refusal must leave nothing installed"
    );

    // 2. Owner installs the canonical PACK.md sandboxed pack cleanly.
    let installed = home.run(["install", "--from", folder_str]);
    let stdout = String::from_utf8_lossy(&installed.stdout);
    let stderr = String::from_utf8_lossy(&installed.stderr);
    assert!(
        installed.status.success(),
        "owner install failed:\nstdout: {stdout}\nstderr: {stderr}"
    );
    assert!(
        stdout.contains("canon-math: installed"),
        "unexpected stdout: {stdout}"
    );

    // 3. Call the installed sandboxed verb through the door and verify QuickJS execution.
    let result = call_sandboxed_json(&home, "canon-math.mul7", json!({ "n": 6 }));
    assert_eq!(result, json!({ "owner": "canon-math", "answer": 42 }));
}

#[test]
fn up2b_install_from_folder_hands_shipped_skill_and_lens_through_hubs_taker() {
    let mut home = Served::with(linked, "artifacts hubs skills lens");
    let folder = TempDir::new().expect("pack folder");
    let skill = "skills/triage/SKILL.md";
    let lens = "lenses/about/about.lens.json";
    let decl = json!({"name": "demo-pack", "version": "1.0.0", "files": [skill, lens]});
    write_file(
        folder.path(),
        "declaration.json",
        decl.to_string().as_bytes(),
    );
    write_file(
        folder.path(),
        skill,
        b"---\nname: triage\ndescription: Sort mail.\n---\nSort by date.\n",
    );
    write_file(folder.path(), lens, pack_lens::builtin::SHIPPED[0].bytes);

    let install = [
        "install",
        "--from",
        folder.path().to_str().expect("utf8 path"),
    ];
    let first = home.run(install);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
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

    let verbs = ["pack.install", "artifacts.upload", "hubs.take_shipped"];
    let before = verbs.map(|verb| count_receipts(&home, verb));
    assert_eq!(before[2], 2);
    let second = home.run(install);
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert_eq!(verbs.map(|verb| count_receipts(&home, verb)), before);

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
    let folder = make_hub_correction_record_folder("1.0.0", b"finish({});", None);
    let result = home.run([
        "install",
        "--from",
        folder.path().to_str().expect("utf8 path"),
    ]);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert_eq!(result.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("hubs.take_shipped") && stderr.contains("skills.file_unreadable"),
        "{stderr}"
    );
}
