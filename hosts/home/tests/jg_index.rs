//! The stages `sources.py` and `index.py` of jobs and grants, over a port in memory: which requests may cross to a
//! source and how often, and what the private index keeps, asks for and gives out.
use proofs_host::kit::list;
use proofs_host::program::with;
use proofs_host::stage::Stage;
use serde_json::{Value, json};

const T0: u64 = 1_775_000_000_000;

fn stage() -> Stage {
    let mut stage = Stage::of("jobs_grants");
    stage.ctx = json!({"principal": "mika", "route": {"kind": "addressed", "from": "mika", "to": "lead"}, "event_id": "ev", "now_ms": T0,
        "rights": {"plan": true, "result": true, "share": true, "lease": true, "paid": true,
            "refresh": true, "import": true, "query": true, "decide": true, "export": true},
        "limits": {"board_requests": 2, "per_board_daily": 1, "spacing_ms": 60_000, "discovery_searches": 2, "alexandria_credits": 1}});
    stage.args = json!({"day": "2026-04-01", "mode": "daily"});
    stage
}

/// Each step uses the same port, so an unanswered handoff still counts against quota.
fn play(stage: &mut Stage, steps: Value) {
    for step in list(&steps) {
        stage.ctx["now_ms"] = json!(T0 + step["at"].as_u64().unwrap_or(0) * 1000);
        if let Some(rights) = step.get("rights") {
            stage.ctx["rights"] = with(&stage.ctx["rights"], rights.clone());
        }
        if let Some(day) = step.get("day") {
            stage.args["day"] = day.clone();
        }
        stage.answers = step.get("port").cloned().unwrap_or_else(|| json!({}));
        let (op, mut body) = if let Some(family) = step.get("plan") {
            let targets = &step["for"];
            (
                "plan",
                json!({"family":family, "boards": targets,"queries":targets}),
            )
        } else {
            let event = &stage.handoffs.last().unwrap()["event"];
            (
                "result",
                json!({"event_id":event, "status":step["result"], "body":step["body"],
                "headers":{"location":"https://evil.example/"}}),
            )
        };
        if let Some(more) = step.get("more") {
            body = with(&body, more.clone());
        }
        let reply = stage.step("sources", op, body);
        let end = if reply["reason"] == "" {
            &reply["status"]
        } else {
            &reply["reason"]
        };
        assert_eq!(
            (end, stage.handoffs.len()),
            (&step["end"], step["sent"].as_u64().unwrap() as usize),
            "{step}: {reply}"
        );
    }
}

/// A right that is missing, a pause, another's route, a secret or an address in the body: no request crosses.
/// What crosses is counted by the host's day, limits and clock, one target a call, the one asked longest ago first.
#[test]
fn sources_gating_urls_rotation_pacing_quota_reserve_and_redirects() {
    play(
        &mut stage(),
        json!([
            {"plan": "feed", "rights": {"paused": true}, "end": "paused", "sent": 0},
            {"plan": "feed", "rights": {"paused": false, "plan": false}, "end": "not-permitted", "sent": 0},
            {"plan": "feed", "rights": {"plan": true, "share": false}, "end": "no-share", "sent": 0},
            {"plan": "alexandria", "for": ["q"], "rights": {"share": true, "lease": false}, "end": "no-lease", "sent": 0},
            {"plan": "discovery", "for": ["q"], "rights": {"lease": true, "paid": false}, "end": "no-paid", "sent": 0},
            {"plan": "enrich", "for": ["acme"], "end": "enrich-not-allowed", "sent": 0},
            {"plan": "feed", "more": {"token": "secret"}, "end": "disallowed-key", "sent": 0},
            {"plan": "greenhouse", "for": ["acme"], "more": {"url": "https://evil.example/"}, "end": "disallowed-key", "sent": 0},
            {"plan": "greenhouse", "for": ["../acme"], "end": "invalid-board", "sent": 0},
        ]),
    );
    let mut other = stage();
    other.ctx["route"]["from"] = json!("sora");
    play(
        &mut other,
        json!([{"plan": "feed", "end": "not-permitted", "sent": 0}]),
    );

    let mut s = stage();
    let greedy = json!({"limits": {"alexandria_credits": 99}, "day": "2099-01-01"});
    play(
        &mut s,
        json!([
            {"plan": "alexandria", "for": ["rust grant", "b"], "rights": {"paid": false}, "end": "done", "sent": 1},
            {"at": 5, "result": 200, "body": {"items": []}, "end": "done", "sent": 1},
            {"at": 120, "plan": "alexandria", "for": ["b"], "more": greedy, "end": "quota", "sent": 1},
            {"plan": "greenhouse", "for": ["acme", "beta"], "end": "done", "sent": 2},
            {"at": 61, "plan": "greenhouse", "for": ["beta"], "end": "pending", "sent": 2},
            {"at": 10, "result": 200, "body": {"jobs": []}, "end": "done", "sent": 2},
            {"at": 30, "plan": "greenhouse", "for": ["beta"], "end": "pace", "sent": 2},
            {"at": 61, "plan": "greenhouse", "for": ["acme"], "end": "per-board-daily", "sent": 2},
            {"at": 61, "plan": "greenhouse", "for": ["acme", "beta"], "end": "done", "sent": 3},
            {"at": 70, "result": 302, "end": "redirect-blocked", "sent": 3},
            {"at": 200, "plan": "greenhouse", "for": ["gamma"], "end": "quota", "sent": 3},
            {"at": 300, "day": "2026-04-02", "plan": "greenhouse", "for": ["beta", "acme"], "end": "done", "sent": 4},
            {"at": 310, "result": 402, "end": "quota-stop:http-402", "sent": 4},
            {"at": 400, "plan": "greenhouse", "for": ["beta"], "end": "provider-stopped", "sent": 4},
            {"at": 500, "day": "2026-04-03", "plan": "greenhouse", "for": ["beta"], "end": "done", "sent": 5},
        ]),
    );
    assert_eq!(
        s.handoffs[0]["binding"]["url"],
        "https://alexandria.jobs.example/v1/search?q=rust%20grant"
    );
    let asked: Vec<_> = s.handoffs[1..]
        .iter()
        .map(|sent| &sent["binding"]["board"])
        .collect();
    assert_eq!(asked, ["acme", "beta", "acme", "beta"]);
}

/// A request nobody can answer for keeps its share of the quota; one whose reply was lost is never sent twice.
#[test]
fn sources_result_updates_sync_enforces_host_day_and_402_429_stops() {
    let mut s = stage();
    play(
        &mut s,
        json!([
            {"plan": "discovery", "for": ["one", "two"], "port": {"handoff": {"status": "unknown"}}, "end": "handoff-unknown", "sent": 1},
            {"at": 61, "plan": "discovery", "for": ["one", "two"], "port": {"handoff": "stop", "lookup": {"status": "unknown"}}, "end": null, "sent": 2},
            {"at": 130, "plan": "discovery", "for": ["one"], "end": "pending", "sent": 2},
            {"at": 140, "result": 200, "body": {"web": {"results": []}}, "end": "done", "sent": 2},
            {"at": 200, "plan": "discovery", "for": ["one"], "end": "quota", "sent": 2},
        ]),
    );
    assert_eq!(s.handoffs[1]["binding"]["query"], "two");
    for status in [402, 429] {
        let reason = format!("quota-stop:http-{status}");
        play(
            &mut stage(),
            json!([
                {"plan":"greenhouse","for":["alpha"],"end":"done","sent":1},
                {"at":1,"result":status,"end":reason,"sent":1},
                {"at":61,"plan":"greenhouse","for":["beta"],"end":"provider-stopped","sent":1},
                {"at":122,"day":"2026-04-02","plan":"greenhouse","for":["beta"],"end":"done","sent":2}
            ]),
        );
    }
}

/// The answer of a board with these jobs: id, title, text, details.
fn jobs(rows: Value) -> Value {
    let job = |row: &Value| {
        let details = row[3].as_object().unwrap().iter();
        let details: Vec<Value> = details
            .map(|(name, value)| json!({"name": name, "value": value}))
            .collect();
        json!({"id": row[0], "title": row[1], "company_name": "Acme", "content": row[2], "metadata": details,
            "absolute_url": format!("https://boards.greenhouse.io/alpha/jobs/{}", row[0])})
    };
    json!({"jobs": list(&rows).iter().map(job).collect::<Vec<_>>()})
}

/// The answer of the feed with these postings of the same company: id, link, title, details.
fn items(rows: Value) -> Value {
    let item = |row: &Value| json!({"id": row[0], "url": row[1], "title": row[2], "content_text": "From the feed", "_job": with(&json!({"company": "Acme"}), row[3].clone())});
    json!({"items": list(&rows).iter().map(item).collect::<Vec<_>>()})
}

fn index(stage: &mut Stage, op: &str, body: Value) -> Value {
    let mut reply = stage.step("index", op, body);
    assert_eq!(reply["status"], "done", "{op}: {reply}");
    reply["data"].take()
}

/// The answers of sources by family, taken into the index.
fn refresh(stage: &mut Stage, answers: Value) {
    let answers = answers.as_object().unwrap().iter();
    let fixtures =
        answers.map(|(family, body)| json!({"family": family, "board": "alpha", "body": body}));
    let fixtures: Vec<Value> = fixtures.collect();
    index(stage, "refresh", json!({"fixtures": fixtures}));
}

/// These fields of every row a query answers, in the order of their text.
fn seen(stage: &mut Stage, query: Value, fields: &[&str]) -> Value {
    let answer = index(stage, "query", query);
    let rows = list(&answer["rows"]).iter();
    let mut rows: Vec<Value> = rows
        .map(|row| {
            fields
                .iter()
                .map(|field| row.pointer(field).unwrap_or(&row[*field]).clone())
                .collect()
        })
        .collect();
    rows.sort_by_key(Value::to_string);
    Value::Array(rows)
}

/// A failed board is named once in the refresh and loses nothing of the others; a rate is read in its own currency
/// and unit, or not at all.
#[test]
fn sources_and_index_rate_parsing_partial_recovery_and_roundtrip_dissent() {
    let mut s = stage();
    play(
        &mut s,
        json!([
            {"plan": "greenhouse", "for": ["alpha"], "end": "done", "sent": 1},
            {"at": 1, "result": 200, "body": jobs(json!([[1, "Kept", "A posting", {}]])), "end": "done", "sent": 1},
            {"at": 61, "plan": "greenhouse", "for": ["broken"], "end": "done", "sent": 2},
            {"at": 62, "result": 500, "end": "partial:broken:http-500", "sent": 2},
        ]),
    );
    let first = s.step("index", "refresh", json!({}));
    assert_eq!(
        (&first["reason"], &first["data"]["count"]),
        (&json!("partial:broken"), &json!(1))
    );
    assert_eq!(s.step("index", "refresh", json!({}))["reason"], "");

    let rates = json!({"read": [
        ["USD 130-160/hr", [130, 160, "USD", "hour"]],
        ["C$90 per hour", [90, 90, "CAD", "hour"]],
        ["80-95k EUR annually", [80_000, 95_000, "EUR", "year"]],
        ["B2B 100-120 EUR/h", [100, 120, "EUR", "hour"]],
        [{"currency": "usd", "min_value": "1,500", "max_value": 2000, "interval": "DAY"}, [1500, 2000, "USD", "day"]],
        ["160-130 USD/hr", [null, null, null, null]],
        ["competitive", [null, null, null, null]],
    ]});
    let rates = rates["read"].as_array().unwrap();
    let postings = rates.iter().enumerate();
    let postings = postings.map(|(i, rate)| json!([i, "", format!("rate {i}"), {"rate": rate[0]}]));
    refresh(&mut s, json!({"feed": items(postings.collect())}));
    for (i, rate) in rates.iter().enumerate() {
        let wanted = json!({"mode": "get", "id": format!("rate {i}")});
        let seen = &seen(&mut s, wanted, &["fields"])[0][0]["rate_band"];
        let seen = json!([seen["min"], seen["max"], seen["currency"], seen["unit"]]);
        assert_eq!(seen, rate[1], "{rate}");
    }
}

/// The first sight of a source is no news. Later a posting is new once, whatever number of places carry it, and one
/// that left its board, or that a source closes, stays in the index as closed.
#[test]
fn refresh_closing_new_clusters_image_exclusion_and_stale_reader_kinds() {
    let mut s = stage();
    s.ctx["limits"]["reader_kinds"] = json!(["country", "contract"]);
    refresh(
        &mut s,
        json!({
            "greenhouse": jobs(json!([[1, "Systems", "On systems, at length", {"country": "US"}], [2, "Platform", "On platforms", {}],
                [3, "Flyer", "<img src='flyer.png'>", {}], [4, "Abroad", "Work abroad", {"country": "GB"}]])),
            "feed": items(json!([["f1", "https://job-boards.greenhouse.io/alpha/jobs/1/?utm=x", "Systems", {}], ["f2", "https://x.example/2", "Lead", {}]])),
            "discovery": {"web": {"results": [{"url": "https://y.example/3", "title": "Hearsay", "description": "maybe"}]}},
        }),
    );
    let profile = json!({"profile": {"hard": {"country": "US"}, "terms": ["systems"]}});
    index(&mut s, "import", profile);
    let title = &["/fields/title"];
    assert_eq!(seen(&mut s, json!({"mode": "new"}), title), json!([]));
    assert_eq!(seen(&mut s, json!({}), title), json!([["Systems"]]));
    let raw = seen(&mut s, json!({"mode": "raw"}), title);
    assert_eq!(
        raw,
        json!([
            ["Abroad"],
            ["Flyer"],
            ["Hearsay"],
            ["Lead"],
            ["Platform"],
            ["Systems"]
        ])
    );

    // A reader is asked for the missing kinds the host allows, of readable, checked, open postings on the profile.
    let asked = json!({"mode": "reader", "limits": {"reader_kinds": ["deadline"]}});
    let asked = json!({"rows": seen(&mut s, asked, &["text", "kinds"])});
    assert_eq!(
        asked,
        json!({"rows": [["From the feed", ["country", "contract"]], ["On platforms", ["country", "contract"]], ["On systems, at length", ["contract"]]]})
    );

    refresh(
        &mut s,
        json!({
            "greenhouse": jobs(json!([[1, "Systems", "On systems, at length", {"country": "US"}], [5, "Protocol Architect", "On protocols", {}]])),
            "feed": items(json!([["f3", "https://x.example/3", "Protocol architect", {}], ["f2", "https://x.example/2", "Lead", {"status": "closed"}]])),
        }),
    );
    let news = seen(&mut s, json!({"mode": "new"}), &["alternate_ids"]);
    assert_eq!(
        (news[0][0].as_array().unwrap().len(), &news[1]),
        (1, &Value::Null)
    );
    let closed = seen(
        &mut s,
        json!({"mode": "raw", "open": false}),
        &["/fields/title", "checked", "new"],
    );
    let gone = ["Abroad", "Flyer", "Lead", "Platform"].map(|title| json!([title, "closed", false]));
    assert_eq!(closed, json!(gone));
}

/// A missing field is filled when two readers agree with words of the posting, and emptied when a third dissents;
/// decisions are never overwritten by a stale save; what is given out is safe to show and enough to begin again.
#[test]
fn index_seed_dedup_readings_reader_decisions_conflict_and_export() {
    let mut s = stage();
    let odd = json!([1, "<script>x</script> Rust", "Based in Berlin, DE. Or in FR by arrangement. Pays 100 USD per day.", {"rate": "USD 100/day"}]);
    refresh(
        &mut s,
        json!({"greenhouse": jobs(json!([odd, [2, "Other", "Rust", {}]]))}),
    );
    let row = seen(&mut s, json!({"mode": "raw", "min_rate": 1}), &["row_id"])[0][0].clone();
    let get = json!({"mode": "get", "row_id": row});
    let cases = json!({"read": [
        ["a", "country", "DE", "Berlin, DE", null, 1],
        ["A", "country", "DE", "in Berlin, DE", null, 2, "one reader twice"],
        ["b", "country", "DE", "Hamburg, DE", null, 2, "not in the posting"],
        ["", "country", "DE", "Berlin, DE", null, 2, "nobody's"],
        ["b", "country", "DE", "Berlin, DE", "DE", 3],
        ["b", "rate_band", "200 USD per day", "100 USD per day", "DE", 3, "not what the words say"],
    ]});
    for case in cases["read"].as_array().unwrap() {
        let reading = json!({"key": row, "actor": case[0], "kind": case[1], "value": case[2], "quote": case[3]});
        index(&mut s, "import", json!({"readings": [reading]}));
        let now = seen(&mut s, get.clone(), &["fields", "readings"]);
        let kept = now[0][1].as_array().unwrap().len();
        assert_eq!(
            json!([now[0][0]["country"], kept]),
            json!([case[4], case[5]]),
            "{case}"
        );
        assert_eq!(now[0][0]["rate_band"]["min"], 100);
    }

    let stale = s.pins["index"].clone();
    index(
        &mut s,
        "decide",
        json!({"row_id": row, "decision": "Interested", "reason": "near"}),
    );
    let newest = std::mem::replace(&mut s.pins["index"], stale);
    for op in ["decide", "refresh"] {
        let late = json!({"row_id": row, "decision": "rejected"});
        assert_eq!(s.step("index", op, late)["status"], "conflict");
        assert_eq!(s.calls, [json!(["read", "index"])], "nothing is written");
    }
    s.pins["index"] = newest;
    s.ctx["rights"]["query"] = json!(false);
    let forged = json!({"rights": {"query": true}});
    assert_eq!(s.step("index", "query", forged)["status"], "refused");
    assert!(s.calls.is_empty());
    s.ctx["rights"]["query"] = json!(true);

    index(&mut s, "import", json!({"profile": {"terms": ["rust"]}}));
    refresh(&mut s, json!({"greenhouse": jobs(json!([odd]))}));
    let given = index(&mut s, "export", json!({"format": "portable"}));
    assert_eq!(
        (&given["count"], &given["match_count"]),
        (&json!(2), &json!(1)),
        "the closed one is no match"
    );
    assert!(!given["matches"].to_string().contains("fit_reasons"));
    for page in ["markdown", "dashboard"] {
        let page = given[page].as_str().unwrap();
        assert!(!page.contains("<script>"), "{page}");
        for shown in ["&lt;script&gt;x", "100-100 USD/day", "interested"] {
            assert!(page.contains(shown), "{page}");
        }
    }

    let mut again = stage();
    index(&mut again, "import", given["packet"].clone());
    let fields = &["row_id", "fields", "open", "decision", "readings"];
    let [before, after] = [&mut s, &mut again].map(|s| seen(s, json!({"mode": "raw"}), fields));
    assert_eq!(before, after);
    let dissent =
        json!({"key": row, "actor": "c", "kind": "country", "value": "FR", "quote": "Or in FR"});
    index(&mut again, "import", json!({"readings": [dissent]}));
    assert_eq!(seen(&mut again, get, &["/fields/country"]), json!([[null]]));
}
