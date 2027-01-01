//! The library must recheck both policy and access when a read is released.
use proofs_host::kit::{Kit, cases, put};
use proofs_host::program::{Seat, with};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::symlink;

#[test]
fn kit_piece() {
    let kit = Kit::new("library", &["notes"]);
    let seats = ["lead", "reader", "second", "writer"];
    let [lead, reader, second, writer] = seats.map(|label| kit.member_seat(label));
    let room = kit.room(&[&lead, &reader, &second, &writer]);
    let shared =
        |seat, title, words| kit.written(seat, &kit.place, "observation", title, words, &["house"]);
    let handbook = shared(
        &writer,
        "Handbook",
        "dock at bay two\nSECRET-LINE code 771\nundock after it\n",
    );
    let payroll = shared(&writer, "Payroll", "salary figures for the crew\n");
    let foreign = shared(&lead, "Handbook", "dock anywhere you like today");
    let folder = fs::canonicalize(kit.machine.folder()).unwrap();
    let exports = folder.join("exports");
    fs::create_dir(&exports).unwrap();
    for (name, words) in [
        (
            "exports/guide.md",
            "orbit burn at dawn\nfuel SECRET-LINE reserve\norbit fuel check\n",
        ),
        ("exports/crew.md", "the Orbit is low\n"),
        ("exports/orbital.md", "orbital mechanics\n"),
        ("exports/secret.md", "orbit fuel secret plans\n"),
        ("far.md", "orbit fuel far away\n"),
    ] {
        fs::write(folder.join(name), words).unwrap();
    }
    symlink(folder.join("far.md"), exports.join("link.md")).unwrap();
    let audit_paths = ["audit-house", "audit-lead"].map(|name| folder.join(name));
    let policy_path = folder.join("policy.json");
    let profile = json!({"vault":kit.status["vault"], "place":kit.place, "room":room, "lead":lead.id, "reader":reader.id,
        "writer":writer.id, "exports":exports, "policy":policy_path, "audits":audit_paths});
    let policy = json!({"never_serve":["secret.md", "Payroll"], "exceptions":{"secret.md":[second.id], "Payroll":[lead.id]},
        "exclude_lines":["SECRET-LINE"]});
    let set_policy = |value: &Value| fs::write(&policy_path, value.to_string()).unwrap();
    set_policy(&policy);
    let frame =
        |note: &Value, input: Value| kit.frame(&lead, &room, "read", note, json!({}), input);
    let audited = |seat: &Seat, profile: &Value, op: &str, frame: &Value, during: &dyn Fn()| {
        let audits = || {
            audit_paths
                .each_ref()
                .map(|path| fs::read_to_string(path).unwrap_or_default())
        };
        let before = audits();
        let reply = kit.heard(kit.command(seat, op, profile), frame, |_| {
            during();
            format!("{}\n", frame["revision"])
        });
        let after = audits();
        for (old, new) in before.iter().zip(&after) {
            assert!(new.len() > old.len());
        }
        let logs = after.concat();
        for word in ["SECRET-LINE", "secret", "Payroll", "orbit", ".md", "dock"] {
            assert!(!logs.contains(word), "{word}");
        }
        assert!(!reply.refs.to_string().contains("SECRET-LINE"));
        reply
    };
    let read = |op: &str, note: &Value, input: Value| {
        audited(&reader, &profile, op, &frame(note, input), &|| ())
    };

    let opened = read("open", &handbook, json!({})).is("done");
    assert_eq!(opened.refs[0]["text"], "dock at bay two\nundock after it\n");
    let guide = read("read_memory", &handbook, json!({"path":"guide.md"})).is("done");
    assert_eq!(
        guide.refs[0]["text"],
        "orbit burn at dawn\norbit fuel check\n"
    );
    // Search matches every whole word, case-insensitively, on visible lines.
    for [query, found] in cases(json!([["ORBIT", [{"path":"crew.md"}, {"path":"guide.md"}]],
        ["fuel orbit", [{"path":"guide.md"}]], ["reserve", []], ["far", []]]))
    {
        assert_eq!(
            read("search_memory", &handbook, json!({"query":query}))
                .is("done")
                .refs,
            found
        );
    }
    // Withheld and missing files must be indistinguishable before release.
    for name in [
        "nothing.md",
        "secret.md",
        "../far.md",
        "link.md",
        "./guide.md",
    ] {
        let reply = read("read_memory", &handbook, json!({"path":name}));
        assert_eq!(reply.because("refused", "not-found").gos, 0, "{name}");
    }
    for note in [&payroll, &foreign] {
        read("open", note, json!({})).because("refused", "not-found");
    }
    let more = json!({"query":"orbit", "exports":"/"});
    read("search_memory", &handbook, more).because("refused", "invalid-request");

    let during = |op: &str, input, act: &dyn Fn()| {
        audited(&reader, &profile, op, &frame(&handbook, input), act)
    };
    let stricter = put(&policy, "/never_serve", json!(["Handbook"]));
    during("open", json!({}), &|| set_policy(&stricter)).because("refused", "not-found");
    set_policy(&policy);
    let swap = || {
        fs::remove_file(exports.join("guide.md")).unwrap();
        symlink("../far.md", exports.join("guide.md")).unwrap();
    };
    during("read_memory", json!({"path":"guide.md"}), &swap).because("refused", "not-found");

    for bad in [json!({}), put(&policy, "/exclude_lines", json!([""]))] {
        set_policy(&bad);
        let reply = read("search_memory", &handbook, json!({"query":"orbit"}));
        assert_eq!(reply.because("refused", "policy-unavailable").gos, 0);
    }
    set_policy(&policy);

    // An exception follows the authenticated reader, even when the profile names someone else.
    let profile = put(&profile, "/reader", second.id.clone());
    let secret = frame(&handbook, json!({"path":"secret.md"}));
    audited(&second, &profile, "read_memory", &secret, &|| ()).is("done");
    let forged = audited(&reader, &profile, "read_memory", &secret, &|| ());
    assert_eq!(forged.because("refused", "not-authorized").gos, 0);

    let half = with(&profile, json!({"audits":[audit_paths[0], folder]}));
    let open = frame(&handbook, json!({}));
    kit.run(&second, "open", &half, &open)
        .because("refused", "audit-unavailable");
    kit.answered(&second, "open", &profile, &open, &["stop"])
        .because("refused", "stopped");
    let revoked = audited(&second, &profile, "open", &open, &|| kit.revoke(&second));
    assert_eq!(revoked.is("refused").gos, 1);
}
