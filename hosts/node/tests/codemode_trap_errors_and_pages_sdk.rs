//! What the JavaScript fence tells Code Mode, on an error and at each import.

#[path = "node_suite_e/code_run_answers.rs"]
mod code_run_answers;
#[path = "checker/diagnostics.rs"]
mod diagnostics;

use core_base::register::Name;
use core_pack_api::runner::{GuestStep, ImportAnswer, InProgramGuest};
use host_node::fenced_code::GUEST_TRAPPED;
use proofs_host::javascript::guest;
use proofs_host::program::with;
use serde_json::{Value, json};

const FUEL: u64 = core_machine::CODE_GUEST_BUDGET_DEFAULT as u64;

#[track_caller]
fn imported(step: GuestStep, verb: Name) -> Vec<u8> {
    let GuestStep::Import { import, args } = step else {
        panic!("expected {verb:?}, got {step:?}");
    };
    assert_eq!(import, verb);
    args
}

#[track_caller]
fn finished(step: GuestStep) -> Vec<u8> {
    let GuestStep::Done { output } = step else {
        panic!("expected completion, got {step:?}");
    };
    output
}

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
            imported(js.step(None, &mut 0), Name::new("notes.archive")),
            b"{}"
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
    assert!(
        text.strip_prefix("SyntaxError: ")
            .and_then(|message| message.split_once(" (at line 2:"))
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
        let args = imported(js.step(answer, &mut 0), Name::new(verb));
        assert_eq!(args, format!(r#"{{"n":{n}}}"#).as_bytes());
        answer = Some(ImportAnswer::Answered {
            output: (n + 1).to_string().into_bytes(),
        });
    }
    assert_eq!(finished(js.step(answer, &mut 0)), b"10");
}

#[test]
fn verb_with_top_level_var_pages_parses_and_runs_cleanly() {
    let fence = proofs_host::javascript::fence(FUEL);
    let load = |name, source: &[u8]| {
        // The Gate's sandboxed_input frame: pack tag, verb name, arguments.
        let input = postcard::to_allocvec(&(0xff_u8, Name::new(name), b"".as_slice())).unwrap();
        fence.load(source, &input, &mut 0).unwrap()
    };

    // The loader takes output from finish, not the verb's return value.
    let source = b"finish(verb); var pages = 42; return pages;";
    let mut local = load("example.local", source);
    assert_eq!(finished(local.step(None, &mut 0)), b"example.local");

    let mut sdk = load("example.sdk", b"finish(await pages.preview({}));");
    let args = imported(sdk.step(None, &mut 0), Name::new("artifacts.page.read"));
    assert_eq!(args, b"{}");
    let answer = ImportAnswer::Answered {
        output: b"42".to_vec(),
    };
    assert_eq!(finished(sdk.step(Some(answer), &mut 0)), b"42");
}

// 318492 bytes reproduces the original failure at default fuel.
#[track_caller]
fn single_call<T: serde::de::DeserializeOwned>(code: &str, verb: &'static str, output: Value) -> T {
    let mut js = guest(code);
    let args = imported(js.step(None, &mut 0), Name::new(verb));
    let answer = ImportAnswer::Answered {
        output: serde_json::to_vec(&output).unwrap(),
    };
    assert_eq!(finished(js.step(Some(answer), &mut 0)), b"true");
    serde_json::from_slice(&args).unwrap()
}

#[test]
fn large_artifact_uploads_reach_the_gate_once_with_the_original_bytes() {
    use base64::{Engine, engine::general_purpose::STANDARD};

    use pack_artifacts::forms::Upload;

    const SIZE: usize = 318_492;
    let cycle: Vec<u8> = (0..=255).collect();
    let file: Vec<u8> = cycle.iter().copied().cycle().take(SIZE).collect();
    let inline = format!("await fromBase64('{}')", STANDARD.encode(file));
    let upload = "oneiron.artifacts.upload";
    for (call, source, size, pattern) in [
        (upload, "new Uint8Array(318492).fill(255)", SIZE, &[255][..]),
        (
            upload,
            "Array.from({length:318492}, (_, i) => i & 255)",
            SIZE,
            cycle.as_slice(),
        ),
        (upload, inline.as_str(), SIZE, &cycle),
        (
            "pages.create",
            "new Uint8Array((4 << 20) + 2).fill(128).subarray(1, -1)",
            4 << 20,
            &[128],
        ),
        (upload, "new Array(1048577).fill(247)", 1_048_577, &[247]),
        (
            "pages.create",
            "await fromBase64(await store('AP+A'.repeat(1 << 20)))",
            3 << 20,
            &[0, 255, 128],
        ),
    ] {
        let code = format!(
            r#"const bytes = {source};
            const file = Object.freeze({{
                name:'file.bin', media_type:'application/octet-stream', bytes
            }});
            const result = await {call}(file);
            finish(result.version === 1 && file.bytes === bytes);"#
        );
        let args: Upload = single_call(&code, "artifacts.upload", json!({"version":1}));
        assert!(args.file.is_none() && args.made_from.is_none() && args.fork_from.is_none());
        assert_eq!(args.name, "file.bin");
        assert_eq!(args.media_type, "application/octet-stream");
        assert_eq!(args.bytes.len(), size, "{call}");
        assert!(
            args.bytes
                .iter()
                .zip(pattern.iter().cycle())
                .all(|(n, b)| n == b)
        );
    }
}

/// Base64 stays the form's string, however large and whatever card holds it. A card that is no byte handle, and a
/// field of the same name in another verb, are left as the program wrote them.
#[test]
fn large_base64_reaches_the_form_as_text() {
    use base64::{Engine, engine::general_purpose::STANDARD};

    let (result, calls) = ran(
        r#"const bytes = new Uint8Array(1_200_000);
        for (let i = 0;
            i < 256; i++) bytes[i] = i * 7;
        for (let at = 256;
            at < bytes.length; at *= 2) bytes.copyWithin(at, 0, at);
        const card = await toBase64(bytes);
        const text = "AP+A".repeat(1 << 19);
        const file = Object.freeze({name:"file.bin", bytes_b64:text});
        await pages.create(file);
        await oneiron.artifacts.upload({name:"card", bytes_b64:card});
        await oneiron.artifacts.upload_chunk({offset:0, bytes_b64:text});
        let decodedOffset = 0;
        for await (const part of chunks(card, {bytes:800_000})) {
            await oneiron.artifacts.upload_chunk({offset:decodedOffset, bytes_b64:part});
            decodedOffset += (part.bytes / 4) * 3;
        }
        await oneiron.artifacts.upload_chunk({bytes_b64:"AP+A", finish:true});
        await oneiron.artifacts.upload_chunk({bytes_b64:null, cancel:true});
        await oneiron.example.keep({bytes_b64:{handle:"row"}});
        finish(file.bytes_b64 === text);"#,
        |_, _| json!(null),
    );
    assert_eq!(result, Ok(json!(true)));
    let text = "AP+A".repeat(1 << 19);
    let bytes: Vec<u8> = (0..1_200_000_u32).map(|i| (i * 7) as u8).collect();
    let card = STANDARD.encode(bytes);
    let sent = |n: usize| calls[n].1["bytes_b64"].as_str().unwrap();
    assert!(calls[0].0 == "artifacts.upload" && sent(0) == text);
    assert!(calls[1].0 == "artifacts.upload" && sent(1) == card);
    assert!(calls[2].0 == "artifacts.upload_chunk" && sent(2) == text);
    assert!(calls[3].0 == "artifacts.upload_chunk" && sent(3) == &card[..800_000]);
    assert!(calls[4].0 == "artifacts.upload_chunk" && sent(4) == &card[800_000..]);
    assert_eq!(calls[4].1["offset"], 600_000);
    assert_eq!(calls[5].1, json!({"bytes_b64": "AP+A", "finish": true}));
    assert_eq!(calls[6].1, json!({"bytes_b64": null, "cancel": true}));
    assert_eq!(calls[7].1, json!({"bytes_b64": {"handle": "row"}}));
    assert_eq!(calls.len(), 8);
}

#[test]
fn large_upload_chunks_reach_the_gate_with_the_original_bytes() {
    let (result, calls) = ran(
        r#"const bytes = new Uint8Array(1_200_000);
        for (let i = 0;
            i < 256; i++) bytes[i] = i * 7;
        for (let at = 256;
            at < bytes.length; at *= 2) bytes.copyWithin(at, 0, at);
        const send = (offset, bytes) => oneiron.artifacts.upload_chunk({offset, bytes});
        await send(0, bytes);
        await send(1, Array.from(bytes.subarray(0, 200 << 10)));
        await send(2, new Array(bytes.length).fill(247));
        for await (const part of chunks(await store(bytes), {bytes:700_000}))
            await send(part.start, part);
        finish(true);"#,
        |_, _| json!(null),
    );
    assert_eq!(result, Ok(json!(true)));
    let bytes: Vec<u8> = (0..1_200_000_u32).map(|i| (i * 7) as u8).collect();
    let (first, second) = bytes.split_at(700_000);
    let expected = [
        (0, &bytes[..]),
        (1, &bytes[..200 << 10]),
        (2, &[247; 1_200_000]),
        (0, first),
        (700_000, second),
    ];
    assert_eq!(calls.len(), expected.len());
    for ((verb, args), (offset, bytes)) in calls.iter().zip(expected) {
        assert_eq!(verb, "artifacts.upload_chunk");
        assert_eq!(args["offset"], offset);
        let sent = args["bytes"].as_array().unwrap();
        assert!(sent.len() == bytes.len() && sent.iter().zip(bytes).all(|(n, b)| n == b));
    }
}

#[test]
fn streaming_a_byte_array_never_truncates_invalid_entries() {
    for entry in ["256", "-1", "1.5", "'5'", "null", "undefined", "NaN"] {
        let js = guest(&format!(
            "const bytes = new Array(318492).fill(0);
            bytes[123] = {entry};
            await pages.create({{bytes}});"
        ));
        let text = trapped(js, None);
        assert!(text.contains("bytes[123]"), "{entry}: {text}");
        assert!(text.contains("0..255"), "{entry}: {text}");
    }
}

#[test]
fn large_revision_text_reaches_the_form_as_text() {
    let args: Value = single_call(
        r#"const text = '雪'.repeat(400000);
        const blocks = [{id:'a', text}, {id:'b', text:'tail'}];
        finish(await pages.revise({blocks}));"#,
        "artifacts.revise",
        json!(true),
    );
    let blocks = &args["blocks"];
    assert!(blocks[0]["text"] == "雪".repeat(400_000));
    assert_eq!(blocks[1]["text"], "tail");
}

#[test]
fn oversize_javascript_input_reports_the_limit_and_how_to_avoid_it() {
    let fence = proofs_host::javascript::fence(FUEL);
    let input = vec![b'x'; (1 << 20) + 1];
    let js = fence.load(b"finish(input)", &input, &mut 0).unwrap();
    let text = trapped(js, None);
    assert!(text.contains("1 MiB") && text.contains("store"), "{text}");
}

#[test]
fn repeated_text_cards_share_the_same_per_call_expansion_limit_as_bytes() {
    let js = guest(
        r#"const text = await store('x'.repeat(1 << 20));
        const blocks = new Array(33).fill({id:'a', text});
        await pages.revise({blocks});"#,
    );
    let text = trapped(js, None);
    assert!(text.contains("32 MiB") && text.contains("split"), "{text}");
}

#[test]
fn cm3_fenced_js_eight_mib_bytes_roundtrip_via_handles_and_enforces_cap() {
    use core_gate_bodies::core_body::part_b::replica::{EXPORT, IMPORT, ImportArgs};
    use ring::digest::{SHA256, digest};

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
    let args = imported(js.step(None, &mut 0), IMPORT);
    let mut files = postcard::from_bytes::<ImportArgs>(&args).unwrap().files;
    assert_eq!(files.remove("tiny").unwrap(), [0, 128, 255]);
    let data = files.remove("large").unwrap();
    assert!(files.is_empty());
    const SIZE: usize = 8 << 20;
    assert_eq!(data.len(), SIZE);
    assert_eq!((data[0], data[SIZE - 1]), (65, 255));
    assert!(data[1..SIZE - 1].iter().all(|&b| b == 0));
    let checks: Vec<_> = data
        .chunks(2 << 20)
        .map(|chunk| core_base::hex::encode(digest(&SHA256, chunk).as_ref()))
        .collect();
    let ack = ImportAnswer::Answered { output: Vec::new() };
    assert!(imported(js.step(Some(ack), &mut 0), EXPORT).is_empty());
    let answer = ImportAnswer::Answered { output: data };
    let r: Value = serde_json::from_slice(&finished(js.step(Some(answer), &mut 0))).unwrap();
    assert_eq!(r["size"], SIZE);
    assert_eq!(r["n"], SIZE);
    assert_eq!(r["checks"], json!(checks));
    assert_eq!(r["head"], json!([65, 0]));
    assert_eq!(r["tail"], json!([0, 255]));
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
        finished(js.step(None, &mut 0)),
        b"InternalError: stack overflow"
    );

    let text = trapped(guest(&" ".repeat((4 << 20) + 1)), None);
    assert!(text.contains("oversize guest source"), "{text}");
    assert!(text.contains("4 MiB limit"), "{text}");
    let expired = guest("for (;;) {}");
    let text = core_pack_api::runner::with_run_deadline(0, || trapped(expired, None));
    assert!(text.contains("deadline"), "{text}");

    // A JSON string (not a byte array) larger than linear memory fails
    // in the Wasmtime bridge, outside the loader's JavaScript catch.
    let mut js = guest("await oneiron.example.text({});");
    assert_eq!(
        imported(js.step(None, &mut 0), Name::new("example.text")),
        b"{}"
    );
    let mut output = vec![b'x'; 33 << 20];
    output[0] = b'"';
    *output.last_mut().unwrap() = b'"';
    let text = trapped(js, Some(ImportAnswer::Answered { output }));
    assert!(text.contains("memory"), "{text}");
    assert!(!text.contains(char::is_control));
    assert!(text.len() <= 64 * 1024);
}

fn projected(code: &str, imports: &[(&'static str, &[u8])]) -> Vec<u8> {
    use host_node::fenced_js::QuickJs;
    use std::sync::Arc;

    let fence = QuickJs::fence(Arc::default(), Arc::new(|_, _| Some("m1".into())));
    let mut fuel = FUEL;
    let mut js = fence.load(code.as_bytes(), b"", &mut fuel).unwrap();
    let mut answer = None;
    for &(verb, args) in imports {
        assert_eq!(
            imported(js.step(answer, &mut fuel), Name::new(verb)),
            args,
            "{verb}"
        );
        answer = Some(ImportAnswer::Answered {
            output: br#""whole""#.to_vec(),
        });
    }
    finished(js.step(answer, &mut fuel))
}

const VIEWS: [(&str, &str); 2] = [(r#", "model""#, "m1"), ("", "whole")];

#[test]
fn cm3_fenced_js_deep_oneiron_proxy_and_consistent_id_view() {
    let post = ("talk.turn.post", b"{}".as_slice());
    let page = ("artifacts.page.read", b"{}".as_slice());
    let calls = [post, page, post, post, post, page, post];
    for (view, expected) in VIEWS {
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
        let ids = [
            expected, expected, expected, expected, "whole", "m1", "whole",
        ];
        assert_eq!(projected(&code, &calls), serde_json::to_vec(&ids).unwrap());
    }
}

#[test]
fn cm3_fix_hold_callback_map_preserves_model_view_and_explicit_overrides() {
    // Array.map supplies an index as the second argument. It must not override the default view.
    let a = br#"{"words":"a"}"#.as_slice();
    let b = br#"{"words":"b"}"#.as_slice();
    let find = ("notes.find", a);
    let page = ("artifacts.page.read", a);
    let calls = [
        find,
        find,
        ("notes.find", b),
        page,
        ("artifacts.page.read", b),
        find,
        find,
        find,
        find,
        find,
        page,
        find,
        find,
        page,
        find,
    ];
    for (view, expected) in VIEWS {
        let code = r#"const find = async (x) => globalThis.__callVerb("notes.find", xVIEW);
            var __codeModePreamble = 2; await (async () => {
                const items = [{words:"a"}, {words:"b"}], first = items[0];
                const direct = await oneiron.notes.find(first);
                const mappedProxy = await Promise.all(items.map(oneiron.notes.find));
                const mappedPages = await Promise.all(items.map(pages.preview));
                const fallback = [];
                for (const v of [0, null, {}, "other"]) fallback.push(await oneiron.notes.find(first, v));
                const overrides = [];
                for (const v of ["whole", "model"]) overrides.push([
                    await oneiron.notes.find(first, v), await pages.preview(first, v),
                    await oneiron.call("notes.find", first, v)
                ]);
                finish({direct, mappedProxy, mappedPages, fallback, overrides});
            })();"#.replace("VIEW", view);
        let result: Value = serde_json::from_slice(&projected(&code, &calls)).unwrap();
        assert_eq!(
            result,
            json!({
                "direct": expected,
                "mappedProxy": [expected, expected],
                "mappedPages": [expected, expected],
                "fallback": [expected, expected, expected, expected],
                "overrides": [["whole", "whole", "whole"], ["m1", "m1", "m1"]]
            })
        );
    }
}

#[test]
fn cm3_fix_hold_all_recursion_forms_are_catchable_and_recover() {
    for (declarations, trigger) in [
        ("function f(n){return 1 + f(n+1);}", "f(0)"),
        ("const o={f(n){return 1 + o.f(n+1);}};", "o.f(0)"),
        (
            "class C { walk(n){return 1 + this.walk(n+1);} }",
            "new C().walk(0)",
        ),
        ("const a=n=>b(n+1), b=n=>a(n+1);", "a(0)"),
        ("let f; f=n=>1+f(n+1);", "f(0)"),
        (
            "class C { walk(n: number): number {return 1 + this.walk(n+1);} }",
            "new C().walk(0)",
        ),
        ("async function f(){ return f() }", "await f()"),
        ("async function f(){ await f() }", "await f()"),
        ("const f = async () => f();", "await f()"),
        ("function f(n){ function g(){} return f(n+1) }", "f(0)"),
        (r#""use strict"; function f(n){ return f(n+1) }"#, "f(0)"),
        ("function f(x=f()){return x}", "f()"),
        ("function f(x=f()){}", "f()"),
        ("const f = (x=f()) => x;", "f()"),
        ("const f = (x=f()) => 1;", "f()"),
        ("function f({a=f()}={}) {}", "f()"),
        ("class C { m(x=this.m()){ return x } }", "new C().m()"),
        ("class C { x = new C(); }", "new C()"),
        ("class C { x = new C; }", "new C"),
        ("class C { #x = new C(); }", "new C()"),
        (
            r#"const o = Object.create(null);
                function g() { return o.x; }
                Object.defineProperty(o,"x",Object.fromEntries([["get",g]]));"#,
            "void o.x",
        ),
        (
            r#"const g=()=>x;
                Object.defineProperty(globalThis,"x",Object.fromEntries([["get",g]]));"#,
            "void x",
        ),
        (
            r#"const it=Object.create(null);
                function iter(){ const [a]=it; return a; }
                Object.defineProperty(it,Symbol.iterator,Object.fromEntries([["value",iter]]));"#,
            "const [a] = it; void a",
        ),
    ] {
        let script = format!(
            r#"
            {declarations}
            function sum(n) {{ return n ? n + sum(n-1) : 0; }}
            const add = x => y => x + y;
            try {{ {trigger}; }} catch(e) {{
                finish(JSON.stringify([e.name, e.message, sum(200), add(19)(23)]));
            }}
        "#
        );
        let mut js = guest(&script);
        let result = finished(js.step(None, &mut 0));
        assert_eq!(
            String::from_utf8(result).unwrap(),
            r#"["InternalError","stack overflow",20100,42]"#,
            "{script}"
        );
        assert!(js.trap_text().is_none(), "{script}");
    }

    let thrown = trapped(
        guest(
            r#"function helper(n) {
    return n > 0 ? helper(n - 1) : 0;
}
const inc = x => x + 1;
class Box {
    boom() {
        throw new RangeError('exact line');
    }
}
helper(inc(1));
new Box().boom();"#,
        ),
        None,
    );
    assert!(
        thrown.starts_with("RangeError: exact line (at line 7:"),
        "{thrown}"
    );
}

fn ran(
    code: &str,
    mut host: impl FnMut(&str, &Value) -> Value,
) -> (Result<Value, String>, Vec<(String, Value)>) {
    let mut js = guest(code);
    let (mut calls, mut answer) = (Vec::new(), None);
    loop {
        match js.step(answer, &mut 0) {
            GuestStep::Import { import, args } => {
                assert!(calls.len() < 40, "calls without end: {calls:?}");
                // A call that says null comes with no bytes.
                let args = match args.as_slice() {
                    [] => Value::Null,
                    args => serde_json::from_slice(args).unwrap(),
                };
                let output = serde_json::to_vec(&host(import.as_str(), &args)).unwrap();
                calls.push((import.as_str().to_owned(), args));
                answer = Some(ImportAnswer::Answered { output });
            }
            GuestStep::Done { output } => {
                return (Ok(serde_json::from_slice(&output).unwrap()), calls);
            }
            GuestStep::Trapped { word } => {
                assert_eq!(word, GUEST_TRAPPED);
                let text = js.trap_text().unwrap();
                return (Err(String::from_utf8(text.into_bytes()).unwrap()), calls);
            }
            other => panic!("unexpected guest step: {other:?}"),
        }
    }
}

// Pages of 1..=5, two at a time, for each cursor protocol.
fn paged(verb: &str, args: &Value) -> Value {
    let on = |cursor: &Value| cursor.as_u64().unwrap_or(0);
    let (after, from, offset) = (on(&args["after"]), on(&args["from"]), on(&args["offset"]));
    let (page, cursor, handle) = (on(&args["page"]), on(&args["cursor"]), on(&args["handle"]));
    let entry = on(&args["page"]["after"]);
    let items = |from: u64| (from + 1..=5).take(2).collect::<Vec<_>>();
    let next = |from: u64| (from + 2 < 5).then_some(from + 2);
    let still = |from: u64| (from + 2).min(5);
    match verb {
        "tasks.list" => json!({"tasks": items(after), "next": next(after)}),
        "tasks.tries" => json!({"entries": items(entry), "next": next(entry)}),
        "talk.read.room" => json!({"turns": items(after), "next_after": next(after)}),
        "talk.relay.read" => json!({"items": items(page), "next": next(page)}),
        "loop.steps" => json!({"steps": items(from), "next": next(from)}),
        "codemode.calls.read" => json!({"entries": items(from), "total": 5}),
        "codemode.result.read" => json!({"bytes": items(from), "total": 5}),
        "artifacts.read" => {
            let base64 = ["AQI=", "AwQ=", "BQ=="][from as usize / 2];
            json!({"bytes": [], "bytes_b64": base64, "total": 5})
        }
        "gpu.box.history" => json!({"accounts": items(offset), "next": next(offset)}),
        "gpu.box.retire.read" => json!(items(offset)),
        "train.result.file" => {
            let end = from + on(&args["len"]);
            assert!(end <= 5, "a stretch past the end is refused: {args}");
            json!({"file": {"bytes": 5}, "bytes": (from + 1..=end).collect::<Vec<_>>()})
        }
        "app.row.query" => {
            let from = on(&args["resume_cursor"][0]);
            let paused = |at| json!({"PausedOverFuel": {"resume_cursor": [at]}});
            let status = next(from).map_or(json!("Complete"), paused);
            json!({"status": status, "value": items(from)})
        }
        "dispatch.inbox" => json!({"wakes": items(cursor), "cursor": still(cursor)}),
        "recall.step" => json!({"rows": items(handle), "handle": still(handle)}),
        "lens.list" => {
            let versions = items(after).into_iter().map(|id| json!({"version": id}));
            json!({"versions": versions.collect::<Vec<_>>(), "more": next(after).is_some()})
        }
        "notes.list" => json!([1, 2, 3, 4, 5]),
        "notes.edit_request.list" | "notes.suggestion.list" => {
            let id = verb.split('.').nth(1).unwrap().trim_start_matches("edit_");
            let listed = items(after).into_iter().map(|n| json!({id: n}));
            json!(listed.collect::<Vec<_>>())
        }
        other => panic!("no such verb here: {other}"),
    }
}

#[test]
fn cm10_each_walks_all_cursor_dialects_and_stops_cleanly_with_take() {
    const ALL: &str = "const all = async (read, args) => {
        const items = [];
        for await (const item of each(read, args)) items.push(item);
        return items;
    };";
    let all = json!([1, 2, 3, 4, 5]);
    // Each row specifies the verb, fixed input, per-page changes and expected items.
    let walks = json!([
        ["tasks.list", {"count": 2}, [{}, {"after": 2}, {"after": 4}], all],
        ["talk.read.room", {"room": "r"}, [{}, {"after": 2}, {"after": 4}], all],
        ["lens.list", {"slot": "s"}, [{}, {"after": 2}, {"after": 4}],
            [{"version": 1}, {"version": 2}, {"version": 3}, {"version": 4}, {"version": 5}]],
        ["loop.steps", {"run": "r"}, [{"from": 0}, {"from": 2}, {"from": 4}], all],
        ["codemode.calls.read", {"count": 2}, [{"from": 0}, {"from": 2}, {"from": 4}], all],
        ["codemode.result.read", {"len": 2}, [{"from": 0}, {"from": 2}, {"from": 4}],
            [[1, 2], [3, 4], [5]]],
        ["artifacts.read", {"encoding": "base64", "len": 2}, [{"from": 0}, {"from": 2}, {"from": 4}],
            ["AQI=", "AwQ=", "BQ=="]],
        ["train.result.file", {"len": 2},
            [{"from": 0, "len": 0}, {"from": 0}, {"from": 2}, {"from": 4, "len": 1}],
            [[1, 2], [3, 4], [5]]],
        ["app.row.query", {"collection": "c"},
            [{}, {"resume_cursor": [2]}, {"resume_cursor": [4]}], all],
        ["talk.relay.read", {"room": "r"}, [{}, {"page": 2}, {"page": 4}], all],
        ["tasks.tries", {"task": "t"}, [{"page": {"count": 100}},
            {"page": {"after": 2, "count": 100}}, {"page": {"after": 4, "count": 100}}], all],
        ["gpu.box.history", {"limit": 2}, [{"offset": 0}, {"offset": 2}, {"offset": 4}], all],
        ["gpu.box.retire.read", {"limit": 2},
            [{"offset": 0}, {"offset": 2}, {"offset": 4}, {"offset": 5}], all],
        ["dispatch.inbox", {"agent": "a"}, [{}, {"cursor": 2}, {"cursor": 4}, {"cursor": 5}], all],
        ["recall.step", {"step": {"Search": {"question": "plan"}}}, [{},
            {"handle": 2, "step": "Continue"}, {"handle": 4, "step": "Continue"},
            {"handle": 5, "step": "Continue"}], all],
        ["notes.list", {"tag": "plan"}, [{}], all],
        ["notes.edit_request.list", {"note": "n"}, [{"count": 100}, {"after": 2, "count": 100},
            {"after": 4, "count": 100}, {"after": 5, "count": 100}],
            [{"request": 1}, {"request": 2}, {"request": 3}, {"request": 4}, {"request": 5}]],
        ["notes.suggestion.list", {"note": "n", "count": 2},
            [{}, {"after": 2}, {"after": 4}, {"after": 5}],
            [{"suggestion": 1}, {"suggestion": 2}, {"suggestion": 3}, {"suggestion": 4}, {"suggestion": 5}]]
    ]);
    for walk in walks.as_array().unwrap() {
        let (verb, args, items) = (walk[0].as_str().unwrap(), &walk[1], &walk[3]);
        let code = format!(
            r#"{ALL}
            const args = {args}, walked = [];
            const own = async (input) => globalThis.__callVerb("{verb}", input);
            for (const read of ["{verb}", oneiron.{verb}, own]) walked.push(await all(read, args));
            finish({{ args, walked }});"#
        );
        let (told, made) = ran(&code, paged);
        let expected = json!({"args": args, "walked": [items, items, items]});
        assert_eq!(told.unwrap(), expected, "{verb}");
        let calls: Vec<_> = walk[2]
            .as_array()
            .unwrap()
            .iter()
            .map(|page| (verb.to_owned(), with(args, page.clone())))
            .collect();
        assert_eq!(made, vec![calls; 3].concat(), "{verb}");
    }

    for limit in -1i32..=9 {
        let expected = limit.clamp(0, 5) as usize;
        let code = format!(
            "const items = [];
            for await (const item of each(oneiron.tasks.list).take({limit})) items.push(item);
            finish(items);"
        );
        let (told, made) = ran(&code, paged);
        let first = (1..=expected).collect::<Vec<_>>();
        assert_eq!(told.unwrap(), json!(first), "take({limit})");
        assert_eq!(made.len(), expected.div_ceil(2), "take({limit})");
        assert!(made.iter().all(|(_, args)| args["count"] == 100));
    }

    let code = r#"
        finish([await all("talk.read.room", { limit: 0 }), await all(oneiron.setting.list),
            await all("talk.read.session", { binding: "b" })]);"#;
    let (told, made) = ran(&(ALL.to_owned() + code), |verb, args| {
        match (verb, args["offset"].as_u64()) {
            ("talk.read.room", _) => {
                json!({"turns": [], "turn_headers": ["a"], "next_after": null})
            }
            ("setting.list", _) => json!(["key"]),
            (_, None) => json!({"bytes": [7, 8], "next": 2}),
            _ => json!({"bytes": [9], "next": null}),
        }
    });
    assert_eq!(told.unwrap(), json!([["a"], ["key"], [[7, 8], [9]]]));
    let expected = [
        ("talk.read.room", json!({"limit": 0})),
        ("setting.list", Value::Null),
        ("talk.read.session", json!({"binding": "b"})),
        ("talk.read.session", json!({"binding": "b", "offset": 2})),
    ];
    assert_eq!(made, expected.map(|(verb, args)| (verb.to_owned(), args)));

    let code = r#"
        let asked = 0;
        const stuck = async () => {
            asked++;
            return { items: ["same"], next: "here" };
        };
        const round = async ({ cursor }) => ({ rows: [cursor], cursor: (cursor + 1) % 3 });
        const even = async ({ offset: at }) => ({ hits: [at], next: at < 4 ? at + 2 : null });
        const until = async ({ after = 0 }) =>
            ({ events: [after], next: after + 1, has_more: after < 1 });
        finish({
            stuck: await all(stuck),
            asked,
            empty: await all(async () => ({ items: [], next: "here" })),
            round: await all(round, { cursor: 0 }),
            even: await all(even, { offset: 0 }),
            taken: await all(async ({ cursor = 0 }) =>
                ({ data: [cursor], next: cursor < 2 ? cursor + 1 : null })),
            said: await all(async ({ page = 1 }) =>
                ({ items: [page], next_page: page < 3 ? page + 1 : null })),
            until: await all(until),
            pages: await all(async ({ page }) => ({ results: page < 4 ? [page] : [] }), { page: 1 }),
            total: await all(async ({ from }) => ({ entries: [from], total: 2 }), { from: 0 }),
            list: await all(async () => [1, 2]),
            none: await all(async () => null),
            unknown: await all(async () => ({ left: [1], right: [2] })).catch(e => e.message)
        });"#;
    let (told, made) = ran(&(ALL.to_owned() + code), paged);
    let expected = json!({
        "stuck": ["same", "same"],
        "asked": 2,
        "empty": [],
        "round": [0, 1, 2],
        "even": [0, 2, 4],
        "taken": [0, 1, 2],
        "said": [1, 2, 3],
        "until": [0, 1],
        "pages": [1, 2, 3],
        "total": [0, 1],
        "list": [1, 2],
        "none": [],
        "unknown": "each found no list of items in the answer of its function: left, right"
    });
    assert_eq!((told.unwrap(), made), (expected, vec![]));

    let code = r#"
        const list = oneiron.notes.list, verb = Symbol.for("oneiron.verb");
        const same = oneiron.each === each && oneiron.skill === globalThis.skill;
        const listed = Object.getOwnPropertySymbols(list).length;
        finish([same, list[verb], listed, oneiron[verb] ?? null]);"#;
    assert_eq!(
        ran(code, paged).0.unwrap(),
        json!([true, "notes.list", 0, null])
    );
    let code = "var each = 1, skill = 2; finish([each, skill]);";
    assert_eq!(ran(code, paged).0.unwrap(), json!([1, 2]));

    // A refused page belongs to the call site where iteration started.
    let mut js =
        guest("\nconst tasks = each(oneiron.tasks.list);\nfor await (const task of tasks) {}");
    let args = imported(js.step(None, &mut 0), Name::new("tasks.list"));
    assert_eq!(
        serde_json::from_slice::<Value>(&args).unwrap()["count"],
        100
    );
    let word = Name::new("grant.missing_power");
    let text = trapped(js, Some(ImportAnswer::Refused { word }));
    let told = "Denied(grant.missing_power) on verb tasks.list: grant.missing_power (at line 2:";
    assert!(text.starts_with(told), "{text}");
}

#[test]
fn cm10_skill_validates_arguments_and_dispatches_verb_script_and_t0() {
    const VERB: &str = r#"role: callable
call:
  verb: tally.count_notes
  arguments: {"word":"string","limit":"integer?"}
  returns: {"count":"integer"}
"#;
    const SCRIPT: &str = r#"role: callable
call: {"reference":"run.js","arguments":{"word":"string"},"returns":"object"}
"#;
    let seen = |skill, name, state| json!({"skill": skill, "name": name, "state": state});
    let file = |call: &str| {
        format!(
            "---\nname: count-notes\ndescription: Counts.\n{call}---\nCounts notes by a word.\n"
        )
    };
    let files = json!([
        {"path": "lib.js", "bytes": [0]},
        {"path": "run.js", "bytes": b"finish({ count: 3 })".as_slice()}
    ]);
    let run = |code: &str, call: &str, state: Value, output: &str| {
        ran(code, |verb, _| match verb {
            "skills.list" => json!([
                seen("s1", "old", "Replaced"),
                seen("s2", "count-notes", "Replaced"),
                seen("s3", "count-notes", "InUse")
            ]),
            "skills.get" => {
                let seen = seen("s3", "count-notes", "InUse");
                json!({"seen": seen, "text": file(call), "files": files})
            }
            "tally.count_notes" => json!({"count": 3}),
            "codemode.execute" => {
                json!({"run": "r1", "state": state, "output": output.as_bytes()})
            }
            _ => panic!("{verb} was called"),
        })
    };
    let names = |calls: &[(String, Value)]| {
        let names = calls.iter().map(|(verb, _)| verb.as_str());
        names.collect::<Vec<_>>().join(" ")
    };
    let plan = r#"finish(await skill("count-notes", { word: "plan" }));"#;

    let (told, calls) = run(plan, VERB, Value::Null, "");
    assert_eq!(told.unwrap(), json!({"count": 3}));
    let listed = json!({"name": "count-notes", "states": ["InUse"], "count": 10});
    let expected = [
        ("skills.list", listed),
        ("skills.get", json!({"skill": "s3", "text": true})),
        ("tally.count_notes", json!({"word": "plan"})),
    ];
    assert_eq!(calls, expected.map(|(verb, args)| (verb.to_owned(), args)));
    let declares =
        |arguments: &str| VERB.replace(r#"{"word":"string","limit":"integer?"}"#, arguments);
    let schema = r#"
    type: object
    required: ["word"]
    properties:
      word: {"type":"string"}
      limit:
        type: integer"#;
    let each = r#"{"word":{"type":"string"},"limit":{"type":"integer","optional":true}}"#;
    for call in [VERB.to_owned(), declares(each), declares(schema)] {
        let without = r#"finish(await skill("count-notes", { word: "plan", limit: null }));"#;
        let (told, _) = run(without, &call, Value::Null, "");
        assert_eq!(told.unwrap(), json!({"count": 3}), "{call}");
        for (args, why) in [
            ("", "needs its argument word (string)"),
            (", { word: null }", "needs its argument word (string)"),
            (
                ", { word: 123 }",
                "takes its argument word as string, not number",
            ),
            (
                ", { word: 'plan', limit: 1.5 }",
                "takes its argument limit as integer, not number",
            ),
        ] {
            let code = format!("const name = 'count-notes';\nfinish(await skill(name{args}));");
            let (told, calls) = run(&code, &call, Value::Null, "");
            let (text, why) = (
                told.unwrap_err(),
                format!("Error: skill \"count-notes\" {why} (at line 2:"),
            );
            assert!(text.starts_with(&why), "{call}{text}");
            assert_eq!(names(&calls), "skills.list skills.get", "{args}");
        }
    }
    let any = declares(r#"{"type":"object"}"#);
    assert_eq!(run(plan, &any, Value::Null, "").0.unwrap()["count"], 3);
    for (word, fits, not) in [
        ("string", "''", "5"),
        ("number", "1.5", "'1.5'"),
        ("integer", "2", "2.5"),
        ("boolean", "false", "0"),
        ("array", "[]", "{}"),
        ("object", "{}", "[]"),
    ] {
        let call = declares(&json!({ "word": word }).to_string());
        let told = |value: &str| {
            let code = format!("finish(await skill('count-notes', {{ word: {value} }}));");
            run(&code, &call, Value::Null, "").0
        };
        assert_eq!(told(fits).unwrap()["count"], 3, "{word}");
        let (text, why) = (
            told(not).unwrap_err(),
            format!("takes its argument word as {word}, not "),
        );
        assert!(text.contains(&why), "{text}");
    }

    let listed = r#"finish([await skill("count-notes", { word: "plan" })]);"#;
    let long = "雪".repeat(30_000);
    let dotted = SCRIPT.replace("run.js", "./run.js");
    for (call, output, expected) in [
        (SCRIPT, r#"{"count":3}"#, json!({"count": 3})),
        (dotted.as_str(), long.as_str(), json!(long)),
    ] {
        let (told, calls) = run(listed, call, json!("Finished"), output);
        assert_eq!(told.unwrap(), json!([expected]));
        assert_eq!(names(&calls), "skills.list skills.get codemode.execute");
        // The pack reads the skill's file itself, and refuses any code that is handed in beside a skill.
        let input = br#"{"word":"plan"}"#.as_slice();
        let asked = json!({"code": "", "input": input, "source": {"Skill": {"skill": "s3"}}});
        assert_eq!(calls[2].1, asked);
    }
    for (state, why) in [
        (
            json!({"Failed": {"word": "codemode.trapped"}}),
            "Failed: codemode.trapped: TypeError: bad",
        ),
        (json!("Expired"), "Expired: TypeError: bad"),
        (json!("AwaitingReview"), "AwaitingReview: TypeError: bad"),
    ] {
        let text = run(plan, SCRIPT, state, "TypeError: bad").0.unwrap_err();
        let why = format!("Error: skill \"count-notes\" ended {why}: run r1 (at line 1:");
        assert!(text.starts_with(&why), "{text}");
    }
    let (told, calls) = run(plan, &SCRIPT.replace("run", "gone"), Value::Null, "");
    let text = told.unwrap_err();
    assert!(
        text.contains("names the file gone.js, which is not among its files"),
        "{text}"
    );
    assert_eq!(names(&calls), "skills.list skills.get");

    let (told, calls) = run(plan, "role: knowledge\n", Value::Null, "");
    let seen = seen("s3", "count-notes", "InUse");
    let text = file("role: knowledge\n");
    let expected = json!({"skill": seen, "text": text, "intent": null, "files": files});
    assert_eq!(told.unwrap(), expected);
    assert_eq!(names(&calls), "skills.list skills.get");

    for name in ["old", "nowhere"] {
        let (told, calls) = run(&format!("await skill('{name}');"), VERB, Value::Null, "");
        let (text, why) = (
            told.unwrap_err(),
            format!("Error: skill \"{name}\" is not in use or not found ("),
        );
        assert!(text.starts_with(&why), "{text}");
        assert_eq!(names(&calls), "skills.list");
    }
}

#[test]
fn cm10_typecheck_accepts_each_and_skill_with_zero_diagnostics() {
    let right = r#"const titles: string[] = [];
for await (const row of each(oneiron.notes.list, {}).take(10)) titles.push(row.title);
for await (const turn of each("talk.read.room", { room: "r", after: null })) finish(turn);
const page = async ({ after }: { after?: string }) => ({ items: [after ?? "a"], next: null });
for await (const item of each<string>(page)) titles.push(item);
const counted = await skill("count-notes", { word: "plan" });
const { count } = await skill<{ count: number }>("count-notes", { word: "plan" });
const found = await oneiron.notes.find({ words: "plan" });
finish({ titles, counted, found, late: count + oneiron.clock.now_unix_ms() });"#;
    assert!(diagnostics::check("", right).is_empty());
    let wrong = r#"each(5);
each("notes.list").take("ten");
const at: string = oneiron.clock.now_unix_ms();
await skill({ name: "count-notes" });"#;
    let faults = diagnostics::check("", wrong);
    let found: Vec<_> = faults.iter().map(|d| (d.line, d.code.as_str())).collect();
    assert_eq!(
        found,
        [(1, "TS2345"), (2, "TS2345"), (3, "TS2322"), (4, "TS2345")]
    );
}
