use crate::copy::*;
use crate::{PACK, READ, declaration};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::schedule::{JobPlace, When};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use proptest::prelude::*;

fn id(of: &str) -> Id {
    Id::of(Purpose::new("test.copy"), &[of.as_bytes()])
}

fn evidence() -> Evidence {
    Evidence {
        machine: id("machine"),
        at_place: Place::whole_world(id("world")),
        volume: id("volume"),
        copy: id("copy"),
        build: BuildName {
            repo: "example/first".into(),
            revision: "a".repeat(40),
            format: "gguf".into(),
        },
        pin: id("pin"),
        manifest_sha256: Some("0f".repeat(32)),
        run: id("run"),
        began: 10,
        ended: 20,
        logical_bytes: 30,
        measured_bytes: 4096,
        failed: None,
        served: false,
    }
}

fn failed(file: Option<&str>, reason: Reason) -> Evidence {
    let file = file.map(String::from);
    Evidence {
        failed: Some(Failure { file, reason }),
        ..evidence()
    }
}

#[test]
fn the_declaration_adds_evidence_a_read_and_one_schedule() {
    let d = declaration();
    let verb = |name: Name| d.verbs.iter().find(|v| v.name == name).unwrap();
    assert!(verb(REPORT).is_write());
    assert!(!verb(WHERE).is_write());
    assert!(verb(WHERE).effects.is_empty());
    // A machine that may report is given no other power by it, and neither is a reader.
    assert_ne!(verb(REPORT).power, verb(WHERE).power);
    assert_ne!(verb(READ).power, verb(WHERE).power);
    assert!(
        d.verbs
            .iter()
            .all(|v| v.ports.is_empty() && !v.can_make_money_leave())
    );

    let [job] = &d.jobs[..] else {
        panic!("one Schedule: {:?}", d.jobs)
    };
    assert_eq!((&job.name, &job.when), (&VERIFY, &When::PerArming));
    assert_eq!(job.place, JobPlace::Subject);
    assert_eq!(job.power.as_ref(), Some(&VERIFY));
    assert_eq!(d.grant_asked.powers.iter().collect::<Vec<_>>(), [&VERIFY]);
    assert!(d.name == PACK && d.work.is_empty());

    let every = d.keys.iter().find(|k| k.name == VERIFY_EVERY).unwrap();
    assert_eq!(every.default, Value::Absent, "the pack brings no cadence");
    assert!(!every.set_by.is_normal(), "the cadence is the Owner's");
    let kind = |name: Name| d.kinds.iter().find(|k| k.name == name).unwrap();
    assert_eq!(kind(COPY).erased_with, [DUE]);
    assert!(kind(DUE).erased_with.is_empty());
}

#[test]
fn a_standing_says_only_what_the_reading_proved() {
    let served = Evidence {
        served: true,
        ..evidence()
    };
    assert_eq!(served.standing(), Standing::Served);
    assert_eq!(evidence().standing(), Standing::Verified);
    for (file, reason, standing) in [
        (None, Reason::NotThere, Standing::Missing),
        (Some("model.gguf"), Reason::NotThere, Standing::Held),
        (Some("model.gguf"), Reason::OtherBytes, Standing::Held),
        (None, Reason::NotPinned, Standing::Held),
        (None, Reason::Unreadable, Standing::Held),
    ] {
        assert_eq!(failed(file, reason).standing(), standing, "{reason:?}");
    }
}

#[test]
fn evidence_that_contradicts_itself_or_names_a_path_is_refused() {
    let lost = || failed(None, Reason::NotThere);
    let fails = failed(Some("1_Pooling/config.json"), Reason::OtherBytes);
    for sound in [evidence(), lost(), fails] {
        assert_eq!(sound.check(), Ok(()));
    }
    let changed: [fn(&mut Evidence); 9] = [
        |e| e.began = 21,
        |e| e.logical_bytes = 0,
        |e| e.manifest_sha256 = None,
        |e| e.manifest_sha256 = Some("0F".repeat(32)),
        |e| e.manifest_sha256 = Some("0f".repeat(31)),
        |e| e.build.repo = "/models".into(),
        |e| e.build.repo = "https://example.org/first".into(),
        |e| e.build.revision = "main..next".into(),
        |e| e.build.format = "gguf ".repeat(100),
    ];
    let of_a_proof = changed.map(|change| (evidence(), change));
    // A reading that failed is held to the same names, and serves nothing.
    let of_a_loss = [changed[5], changed[7], |e| e.served = true].map(|change| (lost(), change));
    for (mut told, change) in of_a_proof.into_iter().chain(of_a_loss) {
        change(&mut told);
        assert_eq!(told.check().unwrap_err().word, INVALID_COPY, "{told:?}");
    }
    for file in [
        "/etc/hosts",
        "../LICENSE",
        "1_Pooling//config.json",
        "my file",
        "",
    ] {
        let told = failed(Some(file), Reason::Unreadable);
        assert_eq!(told.check().unwrap_err().word, INVALID_COPY, "{file:?}");
    }
}

#[test]
fn only_a_proved_planned_and_current_copy_is_eligible() {
    let found = |standing, planned, due| Found {
        evidence: evidence(),
        standing,
        planned,
        due,
    };
    assert!(found(Standing::Verified, true, false).eligible());
    assert!(found(Standing::Served, true, false).eligible());
    assert!(!found(Standing::Held, true, false).eligible());
    assert!(!found(Standing::Missing, true, false).eligible());
    assert!(!found(Standing::Served, false, false).eligible());
    assert!(!found(Standing::Served, true, true).eligible());
}

#[test]
fn a_reading_from_a_clock_since_set_back_holds_no_newer_one_up() {
    let stands = evidence();
    let next = |began, ended| Evidence {
        run: id("next"),
        began,
        ended,
        ..evidence()
    };
    assert!(
        !next(12, 14).follows(&stands, 20),
        "by one clock it is older"
    );
    assert!(next(12, 14).follows(&stands, 15), "20 has not come yet");
    // The run that stands is not told anew for it.
    let retold = Evidence {
        measured_bytes: 1,
        ..evidence()
    };
    assert!(!retold.follows(&stands, 15));
}

proptest! {
    /// Whatever order runs are reported in, repeated and overlapping ones among them, a reading
    /// that stands is replaced only by one that began after it ended, or by itself.
    #[test]
    fn a_run_never_gives_way_to_an_older_one(
        runs in proptest::collection::vec((0u8..6, 0u64..40, 0u64..10, any::<bool>()), 1..12),
    ) {
        let mut stands: Option<Evidence> = None;
        for (run, began, took, served) in runs {
            let ended = began + took;
            let run = id(&format!("run {run}"));
            let new = Evidence { run, began, ended, served, ..evidence() };
            let Some(old) = &stands else {
                stands = Some(new);
                continue;
            };
            let same = (new.run, new.began, new.ended) == (old.run, old.began, old.ended);
            let newer = new.run != old.run && new.began >= old.ended;
            let now = old.ended.max(new.ended);
            prop_assert_eq!(new.follows(old, now), same || newer);
            if new.follows(old, now) {
                prop_assert!(new.ended >= old.ended);
                stands = Some(new);
            }
        }
    }

    /// A run cannot be told in two ways: its first report settles every fact of it but `served`.
    #[test]
    fn one_run_has_one_account(
        logical_bytes in 29u64..32,
        measured_bytes in 4095u64..4098,
        pin in "pin|other",
        fails: bool,
    ) {
        let stands = evidence();
        let pin = id(&pin);
        let mut new = Evidence { logical_bytes, measured_bytes, pin, ..evidence() };
        if fails {
            new.failed = failed(Some("LICENSE"), Reason::OtherBytes).failed;
        }
        prop_assert_eq!(new.follows(&stands, 20), new == stands);
        new.served = !new.served;
        let told = Evidence { served: false, ..new.clone() };
        prop_assert_eq!(new.follows(&stands, 20), told == stands);
    }
}
