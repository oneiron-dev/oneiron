//! The kit's library: an enrolled lead reads shared Notes and exported memory files. The policy is read
//! again for every read and comes before any match, count or look-up; what is withheld, missing or
//! outside reads alike; and both audit files take a line that quotes nothing.
use proofs_host::kit::{Kit, Reply, cases, put};
use proofs_host::program::{Seat, with};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

struct Library {
    kit: Kit,
    lead: Seat,
    folder: PathBuf,
    profile: Value,
}

impl Library {
    /// A read of an op about one note, `during` done while the host decides.
    fn told(&self, seat: &Seat, op: &str, note: &Value, input: Value, during: impl Fn()) -> Reply {
        let room = &self.profile["room"];
        let frame = self
            .kit
            .frame(&self.lead, room, "read", note, json!({}), input);
        let audits = || {
            let read = |name| fs::read_to_string(self.folder.join(name)).unwrap_or_default();
            ["audit-house", "audit-lead"].map(read)
        };
        let before = audits();
        let reply = self
            .kit
            .heard(self.kit.command(seat, op, &self.profile), &frame, |_| {
                during();
                format!("{}\n", frame["revision"])
            });
        // Served or refused, a read leaves its line in both files; neither it nor the reply quotes.
        let after = audits();
        assert!(after[0].len() > before[0].len() && after[1].len() > before[1].len());
        for word in ["SECRET-LINE", "secret", "Payroll", "orbit", ".md", "dock"] {
            assert!(!after.concat().contains(word), "{word}");
        }
        assert!(!reply.refs.to_string().contains("SECRET-LINE"));
        reply
    }

    fn policy(&self, policy: &Value) {
        fs::write(self.folder.join("policy.json"), policy.to_string()).unwrap();
    }
}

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
    let profile = json!({"vault":kit.status["vault"], "place":kit.place, "room":room, "lead":lead.id, "reader":reader.id,
        "writer":writer.id, "exports":exports, "policy":folder.join("policy.json"),
        "audits":[folder.join("audit-house"), folder.join("audit-lead")]});
    let policy = json!({"never_serve":["secret.md", "Payroll"], "exceptions":{"secret.md":[second.id], "Payroll":[lead.id]},
        "exclude_lines":["SECRET-LINE"]});
    let mut library = Library {
        kit,
        lead,
        folder,
        profile,
    };
    library.policy(&policy);
    let read = |op: &str, note: &Value, input: Value| library.told(&reader, op, note, input, || ());

    // What an enrolled lead is served: the clean text of the shared Note and of the exported files.
    let opened = read("open", &handbook, json!({})).is("done");
    assert_eq!(opened.refs[0]["text"], "dock at bay two\nundock after it\n");
    let guide = read("read_memory", &handbook, json!({"path":"guide.md"})).is("done");
    assert_eq!(
        guide.refs[0]["text"],
        "orbit burn at dawn\norbit fuel check\n"
    );
    // Whole words, all of them, in any case, in the clean text alone.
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
    // Withheld, missing, outside or linked: one answer, and the host is not asked.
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

    // A read is worked out again after the release: what changed meanwhile is seen.
    let during = |op, input, act: &dyn Fn()| library.told(&reader, op, &handbook, input, act);
    let stricter = put(&policy, "/never_serve", json!(["Handbook"]));
    during("open", json!({}), &|| library.policy(&stricter)).because("refused", "not-found");
    library.policy(&policy);
    let swap = || {
        fs::remove_file(exports.join("guide.md")).unwrap();
        symlink("../far.md", exports.join("guide.md")).unwrap();
    };
    during("read_memory", json!({"path":"guide.md"}), &swap).because("refused", "not-found");
    // A policy that is missing or not whole serves nothing at all.
    for bad in [json!({}), put(&policy, "/exclude_lines", json!([""]))] {
        library.policy(&bad);
        let reply = read("search_memory", &handbook, json!({"query":"orbit"}));
        assert_eq!(reply.because("refused", "policy-unavailable").gos, 0);
    }
    library.policy(&policy);

    // An exception lifts a name for the reader the door proves, not for one a profile only names.
    library.profile["reader"] = second.id.clone();
    let secret = json!({"path":"secret.md"});
    library
        .told(&second, "read_memory", &handbook, secret.clone(), || ())
        .is("done");
    let forged = library.told(&reader, "read_memory", &handbook, secret, || ());
    assert_eq!(forged.because("refused", "not-authorized").gos, 0);
    // Nor is a read served that one audit file does not take, or whose reader lost their Grant meanwhile.
    let half = with(
        &library.profile,
        json!({"audits":[library.folder.join("audit-house"), library.folder]}),
    );
    let frame = library.kit.frame(
        &library.lead,
        &half["room"],
        "read",
        &handbook,
        json!({}),
        json!({}),
    );
    library
        .kit
        .run(&second, "open", &half, &frame)
        .because("refused", "audit-unavailable");
    library
        .kit
        .answered(&second, "open", &library.profile, &frame, &["stop"])
        .because("refused", "stopped");
    let revoke = || library.kit.revoke(&second);
    assert_eq!(
        library
            .told(&second, "open", &handbook, json!({}), revoke)
            .is("refused")
            .gos,
        1
    );
}
