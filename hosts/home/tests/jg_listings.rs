//! Each call imports the isolated stage afresh. The test port stores each immutable
//! document in a new folder area and can hold publication after the first fill.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use host_home as _;
use pack_code_workspace::forms::{
    FolderFile, FolderFileRead, FolderFileRef, FolderFill, FolderFilled,
};
use pack_code_workspace::verbs::{FOLDER_FILL, FOLDER_READ};
use proofs_host::{Build, Vault};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

const LISTINGS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tools/house/jobs_grants/listings.py"
);
const STAGE: &str = r#"
import json, runpy, sys

def ask(**request):
    print(json.dumps(request), flush=True)
    return json.loads(input())

class Port:
    def context(self):
        return ctx

    def read(self, kind, ref):
        return ask(read=kind, ref=ref)

    def commit(self, kind, ref, expected_rev, data):
        return ask(commit=kind, ref=ref, expected_rev=expected_rev, data=data)

    def handoff(self, *args):
        sys.exit('unexpected handoff')

ctx, op, args = json.loads(input())
run = runpy.run_path(sys.argv[1])['run']
print(json.dumps({'reply': run(op, args, Port())}))
"#;

fn place() -> Place {
    Place::whole_world(Id::of(Purpose::new("listings.test"), &[b"market"]))
}

fn file(kind: &str, pin: &Value) -> FolderFileRef {
    FolderFileRef {
        area: serde_json::from_str(pin["ref"].as_str().unwrap()).unwrap(),
        path: format!("{kind}.json"),
    }
}

struct Port {
    vault: Vault,
    reads: Vec<String>,
    writes: Vec<String>,
    hold_snapshot: bool,
}

impl Port {
    fn new() -> Self {
        let build = Build::default()
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(pack_code_history::declaration(), pack_code_history::body())
            .with_pack(
                pack_code_workspace::declaration(),
                pack_code_workspace::body(),
            );
        let mut vault = Vault::open(build);
        vault.install(&pack_tasks::declaration());
        vault.install(&pack_code_history::declaration());
        vault.install(&pack_code_workspace::declaration());
        Self {
            vault,
            reads: vec![],
            writes: vec![],
            hold_snapshot: false,
        }
    }

    fn fill(&mut self, kind: &str, data: &Value) -> Value {
        let file = FolderFile {
            path: format!("{kind}.json"),
            text: data.to_string(),
        };
        let filled: FolderFilled =
            self.vault
                .owner(FOLDER_FILL, &FolderFill { files: vec![file] }, place());
        json!({"ref": serde_json::to_string(&filled.area).unwrap(), "rev": "1"})
    }

    fn read(&mut self, kind: &str, pin: &Value) -> Value {
        let doc: FolderFileRead = self.vault.owner(FOLDER_READ, &file(kind, pin), place());
        assert!(!doc.changed_since_fill);
        serde_json::from_str(&doc.file.text).unwrap()
    }

    fn answer(&mut self, request: &Value) -> Value {
        if let Some(kind) = request["read"].as_str() {
            self.reads.push(kind.into());
            let data = self.read(kind, request);
            return json!({"status":"done", "ref":request["ref"], "rev":"1", "data":data});
        }
        let kind = request["commit"].as_str().unwrap();
        assert!(matches!(kind, "pages" | "snapshot"));
        assert!(request["ref"].is_null() && request["expected_rev"].is_null());
        self.writes.push(kind.into());
        private_fields_absent(&request["data"]);
        if self.hold_snapshot && kind == "snapshot" {
            return json!({"status":"held", "reason":"PRIVATE"});
        }
        let mut pin = self.fill(kind, &request["data"]);
        pin["status"] = json!("done");
        pin
    }

    fn call(&mut self, ctx: Value, op: &str, pins: &Value, body: Value) -> Value {
        self.reads.clear();
        self.writes.clear();
        let mut stage = Command::new("python3")
            .args(["-I", "-B", "-c", STAGE, LISTINGS])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = stage.stdin.take().unwrap();
        let args = json!({"day":"2026-01-01", "mode":"interactive", "cutoff_ms":NOW,
            "inputs":pins, "body":body});
        writeln!(input, "{}", json!([ctx, op, args])).unwrap();
        let mut lines = BufReader::new(stage.stdout.take().unwrap()).lines();
        let reply = loop {
            let line = lines.next().unwrap().unwrap();
            let mut msg: Value = serde_json::from_str(&line).unwrap();
            if msg.get("reply").is_some() {
                break msg["reply"].take();
            }
            writeln!(input, "{}", self.answer(&msg)).unwrap();
        };
        assert!(stage.wait().unwrap().success());
        private_fields_absent(&reply);
        assert_eq!(reply.as_object().unwrap().len(), 4);
        let reason = reply["reason"].as_str().unwrap();
        assert!(!reason.contains("Title"));
        if op == "open" {
            assert!(self.writes.is_empty());
        }
        if reply["status"] != "done" {
            assert_eq!(reply["outputs"], json!({}));
            assert_eq!(reply.get("data"), Some(&Value::Null));
        }
        reply
    }

    fn build(&mut self, pins: &Value) -> Value {
        let result = self.call(builder(), "build", pins, json!({}));
        assert_eq!(result["status"], "done", "{result}");
        assert_eq!(result.get("data"), Some(&Value::Null));
        assert_eq!(self.writes, ["pages", "snapshot"]);
        result["outputs"].clone()
    }

    fn open(&mut self, pins: &Value, kind: &str, body: Value) -> Value {
        let ctx = match kind {
            "pages" => context("mika", "jobs.read"),
            "snapshot" => context("sora", "snapshot.read"),
            _ => panic!("unknown view"),
        };
        let result = self.call(ctx, "open", &json!({(kind):pins[kind]}), body);
        assert_eq!(result["status"], "done", "{result}");
        assert_eq!(self.reads, [kind]);
        result["data"].clone()
    }
}

fn private_fields_absent(value: &Value) {
    let text = value.to_string();
    for key in [
        "PRIVATE",
        "raw",
        "score",
        "matched_terms",
        "private_reason",
        "private_note",
        "work_files",
        "profile",
        "votes",
        "pay_type",
    ] {
        assert!(!text.contains(key), "disclosed {key}: {text}");
    }
}

const HOUR: u64 = 3_600_000;
const NOW: u64 = 100 * HOUR;

fn context(who: &str, right: &str) -> Value {
    json!({"vault":"v", "place":"p", "room":"r", "lead":"ren", "principal":who,
        "route":{"kind":"addressed", "from":who, "to":"ren"},
        "paused":false, "rights":{(right):true}, "now_ms":NOW,
        "limits":{"page_size":20, "page_finds":1, "recent_hours":48},
        "policy_revision":"1", "stop_revision":"1", "event_id":"e"})
}

fn builder() -> Value {
    let mut ctx = context("ren", "listings.build");
    ctx["route"]["kind"] = json!("bus");
    ctx
}

fn listing(key: &str, rank: u32, fixed: bool, days: Option<u8>, company: &str) -> Value {
    json!({"key":key, "row_id":format!("row-{key}"), "cluster":key, "company_id":company,
        "first_ms":1, "changed_ms":2, "checked":"verified", "open":true, "new":true, "rank":rank,
        "href":format!("https://example.invalid/{key}?a=1&b=2"),
        "missing":["budget"], "not_found":["term"],
        "fields":{"title":format!("Title <{key}>"), "contract":"short", "company":company,
            "pay_type":"PRIVATE", "hours":8, "days":days, "result_paid":fixed, "other":"PRIVATE"},
        "readings":[], "raw":"PRIVATE", "raw_score":11, "private_note":"PRIVATE",
        "matched_terms":["PRIVATE"],
        "profile":"PRIVATE", "votes":[], "work_files":["PRIVATE"]})
}

fn find(id: &str, age: u64) -> Value {
    json!({"id":id, "actor":"ren", "at_ms":NOW-age*HOUR, "source":"hint",
        "status":"open", "score":7,
        "fields":{"title":format!("Find <{id}>"), "raw":"PRIVATE", "other":"PRIVATE"}})
}

fn sources(port: &mut Port) -> Value {
    let mut a = listing("a", 3, true, Some(0), "z");
    a["company_hidden"] = json!(true);
    a["fields"]["company"] = json!("PRIVATE");
    a["hidden_reason"] = json!("Independent & solo");
    a["readings"] = json!([
        {"key":"a", "kind":"verdict", "id":"v1", "at_ms":1, "actor":"mika",
         "value":"yes", "evidence_ref":"paper", "score":10},
        {"key":"a", "kind":"verdict", "id":"v2", "at_ms":2, "actor":"sora",
         "value":"no", "evidence_ref":"note", "private_reason":"PRIVATE"},
        {"key":"a", "kind":"hours", "id":"h", "at_ms":3, "actor":"ren", "evidence_ref":"report<1>",
         "value":{"value":8,"unit":"h", "score":999,
                  "private_reason":"PRIVATE", "other":{"raw":"PRIVATE"}}},
        {"key":"a", "kind":"estimate", "id":"i", "at_ms":4, "actor":"ren", "evidence_ref":"draft",
         "value":{"value":{"score":12}, "unit":["PRIVATE"]}}
    ]);
    let mut b = listing("b", 3, true, Some(0), "x");
    b["new"] = json!(false);
    let c = listing("c", 1, false, None, "x");
    let d = listing("d", 2, true, Some(2), "y");
    let mut e = listing("e", 1, true, Some(0), "q");
    e["href"] = json!("javascript:PRIVATE");
    let mut closed = find("closed", 1);
    closed["status"] = json!("closed");
    let matches = port.fill("matches", &json!({"rows":[b, e, c, a, d]}));
    let finds = port.fill(
        "finds",
        &json!({"rows":[find("old",49), find("edge",48), closed, find("fresh",1)]}),
    );
    json!({"matches":matches, "finds":finds})
}

fn keys(rows: &Value) -> Vec<&str> {
    rows.as_array()
        .unwrap()
        .iter()
        .map(|r| r["key"].as_str().unwrap())
        .collect()
}

#[test]
fn revision_conflicts_are_read_only() {
    let mut port = Port::new();
    let pins = sources(&mut port);
    let pair = port.build(&pins);
    for name in ["matches", "finds"] {
        let mut stale = pins.clone();
        stale[name]["rev"] = json!("0");
        let result = port.call(builder(), "build", &stale, json!({}));
        assert_eq!(result["status"], "conflict");
        assert!(port.writes.is_empty());
    }
    for (name, right) in [("pages", "jobs.read"), ("snapshot", "snapshot.read")] {
        let mut stale = json!({(name):pair[name]});
        stale[name]["rev"] = json!("0");
        let result = port.call(context("ren", right), "open", &stale, json!({}));
        assert_eq!(result["status"], "conflict");
    }
}

#[test]
fn held_second_fill_preserves_both_handles_on_cold_reopen_and_removed_ids_never_redirect() {
    let mut port = Port::new();
    let mut pins = sources(&mut port);
    let old = port.build(&pins);
    let jobs = port.open(&old, "pages", json!({"anchor":"#row-a"}));
    let snapshot = port.open(&old, "snapshot", json!({}));
    pins["matches"] = port.fill(
        "matches",
        &json!({"rows":[listing("next",1,true,None,"x")]}),
    );
    pins["finds"] = port.fill("finds", &json!({"rows":[]}));
    pins["pages"] = old["pages"].clone();
    pins["snapshot"] = old["snapshot"].clone();
    port.hold_snapshot = true;
    let held = port.call(builder(), "build", &pins, json!({}));
    assert_eq!(held["status"], "held");
    assert_eq!(port.writes, ["pages", "snapshot"]);
    port.vault.reopen();
    assert_eq!(
        port.open(&old, "pages", json!({"path":"/jobs/#row-a"})),
        jobs
    );
    assert_eq!(
        port.open(&old, "snapshot", json!({"kind":"snapshot"})),
        snapshot
    );
    port.hold_snapshot = false;
    let new = port.build(&pins);
    let current = port.open(&new, "snapshot", json!({"view":"snapshot"}));
    assert_ne!(current["generation"], snapshot["generation"]);
    assert_eq!(keys(&current["rows"]), ["next"]);
    for anchor in ["row-a", "#filed-edge", "row-never"] {
        let result = port.call(
            context("mika", "jobs.read"),
            "open",
            &new,
            json!({"path":"/jobs/", "anchor":anchor}),
        );
        assert_eq!(result["status"], "refused");
        assert!(result["reason"].as_str().unwrap().contains("missing"));
    }
}
