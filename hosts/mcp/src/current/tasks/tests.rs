//! Task handles issued and consumed via the same MCP protocol as a client.
use crate::door_tests::{Door, current, id_hex as id};
use crate::{OwnKey, Server};
use serde_json::{Value, json};

const TASKS: &str = "io.modelcontextprotocol/tasks";

fn place() -> Value {
    json!({"world":id(0xaa),"facet":"Whole","relationship":{"One":id(0xbb)},"project":"Whole"})
}

fn replies(outputs: Value) -> Value {
    let mut replies = json!({});
    let mut verbs = Vec::new();
    for (verb, output) in outputs.as_object().unwrap() {
        let writes = matches!(
            verb.as_str(),
            "program.run" | "program.stop" | "gpu.order.authorize" | "gpu.order.cancel"
        );
        verbs.push(json!({"name":verb,"granted":true,"writes":writes}));
        replies[verb] = json!({"result":{"answer":"done","output":output,"receipt":{
            "actor":{"kind":"Person","id":id(1)},"verb":verb,"place":place(),
            "proved":"by key","at":1000,"call":"0111",
        }}});
    }
    replies["pack.list_verbs"] = json!({"result":{"answer":"done","output":verbs}});
    replies["setting.read"] =
        json!({"result":{"output":{"value":{"Map":{"mcp":{"Map":{"poll_ms":{"Int":2500}}}}}}}});
    replies
}

fn serve(script: Value) -> (Door, Server) {
    let door = Door::scripted(move |params| {
        let verb = params["verb"].as_str().unwrap();
        script
            .get(verb)
            .cloned()
            .unwrap_or_else(|| json!({"error":{"message":verb}}))
    });
    let mut server = door.at(place());
    server.key = Some(OwnKey::in_memory());
    (door, server)
}

fn run(work: &str) -> Value {
    replies(json!({
        "program.run":{"work":work},
        "program.stop":{"work":work,"receipt":"0111"},
        "program.receipts":[{"work":work,"receipt":"0111","who":id(1),"state":"Running"}],
    }))
}

fn ask(server: &Server, method: &str, params: Value) -> Value {
    let capabilities = json!({"extensions":{TASKS:{}}});
    current(server, method, params, capabilities)
}

fn call(server: &Server, name: &str) -> Value {
    let arguments = json!({"call":"named","args":{"input":"secret"},"view":"whole"});
    let params = json!({"name":name,"arguments":arguments});
    ask(server, "tools/call", params)
}

fn issue(server: &Server, name: &str) -> String {
    let answer = call(server, name);
    let task = answer["result"]["taskId"]
        .as_str()
        .unwrap_or_else(|| panic!("{name}: {answer}"));
    assert_eq!(answer["result"]["resultType"], "complete");
    assert_eq!(ask(server, "tasks/get", json!({"taskId":task})), answer);
    task.to_owned()
}

fn expect_missing(server: &Server, task: &str, case: &str) {
    let reply = ask(server, "tasks/get", json!({"taskId":task}));
    assert_eq!(
        reply["error"],
        json!({"code":-32602,"message":"Task not found"}),
        "{case}: {task}"
    );
}

fn poll_and_cancel(task: &str, script: Value) -> (Door, Value, Value) {
    let (door, server) = serve(script);
    let params = json!({"taskId":task});
    let mut reply = ask(&server, "tasks/get", params.clone());
    assert_eq!(reply["result"]["taskId"], task, "{reply}");
    let text = reply["result"].to_string();
    for hidden in [
        "SECRET",
        "secret",
        "987654321",
        "555555",
        "9999",
        "222,173,190,239",
        &id(0x99),
    ] {
        assert!(!text.contains(hidden), "{hidden} in {text}");
    }
    let cancel = ask(&server, "tasks/cancel", params);
    (door, reply["result"].take(), cancel)
}

#[test]
fn only_verified_writes_become_tasks_and_no_fallback_repeats_the_write() {
    for (name, verb, script) in [
        ("program_run", "program.run", run("work")),
        (
            "gpu_order_authorize",
            "gpu.order.authorize",
            builder(json!("Done")),
        ),
    ] {
        for alias in [name, verb] {
            let (door, server) = serve(script.clone());
            let task = issue(&server, alias);
            let update = ask(
                &server,
                "tasks/update",
                json!({"taskId":task,"inputResponses":{}}),
            );
            assert_eq!(
                update["error"]["message"],
                "task is not awaiting input: unsolicited input rejected"
            );
            let [write]: [Value; 1] = door.calls_to(verb).try_into().unwrap();
            assert_eq!(write["args"], json!({"input":"secret"}));
            assert_eq!(write["place"], place());
        }
        let mut denied = script.clone();
        denied[verb] = json!({"error":{"message":"denied","data":{"word":"grant.missing_power"}}});
        let (door, s) = serve(denied);
        let refusal = call(&s, name);
        assert_eq!(refusal["result"]["isError"], true);
        assert!(refusal["result"].get("taskId").is_none());
        assert_eq!(door.calls_to(verb).len(), 1);
        let invalid = ask(
            &s,
            "tools/call",
            json!({"name":name,"arguments":{"view":"invalid","call":"named"}}),
        );
        assert_eq!(invalid["error"]["code"], -32602);
        assert!(door.calls_to(verb).is_empty());

        let mut no_grant = script.clone();
        let verbs = &mut no_grant["pack.list_verbs"]["result"]["output"];
        for entry in verbs.as_array_mut().unwrap() {
            if entry["writes"] == false {
                entry["granted"] = json!(false);
            }
        }
        let mut wrong_actor = script;
        wrong_actor[verb]["result"]["receipt"]["actor"]["id"] = json!(id(8));
        for ordinary in [no_grant, wrong_actor] {
            // A call that names no receipt gets the fixture's actor: it has no id, end or word.
            let mut expected = ordinary[verb]["result"].clone();
            expected["receipt"] = json!({"actor":expected["receipt"]["actor"]});
            let (door, server) = serve(ordinary);
            let reply = call(&server, name);
            assert_eq!(reply["result"]["structuredContent"], expected);
            assert_eq!(door.calls_to(verb).len(), 1);
        }
    }
}

#[test]
fn task_ids_preserve_arbitrary_work_and_moments() {
    for (work, moment) in [
        ("", 0),
        ("work-1", 1_709_210_096_789),
        ("a.b.c/d:e f", 1),
        (&id(0xab), 951_782_400_000),
        ("unicode-λ-日本", u64::MAX),
    ] {
        let mut script = run(work);
        script["program.run"]["result"]["receipt"]["at"] = json!(moment);
        let (door, server) = serve(script);
        let locator = issue(&server, "program.run");
        assert_eq!(locator.split('.').nth(5).unwrap(), format!("{moment:016x}"));
        assert!(!locator.contains("/tmp/worktree") && !locator.contains("secret"));
        let polls = door.calls_to("program.receipts");
        assert_eq!(polls.len(), 2);
        for p in polls {
            assert_eq!(p["args"], work);
        }
    }
}

#[test]
fn malformed_handles_and_missing_capability_are_rejected_before_lookup() {
    let (_door, server) = serve(run("work"));
    let run = issue(&server, "program.run");
    let (door, server) = serve(builder(json!("Done")));
    let builder = issue(&server, "gpu.order.authorize");
    door.calls();
    for method in ["tasks/get", "tasks/cancel", "tasks/update"] {
        let undeclared = |id: &str| {
            let params = json!({"taskId":id,"inputResponses":{}});
            current(&server, method, params, json!({}))
        };
        let refusal = undeclared("bogus");
        let error = &refusal["error"];
        assert_eq!(error["code"], -32021);
        assert_eq!(
            error["data"]["requiredCapabilities"]["extensions"][TASKS],
            json!({})
        );
        assert!(error["message"].as_str().unwrap().contains(TASKS));
        for task in [&run, &builder] {
            assert_eq!(undeclared(task), refusal);
        }
    }
    for (text, adapter, length) in [(run, "program-run", 7), (builder, "gpu-builder", 5)] {
        let parts: Vec<_> = text.split('.').collect();
        assert_eq!(parts.len(), length);
        assert_eq!(&parts[..2], ["v1", adapter]);
        let reject = |id: String| expect_missing(&server, &id, adapter);
        reject(text.to_uppercase());
        reject(format!("{text}.extra"));
        reject(text.replace(adapter, "program-run-other"));
        for i in 0..length {
            reject(parts[..i].join("."));
            let mut changed = parts.clone();
            let field = parts[i];
            let mut altered = field.to_owned();
            let last = altered.pop().unwrap();
            altered.push(if last == '0' { '1' } else { '0' });
            for replacement in [
                "",
                "zz",
                "a",
                "1234",
                "short",
                "01ab",
                "program-run",
                "gpu-builder",
                &altered,
            ] {
                if replacement != field {
                    changed[i] = replacement;
                    reject(changed.join("."));
                }
            }
        }
    }
    assert!(door.calls().is_empty());
}

#[test]
fn cancelling_a_live_run_rechecks_the_starter_and_receipt_before_stop() {
    let script = run("work");
    let (door, server) = serve(script.clone());
    let task = issue(&server, "program_run");
    let cancel = |s: &Server| ask(s, "tasks/cancel", json!({"taskId":task}));
    door.calls();
    assert_eq!(cancel(&server)["result"], json!({"resultType":"complete"}));
    let [read, write]: [Value; 2] = door.calls().try_into().unwrap();
    assert_eq!(read["place"], place());
    assert_eq!(write["place"], place());
    assert_eq!(read["verb"], "program.receipts");
    assert_eq!(read["args"], "work");
    assert_eq!(write["verb"], "program.stop");
    assert_eq!(write["args"], "0111");
    for field in [
        "/receipt/actor/id",
        "/receipt/place",
        "/receipt/verb",
        "/output/work",
        "/output/receipt",
        "/answer",
    ] {
        let mut wrong = script.clone();
        *wrong["program.stop"]["result"].pointer_mut(field).unwrap() = json!("other");
        let (_door, s) = serve(wrong);
        assert_eq!(cancel(&s)["error"]["code"], -32603, "{field}");
    }
    for (word, code) in [
        ("grant.missing_power", -32602),
        ("program.no_such_run", -32602),
        ("program.not_the_starter", -32602),
        ("gate.no_such_verb", -32602),
        ("gate.send_failed", -32603),
    ] {
        let mut denied = script.clone();
        denied["program.stop"] = json!({"error":{"data":{"word":word},"message":"denied"}});
        let (_door, s) = serve(denied);
        assert_eq!(cancel(&s)["error"]["code"], code, "{word}");
    }
}

fn working(task: &str, message: &str, seconds: &str) -> Value {
    json!({
        "taskId":task,"createdAt":"1970-01-01T00:00:01.000Z",
        "lastUpdatedAt":format!("1970-01-01T00:00:{seconds}Z"),
        "status":"working","statusMessage":message,
        "ttlMs":null,"pollIntervalMs":2500,"resultType":"complete",
    })
}

#[test]
fn program_results_expose_outcomes_without_stdout_or_commands() {
    let (_door, server) = serve(run("work"));
    let task = issue(&server, "program.run");
    assert_eq!(
        ask(&server, "tasks/get", json!({"taskId":task}))["result"],
        working(&task, "program run is running", "01.000")
    );
    for (state, why) in [
        ("Ended", None),
        ("Ended", Some("gate.send_failed")),
        ("Stopped", None),
        ("Cut", None),
    ] {
        let mut script = run("work");
        script["program.receipts"]["result"]["output"][0] = json!({
            "work":"work","receipt":"0111","who":id(1),"state":state,"number":2,"exit":7,
            "not_started":why,"millis":321,"seconds":0,"reads":"exited 7","printed":false,"passed":false,
            "last_lines":["SECRET_STDOUT"],"last_error_lines":["SECRET_STDERR"],"last":"SECRET_LAST",
            "differs":{"line":1,"expected":"ok","printed":"SECRET_DIFF"},
            "worktree":"/secret/path","command":"echo SECRET_CMD"
        });
        let (door, result, cancel) = poll_and_cancel(&task, script);
        assert_eq!(result["lastUpdatedAt"], "1970-01-01T00:00:01.321Z");
        if state == "Ended" && why.is_none() {
            assert_eq!(result["status"], "completed");
            assert_eq!(result["result"]["isError"], true);
            assert_eq!(
                result["result"]["structuredContent"],
                json!({
                    "work":"work","receipt":"0111","number":2,"state":"Ended","exit":7,"millis":321,
                    "seconds":0,"reads":"exited 7","printed":false,"passed":false,"changed":false,
                })
            );
        } else {
            assert_eq!(result["status"], "failed");
            assert_eq!(result["error"]["code"], -32603);
            assert!(result.get("result").is_none());
        }
        assert_eq!(
            cancel["error"],
            json!({
                "code":-32602,"message":"cannot cancel task: program run has already ended"
            })
        );
        assert!(door.calls_to("program.stop").is_empty());
    }

    let mut not_started = run("work");
    not_started["program.receipts"]["result"]["output"][0] = json!({
        "work":"work","receipt":"0111","who":id(1),"number":1,"state":"Ended","exit":null,
        "millis":0,"seconds":0,"reads":"not started","not_started":"gate.send_failed",
        "printed":false,"passed":false,
    });
    let (door, result, cancel) = poll_and_cancel(&task, not_started);
    assert_eq!(result["lastUpdatedAt"], result["createdAt"]);
    assert_eq!(result["status"], "failed");
    assert_eq!(result["error"]["code"], -32603);
    assert!(result.get("result").is_none());
    assert_eq!(
        cancel["error"],
        json!({
            "code":-32602,"message":"cannot cancel task: program run has already ended"
        })
    );
    assert!(door.calls_to("program.stop").is_empty());

    let cut = super::detailed_task(
        &task,
        &super::parse_outcome(&json!({"state":"Cut"}), "work", "0111").unwrap(),
        1_000,
        1_000,
        None,
    );
    assert_eq!(cut["status"], "failed");
    assert_eq!(cut["error"]["code"], -32603);
    assert!(cut.get("result").is_none());
}

fn builder(state: Value) -> Value {
    let target = json!({
        "place":place(),"lead":id(1),"carrier":id(0x12),"room":id(0x13),"request":id(0x14),
        "task":id(0x15),"dispatch":id(0x16),"attempt":null,"grant":id(0x17),
    });
    let order = json!({
        "order":id(3),"state":{"state":state},"cancelled":null,"placements":[],"attempts":[],"outputs":[],
        "row":{"workload":id(0x21),"placed_at":1500,"output_to":id(0x14),"limits":{"machines":[id(0x99)]}},
    });
    replies(json!({
        "gpu.order.authorize":id(2),
        "gpu.order.for_ticket":{"authorised_at":1000,"order":id(3)},
        "gpu.order.bound":{"authorised_by":id(0x31),"order":order,"ticket":{
            "ticket":id(2),"recipient":id(1),"target":target,
            "assignment":{"task":id(0x15),"place":place(),"given":id(0x16),"by":id(1),"to":id(0x12),"attempt":null},
            "need":"SECRET_TICKET_NEED","prompt":"SECRET_BUILDER_PROMPT","budget":987654321,"unit":"secret-credits",
            "model":"secret-model","entry":"secret-entry.sh","order":{"workload":id(0x21),"output_to":id(0x14)},
        }},
        "gpu.result.read":{"order":order,"result":null,"report":null,"unread":false,"costs":[]},
        "gpu.order.cancel":{"order":id(3)},
    }))
}

fn gpu_result(script: &mut Value) -> &mut Value {
    script
        .pointer_mut("/gpu.result.read/result/output")
        .unwrap()
}

fn attempt(script: &mut Value, phase: &str, end: Value) {
    let order = &mut gpu_result(script)["order"];
    order["placements"] = json!([[1,{"machine":id(0x99),"devices":["gpu-secret-0"],"at":2000}]]);
    order["attempts"] = json!([[1,{
        "machine":id(0x99),"phase":phase,"started_at":2500,"end":end,
        "unconfirmed_since":(phase=="Unconfirmed").then_some(4000)
    }]]);
}

fn ended(script: &mut Value, cause: &str, millis: u64, exit: Option<i32>) {
    let end = json!({"cause":cause,"occupied_ms":millis,"exit":exit});
    attempt(script, "Ended", end);
}

fn publish(script: &mut Value, verdict: &str) {
    let target = script["gpu.order.bound"]["result"]["output"]["ticket"]["target"].clone();
    let seen = gpu_result(script);
    seen["result"] = json!({
        "handle":id(0x71),"order":id(3),"target":target,"state":seen["order"]["state"]["state"],
        "verdict":verdict,"costs":seen["costs"],"outputs":seen["order"]["outputs"],"report":id(0x72),
    });
    seen["report"] = json!({
        "id":id(0x72),"order":id(3),"call":"job-end/SECRET_VAULT_CALL/order",
        "args":[0xde,0xad,0xbe,0xef],"status":"Due",
    });
    seen["unread"] = json!(true);
}

fn builder_task(script: &Value) -> String {
    let (_door, server) = serve(script.clone());
    issue(&server, "gpu.order.authorize")
}

fn poll_builder(task: &str, script: Value, live: bool) -> Value {
    let (door, details, cancel) = poll_and_cancel(task, script);
    let calls = door.calls_to("gpu.order.cancel");
    if live {
        assert_eq!(cancel["result"], json!({"resultType":"complete"}));
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0]["args"], json!({"order":id(3),"why":"gpu.stopped"}));
        assert_eq!(calls[0]["place"], place());
    } else {
        assert_eq!(cancel["error"]["code"], -32602);
        assert!(calls.is_empty());
    }
    details
}

#[test]
fn builder_progress_discloses_only_status_and_cancels_only_live_orders() {
    let placed = json!({"Placed":{"n":1}});
    let mut ticket = builder(placed.clone());
    ticket["gpu.order.for_ticket"]["result"]["output"]["order"] = Value::Null;
    let task = builder_task(&ticket);
    let check = |script, live, message: &str, seconds: &str| {
        let view = poll_builder(&task, script, live);
        assert_eq!(view, working(&task, message, seconds));
    };
    check(
        ticket,
        false,
        "builder ticket authorized; awaiting placement",
        "01.000",
    );
    let open = builder(json!({"Open":{"blocked":[]}}));
    check(open, true, "builder order is open", "01.500");
    for (word, at) in [("gpu.device_busy", "01.500"), ("gpu.cap_full", "02.000")] {
        let mut stalled = builder(json!({"Open":{"blocked":[{"word":word,"machine":id(0x99)}]}}));
        if word == "gpu.cap_full" {
            let order = &mut gpu_result(&mut stalled)["order"];
            order["state"]["state"] = placed.clone();
            order["placements"] =
                json!([[1,{"machine":id(0x99),"devices":["gpu-secret-0"],"at":2000}]]);
        }
        check(stalled, true, "builder order is stalled", at);
    }
    let mut no_attempt = builder(placed.clone());
    gpu_result(&mut no_attempt)["order"]["placements"] = json!([[1,{"at":2000}]]);
    check(no_attempt, true, "builder order is placed", "02.000");
    for (phase, message, started, stopped) in [
        (
            "Asked",
            "builder order attempt requested",
            "02.500",
            "03.000",
        ),
        ("Running", "builder order is running", "02.500", "03.000"),
        ("Stopping", "builder order is stopping", "02.500", "03.000"),
        (
            "Unconfirmed",
            "builder order attempt is unconfirmed",
            "04.000",
            "04.000",
        ),
    ] {
        let mut script = builder(placed.clone());
        attempt(&mut script, phase, Value::Null);
        check(script.clone(), true, message, started);
        gpu_result(&mut script)["order"]["cancelled"] = json!({"why":"gpu.stopped","at":3000});
        check(script, true, "builder order stop requested", stopped);
    }
    for (state, exit, costs) in [
        (json!("Done"), 0, json!([{"seconds":77,"cash":9999}])),
        (json!({"GivenUp":{"why":"gpu.exited"}}), 7, json!([])),
    ] {
        let mut script = builder(state);
        gpu_result(&mut script)["costs"] = costs;
        ended(&mut script, "gpu.exited", 500, Some(exit));
        check(
            script,
            false,
            "builder order awaiting result publication",
            "02.500",
        );
    }
}

#[test]
fn builder_failure_and_cancellation_never_invent_tool_results() {
    let mut cancelled = builder(json!("Cancelled"));
    gpu_result(&mut cancelled)["order"]["cancelled"] = json!({"why":"gpu.stopped","at":4500});
    let task = builder_task(&cancelled);
    let mut published = cancelled.clone();
    publish(&mut published, "gpu.cancelled");
    for script in [cancelled, published] {
        let view = poll_builder(&task, script, false);
        assert_eq!(view["status"], "cancelled");
        assert_eq!(
            view["statusMessage"],
            "builder order cancelled (gpu.stopped)"
        );
        assert_eq!(view["lastUpdatedAt"], "1970-01-01T00:00:04.500Z");
        assert!(view.get("error").is_none() && view.get("result").is_none());
    }
    for why in ["gpu.no_machine", "gpu.wait_over"] {
        let mut script = builder(json!({"GivenUp":{"why":why}}));
        if why == "gpu.wait_over" {
            ended(&mut script, "gpu.lost", 50, None);
        }
        let view = poll_builder(&task, script, false);
        assert_eq!(view["status"], "failed");
        assert_eq!(view["error"]["code"], -32603);
        assert_eq!(
            view["error"]["message"],
            format!("builder order failed without result ({why})")
        );
        assert!(view.get("result").is_none());
    }
}

#[test]
fn published_builder_results_keep_safe_output_metadata_and_omit_private_costs() {
    let mut script = builder(json!({"GivenUp":{"why":"gpu.exited"}}));
    ended(&mut script, "gpu.exited", 4200, Some(3));
    let seen = gpu_result(&mut script);
    seen["costs"] = json!([{"seconds":42,"cash":555555,"observed":{"machine":id(0x99),"worker_model":"SECRET_WORKER_MODEL"}}]);
    seen["order"]["outputs"] = json!([[1,"partial.log",{"hash":vec![0xabu8;32],"bytes":42,"declared":true,"refused":null}]]);
    publish(&mut script, "gpu.exited");
    let task = builder_task(&script);
    let view = poll_builder(&task, script, false);
    assert_eq!(view["status"], "completed");
    assert_eq!(view["lastUpdatedAt"], "1970-01-01T00:00:02.500Z");
    assert!(view.get("error").is_none());
    assert_eq!(view["result"]["isError"], true);
    assert_eq!(
        view["result"]["structuredContent"],
        json!({
            "ticket":id(2),"order":id(3),"result":id(0x71),"report":id(0x72),
            "state":"GivenUp","why":"gpu.exited","verdict":"gpu.exited","passed":false,
            "partial":true,"exit":3,"delivery":"due","unread":true,
            "outputs":[{"attempt":1,"name":"partial.log","hash":"ab".repeat(32),"bytes":42,"declared":true}],
        })
    );
}

#[test]
fn incomplete_or_mismatched_builder_publication_is_indistinguishable_from_a_missing_task() {
    let mut script = builder(json!("Done"));
    publish(&mut script, "PASS");
    let task = builder_task(&script);
    let reject = |path: &str, value| {
        let mut wrong = script.clone();
        *wrong.pointer_mut(path).unwrap() = value;
        let (_door, s) = serve(wrong);
        expect_missing(&s, &task, path);
    };
    for field in [
        "ticket/ticket",
        "order/order",
        "ticket/target/place/world",
        "ticket/target/lead",
        "ticket/recipient",
        "ticket/assignment/given",
        "order/row/output_to",
        "ticket/order/workload",
    ] {
        reject(
            &format!("/gpu.order.bound/result/output/{field}"),
            json!(id(9)),
        );
    }
    reject("/gpu.result.read/result/output/report", Value::Null);
    for field in [
        "output/report/id",
        "output/result/target/lead",
        "receipt/actor/id",
    ] {
        reject(&format!("/gpu.result.read/result/{field}"), json!(id(9)));
    }
}
