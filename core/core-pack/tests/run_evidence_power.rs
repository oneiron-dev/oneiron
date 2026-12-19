//! Integration tests for `gate.read_run_evidence` (`core_decls::grant::powers::READ_RUN_EVIDENCE`)
//! as a registered core power: declaration validation, build/install resolution without waiting,
//! install/upgrade widening diff, default closure, role-preset/carry/owner-open separation, and
//! default `CoreCalls` closure.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::{owner_open_key, powers, roles};
use core_memory::narrowed::NarrowedMemory;
use core_pack::{
    Declaration, RolePreset, Version, check_install, declaration_part, put_together, validate,
    widening, words,
};
use core_pack_api::run_evidence::{
    AttemptRef, EvidenceRef, ProducerFact, RunPage, RunWindow, TaskFact,
};
use core_pack_api::{
    BoundEnvelope, CarryDecl, CarryLive, CoreCalls, InnerCall, PortAnswer, PortCall,
    READ_MODELS_OF_ACTS, VerbDecl, VerbPattern, words as api_words,
};
use core_rows::memory::MemoryCalls;
use core_rows::scope::Moment;
use core_rows::store::{BlobHash, ByteRange, KindDecl, RowKey, Shape, View};
use proptest::prelude::*;

fn observer_decl(name: &str, version: Version, asks_read_run_evidence: bool) -> Declaration {
    let pack = Name::parse(name).expect("valid pack name");
    let kind_name = Name::parse(&format!("{name}.card")).expect("valid kind name");
    let table_name = Name::parse(&format!("{name}.card")).expect("valid table name");
    let mut decl = Declaration::new(pack, version);
    decl.kinds
        .push(KindDecl::new(kind_name, table_name, Shape::Table));
    if asks_read_run_evidence {
        decl.grant_asked.powers.insert(powers::READ_RUN_EVIDENCE);
    }
    decl
}

#[test]
fn read_run_evidence_is_registered_core_power_not_waiting_or_verb() {
    assert_eq!(
        powers::READ_RUN_EVIDENCE,
        Name::new("gate.read_run_evidence")
    );
    assert!(
        powers::CORE.contains(&powers::READ_RUN_EVIDENCE),
        "READ_RUN_EVIDENCE must be registered in powers::CORE",
    );
    assert_ne!(
        powers::READ_RUN_EVIDENCE,
        READ_MODELS_OF_ACTS,
        "run evidence power and personal model consent power stay separate",
    );
    assert_ne!(
        owner_open_key(powers::READ_RUN_EVIDENCE.as_str()),
        Some(powers::READ_RUN_EVIDENCE),
        "READ_RUN_EVIDENCE is not an owner-open setting key",
    );

    let core_decl = declaration_part();
    assert!(
        !core_decl
            .verbs
            .iter()
            .any(|v| v.name == powers::READ_RUN_EVIDENCE),
        "no new verb named gate.read_run_evidence is added to the core declaration",
    );

    let decl = observer_decl("observer", Version::new(1, 0, 0), true);
    validate(&decl).expect("declaration asking gate.read_run_evidence validates");

    let tables = put_together(&core_decl, std::slice::from_ref(&decl))
        .expect("build resolves gate.read_run_evidence as a real core power");
    assert!(
        tables.waiting.is_empty(),
        "gate.read_run_evidence must resolve immediately and never wait for another pack: {:?}",
        tables.waiting,
    );
    assert!(
        tables
            .role_presets
            .values()
            .all(|ps| !ps.contains(&powers::READ_RUN_EVIDENCE)),
        "no pack role preset may carry gate.read_run_evidence",
    );

    let core_only = put_together(&core_decl, &[]).expect("core alone builds");
    let waits = check_install(&core_only, &decl)
        .expect("check_install resolves gate.read_run_evidence without error");
    assert!(
        waits.is_empty(),
        "check_install must not leave gate.read_run_evidence waiting: {waits:?}",
    );
}

#[test]
fn misspelt_gate_power_is_refused_as_unknown_reference_unlike_real_power() {
    let core_decl = declaration_part();
    let mut typo = observer_decl("observer", Version::new(1, 0, 0), false);
    typo.grant_asked
        .powers
        .insert(Name::new("gate.read_run_evidenc"));
    validate(&typo).expect("shape itself is valid before resolution");

    let build_err = put_together(&core_decl, std::slice::from_ref(&typo))
        .expect_err("misspelt gate.* power must fail build resolution");
    assert_eq!(build_err.word, words::UNKNOWN_REFERENCE);

    let core_only = put_together(&core_decl, &[]).expect("core alone builds");
    let install_err = check_install(&core_only, &typo)
        .expect_err("misspelt gate.* power must fail check_install");
    assert_eq!(install_err.word, words::UNKNOWN_REFERENCE);

    // By contrast, a power under an absent third-party pack waits rather than resolving.
    let mut absent_pack = observer_decl("observer", Version::new(1, 0, 0), false);
    let absent_power = Name::new("absentpack.read_run_evidence");
    absent_pack.grant_asked.powers.insert(absent_power.clone());
    let tables = put_together(&core_decl, &[absent_pack]).expect("absent pack power waits");
    assert_eq!(
        tables
            .waiting
            .iter()
            .map(|u| u.name.clone())
            .collect::<Vec<_>>(),
        vec![absent_power],
    );
}

#[test]
fn install_and_upgrade_widening_surface_read_run_evidence_and_default_is_closed() {
    let empty = Declaration::new(Name::new("observer"), Version::new(0, 0, 0));
    let v1 = observer_decl("observer", Version::new(1, 0, 0), false);
    let v2 = observer_decl("observer", Version::new(1, 1, 0), true);

    assert!(
        !v1.grant_asked.powers.contains(&powers::READ_RUN_EVIDENCE),
        "default pack declaration does not ask gate.read_run_evidence",
    );

    let install_diff = widening(&empty, &v2);
    assert!(install_diff.powers.contains(&powers::READ_RUN_EVIDENCE));

    let upgrade_diff = widening(&v1, &v2);
    assert!(!upgrade_diff.is_empty());
    assert_eq!(
        upgrade_diff.powers.iter().cloned().collect::<Vec<_>>(),
        vec![powers::READ_RUN_EVIDENCE],
    );

    let same_diff = widening(&v2, &v2);
    assert!(same_diff.powers.is_empty());

    let narrow_diff = widening(&v2, &v1);
    assert!(narrow_diff.powers.is_empty());
}

#[test]
fn pack_cannot_grant_read_run_evidence_via_role_presets_or_carry() {
    let core_decl = declaration_part();

    // Role preset trying to grant gate.read_run_evidence to any non-Owner preset is refused.
    for role in [
        roles::DEPUTY,
        roles::ADMIN,
        roles::STEWARD,
        roles::MEMBER,
        roles::DELEGATE,
        roles::GUEST,
    ] {
        let mut decl = observer_decl("observer", Version::new(1, 0, 0), true);
        decl.words.role_presets.push(RolePreset {
            role,
            powers: vec![powers::READ_RUN_EVIDENCE],
        });
        let err = validate(&decl).expect_err("pack role preset cannot name core power");
        assert_eq!(err.word, words::NOT_UNDER_OWN_NAME);
        assert!(put_together(&core_decl, &[decl]).is_err());
    }

    // Carrying gate.read_run_evidence or gate.* is refused: it is a core power, not a carried verb.
    let mut bridge = observer_decl("bridge", Version::new(1, 0, 0), true);
    let entry = Name::new("bridge.run");
    bridge.verbs.push(VerbDecl::read(
        entry.clone(),
        Name::new("bridge.in"),
        Name::new("bridge.out"),
    ));
    bridge.carries.push(CarryDecl {
        entry,
        targets: vec![VerbPattern::Exact(powers::READ_RUN_EVIDENCE)],
        reads_only: true,
        live: CarryLive::Run,
    });
    assert!(
        put_together(&core_decl, &[bridge]).is_err(),
        "a carry declaration must not carry gate.read_run_evidence",
    );
}

struct ClosedPackCore;

impl CoreCalls for ClosedPackCore {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(Refusal::new(words::NOT_INSTALLED, "unused"))
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        PortAnswer::Refused(Refusal::new(words::NOT_INSTALLED, "unused"))
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(Refusal::new(words::NOT_INSTALLED, "unused"))
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(words::NOT_INSTALLED, "unused"))
    }
    fn memory(&self) -> &dyn MemoryCalls {
        &NarrowedMemory
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
}

#[test]
fn closed_default_core_calls_refuse_run_evidence_and_bind_with_no_receipt_read() {
    let p = Purpose::new("test.run_evidence_power");
    let task_id = Id::of(p, &[b"task"]);
    let attempt_id = Id::of(p, &[b"attempt"]);
    let source_id = Id::of(p, &[b"source"]);

    let core: &dyn CoreCalls = &ClosedPackCore;
    core.note_run_fact(ProducerFact::Task(TaskFact {
        task: task_id,
        attempt: Some(AttemptRef {
            attempt: attempt_id,
            work: None,
            generation: 1,
        }),
        result: None,
    }));

    let ask = RunWindow {
        from: Moment(0),
        to: Moment(100),
        after: None,
    };
    let read_err = core
        .run_evidence(&ask)
        .expect_err("default run_evidence must refuse");
    assert_eq!(read_err.word, api_words::NO_RECEIPT_READ);

    let anchor = RowKey::by_id(Name::new("observer.card"), Id::of(p, &[b"card"]));
    let bind_err = core
        .bind_run_source(&anchor, &[EvidenceRef::new(source_id)])
        .expect_err("default bind_run_source must refuse");
    assert_eq!(bind_err.word, api_words::NO_RECEIPT_READ);

    assert_eq!(core.run_of_act(), None);
    let models_err = core
        .models_of_persons_acts(Id::of(p, &[b"person"]), None)
        .expect_err("personal model consent stays closed and separate");
    assert_eq!(models_err.word, api_words::NO_RECEIPT_READ);
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn prop_asking_read_run_evidence_resolves_and_widens_for_any_valid_pack_name(
        suffix in "[a-z][a-z0-9_]{1,12}",
        from_ms in any::<u64>(),
        to_ms in any::<u64>(),
        seed in any::<u64>(),
    ) {
        let pack_name = format!("obs_{suffix}");
        let v1 = observer_decl(&pack_name, Version::new(1, 0, 0), false);
        let v2 = observer_decl(&pack_name, Version::new(2, 0, 0), true);
        validate(&v2).expect("valid pack asking READ_RUN_EVIDENCE");

        let core_decl = declaration_part();
        let tables = put_together(&core_decl, std::slice::from_ref(&v2))
            .expect("READ_RUN_EVIDENCE resolves for any valid pack");
        prop_assert!(tables.waiting.is_empty());

        let diff = widening(&v1, &v2);
        prop_assert!(diff.powers.contains(&powers::READ_RUN_EVIDENCE));

        let p = Purpose::new("test.run_evidence_power.prop");
        let receipt_id = Id::of(p, &[&seed.to_le_bytes()]);
        let window = RunWindow {
            from: Moment(from_ms),
            to: Moment(to_ms),
            after: Some((Moment(from_ms), receipt_id)),
        };
        let bytes = postcard::to_allocvec(&window).expect("encode RunWindow");
        let back: RunWindow = postcard::from_bytes(&bytes).expect("decode RunWindow");
        prop_assert_eq!(back, window);
        prop_assert_eq!(postcard::to_allocvec(&back).expect("re-encode"), bytes);

        let page = RunPage {
            items: Vec::new(),
            next: Some((Moment(to_ms), receipt_id)),
        };
        let page_bytes = postcard::to_allocvec(&page).expect("encode RunPage");
        let page_back: RunPage = postcard::from_bytes(&page_bytes).expect("decode RunPage");
        prop_assert_eq!(&page_back, &page);
        prop_assert_eq!(postcard::to_allocvec(&page_back).expect("re-encode"), page_bytes);
    }
}
