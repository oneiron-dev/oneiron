use super::support::{Host, NOW, place, request};
use core_pack_api::base::register::Name;
use host_job_unit::{Cause, Error, JobControl};
use std::cell::{Cell, RefCell};

const WHY: Name = Name::new("test.too_busy");
#[test]
fn a_refused_start_never_runs_and_ends_once() {
    for refused_at in [1, 2] {
        for doubts in 0..4 {
            let p = place();
            let request = request(&p, 1);
            let key = request.key;
            let host = Host::default();
            host.doubts.set(doubts);
            let asked = Cell::new(0);
            let admit = || {
                asked.set(asked.get() + 1);
                if asked.get() == refused_at {
                    Err(WHY)
                } else {
                    Ok(())
                }
            };
            let control = JobControl::open(&p.journal).unwrap();
            let refused = control.launch_when(&request, NOW, &host, &admit);
            assert_eq!(asked.get(), refused_at);
            assert_eq!(
                refused,
                Err(if doubts == 0 {
                    Error::Barred
                } else {
                    Error::Unknown
                })
            );
            assert_eq!(control.barred(key).unwrap(), Some(WHY));

            let reopened = JobControl::open(&p.journal).unwrap();
            for _ in 1..doubts {
                assert_eq!(reopened.end(key).unwrap(), None);
                assert_eq!(reopened.collect(key, &host), Err(Error::Unknown));
            }
            let end = reopened.collect(key, &host).unwrap().expect("one end");
            assert_eq!((end.key, end.cause, end.exit), (key, Cause::Barred, None));
            assert_eq!((end.start, end.empty), (NOW, NOW));
            assert_ne!(end.release, key);

            let again = control.launch(&request, NOW, &host);
            assert_eq!(again.unwrap_err(), Error::Exists);
            assert_eq!(control.end(key).unwrap(), Some(end));
            let mut steps = match refused_at {
                1 => Vec::new(),
                _ => vec!["isolate", "arm"],
            };
            steps.extend(vec!["disarm"; doubts + 1]);
            assert_eq!(host.names(), steps);
        }
    }
}

#[test]
fn an_admitted_start_is_a_plain_launch() {
    let p = place();
    let request = request(&p, 1);
    let (host, asked) = (Host::default(), RefCell::new(Vec::new()));
    let admit = || {
        asked.borrow_mut().push(host.names().len());
        Ok(())
    };
    let control = JobControl::open(&p.journal).unwrap();
    let plan = control.launch_when(&request, NOW, &host, &admit).unwrap();
    assert_eq!(plan, control.plan(&request, NOW).unwrap());
    assert_eq!(host.names(), ["isolate", "arm", "exec"]);
    assert_eq!(
        *asked.borrow(),
        [0, 2],
        "before anything is made, and armed"
    );
    assert_eq!(control.barred(request.key).unwrap(), None);
    assert_eq!(control.end(request.key).unwrap(), None);
}
