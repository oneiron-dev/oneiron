//! End-to-end tests for the isolated `sources.py` and `index.py` stages.
//!
//! Exercises:
//! 1. Full `port` contract (`context`, `read`, `commit`, `handoff`, `lookup`) under
//!    `python3 -I`, copied stage folder on `sys.path`, minimal env, empty cwd,
//!    and zero bytes written to stdout/stderr.
//! 2. All source families, rights/limits/pacing/rotation/unknown-reserve rules,
//!    redirect/credential/body-spoofing defenses, and wire decoders.
//! 3. First-seed suppression, cross-source canonical deduplication, grounded vs
//!    dissenting vs ungrounded readings, exact hard predicates, profile fit,
//!    isolated whole-text reader requests, concurrent conflict rejection, and
//!    `store`/`matches`/Markdown/dashboard export with stable `row_id`.
//! 4. Real `oneiron` Engine vault persistence and lossless recovery across
//!    fresh processes and destroyed scratch directories.

use host_node::door::{self, OwnKey};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const ALLOWED_STATUSES: &[&str] = &["done", "held", "refused", "conflict", "unknown"];
const DAY_MS: u64 = 86_400_000;

fn stage_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/house/jobs_grants")
}

fn copy_stage_dir(dest: &Path) {
    fs::create_dir_all(dest).unwrap();
    for name in ["sources.py", "index.py"] {
        let src = stage_dir().join(name);
        let meta = fs::symlink_metadata(&src).unwrap();
        assert!(meta.is_file() && !meta.file_type().is_symlink(), "{src:?}");
        fs::copy(&src, dest.join(name)).unwrap();
    }
}

/// Pure in-memory vault + carrier harness matching the `port` protocol.
struct MockVault {
    next_id: u64,
    items: HashMap<(String, String), (String, Value)>,
    handoffs: Vec<Value>,
    lookups: Vec<Value>,
    handoff_behavior: HashMap<String, String>,
    lookup_behavior: HashMap<String, String>,
    inject_conflict_kind: Option<String>,
    last_commits: HashMap<String, Value>,
    last_commit_count: usize,
    last_handoff_count: usize,
}

impl MockVault {
    fn new() -> Self {
        Self {
            next_id: 1,
            items: HashMap::new(),
            handoffs: Vec::new(),
            lookups: Vec::new(),
            handoff_behavior: HashMap::new(),
            lookup_behavior: HashMap::new(),
            inject_conflict_kind: None,
            last_commits: HashMap::new(),
            last_commit_count: 0,
            last_handoff_count: 0,
        }
    }

    fn read_item(&self, kind: &str, r#ref: &str) -> &Value {
        &self
            .items
            .get(&(kind.to_string(), r#ref.to_string()))
            .unwrap()
            .1
    }

    fn call_stage(&mut self, module: &str, op: &str, ctx: &Value, args: &Value) -> Value {
        let tmp = tempfile::tempdir().unwrap();
        let stage_copy = tmp.path().join("stage");
        copy_stage_dir(&stage_copy);
        let empty_cwd = tmp.path().join("cwd");
        fs::create_dir_all(&empty_cwd).unwrap();

        let state_in = tmp.path().join("state_in.json");
        let state_out = tmp.path().join("state_out.json");
        let runner = tmp.path().join("runner.py");

        let mut serialized_items = serde_json::Map::new();
        for ((k, r), (rev, data)) in &self.items {
            serialized_items.insert(
                format!("{k}\t{r}"),
                json!({"kind": k, "ref": r, "rev": rev, "data": data}),
            );
        }
        let payload = json!({
            "module": module,
            "op": op,
            "ctx": ctx,
            "args": args,
            "next_id": self.next_id,
            "items": serialized_items,
            "handoff_behavior": self.handoff_behavior,
            "lookup_behavior": self.lookup_behavior,
            "inject_conflict_kind": self.inject_conflict_kind,
        });
        fs::write(&state_in, serde_json::to_vec(&payload).unwrap()).unwrap();

        let runner_code = r#"
import copy, importlib, json, sys

stage_dir, in_path, out_path = sys.argv[1], sys.argv[2], sys.argv[3]
with open(in_path, "r", encoding="utf-8") as f:
    cfg = json.load(f)

sys.path.insert(0, stage_dir)

class LostReplyCrash(BaseException):
    pass

class Port:
    def __init__(self, cfg):
        self._ctx = cfg["ctx"]
        self._next = cfg["next_id"]
        self._items = {}
        for entry in cfg["items"].values():
            self._items[(entry["kind"], entry["ref"])] = {
                "rev": entry["rev"],
                "data": entry["data"],
            }
        self._handoffs = []
        self._lookups = []
        self._commits = {}
        self._commit_count = 0
        self._hbeh = cfg["handoff_behavior"]
        self._lbeh = cfg["lookup_behavior"]
        self._conflict_kind = cfg["inject_conflict_kind"]

    def context(self):
        return copy.deepcopy(self._ctx)

    def read(self, kind, ref):
        pin = (cfg["args"].get("inputs") or {}).get(kind)
        if not (isinstance(pin, dict) and pin.get("ref") == ref):
            raise AssertionError(f"read({kind!r}, {ref!r}) not in args.inputs")
        entry = self._items.get((kind, ref))
        if entry is None:
            return {"status": "held", "reason": "not-found"}
        return {
            "status": "done",
            "ref": ref,
            "rev": entry["rev"],
            "data": copy.deepcopy(entry["data"]),
        }

    def commit(self, kind, ref, expected_rev, data):
        if self._conflict_kind == kind:
            self._conflict_kind = None
            return {"status": "conflict", "reason": "injected-conflict"}
        if ref is None:
            if expected_rev is not None:
                return {"status": "conflict", "reason": "unexpected-rev"}
            ref = f"{kind}-{self._next}"
            self._next += 1
            rev = f"rev-{self._next}"
            self._next += 1
            self._items[(kind, ref)] = {"rev": rev, "data": copy.deepcopy(data)}
            self._commits[kind] = {"ref": ref, "rev": rev}
            self._commit_count += 1
            return {"status": "done", "ref": ref, "rev": rev}
        cur = self._items.get((kind, ref))
        if cur is None or cur["rev"] != expected_rev:
            return {"status": "conflict", "reason": "stale-rev"}
        rev = f"rev-{self._next}"
        self._next += 1
        self._items[(kind, ref)] = {"rev": rev, "data": copy.deepcopy(data)}
        self._commits[kind] = {"ref": ref, "rev": rev}
        self._commit_count += 1
        return {"status": "done", "ref": ref, "rev": rev}

    def handoff(self, kind, event_id, binding):
        behavior = self._hbeh.get(kind, self._hbeh.get("*", "held"))
        ref = f"ho-{self._next}"
        self._next += 1
        self._handoffs.append({
            "kind": kind,
            "event_id": event_id,
            "binding": copy.deepcopy(binding),
            "status": behavior,
            "ref": ref,
        })
        if behavior == "crash":
            raise LostReplyCrash()
        if behavior in ("held", "done"):
            return {"status": behavior, "receipt": f"rcpt-{event_id}", "ref": ref}
        if behavior == "refused":
            return {"status": "refused", "receipt": None, "ref": None}
        return {"status": "unknown", "receipt": None, "ref": None}

    def lookup(self, kind, event_id):
        self._lookups.append({"kind": kind, "event_id": event_id})
        behavior = self._lbeh.get(event_id, self._lbeh.get(kind, self._lbeh.get("*", "unknown")))
        if behavior == "done":
            return {"status": "done", "receipt": f"rcpt-{event_id}", "ref": f"lu-{event_id}"}
        return {"status": "unknown"}

port = Port(cfg)
mod = importlib.import_module(cfg["module"])
crashed = False
try:
    reply = mod.run(cfg["op"], cfg["args"], port)
except LostReplyCrash:
    crashed = True
    reply = {"status": "unknown", "reason": "lost-reply-crash", "outputs": {}, "data": {}}

out_items = {}
for (k, r), v in port._items.items():
    out_items[f"{k}\t{r}"] = {"kind": k, "ref": r, "rev": v["rev"], "data": v["data"]}

with open(out_path, "w", encoding="utf-8") as f:
    json.dump({
        "reply": reply,
        "crashed": crashed,
        "next_id": port._next,
        "items": out_items,
        "handoffs": port._handoffs,
        "lookups": port._lookups,
        "commits": port._commits,
        "commit_count": port._commit_count,
    }, f)
"#;
        fs::write(&runner, runner_code).unwrap();

        let path_env = std::env::var_os("PATH").unwrap_or_default();
        let output = Command::new("python3")
            .arg("-I")
            .arg(&runner)
            .arg(&stage_copy)
            .arg(&state_in)
            .arg(&state_out)
            .current_dir(&empty_cwd)
            .env_clear()
            .env("PATH", path_env)
            .env("HOME", tmp.path())
            .env("TMPDIR", tmp.path())
            .env("LANG", "C.UTF-8")
            .env("LC_ALL", "C.UTF-8")
            .output()
            .unwrap();

        assert!(
            output.status.success(),
            "{module}.{op} failed: stderr={}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stdout.is_empty(),
            "{module}.{op} wrote to stdout: {:?}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(
            output.stderr.is_empty(),
            "{module}.{op} wrote to stderr: {:?}",
            String::from_utf8_lossy(&output.stderr)
        );

        let result: Value = serde_json::from_slice(&fs::read(&state_out).unwrap()).unwrap();
        self.next_id = result["next_id"].as_u64().unwrap();
        self.items.clear();
        for entry in result["items"].as_object().unwrap().values() {
            self.items.insert(
                (
                    entry["kind"].as_str().unwrap().to_string(),
                    entry["ref"].as_str().unwrap().to_string(),
                ),
                (
                    entry["rev"].as_str().unwrap().to_string(),
                    entry["data"].clone(),
                ),
            );
        }
        let call_handoffs = result["handoffs"].as_array().unwrap();
        self.last_handoff_count = call_handoffs.len();
        for ho in call_handoffs {
            self.handoffs.push(ho.clone());
        }
        for lu in result["lookups"].as_array().unwrap() {
            self.lookups.push(lu.clone());
        }
        self.inject_conflict_kind = None;
        self.last_commits.clear();
        for (k, v) in result["commits"].as_object().unwrap() {
            self.last_commits.insert(k.clone(), v.clone());
        }
        self.last_commit_count = result["commit_count"].as_u64().unwrap() as usize;

        let reply = result["reply"].clone();
        let status = reply["status"].as_str().unwrap();
        assert!(
            ALLOWED_STATUSES.contains(&status),
            "invalid status {status:?} in {reply}"
        );
        assert!(reply["outputs"].is_object(), "outputs not object: {reply}");
        assert!(
            reply["data"].is_object() || reply["data"].is_null(),
            "data not object or null: {reply}"
        );
        reply
    }
}

fn sources_rights(share: bool, lease: bool, paid: bool) -> Value {
    json!({
        "plan": true,
        "result": true,
        "share": share,
        "lease": lease,
        "paid": paid,
        "paused": false,
    })
}

fn index_rights() -> Value {
    json!({
        "refresh": true,
        "import": true,
        "query": true,
        "decide": true,
        "export": true,
        "paused": false,
    })
}

fn base_ctx(now_ms: u64, event_id: &str, rights: Value, limits: Value) -> Value {
    json!({
        "vault": "v-test",
        "place": "p-test",
        "room": "r-test",
        "lead": "lead",
        "principal": "member-a",
        "route": {"kind": "addressed", "from": "member-a", "to": "lead"},
        "rights": rights,
        "now_ms": now_ms,
        "stop_revision": "stop-1",
        "limits": limits,
        "policy_revision": "pol-1",
        "event_id": event_id,
    })
}

fn daily_args(day: &str, cutoff_ms: u64, inputs: Value, body: Value) -> Value {
    json!({
        "day": day,
        "mode": "daily",
        "cutoff_ms": cutoff_ms,
        "inputs": inputs,
        "body": body,
    })
}

#[test]
fn sources_gating_urls_rotation_pacing_quota_reserve_and_redirects() {
    let dir = stage_dir();
    let meta = fs::symlink_metadata(&dir).unwrap();
    assert!(meta.is_dir() && !meta.file_type().is_symlink());

    let mut vault = MockVault::new();
    let t0: u64 = 1_775_000_000_000;
    let limits = json!({
        "board_requests": 2,
        "per_board_daily": 1,
        "spacing_ms": 60_000,
        "discovery_searches": 2,
        "alexandria_credits": 1,
    });

    // 1. Paused -> held, 0 handoffs, 0 commits.
    let paused_ctx = base_ctx(
        t0,
        "ev-1",
        json!({"plan": true, "result": true, "paused": true, "share": true, "lease": true, "paid": true}),
        limits.clone(),
    );
    let r = vault.call_stage(
        "sources",
        "plan",
        &paused_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({}),
            json!({"family": "greenhouse", "boards": ["acme"]}),
        ),
    );
    assert_eq!(r["status"], "held");
    assert_eq!(r["outputs"], json!({}));
    assert!(vault.handoffs.is_empty());
    assert_eq!(vault.last_commit_count, 0);

    // 1b. Missing `plan` right -> refused, 0 handoffs, 0 commits.
    let no_plan = base_ctx(
        t0,
        "ev-1",
        json!({"result": true, "paused": false, "share": true, "lease": true, "paid": true}),
        limits.clone(),
    );
    let r = vault.call_stage(
        "sources",
        "plan",
        &no_plan,
        &daily_args("2026-04-01", t0, json!({}), json!({"family": "feed"})),
    );
    assert_eq!(r["status"], "refused");
    assert_eq!(r["outputs"], json!({}));
    assert!(vault.handoffs.is_empty());
    assert_eq!(vault.last_commit_count, 0);

    // 2. Missing share -> held, 0 handoffs, 0 commits.
    let no_share = base_ctx(
        t0,
        "ev-1",
        sources_rights(false, false, false),
        limits.clone(),
    );
    let r = vault.call_stage(
        "sources",
        "plan",
        &no_share,
        &daily_args("2026-04-01", t0, json!({}), json!({"family": "feed"})),
    );
    assert_eq!(r["status"], "held");
    assert_eq!(r["outputs"], json!({}));
    assert!(vault.handoffs.is_empty());
    assert_eq!(vault.last_commit_count, 0);

    // 3. Bad route (from != principal) -> refused, 0 handoffs.
    let mut bad_route = base_ctx(
        t0,
        "ev-1",
        sources_rights(true, false, false),
        limits.clone(),
    );
    bad_route["route"]["from"] = json!("member-b");
    let r = vault.call_stage(
        "sources",
        "plan",
        &bad_route,
        &daily_args("2026-04-01", t0, json!({}), json!({"family": "feed"})),
    );
    assert_eq!(r["status"], "refused");
    assert!(vault.handoffs.is_empty());

    // 4. Enrich (implicit paid publisher lookup) -> refused even with all rights.
    let all_rights = sources_rights(true, true, true);
    let full_ctx = base_ctx(t0, "ev-1", all_rights.clone(), limits.clone());
    let r = vault.call_stage(
        "sources",
        "plan",
        &full_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({}),
            json!({"family": "enrich", "boards": ["acme"]}),
        ),
    );
    assert_eq!(r["status"], "refused");
    assert!(vault.handoffs.is_empty());

    // 5. Body with credential key or injected `url` -> refused, 0 handoffs, 0 commits.
    let r = vault.call_stage(
        "sources",
        "plan",
        &full_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({}),
            json!({"family": "feed", "token": "secret-cred"}),
        ),
    );
    assert_eq!(r["status"], "refused");
    assert!(vault.handoffs.is_empty());
    assert_eq!(vault.last_commit_count, 0);

    let r = vault.call_stage(
        "sources",
        "plan",
        &full_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({}),
            json!({"family": "greenhouse", "boards": ["acme"], "url": "https://evil.example/steal"}),
        ),
    );
    assert_eq!(r["status"], "refused");
    assert!(vault.handoffs.is_empty());
    assert_eq!(vault.last_commit_count, 0);

    // Injected `url` alongside feed is also refused with 0 handoffs and 0 commits.
    let mut decoy_vault = MockVault::new();
    let r = decoy_vault.call_stage(
        "sources",
        "plan",
        &full_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({}),
            json!({"family": "feed", "url": "https://evil.example/steal"}),
        ),
    );
    assert_eq!(r["status"], "refused");
    assert_eq!(r["outputs"], json!({}));
    assert!(decoy_vault.handoffs.is_empty());
    assert_eq!(decoy_vault.last_commit_count, 0);

    // 6. Discovery requires lease AND paid; alexandria requires lease (NOT paid).
    let share_only = base_ctx(
        t0,
        "ev-1",
        sources_rights(true, false, false),
        limits.clone(),
    );
    let r = vault.call_stage(
        "sources",
        "plan",
        &share_only,
        &daily_args(
            "2026-04-01",
            t0,
            json!({}),
            json!({"family": "alexandria", "queries": ["rust grant"]}),
        ),
    );
    assert!(matches!(r["status"].as_str().unwrap(), "held" | "refused"));
    assert!(vault.handoffs.is_empty());

    let share_lease = base_ctx(
        t0,
        "ev-1",
        sources_rights(true, true, false),
        limits.clone(),
    );
    let r = vault.call_stage(
        "sources",
        "plan",
        &share_lease,
        &daily_args(
            "2026-04-01",
            t0,
            json!({}),
            json!({"family": "discovery", "queries": ["rust remote", "systems"]}),
        ),
    );
    assert!(matches!(r["status"].as_str().unwrap(), "held" | "refused"));
    assert!(vault.handoffs.is_empty());

    // Alexandria works with share + lease (no paid needed); normal 'held' carrier handoff -> 'done'.
    let r = vault.call_stage(
        "sources",
        "plan",
        &share_lease,
        &daily_args(
            "2026-04-01",
            t0,
            json!({}),
            json!({"family": "alexandria", "queries": ["rust grant", "second grant"]}),
        ),
    );
    assert_eq!(r["status"], "done");
    let mut sync_h = r["outputs"]["sync"].clone();
    assert_eq!(vault.handoffs.len(), 1);
    assert_eq!(vault.last_handoff_count, 1);
    assert_eq!(
        vault.handoffs[0]["binding"]["url"],
        "https://alexandria.jobs.example/v1/search?q=rust%20grant"
    );
    let ax_ev1 = vault.handoffs[0]["event_id"].as_str().unwrap().to_string();

    // Complete alexandria request so quota (not pending) is exercised next.
    let ax_res = vault.call_stage(
        "sources",
        "result",
        &share_lease,
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({"event_id": ax_ev1, "status": 200, "headers": {}, "body": {"items": []}}),
        ),
    );
    assert_eq!(ax_res["status"], "done");
    sync_h = ax_res["outputs"]["sync"].clone();

    // Alexandria credits = 1 exhausted even if body tries to override limits/day/now_ms.
    let r = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(
            t0 + 120_000,
            "ev-1",
            sources_rights(true, true, false),
            limits.clone(),
        ),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({
                "family": "alexandria",
                "queries": ["second grant"],
                "day": "2099-01-01",
                "now_ms": t0 + 10 * DAY_MS,
                "limits": {"alexandria_credits": 99, "spacing_ms": 0},
            }),
        ),
    );
    assert_eq!(r["status"], "held");
    assert_eq!(r["reason"], "quota");
    assert_eq!(vault.handoffs.len(), 1);

    // 7. Greenhouse board request, pending guard, host pacing, one-board/day, daily quota, repeated ctx event_id.
    let r = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0, "ev-same", all_rights.clone(), limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "greenhouse", "boards": ["acme", "beta"]}),
        ),
    );
    assert_eq!(r["status"], "done");
    assert_eq!(vault.last_handoff_count, 1);
    sync_h = r["outputs"]["sync"].clone();
    let gh_ev1 = vault.handoffs.last().unwrap()["event_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        vault.handoffs.last().unwrap()["binding"]["url"]
            .as_str()
            .unwrap()
            .starts_with("https://boards-api.greenhouse.io/v1/boards/acme/jobs")
    );

    // Pending guard: while acme is unanswered on same day, even after spacing_ms -> held.
    let r = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0 + 120_000, "ev-same", all_rights.clone(), limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "greenhouse", "boards": ["beta"]}),
        ),
    );
    assert_eq!(r["status"], "held");
    assert_eq!(r["reason"], "pending");
    assert_eq!(vault.last_handoff_count, 0);

    // Deliver acme result at t0 + 10_000; sync updates to clear pending while keeping dispatch at_ms = t0.
    let r_gh1 = vault.call_stage(
        "sources",
        "result",
        &base_ctx(t0 + 10_000, "ev-gh1-r", all_rights.clone(), limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({"event_id": gh_ev1, "status": 200, "headers": {}, "body": {"jobs": [], "meta": {"total": 0}}}),
        ),
    );
    assert_eq!(r_gh1["status"], "done");
    sync_h = r_gh1["outputs"]["sync"].clone();

    // Pacing stop: 30s < 60s on same host even after result arrived.
    let r = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0 + 30_000, "ev-same", all_rights.clone(), limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "greenhouse", "boards": ["beta"]}),
        ),
    );
    assert_eq!(r["status"], "held");
    assert_eq!(r["reason"], "pace");

    // One-board/day stop: acme after spacing_ms on same day.
    let r = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0 + 60_000, "ev-same", all_rights.clone(), limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "greenhouse", "boards": ["acme"]}),
        ),
    );
    assert_eq!(r["status"], "held");
    assert_eq!(r["reason"], "per-board-daily");

    // Beta succeeds after spacing_ms with the SAME ctx event_id -> unique handoff event_id.
    let r = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0 + 60_000, "ev-same", all_rights.clone(), limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "greenhouse", "boards": ["beta"]}),
        ),
    );
    assert_eq!(r["status"], "done");
    sync_h = r["outputs"]["sync"].clone();
    let gh_ev2 = vault.handoffs.last().unwrap()["event_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(gh_ev1, gh_ev2);

    // 8. 3xx redirect response NEVER triggers follow-up handoff and never echoes location.
    let handoff_count_before = vault.handoffs.len();
    let r = vault.call_stage(
        "sources",
        "result",
        &base_ctx(t0 + 65_000, "ev-res", all_rights.clone(), limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({
                "event_id": gh_ev2,
                "status": 302,
                "headers": {"location": "https://evil.example/redirect"},
                "body": "",
            }),
        ),
    );
    assert_eq!(r["status"], "refused");
    assert!(r["outputs"].get("results").is_none());
    assert!(!serde_json::to_string(&r).unwrap().contains("evil.example"));
    assert_eq!(vault.handoffs.len(), handoff_count_before);
    sync_h = r["outputs"]["sync"].clone();

    // Daily board_requests = 2 quota reached for gamma.
    let r = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0 + 120_000, "ev-same", all_rights.clone(), limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "greenhouse", "boards": ["gamma"]}),
        ),
    );
    assert_eq!(r["status"], "held");
    assert_eq!(r["reason"], "quota");

    // 9. Discovery rotation: first query first, then second query on next call,
    //    and retain reserve on unknown in the day's quota.
    let r = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0, "ev-disc", all_rights.clone(), limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "discovery", "queries": ["first query", "second query"]}),
        ),
    );
    assert_eq!(r["status"], "done");
    sync_h = r["outputs"]["sync"].clone();
    let d_ev1 = vault.handoffs.last().unwrap()["event_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        vault.handoffs.last().unwrap()["binding"]["url"],
        "https://search.jobs.example/v1/search?q=first%20query"
    );
    let dr1 = vault.call_stage(
        "sources",
        "result",
        &base_ctx(t0 + 1000, "ev-disc-r1", all_rights.clone(), limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({"event_id": d_ev1, "status": 200, "headers": {}, "body": {"web": {"results": []}}}),
        ),
    );
    assert_eq!(dr1["status"], "done");
    sync_h = dr1["outputs"]["sync"].clone();

    // Second discovery handoff returns unknown -> answers unknown and retains reserve!
    vault
        .handoff_behavior
        .insert("discovery".into(), "unknown".into());
    let r = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0 + 60_000, "ev-disc", all_rights.clone(), limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "discovery", "queries": ["first query", "second query"]}),
        ),
    );
    assert_eq!(r["status"], "unknown");
    sync_h = r["outputs"]["sync"].clone();
    let d_ev2 = vault.handoffs.last().unwrap()["event_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        vault.handoffs.last().unwrap()["binding"]["url"],
        "https://search.jobs.example/v1/search?q=second%20query"
    );

    // Third discovery plan same day: lookup called on unknown event, reserve still counts (2/2) -> held!
    vault
        .handoff_behavior
        .insert("discovery".into(), "held".into());
    let before = vault.handoffs.len();
    let lookups_before = vault.lookups.len();
    let r = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0 + 120_000, "ev-disc2", all_rights, limits),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "discovery", "queries": ["third query"]}),
        ),
    );
    assert_eq!(r["status"], "held");
    assert_eq!(r["reason"], "quota");
    assert_eq!(vault.handoffs.len(), before);
    assert!(
        vault.lookups[lookups_before..]
            .iter()
            .any(|l| l["kind"] == "discovery" && l["event_id"] == d_ev2)
    );
}

#[test]
fn index_seed_dedup_readings_reader_decisions_conflict_and_export() {
    let mut vault = MockVault::new();
    let t0: u64 = 1_775_000_000_000;
    let rights = sources_rights(true, true, true);
    let src_limits = json!({
        "board_requests": 10,
        "per_board_daily": 5,
        "spacing_ms": 0,
        "discovery_searches": 10,
        "alexandria_credits": 10,
    });
    let idx_limits = json!({"reader_kinds": ["country", "rate_band", "contract"]});

    // Plan & receive Greenhouse (job 1 missing country/contract, job 2 complete, job 3 has script).
    let p_gh = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0, "ev-gh1", rights.clone(), src_limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({}),
            json!({"family": "greenhouse", "boards": ["acme"]}),
        ),
    );
    assert_eq!(p_gh["status"], "done");
    let mut sync_h = p_gh["outputs"]["sync"].clone();
    let ev_gh1 = vault.handoffs.last().unwrap()["event_id"]
        .as_str()
        .unwrap()
        .to_string();

    let para1 = "Paragraph one: Distributed Rust engineering team building core storage.";
    let para2 =
        "Paragraph two: Role is based in Berlin, DE (Germany) with full-time or flexible hours.";
    let para3 = "Paragraph three: Contractor friendly and competitive rate $120-$150/hour.";
    let full_gh_content = format!("<p>{para1}</p>\n<p>{para2}</p>\n<p>{para3}</p>");

    let gh_body = json!({
        "jobs": [
            {
                "id": 101,
                "internal_job_id": 9001,
                "title": "Senior Rust Engineer",
                "company_name": "Acme Labs",
                "absolute_url": "https://boards.greenhouse.io/acme/jobs/101/?utm_source=gh",
                "updated_at": "2026-04-01T08:00:00Z",
                "location": {"name": "Berlin / Remote"},
                "metadata": [
                    {"id": 1, "name": "Remote", "value": true, "value_type": "yes_no"},
                    {"id": 2, "name": "Rate", "value": "USD 120-150/hour", "value_type": "short_text"}
                ],
                "content": full_gh_content,
            },
            {
                "id": 102,
                "internal_job_id": 9002,
                "title": "Systems Architect <script>evil()</script>",
                "company_name": "Acme Labs",
                "absolute_url": "https://boards.greenhouse.io/acme/jobs/102",
                "updated_at": "2026-04-01T08:00:00Z",
                "location": {"name": "Munich"},
                "metadata": [
                    {"id": 1, "name": "Remote", "value": true, "value_type": "yes_no"},
                    {"id": 2, "name": "Contract", "value": "contract", "value_type": "short_text"},
                    {"id": 3, "name": "Country", "value": "DE", "value_type": "short_text"},
                    {"id": 4, "name": "Rate", "value": "EUR 600-800/day", "value_type": "short_text"}
                ],
                "content": "Design fault-tolerant systems in Germany.",
            }
        ],
        "meta": {"total": 2},
    });
    let r_gh = vault.call_stage(
        "sources",
        "result",
        &base_ctx(t0 + 1000, "ev-gh1-r", rights.clone(), src_limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({"event_id": ev_gh1, "status": 200, "headers": {}, "body": gh_body}),
        ),
    );
    assert_eq!(r_gh["status"], "done");
    let mut results_h = r_gh["outputs"]["results"].clone();

    // Plan & receive Feed: one duplicate of job 101 (via job-boards.greenhouse.io) + one closed job.
    let p_feed = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0 + 2000, "ev-f1", rights.clone(), src_limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "feed"}),
        ),
    );
    sync_h = p_feed["outputs"]["sync"].clone();
    let ev_f1 = vault.handoffs.last().unwrap()["event_id"]
        .as_str()
        .unwrap()
        .to_string();
    let feed_body = json!({
        "items": [
            {
                "id": "feed-dup",
                "url": "https://job-boards.greenhouse.io/acme/jobs/101#apply",
                "title": "Senior Rust Engineer",
                "content_text": "Short feed mirror.",
                "date_published": "2026-04-01",
                "_job": {"company": "Acme Labs", "status": "open", "remote": true}
            },
            {
                "id": "feed-closed",
                "url": "https://jobs.example.org/closed-role",
                "title": "Closed Rust Role",
                "content_text": "This position has already closed.",
                "date_published": "2026-03-15",
                "_job": {"company": "Old Co", "status": "closed", "remote": true}
            }
        ]
    });
    let r_feed = vault.call_stage(
        "sources",
        "result",
        &base_ctx(t0 + 3000, "ev-f1-r", rights.clone(), src_limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h, "results": results_h}),
            json!({"event_id": ev_f1, "status": 200, "headers": {}, "body": feed_body}),
        ),
    );
    assert_eq!(r_feed["status"], "done");
    results_h = r_feed["outputs"]["results"].clone();

    // Plan & fail Discovery (HTTP 500) appended to results -> partial failure stays visible.
    let p_disc = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0 + 4000, "ev-d1", rights.clone(), src_limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "discovery", "queries": ["rust systems"]}),
        ),
    );
    sync_h = p_disc["outputs"]["sync"].clone();
    let ev_d1 = vault.handoffs.last().unwrap()["event_id"]
        .as_str()
        .unwrap()
        .to_string();
    let r_disc = vault.call_stage(
        "sources",
        "result",
        &base_ctx(t0 + 5000, "ev-d1-r", rights.clone(), src_limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h, "results": results_h}),
            json!({"event_id": ev_d1, "status": 500, "headers": {}, "body": "upstream error"}),
        ),
    );
    assert_eq!(r_disc["status"], "held");
    assert!(r_disc["reason"].as_str().unwrap().contains("partial"));
    assert!(r_disc["outputs"]["results"].is_object());
    results_h = r_disc["outputs"]["results"].clone();
    sync_h = r_disc["outputs"]["sync"].clone();

    // First refresh into index -> valid progress from Greenhouse + Feed survives Discovery 500,
    // and partial failure is surfaced in the refresh answer.
    let idx_ctx = base_ctx(t0 + 6000, "ev-idx", index_rights(), idx_limits.clone());
    let ref1 = vault.call_stage(
        "index",
        "refresh",
        &idx_ctx,
        &daily_args("2026-04-01", t0, json!({"results": results_h}), json!({})),
    );
    assert_eq!(ref1["status"], "done");
    assert_eq!(ref1["data"]["partial"], true);
    assert!(ref1["reason"].as_str().unwrap().contains("partial"));
    assert_eq!(ref1["data"]["count"], 3);
    let mut index_h = ref1["outputs"]["index"].clone();

    // First-seed suppression: raw sees 3 rows, new sees 0 rows.
    let raw_all = vault.call_stage(
        "index",
        "query",
        &idx_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": index_h}),
            json!({"mode": "raw"}),
        ),
    );
    let raw_rows = raw_all["data"]["rows"].as_array().unwrap();
    assert_eq!(raw_rows.len(), 3);
    let q_new1 = vault.call_stage(
        "index",
        "query",
        &idx_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": index_h}),
            json!({"mode": "new"}),
        ),
    );
    assert_eq!(q_new1["data"]["rows"].as_array().unwrap().len(), 0);

    // Find job 101 and job 102.
    let row_101 = raw_rows
        .iter()
        .find(|r| r["fields"]["title"] == "Senior Rust Engineer")
        .unwrap()
        .clone();
    let row_102 = raw_rows
        .iter()
        .find(|r| {
            r["fields"]["title"]
                .as_str()
                .unwrap()
                .contains("Systems Architect")
        })
        .unwrap()
        .clone();
    let id_101 = row_101["row_id"].as_str().unwrap().to_string();
    let key_101 = row_101["key"].as_str().unwrap().to_string();
    let id_102 = row_102["row_id"].as_str().unwrap().to_string();
    assert_eq!(
        row_101["fields"]["rate_band"],
        json!({"min": 120, "max": 150, "currency": "USD", "unit": "hour"})
    );
    assert!(row_101["fields"]["country"].is_null());
    assert!(row_101["fields"]["contract"].is_null());
    assert_eq!(row_102["fields"]["country"], "DE");

    // Second pass on feed adds a genuinely new open job -> mode='new' shows ONLY that job.
    let p_feed2 = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0 + 7000, "ev-f2", rights.clone(), src_limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "feed"}),
        ),
    );
    sync_h = p_feed2["outputs"]["sync"].clone();
    let ev_f2 = vault.handoffs.last().unwrap()["event_id"]
        .as_str()
        .unwrap()
        .to_string();
    let r_feed2 = vault.call_stage(
        "sources",
        "result",
        &base_ctx(t0 + 8000, "ev-f2-r", rights.clone(), src_limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({
                "event_id": ev_f2,
                "status": 200,
                "headers": {},
                "body": {
                    "items": [{
                        "id": "feed-new",
                        "url": "https://jobs.example.org/brand-new",
                        "title": "Compiler Engineer",
                        "content_text": "Write compilers in Rust.",
                        "date_published": "2026-04-01",
                        "_job": {"company": "CompCo", "status": "open", "remote": false}
                    }]
                }
            }),
        ),
    );
    let results_h2 = r_feed2["outputs"]["results"].clone();
    let ref2 = vault.call_stage(
        "index",
        "refresh",
        &idx_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": index_h, "results": results_h2}),
            json!({}),
        ),
    );
    index_h = ref2["outputs"]["index"].clone();
    let q_new2 = vault.call_stage(
        "index",
        "query",
        &idx_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": index_h}),
            json!({"mode": "new", "text": "compilers"}),
        ),
    );
    assert_eq!(q_new2["data"]["rows"].as_array().unwrap().len(), 1);
    assert_eq!(
        q_new2["data"]["rows"][0]["fields"]["title"],
        "Compiler Engineer"
    );

    // Reader mode: job 101 asks ONLY for missing country & contract (NOT rate_band),
    // carries ALL THREE paragraphs of job 101, and zero data of job 102 or closed job.
    let q_reader = vault.call_stage(
        "index",
        "query",
        &idx_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": index_h}),
            json!({"mode": "reader"}),
        ),
    );
    let reader_rows = q_reader["data"]["rows"].as_array().unwrap();
    assert_eq!(reader_rows.len(), 2);
    let req_101 = reader_rows.iter().find(|r| r["row_id"] == id_101).unwrap();
    assert_eq!(req_101["kinds"], json!(["country", "contract"]));
    let req_text = req_101["text"].as_str().unwrap();
    assert!(req_text.contains(para1));
    assert!(req_text.contains(para2));
    assert!(req_text.contains(para3));
    let req_dump = serde_json::to_string(req_101).unwrap();
    assert!(!req_dump.contains(&id_102));
    assert!(!req_dump.contains("Closed Rust Role"));
    assert!(!req_dump.contains("Write compilers"));

    // Import profile + grounded agreeing readings for country, dissenting for contract,
    // ungrounded attempt on rate_band (and explicit source value must never be replaced).
    let import_body = json!({
        "profile": {
            "hard": {"remote": true, "country": "DE"},
            "terms": ["rust", "distributed"]
        },
        "sync": {"legacy": "cursor-42"},
        "readings": {
            "rows": [
                {
                    "id": "rd-1",
                    "actor": "reader-a",
                    "at_ms": t0 + 9000,
                    "key": key_101,
                    "kind": "country",
                    "value": "DE",
                    "evidence_ref": "res-1",
                    "quote": "based in Berlin, DE"
                },
                {
                    "id": "rd-2",
                    "actor": "reader-b",
                    "at_ms": t0 + 9001,
                    "key": key_101,
                    "kind": "country",
                    "value": "DE",
                    "evidence_ref": "res-1",
                    "quote": "Berlin, DE"
                },
                {
                    "id": "rd-3",
                    "actor": "reader-a",
                    "at_ms": t0 + 9002,
                    "key": key_101,
                    "kind": "contract",
                    "value": "contract",
                    "evidence_ref": "res-1",
                    "quote": "Contractor friendly"
                },
                {
                    "id": "rd-4",
                    "actor": "reader-b",
                    "at_ms": t0 + 9003,
                    "key": key_101,
                    "kind": "contract",
                    "value": "full-time",
                    "evidence_ref": "res-1",
                    "quote": "full-time or flexible hours"
                },
                {
                    "id": "rd-5",
                    "actor": "reader-c",
                    "at_ms": t0 + 9004,
                    "key": key_101,
                    "kind": "rate_band",
                    "value": {"min": 999, "max": 999, "currency": "USD", "unit": "hour"},
                    "evidence_ref": "res-1",
                    "quote": "fabricated quote never in text"
                }
            ]
        }
    });
    let imp1 = vault.call_stage(
        "index",
        "import",
        &idx_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": index_h}),
            import_body.clone(),
        ),
    );
    assert_eq!(imp1["status"], "done");
    index_h = imp1["outputs"]["index"].clone();

    // Idempotent re-import: grounded readings count stays 4 (no duplicates, fabricated rd-5 excluded).
    let imp2 = vault.call_stage(
        "index",
        "import",
        &idx_ctx,
        &daily_args("2026-04-01", t0, json!({"index": index_h}), import_body),
    );
    assert_eq!(imp2["status"], "done");
    index_h = imp2["outputs"]["index"].clone();

    // Filtered raw query by exact country='DE' preserves exact original row_id.
    let raw_de = vault.call_stage(
        "index",
        "query",
        &idx_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": index_h}),
            json!({"mode": "raw", "country": "DE", "text": "RUST"}),
        ),
    );
    let de_rows = raw_de["data"]["rows"].as_array().unwrap();
    assert_eq!(de_rows.len(), 1);
    assert_eq!(de_rows[0]["row_id"], id_101);
    assert_eq!(de_rows[0]["fields"]["country"], "DE");
    assert!(de_rows[0]["fields"]["contract"].is_null());
    assert_eq!(
        de_rows[0]["fields"]["rate_band"],
        json!({"min": 120, "max": 150, "currency": "USD", "unit": "hour"})
    );
    let readings = de_rows[0]["readings"].as_array().unwrap();
    assert_eq!(readings.len(), 4);
    assert!(readings.iter().all(|r| r["id"] != "rd-5"));

    // Profile query ranks job 101 above job 102 and excludes non-remote & closed.
    let prof_q = vault.call_stage(
        "index",
        "query",
        &idx_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": index_h}),
            json!({"mode": "profile"}),
        ),
    );
    let prof_rows = prof_q["data"]["rows"].as_array().unwrap();
    assert_eq!(prof_rows.len(), 2);
    assert_eq!(prof_rows[0]["row_id"], id_101);
    assert_eq!(prof_rows[1]["row_id"], id_102);

    // Decide interested (no handoff!), then reject stale save over concurrent decision.
    let handoffs_before_decide = vault.handoffs.len();
    let stale_handle = index_h.clone();
    let dec = vault.call_stage(
        "index",
        "decide",
        &idx_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": index_h}),
            json!({"key": key_101, "decision": "interested", "reason": "strong-rust-fit"}),
        ),
    );
    assert_eq!(dec["status"], "done");
    assert_eq!(vault.handoffs.len(), handoffs_before_decide);
    index_h = dec["outputs"]["index"].clone();

    let conflict = vault.call_stage(
        "index",
        "decide",
        &idx_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": stale_handle}),
            json!({"key": key_101, "decision": "rejected", "reason": "stale-overwrite"}),
        ),
    );
    assert_eq!(conflict["status"], "conflict");

    // Reopen and read back -> interested decision is intact!
    let read_back = vault.call_stage(
        "index",
        "query",
        &idx_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": index_h}),
            json!({"mode": "raw", "country": "DE", "text": "Senior"}),
        ),
    );
    assert_eq!(
        read_back["data"]["rows"][0]["decision"]["decision"],
        "interested"
    );
    assert_eq!(
        read_back["data"]["rows"][0]["decision"]["reason"],
        "strong-rust-fit"
    );

    // Export commits store & matches with unchanged original row_id and XSS-safe Markdown/dashboard.
    let exp = vault.call_stage(
        "index",
        "export",
        &idx_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": index_h}),
            json!({"format": "dashboard"}),
        ),
    );
    assert_eq!(exp["status"], "done");
    let store_h = &exp["outputs"]["store"];
    let matches_h = &exp["outputs"]["matches"];
    let store_doc = vault.read_item("store", store_h["ref"].as_str().unwrap());
    let matches_doc = vault.read_item("matches", matches_h["ref"].as_str().unwrap());
    assert!(
        store_doc["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["row_id"] == id_101)
    );
    assert_eq!(matches_doc["rows"][0]["row_id"], id_101);
    assert_eq!(matches_doc["rows"][1]["row_id"], id_102);
    let md = exp["data"]["markdown"].as_str().unwrap();
    let html = exp["data"]["dashboard"].as_str().unwrap();
    assert!(md.contains("Senior Rust Engineer"));
    assert!(!md.contains("<script>"));
    assert!(html.contains("Senior Rust Engineer"));
    assert!(!html.contains("<script>"));

    assert_eq!(store_doc["profile"]["hard"]["country"], "DE");
    assert_eq!(store_doc["sync"]["legacy"], "cursor-42");
    assert!(matches_doc.get("profile").is_none());
    assert!(exp["data"].get("packet").is_none());

    // Recover full index from explicit portable export packet in a brand-new empty vault.
    let port_exp = vault.call_stage(
        "index",
        "export",
        &idx_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": index_h}),
            json!({"format": "portable"}),
        ),
    );
    assert_eq!(port_exp["status"], "done");
    let mut fresh_vault = MockVault::new();
    let rec_imp = fresh_vault.call_stage(
        "index",
        "import",
        &idx_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({}),
            port_exp["data"]["packet"].clone(),
        ),
    );
    assert_eq!(rec_imp["status"], "done");
    let rec_idx = rec_imp["outputs"]["index"].clone();
    let rec_q = fresh_vault.call_stage(
        "index",
        "query",
        &idx_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": rec_idx}),
            json!({"mode": "profile"}),
        ),
    );
    assert_eq!(rec_q["data"]["rows"][0]["row_id"], id_101);
    assert_eq!(
        rec_q["data"]["rows"][0]["decision"]["reason"],
        "strong-rust-fit"
    );
    assert_eq!(rec_q["data"]["rows"][0]["fields"]["country"], "DE");
}

struct Home {
    machine: Machine,
    program: PathBuf,
    host: Child,
    seats: PathBuf,
    place: Value,
    status: Value,
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = self.host.kill();
        let _ = self.host.wait();
    }
}

struct Seat {
    id: Value,
    folder: PathBuf,
}

impl Home {
    fn start() -> Self {
        let program = std::env::var_os("M1_PROGRAM")
            .map(PathBuf::from)
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_oneiron").into());
        let machine = Machine::new();
        let made = output_of(
            Command::new(&program)
                .arg("make")
                .arg(machine.data())
                .arg(machine.keys())
                .args(["--first-person", "Ann"]),
        );
        assert!(made.status.success());
        let seats = machine.folder().join("seats");
        let owner = door::door_in(&machine.keys());
        let host = Command::new(&program)
            .arg("run")
            .arg(machine.data())
            .arg(machine.keys())
            .arg("--seats")
            .arg(&seats)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut home = Home {
            machine,
            program,
            host,
            seats,
            place: serde_json::from_str(&door::new_world_place()).unwrap(),
            status: Value::Null,
        };
        let start = Instant::now();
        while UnixStream::connect(&home.seats).is_err() || UnixStream::connect(&owner).is_err() {
            assert!(home.host.try_wait().unwrap().is_none());
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(20));
        }
        let installed = output_of(
            Command::new(&home.program)
                .args(["install", "notes"])
                .env(door::DOOR_VAR, &owner),
        );
        assert!(installed.status.success(), "{installed:?}");
        home.status = door::ask(&owner, "status", &json!({})).unwrap()["result"].take();
        home
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        let socket = door::door_in(&self.machine.keys());
        let params = json!({
            "verb": verb,
            "args": args,
            "place": self.place,
            "call": format!("{verb} {:?}", Instant::now()),
        });
        let call = || door::ask(&socket, "call", &params).unwrap();
        let mut reply = call();
        if reply["result"]["answer"] == "held" {
            let asks = self.owner("checkin.open_asks", Value::Null);
            let [ask] = asks.as_array().unwrap().as_slice() else {
                panic!("{asks}")
            };
            self.owner(
                "checkin.answer",
                json!({
                    "ask": ask["ask"],
                    "effect": ask["effect"],
                    "reply": "ApproveOnce",
                    "proof": "ConfirmByHand",
                }),
            );
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(start.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(100));
                reply = call();
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].take()
    }

    fn enrol(&self, label: &str) -> Seat {
        let invite = self.owner(
            "people.invite",
            json!({
                "kind": "Agent",
                "label": label,
                "lasts": 86_400_000,
                "by_link": false,
                "asks_account": false,
            }),
        );
        let id = invite["person"].clone();
        self.owner("people.accept", json!({"invitation": invite["invitation"]}));
        self.owner(
            "grant.give_role",
            json!({
                "holder": {"kind": "Person", "id": id},
                "role": "member",
                "reach": {"At": self.place},
            }),
        );
        self.owner(
            "machine.name_agent",
            json!({
                "agent": id,
                "machine": self.status["machine"],
                "moved_from": null,
            }),
        );
        let folder = self.machine.folder().join(label);
        let args = OwnKey::make(&folder).unwrap().enrol_args(
            serde_json::from_value(self.status["vault"].clone()).unwrap(),
            serde_json::from_value(id.clone()).unwrap(),
        );
        self.owner("people.enrol_key", json!(args));
        Seat { id, folder }
    }

    fn run_on_engine(
        &self,
        seat: &Seat,
        module: &str,
        op: &str,
        ctx: &Value,
        args: &Value,
    ) -> Value {
        let scratch = tempfile::tempdir().unwrap();
        let stage_copy = scratch.path().join("stage");
        copy_stage_dir(&stage_copy);
        let empty_cwd = scratch.path().join("cwd");
        fs::create_dir_all(&empty_cwd).unwrap();

        let cfg_path = scratch.path().join("cfg.json");
        let out_path = scratch.path().join("out.json");
        let bridge_path = scratch.path().join("engine_port.py");

        let cfg = json!({
            "program": self.program,
            "seat": seat.folder,
            "door": self.seats,
            "place": self.place,
            "vault": self.status["vault"],
            "actor": seat.id,
            "module": module,
            "op": op,
            "ctx": ctx,
            "args": args,
        });
        fs::write(&cfg_path, serde_json::to_vec(&cfg).unwrap()).unwrap();

        let bridge = r#"
import hashlib, importlib, json, subprocess, sys

stage_dir, cfg_path, out_path = sys.argv[1], sys.argv[2], sys.argv[3]
with open(cfg_path, "r", encoding="utf-8") as f:
    cfg = json.load(f)

sys.path.insert(0, stage_dir)

def enc(v):
    return json.dumps(v, sort_keys=True, allow_nan=False, separators=(",", ":"))

class EnginePort:
    def __init__(self, cfg):
        self.cfg = cfg
        self.handoffs = []

    def _call(self, verb, args, call_id=None):
        cmd = [
            self.cfg["program"], "--as", self.cfg["seat"], "call", verb,
            "--place", enc(self.cfg["place"]), "--args-stdin",
        ]
        if call_id:
            cmd.extend(["--call", call_id])
        res = subprocess.run(
            cmd, input=enc(args).encode(), capture_output=True,
            env={"ONEIRON_DOOR": self.cfg["door"]},
        )
        reply = json.loads(res.stdout)
        return res.returncode, reply

    def _tag(self, kind, ref):
        raw = enc([self.cfg["vault"], self.cfg["place"], self.cfg["actor"], kind, ref])
        return f"jg:{kind}:{hashlib.sha256(raw.encode()).hexdigest()[:24]}"

    def context(self):
        return self.cfg["ctx"]

    def read(self, kind, ref):
        tag = self._tag(kind, ref)
        rc, rep = self._call("notes.list", {"kind": "diary", "tag": tag, "count": 1})
        if rc != 0 or rep.get("answer") != "done" or not rep["output"]:
            return {"status": "held", "reason": "not-found"}
        latest = rep["output"][0]
        rc2, view = self._call("notes.brief.view", {"note": latest["note"]})
        if rc2 != 0 or view.get("answer") != "done":
            return {"status": "held", "reason": "read-failed"}
        note = view["output"]["note"]
        if note["writer"] != self.cfg["actor"] or note["editor"] != self.cfg["actor"]:
            return {"status": "refused", "reason": "wrong-writer"}
        body = json.loads(view["output"]["text"])
        return {"status": "done", "ref": ref, "rev": note["note"], "data": body["data"]}

    def commit(self, kind, ref, expected_rev, data):
        if ref is None:
            ref = f"{kind}-{hashlib.sha256(enc([self.cfg['ctx']['event_id'], data]).encode()).hexdigest()[:12]}"
        tag = self._tag(kind, ref)
        slot = f"{tag}:{expected_rev or 'root'}"
        rc, rep = self._call("notes.create", {
            "kind": "diary",
            "tags": [tag],
            "title": f"Private {kind}",
            "text": enc({"tag": tag, "parent": expected_rev, "data": data}),
            "about": [],
            "overrides": {"level": "writer_only", "extraction": "disabled", "retention": "durable"},
            "source": "Generated",
            "written_from": [],
            "origin": None,
        }, slot)
        if rc != 0 or rep.get("answer") != "done":
            word = rep.get("data", {}).get("word", "")
            if word == "gate.call_id_reused":
                return {"status": "conflict", "reason": "stale"}
            return {"status": "refused", "reason": word or "engine-refused"}
        return {"status": "done", "ref": ref, "rev": rep["output"]["note"]}

    def handoff(self, kind, event_id, binding):
        self.handoffs.append({"kind": kind, "event_id": event_id, "binding": binding})
        return {"status": "held", "receipt": f"rcpt-{event_id}", "ref": f"ho-{event_id}"}

    def lookup(self, kind, event_id):
        return {"status": "unknown"}

port = EnginePort(cfg)
mod = importlib.import_module(cfg["module"])
reply = mod.run(cfg["op"], cfg["args"], port)
with open(out_path, "w", encoding="utf-8") as f:
    json.dump({"reply": reply, "handoffs": port.handoffs}, f)
"#;
        fs::write(&bridge_path, bridge).unwrap();

        let output = Command::new("python3")
            .arg("-I")
            .arg(&bridge_path)
            .arg(&stage_copy)
            .arg(&cfg_path)
            .arg(&out_path)
            .current_dir(&empty_cwd)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{module}.{op} engine call failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stdout.is_empty());
        assert!(output.stderr.is_empty());
        serde_json::from_slice(&fs::read(&out_path).unwrap()).unwrap()
    }
}

#[test]
fn engine_rows_recover_private_index_and_reject_concurrent_stale_save() {
    let home = Home::start();
    let writer = home.enrol("jg-writer");
    let bystander = home.enrol("jg-other");
    let t0: u64 = 1_775_000_000_000;
    let rights = sources_rights(true, true, true);
    let limits = json!({"board_requests": 5, "per_board_daily": 1, "spacing_ms": 0});

    // 1. Plan & decode Alexandria via Engine-backed diary rows.
    let plan = home.run_on_engine(
        &writer,
        "sources",
        "plan",
        &base_ctx(t0, "eng-1", rights.clone(), limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({}),
            json!({"family": "alexandria", "queries": ["systems grant"]}),
        ),
    );
    assert_eq!(plan["reply"]["status"], "done");
    let sync_h = plan["reply"]["outputs"]["sync"].clone();
    let ev = plan["handoffs"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();

    let res = home.run_on_engine(
        &writer,
        "sources",
        "result",
        &base_ctx(t0 + 1000, "eng-2", rights.clone(), limits.clone()),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"sync": sync_h}),
            json!({
                "event_id": ev,
                "status": 200,
                "headers": {},
                "body": {
                    "items": [{
                        "id": "grant-1",
                        "title": "Open Systems Research Grant",
                        "company": "Science Foundation",
                        "closed": false,
                        "url": "https://grants.example.org/open-systems",
                        "snippet": "Funding for open Rust infrastructure in DE (Germany)."
                    }]
                }
            }),
        ),
    );
    assert_eq!(res["reply"]["status"], "done");
    let results_h = res["reply"]["outputs"]["results"].clone();

    // 2. Refresh index, import profile + grounded reading, record private decision.
    let idx_ctx = base_ctx(t0 + 2000, "eng-3", index_rights(), json!({}));
    let ref1 = home.run_on_engine(
        &writer,
        "index",
        "refresh",
        &idx_ctx,
        &daily_args("2026-04-01", t0, json!({"results": results_h}), json!({})),
    );
    assert_eq!(ref1["reply"]["status"], "done");
    let index_h = ref1["reply"]["outputs"]["index"].clone();

    let q1 = home.run_on_engine(
        &writer,
        "index",
        "query",
        &idx_ctx,
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": index_h}),
            json!({"mode": "raw"}),
        ),
    );
    let row_id = q1["reply"]["data"]["rows"][0]["row_id"]
        .as_str()
        .unwrap()
        .to_string();

    let imp = home.run_on_engine(
        &writer,
        "index",
        "import",
        &base_ctx(t0 + 3000, "eng-4", index_rights(), json!({})),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": index_h}),
            json!({
                "profile": {"hard": {"country": "DE"}, "terms": ["rust", "infrastructure"]},
                "readings": {
                    "rows": [
                        {
                            "id": "r-eng-1",
                            "actor": "reader-1",
                            "at_ms": t0 + 3000,
                            "key": row_id,
                            "kind": "country",
                            "value": "DE",
                            "evidence_ref": "eng-ref",
                            "quote": "in DE (Germany)."
                        },
                        {
                            "id": "r-eng-2",
                            "actor": "reader-2",
                            "at_ms": t0 + 3001,
                            "key": row_id,
                            "kind": "country",
                            "value": "DE",
                            "evidence_ref": "eng-ref-2",
                            "quote": "in DE (Germany)."
                        }
                    ]
                }
            }),
        ),
    );
    assert_eq!(imp["reply"]["status"], "done");
    let index_h2 = imp["reply"]["outputs"]["index"].clone();

    let dec = home.run_on_engine(
        &writer,
        "index",
        "decide",
        &base_ctx(t0 + 4000, "eng-5", index_rights(), json!({})),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": index_h2}),
            json!({"key": row_id, "decision": "applied", "reason": "private-submitted"}),
        ),
    );
    assert_eq!(dec["reply"]["status"], "done");
    let index_h3 = dec["reply"]["outputs"]["index"].clone();

    // 3. Stale save against index_h2 is rejected by Engine Gate GA-3 / rev check.
    let stale = home.run_on_engine(
        &writer,
        "index",
        "decide",
        &base_ctx(t0 + 5000, "eng-6", index_rights(), json!({})),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": index_h2}),
            json!({"key": row_id, "decision": "rejected", "reason": "stale"}),
        ),
    );
    assert_eq!(stale["reply"]["status"], "conflict");

    // 4. Fresh process with empty scratch dir recovers ranking, reading, and decision.
    let recovered = home.run_on_engine(
        &writer,
        "index",
        "query",
        &base_ctx(t0 + 6000, "eng-7", index_rights(), json!({})),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": index_h3}),
            json!({"mode": "profile"}),
        ),
    );
    assert_eq!(recovered["reply"]["status"], "done");
    let rec_row = &recovered["reply"]["data"]["rows"][0];
    assert_eq!(rec_row["row_id"], row_id);
    assert_eq!(rec_row["fields"]["country"], "DE");
    assert_eq!(rec_row["decision"]["decision"], "applied");
    assert_eq!(rec_row["decision"]["reason"], "private-submitted");

    // 5. Another enrolled seat cannot read writer's writer-only diary rows.
    let other_read = home.run_on_engine(
        &bystander,
        "index",
        "query",
        &base_ctx(t0 + 7000, "eng-8", index_rights(), json!({})),
        &daily_args(
            "2026-04-01",
            t0,
            json!({"index": index_h3}),
            json!({"mode": "raw"}),
        ),
    );
    assert_eq!(other_read["reply"]["status"], "held");
}

#[test]
fn sources_and_index_rate_parsing_partial_recovery_and_roundtrip_dissent() {
    let mut vault = MockVault::new();
    let t0: u64 = 1_776_000_000_000;
    // Omitted `paused` defaults to false; member-c principal is accepted.
    let mut ctx = base_ctx(
        t0,
        "ev-edge-1",
        json!({"plan": true, "result": true, "share": true, "lease": true, "paid": true}),
        json!({
            "board_requests": 5,
            "per_board_daily": 2,
            "spacing_ms": 0,
            "discovery_searches": 5,
            "alexandria_credits": 5,
        }),
    );
    ctx["principal"] = json!("member-c");
    ctx["route"] = json!({"kind": "addressed", "from": "member-c", "to": "lead"});

    // Plan Greenhouse boards: max ONE request per plan call!
    let p = vault.call_stage(
        "sources",
        "plan",
        &ctx,
        &daily_args(
            "2026-04-10",
            t0,
            json!({}),
            json!({"family": "greenhouse", "boards": ["north", "broken"]}),
        ),
    );
    assert_eq!(p["status"], "done");
    assert_eq!(vault.last_handoff_count, 1);
    let mut sync_h = p["outputs"]["sync"].clone();
    let ev_north = p["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();

    let gh_north = json!({
        "jobs": [
            {
                "id": 901,
                "internal_job_id": 9901,
                "title": "Systems Engineer",
                "company_name": "North Labs",
                "absolute_url": "https://job-boards.greenhouse.io/north/jobs/901?key=abc",
                "updated_at": "2026-04-10T01:00:00Z",
                "location": {"name": "Toronto"},
                "metadata": [
                    {"id": 1, "name": "Remote", "value": true, "value_type": "yes_no"},
                    {"id": 2, "name": "Rate", "value": "C$100-120/hr", "value_type": "short_text"}
                ],
                "content": "<p>Build <b>distributed</b> systems in Toronto, Canada.</p>"
            },
            {
                "id": 902,
                "internal_job_id": 9902,
                "title": "Platform Engineer",
                "company_name": "North Labs",
                "absolute_url": "https://boards.greenhouse.io/north/jobs/902",
                "updated_at": "2026-04-10T01:00:00Z",
                "location": {"name": "Berlin"},
                "metadata": [
                    {"id": 1, "name": "Remote", "value": true, "value_type": "yes_no"},
                    {"id": 2, "name": "Rate", "value": "100k-130k EUR p.a.", "value_type": "short_text"}
                ],
                "content": "<p>Work from Berlin, DE or Paris, FR.</p>"
            }
        ],
        "meta": {"total": 2}
    });
    let r1 = vault.call_stage(
        "sources",
        "result",
        &ctx,
        &daily_args(
            "2026-04-10",
            t0,
            json!({"sync": sync_h}),
            json!({"event_id": ev_north, "status": 200, "headers": {}, "body": gh_north}),
        ),
    );
    assert_eq!(r1["status"], "done");
    let results_h1 = r1["outputs"]["results"].clone();
    sync_h = r1["outputs"]["sync"].clone();

    // Second plan call picks the never-asked board "broken".
    let p2 = vault.call_stage(
        "sources",
        "plan",
        &ctx,
        &daily_args(
            "2026-04-10",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "greenhouse", "boards": ["north", "broken"]}),
        ),
    );
    assert_eq!(p2["status"], "done");
    assert_eq!(vault.last_handoff_count, 1);
    sync_h = p2["outputs"]["sync"].clone();
    let ev_broken = p2["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();

    // A 500 failure on board "broken" leaves a visible partial result naming "broken".
    let r2 = vault.call_stage(
        "sources",
        "result",
        &ctx,
        &daily_args(
            "2026-04-10",
            t0,
            json!({"sync": sync_h, "results": results_h1}),
            json!({"event_id": ev_broken, "status": 500, "headers": {}, "body": ""}),
        ),
    );
    assert_eq!(r2["status"], "held");
    let r2_dump = serde_json::to_string(&r2).unwrap().to_lowercase();
    assert!(r2_dump.contains("partial") && r2_dump.contains("broken"));
    let results_h2 = r2["outputs"]["results"].clone();
    sync_h = r2["outputs"]["sync"].clone();

    // First refresh merges north's 2 postings AND reports partial + "broken" in its answer!
    let idx_ctx = base_ctx(
        t0,
        "ev-idx",
        index_rights(),
        json!({"reader_kinds": ["country"]}),
    );
    let ref1 = vault.call_stage(
        "index",
        "refresh",
        &idx_ctx,
        &daily_args("2026-04-10", t0, json!({"results": results_h2}), json!({})),
    );
    assert_eq!(ref1["status"], "done");
    assert_eq!(ref1["data"]["count"], 2);
    assert_eq!(ref1["data"]["partial"], true);
    let ref1_dump = serde_json::to_string(&ref1).unwrap().to_lowercase();
    assert!(ref1_dump.contains("partial") && ref1_dump.contains("broken"));
    let mut index_h = ref1["outputs"]["index"].clone();

    // Subsequent clean feed result using results_h2 (and WITHOUT inputs.sync) succeeds without double-reporting!
    let pf = vault.call_stage(
        "sources",
        "plan",
        &ctx,
        &daily_args(
            "2026-04-10",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "feed"}),
        ),
    );
    assert_eq!(pf["status"], "done");
    let ev_feed = pf["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();
    let rf = vault.call_stage(
        "sources",
        "result",
        &ctx,
        &daily_args(
            "2026-04-10",
            t0,
            json!({"results": results_h2}),
            json!({"event_id": ev_feed, "status": 200, "headers": {}, "body": {"items": []}}),
        ),
    );
    assert_eq!(rf["status"], "done");
    let results_h3 = rf["outputs"]["results"].clone();
    let ref2 = vault.call_stage(
        "index",
        "refresh",
        &idx_ctx,
        &daily_args(
            "2026-04-10",
            t0,
            json!({"index": index_h, "results": results_h3}),
            json!({}),
        ),
    );
    assert_eq!(ref2["status"], "done");
    assert_eq!(ref2["data"]["partial"], false);
    index_h = ref2["outputs"]["index"].clone();

    // Verify CAD/hour, EUR/year parsing and HTML-split phrase matching.
    let q_phrase = vault.call_stage(
        "index",
        "query",
        &idx_ctx,
        &daily_args(
            "2026-04-10",
            t0,
            json!({"index": index_h}),
            json!({"mode": "raw", "text": "\"distributed systems\""}),
        ),
    );
    let prows = q_phrase["data"]["rows"].as_array().unwrap();
    assert_eq!(prows.len(), 1);
    assert_eq!(
        prows[0]["fields"]["rate_band"],
        json!({"min": 100, "max": 120, "currency": "CAD", "unit": "hour"})
    );

    let q_all = vault.call_stage(
        "index",
        "query",
        &idx_ctx,
        &daily_args(
            "2026-04-10",
            t0,
            json!({"index": index_h}),
            json!({"mode": "raw"}),
        ),
    );
    let row_902 = q_all["data"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["fields"]["title"] == "Platform Engineer")
        .unwrap();
    assert_eq!(
        row_902["fields"]["rate_band"],
        json!({"min": 100000, "max": 130000, "currency": "EUR", "unit": "year"})
    );
    let key_902 = row_902["key"].as_str().unwrap().to_string();

    // Import agreeing grounded reading for country on 902, export store, re-import into fresh
    // vault, then add dissenting grounded reading -> country returns to null!
    let imp = vault.call_stage(
        "index",
        "import",
        &idx_ctx,
        &daily_args(
            "2026-04-10",
            t0,
            json!({"index": index_h}),
            json!({
                "readings": {
                    "rows": [
                        {
                            "id": "rd-c1",
                            "actor": "reader-1",
                            "at_ms": t0,
                            "key": key_902,
                            "kind": "country",
                            "value": "DE",
                            "evidence_ref": "e1",
                            "quote": "Berlin, DE"
                        },
                        {
                            "id": "rd-c1b",
                            "actor": "reader-3",
                            "at_ms": t0,
                            "key": key_902,
                            "kind": "country",
                            "value": "DE",
                            "evidence_ref": "e1b",
                            "quote": "Berlin, DE"
                        }
                    ]
                }
            }),
        ),
    );
    index_h = imp["outputs"]["index"].clone();
    let exp = vault.call_stage(
        "index",
        "export",
        &idx_ctx,
        &daily_args("2026-04-10", t0, json!({"index": index_h}), json!({})),
    );
    let store_doc = vault
        .read_item("store", exp["outputs"]["store"]["ref"].as_str().unwrap())
        .clone();

    let mut fresh = MockVault::new();
    let f1 = fresh.call_stage(
        "index",
        "import",
        &idx_ctx,
        &daily_args("2026-04-10", t0, json!({}), store_doc),
    );
    let f_idx1 = f1["outputs"]["index"].clone();
    let f2 = fresh.call_stage(
        "index",
        "import",
        &idx_ctx,
        &daily_args(
            "2026-04-10",
            t0,
            json!({"index": f_idx1}),
            json!({
                "readings": {
                    "rows": [{
                        "id": "rd-c2",
                        "actor": "reader-2",
                        "at_ms": t0 + 1,
                        "key": key_902,
                        "kind": "country",
                        "value": "FR",
                        "evidence_ref": "e2",
                        "quote": "Paris, FR"
                    }]
                }
            }),
        ),
    );
    let f_idx2 = f2["outputs"]["index"].clone();
    let fq = fresh.call_stage(
        "index",
        "query",
        &idx_ctx,
        &daily_args(
            "2026-04-10",
            t0,
            json!({"index": f_idx2}),
            json!({"mode": "raw", "text": "Platform Engineer"}),
        ),
    );
    assert!(fq["data"]["rows"][0]["fields"]["country"].is_null());
    assert_eq!(
        fq["data"]["rows"][0]["readings"].as_array().unwrap().len(),
        3
    );
}

#[test]
fn sources_result_updates_sync_enforces_host_day_and_402_429_stops() {
    let mut vault = MockVault::new();
    // 2028-06-18T23:30:00Z (2028-06-19 08:30 local): 30 min before UTC midnight.
    let t0: u64 = 1_844_983_800_000;
    let limits = json!({
        "board_requests": 5,
        "per_board_daily": 1,
        "spacing_ms": 0,
        "discovery_searches": 5,
        "alexandria_credits": 5,
    });
    let mut ctx0 = base_ctx(
        t0,
        "ev-tz",
        sources_rights(true, true, true),
        limits.clone(),
    );
    ctx0["principal"] = json!("owner");
    ctx0["route"] = json!({"kind": "bus", "from": "owner", "to": ""});

    // Plan hands off AT MOST ONE board per call: first acme.io.
    let p = vault.call_stage(
        "sources",
        "plan",
        &ctx0,
        &daily_args(
            "2028-06-19",
            t0,
            json!({}),
            json!({"family": "greenhouse", "boards": ["acme.io", "beta"]}),
        ),
    );
    assert_eq!(p["status"], "done");
    assert_eq!(vault.last_handoff_count, 1);
    let mut sync_h = p["outputs"]["sync"].clone();
    let sync_rev_before_res = sync_h["rev"].as_str().unwrap().to_string();
    let ev1 = p["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();

    // Deliver result for acme.io -> updates sync rev and marks pending request complete!
    let gh1 = json!({
        "jobs": [{
            "id": 1,
            "internal_job_id": 11,
            "title": "Rust Core",
            "company_name": "Acme",
            "absolute_url": "https://boards.greenhouse.io/acme.io/jobs/1",
            "updated_at": "2028-06-19T00:00:00Z",
            "location": {"name": "Remote"},
            "metadata": [
                {"id": 1, "name": "Rate", "value": {"min_value": "110", "max_value": "140", "currency": "USD", "unit": "hour"}, "value_type": "currency_range"},
                {"id": 2, "name": "Country", "value": ["JP"], "value_type": "multi_select"}
            ],
            "content": "<p>Systems work.</p>"
        }],
        "meta": {"total": 1}
    });
    let r1 = vault.call_stage(
        "sources",
        "result",
        &ctx0,
        &daily_args(
            "2028-06-19",
            t0,
            json!({"sync": sync_h}),
            json!({"event_id": ev1, "status": 200, "headers": {}, "body": gh1}),
        ),
    );
    assert_eq!(r1["status"], "done");
    assert!(r1["outputs"]["sync"].is_object());
    assert_ne!(
        r1["outputs"]["sync"]["rev"].as_str().unwrap(),
        sync_rev_before_res
    );
    sync_h = r1["outputs"]["sync"].clone();

    // Second plan call on same day selects "beta".
    let p2 = vault.call_stage(
        "sources",
        "plan",
        &ctx0,
        &daily_args(
            "2028-06-19",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "greenhouse", "boards": ["acme.io", "beta"]}),
        ),
    );
    assert_eq!(p2["status"], "done");
    assert_eq!(vault.last_handoff_count, 1);
    sync_h = p2["outputs"]["sync"].clone();
    let ev2 = p2["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();

    let gh2 = json!({
        "jobs": [{
            "id": 2,
            "internal_job_id": 22,
            "title": "Compiler Dev",
            "company_name": "Beta",
            "absolute_url": "https://boards.greenhouse.io/beta/jobs/2",
            "updated_at": "2028-06-19T00:00:00Z",
            "location": {"name": "Remote"},
            "metadata": [
                {"id": 1, "name": "Rate", "value": "USD130-160/hr", "value_type": "short_text"}
            ],
            "content": "<p>Compiler work.</p>"
        }],
        "meta": {"total": 1}
    });
    let r2 = vault.call_stage(
        "sources",
        "result",
        &ctx0,
        &daily_args(
            "2028-06-19",
            t0,
            json!({"sync": sync_h, "results": r1["outputs"]["results"]}),
            json!({"event_id": ev2, "status": 200, "headers": {}, "body": gh2}),
        ),
    );
    assert_eq!(r2["status"], "done");
    sync_h = r2["outputs"]["sync"].clone();

    // 2 hours later crosses UTC midnight (01:30Z) but host args.day is STILL 2028-06-19 -> acme.io blocked!
    let mut ctx_2h = base_ctx(
        t0 + 7_200_000,
        "ev-tz-2",
        sources_rights(true, true, true),
        limits.clone(),
    );
    ctx_2h["principal"] = json!("owner");
    ctx_2h["route"] = json!({"kind": "bus", "from": "owner", "to": ""});
    let p_blocked = vault.call_stage(
        "sources",
        "plan",
        &ctx_2h,
        &daily_args(
            "2028-06-19",
            t0 + 7_200_000,
            json!({"sync": sync_h}),
            json!({"family": "greenhouse", "boards": ["acme.io"]}),
        ),
    );
    assert_eq!(p_blocked["status"], "held");
    assert_eq!(p_blocked["reason"], "per-board-daily");

    // Next host day (2028-06-20), even only 3 hours after t0 -> acme.io allowed again!
    let mut ctx_next_day = base_ctx(
        t0 + 10_800_000,
        "ev-tz-3",
        sources_rights(true, true, true),
        limits.clone(),
    );
    ctx_next_day["principal"] = json!("owner");
    ctx_next_day["route"] = json!({"kind": "bus", "from": "owner", "to": ""});
    let p_ok = vault.call_stage(
        "sources",
        "plan",
        &ctx_next_day,
        &daily_args(
            "2028-06-20",
            t0 + 10_800_000,
            json!({"sync": sync_h}),
            json!({"family": "greenhouse", "boards": ["acme.io"]}),
        ),
    );
    assert_eq!(p_ok["status"], "done");
    sync_h = p_ok["outputs"]["sync"].clone();
    let ev3 = p_ok["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();

    // 402 provider stop on 2028-06-20 stops greenhouse for the rest of 2028-06-20 (even for beta!).
    let r_402 = vault.call_stage(
        "sources",
        "result",
        &ctx_next_day,
        &daily_args(
            "2028-06-20",
            t0 + 10_800_000,
            json!({"sync": sync_h}),
            json!({"event_id": ev3, "status": 402, "headers": {}, "body": "payment required"}),
        ),
    );
    assert_ne!(r_402["status"], "done");
    assert!(serde_json::to_string(&r_402).unwrap().contains("402"));
    sync_h = r_402["outputs"]["sync"].clone();

    let p_after_402 = vault.call_stage(
        "sources",
        "plan",
        &ctx_next_day,
        &daily_args(
            "2028-06-20",
            t0 + 10_800_000,
            json!({"sync": sync_h}),
            json!({"family": "greenhouse", "boards": ["beta"]}),
        ),
    );
    assert_eq!(p_after_402["status"], "held");
    assert_eq!(vault.last_handoff_count, 0);

    // Next day (2028-06-21): greenhouse resumes after prior day's 402 stop!
    let mut ctx_day3 = base_ctx(
        t0 + DAY_MS,
        "ev-tz-4",
        sources_rights(true, true, true),
        limits,
    );
    ctx_day3["principal"] = json!("owner");
    ctx_day3["route"] = json!({"kind": "bus", "from": "owner", "to": ""});
    let p_day3 = vault.call_stage(
        "sources",
        "plan",
        &ctx_day3,
        &daily_args(
            "2028-06-21",
            t0 + DAY_MS,
            json!({"sync": sync_h}),
            json!({"family": "greenhouse", "boards": ["acme.io", "beta"]}),
        ),
    );
    assert_eq!(p_day3["status"], "done");
    assert_eq!(vault.last_handoff_count, 1);

    // Verify decoded currency_range and USD130-160/hr via index.refresh + query.
    let mut idx_ctx0 = base_ctx(t0, "ev-idx-tz", index_rights(), json!({}));
    idx_ctx0["principal"] = json!("owner");
    idx_ctx0["route"] = json!({"kind": "bus", "from": "owner", "to": ""});
    let ref1 = vault.call_stage(
        "index",
        "refresh",
        &idx_ctx0,
        &daily_args(
            "2028-06-19",
            t0,
            json!({"results": r2["outputs"]["results"]}),
            json!({}),
        ),
    );
    assert_eq!(ref1["status"], "done");
    let q = vault.call_stage(
        "index",
        "query",
        &idx_ctx0,
        &daily_args(
            "2028-06-19",
            t0,
            json!({"index": ref1["outputs"]["index"]}),
            json!({"mode": "raw"}),
        ),
    );
    let rows = q["data"]["rows"].as_array().unwrap();
    let r_acme = rows
        .iter()
        .find(|r| r["fields"]["title"] == "Rust Core")
        .unwrap();
    assert_eq!(r_acme["fields"]["country"], "JP");
    assert_eq!(
        r_acme["fields"]["rate_band"],
        json!({"min": 110, "max": 140, "currency": "USD", "unit": "hour"})
    );
    let r_beta = rows
        .iter()
        .find(|r| r["fields"]["title"] == "Compiler Dev")
        .unwrap();
    assert_eq!(
        r_beta["fields"]["rate_band"],
        json!({"min": 130, "max": 160, "currency": "USD", "unit": "hour"})
    );
}

#[test]
fn inline_html_grounding_query_terms_profile_fit_and_ungrounded_exclusion() {
    let mut vault = MockVault::new();
    let t0: u64 = 1_850_000_000_000;
    let rights = sources_rights(true, false, false);
    let limits = json!({
        "board_requests": 10,
        "per_board_daily": 1,
        "spacing_ms": 0,
        "discovery_searches": 5,
        "alexandria_credits": 5,
    });
    let ctx = base_ctx(t0, "ev-html", rights.clone(), limits.clone());

    let p = vault.call_stage(
        "sources",
        "plan",
        &ctx,
        &daily_args(
            "2028-08-15",
            t0,
            json!({}),
            json!({"family": "greenhouse", "boards": ["acme"]}),
        ),
    );
    assert_eq!(p["status"], "done");
    let sync_h = p["outputs"]["sync"].clone();
    let eid = vault.handoffs.last().unwrap()["event_id"]
        .as_str()
        .unwrap()
        .to_string();

    let gh_body = json!({
        "jobs": [
            {
                "id": 701,
                "title": "Rust Engineer",
                "company_name": "Acme",
                "absolute_url": "https://boards.greenhouse.io/acme/jobs/701",
                "location": {"name": "Remote"},
                "metadata": [
                    {"id": 1, "name": "Remote", "value": true, "value_type": "yes_no"},
                    {"id": 2, "name": "Country", "value": "JP", "value_type": "single_select"}
                ],
                "content": "<p>Frontend web work for builder's owner's team.</p>"
            },
            {
                "id": 702,
                "title": "Systems Engineer",
                "company_name": "Acme",
                "absolute_url": "https://boards.greenhouse.io/acme/jobs/702",
                "location": {"name": "Remote"},
                "metadata": [
                    {"id": 1, "name": "Remote", "value": true, "value_type": "yes_no"}
                ],
                "content": "<p>Build <b>Rust</b>-based distributed tokio services in <span>JP</span> (Japan).</p><p>Pay is <strong>$100-$120</strong>/hour.</p>"
            }
        ],
        "meta": {"total": 2}
    });
    let r = vault.call_stage(
        "sources",
        "result",
        &ctx,
        &daily_args(
            "2028-08-15",
            t0,
            json!({"sync": sync_h}),
            json!({"event_id": eid, "status": 200, "headers": {}, "body": gh_body}),
        ),
    );
    assert_eq!(r["status"], "done");

    let idx_ctx = base_ctx(t0 + 1000, "ev-idx", index_rights(), json!({}));
    let ref1 = vault.call_stage(
        "index",
        "refresh",
        &idx_ctx,
        &daily_args(
            "2028-08-15",
            t0,
            json!({"results": r["outputs"]["results"]}),
            json!({}),
        ),
    );
    assert_eq!(ref1["status"], "done");
    let mut index_h = ref1["outputs"]["index"].clone();

    let raw_q = vault.call_stage(
        "index",
        "query",
        &idx_ctx,
        &daily_args(
            "2028-08-15",
            t0,
            json!({"index": index_h}),
            json!({"mode": "raw", "text": "rust-based"}),
        ),
    );
    let raw_rows = raw_q["data"]["rows"].as_array().unwrap();
    assert_eq!(raw_rows.len(), 1);
    assert_eq!(raw_rows[0]["fields"]["title"], "Systems Engineer");
    let key_702 = raw_rows[0]["key"].as_str().unwrap().to_string();

    let apost_q = vault.call_stage(
        "index",
        "query",
        &idx_ctx,
        &daily_args(
            "2028-08-15",
            t0,
            json!({"index": index_h}),
            json!({"mode": "raw", "text": "builder's owner's"}),
        ),
    );
    assert_eq!(apost_q["data"]["rows"].as_array().unwrap().len(), 1);

    let imp = vault.call_stage(
        "index",
        "import",
        &idx_ctx,
        &daily_args(
            "2028-08-15",
            t0,
            json!({"index": index_h}),
            json!({
                "profile": {
                    "hard": {"remote": true, "country": "JP"},
                    "terms": ["rust", "distributed", "tokio"]
                },
                "readings": {
                    "rows": [
                        {
                            "id": "rd-inline-country-1",
                            "actor": "member-a",
                            "at_ms": t0 + 2000,
                            "key": key_702,
                            "kind": "country",
                            "value": "JP",
                            "evidence_ref": "ev-1",
                            "quote": "services in JP (Japan)."
                        },
                        {
                            "id": "rd-inline-country-2",
                            "actor": "member-b",
                            "at_ms": t0 + 2000,
                            "key": key_702,
                            "kind": "country",
                            "value": "JP",
                            "evidence_ref": "ev-1b",
                            "quote": "services in JP (Japan)."
                        },
                        {
                            "id": "rd-inline-rate-1",
                            "actor": "member-a",
                            "at_ms": t0 + 2001,
                            "key": key_702,
                            "kind": "rate_band",
                            "value": {"min": 100, "max": 120, "currency": "USD", "unit": "hour"},
                            "evidence_ref": "ev-2",
                            "quote": "Pay is $100-$120/hour."
                        },
                        {
                            "id": "rd-inline-rate-2",
                            "actor": "member-b",
                            "at_ms": t0 + 2001,
                            "key": key_702,
                            "kind": "rate_band",
                            "value": {"min": 100, "max": 120, "currency": "USD", "unit": "hour"},
                            "evidence_ref": "ev-2b",
                            "quote": "Pay is $100-$120/hour."
                        },
                        {
                            "id": "rd-bogus",
                            "actor": "member-b",
                            "at_ms": t0 + 2002,
                            "key": key_702,
                            "kind": "deadline",
                            "value": "2028-12-31",
                            "evidence_ref": "ev-3",
                            "quote": "completely fabricated quote"
                        }
                    ]
                }
            }),
        ),
    );
    assert_eq!(imp["status"], "done");
    index_h = imp["outputs"]["index"].clone();

    // Ungrounded reading must not even be persisted inside the raw index document.
    let raw_index = vault.read_item("index", index_h["ref"].as_str().unwrap());
    let persisted_readings = raw_index["rows"][&key_702]["readings"].as_array().unwrap();
    assert_eq!(persisted_readings.len(), 4);
    assert!(persisted_readings.iter().all(|r| r["id"] != "rd-bogus"));

    // Profile query: Systems Engineer matches all 3 terms in body and outranks Rust Engineer (1 title term).
    let prof_q = vault.call_stage(
        "index",
        "query",
        &idx_ctx,
        &daily_args(
            "2028-08-15",
            t0,
            json!({"index": index_h}),
            json!({"mode": "profile"}),
        ),
    );
    let prof_rows = prof_q["data"]["rows"].as_array().unwrap();
    assert_eq!(prof_rows.len(), 2);
    assert_eq!(prof_rows[0]["fields"]["title"], "Systems Engineer");
    assert_eq!(prof_rows[0]["fields"]["country"], "JP");
    assert_eq!(
        prof_rows[0]["fields"]["rate_band"],
        json!({"min": 100, "max": 120, "currency": "USD", "unit": "hour"})
    );
    assert_eq!(prof_rows[1]["fields"]["title"], "Rust Engineer");

    // Exported matches must never leak private profile scoring terms (`fit_reasons`).
    let exp = vault.call_stage(
        "index",
        "export",
        &idx_ctx,
        &daily_args("2028-08-15", t0, json!({"index": index_h}), json!({})),
    );
    assert_eq!(exp["status"], "done");
    let store_h = &exp["outputs"]["store"];
    let store_doc = vault.read_item("store", store_h["ref"].as_str().unwrap());
    assert_eq!(store_doc["profile"]["hard"]["country"], "JP");
    assert!(store_doc["sync"].is_object());
    let matches_h = &exp["outputs"]["matches"];
    let matches_doc = vault.read_item("matches", matches_h["ref"].as_str().unwrap());
    assert!(matches_doc.get("profile").is_none());
    let m_rows = matches_doc["rows"].as_array().unwrap();
    assert_eq!(m_rows.len(), 2);
    for row in m_rows {
        assert!(row.get("fit_reasons").is_none());
        assert!(row.get("fit").is_none());
    }
    assert_eq!(m_rows[0]["row_id"], key_702);

    // Reader entries must isolate prefix-overlapping posting URLs (.../jobs/1 vs .../jobs/10).
    let mut prefix_vault = MockVault::new();
    let p2 = prefix_vault.call_stage(
        "sources",
        "plan",
        &ctx,
        &daily_args(
            "2028-08-15",
            t0,
            json!({}),
            json!({"family": "greenhouse", "boards": ["acme"]}),
        ),
    );
    let sync2 = p2["outputs"]["sync"].clone();
    let eid2 = prefix_vault.handoffs.last().unwrap()["event_id"]
        .as_str()
        .unwrap()
        .to_string();
    let r2 = prefix_vault.call_stage(
        "sources",
        "result",
        &ctx,
        &daily_args(
            "2028-08-15",
            t0,
            json!({"sync": sync2}),
            json!({
                "event_id": eid2,
                "status": 200,
                "headers": {},
                "body": {
                    "jobs": [
                        {
                            "id": 1,
                            "title": "Role One",
                            "company_name": "Acme",
                            "absolute_url": "https://boards.greenhouse.io/acme/jobs/1",
                            "location": {"name": "Remote"},
                            "metadata": [
                                {"id": 4, "name": "Rate", "value": "100-120k USD/year", "value_type": "short_text"}
                            ],
                            "content": "<p>Alpha unique text.</p>"
                        },
                        {
                            "id": 10,
                            "title": "Role Ten",
                            "company_name": "Acme",
                            "absolute_url": "https://boards.greenhouse.io/acme/jobs/10",
                            "location": {"name": "Remote"},
                            "metadata": [],
                            "content": "<p>Beta unique text.</p>"
                        }
                    ],
                    "meta": {"total": 2}
                }
            }),
        ),
    );
    assert_eq!(r2["status"], "done");
    let reader_ctx = base_ctx(
        t0 + 1000,
        "ev-rdr",
        index_rights(),
        json!({"reader_kinds": ["country", "rate_band"]}),
    );
    let ref2 = prefix_vault.call_stage(
        "index",
        "refresh",
        &reader_ctx,
        &daily_args(
            "2028-08-15",
            t0,
            json!({"results": r2["outputs"]["results"]}),
            json!({}),
        ),
    );
    let idx2 = ref2["outputs"]["index"].clone();
    let raw2 = prefix_vault.call_stage(
        "index",
        "query",
        &reader_ctx,
        &daily_args(
            "2028-08-15",
            t0,
            json!({"index": idx2}),
            json!({"mode": "raw"}),
        ),
    );
    let role_one = raw2["data"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["fields"]["title"] == "Role One")
        .unwrap();
    assert_eq!(
        role_one["fields"]["rate_band"],
        json!({"min": 100000, "max": 120000, "currency": "USD", "unit": "year"})
    );
    let rdr = prefix_vault.call_stage(
        "index",
        "query",
        &reader_ctx,
        &daily_args(
            "2028-08-15",
            t0,
            json!({"index": idx2}),
            json!({"mode": "reader"}),
        ),
    );
    let rdr_rows = rdr["data"]["rows"].as_array().unwrap();
    assert_eq!(rdr_rows.len(), 2);
    for entry in rdr_rows {
        let s = serde_json::to_string(entry).unwrap();
        assert!(!s.contains("https://boards.greenhouse.io/acme/jobs/1"));
    }
}

#[test]
fn strict_port_reads_null_href_zero_spacing_rotation_and_b2b_rate() {
    let mut vault = MockVault::new();
    let t0: u64 = 1_855_000_000_000;
    let all_rights = sources_rights(true, true, true);
    let zero_space = json!({
        "board_requests": 5,
        "per_board_daily": 1,
        "spacing_ms": 0,
        "discovery_searches": 5,
        "alexandria_credits": 5,
    });

    // Discovery rotates one query per call when prior request completed, even when spacing_ms == 0.
    let p1 = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0, "rot-1", all_rights.clone(), zero_space.clone()),
        &daily_args(
            "2028-10-15",
            t0,
            json!({}),
            json!({"family": "discovery", "queries": ["q one", "q two", "q three"]}),
        ),
    );
    assert_eq!(p1["status"], "done");
    let sync_h = p1["outputs"]["sync"].clone();
    assert_eq!(vault.handoffs.len(), 1);
    assert_eq!(
        vault.handoffs[0]["binding"]["url"],
        "https://search.jobs.example/v1/search?q=q%20one"
    );
    let ev_d1 = vault.handoffs[0]["event_id"].as_str().unwrap().to_string();

    // While discovery #1 is pending on same day, a second plan is held.
    let p_pending = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0, "rot-1", all_rights.clone(), zero_space.clone()),
        &daily_args(
            "2028-10-15",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "discovery", "queries": ["q one", "q two", "q three"]}),
        ),
    );
    assert_eq!(p_pending["status"], "held");
    assert_eq!(p_pending["reason"], "pending");
    assert_eq!(vault.handoffs.len(), 1);

    // Complete discovery #1 -> next call rotates to "q two".
    let r_d1 = vault.call_stage(
        "sources",
        "result",
        &base_ctx(t0, "rot-1-r", all_rights.clone(), zero_space.clone()),
        &daily_args(
            "2028-10-15",
            t0,
            json!({"sync": sync_h}),
            json!({"event_id": ev_d1, "status": 200, "headers": {}, "body": {"web": {"results": []}}}),
        ),
    );
    assert_eq!(r_d1["status"], "done");
    let sync_h = r_d1["outputs"]["sync"].clone();

    let p2 = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0, "rot-1", all_rights.clone(), zero_space.clone()),
        &daily_args(
            "2028-10-15",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "discovery", "queries": ["q one", "q two", "q three"]}),
        ),
    );
    assert_eq!(p2["status"], "done");
    let sync_h = p2["outputs"]["sync"].clone();
    assert_eq!(vault.handoffs.len(), 2);
    assert_eq!(
        vault.handoffs[1]["binding"]["url"],
        "https://search.jobs.example/v1/search?q=q%20two"
    );

    // Feed item with null URL produces JSON null href (never empty string) and accepts API URL evidence_ref.
    let pf = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0, "feed-1", all_rights.clone(), zero_space.clone()),
        &daily_args(
            "2028-10-15",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "feed"}),
        ),
    );
    let sync_h = pf["outputs"]["sync"].clone();
    let ev_f = vault.handoffs.last().unwrap()["event_id"]
        .as_str()
        .unwrap()
        .to_string();
    let rf = vault.call_stage(
        "sources",
        "result",
        &base_ctx(t0, "feed-1", all_rights.clone(), zero_space.clone()),
        &daily_args(
            "2028-10-15",
            t0,
            json!({"sync": sync_h}),
            json!({
                "event_id": ev_f,
                "status": 200,
                "headers": {},
                "body": {
                    "items": [{
                        "id": "feed-nourl",
                        "url": null,
                        "title": "No URL Feed Role",
                        "content_text": "B2B contract available in Berlin.\n\nSecond paragraph.",
                        "date_published": "2028-10-15",
                        "_job": {"company": "Acme", "status": "open", "remote": true}
                    }]
                }
            }),
        ),
    );
    assert_eq!(rf["status"], "done");
    let res_h = rf["outputs"]["results"].clone();
    let sync_h = rf["outputs"]["sync"].clone();

    // Greenhouse rate containing B2B code token still parses cleanly.
    let pg = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0, "gh-1", all_rights.clone(), zero_space.clone()),
        &daily_args(
            "2028-10-15",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "greenhouse", "boards": ["acme"]}),
        ),
    );
    let sync_h = pg["outputs"]["sync"].clone();
    let ev_g = vault.handoffs.last().unwrap()["event_id"]
        .as_str()
        .unwrap()
        .to_string();
    let rg = vault.call_stage(
        "sources",
        "result",
        &base_ctx(t0, "gh-1", all_rights, zero_space),
        &daily_args(
            "2028-10-15",
            t0,
            json!({"sync": sync_h, "results": res_h}),
            json!({
                "event_id": ev_g,
                "status": 200,
                "headers": {},
                "body": {
                    "jobs": [{
                        "id": 901,
                        "internal_job_id": 902,
                        "title": "B2B Rate Role",
                        "company_name": "Acme",
                        "absolute_url": "https://boards.greenhouse.io/acme/jobs/901",
                        "updated_at": "2028-10-15T00:00:00Z",
                        "location": {"name": "Berlin"},
                        "metadata": [
                            {"id": 1, "name": "Rate", "value": "EUR 100-120/hour (B2B)", "value_type": "short_text"}
                        ],
                        "content": "<p>Systems work.</p>"
                    }],
                    "meta": {"total": 1}
                }
            }),
        ),
    );
    assert_eq!(rg["status"], "done");
    let res_h = rg["outputs"]["results"].clone();

    let idx_ctx = base_ctx(
        t0,
        "idx-1",
        index_rights(),
        json!({"reader_kinds": ["contract", "rate_band"]}),
    );
    let ref1 = vault.call_stage(
        "index",
        "refresh",
        &idx_ctx,
        &daily_args("2028-10-15", t0, json!({"results": res_h}), json!({})),
    );
    assert_eq!(ref1["status"], "done");
    let idx_h = ref1["outputs"]["index"].clone();

    let raw = vault.call_stage(
        "index",
        "query",
        &idx_ctx,
        &daily_args(
            "2028-10-15",
            t0,
            json!({"index": idx_h}),
            json!({"mode": "raw"}),
        ),
    );
    let rows = raw["data"]["rows"].as_array().unwrap();
    let nourl = rows
        .iter()
        .find(|r| r["fields"]["title"] == "No URL Feed Role")
        .unwrap();
    assert!(nourl["href"].is_null(), "expected null href: {nourl}");
    let b2b_row = rows
        .iter()
        .find(|r| r["fields"]["title"] == "B2B Rate Role")
        .unwrap();
    assert_eq!(
        b2b_row["fields"]["rate_band"],
        json!({"min": 100, "max": 120, "currency": "EUR", "unit": "hour"})
    );

    let rid = nourl["row_id"].as_str().unwrap().to_string();
    let imp = vault.call_stage(
        "index",
        "import",
        &idx_ctx,
        &daily_args(
            "2028-10-15",
            t0,
            json!({"index": idx_h}),
            json!({
                "readings": {
                    "rows": [
                        {
                            "id": "api-ev-1",
                            "actor": "member-a",
                            "at_ms": t0,
                            "key": rid,
                            "kind": "contract",
                            "value": "b2b",
                            "evidence_ref": "https://feed.jobs.example/v1/jobs.json",
                            "quote": "B2B contract available"
                        },
                        {
                            "id": "api-ev-2",
                            "actor": "member-b",
                            "at_ms": t0 + 1,
                            "key": rid,
                            "kind": "contract",
                            "value": "b2b",
                            "evidence_ref": "https://feed.jobs.example/v1/jobs.json",
                            "quote": "B2B contract available"
                        }
                    ]
                }
            }),
        ),
    );
    assert_eq!(imp["status"], "done");
    let idx_h = imp["outputs"]["index"].clone();
    let raw2 = vault.call_stage(
        "index",
        "query",
        &idx_ctx,
        &daily_args(
            "2028-10-15",
            t0,
            json!({"index": idx_h}),
            json!({"mode": "raw"}),
        ),
    );
    let nourl2 = raw2["data"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["fields"]["title"] == "No URL Feed Role")
        .unwrap();
    assert_eq!(nourl2["fields"]["contract"], "b2b");
}

#[test]
fn attempt7_contract_guards_rights_conflict_and_multi_day_pipeline() {
    let mut vault = MockVault::new();
    let t0: u64 = 1_860_000_000_000;
    let src_limits = json!({
        "board_requests": 3,
        "per_board_daily": 1,
        "spacing_ms": 10_000,
        "discovery_searches": 2,
        "alexandria_credits": 2,
    });
    let s_rights = sources_rights(true, true, true);

    // 1. Multi-day board rotation advances across host args.day without waiting for prior day's result.
    let d1 = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0, "md-1", s_rights.clone(), src_limits.clone()),
        &daily_args(
            "2028-11-01",
            t0,
            json!({}),
            json!({"family": "greenhouse", "boards": ["alpha", "beta"]}),
        ),
    );
    assert_eq!(d1["status"], "done");
    assert_eq!(vault.last_handoff_count, 1);
    assert!(
        vault.handoffs.last().unwrap()["binding"]["url"]
            .as_str()
            .unwrap()
            .contains("/v1/boards/alpha/jobs")
    );
    let mut sync_h = d1["outputs"]["sync"].clone();

    // Day 2 without calling sources.result for Day 1's alpha -> rotates to beta!
    let d2 = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(t0 + DAY_MS, "md-2", s_rights.clone(), src_limits.clone()),
        &daily_args(
            "2028-11-02",
            t0 + DAY_MS,
            json!({"sync": sync_h}),
            json!({"family": "greenhouse", "boards": ["alpha", "beta"]}),
        ),
    );
    assert_eq!(d2["status"], "done");
    assert_eq!(vault.last_handoff_count, 1);
    assert!(
        vault.handoffs.last().unwrap()["binding"]["url"]
            .as_str()
            .unwrap()
            .contains("/v1/boards/beta/jobs")
    );
    sync_h = d2["outputs"]["sync"].clone();
    let ev_beta = vault.handoffs.last().unwrap()["event_id"]
        .as_str()
        .unwrap()
        .to_string();

    // Deliver beta result on Day 2 -> populates postings.
    let rb = vault.call_stage(
        "sources",
        "result",
        &base_ctx(t0 + DAY_MS + 1000, "md-2-r", s_rights.clone(), src_limits.clone()),
        &daily_args(
            "2028-11-02",
            t0 + DAY_MS,
            json!({"sync": sync_h}),
            json!({
                "event_id": ev_beta,
                "status": 200,
                "headers": {},
                "body": {
                    "jobs": [{
                        "id": 501,
                        "internal_job_id": 5501,
                        "title": "Distributed Kernel Engineer",
                        "company_name": "Beta Corp",
                        "absolute_url": "https://boards.greenhouse.io/beta/jobs/501",
                        "updated_at": "2028-11-02T00:00:00Z",
                        "location": {"name": "Remote"},
                        "metadata": [],
                        "content": "<p>Fully remote role in JP. Deadline 2028-12-15. Pay $140-$180/hour.</p>"
                    }],
                    "meta": {"total": 1}
                }
            }),
        ),
    );
    assert_eq!(rb["status"], "done");
    let res_beta = rb["outputs"]["results"].clone();
    sync_h = rb["outputs"]["sync"].clone();

    // 2. Lost reply (crash inside port.handoff): vault holds event_id + route + reserv,
    //    and the first plan afterwards calls port.lookup(kind, event_id).
    vault
        .handoff_behavior
        .insert("alexandria".into(), "crash".into());
    let _crashed = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(
            t0 + DAY_MS + 20_000,
            "lost-1",
            s_rights.clone(),
            src_limits.clone(),
        ),
        &daily_args(
            "2028-11-02",
            t0 + DAY_MS,
            json!({"sync": sync_h}),
            json!({"family": "alexandria", "queries": ["kernel grant", "storage grant"]}),
        ),
    );
    let lost_ev = vault.handoffs.last().unwrap()["event_id"]
        .as_str()
        .unwrap()
        .to_string();
    sync_h = vault.last_commits["sync"].clone();
    let sync_snapshot =
        serde_json::to_string(vault.read_item("sync", sync_h["ref"].as_str().unwrap())).unwrap();
    assert!(sync_snapshot.contains(&lost_ev));
    assert!(sync_snapshot.contains("https://alexandria.jobs.example"));
    assert!(sync_snapshot.to_lowercase().contains("reserv"));

    vault
        .handoff_behavior
        .insert("alexandria".into(), "held".into());
    vault.lookup_behavior.insert(lost_ev.clone(), "done".into());
    let lookups_before = vault.lookups.len();
    let after_lost = vault.call_stage(
        "sources",
        "plan",
        &base_ctx(
            t0 + DAY_MS + 40_000,
            "lost-2",
            s_rights.clone(),
            src_limits.clone(),
        ),
        &daily_args(
            "2028-11-02",
            t0 + DAY_MS,
            json!({"sync": sync_h}),
            json!({"family": "alexandria", "queries": ["kernel grant", "storage grant"]}),
        ),
    );
    assert_eq!(after_lost["status"], "held");
    assert_eq!(after_lost["reason"], "pending");
    assert_eq!(vault.last_handoff_count, 0);
    assert!(
        vault.lookups[lookups_before..]
            .iter()
            .any(|l| l["kind"] == "alexandria" && l["event_id"] == lost_ev)
    );

    // 3. Revoked `index` rights (refresh/query/all-omitted + spoofed body.rights) refuse with 0 writes & 0 disclosure.
    let idx_ok = base_ctx(t0 + DAY_MS + 50_000, "idx-ok", index_rights(), json!({}));
    let ref1 = vault.call_stage(
        "index",
        "refresh",
        &idx_ok,
        &daily_args(
            "2028-11-02",
            t0 + DAY_MS,
            json!({"results": res_beta}),
            json!({}),
        ),
    );
    assert_eq!(ref1["status"], "done");
    assert_eq!(ref1["data"]["count"], 1);
    let idx_h1 = ref1["outputs"]["index"].clone();

    for (op, rights_override, body) in [
        (
            "refresh",
            json!({"refresh": false, "query": true, "paused": false}),
            json!({"rights": {"refresh": true}}),
        ),
        (
            "refresh",
            json!({"paused": false}),
            json!({"rights": {"refresh": true}}),
        ),
        (
            "query",
            json!({"refresh": true, "query": false, "paused": false}),
            json!({"mode": "raw", "rights": {"query": true}}),
        ),
        ("query", json!({"paused": false}), json!({"mode": "raw"})),
        (
            "decide",
            json!({"paused": false}),
            json!({"key": "x", "decision": "interested", "reason": "r"}),
        ),
    ] {
        let denied = vault.call_stage(
            "index",
            op,
            &base_ctx(t0 + DAY_MS + 60_000, "idx-deny", rights_override, json!({})),
            &daily_args(
                "2028-11-02",
                t0 + DAY_MS,
                json!({"index": idx_h1, "results": res_beta}),
                body,
            ),
        );
        assert_eq!(denied["status"], "refused", "op={op} reply={denied}");
        assert_eq!(denied["outputs"], json!({}), "op={op} reply={denied}");
        assert_eq!(vault.last_commit_count, 0, "op={op} wrote to vault");
        let dump = serde_json::to_string(&denied).unwrap();
        assert!(!dump.contains("Distributed Kernel Engineer"));
    }

    // 4. Evidence validation rejects empty actor, unsupported field kind, and quotes not supporting claimed value.
    let q_raw = vault.call_stage(
        "index",
        "query",
        &idx_ok,
        &daily_args(
            "2028-11-02",
            t0 + DAY_MS,
            json!({"index": idx_h1}),
            json!({"mode": "raw"}),
        ),
    );
    let row_key = q_raw["data"]["rows"][0]["key"]
        .as_str()
        .unwrap()
        .to_string();

    let imp_bad = vault.call_stage(
        "index",
        "import",
        &idx_ok,
        &daily_args(
            "2028-11-02",
            t0 + DAY_MS,
            json!({"index": idx_h1}),
            json!({
                "readings": {
                    "rows": [
                        {
                            "id": "bad-empty-actor",
                            "actor": "",
                            "at_ms": t0,
                            "key": row_key,
                            "kind": "country",
                            "value": "JP",
                            "evidence_ref": "e",
                            "quote": "in JP."
                        },
                        {
                            "id": "bad-unsupported-kind",
                            "actor": "reader-a",
                            "at_ms": t0,
                            "key": row_key,
                            "kind": "favorite_color",
                            "value": "JP",
                            "evidence_ref": "e",
                            "quote": "in JP."
                        },
                        {
                            "id": "bad-wrong-country",
                            "actor": "reader-a",
                            "at_ms": t0,
                            "key": row_key,
                            "kind": "country",
                            "value": "US",
                            "evidence_ref": "e",
                            "quote": "Fully remote role in JP."
                        },
                        {
                            "id": "bad-wrong-rate",
                            "actor": "reader-a",
                            "at_ms": t0,
                            "key": row_key,
                            "kind": "rate_band",
                            "value": {"min": 900, "max": 950, "currency": "USD", "unit": "hour"},
                            "evidence_ref": "e",
                            "quote": "Pay $140-$180/hour."
                        },
                        {
                            "id": "bad-remote-quote",
                            "actor": "reader-a",
                            "at_ms": t0,
                            "key": row_key,
                            "kind": "remote",
                            "value": true,
                            "evidence_ref": "e",
                            "quote": "Deadline 2028-12-15."
                        },
                        {
                            "id": "good-remote-1",
                            "actor": "reader-a",
                            "at_ms": t0,
                            "key": row_key,
                            "kind": "remote",
                            "value": true,
                            "evidence_ref": "e",
                            "quote": "Fully remote role in JP."
                        },
                        {
                            "id": "good-remote-2",
                            "actor": "reader-b",
                            "at_ms": t0 + 1,
                            "key": row_key,
                            "kind": "remote",
                            "value": true,
                            "evidence_ref": "e",
                            "quote": "Fully remote role"
                        },
                        {
                            "id": "good-deadline-1",
                            "actor": "reader-a",
                            "at_ms": t0,
                            "key": row_key,
                            "kind": "deadline",
                            "value": "2028-12-15",
                            "evidence_ref": "e",
                            "quote": "Deadline 2028-12-15."
                        },
                        {
                            "id": "good-deadline-2",
                            "actor": "reader-b",
                            "at_ms": t0 + 1,
                            "key": row_key,
                            "kind": "deadline",
                            "value": "2028-12-15",
                            "evidence_ref": "e",
                            "quote": "Deadline 2028-12-15."
                        }
                    ]
                }
            }),
        ),
    );
    assert_eq!(imp_bad["status"], "done");
    let idx_h2 = imp_bad["outputs"]["index"].clone();

    let q_after = vault.call_stage(
        "index",
        "query",
        &idx_ok,
        &daily_args(
            "2028-11-02",
            t0 + DAY_MS,
            json!({"index": idx_h2}),
            json!({"mode": "raw"}),
        ),
    );
    let r0 = &q_after["data"]["rows"][0];
    assert_eq!(r0["readings"].as_array().unwrap().len(), 4);
    assert!(r0["fields"]["country"].is_null());
    assert!(r0["fields"]["rate_band"].is_null());
    assert!(r0["fields"].get("favorite_color").is_none());
    assert_eq!(r0["fields"]["remote"], true);
    assert_eq!(r0["fields"]["deadline"], "2028-12-15");

    // 5. Concurrent decide moves index rev from idx_h2 -> idx_h3;
    //    index.refresh pinned to stale idx_h2 MUST return status='conflict' with 0 commits/writes!
    let dec = vault.call_stage(
        "index",
        "decide",
        &idx_ok,
        &daily_args(
            "2028-11-02",
            t0 + DAY_MS,
            json!({"index": idx_h2}),
            json!({"key": row_key, "decision": "interested", "reason": "concurrent-choice"}),
        ),
    );
    assert_eq!(dec["status"], "done");
    let idx_h3 = dec["outputs"]["index"].clone();

    let stale_refresh = vault.call_stage(
        "index",
        "refresh",
        &idx_ok,
        &daily_args(
            "2028-11-02",
            t0 + DAY_MS,
            json!({"index": idx_h2, "results": res_beta}),
            json!({}),
        ),
    );
    assert_eq!(stale_refresh["status"], "conflict");
    assert_eq!(stale_refresh["outputs"], json!({}));
    assert_eq!(vault.last_commit_count, 0);

    // Concurrent decision is preserved on read-back!
    let q_final = vault.call_stage(
        "index",
        "query",
        &idx_ok,
        &daily_args(
            "2028-11-02",
            t0 + DAY_MS,
            json!({"index": idx_h3}),
            json!({"mode": "raw"}),
        ),
    );
    assert_eq!(
        q_final["data"]["rows"][0]["decision"]["decision"],
        "interested"
    );
    assert_eq!(
        q_final["data"]["rows"][0]["decision"]["reason"],
        "concurrent-choice"
    );
}

#[test]
fn refresh_closing_new_clusters_image_exclusion_and_stale_reader_kinds() {
    let mut vault = MockVault::new();
    let t0 = 1_856_649_600_000u64;
    let src_limits = json!({
        "board_requests": 5,
        "per_board_daily": 1,
        "spacing_ms": 0,
        "discovery_searches": 3,
        "alexandria_credits": 3
    });
    let idx_limits_all = json!({
        "reader_kinds": ["country", "rate_band", "contract", "deadline", "image", "unsupported_kind"]
    });
    let idx_ok = base_ctx(t0, "ev-rc-1", index_rights(), idx_limits_all);

    // Day 1: seed Greenhouse board-a (2 open text jobs + 1 HTML image-only job),
    // Feed (1 open text job + 1 image-URL job), and Discovery (1 unchecked job).
    let gh_day1 = json!({
        "jobs": [
            {
                "id": 1001,
                "internal_job_id": 2001,
                "title": "Systems Engineer",
                "company_name": "Alpha Corp",
                "absolute_url": "https://boards.greenhouse.io/alpha-board/jobs/1001",
                "updated_at": "2028-11-01T08:00:00Z",
                "location": {"name": "Remote"},
                "metadata": [
                    {"id": 1, "name": "Remote", "value": true, "value_type": "yes_no"}
                ],
                "content": "<p>Core systems role in DE. Competitive rate.</p>"
            },
            {
                "id": 1002,
                "internal_job_id": 2002,
                "title": "Platform Engineer",
                "company_name": "Alpha Corp",
                "absolute_url": "https://boards.greenhouse.io/alpha-board/jobs/1002",
                "updated_at": "2028-11-01T08:00:00Z",
                "location": {"name": "Berlin"},
                "metadata": [
                    {"id": 2, "name": "Country", "value": "DE", "value_type": "single_select"},
                    {"id": 3, "name": "Remote", "value": true, "value_type": "yes_no"}
                ],
                "content": "<p>Platform infrastructure role based in DE.</p>"
            },
            {
                "id": 1003,
                "internal_job_id": 2003,
                "title": "Visual Flyer Role",
                "company_name": "Alpha Corp",
                "absolute_url": "https://boards.greenhouse.io/alpha-board/jobs/1003",
                "updated_at": "2028-11-01T08:00:00Z",
                "location": {"name": "Remote"},
                "metadata": [],
                "content": "<p><img src=\"https://cdn.example/flyer.png\" alt=\"poster\" /></p>"
            }
        ],
        "meta": {"total": 3}
    });
    let feed_day1 = json!({
        "items": [
            {
                "id": "fd-1",
                "url": "https://jobs.example/feed/fd-1",
                "title": "Data Lead",
                "content_text": "Lead data pipelines. Based in DE.",
                "date_published": "2028-11-01T09:00:00Z",
                "_job": {"company": "Beta Co", "status": "open", "remote": true}
            },
            {
                "id": "fd-img",
                "url": "https://cdn.example/posters/role-card.png",
                "title": "Poster Card Role",
                "content_text": "See card",
                "date_published": "2028-11-01T09:00:00Z",
                "_job": {"company": "Beta Co", "status": "open", "remote": true}
            }
        ]
    });
    let disc_day1 = json!({
        "web": {
            "results": [
                {
                    "url": "https://discovery.example/unverified/9",
                    "title": "Unchecked Discovery Role",
                    "description": "Unchecked snippet missing country and deadline."
                }
            ]
        }
    });

    let src_ctx_d1 = base_ctx(
        t0,
        "ev-src-d1",
        sources_rights(true, true, true),
        src_limits.clone(),
    );
    let p_gh1 = vault.call_stage(
        "sources",
        "plan",
        &src_ctx_d1,
        &daily_args(
            "2028-11-01",
            t0,
            json!({}),
            json!({"family": "greenhouse", "boards": ["alpha-board"]}),
        ),
    );
    assert_eq!(p_gh1["status"], "done");
    let sync_h = p_gh1["outputs"]["sync"].clone();
    let eid_gh1 = p_gh1["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();

    let r_gh1 = vault.call_stage(
        "sources",
        "result",
        &src_ctx_d1,
        &daily_args(
            "2028-11-01",
            t0,
            json!({"sync": sync_h}),
            json!({"event_id": eid_gh1, "status": 200, "headers": {}, "body": gh_day1}),
        ),
    );
    assert_eq!(r_gh1["status"], "done");
    let sync_h = r_gh1["outputs"]["sync"].clone();
    let res_gh1 = r_gh1["outputs"]["results"].clone();

    let p_fd1 = vault.call_stage(
        "sources",
        "plan",
        &src_ctx_d1,
        &daily_args(
            "2028-11-01",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "feed"}),
        ),
    );
    assert_eq!(p_fd1["status"], "done");
    let sync_h = p_fd1["outputs"]["sync"].clone();
    let eid_fd1 = p_fd1["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();

    let r_fd1 = vault.call_stage(
        "sources",
        "result",
        &src_ctx_d1,
        &daily_args(
            "2028-11-01",
            t0,
            json!({"sync": sync_h, "results": res_gh1}),
            json!({"event_id": eid_fd1, "status": 200, "headers": {}, "body": feed_day1}),
        ),
    );
    assert_eq!(r_fd1["status"], "done");
    let sync_h = r_fd1["outputs"]["sync"].clone();
    let res_d1 = r_fd1["outputs"]["results"].clone();

    let p_ds1 = vault.call_stage(
        "sources",
        "plan",
        &src_ctx_d1,
        &daily_args(
            "2028-11-01",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "discovery", "queries": ["systems"]}),
        ),
    );
    assert_eq!(p_ds1["status"], "done");
    let sync_h = p_ds1["outputs"]["sync"].clone();
    let eid_ds1 = p_ds1["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();

    let r_ds1 = vault.call_stage(
        "sources",
        "result",
        &src_ctx_d1,
        &daily_args(
            "2028-11-01",
            t0,
            json!({"sync": sync_h, "results": res_d1}),
            json!({"event_id": eid_ds1, "status": 200, "headers": {}, "body": disc_day1}),
        ),
    );
    assert_eq!(r_ds1["status"], "done");
    let sync_h = r_ds1["outputs"]["sync"].clone();
    let res_d1 = r_ds1["outputs"]["results"].clone();

    let ref_d1 = vault.call_stage(
        "index",
        "refresh",
        &idx_ok,
        &daily_args("2028-11-01", t0, json!({"results": res_d1}), json!({})),
    );
    assert_eq!(ref_d1["status"], "done");
    let idx_h = ref_d1["outputs"]["index"].clone();

    // First-seed suppression: no rows marked new on Day 1.
    let q_new_d1 = vault.call_stage(
        "index",
        "query",
        &idx_ok,
        &daily_args(
            "2028-11-01",
            t0,
            json!({"index": idx_h}),
            json!({"mode": "new"}),
        ),
    );
    assert_eq!(q_new_d1["status"], "done");
    assert_eq!(q_new_d1["data"]["rows"].as_array().unwrap().len(), 0);

    // Reader on Day 1: excludes HTML image posting, .png URL posting, unchecked Discovery,
    // and follows every missing field listed in ctx.limits.reader_kinds (including custom kinds).
    let q_reader_d1 = vault.call_stage(
        "index",
        "query",
        &idx_ok,
        &daily_args(
            "2028-11-01",
            t0,
            json!({"index": idx_h}),
            json!({"mode": "reader"}),
        ),
    );
    assert_eq!(q_reader_d1["status"], "done");
    let reqs_d1 = q_reader_d1["data"]["rows"].as_array().unwrap();
    // Only 3 eligible text postings: Systems Engineer (1001), Platform Engineer (1002), Data Lead (fd-1).
    assert_eq!(reqs_d1.len(), 3);
    for req in reqs_d1 {
        let kinds: Vec<&str> = req["kinds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| k.as_str().unwrap())
            .collect();
        assert!(!kinds.contains(&"image"), "image kind must be excluded");
        assert!(
            !kinds.contains(&"unsupported_kind"),
            "unsupported kind must be excluded"
        );
        assert!(
            kinds.contains(&"contract") && kinds.contains(&"deadline"),
            "reader must follow all missing checked kinds in ctx.limits.reader_kinds"
        );
        let text = req["text"].as_str().unwrap();
        assert!(
            !text.contains("flyer.png"),
            "HTML image posting must be excluded"
        );
        assert!(
            !text.contains("See card"),
            ".png URL posting must be excluded"
        );
        assert!(
            !text.contains("Unchecked snippet"),
            "unchecked posting must be excluded"
        );
    }

    // Import profile + 2 agreeing readings for country="DE" on Systems Engineer (1001).
    let q_raw_d1 = vault.call_stage(
        "index",
        "query",
        &idx_ok,
        &daily_args(
            "2028-11-01",
            t0,
            json!({"index": idx_h}),
            json!({"mode": "raw"}),
        ),
    );
    let raw_d1 = q_raw_d1["data"]["rows"].as_array().unwrap();
    let sys_id = raw_d1
        .iter()
        .find(|r| r["fields"]["title"] == "Systems Engineer")
        .unwrap()["row_id"]
        .as_str()
        .unwrap()
        .to_string();
    let plat_id = raw_d1
        .iter()
        .find(|r| r["fields"]["title"] == "Platform Engineer")
        .unwrap()["row_id"]
        .as_str()
        .unwrap()
        .to_string();
    let data_id = raw_d1
        .iter()
        .find(|r| r["fields"]["title"] == "Data Lead")
        .unwrap()["row_id"]
        .as_str()
        .unwrap()
        .to_string();

    let imp_d1 = vault.call_stage(
        "index",
        "import",
        &idx_ok,
        &daily_args(
            "2028-11-01",
            t0,
            json!({"index": idx_h}),
            json!({
                "profile": {"hard": {"remote": true}, "terms": ["systems", "protocol", "kernel"]},
                "readings": {
                    "rows": [
                        {
                            "id": "rc-1",
                            "actor": "reader-a",
                            "at_ms": t0,
                            "key": sys_id,
                            "kind": "country",
                            "value": "DE",
                            "evidence_ref": "e1",
                            "quote": "Core systems role in DE."
                        },
                        {
                            "id": "rc-2",
                            "actor": "reader-b",
                            "at_ms": t0 + 1,
                            "key": sys_id,
                            "kind": "country",
                            "value": "DE",
                            "evidence_ref": "e2",
                            "quote": "Core systems role in DE."
                        }
                    ]
                }
            }),
        ),
    );
    assert_eq!(imp_d1["status"], "done");
    let idx_h = imp_d1["outputs"]["index"].clone();

    // Day 2:
    // - alpha-board omits Platform Engineer (1002 -> closed by disappearance!), keeps 1001 & 1003,
    //   adds new Protocol Architect (1004).
    // - beta-board (new board rotated on Day 2!) carries a cross-URL mirror of Protocol Architect,
    //   a cross-URL repost of Day-1 Systems Engineer (same cluster -> NOT new!),
    //   and a distinct new Kernel Engineer.
    // - Feed closes Data Lead (fd-1) via _job.status="closed".
    let t1 = t0 + DAY_MS;
    let src_ctx_d2 = base_ctx(
        t1,
        "ev-src-d2",
        sources_rights(true, true, true),
        src_limits.clone(),
    );
    let idx_ctx_d2 = base_ctx(
        t1,
        "ev-idx-d2",
        index_rights(),
        json!({"reader_kinds": ["deadline"]}),
    );

    let gh_alpha_d2 = json!({
        "jobs": [
            {
                "id": 1001,
                "internal_job_id": 2001,
                "title": "Systems Engineer",
                "company_name": "Alpha Corp",
                "absolute_url": "https://boards.greenhouse.io/alpha-board/jobs/1001",
                "updated_at": "2028-11-02T08:00:00Z",
                "location": {"name": "Remote"},
                "metadata": [
                    {"id": 1, "name": "Remote", "value": true, "value_type": "yes_no"}
                ],
                "content": "<p>Core systems role in DE. Competitive rate.</p>"
            },
            {
                "id": 1003,
                "internal_job_id": 2003,
                "title": "Visual Flyer Role",
                "company_name": "Alpha Corp",
                "absolute_url": "https://boards.greenhouse.io/alpha-board/jobs/1003",
                "updated_at": "2028-11-02T08:00:00Z",
                "location": {"name": "Remote"},
                "metadata": [],
                "content": "<p><img src=\"https://cdn.example/flyer.png\" alt=\"poster\" /></p>"
            },
            {
                "id": 1004,
                "internal_job_id": 2004,
                "title": "Protocol Architect",
                "company_name": "Gamma Labs",
                "absolute_url": "https://boards.greenhouse.io/alpha-board/jobs/1004",
                "updated_at": "2028-11-02T08:00:00Z",
                "location": {"name": "Remote"},
                "metadata": [
                    {"id": 4, "name": "Remote", "value": true, "value_type": "yes_no"}
                ],
                "content": "<p>Design secure protocols. Remote across EU.</p>"
            }
        ],
        "meta": {"total": 3}
    });
    let gh_beta_d2 = json!({
        "jobs": [
            {
                "id": 3002,
                "internal_job_id": 4002,
                "title": "Systems Engineer",
                "company_name": "Alpha Corp",
                "absolute_url": "https://boards.greenhouse.io/beta-board/jobs/3002",
                "updated_at": "2028-11-02T08:30:00Z",
                "location": {"name": "Remote"},
                "metadata": [
                    {"id": 6, "name": "Remote", "value": true, "value_type": "yes_no"}
                ],
                "content": "<p>Repost of Day-1 Systems Engineer at Alpha Corp.</p>"
            },
            {
                "id": 3003,
                "internal_job_id": 4003,
                "title": "Kernel Engineer",
                "company_name": "Delta Inc",
                "absolute_url": "https://boards.greenhouse.io/beta-board/jobs/3003",
                "updated_at": "2028-11-02T08:30:00Z",
                "location": {"name": "Remote"},
                "metadata": [
                    {"id": 7, "name": "Remote", "value": true, "value_type": "yes_no"},
                    {"id": 8, "name": "Deadline", "value": "2028-12-31", "value_type": "text"}
                ],
                "content": "<p>Low-level kernel work at Delta Inc.</p>"
            }
        ],
        "meta": {"total": 2}
    });
    let feed_d2 = json!({
        "items": [
            {
                "id": "fd-1",
                "url": "https://jobs.example/feed/fd-1",
                "title": "Data Lead",
                "content_text": "Lead data pipelines. Based in DE.",
                "date_published": "2028-11-01T09:00:00Z",
                "_job": {"company": "Beta Co", "status": "closed", "remote": true}
            },
            {
                "id": "fd-proto-mirror",
                "url": "https://jobs.example/feed/protocol-architect-mirror",
                "title": "Protocol Architect",
                "content_text": "Mirror posting for Protocol Architect at Gamma Labs.",
                "date_published": "2028-11-02T09:00:00Z",
                "_job": {"company": "Gamma Labs", "status": "open", "remote": true}
            }
        ]
    });

    // Plan + result for beta-board (rotated first on Day 2 because never asked), then alpha-board, then feed.
    let p_b2 = vault.call_stage(
        "sources",
        "plan",
        &src_ctx_d2,
        &daily_args(
            "2028-11-02",
            t1,
            json!({"sync": sync_h}),
            json!({"family": "greenhouse", "boards": ["alpha-board", "beta-board"]}),
        ),
    );
    assert_eq!(p_b2["status"], "done");
    assert_eq!(p_b2["data"]["planned"][0]["target"], "beta-board");
    let sync_h = p_b2["outputs"]["sync"].clone();
    let eid_b2 = p_b2["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();

    let r_b2 = vault.call_stage(
        "sources",
        "result",
        &src_ctx_d2,
        &daily_args(
            "2028-11-02",
            t1,
            json!({"sync": sync_h}),
            json!({"event_id": eid_b2, "status": 200, "headers": {}, "body": gh_beta_d2}),
        ),
    );
    assert_eq!(r_b2["status"], "done");
    let sync_h = r_b2["outputs"]["sync"].clone();
    let res_d2 = r_b2["outputs"]["results"].clone();

    let p_a2 = vault.call_stage(
        "sources",
        "plan",
        &src_ctx_d2,
        &daily_args(
            "2028-11-02",
            t1,
            json!({"sync": sync_h}),
            json!({"family": "greenhouse", "boards": ["alpha-board", "beta-board"]}),
        ),
    );
    assert_eq!(p_a2["status"], "done");
    assert_eq!(p_a2["data"]["planned"][0]["target"], "alpha-board");
    let sync_h = p_a2["outputs"]["sync"].clone();
    let eid_a2 = p_a2["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();

    let r_a2 = vault.call_stage(
        "sources",
        "result",
        &src_ctx_d2,
        &daily_args(
            "2028-11-02",
            t1,
            json!({"sync": sync_h, "results": res_d2}),
            json!({"event_id": eid_a2, "status": 200, "headers": {}, "body": gh_alpha_d2}),
        ),
    );
    assert_eq!(r_a2["status"], "done");
    let sync_h = r_a2["outputs"]["sync"].clone();
    let res_d2 = r_a2["outputs"]["results"].clone();

    let p_fd2 = vault.call_stage(
        "sources",
        "plan",
        &src_ctx_d2,
        &daily_args(
            "2028-11-02",
            t1,
            json!({"sync": sync_h}),
            json!({"family": "feed"}),
        ),
    );
    assert_eq!(p_fd2["status"], "done");
    let sync_h = p_fd2["outputs"]["sync"].clone();
    let eid_fd2 = p_fd2["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();

    let r_fd2 = vault.call_stage(
        "sources",
        "result",
        &src_ctx_d2,
        &daily_args(
            "2028-11-02",
            t1,
            json!({"sync": sync_h, "results": res_d2}),
            json!({"event_id": eid_fd2, "status": 200, "headers": {}, "body": feed_d2}),
        ),
    );
    assert_eq!(r_fd2["status"], "done");
    let res_d2 = r_fd2["outputs"]["results"].clone();

    let ref_d2 = vault.call_stage(
        "index",
        "refresh",
        &idx_ctx_d2,
        &daily_args(
            "2028-11-02",
            t1,
            json!({"index": idx_h, "results": res_d2}),
            json!({}),
        ),
    );
    assert_eq!(ref_d2["status"], "done");
    let idx_d2 = ref_d2["outputs"]["index"].clone();

    // 1. Closed postings kept in raw with open=false, excluded from profile digest.
    let q_raw_d2 = vault.call_stage(
        "index",
        "query",
        &idx_ctx_d2,
        &daily_args(
            "2028-11-02",
            t1,
            json!({"index": idx_d2}),
            json!({"mode": "raw"}),
        ),
    );
    let raw_d2 = q_raw_d2["data"]["rows"].as_array().unwrap();
    let plat_row = raw_d2.iter().find(|r| r["row_id"] == plat_id).unwrap();
    assert_eq!(
        plat_row["open"], false,
        "disappeared Greenhouse job must close"
    );
    assert_eq!(plat_row["checked"], "closed");
    assert_eq!(plat_row["new"], false);
    let data_row = raw_d2.iter().find(|r| r["row_id"] == data_id).unwrap();
    assert_eq!(
        data_row["open"], false,
        "Feed _job.status=closed must close"
    );
    assert_eq!(data_row["checked"], "closed");
    assert_eq!(data_row["new"], false);

    let q_prof_d2 = vault.call_stage(
        "index",
        "query",
        &idx_ctx_d2,
        &daily_args(
            "2028-11-02",
            t1,
            json!({"index": idx_d2}),
            json!({"mode": "profile"}),
        ),
    );
    let prof_d2 = q_prof_d2["data"]["rows"].as_array().unwrap();
    assert!(
        prof_d2
            .iter()
            .all(|r| r["row_id"] != plat_id && r["row_id"] != data_id)
    );

    // 2. Mirrors share one cluster in raw; query(mode='new') returns only new clusters collapsed.
    let proto_rows: Vec<&Value> = raw_d2
        .iter()
        .filter(|r| r["fields"]["title"] == "Protocol Architect")
        .collect();
    assert_eq!(proto_rows.len(), 2);
    assert_eq!(proto_rows[0]["cluster"], proto_rows[1]["cluster"]);

    let q_new_d2 = vault.call_stage(
        "index",
        "query",
        &idx_ctx_d2,
        &daily_args(
            "2028-11-02",
            t1,
            json!({"index": idx_d2}),
            json!({"mode": "new"}),
        ),
    );
    assert_eq!(q_new_d2["status"], "done");
    let new_d2 = q_new_d2["data"]["rows"].as_array().unwrap();
    // beta-board was first-seeded on Day 2 -> its backlog (Kernel Engineer, repost) MUST NOT appear in new!
    // Only Protocol Architect (new on already-seeded alpha-board + mirrored on already-seeded feed) appears, collapsed to 1 cluster.
    assert_eq!(
        new_d2.len(),
        1,
        "1 new cluster: Protocol Architect collapsed, beta-board backlog suppressed"
    );
    assert_eq!(new_d2[0]["fields"]["title"], "Protocol Architect");
    assert!(
        !new_d2[0]["alternate_ids"].as_array().unwrap().is_empty(),
        "collapsed mirror row_id retained in alternate_ids"
    );

    // 3. Stale save conflict -> reopen -> query(mode='reader') with narrowed limits.reader_kinds.
    let dec = vault.call_stage(
        "index",
        "decide",
        &idx_ctx_d2,
        &daily_args(
            "2028-11-02",
            t1,
            json!({"index": idx_d2}),
            json!({"key": sys_id, "decision": "interested", "reason": "strong-fit"}),
        ),
    );
    assert_eq!(dec["status"], "done");
    let idx_d3 = dec["outputs"]["index"].clone();

    let stale = vault.call_stage(
        "index",
        "refresh",
        &idx_ctx_d2,
        &daily_args(
            "2028-11-02",
            t1,
            json!({"index": idx_d2, "results": res_d2}),
            json!({}),
        ),
    );
    assert_eq!(stale["status"], "conflict");
    assert_eq!(vault.last_commit_count, 0);

    // Reader with limits.reader_kinds = ["deadline"] (ignoring spoofed body.limits):
    // Eligible open checked text rows missing deadline:
    // - Systems Engineer (1001)
    // - Systems Engineer repost (3002)
    // - Protocol Architect (1004)
    // - Protocol Architect mirror (3001)
    // Excluded:
    // - Platform Engineer (1002: closed)
    // - Data Lead (fd-1: closed)
    // - Visual Flyer Role (1003: HTML image)
    // - Poster Card Role (fd-img: .png URL)
    // - Unchecked Discovery Role (unchecked)
    // - Kernel Engineer (3003: already has explicit deadline="2028-12-31")
    let q_reader_dl = vault.call_stage(
        "index",
        "query",
        &idx_ctx_d2,
        &daily_args(
            "2028-11-02",
            t1,
            json!({"index": idx_d3}),
            json!({"mode": "reader", "limits": {"reader_kinds": ["country", "image"]}}),
        ),
    );
    assert_eq!(q_reader_dl["status"], "done");
    let dl_reqs = q_reader_dl["data"]["rows"].as_array().unwrap();
    assert_eq!(dl_reqs.len(), 4);
    for req in dl_reqs {
        assert_eq!(req["kinds"], json!(["deadline"]));
        assert_ne!(req["row_id"], plat_id);
        assert_ne!(req["row_id"], data_id);
    }

    // Reader with limits.reader_kinds = ["country"]:
    // Systems Engineer (1001) already has agreed country="DE", so excluded!
    // Remaining open checked text rows missing country: 3001, 3002, 1004, 3003 -> 4 rows.
    let idx_ctx_country = base_ctx(
        t1,
        "ev-idx-d2c",
        index_rights(),
        json!({"reader_kinds": ["country"]}),
    );
    let q_reader_c = vault.call_stage(
        "index",
        "query",
        &idx_ctx_country,
        &daily_args(
            "2028-11-02",
            t1,
            json!({"index": idx_d3}),
            json!({"mode": "reader"}),
        ),
    );
    assert_eq!(q_reader_c["status"], "done");
    let c_reqs = q_reader_c["data"]["rows"].as_array().unwrap();
    assert_eq!(c_reqs.len(), 4);
    for req in c_reqs {
        assert_eq!(req["kinds"], json!(["country"]));
        assert_ne!(req["row_id"], sys_id);
        assert_ne!(req["row_id"], plat_id);
        assert_ne!(req["row_id"], data_id);
    }
}

#[test]
fn closed_postings_kept_and_reader_follows_exact_kinds_and_counts() {
    let mut vault = MockVault::new();
    let t0 = 1_860_000_000_000u64;
    let src_limits = json!({
        "board_requests": 5,
        "per_board_daily": 1,
        "spacing_ms": 0,
        "discovery_searches": 5,
        "alexandria_credits": 5
    });
    let src_ctx = base_ctx(
        t0,
        "ev-ck-src-1",
        sources_rights(true, true, true),
        src_limits.clone(),
    );

    // Day 1: Feed with open, closed, expired, archived items + Alexandria with open and closed grants.
    let p_feed = vault.call_stage(
        "sources",
        "plan",
        &src_ctx,
        &daily_args("2028-12-01", t0, json!({}), json!({"family": "feed"})),
    );
    assert_eq!(p_feed["status"], "done");
    let sync_h = p_feed["outputs"]["sync"].clone();
    let ev_feed = p_feed["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();

    let feed_body = json!({
        "items": [
            {
                "id": "fd-open",
                "url": "https://jobs.example.test/open-1",
                "title": "Open Systems Role",
                "content_text": "Open role based in DE. Deadline 2029-02-01.",
                "date_published": "2028-12-01T08:00:00Z",
                "_job": {"company": "NorthCo", "status": "open", "remote": true}
            },
            {
                "id": "fd-closed",
                "url": "https://jobs.example.test/closed-1",
                "title": "Closed Role",
                "content_text": "Closed role text.",
                "date_published": "2028-11-20T08:00:00Z",
                "_job": {"company": "NorthCo", "status": "closed", "remote": true}
            },
            {
                "id": "fd-expired",
                "url": "https://jobs.example.test/expired-1",
                "title": "Expired Role",
                "content_text": "Expired role text.",
                "date_published": "2028-11-15T08:00:00Z",
                "_job": {"company": "SouthCo", "status": "expired", "remote": true}
            },
            {
                "id": "fd-archived",
                "url": "https://jobs.example.test/archived-1",
                "title": "Archived Role",
                "content_text": "Archived role text.",
                "date_published": "2028-11-10T08:00:00Z",
                "_job": {"company": "WestCo", "status": "archived", "remote": false}
            }
        ]
    });
    let r_feed = vault.call_stage(
        "sources",
        "result",
        &src_ctx,
        &daily_args(
            "2028-12-01",
            t0,
            json!({"sync": sync_h}),
            json!({"event_id": ev_feed, "status": 200, "headers": {}, "body": feed_body}),
        ),
    );
    assert_eq!(r_feed["status"], "done");
    let sync_h = r_feed["outputs"]["sync"].clone();
    let res_h = r_feed["outputs"]["results"].clone();

    let p_alex = vault.call_stage(
        "sources",
        "plan",
        &src_ctx,
        &daily_args(
            "2028-12-01",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "alexandria", "queries": ["systems grants"]}),
        ),
    );
    assert_eq!(p_alex["status"], "done");
    let sync_h = p_alex["outputs"]["sync"].clone();
    let ev_alex = p_alex["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();

    let alex_body = json!({
        "items": [
            {
                "id": "ax-open",
                "title": "Open Research Grant",
                "company": "Civic Fund",
                "closed": false,
                "url": "https://grants.example.test/open-1",
                "snippet": "Open grant supporting distributed systems research."
            },
            {
                "id": "ax-closed",
                "title": "Closed Research Grant",
                "company": "Civic Fund",
                "closed": true,
                "url": null,
                "snippet": "Closed grant cycle."
            }
        ]
    });
    let r_alex = vault.call_stage(
        "sources",
        "result",
        &src_ctx,
        &daily_args(
            "2028-12-01",
            t0,
            json!({"sync": sync_h, "results": res_h}),
            json!({"event_id": ev_alex, "status": 200, "headers": {}, "body": alex_body}),
        ),
    );
    assert_eq!(r_alex["status"], "done");
    let sync_h = r_alex["outputs"]["sync"].clone();
    let res_h = r_alex["outputs"]["results"].clone();

    // Unchecked discovery item must never reach the text reader.
    let p_disc = vault.call_stage(
        "sources",
        "plan",
        &src_ctx,
        &daily_args(
            "2028-12-01",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "discovery", "queries": ["systems remote"]}),
        ),
    );
    assert_eq!(p_disc["status"], "done");
    let sync_h = p_disc["outputs"]["sync"].clone();
    let ev_disc = p_disc["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();
    let disc_body = json!({
        "web": {
            "results": [
                {
                    "url": "https://unchecked.example.test/role-1",
                    "title": "Unchecked Web Role",
                    "description": "Unchecked listing text."
                }
            ]
        }
    });
    let r_disc = vault.call_stage(
        "sources",
        "result",
        &src_ctx,
        &daily_args(
            "2028-12-01",
            t0,
            json!({"sync": sync_h, "results": res_h}),
            json!({"event_id": ev_disc, "status": 200, "headers": {}, "body": disc_body}),
        ),
    );
    assert_eq!(r_disc["status"], "done");
    let res_h = r_disc["outputs"]["results"].clone();

    let idx_ctx = base_ctx(
        t0,
        "ev-ck-idx-1",
        index_rights(),
        json!({"reader_kinds": ["remote", "rate_band", "contract", "deadline", "country"]}),
    );
    let ref1 = vault.call_stage(
        "index",
        "refresh",
        &idx_ctx,
        &daily_args("2028-12-01", t0, json!({"results": res_h}), json!({})),
    );
    assert_eq!(ref1["status"], "done");
    let idx_h = ref1["outputs"]["index"].clone();

    // All 4 closed/expired/archived postings are preserved in raw with open=false.
    let q_raw = vault.call_stage(
        "index",
        "query",
        &idx_ctx,
        &daily_args(
            "2028-12-01",
            t0,
            json!({"index": idx_h}),
            json!({"mode": "raw"}),
        ),
    );
    assert_eq!(q_raw["status"], "done");
    let raw_rows = q_raw["data"]["rows"].as_array().unwrap();
    assert_eq!(raw_rows.len(), 7);
    for closed_title in [
        "Closed Role",
        "Expired Role",
        "Archived Role",
        "Closed Research Grant",
    ] {
        let row = raw_rows
            .iter()
            .find(|r| r["fields"]["title"] == closed_title)
            .expect("closed posting kept in raw");
        assert_eq!(row["open"], false, "{closed_title} must remain closed");
        assert_eq!(
            row["checked"], "closed",
            "{closed_title} must carry checked=closed"
        );
        assert_eq!(row["new"], false, "{closed_title} must never be new");
    }
    let open_feed_id = raw_rows
        .iter()
        .find(|r| r["fields"]["title"] == "Open Systems Role")
        .unwrap()["row_id"]
        .as_str()
        .unwrap()
        .to_string();

    // Agree on country="DE" for Open Systems Role via 2 distinct actors.
    let imp = vault.call_stage(
        "index",
        "import",
        &idx_ctx,
        &daily_args(
            "2028-12-01",
            t0,
            json!({"index": idx_h}),
            json!({
                "readings": {
                    "rows": [
                        {
                            "id": "rd-c1",
                            "actor": "reviewer-alpha",
                            "at_ms": t0,
                            "key": open_feed_id,
                            "kind": "country",
                            "value": "DE",
                            "evidence_ref": "ev-1",
                            "quote": "Open role based in DE."
                        },
                        {
                            "id": "rd-c2",
                            "actor": "reviewer-beta",
                            "at_ms": t0 + 1,
                            "key": open_feed_id,
                            "kind": "country",
                            "value": "DE",
                            "evidence_ref": "ev-2",
                            "quote": "Open role based in DE."
                        }
                    ]
                }
            }),
        ),
    );
    assert_eq!(imp["status"], "done");
    let idx_h2 = imp["outputs"]["index"].clone();

    // Reader with ["remote", "rate_band", "contract", "deadline", "country"]:
    // - Open Systems Role (feed, checked): remote=true is already known, country already agreed ->
    //   asks ONLY ["rate_band", "contract", "deadline"]!
    // - Alexandria snippet (unchecked), Discovery snippet (unchecked), closed/expired/archived rows: excluded.
    let q_rdr1 = vault.call_stage(
        "index",
        "query",
        &idx_ctx,
        &daily_args(
            "2028-12-01",
            t0,
            json!({"index": idx_h2}),
            json!({"mode": "reader"}),
        ),
    );
    assert_eq!(q_rdr1["status"], "done");
    let rdr1 = q_rdr1["data"]["rows"].as_array().unwrap();
    assert_eq!(rdr1.len(), 1);
    assert_eq!(rdr1[0]["row_id"], open_feed_id);
    assert_eq!(
        rdr1[0]["kinds"],
        json!(["rate_band", "contract", "deadline"])
    );

    // Reader narrowed to ["contract", "deadline"] ignores spoofed body.limits and follows ctx.limits.reader_kinds.
    let idx_ctx_narrow = base_ctx(
        t0,
        "ev-ck-idx-2",
        index_rights(),
        json!({"reader_kinds": ["contract", "deadline"]}),
    );
    let q_rdr2 = vault.call_stage(
        "index",
        "query",
        &idx_ctx_narrow,
        &daily_args(
            "2028-12-01",
            t0,
            json!({"index": idx_h2}),
            json!({"mode": "reader", "limits": {"reader_kinds": ["country", "rate_band"]}}),
        ),
    );
    assert_eq!(q_rdr2["status"], "done");
    let rdr2 = q_rdr2["data"]["rows"].as_array().unwrap();
    assert_eq!(rdr2.len(), 1);
    assert_eq!(rdr2[0]["row_id"], open_feed_id);
    assert_eq!(rdr2[0]["kinds"], json!(["contract", "deadline"]));

    // Reader narrowed to ["country"]: Open Systems Role already has agreed country, so 0 rows.
    let idx_ctx_country = base_ctx(
        t0,
        "ev-ck-idx-3",
        index_rights(),
        json!({"reader_kinds": ["country"]}),
    );
    let q_rdr3 = vault.call_stage(
        "index",
        "query",
        &idx_ctx_country,
        &daily_args(
            "2028-12-01",
            t0,
            json!({"index": idx_h2}),
            json!({"mode": "reader"}),
        ),
    );
    assert_eq!(q_rdr3["status"], "done");
    let rdr3 = q_rdr3["data"]["rows"].as_array().unwrap();
    assert_eq!(rdr3.len(), 0);
}

#[test]
fn closed_store_vs_matches_and_reader_on_profile_once_per_kind() {
    let mut vault = MockVault::new();
    let t0 = 1_865_000_000_000u64;
    let src_limits = json!({
        "board_requests": 10,
        "per_board_daily": 1,
        "spacing_ms": 0,
        "discovery_searches": 5,
        "alexandria_credits": 5
    });
    let src_ctx_d1 = base_ctx(
        t0,
        "ev-a9-src-1",
        sources_rights(true, true, true),
        src_limits.clone(),
    );
    let idx_ctx_d1 = base_ctx(
        t0,
        "ev-a9-idx-1",
        index_rights(),
        json!({"reader_kinds": ["remote", "rate_band", "contract", "deadline"]}),
    );

    // Sweep 1:
    // - Greenhouse board "core-board":
    //   1) On-profile open job A (country=US, remote=true already known; missing rate_band, contract, deadline)
    //   2) On-profile open job B (country=US, remote=missing; missing remote, rate_band, contract, deadline)
    //   3) Off-profile open job C (country=GB -> fails hard country=US!)
    //   4) Off-profile open job D (country=US, remote=false -> fails hard remote=true!)
    //   5) On-profile open job E (will disappear on Sweep 2 -> closes!)
    let p_gh1 = vault.call_stage(
        "sources",
        "plan",
        &src_ctx_d1,
        &daily_args(
            "2029-01-10",
            t0,
            json!({}),
            json!({"family": "greenhouse", "boards": ["core-board"]}),
        ),
    );
    assert_eq!(p_gh1["status"], "done");
    let sync_h = p_gh1["outputs"]["sync"].clone();
    let eid_gh1 = p_gh1["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();

    let gh_d1_body = json!({
        "jobs": [
            {
                "id": 5001,
                "internal_job_id": 6001,
                "title": "Rust Compiler Engineer",
                "company_name": "Orbit Systems",
                "absolute_url": "https://boards.greenhouse.io/core-board/jobs/5001",
                "updated_at": "2029-01-10T08:00:00Z",
                "location": {"name": "Remote - US"},
                "metadata": [
                    {"id": 1, "name": "Country", "value": "US", "value_type": "text"},
                    {"id": 2, "name": "Remote", "value": true, "value_type": "yes_no"}
                ],
                "content": "<p>Build rust toolchains.</p><p>Compensation: $140-170/hour on contract. Apply by 2029-03-01.</p>"
            },
            {
                "id": 5002,
                "internal_job_id": 6002,
                "title": "Rust Runtime Engineer",
                "company_name": "Orbit Systems",
                "absolute_url": "https://boards.greenhouse.io/core-board/jobs/5002",
                "updated_at": "2029-01-10T08:00:00Z",
                "location": {"name": "US"},
                "metadata": [
                    {"id": 3, "name": "Country", "value": "US", "value_type": "text"}
                ],
                "content": "<p>Fully remote rust runtime work. Rate $150-180/hour, full-time, deadline 2029-04-01.</p>"
            },
            {
                "id": 5003,
                "internal_job_id": 6003,
                "title": "London Rust Engineer",
                "company_name": "Orbit Systems",
                "absolute_url": "https://boards.greenhouse.io/core-board/jobs/5003",
                "updated_at": "2029-01-10T08:00:00Z",
                "location": {"name": "London, GB"},
                "metadata": [
                    {"id": 4, "name": "Country", "value": "GB", "value_type": "text"},
                    {"id": 5, "name": "Remote", "value": true, "value_type": "yes_no"}
                ],
                "content": "<p>GB-only role. Missing rate and contract.</p>"
            },
            {
                "id": 5004,
                "internal_job_id": 6004,
                "title": "Onsite Rust Engineer",
                "company_name": "Orbit Systems",
                "absolute_url": "https://boards.greenhouse.io/core-board/jobs/5004",
                "updated_at": "2029-01-10T08:00:00Z",
                "location": {"name": "Austin, US"},
                "metadata": [
                    {"id": 6, "name": "Country", "value": "US", "value_type": "text"},
                    {"id": 7, "name": "Remote", "value": false, "value_type": "yes_no"}
                ],
                "content": "<p>In-office only role in US. Missing rate and contract.</p>"
            },
            {
                "id": 5005,
                "internal_job_id": 6005,
                "title": "Short-Lived Rust Role",
                "company_name": "Orbit Systems",
                "absolute_url": "https://boards.greenhouse.io/core-board/jobs/5005",
                "updated_at": "2029-01-10T08:00:00Z",
                "location": {"name": "Remote - US"},
                "metadata": [
                    {"id": 8, "name": "Country", "value": "US", "value_type": "text"},
                    {"id": 9, "name": "Remote", "value": true, "value_type": "yes_no"},
                    {"id": 10, "name": "Contract", "value": "contract", "value_type": "text"},
                    {"id": 11, "name": "Rate", "value": "$120-$140/hour", "value_type": "text"},
                    {"id": 12, "name": "Deadline", "value": "2029-02-15", "value_type": "text"}
                ],
                "content": "<p>All fields already explicit on this board role.</p>"
            }
        ],
        "meta": {"total": 5}
    });
    let r_gh1 = vault.call_stage(
        "sources",
        "result",
        &src_ctx_d1,
        &daily_args(
            "2029-01-10",
            t0,
            json!({"sync": sync_h}),
            json!({"event_id": eid_gh1, "status": 200, "headers": {}, "body": gh_d1_body}),
        ),
    );
    assert_eq!(r_gh1["status"], "done");
    let sync_h = r_gh1["outputs"]["sync"].clone();
    let res_d1 = r_gh1["outputs"]["results"].clone();

    // Feed: one open posting (will close on Sweep 2) + one first-seen-closed posting.
    let p_fd1 = vault.call_stage(
        "sources",
        "plan",
        &src_ctx_d1,
        &daily_args(
            "2029-01-10",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "feed"}),
        ),
    );
    assert_eq!(p_fd1["status"], "done");
    let sync_h = p_fd1["outputs"]["sync"].clone();
    let eid_fd1 = p_fd1["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();
    let fd_d1_body = json!({
        "items": [
            {
                "id": "feed-stay-then-close",
                "url": "https://feed.example.test/jobs/stay-then-close",
                "title": "Feed Rust Specialist",
                "content_text": "US remote rust specialist. Rate $130-160/hour, contract, deadline 2029-05-01.",
                "date_published": "2029-01-10T08:00:00Z",
                "_job": {"company": "Northwind", "status": "open", "remote": true}
            },
            {
                "id": "feed-born-closed",
                "url": "https://feed.example.test/jobs/born-closed",
                "title": "First-Seen Closed Feed Role",
                "content_text": "Already closed on first feed appearance.",
                "date_published": "2029-01-01T08:00:00Z",
                "_job": {"company": "Northwind", "status": "closed", "remote": true}
            }
        ]
    });
    let r_fd1 = vault.call_stage(
        "sources",
        "result",
        &src_ctx_d1,
        &daily_args(
            "2029-01-10",
            t0,
            json!({"sync": sync_h, "results": res_d1}),
            json!({"event_id": eid_fd1, "status": 200, "headers": {}, "body": fd_d1_body}),
        ),
    );
    assert_eq!(r_fd1["status"], "done");
    let sync_h = r_fd1["outputs"]["sync"].clone();
    let res_d1 = r_fd1["outputs"]["results"].clone();

    // Alexandria: first-seen-closed archive item.
    let p_ax1 = vault.call_stage(
        "sources",
        "plan",
        &src_ctx_d1,
        &daily_args(
            "2029-01-10",
            t0,
            json!({"sync": sync_h}),
            json!({"family": "alexandria", "queries": ["rust archive"]}),
        ),
    );
    assert_eq!(p_ax1["status"], "done");
    let sync_h = p_ax1["outputs"]["sync"].clone();
    let eid_ax1 = p_ax1["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();
    let ax_d1_body = json!({
        "items": [
            {
                "id": "ax-born-closed",
                "title": "First-Seen Closed Archive Grant",
                "company": "Archive Lab",
                "closed": true,
                "url": "https://archive.example.test/grants/closed-1",
                "snippet": "Archived closed rust grant."
            }
        ]
    });
    let r_ax1 = vault.call_stage(
        "sources",
        "result",
        &src_ctx_d1,
        &daily_args(
            "2029-01-10",
            t0,
            json!({"sync": sync_h, "results": res_d1}),
            json!({"event_id": eid_ax1, "status": 200, "headers": {}, "body": ax_d1_body}),
        ),
    );
    assert_eq!(r_ax1["status"], "done");
    let sync_h = r_ax1["outputs"]["sync"].clone();
    let res_d1 = r_ax1["outputs"]["results"].clone();

    // Refresh Day 1 + import profile hard={country: "US", remote: true}.
    let ref1 = vault.call_stage(
        "index",
        "refresh",
        &idx_ctx_d1,
        &daily_args("2029-01-10", t0, json!({"results": res_d1}), json!({})),
    );
    assert_eq!(ref1["status"], "done");
    let idx_h = ref1["outputs"]["index"].clone();

    let imp_prof = vault.call_stage(
        "index",
        "import",
        &idx_ctx_d1,
        &daily_args(
            "2029-01-10",
            t0,
            json!({"index": idx_h}),
            json!({
                "profile": {
                    "hard": {"country": "US", "remote": true},
                    "terms": ["rust", "compiler", "runtime"]
                }
            }),
        ),
    );
    assert_eq!(imp_prof["status"], "done");
    let idx_h = imp_prof["outputs"]["index"].clone();

    let q_raw1 = vault.call_stage(
        "index",
        "query",
        &idx_ctx_d1,
        &daily_args(
            "2029-01-10",
            t0,
            json!({"index": idx_h}),
            json!({"mode": "raw"}),
        ),
    );
    let raw1 = q_raw1["data"]["rows"].as_array().unwrap();
    let id_of = |title: &str| -> String {
        raw1.iter().find(|r| r["fields"]["title"] == title).unwrap()["row_id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let id_a = id_of("Rust Compiler Engineer");
    let id_b = id_of("Rust Runtime Engineer");
    let id_c_off = id_of("London Rust Engineer");
    let id_d_off = id_of("Onsite Rust Engineer");
    let id_e_close = id_of("Short-Lived Rust Role");
    let id_fd_open = id_of("Feed Rust Specialist");
    let id_fd_closed = id_of("First-Seen Closed Feed Role");
    let id_ax_closed = id_of("First-Seen Closed Archive Grant");

    // Verify first-seen closed postings carry open=false, checked="closed", new=false in store,
    // and NEVER appear in matches.
    let exp1 = vault.call_stage(
        "index",
        "export",
        &idx_ctx_d1,
        &daily_args("2029-01-10", t0, json!({"index": idx_h}), json!({})),
    );
    assert_eq!(exp1["status"], "done");
    let store1 =
        vault.read_item("store", exp1["outputs"]["store"]["ref"].as_str().unwrap())["rows"]
            .as_array()
            .unwrap();
    let matches1 = vault.read_item(
        "matches",
        exp1["outputs"]["matches"]["ref"].as_str().unwrap(),
    )["rows"]
        .as_array()
        .unwrap();
    for cid in [&id_fd_closed, &id_ax_closed] {
        let srow = store1.iter().find(|r| r["row_id"] == cid.as_str()).unwrap();
        assert_eq!(srow["open"], false);
        assert_eq!(srow["checked"], "closed");
        assert_eq!(srow["new"], false);
        assert!(matches1.iter().all(|r| r["row_id"] != cid.as_str()));
    }

    // Reader call 1 with ["remote", "rate_band", "contract", "deadline"]:
    // - id_a (US, remote=true): asks ONLY ["rate_band", "contract", "deadline"] (NOT remote!)
    // - id_b (US, remote=None): asks ["remote", "rate_band", "contract", "deadline"]
    // - id_fd_open (country=None, remote=true): asks ONLY ["rate_band", "contract", "deadline"]
    // - id_c_off (country=GB fails hard), id_d_off (remote=false fails hard), id_e_close (no missing),
    //   id_fd_closed (closed), id_ax_closed (closed): ALL EXCLUDED!
    let rdr1 = vault.call_stage(
        "index",
        "query",
        &idx_ctx_d1,
        &daily_args(
            "2029-01-10",
            t0,
            json!({"index": idx_h}),
            json!({"mode": "reader"}),
        ),
    );
    assert_eq!(rdr1["status"], "done");
    let reqs1 = rdr1["data"]["rows"].as_array().unwrap();
    assert_eq!(reqs1.len(), 3, "exact 3 eligible postings before readings");
    assert!(reqs1.iter().all(|r| r["row_id"] != id_c_off));
    assert!(reqs1.iter().all(|r| r["row_id"] != id_d_off));
    assert!(reqs1.iter().all(|r| r["row_id"] != id_e_close));
    assert!(reqs1.iter().all(|r| r["row_id"] != id_fd_closed));
    assert!(reqs1.iter().all(|r| r["row_id"] != id_ax_closed));
    let req_a = reqs1.iter().find(|r| r["row_id"] == id_a).unwrap();
    assert_eq!(req_a["kinds"], json!(["rate_band", "contract", "deadline"]));
    let req_b = reqs1.iter().find(|r| r["row_id"] == id_b).unwrap();
    assert_eq!(
        req_b["kinds"],
        json!(["remote", "rate_band", "contract", "deadline"])
    );
    let req_fd = reqs1.iter().find(|r| r["row_id"] == id_fd_open).unwrap();
    assert_eq!(
        req_fd["kinds"],
        json!(["rate_band", "contract", "deadline"])
    );

    // Import verified readings:
    // - On id_a: 2 agreeing readings for rate_band, 1 grounded reading for contract,
    //   and 1 UNGROUNDED reading for deadline (bogus quote -> rejected!).
    // - On id_b: 2 agreeing readings for remote=true, rate_band, contract, deadline (all answered!).
    let imp_rds = vault.call_stage(
        "index",
        "import",
        &idx_ctx_d1,
        &daily_args(
            "2029-01-10",
            t0,
            json!({"index": idx_h}),
            json!({
                "readings": {
                    "rows": [
                        {
                            "id": "a9-rd-1",
                            "actor": "reader-one",
                            "at_ms": t0 + 10,
                            "key": id_a,
                            "kind": "rate_band",
                            "value": {"min": 140, "max": 170, "currency": "USD", "unit": "hour"},
                            "evidence_ref": "ev-a1",
                            "quote": "$140-170/hour"
                        },
                        {
                            "id": "a9-rd-2",
                            "actor": "reader-two",
                            "at_ms": t0 + 11,
                            "key": id_a,
                            "kind": "rate_band",
                            "value": {"min": 140, "max": 170, "currency": "USD", "unit": "hour"},
                            "evidence_ref": "ev-a2",
                            "quote": "$140-170/hour on contract"
                        },
                        {
                            "id": "a9-rd-3",
                            "actor": "reader-one",
                            "at_ms": t0 + 12,
                            "key": id_a,
                            "kind": "contract",
                            "value": "contract",
                            "evidence_ref": "ev-a3",
                            "quote": "on contract"
                        },
                        {
                            "id": "a9-rd-bogus",
                            "actor": "reader-one",
                            "at_ms": t0 + 13,
                            "key": id_a,
                            "kind": "deadline",
                            "value": "2029-12-31",
                            "evidence_ref": "ev-a4",
                            "quote": "fabricated quote not in posting"
                        },
                        {
                            "id": "a9-rd-b1",
                            "actor": "reader-one",
                            "at_ms": t0 + 14,
                            "key": id_b,
                            "kind": "remote",
                            "value": true,
                            "evidence_ref": "ev-b1",
                            "quote": "Fully remote rust runtime work"
                        },
                        {
                            "id": "a9-rd-b2",
                            "actor": "reader-two",
                            "at_ms": t0 + 15,
                            "key": id_b,
                            "kind": "remote",
                            "value": true,
                            "evidence_ref": "ev-b2",
                            "quote": "Fully remote"
                        },
                        {
                            "id": "a9-rd-b3",
                            "actor": "reader-one",
                            "at_ms": t0 + 16,
                            "key": id_b,
                            "kind": "rate_band",
                            "value": {"min": 150, "max": 180, "currency": "USD", "unit": "hour"},
                            "evidence_ref": "ev-b3",
                            "quote": "Rate $150-180/hour"
                        },
                        {
                            "id": "a9-rd-b4",
                            "actor": "reader-one",
                            "at_ms": t0 + 17,
                            "key": id_b,
                            "kind": "contract",
                            "value": "full-time",
                            "evidence_ref": "ev-b4",
                            "quote": "full-time"
                        },
                        {
                            "id": "a9-rd-b5",
                            "actor": "reader-one",
                            "at_ms": t0 + 18,
                            "key": id_b,
                            "kind": "deadline",
                            "value": "2029-04-01",
                            "evidence_ref": "ev-b5",
                            "quote": "deadline 2029-04-01"
                        }
                    ]
                }
            }),
        ),
    );
    assert_eq!(imp_rds["status"], "done");
    let idx_h = imp_rds["outputs"]["index"].clone();

    // After readings: id_b has 0 open missing kinds; id_a ONLY still needs ["deadline"]
    // (because bogus deadline reading was rejected, while rate_band & contract are answered!).
    let rdr2 = vault.call_stage(
        "index",
        "query",
        &idx_ctx_d1,
        &daily_args(
            "2029-01-10",
            t0,
            json!({"index": idx_h}),
            json!({"mode": "reader"}),
        ),
    );
    assert_eq!(rdr2["status"], "done");
    let reqs2 = rdr2["data"]["rows"].as_array().unwrap();
    assert_eq!(
        reqs2.len(),
        2,
        "id_b answered; only id_a and id_fd_open remain"
    );
    assert!(reqs2.iter().all(|r| r["row_id"] != id_b));
    let req_a2 = reqs2.iter().find(|r| r["row_id"] == id_a).unwrap();
    assert_eq!(req_a2["kinds"], json!(["deadline"]));

    // Record verified deadline reading for id_a too, so id_a has 0 open missing kinds.
    let imp_a_dl = vault.call_stage(
        "index",
        "import",
        &idx_ctx_d1,
        &daily_args(
            "2029-01-10",
            t0,
            json!({"index": idx_h}),
            json!({
                "readings": {
                    "rows": [
                        {
                            "id": "a9-rd-a-dl",
                            "actor": "reader-one",
                            "at_ms": t0 + 19,
                            "key": id_a,
                            "kind": "deadline",
                            "value": "2029-03-01",
                            "evidence_ref": "ev-a5",
                            "quote": "Apply by 2029-03-01."
                        }
                    ]
                }
            }),
        ),
    );
    assert_eq!(imp_a_dl["status"], "done");
    let idx_h = imp_a_dl["outputs"]["index"].clone();

    // Sweep 2 (next day):
    // - core-board omits 5005 (closed on later sweep!) and adds new on-profile job 5006
    //   (US, remote=true already known, missing rate_band, contract, deadline).
    // - Feed marks feed-stay-then-close as status="closed" (closed on later sweep!).
    let t1 = t0 + DAY_MS;
    let src_ctx_d2 = base_ctx(
        t1,
        "ev-a9-src-2",
        sources_rights(true, true, true),
        src_limits,
    );
    let idx_ctx_d2 = base_ctx(
        t1,
        "ev-a9-idx-2",
        index_rights(),
        json!({"reader_kinds": ["remote", "rate_band", "contract", "deadline"]}),
    );

    let p_gh2 = vault.call_stage(
        "sources",
        "plan",
        &src_ctx_d2,
        &daily_args(
            "2029-01-11",
            t1,
            json!({"sync": sync_h}),
            json!({"family": "greenhouse", "boards": ["core-board"]}),
        ),
    );
    assert_eq!(p_gh2["status"], "done");
    let sync_h = p_gh2["outputs"]["sync"].clone();
    let eid_gh2 = p_gh2["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();
    let gh_d2_body = json!({
        "jobs": [
            gh_d1_body["jobs"][0],
            gh_d1_body["jobs"][1],
            gh_d1_body["jobs"][2],
            gh_d1_body["jobs"][3],
            {
                "id": 5006,
                "internal_job_id": 6006,
                "title": "New Rust Security Engineer",
                "company_name": "Orbit Systems",
                "absolute_url": "https://boards.greenhouse.io/core-board/jobs/5006",
                "updated_at": "2029-01-11T08:00:00Z",
                "location": {"name": "Remote - US"},
                "metadata": [
                    {"id": 13, "name": "Country", "value": "US", "value_type": "text"},
                    {"id": 14, "name": "Remote", "value": true, "value_type": "yes_no"}
                ],
                "content": "<p>Brand new rust security posting. Missing rate, contract, deadline.</p>"
            }
        ],
        "meta": {"total": 5}
    });
    let r_gh2 = vault.call_stage(
        "sources",
        "result",
        &src_ctx_d2,
        &daily_args(
            "2029-01-11",
            t1,
            json!({"sync": sync_h}),
            json!({"event_id": eid_gh2, "status": 200, "headers": {}, "body": gh_d2_body}),
        ),
    );
    assert_eq!(r_gh2["status"], "done");
    let sync_h = r_gh2["outputs"]["sync"].clone();
    let res_d2 = r_gh2["outputs"]["results"].clone();

    let p_fd2 = vault.call_stage(
        "sources",
        "plan",
        &src_ctx_d2,
        &daily_args(
            "2029-01-11",
            t1,
            json!({"sync": sync_h}),
            json!({"family": "feed"}),
        ),
    );
    assert_eq!(p_fd2["status"], "done");
    let sync_h = p_fd2["outputs"]["sync"].clone();
    let eid_fd2 = p_fd2["data"]["planned"][0]["event_id"]
        .as_str()
        .unwrap()
        .to_string();
    let fd_d2_body = json!({
        "items": [
            {
                "id": "feed-stay-then-close",
                "url": "https://feed.example.test/jobs/stay-then-close",
                "title": "Feed Rust Specialist",
                "content_text": "US remote rust specialist. Now closed.",
                "date_published": "2029-01-10T08:00:00Z",
                "_job": {"company": "Northwind", "status": "closed", "remote": true}
            }
        ]
    });
    let r_fd2 = vault.call_stage(
        "sources",
        "result",
        &src_ctx_d2,
        &daily_args(
            "2029-01-11",
            t1,
            json!({"sync": sync_h, "results": res_d2}),
            json!({"event_id": eid_fd2, "status": 200, "headers": {}, "body": fd_d2_body}),
        ),
    );
    assert_eq!(r_fd2["status"], "done");
    let res_d2 = r_fd2["outputs"]["results"].clone();

    let ref2 = vault.call_stage(
        "index",
        "refresh",
        &idx_ctx_d2,
        &daily_args(
            "2029-01-11",
            t1,
            json!({"index": idx_h, "results": res_d2}),
            json!({}),
        ),
    );
    assert_eq!(ref2["status"], "done");
    let idx_h2 = ref2["outputs"]["index"].clone();

    // Export Sweep 2: ALL 4 closed postings (2 first-seen closed + 2 closed on later sweep)
    // remain stored once each in store with open=false, checked="closed", new=false, original row_id,
    // and NONE appear in matches!
    let exp2 = vault.call_stage(
        "index",
        "export",
        &idx_ctx_d2,
        &daily_args("2029-01-11", t1, json!({"index": idx_h2}), json!({})),
    );
    assert_eq!(exp2["status"], "done");
    let store2_doc = vault
        .read_item("store", exp2["outputs"]["store"]["ref"].as_str().unwrap())
        .clone();
    let store2 = store2_doc["rows"].as_array().unwrap();
    let matches2 = vault.read_item(
        "matches",
        exp2["outputs"]["matches"]["ref"].as_str().unwrap(),
    )["rows"]
        .as_array()
        .unwrap();
    for cid in [&id_fd_closed, &id_ax_closed, &id_e_close, &id_fd_open] {
        let matching: Vec<&Value> = store2
            .iter()
            .filter(|r| r["row_id"] == cid.as_str())
            .collect();
        assert_eq!(
            matching.len(),
            1,
            "closed row {cid} kept exactly once in store"
        );
        assert_eq!(matching[0]["open"], false);
        assert_eq!(matching[0]["checked"], "closed");
        assert_eq!(matching[0]["new"], false);
        assert!(
            matches2.iter().all(|r| r["row_id"] != cid.as_str()),
            "closed row {cid} must never appear in matches"
        );
    }
    let closed_e = store2.iter().find(|r| r["row_id"] == id_e_close).unwrap();
    assert!(!closed_e["revisions"].as_array().unwrap().is_empty());
    let closed_fd = store2.iter().find(|r| r["row_id"] == id_fd_open).unwrap();
    assert!(!closed_fd["revisions"].as_array().unwrap().is_empty());

    // Sweep 2 reader ask: ONLY the newly arrived on-profile posting (5006) is asked,
    // and ONLY for its open missing checked kinds ["rate_band", "contract", "deadline"]!
    // Earlier answered postings (id_a, id_b), off-profile (id_c_off, id_d_off),
    // and closed postings (id_e_close, id_fd_open, id_fd_closed, id_ax_closed) are ALL omitted.
    let id_new = store2
        .iter()
        .find(|r| r["fields"]["title"] == "New Rust Security Engineer")
        .unwrap()["row_id"]
        .as_str()
        .unwrap()
        .to_string();
    let rdr3 = vault.call_stage(
        "index",
        "query",
        &idx_ctx_d2,
        &daily_args(
            "2029-01-11",
            t1,
            json!({"index": idx_h2}),
            json!({"mode": "reader"}),
        ),
    );
    assert_eq!(rdr3["status"], "done");
    let reqs3 = rdr3["data"]["rows"].as_array().unwrap();
    assert_eq!(
        reqs3.len(),
        1,
        "only newly arrived eligible posting asked on sweep 2"
    );
    assert_eq!(reqs3[0]["row_id"], id_new);
    assert_eq!(
        reqs3[0]["kinds"],
        json!(["rate_band", "contract", "deadline"])
    );

    // Portable store round-trip into a fresh vault preserves open=false, checked="closed", new=false.
    let mut fresh = MockVault::new();
    let imp_rt = fresh.call_stage(
        "index",
        "import",
        &idx_ctx_d2,
        &daily_args("2029-01-11", t1, json!({}), store2_doc),
    );
    assert_eq!(imp_rt["status"], "done");
    let rt_idx = imp_rt["outputs"]["index"].clone();
    let exp_rt = fresh.call_stage(
        "index",
        "export",
        &idx_ctx_d2,
        &daily_args("2029-01-11", t1, json!({"index": rt_idx}), json!({})),
    );
    assert_eq!(exp_rt["status"], "done");
    let rt_store =
        fresh.read_item("store", exp_rt["outputs"]["store"]["ref"].as_str().unwrap())["rows"]
            .as_array()
            .unwrap();
    let rt_matches = fresh.read_item(
        "matches",
        exp_rt["outputs"]["matches"]["ref"].as_str().unwrap(),
    )["rows"]
        .as_array()
        .unwrap();
    for cid in [&id_fd_closed, &id_ax_closed, &id_e_close, &id_fd_open] {
        let srow = rt_store
            .iter()
            .find(|r| r["row_id"] == cid.as_str())
            .unwrap();
        assert_eq!(srow["open"], false);
        assert_eq!(srow["checked"], "closed");
        assert_eq!(srow["new"], false);
        assert!(rt_matches.iter().all(|r| r["row_id"] != cid.as_str()));
    }
}
