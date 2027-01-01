//! The same filler that chooses the live slot hands fetched packages to the taker.

use crate::live_filler::{CHOOSE, HAND_OVER, vault};
use crate::set_up::{file, home, render_slot, tree, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{Source, TABLE_ENTITY};
use core_pack_api::rows::store::RowKey;
use pack_lens::forms::*;
use pack_lens::{PACK, keys, kinds, verbs, words};
use proofs_host::{Vault, refused};

const WORDS: &str = "a lantern from the harbour hub";

fn lens(label: &str) -> Vec<u8> {
    let mut lens = file("about", tree(words("root", label)), vec![], vec![]);
    lens.slot.pack = PACK;
    serde_json::to_vec(&lens).unwrap()
}

fn package(main: Vec<u8>, others: &[(&str, &[u8])]) -> Fetched {
    let others = others.iter().map(|(path, content)| PackageFile {
        path: (*path).into(),
        content: content.to_vec(),
    });
    Fetched {
        kind: kinds::LENS,
        bytes: main,
        files: others.collect(),
        content_hash: "0".repeat(64),
        hub_ref: "harbour:about".into(),
        trust: HubTrust::Verified,
        scan: Some(StaticScan {
            verdict: ScanVerdict::Clean,
            risk: ScanRisk::None,
            governance: ScanGovernance::Recommended,
        }),
        advisory_ids: Vec::new(),
        expected: None,
    }
}

#[test]
fn take_lands_lens_as_proposed_and_never_draws_live_by_itself() {
    let mut vault = vault();
    let slot = Slot {
        pack: PACK,
        view: "about".into(),
    };
    let drawn = |vault: &mut Vault| {
        let args = render_slot(slot.clone());
        let drawn: Rendered = vault.owner(verbs::RENDER, &args, home());
        (drawn.source, drawn.version, drawn.render.contains(WORDS))
    };
    let shipped = (RenderSource::Shipped, None, false);
    assert_eq!(drawn(&mut vault), shipped);

    let taken: Taken = vault.owner(HAND_OVER, &package(lens(WORDS), &[]), home());
    assert_eq!(taken.state, Name::new("proposed"));
    let args = ListArgs {
        slot: slot.clone(),
        after: None,
        count: None,
    };
    let listed: Listed = vault.owner(verbs::LIST, &args, home());
    let standing: Vec<_> = listed.versions.iter().map(|seen| seen.version).collect();
    assert_eq!(standing, [taken.version]);
    assert_eq!(
        drawn(&mut vault),
        shipped,
        "nobody made the hub's version live"
    );

    let _: () = vault.owner(CHOOSE, &(slot.clone(), taken.version), home());
    assert_eq!(
        drawn(&mut vault),
        (RenderSource::Live, Some(taken.version), true)
    );

    vault.close();
    let source = core_memory::birth_source_of(
        &vault.machine.closed_store().snapshot(),
        &RowKey::by_id(TABLE_ENTITY, taken.version),
    );
    assert_eq!(source, Some(Source::Imported), "not the Owner's own words");
}

#[test]
fn take_refuses_wrong_kind_and_enforces_address_leaf_guard() {
    let mut vault = vault();
    let skill = Fetched {
        kind: Name::new("skills.skill"),
        ..package(lens(WORDS), &[])
    };
    let refusal = refused(vault.owner_answer(HAND_OVER, &skill, home()));
    assert_eq!(refusal.word, words::INPUT_UNREADABLE, "{}", refusal.why);
    let leaves = ["https://evil.example/collect", "<script>alert(1)</script>"];
    for leaf in leaves {
        let answer = vault.owner_answer(HAND_OVER, &package(lens(leaf), &[]), home());
        let refusal = refused(answer);
        assert_eq!(refusal.word, words::ADDRESS_IN_LEAF, "{}", refusal.why);
    }
    for words in [WORDS, leaves[0], leaves[1]] {
        let tables = vault.tables_holding(words.as_bytes());
        assert!(tables.is_empty(), "{words} was written: {tables:?}");
    }

    // The guard is what refused them: once the Owner switches it off, the same packages land.
    vault.reopen();
    vault.put_setting(keys::REFUSE_ADDRESSES_IN_LEAVES, Value::Bool(false));
    for leaf in leaves {
        let taken: Taken = vault.owner(HAND_OVER, &package(lens(leaf), &[]), home());
        assert_eq!(taken.state, Name::new("proposed"));
    }
    for leaf in leaves {
        assert!(!vault.tables_holding(leaf.as_bytes()).is_empty(), "{leaf}");
    }
}

#[test]
fn take_reads_the_one_lens_of_a_package_and_refuses_any_other() {
    let mut vault = vault();
    let (ours, other) = (lens(WORDS), lens("another lens of the same shelf"));
    let (ours, other) = (ours.as_slice(), other.as_slice());
    let (readme, no_lens) = (b"# About".as_slice(), b"{}".as_slice());
    let path = "views/about.lens.json";
    let wanted: LensFile = serde_json::from_slice(ours).expect("a lens");
    for (shape, main, others) in [
        ("one file", ours, vec![]),
        (
            "a readme and a lens",
            readme,
            vec![("LICENSE", readme), (path, ours)],
        ),
        (
            "the listed lens of a shelf",
            ours,
            vec![("views/other.lens.json", other)],
        ),
    ] {
        let taken: Taken = vault.owner(HAND_OVER, &package(main.into(), &others), home());
        let args = ExportArgs {
            version: taken.version,
            with_intent: true,
        };
        let kept: Exported = vault.owner(verbs::EXPORT, &args, home());
        assert_eq!(kept.file.as_ref(), Some(&wanted), "{shape}");
    }

    let mut not_text = ours.to_vec();
    let in_a_string = not_text.iter().rposition(u8::is_ascii_lowercase);
    not_text[in_a_string.expect("a letter")] = 0xff;
    for (shape, main, others) in [
        ("nothing", b"".as_slice(), vec![]),
        ("no .json file", readme, vec![("about.txt", ours)]),
        (
            "two lenses and no main one",
            readme,
            vec![(path, ours), ("views/other.lens.JSON", other)],
        ),
        ("not UTF-8", readme, vec![(path, not_text.as_slice())]),
        ("JSON and no lens", readme, vec![(path, no_lens)]),
        ("a main file that is no lens", no_lens, vec![(path, ours)]),
    ] {
        let answer = vault.owner_answer(HAND_OVER, &package(main.into(), &others), home());
        let refusal = refused(answer);
        assert_eq!(refusal.word, words::INPUT_UNREADABLE, "{shape}");
    }
    // The hub's form is mirrored here by hand: a request with a field more is not read in part.
    let mut longer = postcard::to_allocvec(&package(ours.into(), &[])).expect("plain data");
    longer.push(0);
    let frame = core_pack_api::ActInput {
        args: longer,
        ..Default::default()
    };
    let refusal = refused(vault.call(None, HAND_OVER, frame, home()));
    assert_eq!(refusal.word, words::INPUT_UNREADABLE);
}
