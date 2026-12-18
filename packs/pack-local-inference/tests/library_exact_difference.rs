use pack_local_inference::weights_difference::{make, rebuild};
use proptest::prelude::*;
use serde_json::{Value, json};

type Files<'a> = &'a [(&'a str, &'a [u8])];

fn difference(base: Files, target: Files) -> (Vec<u8>, Vec<u8>, i128) {
    let mut payload = Vec::new();
    let (manifest, gain) = make("old", base, "new", target, &mut payload).unwrap();
    let total: i128 = target.iter().map(|(_, file)| file.len() as i128).sum();
    assert_eq!(gain, total - manifest.len() as i128 - payload.len() as i128);
    (manifest, payload, gain)
}

fn exact(base: Files, target: Files, manifest: &[u8], payload: &[u8]) {
    let mut files = target.iter().copied();
    let mut current = files.next();
    rebuild("old", base, "new", manifest, payload, &mut |name, chunk| {
        let (path, rest) = current.unwrap();
        assert_eq!(name, path);
        assert_eq!(chunk.is_empty(), rest.is_empty());
        assert!(chunk.len() <= 4096);
        let remaining = rest.strip_prefix(chunk).expect("chunk must match exactly");
        current = if remaining.is_empty() {
            files.next()
        } else {
            Some((path, remaining))
        };
        Ok(())
    })
    .unwrap();
    assert!(current.is_none(), "a file was short or missing");
}

fn rejected(from: &str, base: Files, to: &str, manifest: &[u8], payload: &[u8]) {
    let result = rebuild(from, base, to, manifest, payload, &mut |path, _| {
        panic!("emitted {path} before validation finished")
    });
    assert!(result.is_err());
}

fn bad_manifest(base: Files, manifest: &Value, payload: &[u8]) {
    // Two consecutive spans of weights.bin: break their join, extent and arithmetic.
    let start = manifest["spans"][1]["offset"].as_u64().unwrap();
    assert!(start > 0);
    for (field, value) in [
        ("offset", start - 1),
        ("offset", 1_000_000),
        ("len", u64::MAX),
    ] {
        let mut bad = manifest.clone();
        bad["spans"][1][field] = json!(value);
        rejected(
            "old",
            base,
            "new",
            &serde_json::to_vec(&bad).unwrap(),
            payload,
        );
    }
    for field in ["format", "tool", "arithmetic", "signature"] {
        let mut bad = manifest.clone();
        bad[field] = json!("other");
        rejected(
            "old",
            base,
            "new",
            &serde_json::to_vec(&bad).unwrap(),
            payload,
        );
    }
}

#[test]
fn round_trip_bytes() {
    let old: Vec<u8> = (0..=255).cycle().take(256 * 1024).collect();
    let mut new = old.clone();
    new[100_000] ^= 4;
    let side = br#"{"dims":256}"#;
    let base: Files = &[("weights.bin", &old)];
    let target: Files = &[("weights.bin", &new), ("config.json", side)];
    let (manifest, payload, gain) = difference(base, target);
    assert!(gain > new.len() as i128 * 99 / 100);
    assert_eq!(payload.len(), 3 + side.len());
    exact(base, target, &manifest, &payload);

    // Independent SHA-256 values for the exact byte sequences above (Python hashlib).
    let doc: Value = serde_json::from_slice(&manifest).unwrap();
    assert_eq!(
        doc["base"][0]["sha256"],
        "2312394bd99545d9de131c24efb781e765ac1aec243f2ed9347597a793a415e9"
    );
    assert_eq!(
        doc["target"][0]["sha256"],
        "b35edb2e62d18ffceed7e9082df78e78c7d992d6532d5805f565528c2d349257"
    );
    assert_eq!(
        doc["target"][1]["sha256"],
        "792ea22d04d5274df27c0956cdb5fc1632725451fa7efff9401712b63d0f8be7"
    );

    rejected("wrong", base, "new", &manifest, &payload);
    rejected("old", base, "wrong", &manifest, &payload);
    rejected("old", &[("weights.bin", &new)], "new", &manifest, &payload);
    rejected("old", &[], "new", &manifest, &payload);
    rejected(
        "old",
        base,
        "new",
        &manifest[..manifest.len() - 1],
        &payload,
    );
    rejected("old", base, "new", &manifest, &payload[..payload.len() - 1]);
    bad_manifest(base, &doc, &payload);
    let mut corrupt = payload.clone();
    *corrupt.last_mut().unwrap() ^= 1;
    rejected("old", base, "new", &manifest, &corrupt);
    let mut trailing = payload.clone();
    trailing.push(0);
    rejected("old", base, "new", &manifest, &trailing);

    let mut calls = 0;
    let status = rebuild("old", base, "new", &manifest, &payload, &mut |_, _| {
        calls += 1;
        Err(())
    });
    assert!(status.is_err());
    assert_eq!(calls, 1);

    let tiny: Files = &[("one", &[0, 1, 2, 3])];
    let dense: Files = &[("one", &[17, 89, 255, 14])];
    let (manifest, payload, gain) = difference(tiny, dense);
    assert!(gain < 0);
    assert_eq!(payload, dense[0].1);
    exact(tiny, dense, &manifest, &payload);
}

#[test]
fn reverse_and_identical_regions() {
    let x = [0x55; 4096];
    let y = [0xaa; 4096];
    let xy = [x, y].concat();
    let yx = [y, x].concat();
    let a: Files = &[("layers", &xy), ("removed", b"abc"), ("empty", b"")];
    let b: Files = &[("added", &[17; 56]), ("layers", &yx), ("dir/empty", b"")];
    for (base, target, expected) in [(a, a, 0), (a, b, 56), (b, a, 3)] {
        let (manifest, payload, _) = difference(base, target);
        assert_eq!(payload.len(), expected, "shared blocks need no payload");
        let reversed: Vec<_> = base.iter().copied().rev().collect();
        exact(&reversed, target, &manifest, &payload);
    }
    let renamed: Files = &[("renamed", &xy)];
    let (manifest, payload, _) = difference(a, renamed);
    assert!(payload.is_empty());
    exact(a, renamed, &manifest, &payload);
}

proptest! {
    // Vary both the SHA padding boundary and where the shared prefix ends within a block.
    #[test]
    fn partial_block_round_trip(old in proptest::collection::vec(any::<u8>(), 0..160),
        tail in proptest::collection::vec(any::<u8>(), 0..120), edit in any::<usize>()) {
        let mut new = old.clone();
        if !old.is_empty() {
            new[edit % old.len()] ^= 1;
        }
        new.extend(tail);
        let a: Files = &[("file", &old)];
        let b: Files = &[("file", &new)];
        for (base, target) in [(a, b), (b, a)] {
            let (manifest, payload, _) = difference(base, target);
            exact(base, target, &manifest, &payload);
        }
    }
}
