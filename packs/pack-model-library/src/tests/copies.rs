use super::{bench::Bench, entry, id, other_place, place, plan};
use crate::copy::*;
use core_pack_api::decls::{grant::Holder, setting::Value};
use proptest::prelude::*;

fn evidence() -> Evidence {
    Evidence {
        machine: id("machine"),
        at_place: place(),
        volume: id("volume"),
        copy: id("copy"),
        build: BuildName::from(&entry("first").original),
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

fn machine(b: &mut Bench) {
    b.cx.actor = Holder::machine(id("machine"));
    b.cx.for_whom = b.cx.actor;
}

#[test]
fn reported_copies_must_be_current_and_in_the_plan_to_serve() {
    use Standing::*;
    let mut serving = evidence();
    serving.served = true;
    for (report, standing) in [
        (evidence(), Verified),
        (serving, Served),
        (failed(None, Reason::NotThere), Missing),
        (failed(Some("model.gguf"), Reason::NotThere), Held),
        (
            failed(Some("1_Pooling/config.json"), Reason::OtherBytes),
            Held,
        ),
        (failed(None, Reason::NotPinned), Held),
        (failed(None, Reason::Unreadable), Held),
    ] {
        let mut b = Bench::new();
        let mut p = plan();
        let mut same = entry("alias");
        same.original = p.entries[0].original.clone();
        p.entries.extend([entry("second"), same]);
        b.publish(&p);
        assert_eq!(b.answer(REPORT, &report).unwrap_err().word, WRONG_CALLER);
        machine(&mut b);
        let elsewhere = Evidence {
            at_place: other_place(),
            ..report.clone()
        };
        let other = Evidence {
            machine: id("other machine"),
            ..report.clone()
        };
        for wrong in [other, elsewhere] {
            assert_eq!(b.answer(REPORT, &wrong).unwrap_err().word, WRONG_CALLER);
        }
        let read = |b: &mut Bench| b.act::<Copies>(WHERE, &Where {}).unwrap();
        let second = BuildName::from(&p.entries[1].original);
        let mut unknown = report.clone();
        unknown.build.repo = "org/unlisted".into();
        if unknown.failed.is_none() {
            assert_eq!(b.answer(REPORT, &unknown).unwrap_err().word, NOT_IN_PLAN);
        }
        let mut wanted = vec![report.build.clone(), second];
        assert_eq!(read(&mut b).wanted, wanted);
        for changed in [true, false] {
            assert_eq!(b.act::<Filed>(REPORT, &report).unwrap().changed, changed);
        }
        let proved = matches!(standing, Verified | Served);
        if proved {
            wanted.remove(0);
        }
        let listed = read(&mut b);
        assert_eq!(listed.wanted, wanted);
        let [found] = listed.copies.as_slice() else {
            panic!("one copy expected")
        };
        assert!(found.planned && !found.due);
        assert_eq!(found.standing, standing);
        assert_eq!(found.eligible(), proved);
        b.cx.settings.insert(VERIFY_EVERY, Value::Int(1));
        let overdue = read(&mut b);
        assert_eq!(overdue.wanted, wanted);
        assert!(overdue.copies[0].due && !overdue.copies[0].eligible());
    }
}

#[test]
fn evidence_that_contradicts_itself_or_names_a_path_is_refused() {
    let mut b = Bench::new();
    machine(&mut b);
    let invalid = |report| {
        assert_eq!(
            b.answer(REPORT, &report).unwrap_err().word,
            INVALID_COPY,
            "{report:?}"
        )
    };
    let names: &[fn(&mut Evidence)] = &[
        |e| e.build.repo = "/models".into(),
        |e| e.build.repo = "https://example.org/first".into(),
        |e| e.build.revision = "main..next".into(),
        |e| e.build.format = "gguf ".repeat(100),
    ];
    for base in [evidence(), failed(None, Reason::NotThere)] {
        for edit in names {
            let mut report = base.clone();
            edit(&mut report);
            invalid(report);
        }
    }
    let edits: &[fn(&mut Evidence)] = &[
        |e| e.began = 21,
        |e| e.logical_bytes = 0,
        |e| e.manifest_sha256 = None,
        |e| e.manifest_sha256 = Some("0F".repeat(32)),
        |e| e.manifest_sha256 = Some("0f".repeat(31)),
    ];
    for edit in edits {
        let mut report = evidence();
        edit(&mut report);
        invalid(report);
    }
    for file in [
        "/etc/hosts",
        "../LICENSE",
        "1_Pooling//config.json",
        "my file",
        "",
    ] {
        invalid(failed(Some(file), Reason::Unreadable));
    }
    let mut lost = failed(None, Reason::NotThere);
    lost.served = true;
    invalid(lost);
    let report = Evidence {
        served: true,
        ..evidence()
    };
    b.act::<Filed>(REPORT, &report).unwrap();
    let copies: Copies = b.act(WHERE, &Where {}).unwrap();
    assert!(!copies.copies[0].planned && !copies.copies[0].eligible());
}

#[test]
fn an_overlapping_run_can_replace_a_future_reading_after_a_clock_reset() {
    let mut b = Bench::new();
    machine(&mut b);
    b.act::<Filed>(REPORT, &evidence()).unwrap();
    let next = Evidence {
        run: id("next"),
        began: 12,
        ended: 14,
        ..evidence()
    };
    assert_eq!(b.answer(REPORT, &next).unwrap_err().word, OLD_RUN);
    b.cx.at.0 = 15;
    let retold = Evidence {
        run: evidence().run,
        ..next.clone()
    };
    assert_eq!(b.answer(REPORT, &retold).unwrap_err().word, OLD_RUN);
    assert!(b.act::<Filed>(REPORT, &next).unwrap().changed);
}

proptest! {
    #[test]
    fn a_run_never_gives_way_to_an_older_one(
        runs in proptest::collection::vec((0u8..6, 0u64..40, 0u64..10, any::<bool>()), 1..12),
    ) {
        let mut b = Bench::new();
        machine(&mut b);
        let mut stands: Option<Evidence> = None;
        for (run, began, took, served) in runs {
            let run = id(&format!("run {run}"));
            let new = Evidence { run, began, ended:began+took, served, ..evidence() };
            let accepted = stands.as_ref().is_none_or(|old| {
                if run==old.run { (began,new.ended)==(old.began,old.ended) }
                else { began>=old.ended }
            });
            let result=b.act::<Filed>(REPORT,&new);
            if accepted {
                prop_assert_eq!(result.unwrap().changed,stands.as_ref()!=Some(&new));
                stands=Some(new);
            } else {
                prop_assert_eq!(result.unwrap_err().word,OLD_RUN);
            }
            let listed: Copies=b.act(WHERE,&Where{}).unwrap();
            prop_assert_eq!(&listed.copies[0].evidence,stands.as_ref().unwrap());
        }
    }

    #[test]
    fn one_run_has_one_account(
        logical_bytes in 29u64..32,
        measured_bytes in 4095u64..4098,
        pin in "pin|other",
        fails: bool,
    ) {
        let mut b = Bench::new();
        machine(&mut b);
        let old = evidence();
        b.act::<Filed>(REPORT, &old).unwrap();
        let failed = fails.then(|| Failure {
            file:Some("LICENSE".into()), reason:Reason::OtherBytes,
        });
        let mut new = Evidence {logical_bytes, measured_bytes, pin:id(&pin), failed, ..evidence()};
        let same = new == old;
        for served in [false, true] {
            new.served = served;
            let reply = b.act::<Filed>(REPORT, &new);
            match (same, fails && served) {
                (_, true) => prop_assert_eq!(reply.unwrap_err().word, INVALID_COPY),
                (false, _) => prop_assert_eq!(reply.unwrap_err().word, OLD_RUN),
                (true, _) => prop_assert_eq!(reply.unwrap().changed, served),
            }
        }
    }
}
