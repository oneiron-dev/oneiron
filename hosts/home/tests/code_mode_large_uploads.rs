//! A Code Mode program hands large files to `artifacts.upload` and `artifacts.upload_chunk`: in the real forms of the
//! pack through the JavaScript fence, and through the live door into a vault that keeps one version of the whole.

use core_pack_api::base::hex;
use core_pack_api::rows::store::BlobHash;
use core_pack_api::runner::{GuestStep, ImportAnswer, RunValues, with_run_values};
use host_node::fenced_js::QuickJs;
use host_node::forms::Forms;
use pack_artifacts::forms::{Upload, UploadChunk};
use pack_artifacts::verbs::{UPLOAD, UPLOAD_CHUNK};
use pack_code_mode::typed_prepare::MAX_PREPARED_BYTES;
use proofs_host::kit::{artifact, sha256};
use proofs_host::program::{Home, shown};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::Arc;

/// The default fuel of one step of a guest.
const FUEL: u64 = 2_000_000_000;
/// More than the component carries in one message.
const SIZE: usize = 1_300_000;
/// The file of the programs here, `SIZE` bytes of it.
const FILE: &str = "const file = new Uint8Array(1_300_000);
    for (let i = 0;
        i < 65536; i++) file[i] = i * 7 + (i >> 8);
    for (let at = 65536;
        at < file.length; at *= 2)
        file.copyWithin(at, 0, at);\n";

fn file() -> Vec<u8> {
    (0..SIZE).map(|i| (i * 7 + (i >> 8)) as u8).collect()
}

/// These bytes in standard base64 with padding. The kit's own goes through a pipe that fills at this size.
fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let at = |i: usize| u32::from(group.get(i).copied().unwrap_or(0));
        let bits = at(0) << 16 | at(1) << 8 | at(2);
        for i in 0..4 {
            text.push(if i <= group.len() {
                char::from(LETTERS[(bits >> (18 - 6 * i) & 63) as usize])
            } else {
                '='
            });
        }
    }
    text
}

/// The postcard bytes of each artifacts call that `code` makes, by the forms the pack declares.
fn calls_of(code: &str) -> VecDeque<Vec<u8>> {
    let core = core_gate::tables::core_decl().unwrap();
    let forms = Forms::of(
        &core,
        &[pack_artifacts::declaration()],
        &[pack_artifacts::forms],
    );
    let fence = QuickJs::fence(Arc::new(forms), Arc::new(|_, _| None));
    let mut fuel = FUEL;
    let values = RunValues {
        unix_ms: 0,
        seed: [1; 32],
    };
    let code = format!("{FILE}{code}\nfinish('sent');");
    let mut guest =
        with_run_values(values, || fence.load(code.as_bytes(), b"", &mut fuel)).unwrap();
    let (mut calls, mut answer) = (VecDeque::new(), None);
    loop {
        match guest.step(answer.take(), &mut fuel) {
            GuestStep::Import { import, args } => {
                assert!(import == UPLOAD || import == UPLOAD_CHUNK, "{import}");
                calls.push_back(args);
                answer = Some(ImportAnswer::Refused { word: import });
                fuel = FUEL;
            }
            GuestStep::Done { output } => {
                assert_eq!(output, b"sent");
                return calls;
            }
            other => panic!("{other:?}: {:?}", guest.trap_text()),
        }
    }
}

/// The one reading of `call`: its bytes are the form's own, with nothing after them.
fn read<T: serde::de::DeserializeOwned + serde::Serialize>(call: &[u8]) -> T {
    let (args, rest) = postcard::take_from_bytes::<T>(call).unwrap();
    assert!(rest.is_empty() && postcard::to_allocvec(&args).unwrap() == call);
    args
}

#[test]
fn an_upload_of_large_base64_is_the_exact_form() {
    let whole = base64(&file());
    let calls = calls_of(
        r#"const about = {name: "large.bin", media_type: "application/octet-stream"};
        const card = await toBase64(file);
        const text = "AP+A".repeat(400_000);
        for (const bytes_b64 of [text, text.slice(0, 200 << 10), card, await store(text), "AP+A"])
            await oneiron.artifacts.upload({...about, bytes_b64}).catch(() => {});"#,
    );
    let text = "AP+A".repeat(400_000);
    let expected = [&text, &text[..200 << 10], &whole, &text, "AP+A"];
    assert_eq!(calls.len(), expected.len());
    for (call, text) in calls.iter().zip(expected) {
        let sent: Upload = read(call);
        assert!(sent.bytes_b64.as_deref() == Some(text));
        assert!(sent.bytes.is_empty());
        assert_eq!(
            (&*sent.name, &*sent.media_type),
            ("large.bin", "application/octet-stream")
        );
    }
}

#[test]
fn a_large_upload_chunk_of_any_kind_is_the_exact_form() {
    let (bytes, whole) = (file(), base64(&file()));
    let mut calls = calls_of(
        r#"const send = piece =>
            oneiron.artifacts.upload_chunk({offset: 9, ...piece}).catch(() => {});
        const part = file.subarray(0, 200 << 10);
        // Each array is made for its own call and freed after it: the guest has no room for all of them at once. The
        // largest comes first, while the guest's memory is still whole.
        await send({bytes: new Array(file.length).fill(247)});
        await send({bytes: part});
        await send({bytes: Array.from(part)});
        await send({bytes: file});
        const base64 = await toBase64(file);
        await send({bytes_b64: base64});
        await send({bytes_b64: "AP+A".repeat(400_000)});
        for await (const part of chunks(await store(file), {bytes: 700_000}))
            await send({bytes: part});
        for await (const part of chunks(base64, {bytes: 800_000})) await send({bytes_b64: part});"#,
    );
    let mut next = || {
        let sent: UploadChunk = read(&calls.pop_front().expect("a call"));
        assert_eq!(
            (sent.offset, sent.finish, &sent.upload_id),
            (9, false, &None)
        );
        (sent.bytes, sent.bytes_b64)
    };
    let part = &bytes[..200 << 10];
    for sent in [&[247; SIZE], part, part, &bytes] {
        assert!(next() == (sent.to_vec(), None));
    }
    assert!(next() == (vec![], Some(whole.clone())));
    assert!(next() == (vec![], Some("AP+A".repeat(400_000))));
    for part in bytes.chunks(700_000) {
        assert!(next() == (part.to_vec(), None));
    }
    for part in whole.as_bytes().chunks(800_000) {
        assert!(next() == (vec![], Some(String::from_utf8(part.to_vec()).unwrap())));
    }
    assert!(calls.is_empty());
}

/// The program is longer than what the caller's verbs once left of the 1 MiB, and holds the file's first piece itself.
#[test]
fn a_long_program_uploads_a_large_file_in_pieces_as_one_version() {
    let home = Home::with(&["artifacts", "codemode"]);
    let head: Vec<u8> = (0..480_000_usize)
        .map(|i| (i * 31 + (i >> 9)) as u8)
        .collect();
    let whole = [head.clone(), file(), file()].concat();
    let code = format!(
        r#"{FILE}
        const head = "{head}";
        let upload_id = null, offset = 0, last;
        const send = async piece => {{
            last = await artifacts.upload_chunk({{upload_id, offset, ...piece}});
            ({{upload_id, offset}} = last);
        }};
        await send({{bytes_b64: head}});
        await send({{bytes: file}});
        await send({{bytes_b64: await toBase64(file.subarray(0, 900_000))}});
        await send({{
            bytes: Array.from(file.subarray(900_000)), finish: true,
            name: "large.bin", media_type: "application/octet-stream",
            expected_bytes: {len}, expected_sha256: "{sha256}", expected_blake3: "{blake3}",
        }});
        finish(JSON.stringify(last));"#,
        head = base64(&head),
        len = whole.len(),
        sha256 = sha256(&whole),
        blake3 = hex::encode(&BlobHash::of(&whole).0),
    );
    assert!(
        (550 << 10..MAX_PREPARED_BYTES).contains(&code.len()),
        "{}",
        code.len()
    );
    let run = home.owner(
        "codemode.execute",
        json!({"source": "Vault", "code": code, "input": [], "imports": [], "framed": [], "language": "javascript"}),
    );
    let said: Vec<u8> = serde_json::from_value(run["output"].clone()).unwrap();
    let said = String::from_utf8(said).unwrap();
    assert_eq!(run["state"], "Finished", "{said}");
    assert_eq!(run["calls"], 4);
    let last: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(
        (&last["done"], &last["offset"]),
        (&json!(true), &json!(whole.len()))
    );

    let files = home.owner("artifacts.list", json!({"after": null, "count": 10}));
    assert_eq!(files.as_array().unwrap().len(), 1, "{files}");
    let kept = artifact(&last["uploaded"]["file"]);
    let versions = home.owner("artifacts.versions", json!({"artifact": kept}));
    assert_eq!(versions.as_array().unwrap().len(), 1, "{versions}");
    let mut read = Vec::new();
    while read.len() < whole.len() {
        let asked =
            json!({"artifact": kept, "version": null, "from": read.len(), "len": 1_000_000});
        let answer = home.owner_act(&home.place, "artifacts.read", asked);
        let piece: Vec<u8> = serde_json::from_value(answer["output"]["bytes"].clone())
            .unwrap_or_else(|_| panic!("{}", shown(&answer)));
        assert!(!piece.is_empty());
        read.extend(piece);
    }
    assert!(read == whole, "the version is the file, byte for byte");
}
