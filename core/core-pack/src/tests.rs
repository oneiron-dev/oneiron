mod role_presets;

use super::*;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::schedule::{JobDecl, When};
use core_rows::scope::{Moment, Place};
use core_decls::secret::{RequestClass, RequestShape};
use core_decls::setting::{CompareRule, KeyDecl, Loss, Value};
use core_rows::store::{Batch, Change, KindDecl, Shape, Stamp, View};
use core_store::{Store, WriteHandle};
use std::collections::BTreeSet;

const WORLD: Purpose = Purpose::new("test.world");

pub(crate) fn place() -> Place {
    Place::whole_world(Id::of(WORLD, &[]))
}
pub(crate) fn stamp() -> Stamp {
    let x = Id::of(WORLD, &[b"x"]);
    Stamp { who: x, when: Moment(1), basis: x, machine: x }
}
pub(crate) fn apply(w: &mut WriteHandle, b: Batch) {
    w.apply(Change::from_batch(b, &stamp())).expect("the batch applies");
}
fn n(s: &'static str) -> Name {
    Name::new(s)
}

/// The core's own declaration for the tests: Pack's part, a key, and a word of Setting's notion.
pub(crate) fn core() -> Declaration {
    let mut d = declaration_part();
    d.keys.push(KeyDecl::new(n("setting.test_cadence"), Value::Int(60_000), Value::Int(60_000), CompareRule::LargerIsStricter));
    d
}

/// A pack that carries compiled code and declares one of everything.
pub(crate) fn mail(version: Version) -> Declaration {
    let mut d = Declaration::new(n("mail"), version);
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(n("mail.message"), n("mail.message"), Shape::Table)];
    d.effects = vec![EffectDecl { name: n("mail.send"), guarded: false }];
    let mut send = VerbDecl::write(
        n("mail.message.send"),
        n("mail.draft"),
        n("mail.receipt"),
        n("checkin.class.outbound_send"),
        Undo::ByVerbWithin { verb: n("mail.message.recall"), window: n("mail.undo_window") },
        &[n("mail.send")],
    );
    send.losses = vec![Loss::MoneyLeaving, Loss::SecretLeaving];
    send.money = Some(MoneyOut { quote: Quote::Setting { key: n("mail.price"), unit: n("credit") }, payer: PayerLine::Input });
    send.place = PlaceFrom::Input;
    send.shows_to = ShownTo::Input { people: true, contacts: true };
    let recall = VerbDecl::write(n("mail.message.recall"), n("mail.receipt"), n("mail.receipt"), n("checkin.class.reversible_work"), Undo::Unstated, &[n("mail.send")]);
    d.verbs = vec![send, recall, VerbDecl::read(n("mail.message.list"), n("mail.query"), n("mail.list"))];
    d.keys = vec![
        KeyDecl::new(n("mail.undo_window"), Value::Int(30_000), Value::Int(0), CompareRule::SmallerIsStricter),
        KeyDecl::new(n("mail.price"), Value::Int(1), Value::Int(0), CompareRule::SmallerIsStricter),
    ];
    d.jobs = vec![JobDecl::new(n("mail.sweep"), When::Setting(n("setting.test_cadence")))];
    d.hooks = vec![HookDecl {
        name: n("mail.audit"),
        at: HookAt::After(VerbSelector { verbs: vec![VerbPattern::Under(n("mail"))], keys: vec![] }),
        actors: vec![],
        priority: 0,
        outcomes: vec![OutcomeKind::Annotate],
    }];
    d.words = Words {
        purposes: vec![n("mail.message_id")],
        receipt_words: vec![n("mail.sent")],
        error_words: vec![n("mail.bounced")],
        role_presets: vec![RolePreset { role: n("member"), powers: vec![n("mail.message.list")] }],
    };
    d.grant_asked.powers = [n("mail.message.list")].into_iter().collect();
    d.hears = vec![n("mail.message")];
    d.files = vec![FileDecl::of("skills/mail/SKILL.md", b"# Mail\n")];
    d.requests.shapes = vec![RequestShape { host: "smtp.example".into(), method: "POST".into(), path: "/send".into(), class: RequestClass::Send }];
    d
}

/// A pack of words and data only.
pub(crate) fn notes() -> Declaration {
    let mut d = Declaration::new(n("notes"), Version::new(1, 0, 0));
    d.kinds = vec![KindDecl::new(n("notes.note"), n("notes.note"), Shape::Table)];
    d.words.error_words = vec![n("notes.too_long")];
    d
}

/// The person who installs a pack in these tests.
pub(crate) fn installer() -> core_decls::grant::Holder {
    core_decls::grant::Holder::person(Id::of(Purpose::new("test.pack.give"), &[b"installer"]))
}

pub(crate) fn refused_with(r: Result<impl std::fmt::Debug, Refusal>, word: Name) -> Refusal {
    match r {
        Err(e) => {
            assert_eq!(e.word, word, "refused with {e}");
            e
        }
        Ok(v) => panic!("expected a refusal ending in {word}, got {v:?}"),
    }
}

// ---------------------------------------------------------------------------------------------
// The table
// ---------------------------------------------------------------------------------------------

#[test]
fn pack_life_has_no_faults_and_names_every_invariant_it_keeps() {
    assert!(PACK_LIFE.faults(INVARIANTS).is_empty(), "{:?}", PACK_LIFE.faults(INVARIANTS));
    assert!(!PACK_LIFE.is_end(PackState::Absent));
    assert_eq!(PACK_LIFE.ends(PackState::Absent, PackMove::Install), vec![PackState::Active, PackState::Candidate]);
}

#[test]
fn words_kinds_and_the_part_of_the_core_hold_together() {
    assert!(words().iter().all(|w| w.is_under(&NOTION)));
    assert_eq!(words().iter().collect::<BTreeSet<_>>().len(), words().len());
    assert!(kinds().iter().all(KindDecl::travels), "every machine holds the catalogue");
    validate(&declaration_part()).expect("Pack's part of the core's declaration is valid");
    assert!(put_together(&core(), &[]).is_ok());
}

// ---------------------------------------------------------------------------------------------
// The declaration, its canonical form and its hash
// ---------------------------------------------------------------------------------------------

#[test]
fn a_declaration_has_one_canonical_form_and_one_hash() {
    let a = mail(Version::new(1, 0, 0));
    let mut b = a.clone();
    b.verbs.reverse();
    b.keys.reverse();
    b.words.receipt_words.push(n("mail.queued"));
    b.words.receipt_words.reverse();
    let mut a2 = a.clone();
    a2.words.receipt_words.push(n("mail.queued"));
    assert_eq!(a2.encode(), b.encode(), "the order of lists changes nothing");
    assert_eq!(a2.content_hash(), b.content_hash());
    assert_ne!(a.content_hash(), a2.content_hash(), "a new word is a new hash");
    assert_eq!(a.content_hash(), ContentHash(core_base::fingerprint::file_hash(&a.encode())), "a plain hash of the canonical bytes");

    let back = Declaration::decode(&a.encode()).expect("canonical bytes read back");
    assert_eq!(back, a.canonical());
    // Bytes that decode but are not the canonical form are refused: one declaration, one hash.
    let mut out_of_order = a.canonical();
    out_of_order.verbs.swap(0, 1);
    let mut loose = vec![DECLARATION_FORMAT];
    loose.extend(postcard::to_allocvec(&out_of_order).unwrap());
    refused_with(Declaration::decode(&loose), words::DECLARATION_UNREADABLE);
    refused_with(Declaration::decode(&[9, 1, 2]), words::DECLARATION_UNREADABLE);
}

#[test]
fn up2_pack_empty_intent_and_brings_preserve_exact_bytes_and_pin() {
    let empty = Declaration::new(n("sample"), Version::new(1, 0, 0));
    let why = "Keep related material together.";
    let mut decl = empty.clone();
    decl.intent = Some(why.into());
    decl.brings = vec![notes().pin(), mail(empty.version).pin()];

    // Rebuild the old named record without either tail field. This pack has no binary
    // fields once the pins are removed, so the map encodes directly in the stored form.
    let mut old = serde_json::to_value(&decl).unwrap();
    let fields = old.as_object_mut().unwrap();
    fields.remove("intent").unwrap();
    fields.remove("brings").unwrap();
    let before = core_rows::form::encode(&old).unwrap();
    let hash = ContentHash::of(&before);
    assert_eq!(empty.encode(), before);
    assert_eq!(empty.content_hash(), hash);
    let before_pin = Pin {
        name: empty.name.clone(),
        version: empty.version,
        hash,
    };
    assert_eq!(empty.pin(), before_pin);
    assert_eq!(Declaration::decode_pinned(&before, &hash).unwrap(), empty);
    assert_eq!(empty.intent(), None);
    assert!(!empty.is_bundle());

    let mut reversed = decl.clone();
    reversed.brings.reverse();
    assert_eq!(decl.pin(), reversed.pin());
    let pack_md = format!(
        "---\nname: sample\nversion: 1.0.0\ndescription: A set.\n\
         intent: \"{why}\"\nbrings: {}\n---\n",
        serde_json::to_string(&decl.brings).unwrap()
    );
    assert_eq!(manifest::parse(&pack_md).unwrap().declaration, decl);
    for item in [
        Declaration {
            brings: vec![],
            ..decl.clone()
        },
        Declaration {
            intent: None,
            ..decl.clone()
        },
        decl,
    ] {
        assert_ne!(item.content_hash(), hash);
        assert_eq!(
            Declaration::decode(&item.encode()).unwrap(),
            item.canonical()
        );
    }
}

#[test]
fn up2_pack_validate_checks_intent_brings_and_bundle_declarations() {
    let mut decl = Declaration::new(n("sample"), Version::new(1, 0, 0));
    let own = decl.pin();
    decl.brings.push(notes().pin());
    decl.intent = Some("Gather material.\n\tKeep it together.".into());
    assert!(decl.is_bundle());
    validate(&decl).unwrap();
    decl.body = BodyForm::Compiled;
    assert!(!decl.is_bundle());
    decl.body = BodyForm::None;

    decl.intent = Some("é".repeat(1_024));
    validate(&decl).unwrap();
    decl.intent.as_mut().unwrap().push('x');
    refused_with(validate(&decl), words::DECLARATION_UNREADABLE);
    for bad in [" \t\n", "why\r", "x\0y", "x\x7f"] {
        decl.intent = Some(bad.into());
        refused_with(validate(&decl), words::DECLARATION_UNREADABLE);
    }
    decl.intent = None;
    let mut newer = notes();
    newer.version.patch += 1;
    decl.brings.push(newer.pin());
    refused_with(validate(&decl), words::DECLARED_TWICE);
    decl.brings = vec![own];
    refused_with(validate(&decl), words::DECLARATION_UNREADABLE);
    for reserved in [CORE, NOTION] {
        decl.brings[0].name = reserved;
        refused_with(validate(&decl), words::RESERVED_NAME);
    }
}

#[test]
fn up2_pack_shipped_members_groups_nested_trees_and_rejects_traversal() {
    let mut decl = notes();
    decl.files = vec![
        FileDecl::of("sets/b/index", b"B"),
        FileDecl::of("sets/a/sub/page", b"inside"),
        FileDecl::of("PACK.md", b"root"),
        FileDecl::of("cards/a/index", b"A"),
        FileDecl::of("sets/index", b"directory"),
        FileDecl::of("sets/a/index", b"A"),
    ];
    let all = shipped_members(&decl).unwrap();
    let names: Vec<_> = all
        .iter()
        .map(|m| (m.folder.as_str(), m.name.as_str()))
        .collect();
    assert_eq!(names, [("cards", "a"), ("sets", "a"), ("sets", "b")]);
    let sets = shipped_members_under(&decl, "sets").unwrap();
    assert_eq!(sets, all[1..]);
    let files = &sets[0].files;
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].rel_path, "index");
    assert_eq!(files[1].rel_path, "sub/page");
    assert_eq!(files[1].file, decl.files[1]);

    let digest = member_digest(&sets[0]);
    decl.files.reverse();
    let reordered = shipped_members(&decl).unwrap();
    assert_eq!(member_digest(&reordered[1]), digest);
    let mut changed = sets[0].clone();
    changed.files[1].file.hash = ContentHash::of(b"edited");
    assert_ne!(member_digest(&changed), digest);
    for folder in ["", ".", "..", "a..b", "sets/a", "a\\b", "bad\0"] {
        refused_with(shipped_members_under(&decl, folder), words::FILE_PATH);
    }
    for path in [
        "a/b/../x", "/a/b/x", "a//b/x", "a/./x", "a/b/", "a\\b", "bad\0", "C:/b/x", "",
    ] {
        decl.files = vec![FileDecl::of(path, b"")];
        refused_with(shipped_members(&decl), words::FILE_PATH);
        refused_with(validate(&decl), words::FILE_PATH);
    }
}

// ---------------------------------------------------------------------------------------------
// validate
// ---------------------------------------------------------------------------------------------

#[test]
fn validate_refuses_a_verb_that_can_make_money_leave_and_says_no_quote() {
    let mut d = mail(Version::new(1, 0, 0));
    d.verbs[0].money = None;
    refused_with(validate(&d), words::MONEY_WITHOUT_QUOTE);
    let mut d = mail(Version::new(1, 0, 0));
    d.verbs[0].losses.retain(|l| *l != Loss::MoneyLeaving);
    refused_with(validate(&d), words::MONEY_WITHOUT_QUOTE);
}

#[test]
fn a_verb_that_names_no_way_to_be_undone_holds_on_silence_as_data() {
    let d = mail(Version::new(1, 0, 0));
    let t = put_together(&core(), &[d]).expect("a build");
    let entry = |v: &'static str| t.verbs.get(&n(v)).expect("declared").holds_on_silence;
    assert!(entry("mail.message.recall"), "unstated: holds on silence");
    assert!(!entry("mail.message.send"), "undone within its window: goes ahead on silence");
    assert!(!entry("mail.message.list"), "a read is never asked");
}

#[test]
fn validate_refuses_hook_outcomes_their_point_does_not_allow() {
    let mut d = mail(Version::new(1, 0, 0));
    d.hooks[0].outcomes.push(OutcomeKind::Rewrite);
    refused_with(validate(&d), words::HOOK_OUTCOME_NOT_ALLOWED);
    let mut d = mail(Version::new(1, 0, 0));
    d.hooks[0].at = HookAt::Host { moment: HostMoment::Compact, phase: Phase::Before };
    d.hooks[0].outcomes = vec![OutcomeKind::Skip];
    refused_with(validate(&d), words::HOOK_OUTCOME_NOT_ALLOWED);
    let mut d = mail(Version::new(1, 0, 0));
    d.hooks[0].at = HookAt::Before(VerbSelector { verbs: vec![VerbPattern::Exact(n("setting.set"))], keys: vec![n("grant.role_scope")] });
    d.hooks[0].outcomes = vec![OutcomeKind::Ask];
    refused_with(validate(&d), words::NOT_UNDER_OWN_NAME);
}

/// A pack states the shape of a form of its own, and once: a form of the core's or of another pack's is refused, for
/// its owner states its shape, and so is a second shape under one name, the same one or another.
#[test]
fn validate_refuses_a_form_that_is_not_the_packs_own_or_is_declared_twice() {
    use crate::declaration::{FormDecl, FormShape};
    let form = |name, shape| FormDecl {
        name: n(name),
        shape,
    };
    let declaring = |forms| {
        let mut d = notes();
        d.forms = forms;
        validate(&d)
    };
    let text = || form("notes.text", FormShape::Text);
    let count = form("notes.count", FormShape::U32);
    declaring(vec![text(), count]).expect("two forms of the pack's own");
    for not_its_own in ["memory.record", "mail.draft", "notes2.note"] {
        let forms = vec![form(not_its_own, FormShape::Text)];
        refused_with(declaring(forms), words::NOT_UNDER_OWN_NAME);
    }
    for second in [FormShape::Text, FormShape::U32] {
        let forms = vec![text(), form("notes.text", second)];
        refused_with(declaring(forms), words::DECLARED_TWICE);
    }
}

/// A pack says plain facts of its own verbs and its own kinds, each once: a mark on another's verb, or letters for
/// another's kind, would speak for their owner.
#[test]
fn validate_refuses_a_mark_or_a_citation_that_is_not_of_the_packs_own_or_is_said_twice() {
    use core_pack_api::{Citation, VerbMark};
    let saying = |marks: &[(&'static str, VerbMark)], cited: &[(&'static str, Citation)]| {
        let mut d = notes();
        d.verb_marks = marks.iter().map(|(verb, mark)| (n(verb), *mark)).collect();
        d.cited = cited.iter().map(|(kind, citation)| (n(kind), citation.clone())).collect();
        validate(&d)
    };
    let (lists, beside) = (VerbMark::ListsRows, VerbMark::ReadBeside);
    let letters = Citation::As("no".into());
    let marks = [("notes.list", lists), ("notes.list", beside)];
    let own = saying(&marks, &[("notes.note", letters.clone())]);
    own.expect("facts of the pack's own");
    for not_its_own in ["memory.record", "mail.message", "notes2.note"] {
        refused_with(saying(&[(not_its_own, lists)], &[]), words::NOT_UNDER_OWN_NAME);
        refused_with(saying(&[], &[(not_its_own, letters.clone())]), words::NOT_UNDER_OWN_NAME);
    }
    refused_with(saying(&[("notes.list", lists); 2], &[]), words::DECLARED_TWICE);
    let two_ways = [("notes.note", letters), ("notes.note", Citation::NotAThing)];
    refused_with(saying(&[], &two_ways), words::DECLARED_TWICE);
}

#[test]
fn armers_program_marks_require_own_declarations_and_a_single_runner_verb() {
    use core_pack_api::{KindMark, VerbMark};
    use core_rows::memory::TABLE_ENTITY;
    use core_rows::store::{KindDecl, Shape};

    let mut skills = Declaration::new(n("skills"), Version::new(1, 0, 0));
    skills.kinds.push(KindDecl::new(
        n("skills.skill"),
        TABLE_ENTITY,
        Shape::Entity { document: None },
    ));
    skills.kind_marks.push((n("skills.skill"), KindMark::ArmersProgramSkill));
    validate(&skills).expect("entity kind marked ArmersProgramSkill");

    let mut wrong_table = notes();
    wrong_table.kind_marks.push((n("notes.note"), KindMark::ArmersProgramSkill));
    refused_with(validate(&wrong_table), words::UNKNOWN_REFERENCE);

    let mut foreign = skills.clone();
    foreign.kind_marks.push((n("other.skill"), KindMark::ArmersProgramSkill));
    refused_with(validate(&foreign), words::NOT_UNDER_OWN_NAME);

    let mut dup_kind = skills.clone();
    dup_kind.kind_marks.push((n("skills.skill"), KindMark::ArmersProgramSkill));
    refused_with(validate(&dup_kind), words::DECLARED_TWICE);

    let runner_pack = |pack: &'static str, verb: &'static str| {
        let mut d = Declaration::new(n(pack), Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.verbs.push(VerbDecl::read(n(verb), n("f.in"), n("f.out")));
        d.runs_caller_program.push(n(verb));
        d.verb_marks.push((n(verb), VerbMark::RunsArmersProgram));
        d
    };

    let mut missing_caller_prog = runner_pack("runner", "runner.exec");
    missing_caller_prog.runs_caller_program.clear();
    refused_with(validate(&missing_caller_prog), words::UNKNOWN_REFERENCE);

    let a = runner_pack("runner_a", "runner_a.exec");
    let b = runner_pack("runner_b", "runner_b.exec");
    let tables = put_together(&core(), &[skills, a.clone()]).expect("single runner + skill");
    assert!(tables.has_kind_mark(&n("skills.skill"), KindMark::ArmersProgramSkill));
    refused_with(put_together(&core(), &[a, b]), words::DECLARED_TWICE);
}

/// The core reads a person's face and pack file probes by what a pack says of the files it keeps,
/// so all of it is the pack's own and of the sort the core reads it as.
#[test]
fn a_kind_of_file_is_made_of_kinds_and_a_read_its_pack_declares_and_is_said_once() {
    use core_pack_api::FileKindDecl;
    use core_rows::memory::TABLE_ENTITY;

    let paper = FileKindDecl {
        kind: n("notes.paper"),
        version_kind: n("notes.note"),
        number_field: "nth".into(),
        bytes_field: "ink".into(),
        archived_field: "put_away".into(),
        read_verb: n("notes.look"),
    };
    let keeping = |file_kinds: &[FileKindDecl]| {
        let mut d = notes();
        d.body = BodyForm::Compiled;
        let entity = Shape::Entity { document: None };
        d.kinds.push(KindDecl::new(n("notes.paper"), TABLE_ENTITY, entity));
        d.effects = vec![EffectDecl {
            name: n("notes.rows"),
            guarded: false,
        }];
        let keep = VerbDecl::write(
            n("notes.keep"),
            n("f.in"),
            n("f.out"),
            n("checkin.class.reversible_work"),
            Undo::Unstated,
            &[n("notes.rows")],
        );
        d.verbs = vec![VerbDecl::read(n("notes.look"), n("f.in"), n("f.out")), keep];
        d.file_kinds = file_kinds.to_vec();
        d
    };
    let own = keeping(std::slice::from_ref(&paper));
    let tables = put_together(&core(), &[own]).expect("a kind of file of the pack's own");
    assert_eq!(tables.file_kinds.get(&paper.kind), Some(&(n("notes"), paper.clone())));

    let changed = |change: fn(&mut FileKindDecl)| {
        let mut file = paper.clone();
        change(&mut file);
        validate(&keeping(&[file]))
    };
    // A table is no file, an entity is no table of versions, a write is no read, foreign names are refused,
    // empty or duplicated version fields are refused, and a file kind is declared once.
    refused_with(changed(|file| file.kind = n("notes.note")), words::UNKNOWN_REFERENCE);
    refused_with(changed(|file| file.version_kind = n("notes.paper")), words::UNKNOWN_REFERENCE);
    refused_with(changed(|file| file.read_verb = n("notes.keep")), words::UNKNOWN_REFERENCE);
    refused_with(changed(|file| file.read_verb = n("mail.message.list")), words::UNKNOWN_REFERENCE);
    refused_with(changed(|file| file.number_field.clear()), words::UNKNOWN_REFERENCE);
    refused_with(changed(|file| file.bytes_field = "nth".into()), words::DECLARED_TWICE);
    refused_with(validate(&keeping(&[paper.clone(), paper])), words::DECLARED_TWICE);
}

// ---------------------------------------------------------------------------------------------
// Putting a build together
// ---------------------------------------------------------------------------------------------

#[test]
fn settlement_decl_validates_ownership_and_rejects_foreign_or_undeclared() {
    use core_rows::memory::TABLE_CLAIM;
    use core_rows::store::SettlementBookkeeping::{ConflictOpen, ConflictResolved};

    let core = core();
    let mut own = Declaration::new(n("test_settlement"), Version::new(1, 0, 0));
    let binding = SettlementDecl {
        round: n("test_settlement.round"),
        conflict_open: n("test_settlement.open"),
        conflict_resolved: n("test_settlement.answer"),
        strength: n("test_settlement.strength"),
        restored: n("test_settlement.restored"),
        access_restricting_predicates: n("test_settlement.protected"),
        conflict_may_lift_restriction: n("test_settlement.lift"),
        archive_quiet_ms: n("test_settlement.quiet"),
    };
    let table = |name: &Name| KindDecl::new(name.clone(), name.clone(), Shape::Table);
    let claim = |name: &Name, role| KindDecl {
        settlement_bookkeeping: Some(role),
        ..KindDecl::new(name.clone(), TABLE_CLAIM, Shape::Claim)
    };
    let answer = ConflictResolved {
        open_kind: binding.conflict_open.clone(),
    };
    own.kinds = vec![
        claim(&binding.conflict_open, ConflictOpen),
        claim(&binding.conflict_resolved, answer),
        table(&binding.round),
        table(&binding.strength),
        table(&binding.restored),
    ];
    let key = |name: &Name, value: Value| {
        KeyDecl::new(name.clone(), value.clone(), value, CompareRule::NotComparable)
    };
    own.keys = vec![
        key(&binding.access_restricting_predicates, Value::Text(String::new())),
        key(&binding.conflict_may_lift_restriction, Value::Bool(false)),
        key(&binding.archive_quiet_ms, Value::Int(1)),
    ];
    own.settlement = Some(binding.clone());
    let tables = put_together(&core, std::slice::from_ref(&own)).unwrap();
    assert_eq!(tables.settlements.get(&own.name), Some(&binding));

    let rejected = |bad| refused_with(put_together(&core, &[bad]), words::UNKNOWN_REFERENCE);
    // Even real kinds and keys in the same build are not the planner's to bind.
    for round in [KIND_CATALOGUE, n("test_settlement.missing")] {
        let mut bad = own.clone();
        bad.settlement.as_mut().unwrap().round = round;
        rejected(bad);
    }
    for key in [n("setting.test_cadence"), n("test_settlement.missing")] {
        let mut bad = own.clone();
        bad.settlement.as_mut().unwrap().archive_quiet_ms = key;
        rejected(bad);
    }
    let mut bad = own.clone();
    bad.settlement.as_mut().unwrap().strength = binding.conflict_open.clone();
    rejected(bad);
    let mut bad = own.clone();
    bad.kinds[1].settlement_bookkeeping = None;
    rejected(bad);
    // Another valid open marker is not the one this answer closes.
    let mut bad = own.clone();
    let other = n("test_settlement.other");
    bad.kinds.push(claim(&other, ConflictOpen));
    bad.settlement.as_mut().unwrap().conflict_open = other;
    rejected(bad);

    own.settlement = None;
    let mut bad = own.clone();
    bad.kinds[0].shape = Shape::Table;
    rejected(bad);
    own.kinds[0].settlement_bookkeeping = None;
    rejected(own);
}

#[test]
fn fence_policy_decl_validates_ownership_and_rejects_foreign_or_duplicate() {
    let core = core();
    let key = |name: &Name, value: Value| {
        KeyDecl::new(name.clone(), value.clone(), value, CompareRule::NotComparable)
    };
    let make_pack = |pack: &'static str, policy: FencePolicyDecl| {
        let mut d = Declaration::new(n(pack), Version::new(1, 0, 0));
        d.keys = vec![
            key(&policy.foreign_fence, Value::Name(n("microvm"))),
            key(&policy.unproven_fence, Value::Name(n("refuse"))),
            key(&policy.unproven_fence_payment_keys, Value::Bool(false)),
            key(&policy.network, Value::Name(n("none"))),
        ];
        d.fence_policy = Some(policy);
        d
    };
    let policy = FencePolicyDecl {
        foreign_fence: n("test_fence.foreign.fence"),
        unproven_fence: n("test_fence.unproven_fence"),
        unproven_fence_payment_keys: n("test_fence.unproven_fence.payment_keys"),
        network: n("test_fence.network"),
        label_fence_unproven: n("test_fence.fence_unproven"),
        label_foreign_code_reaches_the_engine: n("test_fence.foreign_code_reaches_the_engine"),
    };
    let own = make_pack("test_fence", policy.clone());
    let tables = put_together(&core, std::slice::from_ref(&own)).unwrap();
    assert_eq!(tables.fence_policy, Some((own.name.clone(), policy.clone())));

    // Undeclared or foreign Setting keys are rejected for every key slot.
    for bad_key in [n("setting.test_cadence"), n("test_fence.missing")] {
        for slot in 0..4 {
            let mut bad = own.clone();
            let fp = bad.fence_policy.as_mut().unwrap();
            match slot {
                0 => fp.foreign_fence = bad_key.clone(),
                1 => fp.unproven_fence = bad_key.clone(),
                2 => fp.unproven_fence_payment_keys = bad_key.clone(),
                _ => fp.network = bad_key.clone(),
            }
            refused_with(put_together(&core, &[bad]), words::UNKNOWN_REFERENCE);
        }
    }

    // Reusing one declared key across two fence_policy slots is rejected.
    let mut dup_key = own.clone();
    dup_key.fence_policy.as_mut().unwrap().network = policy.foreign_fence.clone();
    refused_with(put_together(&core, &[dup_key]), words::DECLARED_TWICE);

    // Foreign or duplicate taint labels are rejected.
    let mut foreign_label_a = own.clone();
    foreign_label_a.fence_policy.as_mut().unwrap().label_fence_unproven =
        n("other_fence.fence_unproven");
    refused_with(put_together(&core, &[foreign_label_a]), words::NOT_UNDER_OWN_NAME);

    let mut foreign_label_b = own.clone();
    foreign_label_b
        .fence_policy
        .as_mut()
        .unwrap()
        .label_foreign_code_reaches_the_engine = n("other_fence.foreign_code");
    refused_with(put_together(&core, &[foreign_label_b]), words::NOT_UNDER_OWN_NAME);

    let mut dup_label = own.clone();
    dup_label
        .fence_policy
        .as_mut()
        .unwrap()
        .label_foreign_code_reaches_the_engine = policy.label_fence_unproven.clone();
    refused_with(put_together(&core, &[dup_label]), words::DECLARED_TWICE);

    // A second distinct pack declaring fence_policy is rejected, naming the first owner.
    let second_policy = FencePolicyDecl {
        foreign_fence: n("other_fence.foreign.fence"),
        unproven_fence: n("other_fence.unproven_fence"),
        unproven_fence_payment_keys: n("other_fence.unproven_fence.payment_keys"),
        network: n("other_fence.network"),
        label_fence_unproven: n("other_fence.fence_unproven"),
        label_foreign_code_reaches_the_engine: n("other_fence.foreign_code_reaches_the_engine"),
    };
    let second = make_pack("other_fence", second_policy);
    let conflict = refused_with(
        put_together(&core, &[own.clone(), second.clone()]),
        words::DECLARED_TWICE,
    );
    assert!(conflict.why.contains("other_fence") && conflict.why.contains("test_fence"));

    // Removing another pack keeps fence_policy; removing the owning pack via `without` clears it.
    assert_eq!(
        tables.without(&n("other_fence")).fence_policy,
        Some((own.name.clone(), policy.clone()))
    );
    assert_eq!(tables.without(&own.name).fence_policy, None);

    // Upgrading the owning pack succeeds because `from_tables` clears its old policy first,
    // while upgrading a second pack to also declare fence_policy is rejected.
    let mut own_v2 = own.clone();
    own_v2.version = Version::new(1, 1, 0);
    assert!(check_install(&tables, &own_v2).is_ok());

    let mut second_no_policy = second.clone();
    second_no_policy.fence_policy = None;
    let tables_both = put_together(&core, &[own.clone(), second_no_policy]).unwrap();
    let mut second_v2 = second;
    second_v2.version = Version::new(1, 1, 0);
    let install_conflict = refused_with(
        check_install(&tables_both, &second_v2),
        words::DECLARED_TWICE,
    );
    assert!(install_conflict.why.contains("test_fence"));
}

#[test]
fn a_build_is_the_same_in_any_order_and_gives_each_notion_its_part() {
    let m = mail(Version::new(1, 0, 0));
    let a = put_together(&core(), &[m.clone(), notes()]).expect("a build");
    let b = put_together(&core(), &[notes(), m.clone()]).expect("a build");
    assert_eq!(a.pins, b.pins);
    assert_eq!(a.verbs.iter().map(|d| d.name.clone()).collect::<Vec<_>>(), b.verbs.iter().map(|d| d.name.clone()).collect::<Vec<_>>());
    // Store and Memory: kinds; Setting: keys; Schedule: jobs; the Gate: verbs, effects, hooks.
    assert!(a.kinds.contains(&n("mail.message")) && a.kinds.contains(&n("notes.note")) && a.kinds.contains(&KIND_CATALOGUE));
    assert_eq!(a.keys.owner_of(&n("mail.price")), Some(&n("mail")));
    assert!(a.jobs.contains(&n("mail.sweep")));
    assert_eq!(a.verbs.owner_of(&verbs::INSTALL), Some(&CORE));
    assert_eq!(a.verbs_of(&n("mail")).count(), 3);
    assert!(a.effects.contains(&n("mail.send")) && a.words.contains(&n("notes.too_long")) && a.purposes.contains(&n("mail.message_id")));
    assert_eq!(a.hooks_on(&n("mail.message.send"), Phase::After).count(), 1);
    assert_eq!(a.hooks_on(&n("mail.message.send"), Phase::Before).count(), 0);
    assert!(a.requests.contains_key(&n("mail")));
}

#[test]
fn pk_5_a_name_declared_by_two_packs_is_refused_naming_both() {
    // Every name sits under its pack's own name, so two packs can declare one name only when one
    // pack's name is, or sits under, the other's. That is refused, naming both.
    let e = refused_with(put_together(&core(), &[notes(), notes()]), words::DECLARED_TWICE);
    assert!(e.why.contains("the pack notes and the pack notes"), "{e}");
    let mut a = Declaration::new(n("a"), Version::new(1, 0, 0));
    a.words.error_words = vec![n("a.b.x")];
    let mut b = Declaration::new(n("a.b"), Version::new(1, 0, 0));
    b.words.error_words = vec![n("a.b.x")];
    let e = refused_with(put_together(&core(), &[b, a.clone()]), words::DECLARED_TWICE);
    assert!(e.why.contains("the pack a.b and the pack a "), "{e}");
    // No pack takes a notion's name, so none can declare a name of the core's.
    let mut memory = Declaration::new(n("memory"), Version::new(1, 0, 0));
    memory.words.error_words = vec![n("memory.mine")];
    refused_with(put_together(&core(), &[memory]), words::RESERVED_NAME);
    let mut c = core();
    c.words.receipt_words.push(n("pack.row_unreadable"));
    refused_with(put_together(&c, &[a]), words::DECLARED_TWICE);
}

// A build that declares the core twice must not let the second overwrite the first in the tables.
#[test]
fn pk_5_a_name_declared_by_two_core_declarations_is_refused() {
    let mut second = Declaration::new(n("core"), Version::new(1, 0, 0));
    second.kinds = vec![KindDecl::new(n("pack.catalogue"), n("pack.other"), Shape::Table)];
    let e = refused_with(put_together(&core(), &[second]), words::DECLARED_TWICE);
    assert!(e.why.contains("pack.catalogue"), "{e}");
}

#[test]
fn pk_5_a_clashing_install_is_left_out_and_the_vault_still_opens() {
    let compiled = [mail(Version::new(1, 0, 0))];
    let mut bad = notes();
    bad.name = n("mail.extra");
    bad.kinds = vec![KindDecl::new(n("mail.extra.k"), n("mail.extra.k"), Shape::Table)];
    bad.words.error_words = vec![];
    let (tables, left_out) = open_tables(&core(), &compiled, &[notes(), bad.clone()]).expect("the vault opens");
    assert_eq!(left_out.len(), 1);
    assert_eq!(left_out[0].0.name, bad.name);
    assert_eq!(left_out[0].1.word, words::DECLARED_TWICE);
    assert!(tables.kinds.contains(&n("notes.note")) && !tables.kinds.contains(&n("mail.extra.k")), "left out whole");
}

// ---------------------------------------------------------------------------------------------
// The catalogue
// ---------------------------------------------------------------------------------------------

pub(crate) fn store_with_core() -> (Store, WriteHandle) {
    let (store, mut w) = Store::open_in_memory();
    apply(&mut w, first_commit(&core(), place()).expect("the first commit"));
    (store, w)
}

#[test]
fn the_first_commit_holds_the_cores_own_row() {
    let (store, _w) = store_with_core();
    let (_, row) = read_row(&store.snapshot(), &CORE).unwrap().expect("the core's row");
    assert_eq!(row.state, PackState::Active);
    assert_eq!(row.choice.pin, core().pin());
    assert_eq!(store.markers(&WORK_REBUILD_VERB_TABLE).len(), 1);
}

#[test]
fn pk_3_install_asks_nothing_and_lands_active_or_as_a_candidate() {
    let (store, mut w) = store_with_core();
    let (row, b) = install(&store.snapshot(), &notes(), place()).expect("installs");
    assert_eq!(row.state, PackState::Active, "no code: active at once");
    assert!(b.wants.iter().any(|x| matches!(x, core_rows::store::Want::Owe { work, .. } if *work == WORK_REBUILD_VERB_TABLE)));
    apply(&mut w, b);
    let (row, b) = install(&store.snapshot(), &mail(Version::new(1, 0, 0)), place()).expect("installs");
    assert_eq!(row.state, PackState::Candidate, "code lands as a candidate");
    apply(&mut w, b);
    refused_with(install(&store.snapshot(), &mail(Version::new(1, 1, 0)), place()), words::ALREADY_INSTALLED);
    refused_with(install(&store.snapshot(), &core(), place()), words::RESERVED_NAME);
}

/// Row pack-refusal-true (M2-32): a build before opens a vault that holds a newer declaration; the act its refusal
/// names, the Owner's one acceptance of the linked declaration, runs there and takes the older one back. The newer
/// declaration keeps its bytes, and the newer build takes its own again with the same act.
#[test]
fn the_owners_one_act_takes_an_older_linked_declaration_back() {
    let (store, mut w) = store_with_core();
    let m1 = mail(Version::new(1, 0, 0));
    apply(&mut w, install(&store.snapshot(), &m1, place()).unwrap().1);
    apply(&mut w, record_verdict(&store.snapshot(), &n("mail"), Verdict { hash: m1.content_hash(), passed: true }, place()).unwrap());
    let mut m2 = mail(Version::new(1, 1, 0));
    m2.grant_asked.powers.insert(n("mail.message.send"));
    let (wider, b) = accept_declared(&store.snapshot(), &m2, place()).unwrap();
    assert_eq!(wider.powers, [n("mail.message.send")].into_iter().collect());
    apply(&mut w, b);
    refused_with(accept_declared(&store.snapshot(), &m2, place()), words::VERSION_NOT_NEWER);

    let (wider, b) = accept_declared(&store.snapshot(), &m1, place()).expect("the older linked declaration is taken back");
    assert!(wider.is_empty(), "the older declaration asks nothing beyond the newer");
    apply(&mut w, b);
    let (_, row) = read_row(&store.snapshot(), &n("mail")).unwrap().unwrap();
    assert_eq!(row.pin_in_force(), Some(m1.pin()));
    assert!(row.held.contains_key(&m2.content_hash()), "the newer declaration keeps its bytes");
    assert!(row.choice.saw.contains(&m2.pin()));

    apply(&mut w, accept_declared(&store.snapshot(), &m2, place()).expect("the newer build takes its own again").1);
    let (_, row) = read_row(&store.snapshot(), &n("mail")).unwrap().unwrap();
    assert_eq!(row.pin_in_force(), Some(m2.pin()));
}

#[test]
fn the_comparison_of_two_declarations_names_each_new_power() {
    let old = mail(Version::new(1, 0, 0));
    let mut new = mail(Version::new(2, 0, 0));
    new.verbs[2].losses.push(Loss::DataWithNoCopy);
    new.words.role_presets[0].powers.push(n("mail.message.send"));
    new.requests.shapes.push(RequestShape { host: "pay.example".into(), method: "POST".into(), path: "/charge".into(), class: RequestClass::Pay });
    new.hooks[0].outcomes.push(OutcomeKind::Redact);
    let w = widening(&old, &new);
    assert_eq!(w.losses, vec![(n("mail.message.list"), Loss::DataWithNoCopy)]);
    assert_eq!(w.presets, [(n("member"), n("mail.message.send"))].into_iter().collect());
    assert_eq!(w.requests.len(), 1);
    assert_eq!(w.hooks, [(n("mail.audit"), OutcomeKind::Redact)].into_iter().collect());
    assert!(widening(&old, &old).is_empty());
}

#[test]
fn pk_4_a_pack_runs_here_only_when_installed_on_and_its_body_matches_the_pin() {
    let (store, mut w) = store_with_core();
    let m1 = mail(Version::new(1, 0, 0));
    apply(&mut w, install(&store.snapshot(), &m1, place()).unwrap().1);
    let row = || read_row(&store.snapshot(), &n("mail")).unwrap().unwrap().1;
    let body = BodyHere { name: n("mail"), version: m1.version, hash: m1.content_hash() };
    assert_eq!(here(&row(), &[body.clone()]), Here::Candidate);
    apply(&mut w, lift_hold(&store.snapshot(), &n("mail"), place()).unwrap());
    assert_eq!(here(&row(), &[body.clone()]), Here::Active);
    assert!(here(&row(), &[body.clone()]).runs_here());
    let old_body = BodyHere { hash: notes().content_hash(), ..body.clone() };
    assert_eq!(here(&row(), &[old_body]), Here::PassedOn, "a body of another hash: passed on");
    assert_eq!(here(&row(), &[]), Here::PassedOn, "no body here: its verbs are passed on");
    apply(&mut w, switch_off(&store.snapshot(), &n("mail"), place()).unwrap());
    assert_eq!(here(&row(), &[body.clone()]), Here::Off);
    refused_with(switch_off(&store.snapshot(), &n("mail"), place()), core_base::register::WORD_NO_SUCH_MOVE);
    apply(&mut w, switch_on(&store.snapshot(), &n("mail"), place()).unwrap());
    assert_eq!(here(&row(), &[body]), Here::Active);
    // A pack with no body needs none.
    apply(&mut w, install(&store.snapshot(), &notes(), place()).unwrap().1);
    assert_eq!(here(&read_row(&store.snapshot(), &n("notes")).unwrap().unwrap().1, &[]), Here::Active);
}

#[test]
fn two_installs_that_did_not_see_each_other_keep_the_pin_both_saw() {
    let v = |major| mail(Version::new(major, 0, 0)).pin();
    let base = PinChoice::first(v(1));
    let ours = base.then(v(2));
    let theirs = base.then(v(3));
    for (a, b) in [(&ours, &theirs), (&theirs, &ours)] {
        assert_eq!(meet(a, b), PinsMeet::Apart { in_force: Some(v(1)) }, "the pin both saw, from either side");
    }
    // Neither saw any pin: nothing is in force, neither version runs.
    assert_eq!(meet(&PinChoice::first(v(2)), &PinChoice::first(v(3))), PinsMeet::Apart { in_force: None });
    // One saw the other: the later stands.
    let later = ours.then(v(4));
    assert_eq!(meet(&later, &ours), PinsMeet::Ours(later.clone()));
    assert_eq!(meet(&ours, &later), PinsMeet::Theirs(later.clone()));
    // An act that saw both picks one; it stands against either.
    let picked = pick(&v(3), &ours, &theirs).unwrap();
    assert!(matches!(meet(&picked, &ours), PinsMeet::Ours(_)));
    assert!(matches!(meet(&ours, &picked), PinsMeet::Theirs(_)));
    assert!(matches!(meet(&theirs, &picked), PinsMeet::Same(c) if c.pin == v(3) && c.saw.contains(&v(2))));
    refused_with(pick(&v(9), &ours, &theirs), words::NOT_PROVED);
    // On a row: while apart, the pin both saw is the one in force, so neither new body runs.
    let m2 = mail(Version::new(2, 0, 0));
    let mut row = CatalogueRow {
        choice: ours.clone(),
        apart: Some(theirs.clone()),
        held: [(m2.content_hash(), m2.encode())].into_iter().collect(),
        state: PackState::Active,
        verdict: None,
        upgrade: None,
        gives: Default::default(),
        came_with: Default::default(),
        in_force: Default::default(),
        fills_since: Default::default(),
        extra_apart: Vec::new(),
    };
    assert_eq!(row.pin_in_force(), Some(v(1)));
    assert_eq!(here(&row, &[BodyHere { name: n("mail"), version: m2.version, hash: m2.content_hash() }]), Here::PassedOn);
    row.apart = Some(PinChoice::first(v(3)));
    assert_eq!(here(&row, &[]), Here::NoPinInForce);
}

// Held bytes for another pin must not prove a row whose chosen pin no install act named.
#[test]
fn pk_7_a_catalogue_row_is_proved_by_the_install_act_that_names_its_hash() {
    let d = notes();
    let mut other = d.clone();
    other.words.error_words.push(n("notes.other"));
    let row = CatalogueRow {
        choice: PinChoice::first(d.pin()),
        apart: None,
        held: [(d.content_hash(), d.encode()), (other.content_hash(), other.encode())].into_iter().collect(),
        state: PackState::Active,
        verdict: None,
        upgrade: None,
        gives: Default::default(),
        came_with: Default::default(),
        in_force: Default::default(),
        fills_since: Default::default(),
        extra_apart: Vec::new(),
    };
    check_proof(&row, &InstallAct { pin: d.pin() }).expect("proved by the act that names its pin");
    refused_with(check_proof(&row, &InstallAct { pin: other.pin() }), words::NOT_PROVED);
}

// ---------------------------------------------------------------------------------------------
// The body
// ---------------------------------------------------------------------------------------------

/// A compiled body for the tests: it reads one row through its view and answers with a batch.
struct MailBody;

impl CompiledBody for MailBody {
    fn pin(&self) -> Pin {
        mail(Version::new(1, 0, 0)).pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name != &n("mail.message.send") {
            return Err(Refusal::new(n("mail.bounced"), "no such verb in this body"));
        }
        let seen = view.scan(&n("mail.message"), b"").len() as u8;
        let note = core.call_port(&core_pack_api::PortCall::new(n("notes.render"), n("notes.render")), input, None).answered()?;
        let key = core_rows::store::RowKey::by_id(n("mail.message"), cx.act);
        let batch = Batch::new().expect(key.clone(), core_rows::store::Expected::Absent).put(core_rows::store::Draft::of(key, n("mail.message"), cx.place, &note));
        Ok(Answer { output: vec![seen], batch, waits_on: None, ..Answer::default() })
    }
    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Annotate(format!("{} ran", point.verb))])
    }
}

struct FakeGate;

impl CoreCalls for FakeGate {
    fn call_verb(&self, verb: &Name, _input: &[u8]) -> core_pack_api::InnerCall {
        core_pack_api::InnerCall::Refused(Refusal::new(words::NOT_INSTALLED, format!("{verb} is not here")))
    }
    fn stage_blob(&self, _bytes: &[u8]) -> Result<core_rows::store::BlobHash, Refusal> {
        Err(Refusal::new(words::NOT_INSTALLED, "nothing stages bytes here"))
    }
    fn read_blob(&self, _view: &dyn View, _row: &core_rows::store::RowKey, _hash: &core_rows::store::BlobHash, _range: core_rows::store::ByteRange) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(words::NOT_INSTALLED, "nothing reads bytes here"))
    }
    fn fill_outcome(&self, _: &core_pack_api::PortCall) -> Option<core_pack_api::PortAnswer> {
        None
    }
    fn call_port(&self, _call: &core_pack_api::PortCall, request: &[u8], _bound: Option<&core_pack_api::BoundEnvelope>) -> core_pack_api::PortAnswer {
        core_pack_api::PortAnswer::Answered(request.to_vec())
    }
    fn memory(&self) -> &dyn core_rows::memory::MemoryCalls {
        &core_memory::narrowed::NarrowedMemory
    }
}

#[test]
fn a_compiled_body_answers_with_bytes_and_a_batch_and_writes_nothing() {
    let (store, _w) = store_with_core();
    let before = store.snapshot().seq();
    let who = core_decls::grant::Holder { kind: core_decls::grant::HolderKind::Person, id: Id::of(WORLD, &[b"alice"]) };
    // TRIAL[seam-T13]: the hand-made context carries no scope, as in the trial; brief 19.
    let cx = ActContext { actor: who, for_whom: who, place: place(), settings: Default::default(), at: Moment(5), act: Id::of(WORLD, &[b"act"]), scope: core_rows::scope::ScopeValue::nothing(who.id, Moment(5)) };
    let body = MailBody;
    let answer = body.call(&n("mail.message.send"), &cx, &store.snapshot(), b"hi", &FakeGate).expect("answers");
    assert_eq!(answer.output, vec![0]);
    assert_eq!(answer.batch.wants.len(), 1);
    assert_eq!(store.snapshot().seq(), before, "the body wrote nothing; only the Gate applies its batch");
    let outcomes = body.hook(&n("mail.audit"), &cx, &store.snapshot(), &HookPoint { verb: n("mail.message.send"), phase: Phase::After, args: vec![], result: Some(vec![]) }).unwrap();
    check_outcomes(&mail(Version::new(1, 0, 0)).hooks[0], &outcomes).expect("declared outcomes only");
    assert_eq!(body.pin(), mail(Version::new(1, 0, 0)).pin());
}

// ---------------------------------------------------------------------------------------------
// Card T15: every name resolves in the table that owns it; card T12: ports, operations and the outcome entry
// ---------------------------------------------------------------------------------------------

#[test]
fn t15_a_class_an_effect_or_a_power_nobody_declares_stops_the_build_and_the_install_naming_the_nearest() {
    // The trial's fault met four times by hand: a class spelled without Check-in's prefix for classes.
    let mut misspelt = mail(Version::new(1, 0, 0));
    if let Access::Write { class, .. } = &mut misspelt.verbs[1].access {
        *class = n("checkin.reversible_work");
    }
    let r = refused_with(put_together(&core(), &[misspelt]), words::UNKNOWN_REFERENCE);
    assert!(r.why.contains("checkin.reversible_work"), "{r}");
    // A power under the pack's own name that no verb of it is guarded by: the nearest declared name is shown.
    let mut asks = mail(Version::new(1, 0, 0));
    asks.grant_asked.powers.insert(n("mail.message.lst"));
    let r = refused_with(put_together(&core(), &[asks.clone()]), words::UNKNOWN_REFERENCE);
    assert!(r.why.contains("nearest declared name is mail.message.list"), "{r}");
    // The same at install while the vault runs.
    let tables = put_together(&core(), &[]).expect("the core alone is a build");
    let mut asks_notes = notes();
    asks_notes.grant_asked.powers.insert(n("notes.lst"));
    refused_with(check_install(&tables, &asks_notes), words::UNKNOWN_REFERENCE);
    assert!(check_install(&tables, &notes()).is_ok());
    // A risky Setting asked for that Setting's table does not have (the join of `risky_asked`, brief 19).
    let mut risky = notes();
    risky.risky_asked = vec![RiskyAsked { key: n("setting.no_such_guard"), why: "a test".into() }];
    refused_with(put_together(&core(), &[risky]), words::UNKNOWN_REFERENCE);
}

#[test]
fn t15_a_name_under_a_pack_not_in_the_build_waits_for_it_and_refuses_nothing() {
    let mut fills = notes();
    fills.ports_filled = vec![n("calendar.slot")];
    let tables = put_together(&core(), &[fills.clone()]).expect("a port of a pack that is not here does not stop the build");
    assert_eq!(tables.waiting.len(), 1);
    assert_eq!(tables.waiting[0].name, n("calendar.slot"));
    assert!(!tables.holds(NameTable::Port, &n("calendar.slot")));
    // Once the pack that offers it is in the build, it resolves; a misspelling under that pack's name then stops it.
    let mut calendar = Declaration::new(n("calendar"), Version::new(1, 0, 0));
    calendar.ports_offered = vec![PortDecl::new(n("calendar.slot"), n("calendar.ask"), n("calendar.free"))];
    assert!(put_together(&core(), &[fills.clone(), calendar.clone()]).unwrap().waiting.is_empty());
    // At install while the vault runs, the answer names what waits, so the Gate can show the item as not available here.
    let in_force = put_together(&core(), &[]).unwrap();
    let waits = check_install(&in_force, &fills).expect("an install is not refused for a pack that is not here");
    assert_eq!(waits.iter().map(|u| u.name.clone()).collect::<Vec<_>>(), vec![n("calendar.slot")]);
    fills.ports_filled = vec![n("calendar.slots")];
    refused_with(put_together(&core(), &[fills, calendar]), words::UNKNOWN_REFERENCE);
}

fn wire_send(safe_to_repeat: bool) -> PortDecl {
    let mut port = PortDecl::new(n("mail.wire"), n("mail.draft"), n("mail.receipt"));
    port.operations = vec![core_pack_api::PortOperation {
        name: n("mail.wire.send"),
        reach: core_pack_api::Reach::EffectOutside,
        request: n("mail.draft"),
        answer: n("mail.receipt"),
        look_up: true,
        safe_to_repeat,
        awaited: false,
        host_filled: false,
    }];
    port
}

/// The mail pack whose send calls its own port's operation and is heard by a verb only the core calls.
fn mail_with_port(safe_to_repeat: bool) -> Declaration {
    let mut d = mail(Version::new(1, 0, 0));
    d.ports_offered = vec![wire_send(safe_to_repeat)];
    let heard = VerbDecl::write(n("mail.message.outcome"), n("mail.outcome"), n("mail.receipt"), n("checkin.class.reversible_work"), Undo::Unstated, &[n("mail.send")]);
    d.verbs.push(VerbDecl { callers: core_pack_api::Callers::CoreOnly, ..heard });
    d.verbs[0].ports = vec![core_pack_api::PortCall::new(n("mail.wire"), n("mail.wire.send"))];
    d.verbs[0].on_outcome = Some(n("mail.message.outcome"));
    d
}

#[test]
fn t12_the_outcome_entry_is_a_verb_only_the_core_calls_and_a_port_call_names_a_declared_operation() {
    let tables = put_together(&core(), &[mail_with_port(false)]).expect("the send, its port and its outcome entry");
    assert!(!tables.safe_to_repeat(&n("mail.message.send")), "an effect outside not declared safe to repeat");
    assert!(put_together(&core(), &[mail_with_port(true)]).unwrap().safe_to_repeat(&n("mail.message.send")));
    assert!(!tables.safe_to_repeat(&n("mail.message.list")), "a verb that calls no effect outside sends nothing again");
    // The entry that hears the outcome may be called by others: refused.
    let mut open_entry = mail_with_port(false);
    open_entry.verbs.last_mut().unwrap().callers = core_pack_api::Callers::HoldersOfPower;
    refused_with(validate(&open_entry), words::OUTCOME_ENTRY);
    // The entry is no verb of this pack.
    let mut elsewhere = mail_with_port(false);
    elsewhere.verbs[0].on_outcome = Some(n("mail.nobody"));
    refused_with(validate(&elsewhere), words::OUTCOME_ENTRY);
    // An operation the port does not declare: refused in the pack itself, and at the build for another pack's port.
    let mut wrong_op = mail_with_port(false);
    wrong_op.verbs[0].ports[0].operation = n("mail.wire.sned");
    refused_with(validate(&wrong_op), words::NO_SUCH_OPERATION);
    let mut caller = notes();
    caller.body = BodyForm::Compiled;
    let mut ask = VerbDecl::read(n("notes.mail_out"), n("notes.note"), n("notes.note"));
    ask.ports = vec![core_pack_api::PortCall::new(n("mail.wire"), n("mail.wire.fetch"))];
    caller.verbs = vec![ask];
    refused_with(put_together(&core(), &[mail_with_port(false), caller]), words::NO_SUCH_OPERATION);
}

#[test]
fn t15_t12_an_upgrade_that_asks_a_new_risky_setting_or_a_new_port_operation_widens() {
    let old = mail(Version::new(1, 0, 0));
    let mut new = mail_with_port(false);
    new.version = Version::new(1, 1, 0);
    new.risky_asked = vec![RiskyAsked { key: n("mail.undo_window"), why: "send at once".into() }];
    let w = widening(&old, &new);
    assert_eq!(w.risky_asked, BTreeSet::from([n("mail.undo_window")]));
    assert_eq!(w.port_calls, BTreeSet::from([(n("mail.message.send"), n("mail.wire"), n("mail.wire.send"))]));
    assert_eq!(w.callers, BTreeSet::from([n("mail.message.outcome")]), "a verb new with another way of calling");
    assert!(!w.is_empty());
    assert!(widening(&new, &new).is_empty());
}

#[test]
fn t15_the_role_rows_are_checked_against_the_verbs_both_ways() {
    let tables = put_together(&core(), &[mail(Version::new(1, 0, 0))]).unwrap();
    let member = n("member");
    let list = n("mail.message.list");
    let check = check_role_rows(&tables, [(&member, &list)]).expect("a role holds a power a verb is guarded by");
    assert!(check.in_no_role_row.contains(&verbs::INSTALL), "no role row reaches pack.install: only the Owner calls it");
    let ghost = n("memory.share_own_ghost");
    refused_with(check_role_rows(&tables, [(&member, &ghost)]), words::UNKNOWN_REFERENCE);
}

// ---------------------------------------------------------------------------------------------
// The organ: its recipe and its frame are values; the runner is the host's (PK6, PK22)
// ---------------------------------------------------------------------------------------------

fn recipe() -> OrganRecipe {
    OrganRecipe {
        version: Some("1.0.0".into()),
        threads: None,
        memory_bytes: None,
        builds: vec![OrganBuild { platform: "x86_64-unknown-linux-gnu".into(), hash: ContentHash::of(b"the organ"), bytes: 9 }],
    }
}

struct Runner(bool);
impl OrganRunner for Runner {
    fn start(&self, _build: &OrganBuild) -> Result<(), Refusal> {
        if self.0 { Ok(()) } else { Err(Refusal::new(n("host.sandbox_refused"), "the sandbox would not start it")) }
    }
}

#[test]
fn pk6_an_organ_starts_only_through_the_hosts_runner_from_the_pinned_recipe_and_an_absent_runner_is_a_visible_non_start() {
    let r = recipe();
    r.check().expect("a recipe with one plain build");
    let pinned = r.hash();
    let linux = "x86_64-unknown-linux-gnu";
    // The host's side, as a host writes it: Pack hands over the pinned build as a value; the host's runner starts it.
    let host = |runner: Option<&dyn OrganRunner>, pinned: &ContentHash, platform: &str| match (build_to_start(&r, pinned, platform), runner) {
        (Err(e), _) => OrganStart::NotStarted { word: e.word, why: e.why },
        (Ok(_), None) => OrganStart::NotStarted { word: words::ORGAN_NOT_STARTED, why: "this host has no runner for organs".into() },
        (Ok(build), Some(runner)) => match runner.start(build) {
            Ok(()) => OrganStart::Started { platform: platform.to_string(), hash: build.hash },
            Err(e) => OrganStart::NotStarted { word: e.word, why: e.why },
        },
    };
    assert_eq!(build_to_start(&r, &pinned, linux).expect("the pinned build").hash, ContentHash::of(b"the organ"));
    assert!(matches!(host(Some(&Runner(true)), &pinned, linux), OrganStart::Started { .. }));
    let not = |s: OrganStart| match s {
        OrganStart::NotStarted { word, .. } => word,
        OrganStart::Started { .. } => panic!("started where it must not"),
    };
    assert_eq!(not(host(Some(&Runner(true)), &pinned, "aarch64-apple-darwin")), words::ORGAN_NOT_STARTED);
    assert_eq!(not(host(Some(&Runner(true)), &ContentHash::of(b"another recipe"), linux)), words::ORGAN_NOT_STARTED);
    assert_eq!(not(host(Some(&Runner(false)), &pinned, linux)), n("host.sandbox_refused"), "the runner's own refusal");
    // The old facet's checks.
    let mut twice = recipe();
    twice.builds.push(twice.builds[0].clone());
    refused_with(twice.check(), words::ORGAN_RECIPE);
    refused_with(OrganRecipe { builds: Vec::new(), ..recipe() }.check(), words::ORGAN_RECIPE);
    refused_with(OrganRecipe { threads: Some(0), ..recipe() }.check(), words::ORGAN_RECIPE);
}

proptest::proptest! {
    /// PK22: a message of any size reaches the other side whole, across as many frames as the limit makes; the size
    /// is never a reason to cut or refuse it.
    #[test]
    fn pk22_a_message_of_any_size_crosses_whole_in_frames(message in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..4096), limit in 1u32..600) {
        let bytes = organ::frames(&message, limit);
        let (read, used) = organ::read_message(&bytes, limit).expect("the frames read back");
        proptest::prop_assert_eq!(read, message);
        proptest::prop_assert_eq!(used, bytes.len());
    }
}

#[test]
fn pk22_a_frame_over_the_limit_or_cut_short_is_refused_never_read_short() {
    let bytes = organ::frames(b"hello organ", 4);
    refused_with(organ::read_message(&bytes, 3), words::ORGAN_FRAME);
    refused_with(organ::read_message(&bytes[..bytes.len() - 1], 4), words::ORGAN_FRAME);
    let mut flag = bytes.clone();
    flag[4] = 7;
    refused_with(organ::read_message(&flag, 4), words::ORGAN_FRAME);
}

// ---------------------------------------------------------------------------------------------
// PACK-FILES: a file is served at the pin in force, by its declared path, with the pinned bytes only
// ---------------------------------------------------------------------------------------------

#[test]
fn pk12_pk14_a_file_is_served_at_the_pin_in_force_by_its_declared_path_and_only_with_its_pinned_bytes() {
    let (store, mut w) = store_with_core();
    let mut v1 = notes();
    v1.files = vec![FileDecl::of("skills/notes/SKILL.md", b"# Notes v1\n")];
    apply(&mut w, install(&store.snapshot(), &v1, place()).unwrap().1);
    let file = file_in_force(&n("notes"), read_row(&store.snapshot(), &n("notes")).unwrap().as_ref(), "skills/notes/SKILL.md").expect("declared at the pin in force");
    assert_eq!(file.pin, v1.pin(), "the reader learns which version it read (PK12)");
    assert_eq!(serve(&file, Some(b"# Notes v1\n")), Ok(&b"# Notes v1\n"[..]));
    // Bytes of another version, or none here: never served as the file.
    refused_with(serve(&file, Some(b"# Notes v2\n")), words::FILE_BYTES_NOT_PINNED);
    refused_with(serve(&file, None), words::FILE_BYTES_MISSING);
    // A path the declaration does not list, as a repository path would be (PK14), and a pack not installed.
    refused_with(file_in_force(&n("notes"), read_row(&store.snapshot(), &n("notes")).unwrap().as_ref(), "../mail/skills/mail/SKILL.md"), words::FILE_NOT_DECLARED);
    refused_with(file_in_force(&n("mail"), read_row(&store.snapshot(), &n("mail")).unwrap().as_ref(), "skills/mail/SKILL.md"), words::NOT_INSTALLED);
    // A pack switched off serves nothing until it is on again.
    apply(&mut w, switch_off(&store.snapshot(), &n("notes"), place()).unwrap());
    refused_with(file_in_force(&n("notes"), read_row(&store.snapshot(), &n("notes")).unwrap().as_ref(), "skills/notes/SKILL.md"), words::NOT_INSTALLED);
}

#[test]
fn pk13_the_packs_own_list_and_the_vaults_are_compared_and_a_line_only_the_vault_holds_is_shown() {
    // Draft chapter 2, "The pack's own list, and the vault's": two writers, so that an agent can compare them.
    let mut d = notes();
    d.values = vec![KeyValue { key: n("setting.test_cadence"), value: Value::Int(120_000) }];
    d.risky_asked = vec![RiskyAsked { key: n("setting.allow_unsigned_bodies"), why: "a test".into() }];
    let pack = pack_list(&d);
    assert_eq!(pack.len(), 2);
    let landed = |key: &'static str, v: i64| ChangeLine { key: n(key), value: Some(Value::Int(v)) };
    let relaxed = ChangeLine { key: n("setting.allow_unsigned_bodies"), value: Some(Value::Bool(true)) };
    assert!(compare(&pack, &[landed("setting.test_cadence", 120_000), relaxed.clone()]).agrees(), "the Owner's relaxing matches the ask");
    let differs = compare(&pack, &[landed("setting.test_cadence", 120_000), relaxed, landed("setting.other", 1)]);
    assert_eq!(differs.only_in_vault, vec![landed("setting.other", 1)], "a change the pack did not list is shown");
    let missing = compare(&pack, &[]);
    assert_eq!(missing.only_in_pack.len(), 2);
}

/// PK2, PK9, PK18: a body installed again with the same fingerprint (content hash) keeps its approval; any other
/// hash is tested again.
#[test]
fn pk2_pk9_a_reinstall_honours_a_passed_verdict_only_for_the_hash_it_judged() {
    let (store, mut w) = store_with_core();
    let m1 = mail(Version::new(1, 0, 0));
    apply(&mut w, install(&store.snapshot(), &m1, place()).unwrap().1);
    apply(&mut w, record_verdict(&store.snapshot(), &n("mail"), Verdict { hash: m1.content_hash(), passed: true }, place()).unwrap());
    apply(&mut w, remove(&store.snapshot(), &n("mail"), place()).unwrap());
    // The same bytes again: the verdict it earned stands, and no test run is owed.
    let (row, batch) = install(&store.snapshot(), &m1, place()).unwrap();
    assert_eq!(row.state, PackState::Active);
    assert!(!batch.wants.iter().any(|x| matches!(x, core_rows::store::Want::Owe { work, .. } if *work == WORK_TEST_RUN)));
    // Other bytes under the same name and version: refused, one name and version stand for one hash (CF-13).
    let mut m1b = m1.clone();
    m1b.words.error_words.push(n("mail.refused"));
    refused_with(install(&store.snapshot(), &m1b, place()), words::ALREADY_INSTALLED);
    // Other bytes under a new version: a candidate, tested again.
    m1b.version = Version::new(1, 0, 1);
    let (row, batch) = install(&store.snapshot(), &m1b, place()).unwrap();
    assert_eq!(row.state, PackState::Candidate);
    assert!(batch.wants.iter().any(|x| matches!(x, core_rows::store::Want::Owe { work, .. } if *work == WORK_TEST_RUN)));
}

#[test]
fn pk10_two_request_shapes_that_can_match_one_request_with_two_classes_are_refused() {
    let shape = |path: &str, class: RequestClass| RequestShape { host: "the-same-host-in-every-shape".into(), method: "POST".into(), path: path.into(), class };
    let with = |shapes: Vec<RequestShape>| {
        let mut d = mail(Version::new(1, 0, 0));
        d.requests.shapes = shapes;
        validate(&d)
    };
    refused_with(with(vec![shape("/v1/users/*/send", RequestClass::Send), shape("/v1/users/me/send", RequestClass::Read)]), words::REQUEST_AMBIGUOUS);
    refused_with(with(vec![shape("/v1/**", RequestClass::Send), shape("/v1/users/me", RequestClass::Read)]), words::REQUEST_AMBIGUOUS);
    // The same class, or shapes no one request can match both of: kept.
    assert!(with(vec![shape("/v1/users/*/send", RequestClass::Send), shape("/v1/users/me/send", RequestClass::Send)]).is_ok());
    assert!(with(vec![shape("/v1/users/*/send", RequestClass::Send), shape("/v1/users/*/list", RequestClass::Read)]).is_ok());
    assert!(with(vec![shape("/v1/users/*", RequestClass::Send), shape("/v1/users/*/list", RequestClass::Read)]).is_ok());
}

#[path = "tests_job_call.rs"]
mod job_call;

// An upgrade wanting new powers must not gain them without the owner's ask settling.
#[test]
fn an_upgrade_that_wants_more_powers_waits_for_the_ask_to_be_answered() {
    let (store, mut w) = store_with_core();
    let m1 = mail(Version::new(1, 0, 0));
    apply(&mut w, install(&store.snapshot(), &m1, place()).unwrap().1);
    apply(&mut w, record_verdict(&store.snapshot(), &n("mail"), Verdict { hash: m1.content_hash(), passed: true }, place()).unwrap());
    let mut m2 = mail(Version::new(1, 1, 0));
    m2.grant_asked.powers.insert(n("mail.message.send"));
    let (wider, b) = upgrade(&store.snapshot(), &m2, place()).unwrap();
    assert!(!wider.powers.is_empty());
    apply(&mut w, b);
    apply(&mut w, record_verdict(&store.snapshot(), &n("mail"), Verdict { hash: m2.content_hash(), passed: true }, place()).unwrap());
    refused_with(accept_upgrade(&store.snapshot(), &n("mail"), false, place()), words::UPGRADE_WAITS);
    apply(&mut w, accept_upgrade(&store.snapshot(), &n("mail"), true, place()).unwrap());
    let (_, row) = read_row(&store.snapshot(), &n("mail")).unwrap().unwrap();
    assert_eq!(row.pin_in_force(), Some(m2.pin()));
}

// A write naming no effect would go under the mode with no ask.
#[test]
fn validate_refuses_a_write_that_names_no_effect_it_can_reach() {
    let mut d = mail(Version::new(1, 0, 0));
    d.verbs[1].effects.clear();
    refused_with(validate(&d), words::WRITE_WITHOUT_EFFECT);
}

#[test]
fn b19_validate_accepts_one_or_two_parents_and_rejects_three_duplicate_or_self_parent() {
    let mut child = notes();
    let first = child.pin();
    child.version.major += 1;
    let own = child.pin();
    child.parents.push(first.clone());
    validate(&child).unwrap();
    child.parents.push(mail(first.version).pin());
    validate(&child).unwrap();
    child
        .parents
        .push(Declaration::new(n("calendar"), first.version).pin());
    refused_with(validate(&child), words::LINEAGE_UNFIT);

    let mut revision = notes();
    revision.intent = Some("Collect brief notes.".into());
    child.parents = vec![first.clone(), revision.pin()];
    validate(&child).unwrap();
    revision.version.minor += 1;
    child.parents[1] = revision.pin();
    validate(&child).unwrap();
    child.parents[1] = first;
    refused_with(validate(&child), words::LINEAGE_UNFIT);
    child.parents = vec![own];
    refused_with(validate(&child), words::LINEAGE_UNFIT);
    for reserved in [CORE, NOTION] {
        child.parents[0].name = reserved;
        refused_with(validate(&child), words::LINEAGE_UNFIT);
    }
}

#[test]
fn wasm_sits_between_sandboxed_and_organ_for_splits_and_merges() {
    use merge::{MergeWidening::BodyFormEscalated, audit_merge, require_non_widening_merge};

    let version = Version::new(1, 0, 0);
    let pin = ContentHash::of(b"component");
    let mut sandbox = Declaration::new(n("sandbox"), version);
    sandbox.body = BodyForm::Sandboxed { code: pin };
    let mut wasm = Declaration::new(n("component"), version);
    wasm.body = BodyForm::Wasm { module: pin };
    let mut child = Declaration::new(n("child"), version);
    child.parents = vec![sandbox.pin()];
    child.body = wasm.body;
    assert_eq!(
        audit_merge(&[&sandbox], &child).unwrap().widened,
        vec![BodyFormEscalated {
            from: "Sandboxed".into(),
            to: "Wasm".into(),
        }]
    );
    refused_with(
        require_non_widening_merge(&[&sandbox], &child),
        words::MERGE_WIDENED,
    );
    child.parents = vec![wasm.pin()];
    child.body = sandbox.body;
    require_non_widening_merge(&[&wasm], &child).unwrap();

    child.body = wasm.body;
    let mut other = Declaration::new(n("other"), version);
    for body in [
        wasm.body,
        BodyForm::Organ { build: pin },
        BodyForm::Compiled,
    ] {
        other.body = body;
        child.parents = vec![other.pin(), wasm.pin()];
        require_non_widening_merge(&[&other, &wasm], &child).unwrap();
    }
}

#[test]
fn b19_audit_merge_passes_non_widening_pack_and_bundle_merge_and_flags_every_widening() {
    use merge::{MergeWidening::*, audit_merge, require_non_widening_merge};

    let version = Version::new(1, 0, 0);
    let a = mail(version);
    let mut b = notes();
    b.grant_asked.powers.insert(n("notes.read"));
    b.hears.push(n("notes.note"));
    b.ports_filled.push(n("notes.index"));
    b.body = BodyForm::Sandboxed {
        code: ContentHash::of(b"notes"),
    };
    b.hooks.push(HookDecl {
        name: n("notes.audit"),
        at: HookAt::After(VerbSelector {
            verbs: vec![VerbPattern::Under(n("notes"))],
            keys: vec![],
        }),
        outcomes: vec![OutcomeKind::Redact],
        ..a.hooks[0].clone()
    });
    let mut pack = a.clone();
    pack.version.major += 1;
    pack.parents = vec![b.pin(), a.pin()];
    pack.grant_asked.powers.extend(b.grant_asked.powers.clone());
    pack.hears.extend(b.hears.clone());
    pack.ports_filled = b.ports_filled.clone();
    pack.hooks[0].at = HookAt::After(VerbSelector {
        verbs: vec![VerbPattern::Exact(n("mail.message.send"))],
        keys: vec![],
    });
    let audit = audit_merge(&[&a, &b], &pack).unwrap();
    assert!(audit.non_widening && audit.widened.is_empty() && !audit.requires_owner_approval);
    require_non_widening_merge(&[&b, &a], &pack).unwrap();
    refused_with(audit_merge(&[], &pack), words::LINEAGE_UNFIT);
    refused_with(audit_merge(&[&a, &b, &a], &pack), words::LINEAGE_UNFIT);
    refused_with(audit_merge(&[&a, &a], &pack), words::LINEAGE_UNFIT);
    let mut wrong = pack.clone();
    wrong.parents[0].hash = a.pin().hash;
    refused_with(
        require_non_widening_merge(&[&a, &b], &wrong),
        words::LINEAGE_UNFIT,
    );

    pack.grant_asked.powers.insert(n("notes.erase"));
    pack.verbs.push(VerbDecl::read(
        n("mail.copy"),
        n("mail.query"),
        n("mail.list"),
    ));
    let send = &mut pack.verbs[0];
    send.access = Access::Write {
        class: n("checkin.class.other"),
        undo: Undo::Unstated,
    };
    send.effects.push(n("mail.erase"));
    send.callers = Callers::SubjectOwn;
    // Redaction over notes does not admit redaction over mail.
    pack.hooks[0].outcomes.push(OutcomeKind::Redact);
    pack.hears.push(n("calendar.event"));
    pack.ports_filled.push(n("calendar.index"));
    pack.ports_offered.push(PortDecl::new(
        n("mail.export"),
        n("mail.query"),
        n("mail.list"),
    ));
    let audit = audit_merge(&[&a, &b], &pack).unwrap();
    assert!(!audit.non_widening && audit.requires_owner_approval);
    assert_eq!(
        audit.widened,
        [
            GrantAskedPower(n("notes.erase")),
            VerbPower {
                verb: n("mail.copy"),
                power: n("mail.copy")
            },
            VerbGuardedEffect {
                verb: n("mail.message.send"),
                effect: n("mail.erase")
            },
            VerbClass {
                verb: n("mail.message.send"),
                class: n("checkin.class.other")
            },
            VerbCallers {
                verb: n("mail.message.send")
            },
            HookAdded {
                name: n("mail.audit")
            },
            HeardKindAdded(n("calendar.event")),
            PortOfferedAdded(n("mail.export")),
            PortFilledAdded(n("calendar.index")),
        ]
    );
    pack.verbs.reverse();
    assert_eq!(audit_merge(&[&b, &a], &pack).unwrap(), audit);
    refused_with(
        require_non_widening_merge(&[&a, &b], &pack),
        words::MERGE_WIDENED,
    );

    let mut left = Declaration::new(n("inbox"), version);
    left.brings.push(a.pin());
    let mut right = Declaration::new(n("scratch"), version);
    right.brings.push(b.pin());
    let mut bundle = Declaration::new(n("desk"), version);
    bundle.parents = vec![right.pin(), left.pin()];
    bundle.brings = vec![a.pin(), b.pin()];
    require_non_widening_merge(&[&left, &right], &bundle).unwrap();
    let mut split = Declaration::new(n("pad"), version);
    split.parents = vec![right.pin()];
    split.brings = right.brings.clone();
    require_non_widening_merge(&[&right], &split).unwrap();
    split.brings[0].hash = notes().pin().hash;
    split.brings.push(a.pin());
    split.body = BodyForm::Sandboxed {
        code: ContentHash::of(b"code"),
    };
    let audit = audit_merge(&[&right], &split).unwrap();
    assert_eq!(
        audit.widened,
        [
            BringAdded(n("mail")),
            BringAdded(n("notes")),
            BodyFormEscalated {
                from: "None".into(),
                to: "Sandboxed".into()
            },
        ]
    );
    refused_with(
        require_non_widening_merge(&[&right], &split),
        words::MERGE_WIDENED,
    );
}

#[test]
fn b19_same_named_recall_cannot_borrow_callers_from_send() {
    use merge::{MergeWidening::VerbCallers, audit_merge, require_non_widening_merge};

    let mut parent = mail(Version::new(1, 0, 0));
    // Even a sibling with the same write class cannot open recall to its callers.
    parent.verbs[0].access = parent.verbs[1].access.clone();
    parent.verbs[1].power = n("mail.message.send");
    parent.verbs[1].callers = Callers::CoreOnly;
    let mut merged = parent.clone();
    merged.version = Version::new(2, 0, 0);
    merged.parents.push(parent.pin());
    assert!(audit_merge(&[&parent], &merged).unwrap().non_widening);

    merged.verbs[1].callers = Callers::HoldersOfPower;
    let audit = audit_merge(&[&parent], &merged).unwrap();
    assert!(!audit.non_widening && audit.requires_owner_approval);
    assert_eq!(
        audit.widened,
        [VerbCallers {
            verb: n("mail.message.recall")
        }]
    );
    refused_with(
        require_non_widening_merge(&[&parent], &merged),
        words::MERGE_WIDENED,
    );

    // A second parent that already opened recall cannot override the first.
    let mut other = parent.clone();
    other.verbs[1].callers = Callers::HoldersOfPower;
    merged.parents.push(other.pin());
    for parents in [[&parent, &other], [&other, &parent]] {
        assert_eq!(audit_merge(&parents, &merged).unwrap(), audit);
    }
}

#[test]
fn b19_new_write_needs_class_and_callers_from_one_verb() {
    use merge::{MergeWidening::VerbCallers, audit_merge, require_non_widening_merge};

    let mut parent = mail(Version::new(1, 0, 0));
    parent.verbs[1].power = n("mail.message.send");
    parent.verbs[1].callers = Callers::CoreOnly;
    let mut merged = parent.clone();
    merged.version = Version::new(2, 0, 0);
    merged.parents.push(parent.pin());
    merged.verbs.push(VerbDecl {
        name: n("mail.message.fast_recall"),
        callers: Callers::HoldersOfPower,
        ..parent.verbs[1].clone()
    });
    assert_eq!(
        audit_merge(&[&parent], &merged).unwrap().widened,
        [VerbCallers {
            verb: n("mail.message.fast_recall")
        }]
    );
    refused_with(
        require_non_widening_merge(&[&parent], &merged),
        words::MERGE_WIDENED,
    );

    merged.verbs.last_mut().unwrap().access = parent.verbs[0].access.clone();
    assert!(audit_merge(&[&parent], &merged).unwrap().non_widening);
}

#[test]
fn b19_neither_new_nor_existing_reads_can_borrow_write_callers() {
    use merge::{MergeWidening::VerbCallers, audit_merge};

    for callers in [
        Callers::CoreOnly,
        Callers::SubjectOwn,
        Callers::ByItemHolderRule,
    ] {
        let mut parent = mail(Version::new(1, 0, 0));
        parent.verbs[2].power = n("mail.message.send");
        parent.verbs[2].callers = callers;
        let mut merged = parent.clone();
        merged.version = Version::new(2, 0, 0);
        merged.parents.push(parent.pin());
        merged.verbs[2].callers = Callers::HoldersOfPower;
        merged.verbs.push(VerbDecl {
            name: n("mail.copy"),
            ..merged.verbs[2].clone()
        });
        assert_eq!(
            audit_merge(&[&parent], &merged).unwrap().widened,
            [
                VerbCallers {
                    verb: n("mail.copy")
                },
                VerbCallers {
                    verb: n("mail.message.list")
                },
            ]
        );
    }
}

#[test]
fn b19_switching_to_a_sibling_power_widens_callers_but_changing_only_class_does_not() {
    use merge::{MergeWidening::*, audit_merge};

    let mut parent = mail(Version::new(1, 0, 0));
    parent.verbs[0].access = parent.verbs[1].access.clone();
    parent.verbs[1].callers = Callers::CoreOnly;
    let mut merged = parent.clone();
    merged.version = Version::new(2, 0, 0);
    merged.parents.push(parent.pin());
    merged.verbs[1].power = n("mail.message.send");
    merged.verbs[1].callers = Callers::HoldersOfPower;
    let recall = n("mail.message.recall");
    assert_eq!(
        audit_merge(&[&parent], &merged).unwrap().widened,
        [
            VerbClass {
                verb: recall.clone(),
                class: n("checkin.class.reversible_work")
            },
            VerbCallers {
                verb: recall.clone()
            },
        ]
    );

    merged.verbs[1] = parent.verbs[1].clone();
    merged.verbs[1].access = Access::Write {
        class: n("checkin.class.other"),
        undo: Undo::Unstated,
    };
    assert_eq!(
        audit_merge(&[&parent], &merged).unwrap().widened,
        [VerbClass {
            verb: recall,
            class: n("checkin.class.other")
        }]
    );
}

#[test]
fn b19_detect_overlapping_packs_finds_shared_intent_and_shared_brings_deterministically() {
    use merge::{OverlapReason::*, detect_overlapping_packs};

    let version = Version::new(1, 0, 0);
    let mut a = Declaration::new(n("alpha"), version);
    let mut b = Declaration::new(n("beta"), version);
    let mut c = Declaration::new(n("gamma"), version);
    a.intent = Some("Read FILES-v2x, files in THE and for with from that this".into());
    b.intent = Some("Share v2X/files".into());
    c.intent = Some("Read files".into());
    let calendar = Declaration::new(n("calendar"), version).pin();
    let mail = mail(version).pin();
    let mut note = notes().pin();
    a.brings = vec![note.clone(), mail.clone()];
    note.version.major += 1;
    b.brings = vec![note, calendar.clone(), mail];
    c.brings = vec![calendar];

    let pairs = detect_overlapping_packs(&[&c, &a, &b], 500_000);
    assert_eq!(pairs, detect_overlapping_packs(&[&b, &c, &a], 500_000));
    let names: Vec<_> = pairs
        .iter()
        .map(|p| (p.pack_a.name.as_str(), p.pack_b.name.as_str()))
        .collect();
    assert_eq!(
        names,
        [("alpha", "beta"), ("alpha", "gamma"), ("beta", "gamma")]
    );
    assert_eq!(pairs[0].pack_a, a.pin());
    assert_eq!(pairs[0].pack_b, b.pin());
    assert_eq!(
        pairs[0].reasons,
        [
            SharedIntent {
                shared_tokens: vec!["files".into(), "v2x".into()],
                jaccard_ppm: 500_000
            },
            SharedBrings {
                shared_packs: vec![n("mail"), n("notes")]
            },
        ]
    );
    assert_eq!(
        pairs[1].reasons,
        [SharedIntent {
            shared_tokens: vec!["files".into(), "read".into()],
            jaccard_ppm: 666_666,
        }]
    );
    assert_eq!(
        pairs[2].reasons,
        [SharedBrings {
            shared_packs: vec![n("calendar")]
        }]
    );
    assert!(detect_overlapping_packs(&[&a, &c], 666_667).is_empty());
    assert_eq!(detect_overlapping_packs(&[&b, &c], 0), pairs[2..]);
}
