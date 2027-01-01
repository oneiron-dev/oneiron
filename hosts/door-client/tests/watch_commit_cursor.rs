//! Public arrivals over a Unix socket, with independent verification of the
//! 32 one-use names and signatures on each poll.
mod unix;
use core_base::{Id, Purpose};
use host_door_client::{
    Caller, OwnKey,
    arrivals::{ArrivalPage, ArrivalWatch},
};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    io::{self, ErrorKind},
    os::unix::net::UnixListener,
};

fn turn(n: u8) -> String {
    Id::of(Purpose::new("test.turn"), &[&[n]]).to_hex()
}

fn place() -> Value {
    json!({"world": turn(201)})
}

fn result(result: Value) -> Value {
    json!({"jsonrpc":"2.0","id":1,"result":result})
}

fn challenge(call: &Value) -> Value {
    let nonce: [u8; 32] = core_base::hex::decode(call.as_str().unwrap()).unwrap();
    json!({"vault":null,"machine":turn(202),"nonce":nonce,"at":0})
}

struct Watch {
    watch: ArrivalWatch,
    key: OwnKey,
    names: HashSet<String>,
}

impl Watch {
    fn new(after: u64) -> Self {
        Self {
            watch: ArrivalWatch::new(&turn(200), place(), after),
            key: OwnKey::in_memory(),
            names: HashSet::new(),
        }
    }

    fn poll(&mut self, reply: Option<&str>) -> io::Result<ArrivalPage> {
        let before = self.watch.cursor();
        let mut requests = Vec::new();
        let (page, _) = unix::exchange(
            |door| self.watch.poll(door, &self.key),
            |line| {
                let req: Value = serde_json::from_str(line).unwrap();
                let response = match req["method"].as_str() {
                    Some("beat") => {
                        return Some(json!({"jsonrpc":"2.0","id":0,"result":{}}).to_string());
                    }
                    Some("challenge") => {
                        let calls = req["params"]["calls"].as_array().unwrap();
                        let challenges: Vec<_> = calls
                            .iter()
                            .map(|call| json!({"call":call,"challenge":challenge(call)}))
                            .collect();
                        Some(result(json!({"challenges":challenges})).to_string())
                    }
                    Some("arrived") => reply.map(str::to_owned),
                    other => panic!("unexpected {other:?}"),
                };
                requests.push(req);
                response
            },
        );
        let [asked, arrived] = requests.as_slice() else {
            panic!("expected one challenge followed by one arrived")
        };
        assert_eq!(asked["method"], "challenge");
        assert_eq!(arrived["method"], "arrived");
        let params = &arrived["params"];
        assert_eq!(params.as_object().unwrap().len(), 4);
        assert_eq!(params["room"], turn(200));
        assert_eq!(params["place"], place());
        assert_eq!(params["after"], before);
        let calls = asked["params"]["calls"].as_array().unwrap();
        let proofs = params["calls"].as_array().unwrap();
        assert_eq!((calls.len(), proofs.len()), (32, 32));
        for (call, proof) in calls.iter().zip(proofs) {
            assert!(self.names.insert(call.as_str().unwrap().into()));
            assert_eq!(proof.as_object().unwrap().len(), 2);
            assert_eq!(&proof["call"], call);
            let caller: Caller = serde_json::from_value(proof["as"].clone()).unwrap();
            let challenge: core_people::Challenge =
                serde_json::from_value(challenge(call)).unwrap();
            assert!(caller.key == self.key.public() && caller.second.is_none());
            assert!(core_secret::verify(
                &caller.key,
                core_people::proof::PURPOSE_CALLER_PROOF,
                &challenge.message(),
                &caller.signature
            ));
        }
        page
    }
}

#[test]
fn only_a_kept_page_advances_the_first_callers_watch() {
    let mut w = Watch::new(7);
    let reject_other = |w: &mut Watch, commit| {
        let other = OwnKey::in_memory();
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let path = dir.path().join("trap");
        let trap = UnixListener::bind(&path).unwrap();
        assert_eq!(
            w.watch.poll(&path, &other).unwrap_err().kind(),
            ErrorKind::InvalidInput
        );
        trap.set_nonblocking(true).unwrap();
        assert_eq!(trap.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
        assert_eq!(w.watch.cursor(), commit);
    };
    let (missing, requests) = unix::exchange(
        |door| w.watch.poll(door, &w.key),
        |_| Some(result(json!({"challenges":[]})).to_string()),
    );
    assert_eq!(missing.unwrap_err().kind(), ErrorKind::InvalidData);
    assert_eq!(requests.len(), 1);
    let request: Value = serde_json::from_str(&requests[0]).unwrap();
    assert_eq!(request["method"], "challenge");
    for name in request["params"]["calls"].as_array().unwrap() {
        assert!(w.names.insert(name.as_str().unwrap().into()));
    }
    assert_eq!(w.names.len(), 32);
    reject_other(&mut w, 7);
    assert!(w.poll(None).is_err());
    assert_eq!(w.watch.cursor(), 7);
    let refused = json!({"jsonrpc":"2.0","id":1,"error":{"code":1,"message":"no"}});
    let reread = result(json!({"commit":8,"kept":false,"turns":[]}));
    for (reply, page) in [
        (refused.clone(), ArrivalPage::Refused { answer: refused }),
        (reread, ArrivalPage::Reread { commit: 8 }),
    ] {
        assert_eq!(w.poll(Some(&reply.to_string())).unwrap(), page);
        assert_eq!(w.watch.cursor(), 7);
    }
    let mut ids = vec![turn(1), turn(2), turn(3)];
    ids.sort();
    ids.reverse();
    for (commit, turns) in [(9, ids), (81, vec![]), (82, vec![turn(10)])] {
        let reply = result(json!({"commit":commit,"kept":true,"turns":turns}));
        assert_eq!(
            w.poll(Some(&reply.to_string())).unwrap(),
            ArrivalPage::Turns { commit, turns }
        );
        reject_other(&mut w, commit);
    }
}

#[test]
fn malformed_pages_leave_the_cursor_for_the_next_poll() {
    let mut watch = Watch::new(70);
    let t = turn(7);
    let bare = &t[2..];
    let good = json!({"commit":71,"kept":true,"turns":[t]});
    let mut bad = vec![
        json!([result(good.clone())]),
        result(json!(null)),
        result(json!([71, true, [t]])),
        result(json!({"commit":70,"kept":true,"turns":[t]})),
        result(json!({"commit":69,"kept":true,"turns":[]})),
        result(json!({"commit":69,"kept":false,"turns":[]})),
    ];
    for (field, values) in [
        ("jsonrpc", vec![json!("1.0"), json!(2.0)]),
        ("id", vec![json!(2), json!("1"), json!(null)]),
        ("result", vec![]),
        ("commit", vec![json!("71"), json!(-1), json!(71.5)]),
        ("kept", vec![json!("true"), json!(1), json!(false)]),
        (
            "turns",
            vec![
                json!(t),
                json!({"0":t}),
                json!([7]),
                json!([null]),
                json!([turn(8), t, turn(9), t]),
                json!([t.to_uppercase()]),
                json!([bare]),
                json!([format!("00{bare}")]),
                json!([format!("02{bare}")]),
                json!([format!("{t}00")]),
                json!([format!("0x{t}")]),
            ],
        ),
    ] {
        for value in std::iter::once(None).chain(values.into_iter().map(Some)) {
            let mut line = result(good.clone());
            let object = if good.get(field).is_some() {
                &mut line["result"]
            } else {
                &mut line
            };
            match value {
                Some(v) => object[field] = v,
                None => {
                    object.as_object_mut().unwrap().remove(field);
                }
            }
            bad.push(line);
        }
    }
    for error in [
        json!(null),
        json!("refused"),
        json!({"message":"no"}),
        json!({"code":1}),
        json!({"code":"1","message":"no"}),
        json!({"code":1,"message":"no"}),
    ] {
        let mut both = result(good.clone());
        both["error"] = error;
        bad.push(both.clone());
        if both["error"]["code"] != 1 || both["error"]["message"] != "no" {
            both.as_object_mut().unwrap().remove("result");
            bad.push(both);
        }
    }
    for line in std::iter::once("no json".into()).chain(bad.into_iter().map(|v| v.to_string())) {
        let err = watch.poll(Some(&line)).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidData, "{line}");
        assert_eq!(watch.watch.cursor(), 70, "{line}");
    }
    let page = watch.poll(Some(&result(good).to_string())).unwrap();
    assert_eq!(
        page,
        ArrivalPage::Turns {
            commit: 71,
            turns: vec![t]
        }
    );
    assert_eq!(watch.watch.cursor(), 71);
}
