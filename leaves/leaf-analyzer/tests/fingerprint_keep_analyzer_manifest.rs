//! Stored manifest and dictionary hashes must survive an analyzer upgrade.

use leaf_analyzer::analyzer::{
    AnalyzerAssetManifest as Asset, AnalyzerManifest, AnalyzerMode, LangPolicy,
    MultilingualAnalyzer, NormalizationPolicy, canonical_hash, canonical_hash_hex, canonical_json,
};
use sha2::{Digest, Sha256};

fn asset(size_bytes: u64, source: Option<&str>) -> Option<Asset> {
    Some(Asset {
        name: "ipadic".into(),
        version: "2.7.0".into(),
        sha256: "00".repeat(32),
        size_bytes,
        license: "Apache-2.0".into(),
        source: source.map(str::to_owned),
    })
}

fn fixture(
    version: &str,
    normalization: NormalizationPolicy,
    langs: impl IntoIterator<Item = (&'static str, Option<Asset>)>,
    channels: &[&str],
    stems: &[&str],
) -> AnalyzerManifest {
    let langs = langs
        .into_iter()
        .map(|(name, dict)| {
            let mode = if dict.is_some() {
                AnalyzerMode::Morphological
            } else {
                AnalyzerMode::Portable
            };
            (name.into(), LangPolicy { mode, dict })
        })
        .collect();
    AnalyzerManifest {
        analyzer_version: version.into(),
        normalization,
        langs,
        channels: channels.iter().copied().map(String::from).collect(),
        stemmer_langs: stems.iter().copied().map(String::from).collect(),
    }
}

#[test]
fn the_manifest_hash_keeps_main_bytes() {
    // SHA-256 of the compact UTF-8 JSON for each original compatibility fixture.
    let check = |manifest: AnalyzerManifest, expected: &str| {
        let json = serde_json::to_string(&manifest).unwrap();
        assert_eq!(canonical_json(&manifest).unwrap(), json);
        assert_eq!(manifest.canonical_json().unwrap(), json);
        let digest: [u8; 32] = Sha256::digest(&json).into();
        assert_eq!(canonical_hash(&manifest).unwrap(), digest);
        assert_eq!(manifest.canonical_hash().unwrap(), digest);
        assert_eq!(canonical_hash_hex(&manifest).unwrap(), expected, "{json}");
        assert_eq!(manifest.canonical_hash_hex().unwrap(), expected);
    };
    let off = NormalizationPolicy {
        nfkc: false,
        casefold: false,
        kana_fold: false,
        khmer_coeng: false,
        myanmar_zawgyi: false,
    };
    check(
        MultilingualAnalyzer::portable().manifest(),
        "1079fd5c993f5d18f88edc2b66a29a1bffeb0975eaacdf17e06cc6245f0fb79c",
    );
    check(
        fixture("", off.clone(), [], &[], &[]),
        "924195351557f8141e73c82294bb6e52585022db315a23bbd6b7ca32f351df69",
    );
    check(
        fixture("v4", Default::default(), [("", None)], &[""], &[""]),
        "cabd0bca003bc67d7849537cd6e33a9d98ae638e93284c8c1c92a4b2c03d1394",
    );
    check(
        fixture(
            "v4",
            Default::default(),
            [
                ("zh", asset(1, None)),
                ("*", None),
                ("ja", asset(2, Some(""))),
                ("ko", None),
            ],
            &["surface", "stem"],
            &["en", "de"],
        ),
        "f404d869f81b93d40eda1e7e8a566f0b17736e3245fa36e227482252952b07fe",
    );
    check(
        fixture(
            "v4-🇺🇦",
            off,
            [
                ("日本", asset(u64::MAX, Some("https://example.invalid/é"))),
                ("😀", None),
            ],
            &["\0", "\"quoted\"", "back\\slash"],
            &["\u{fffd}"],
        ),
        "6b788e0bf43dc1a8ec9f381cb5521a295b2c7a2ed6761cecf564f79cb09bff36",
    );
    check(
        fixture(
            "v3",
            Default::default(),
            [("ja", asset(0, None))],
            &["surface"],
            &[],
        ),
        "7ae19b518578d4bb507ff80c97380d0753ea4b295cfc256a77d215dda4ec545c",
    );
}

#[test]
fn directory_fingerprint_includes_names_and_contents_in_filename_order() {
    let dir = tempfile::tempdir().unwrap();
    let probe = || Asset::probe_directory("d", "v", "Apache-2.0", None, dir.path()).unwrap();
    let a = dir.path().join("a.bin");
    std::fs::write(dir.path().join("b.bin"), b"second").unwrap();
    std::fs::write(&a, b"first").unwrap();
    let original = probe();
    assert_eq!(original.size_bytes, 11);
    assert_eq!(
        original.sha256,
        "2a209c4cd9a44cbc75677175c5163839eedf45ac53fb0cc3671c1f2921a27c52"
    );
    std::fs::write(a, b"FIRST").unwrap();
    assert_ne!(probe().sha256, original.sha256);
}
