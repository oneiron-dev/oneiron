//! What the JavaScript fence tells Code Mode, on an error and at each import.

#[path = "node_suite_e/code_run_answers.rs"]
mod code_run_answers;

use core_base::register::Name;
use core_pack_api::runner::{GuestStep, ImportAnswer, InProgramGuest};
use host_node::fenced_code::GUEST_TRAPPED;
use proofs_host::javascript::guest;

fn trapped(mut js: Box<dyn InProgramGuest>, answer: Option<ImportAnswer>) -> String {
    assert_eq!(
        js.step(answer, &mut 0),
        GuestStep::Trapped {
            word: GUEST_TRAPPED
        }
    );
    String::from_utf8(js.trap_text().unwrap().into_bytes()).unwrap()
}

#[test]
fn uncaught_type_error_reports_name_message_and_line() {
    let js = guest("const x = 1;\n\nthrow new TypeError('bad input');");
    let text = trapped(js, None);
    let column = text
        .strip_prefix("TypeError: bad input (at line 3:")
        .and_then(|s| s.strip_suffix(')'))
        .and_then(|s| s.parse::<usize>().ok());
    assert!(column.is_some_and(|n| n > 0), "{text}");
}

#[test]
fn uncaught_denied_verb_reports_verb_name_and_refusal_word() {
    for call in [
        "await __callVerb('notes.archive', {});",
        "await oneiron.notes.archive({});",
    ] {
        let mut js = guest(call);
        assert_eq!(
            js.step(None, &mut 0),
            GuestStep::Import {
                import: Name::new("notes.archive"),
                args: b"{}".to_vec()
            }
        );
        let refused = ImportAnswer::Refused {
            word: Name::new("grant.missing_power"),
        };
        let text = trapped(js, Some(refused));
        assert!(
            text.starts_with(
                "Denied(grant.missing_power) on verb notes.archive: grant.missing_power (at line 1:"
            ),
            "{call}: {text}"
        );
    }
}

#[test]
fn syntax_error_reports_actionable_diagnostic_text() {
    let text = trapped(guest("const ok = 1;\nconst bad = ;"), None);
    let message = text.strip_prefix("SyntaxError: ").unwrap_or_default();
    assert!(
        message
            .split_once(" (at line 2:")
            .is_some_and(|(why, _)| !why.is_empty()),
        "{text}"
    );
}

#[test]
fn long_error_keeps_its_location_and_whole_utf8_characters() {
    let text = trapped(guest("throw new Error('雪'.repeat(30000));"), None);
    assert!(text.len() <= 64 * 1024);
    assert!(text.contains("雪… (at line 1:"));
}

#[test]
fn pages_sdk_facade_forwards_verbs_through_gate_call_verb() {
    let mut js = guest(
        r#"
        const calls = [pages.create, pages.revise, pages.preview, pages.publish,
            pages.comments, pages.data.set, pages.data.get, pages.data.list,
            pages.broadcast, pages.presence];
        let n = 0;
        for (const call of calls) n = await call({n});
        finish(Object.isFrozen(pages) && Object.isFrozen(pages.data) && n);
        "#,
    );
    let mut answer = None;
    for (n, verb) in [
        "artifacts.upload",
        "artifacts.revise",
        "artifacts.page.read",
        "artifacts.publish",
        "artifacts.threads",
        "artifacts.data.set",
        "artifacts.data.get",
        "artifacts.data.list",
        "artifacts.broadcast",
        "artifacts.presence",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            js.step(answer, &mut 0),
            GuestStep::Import {
                import: Name::new(verb),
                args: format!(r#"{{"n":{n}}}"#).into_bytes(),
            }
        );
        answer = Some(ImportAnswer::Answered {
            output: (n + 1).to_string().into_bytes(),
        });
    }
    assert_eq!(
        js.step(answer, &mut 0),
        GuestStep::Done {
            output: b"10".to_vec()
        }
    );
}

#[test]
fn verb_with_top_level_var_pages_parses_and_runs_cleanly() {
    let fence = proofs_host::javascript::fence(core_machine::CODE_GUEST_BUDGET_DEFAULT as u64);
    let load = |name, source: &[u8]| {
        // The Gate's sandboxed_input frame: pack tag, verb name, arguments.
        let input = postcard::to_allocvec(&(0xff_u8, Name::new(name), b"".as_slice())).unwrap();
        fence.load(source, &input, &mut 0).unwrap()
    };

    // The loader takes output from finish, not the verb's return value.
    let source = b"finish(verb); var pages = 42; return pages;";
    let mut local = load("example.local", source);
    assert_eq!(
        local.step(None, &mut 0),
        GuestStep::Done {
            output: b"example.local".to_vec()
        }
    );

    let mut sdk = load("example.sdk", b"finish(await pages.preview({}));");
    assert_eq!(
        sdk.step(None, &mut 0),
        GuestStep::Import {
            import: Name::new("artifacts.page.read"),
            args: b"{}".to_vec()
        }
    );
    let answer = ImportAnswer::Answered {
        output: b"42".to_vec(),
    };
    assert_eq!(
        sdk.step(Some(answer), &mut 0),
        GuestStep::Done {
            output: b"42".to_vec()
        }
    );
}

#[test]
fn cm3_fenced_js_eight_mib_bytes_roundtrip_via_handles_and_enforces_cap() {
    use core_gate_bodies::core_body::part_b::replica::{EXPORT, IMPORT, ImportArgs};
    use ring::digest::{SHA256, digest};

    // Use the laboratory's real core forms: files are Vec<u8> fields and
    // the archive is a raw byte answer. Neither import executes a body.
    let mut js = guest(
        r#"
        const size = 8 << 20;
        let data = new Uint8Array(size);
        data[0] = 65;
        data[size - 1] = 255;
        const sent = await store(data, "file");
        data = null;
        await oneiron.replica.import({files:{large:sent, tiny:new Uint8Array([0, 128, 255])}});
        const got = await oneiron.replica.export(null);
        const checks = [];
        let n = 0, first, last;
        for await (const part of chunks(got, {bytes:2 << 20, limit:2})) {
            n += part.bytes;
            checks.push(part.sha256);
            first ??= part;
            last = part;
        }
        const head = await first.slice({bytes:[0, 2]});
        const tail = await slice(last, {bytes:[last.bytes-2]});
        const back = await fromBase64(await toBase64(first));
        const decoder = new TextDecoder(), encoder = new TextEncoder();
        const encoded = await encoder.encode(await decoder.decode(back));
        const roundtrip = await chunks(encoded, {bytes:first.bytes}).page();
        const base64 = await toBase64(await encoder.encode("雪🌱"));
        const text = await decoder.decode(await fromBase64(base64));
        const note = await store("a雪a雪", "note");
        const hit = await search("note", "雪", {limit:1});
        const more = await note.search("雪", {cursor:hit.next});
        let error = "", count = 0;
        try {
            while (count < 7) {
                await store(new Uint8Array(2 << 20));
                count++;
            }
        } catch (e) { error = String(e); }
        finish({handle:sent.handle, size:got.bytes, n, checks, head:head.bytes, tail:tail.bytes,
            back:roundtrip.chunks[0].sha256, text, found:more.matches[0].start, count, error});
    "#,
    );
    let GuestStep::Import { import, args } = js.step(None, &mut 0) else {
        panic!("upload failed: {:?}", js.trap_text());
    };
    assert_eq!(import, IMPORT);
    let mut files = postcard::from_bytes::<ImportArgs>(&args).unwrap().files;
    assert_eq!(files["tiny"], [0, 128, 255]);
    let data = files.remove("large").unwrap();
    let mut expected = vec![0; 8 << 20];
    expected[0] = 65;
    *expected.last_mut().unwrap() = 255;
    assert_eq!(data.len(), expected.len());
    assert!(data == expected);
    let checks: Vec<_> = expected
        .chunks(2 << 20)
        .map(|chunk| core_base::hex::encode(digest(&SHA256, chunk).as_ref()))
        .collect();
    let ack = ImportAnswer::Answered { output: Vec::new() };
    assert_eq!(
        js.step(Some(ack), &mut 0),
        GuestStep::Import {
            import: EXPORT,
            args: Vec::new()
        }
    );
    let answer = ImportAnswer::Answered { output: data };
    let result = js.step(Some(answer), &mut 0);
    let GuestStep::Done { output } = result else {
        panic!("{result:?}: {:?}", js.trap_text());
    };
    let r: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(r["size"], expected.len());
    assert_eq!(r["n"], expected.len());
    assert_eq!(r["checks"], serde_json::json!(checks));
    assert_eq!(r["head"], serde_json::json!([65, 0]));
    assert_eq!(r["tail"], serde_json::json!([0, 255]));
    assert_eq!(r["back"], checks[0]);
    assert_eq!(r["text"], "雪🌱");
    assert_eq!(r["found"], 5);
    assert_eq!(r["count"], 5, "{r}");
    assert!(r["error"].as_str().unwrap().contains("32 MiB"), "{r}");
    let fresh = guest(&format!(
        "await store('other'); await slice({});",
        r["handle"]
    ));
    assert!(trapped(fresh, None).contains("unknown byte handle"));
}

#[test]
fn cm3_fenced_js_deep_recursion_is_catchable_and_traps_always_have_text() {
    let mut js = guest(
        r#"
        function recurse(i) { return i === 2000 ? i : 1 + recurse(i + 1); }
        try {
            recurse(0);
        } catch (e) {
            finish(String(e));
        }
    "#,
    );
    assert_eq!(
        js.step(None, &mut 0),
        GuestStep::Done {
            output: b"InternalError: stack overflow".to_vec()
        }
    );

    let text = trapped(guest(&" ".repeat((1 << 20) + 1)), None);
    assert!(text.contains("oversize guest source"), "{text}");
    let expired = guest("for (;;) {}");
    let text = core_pack_api::runner::with_run_deadline(0, || trapped(expired, None));
    assert!(text.contains("deadline"), "{text}");

    // A JSON string (not a byte array) larger than linear memory fails
    // in the Wasmtime bridge, outside the loader's JavaScript catch.
    let mut js = guest("await oneiron.example.text({});");
    assert!(matches!(js.step(None, &mut 0), GuestStep::Import { .. }));
    let mut output = vec![b'x'; 33 << 20];
    output[0] = b'"';
    *output.last_mut().unwrap() = b'"';
    let text = trapped(js, Some(ImportAnswer::Answered { output }));
    assert!(text.contains("memory"), "{text}");
    assert!(!text.contains(char::is_control));
    assert!(text.len() <= 64 * 1024);
}

#[test]
fn cm3_fenced_js_deep_oneiron_proxy_and_consistent_id_view() {
    use host_node::fenced_js::QuickJs;
    use std::sync::Arc;

    // Supply a distinguishable model projection at the fence's public seam.
    let fence = QuickJs::fence(Arc::default(), Arc::new(|_, _| Some("m1".into())));
    for (view, expected) in [(r#", "model""#, "m1"), ("", "whole")] {
        let code = r#"const post = async (x) => globalThis.__callVerb("talk.turn.post", xVIEW);
            var __codeModePreamble = 2; await (async () => {
                for (const p of [oneiron, oneiron.talk.turn, oneiron.talk.turn.post]) {
                    for (const k of ["then", "toJSON", "toString", "valueOf", "constructor",
                        "prototype", Symbol.iterator])
                        if (p[k] !== undefined) throw Error("protocol probe");
                }
                finish([await oneiron.talk.turn.post({}), await pages.preview({}),
                    await __callVerb("talk.turn.post", {}), await post({}),
                    await oneiron.call("talk.turn.post", {}, "whole"),
                    await pages.preview({}, "model"),
                    await __callVerb("talk.turn.post", {}, "whole")]);
            })();"#
            .replace("VIEW", view);
        let mut fuel = core_machine::CODE_GUEST_BUDGET_DEFAULT as u64;
        let mut js = fence.load(code.as_bytes(), b"", &mut fuel).unwrap();
        let mut answer = None;
        let post = "talk.turn.post";
        let page = "artifacts.page.read";
        for verb in [post, page, post, post, post, page, post] {
            assert_eq!(
                js.step(answer, &mut fuel),
                GuestStep::Import {
                    import: Name::new(verb),
                    args: b"{}".to_vec()
                }
            );
            answer = Some(ImportAnswer::Answered {
                output: br#""whole""#.to_vec(),
            });
        }
        let ids = [
            expected, expected, expected, expected, "whole", "m1", "whole",
        ];
        assert_eq!(
            js.step(answer, &mut fuel),
            GuestStep::Done {
                output: serde_json::to_vec(&ids).unwrap()
            }
        );
    }
}

#[test]
fn cm3_fix_hold_callback_map_preserves_model_view_and_explicit_overrides() {
    use host_node::fenced_js::QuickJs;
    use std::sync::Arc;

    let fence = QuickJs::fence(Arc::default(), Arc::new(|_, _| Some("m1".into())));
    let run_case = |code: &str, expected_verbs: &[&'static str]| -> serde_json::Value {
        let mut fuel = core_machine::CODE_GUEST_BUDGET_DEFAULT as u64;
        let mut js = fence.load(code.as_bytes(), b"", &mut fuel).unwrap();
        let mut answer = None;
        for &verb in expected_verbs {
            match js.step(answer, &mut fuel) {
                GuestStep::Import { import, .. } => assert_eq!(import, Name::new(verb)),
                other => panic!(
                    "expected import {verb}, got {other:?}: {:?}",
                    js.trap_text()
                ),
            }
            answer = Some(ImportAnswer::Answered {
                output: br#""whole""#.to_vec(),
            });
        }
        match js.step(answer, &mut fuel) {
            GuestStep::Done { output } => serde_json::from_slice(&output).unwrap(),
            other => panic!("expected done, got {other:?}: {:?}", js.trap_text()),
        }
    };

    let find = "notes.find";
    let page = "artifacts.page.read";

    // model_ids: true run — Array.prototype.map passes numeric indices (0, 1) as the second
    // argument `view`; non-view values must fall back to `__defaultView` ("model"), while
    // explicit "whole" and "model" overrides stay honored.
    let model_run = r#"const find = async (x) => globalThis.__callVerb("notes.find", x, "model");
        var __codeModePreamble = 2; await (async () => {
            const items = [{words: "a"}, {words: "b"}];
            const direct = await oneiron.notes.find({words: "a"});
            const mappedProxy = await Promise.all(items.map(oneiron.notes.find));
            const mappedPages = await Promise.all(items.map(pages.preview));
            const fallbackNonViews = [
                await oneiron.notes.find({words: "a"}, 0),
                await oneiron.notes.find({words: "a"}, null),
                await oneiron.notes.find({words: "a"}, {}),
                await oneiron.notes.find({words: "a"}, "other"),
            ];
            const explicitWhole = [
                await oneiron.notes.find({words: "a"}, "whole"),
                await pages.preview({words: "a"}, "whole"),
                await oneiron.call("notes.find", {words: "a"}, "whole"),
            ];
            const explicitModel = await oneiron.notes.find({words: "a"}, "model");
            finish({
                direct, mappedProxy, mappedPages, fallbackNonViews, explicitWhole, explicitModel,
            });
        })();"#;
    let model_result = run_case(
        model_run,
        &[
            find, find, find, page, page, find, find, find, find, find, page, find, find,
        ],
    );
    assert_eq!(model_result["direct"], "m1");
    assert_eq!(model_result["mappedProxy"], serde_json::json!(["m1", "m1"]));
    assert_eq!(model_result["mappedPages"], serde_json::json!(["m1", "m1"]));
    assert_eq!(
        model_result["fallbackNonViews"],
        serde_json::json!(["m1", "m1", "m1", "m1"])
    );
    assert_eq!(
        model_result["explicitWhole"],
        serde_json::json!(["whole", "whole", "whole"])
    );
    assert_eq!(model_result["explicitModel"], "m1");

    // model_ids: false (whole) run — map callbacks and invalid views stay "whole",
    // while explicit "model" override returns short model IDs.
    let whole_run = r#"const find = async (x) => globalThis.__callVerb("notes.find", x);
        var __codeModePreamble = 2; await (async () => {
            const items = [{words: "a"}, {words: "b"}];
            const mappedProxy = await Promise.all(items.map(oneiron.notes.find));
            const fallbackOther = await oneiron.notes.find({words: "a"}, "other");
            const explicitModel = [
                await oneiron.notes.find({words: "a"}, "model"),
                await pages.preview({words: "a"}, "model"),
                await oneiron.call("notes.find", {words: "a"}, "model"),
            ];
            finish({mappedProxy, fallbackOther, explicitModel});
        })();"#;
    let whole_result = run_case(whole_run, &[find, find, find, find, page, find]);
    assert_eq!(
        whole_result["mappedProxy"],
        serde_json::json!(["whole", "whole"])
    );
    assert_eq!(whole_result["fallbackOther"], "whole");
    assert_eq!(
        whole_result["explicitModel"],
        serde_json::json!(["m1", "m1", "m1"])
    );
}

#[test]
fn cm3_fix_hold_all_recursion_forms_are_catchable_and_recover() {
    let mut js = guest(
        r#"
        function catchOverflow(fn) {
            try {
                fn();
                return "no-throw";
            } catch (e) {
                return `${e.name}: ${e.message}`;
            }
        }
        // 1. Direct self-recursion
        function direct(n) { return 1 + direct(n + 1); }
        // 2. Object method and class method recursion
        const obj = { f(n) { return 1 + obj.f(n + 1); } };
        class Walker { walk(n) { return 1 + this.walk(n + 1); } }
        // 3. Mutual recursion (concise arrow bodies)
        const a = n => b(n + 1), b = n => a(n + 1);
        // 4. Post-declaration assigned function
        let assigned;
        assigned = n => 1 + assigned(n + 1);
        // Nested concise arrows and bounded recursion after catching overflows
        const add = x => y => x + y;
        function sum(n) { return n <= 0 ? 0 : n + sum(n - 1); }

        const results = {
            direct: catchOverflow(() => direct(0)),
            method: catchOverflow(() => obj.f(0)),
            classMethod: catchOverflow(() => new Walker().walk(0)),
            mutual: catchOverflow(() => a(0)),
            assigned: catchOverflow(() => assigned(0)),
            recoveredSum: sum(200),
            nestedArrow: add(19)(23),
        };
        finish(results);
        "#,
    );
    let GuestStep::Done { output } = js.step(None, &mut 0) else {
        panic!("recursion test failed: {:?}", js.trap_text());
    };
    let r: serde_json::Value = serde_json::from_slice(&output).unwrap();
    for form in ["direct", "method", "classMethod", "mutual", "assigned"] {
        assert_eq!(
            r[form], "InternalError: stack overflow",
            "form {form} failed: {r}"
        );
    }
    assert_eq!(r["recoveredSum"], 20100, "{r}");
    assert_eq!(r["nestedArrow"], 42, "{r}");

    // TypeScript typed class method recursion is caught cleanly after TS stripping.
    let mut ts = guest(
        r#"
        class TypedWalker {
            walk(n: number): number { return 1 + this.walk(n + 1); }
        }
        try {
            new TypedWalker().walk(0);
            finish("no-throw");
        } catch (e) {
            finish(String(e));
        }
        "#,
    );
    assert_eq!(
        ts.step(None, &mut 0),
        GuestStep::Done {
            output: b"InternalError: stack overflow".to_vec()
        }
    );

    // Line numbers in thrown errors and stack traces remain accurate (zero added newlines).
    let thrown = trapped(
        guest(concat!(
            "function helper(n) {\n",
            "    return n > 0 ? helper(n - 1) : 0;\n",
            "}\n",
            "const inc = x => x + 1;\n",
            "class Box {\n",
            "    boom() {\n",
            "        throw new RangeError('exact line');\n",
            "    }\n",
            "}\n",
            "helper(inc(1));\n",
            "new Box().boom();",
        )),
        None,
    );
    assert!(
        thrown.starts_with("RangeError: exact line (at line 7:"),
        "{thrown}"
    );
}
