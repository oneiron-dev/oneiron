use super::laboratory::*;
use core_gate::core_body::part_a::setting::SET_AT_ROW;
use core_grant::words::MISSING_POWER;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{powers, roles};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::RowKey;
use pack_notes::forms::{KindNamed, KindSeen, Nothing, ReviewNextArgs};
use pack_notes::note_kinds::{Extraction, KindDefaults, Level, Retention, SHIPPED_KINDS, Seal};
use pack_notes::{keys, verbs, words};
use proofs_host::{Build, log_place, refused};

fn register(n: &mut Notes, name: &str) -> KindNamed {
    n.call(None, verbs::KIND_REGISTER, &kind(name, Level::Vault))
}

pub(super) fn set(n: &mut Notes, row: &RowKey, key: Name, value: Value) {
    let answer = n.set_kind(row, key, value);
    n.v.done_or_confirmed(answer, &SET_AT_ROW);
}

#[test]
fn both_kind_lists_require_create_and_resolve_the_same_registrations() {
    let decl = pack_notes::declaration();
    core_pack::validate(&decl).unwrap();
    for role in [roles::MEMBER, roles::DELEGATE, roles::ADMIN] {
        let preset = decl
            .words
            .role_presets
            .iter()
            .find(|p| p.role == role)
            .unwrap();
        assert!(preset.powers.contains(&verbs::CREATE));
        assert!(!preset.powers.contains(&verbs::KIND_LIST));
        for power in &preset.powers {
            assert!(
                decl.verbs.iter().any(|v| &v.power == power),
                "{role} {power}"
            );
        }
    }

    let mut n = Notes::open();
    register(&mut n, "brief");
    let caller = n.v.let_in("Bea", None);
    let aliases = [verbs::KIND_LIST, verbs::KINDS];
    n.grant(caller, &[verbs::LIST, powers::READ]);
    for verb in aliases.clone() {
        let declared = decl.verbs.iter().find(|v| v.name == verb).unwrap();
        assert_eq!(declared.power, verbs::CREATE);
        assert_eq!(n.no(Some(caller), verb, &Nothing {}), MISSING_POWER);
    }

    let author = n.v.let_in("Tia", None);
    n.grant(author, &[verbs::CREATE, powers::READ]);
    let [first, second] =
        aliases.map(|verb| n.call::<_, Vec<KindSeen>>(Some(author), verb, &Nothing {}));
    assert_eq!(first, second);
    assert_eq!(SHIPPED_KINDS.len(), 7);
    assert_eq!(first.len(), 8);
    for (name, _) in SHIPPED_KINDS {
        assert!(first.iter().any(|k| k.shipped && k.kind == name), "{name}");
    }
    assert!(first.iter().any(|k| !k.shipped && k.kind == "brief"));
}

fn unknown(n: &mut Notes, who: Who, guidance: &str) -> String {
    let kinds: Vec<KindSeen> = n.call(who, verbs::KIND_LIST, &Nothing {});
    let names: Vec<_> = kinds.iter().map(|k| k.kind.as_str()).collect();
    let args = note("reserch", "Plan", "Questions");
    let answer = n.answer(who, verbs::CREATE, &args);
    let refusal = refused(answer);
    assert_eq!(refusal.word, words::KIND_UNKNOWN);
    let listed = if names.len() <= 32 {
        names.join(", ")
    } else {
        assert_eq!(names.len(), 37);
        for omitted in &names[32..] {
            assert!(!refusal.why.contains(*omitted));
        }
        format!("{}, and 5 more", names[..32].join(", "))
    };
    assert_eq!(
        refusal.why,
        format!(
            "no kind of note \"reserch\" is in force here. In force: {listed} (notes.kind.list gives each with its defaults). {guidance}"
        )
    );
    refusal.why
}

const HUMAN: &str = "Register a new kind with notes.kind.register.";

#[test]
fn unknown_kind_explains_the_visible_choices_and_only_tells_people_to_register() {
    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    let bea = n.member("Bea");
    for who in [None, Some(bea)] {
        unknown(&mut n, who, HUMAN);
    }
    register(&mut n, "brief");
    let retired = register(&mut n, "retired");
    let _: KindNamed = n.call(None, verbs::KIND_ARCHIVE, &retired);
    let agent = n.v.agent("Scribe");
    n.grant(agent, &[verbs::CREATE, verbs::KIND_LIST, powers::READ]);
    let why = unknown(
        &mut n,
        Some(agent),
        "A new kind is registered by a person, or by a pack under its own name.",
    );
    for (name, _) in SHIPPED_KINDS {
        assert!(why.contains(name));
    }
    assert!(
        why.contains("brief") && !why.contains("retired") && !why.contains("notes.kind.register")
    );

    let mut n = Notes::open();
    for i in 1..=30 {
        register(&mut n, &format!("k{i:02}"));
    }
    assert!(unknown(&mut n, None, HUMAN).contains("and 5 more"));
}

#[test]
fn unknown_kind_guidance_is_project_scoped() {
    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    let [a, b] = ["acme_only", "birch_only"].map(|name| {
        n.at = n.v.start_project(name, log_place().world);
        register(&mut n, name);
        (n.at, name)
    });
    for ((at, here), (_, away)) in [(a, b), (b, a)] {
        n.at = at;
        let member = n.member(here);
        n.v.seat_on_project(at, member.person);
        for who in [None, Some(member)] {
            let why = unknown(&mut n, who, HUMAN);
            assert!(why.contains(here) && !why.contains(away), "{why}");
        }
    }
}

#[test]
fn read_workers_without_row_settings_refuse_every_affected_view() {
    use core_pack_api::base::register::Refusal;
    use core_pack_api::rows::memory::MemoryCalls;
    use core_pack_api::rows::store::{BlobHash, ByteRange, View};
    use core_pack_api::words::NO_SETTING_AT_ROW;
    use core_pack_api::{BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall};

    // Workers on an older CoreCalls interface can read memory but lack setting_at_row.
    struct Reader<'a>(&'a dyn CoreCalls);
    impl CoreCalls for Reader<'_> {
        fn call_verb(&self, name: &Name, input: &[u8]) -> InnerCall {
            self.0.call_verb(name, input)
        }
        fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
            self.0.stage_blob(bytes)
        }
        fn read_blob(
            &self,
            view: &dyn View,
            key: &RowKey,
            hash: &BlobHash,
            range: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            self.0.read_blob(view, key, hash, range)
        }
        fn call_port(
            &self,
            call: &PortCall,
            input: &[u8],
            bound: Option<&BoundEnvelope>,
        ) -> PortAnswer {
            self.0.call_port(call, input, bound)
        }
        fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer> {
            self.0.fill_outcome(call)
        }
        fn memory(&self) -> &dyn MemoryCalls {
            self.0.memory()
        }
    }
    let body = proofs_host::openings::overlaid(
        &pack_notes::declaration(),
        pack_notes::body(),
        |body, verb, cx, view, input, core| {
            [
                verbs::KINDS,
                verbs::KIND_LIST,
                verbs::BRIEF_VIEW,
                verbs::REVIEW_NEXT,
            ]
            .contains(verb)
            .then(|| body.call(verb, cx, view, input, &Reader(core)))
        },
    );
    let mut n = Notes::with_body(Build::default(), body);
    n.v.never_ask_for_reversible_work();
    register(&mut n, "memo");
    let writer = Some(n.member("Writer"));
    let id = n.write(writer, &note("memo", "Depth", "two metres"));
    for verb in [verbs::KINDS, verbs::KIND_LIST] {
        assert_eq!(n.no(None, verb, &Nothing {}), NO_SETTING_AT_ROW);
    }
    assert_eq!(n.no(None, verbs::BRIEF_VIEW, &named(id)), NO_SETTING_AT_ROW);
    assert_eq!(
        n.no(None, verbs::REVIEW_NEXT, &ReviewNextArgs::default()),
        NO_SETTING_AT_ROW
    );
}

#[test]
fn legacy_archived_shipped_kinds_keep_settings_but_retired_custom_kinds_are_unavailable() {
    use core_pack_api::rows::{
        form,
        store::{Change, Op, View},
    };
    use serde::Serialize;
    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    n.at = n.v.start_project("Project", log_place().world);
    let mut observation = kind("observation", Level::Relationship);
    observation.extraction = Extraction::Allowed;
    let _: KindNamed = n.call(None, verbs::KIND_REGISTER, &observation);
    for name in ["conduct", "brief", "memo"] {
        register(&mut n, name);
    }
    let kinds: Vec<KindSeen> = n.call(None, verbs::KINDS, &Nothing {});
    let registered = |name: &str| {
        kinds
            .iter()
            .find(|k| k.kind == name)
            .unwrap()
            .key
            .as_ref()
            .unwrap()
    };
    let observation = registered("observation");
    let conduct = registered("conduct");
    let brief = registered("brief");
    for (row, key, value) in [
        (observation, keys::KIND_SEAL, "granted"),
        (observation, keys::KIND_LEVEL, "explicit_only"),
        (conduct, keys::KIND_SEAL, "writer"),
        (brief, keys::KIND_SEAL, "granted"),
    ] {
        set(&mut n, row, key, Value::Text(value.into()));
    }
    set(
        &mut n,
        observation,
        keys::KIND_ARCHIVE_AFTER,
        Value::Int(30),
    );
    let _: KindNamed = n.call(
        None,
        verbs::KIND_ARCHIVE,
        &KindNamed {
            kind: "brief".into(),
        },
    );

    // Current Gates reject archiving shipped kinds. Reopen a vault with legacy records.
    #[derive(Serialize)]
    struct Legacy {
        name: String,
        defaults: KindDefaults,
        archived: bool,
    }
    n.v.close();
    {
        let (store, mut writer) = n.v.machine.closed_store_with_writer();
        let view = store.snapshot();
        let ops = [observation, conduct]
            .into_iter()
            .map(|key| {
                let mut row = view.get(key).unwrap();
                row.body = form::encode(&Legacy {
                    name: row.field_in_form("name").unwrap(),
                    defaults: row.field_in_form("defaults").unwrap(),
                    archived: true,
                })
                .unwrap();
                Op::Put {
                    key: key.clone(),
                    row,
                }
            })
            .collect();
        writer
            .apply(Change {
                expects: vec![],
                ops,
            })
            .unwrap();
    }
    n.v.reopen();
    let visible: Vec<KindSeen> = n.call(None, verbs::KIND_LIST, &Nothing {});
    for item in &visible {
        if ["observation", "conduct", "memo"].contains(&item.kind.as_str()) {
            assert_eq!(item.key.as_ref(), Some(registered(&item.kind)));
        }
    }
    let get = |name: &str| visible.iter().find(|k| k.kind == name).unwrap();
    let obs = get("observation");
    assert!(obs.shipped);
    assert_eq!((obs.seal, obs.level), (Seal::Granted, Level::ExplicitOnly));
    assert_eq!(
        (obs.retention, obs.archive_after_days),
        (Retention::ArchiveAfterDays, Some(30))
    );
    let active = get("memo");
    assert!(!active.shipped);
    assert_eq!((active.seal, active.level), (Seal::Writer, Level::Vault));
    assert_eq!(
        (active.extraction, active.retention),
        (Extraction::AfterSeal, Retention::Durable)
    );
    assert_eq!(active.archive_after_days, None);
    assert!(get("conduct").shipped);
    assert_eq!(get("conduct").seal, Seal::Writer);
    assert!(!visible.iter().any(|k| k.kind == "brief"));
    assert_eq!(
        n.no(None, verbs::CREATE, &note("brief", "Plan", "work")),
        words::KIND_UNKNOWN
    );
    for name in ["observation", "conduct", "diary"] {
        let args = KindNamed { kind: name.into() };
        assert_eq!(
            n.no(None, verbs::KIND_ARCHIVE, &args),
            words::REFUSED_BY_RULE
        );
    }
}
