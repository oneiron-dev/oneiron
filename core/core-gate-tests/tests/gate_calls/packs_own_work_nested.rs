//! A pack's plain nested call (`CoreCalls::call_verb`), from inside an act that itself went with
//! no ask as that pack's own work (its entry that hears, a firing of its job), under a power its
//! own Grant holds, is judged by Check-in's one rule (`standing_grant_covers`, plus pack-declared
//! guarded effects). Unchanged: a pack's act nested in a person's call, a power the pack's Grant
//! does not hold, and any act reaching a guarded effect, declared one-way, or outside reversible
//! work.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_base::register::Name;
use core_checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK};
use core_checkin::{Mode, Subject, Whom};
use core_decls::grant::{Holder, HolderKind, powers};
use core_decls::schedule::{JobDecl, When};
use core_gate::commit::every_receipt;
use core_gate::judge::pack_holder;
use core_gate::{Receipt, ReceiptEnd};
use core_pack_api::{
    ActInput, Answer, Declaration, EffectDecl, HeardChanges, HeardHow, InnerCall, Undo, VerbDecl,
};
use core_rows::store::{Batch, Draft, RowKey, View};
use laboratory::*;

const TARGET: Name = Name::new("target");
const TARGET_LOG: Name = Name::new("target.log");
const TARGET_WRITE_EFFECT: Name = Name::new("target.effect");
const TARGET_PACK_GUARDED_EFFECT: Name = Name::new("target.pack_guarded_effect");
const TARGET_RECORD: Name = Name::new("target.record");
const TARGET_CORE_GUARDED: Name = Name::new("target.core_guarded");
const TARGET_PACK_GUARDED: Name = Name::new("target.pack_guarded");
const TARGET_ONE_WAY: Name = Name::new("target.one_way");
const TARGET_OUTBOUND: Name = Name::new("target.outbound");
const TARGET_UNHELD: Name = Name::new("target.unheld");

const WORKER: Name = Name::new("worker");
const WORKER_TRIGGER: Name = Name::new("worker.trigger");
const WORKER_ORDER: Name = Name::new("worker.order");
const WORKER_FIRE: Name = Name::new("worker.fire");
const WORKER_SET_ORDER: Name = Name::new("worker.set_order");
const WORKER_PROXY: Name = Name::new("worker.proxy");
const WORKER_SWEEP: Name = Name::new("worker.sweep");

fn target_decl() -> Declaration {
    let mut d = declared(TARGET, &[]);
    d.kinds = vec![table(&TARGET_LOG)];
    d.effects = vec![
        EffectDecl {
            name: TARGET_WRITE_EFFECT,
            guarded: false,
        },
        EffectDecl {
            name: TARGET_PACK_GUARDED_EFFECT,
            guarded: true,
        },
    ];
    let write_with = |name: Name, class: Name, undo: Undo, effects: &[Name]| {
        VerbDecl::write(name, TARGET, TARGET, class, undo, effects)
    };
    d.verbs = vec![
        writes(&TARGET, &TARGET_RECORD),
        write_with(
            TARGET_CORE_GUARDED,
            REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: TARGET_CORE_GUARDED,
            },
            &[TARGET_WRITE_EFFECT, core_checkin::effects::ERASE],
        ),
        write_with(
            TARGET_PACK_GUARDED,
            REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: TARGET_PACK_GUARDED,
            },
            &[TARGET_PACK_GUARDED_EFFECT],
        ),
        write_with(
            TARGET_ONE_WAY,
            REVERSIBLE_WORK,
            Undo::OneWay,
            &[TARGET_WRITE_EFFECT],
        ),
        write_with(
            TARGET_OUTBOUND,
            OUTBOUND_SEND,
            Undo::ByVerb {
                verb: TARGET_OUTBOUND,
            },
            &[TARGET_WRITE_EFFECT],
        ),
        writes(&TARGET, &TARGET_UNHELD),
    ];
    d
}

fn target_pack() -> Pack {
    pack_of(target_decl(), |run| {
        let tag: String = run.args();
        let key = RowKey::new(TARGET_LOG, tag.as_bytes().to_vec());
        let row = Draft::of(key, TARGET_LOG, run.cx.place, &tag);
        Ok(Answer {
            batch: Batch::new().put(row),
            output: encode(&tag),
            ..Answer::default()
        })
    })
}

fn verb_for(kind: &str) -> Name {
    match kind {
        "record" => TARGET_RECORD,
        "core_guarded" => TARGET_CORE_GUARDED,
        "pack_guarded" => TARGET_PACK_GUARDED,
        "one_way" => TARGET_ONE_WAY,
        "outbound" => TARGET_OUTBOUND,
        "unheld" => TARGET_UNHELD,
        other => panic!("unknown target kind: {other}"),
    }
}

fn worker_decl() -> Declaration {
    let mut d = hears(WORKER, &[WORKER_TRIGGER]);
    d.kinds = vec![table(&WORKER_TRIGGER), table(&WORKER_ORDER)];
    d.verbs.extend([
        writes(&WORKER, &WORKER_FIRE),
        writes(&WORKER, &WORKER_SET_ORDER),
        writes(&WORKER, &WORKER_PROXY),
        writes(&WORKER, &WORKER_SWEEP),
    ]);
    d.jobs.push(
        JobDecl::new(WORKER_SWEEP, When::Every { period_ms: 60_000 }).under_power(powers::WORK),
    );
    // Holds every target verb except TARGET_UNHELD.
    d.grant_asked.powers.extend([
        TARGET_RECORD,
        TARGET_CORE_GUARDED,
        TARGET_PACK_GUARDED,
        TARGET_ONE_WAY,
        TARGET_OUTBOUND,
    ]);
    d
}

fn worker_pack() -> Pack {
    let heard = Name::new("worker.heard");
    pack_of(worker_decl(), move |run| {
        if *run.verb == WORKER_FIRE {
            let (kind, tag): (String, String) = run.args();
            let key = RowKey::new(WORKER_TRIGGER, format!("{kind}:{tag}").into_bytes());
            let row = Draft::of(key, WORKER_TRIGGER, run.cx.place, &tag);
            return Ok(Answer {
                batch: Batch::new().put(row),
                ..Answer::default()
            });
        }
        if *run.verb == WORKER_SET_ORDER {
            let order: (String, String) = run.args();
            return Ok(run.put(&WORKER_ORDER, &order));
        }
        if *run.verb == WORKER_PROXY {
            let (kind, tag): (String, String) = run.args();
            let frame = ActInput {
                args: encode(&tag),
                ..ActInput::default()
            }
            .encode();
            return match run.core.call_verb(&verb_for(&kind), &frame) {
                InnerCall::Done(output) => Ok(Answer {
                    output,
                    ..Answer::default()
                }),
                InnerCall::Held(h) => Ok(Answer::waiting_on(h)),
                InnerCall::Refused(r) => Err(r),
                InnerCall::DoneNotAtHand(_) => Ok(Answer::default()),
            };
        }
        if *run.verb == heard {
            let changes = HeardChanges::read(run.input)?;
            for change in changes.changes {
                if change.kind != WORKER_TRIGGER || change.how != HeardHow::Written {
                    continue;
                }
                let raw = String::from_utf8(change.key.key).unwrap();
                let (kind, tag) = raw.split_once(':').unwrap();
                let frame = ActInput {
                    args: encode(&tag.to_string()),
                    ..ActInput::default()
                }
                .encode();
                let _ = run.core.call_verb(&verb_for(kind), &frame);
            }
            return Ok(Answer::default());
        }
        if *run.verb == WORKER_SWEEP {
            let Some(row) = run.view.get(&item(&WORKER_ORDER)) else {
                return Ok(Answer::default());
            };
            let (kind, tag): (String, String) = row.read().unwrap();
            let frame = ActInput {
                args: encode(&tag),
                ..ActInput::default()
            }
            .encode();
            let _ = run.core.call_verb(&verb_for(&kind), &frame);
            return Ok(Answer {
                batch: Batch::new().delete(item(&WORKER_ORDER)),
                ..Answer::default()
            });
        }
        unreachable!("unexpected verb {}", run.verb);
    })
}

fn bare_lab() -> Lab {
    let target = target_pack();
    let worker = worker_pack();
    let (t_decl, w_decl) = (target.0.clone(), worker.0.clone());
    let mut lab = Lab::bare(Rooting::Rooted, vec![target, worker]);
    lab.install(&t_decl);
    lab.install(&w_decl);
    lab.rest();
    lab
}

fn log_row(lab: &Lab, tag: &str) -> bool {
    lab.rows()
        .get(&RowKey::new(TARGET_LOG, tag.as_bytes().to_vec()))
        .is_some()
}

fn receipts_of(lab: &Lab, verb: &Name) -> Vec<Receipt> {
    every_receipt(&lab.rows())
        .into_iter()
        .filter(|r| r.verb == *verb)
        .collect()
}

#[test]
fn the_same_nested_act_inside_a_persons_call_is_judged_as_today() {
    let mut lab = bare_lab();
    let worker = pack_holder(&WORKER);

    // Baseline: from inside worker's own work (both its hearing entry and a job firing),
    // the plain nested call under worker's own Grant goes with no ask.
    let asks_before = lab.footprint()[0];
    lab.owner(WORKER_FIRE, &("record".to_string(), "heard_ok".to_string()));
    lab.rest();
    assert!(log_row(&lab, "heard_ok"));
    assert_eq!(lab.footprint()[0], asks_before);

    lab.owner(
        WORKER_SET_ORDER,
        &("record".to_string(), "job_ok".to_string()),
    );
    lab.later(60_000);
    lab.rest();
    assert!(log_row(&lab, "job_ok"));
    assert_eq!(lab.footprint()[0], asks_before);
    let own_receipts = receipts_of(&lab, &TARGET_RECORD);
    assert_eq!(own_receipts.len(), 2);
    assert!(own_receipts.iter().all(|r| {
        r.actor == worker
            && r.actor.kind == HolderKind::Pack
            && r.end == ReceiptEnd::Applied
            && r.under.len() == 1
    }));

    // Unchanged: a power the pack's Grant does not hold is still refused from inside own work.
    lab.owner(WORKER_FIRE, &("unheld".to_string(), "no_power".to_string()));
    lab.rest();
    assert!(!log_row(&lab, "no_power"));
    assert_eq!(lab.footprint()[0], asks_before);
    let unheld = receipts_of(&lab, &TARGET_UNHELD);
    assert_eq!(unheld.len(), 1);
    assert_eq!(unheld[0].end, ReceiptEnd::Refused);
    assert_eq!(
        unheld[0].word.as_ref(),
        Some(&core_grant::words::MISSING_POWER)
    );

    // Unchanged: the same nested call inside a person's call does NOT borrow the pack's Grant
    // or standing-grant work status.
    // 1. Person lacks TARGET_RECORD while worker holds it -> refused missing_power.
    let bea = lab.let_in("Bea", &[WORKER_PROXY]);
    let no_power = lab.call(
        &bea,
        WORKER_PROXY,
        &("record".to_string(), "bea_missing".to_string()),
    );
    assert_eq!(refused(no_power).word, core_grant::words::MISSING_POWER);
    assert!(!log_row(&lab, "bea_missing"));

    // 2. Person holds TARGET_RECORD, with an Owner's row asking for Bea's target writes ->
    //    inner act is judged as Bea's (HELD), while worker's own work still goes with no ask.
    lab.give(Holder::person(bea.person), &[TARGET_RECORD]);
    lab.mode(
        Whom::Person(bea.person),
        Subject::Effect(TARGET_WRITE_EFFECT),
        Mode::AlwaysAsk,
    );
    let asks_before_bea = lab.footprint()[0];
    let _ = held(lab.call(
        &bea,
        WORKER_PROXY,
        &("record".to_string(), "bea_held".to_string()),
    ));
    assert!(!log_row(&lab, "bea_held"));
    assert_eq!(lab.footprint()[0], asks_before_bea + 1);

    // Worker's own hearing act still runs unasked despite Bea's row.
    let asks_before_again = lab.footprint()[0];
    lab.owner(
        WORKER_FIRE,
        &("record".to_string(), "heard_still_ok".to_string()),
    );
    lab.rest();
    assert!(log_row(&lab, "heard_still_ok"));
    assert_eq!(lab.footprint()[0], asks_before_again);

    // 3. Another person holding both powers with no mode row runs under BOTH holders' Grants
    //    with the person as actor (not the pack's standing Grant alone).
    let cal = lab.let_in("Cal", &[WORKER_PROXY, TARGET_RECORD]);
    let (_, outer_receipt) = done(lab.call(
        &cal,
        WORKER_PROXY,
        &("record".to_string(), "cal_ok".to_string()),
    ));
    assert_eq!(outer_receipt.actor, Holder::person(cal.person));
    assert!(log_row(&lab, "cal_ok"));
    let cal_inner = receipts_of(&lab, &TARGET_RECORD)
        .into_iter()
        .find(|r| r.actor == Holder::person(cal.person) && r.end == ReceiptEnd::Applied)
        .expect("Cal's inner target.record applied");
    assert_eq!(cal_inner.under.len(), 2);
}

#[test]
fn a_nested_act_with_a_guarded_effect_from_inside_own_work_is_not_let_go() {
    let mut lab = bare_lab();

    // From inside worker's hearing entry (own work), none of these is let go even though
    // worker's standing Grant holds all four powers:
    // 1. core guarded effect (`core_checkin::effects::ERASE`)
    // 2. pack-declared guarded effect (`EffectDecl { guarded: true }`)
    // 3. verb declared one-way (`Undo::OneWay`)
    // 4. verb outside reversible work (`OUTBOUND_SEND`)
    for (kind, verb, tag) in [
        ("core_guarded", TARGET_CORE_GUARDED, "heard_core_guarded"),
        ("pack_guarded", TARGET_PACK_GUARDED, "heard_pack_guarded"),
        ("one_way", TARGET_ONE_WAY, "heard_one_way"),
        ("outbound", TARGET_OUTBOUND, "heard_outbound"),
    ] {
        let asks_before = lab.footprint()[0];
        lab.owner(WORKER_FIRE, &(kind.to_string(), tag.to_string()));
        lab.rest();
        assert!(!log_row(&lab, tag), "{kind} must not run unasked");
        assert_eq!(
            lab.footprint()[0],
            asks_before + 1,
            "{kind} must open an ask"
        );
        let recs = receipts_of(&lab, &verb);
        assert_eq!(recs.len(), 1, "one held receipt for {kind}");
        assert_eq!(recs[0].end, ReceiptEnd::Held, "{kind} must be held");
    }

    // The same from inside a firing of worker's own job: core and pack-declared guarded effects
    // are held, not let go.
    for (kind, verb, tag) in [
        ("core_guarded", TARGET_CORE_GUARDED, "job_core_guarded"),
        ("pack_guarded", TARGET_PACK_GUARDED, "job_pack_guarded"),
    ] {
        let asks_before = lab.footprint()[0];
        lab.owner(WORKER_SET_ORDER, &(kind.to_string(), tag.to_string()));
        lab.later(60_000);
        lab.rest();
        assert!(!log_row(&lab, tag), "job {kind} must not run unasked");
        assert_eq!(
            lab.footprint()[0],
            asks_before + 1,
            "job {kind} must open an ask"
        );
        let recs = receipts_of(&lab, &verb);
        assert_eq!(recs.len(), 2, "second held receipt for {kind}");
        assert!(
            recs.iter().all(|r| r.end == ReceiptEnd::Held),
            "all {kind} receipts must be held"
        );
    }
}

/// H-6: `memory.read_row` and `memory.search` invoked inside a nested act carrying a mixed-scope room
/// audience (Owner + project-only member) must not fail with `scope.audience_wider` and must never leak
/// SEALED or Vault-only `TABLE_DOCUMENT` `OpId`s in `EntityBody.text_version`, while still hydrating
/// `text_version` for entities whose document edits are visible to the entire audience.
#[test]
fn mixed_scope_memory_read_and_search_hide_sealed_and_vault_doc_ops() {
    use core_base::fingerprint::Id;
    use core_gate::core_body::part_a::memory::{
        DocumentEditForm, EDIT_DOCUMENT, PUT_ENTITY, PutEntityInput, READ_ROW, SEARCH, SearchHit,
        SearchQuery, SeenRow,
    };
    use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd};
    use core_gate::core_body::part_b::grant::GIVE;
    use core_grant::fold::Give;
    use core_grant::{GrantKind, Reach};
    use core_memory::shapes::TABLE_DOCUMENT;
    use core_pack_api::ShownTo;
    use core_rows::memory::{EntityBody, Source, TABLE_ENTITY};
    use core_rows::scope::level;
    use core_rows::store::{DocumentForm, KindDecl, Shape};

    const H6_PACK: Name = Name::new("h6_reader");
    const H6_DOC: Name = Name::new("h6_reader.doc");
    const H6_READ: Name = Name::new("h6_reader.nested_read");
    const H6_SEARCH: Name = Name::new("h6_reader.nested_search");

    let mut decl = declared(H6_PACK, &[]);
    let mut doc_kind = KindDecl::new(
        H6_DOC,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    doc_kind.indexed.words = true;
    decl.kinds = vec![doc_kind];
    let mut read_verb = VerbDecl::read(H6_READ, H6_PACK, H6_PACK);
    read_verb.shows_to = ShownTo::Input {
        people: true,
        contacts: true,
    };
    let mut search_verb = VerbDecl::read(H6_SEARCH, H6_PACK, H6_PACK);
    search_verb.shows_to = ShownTo::Input {
        people: true,
        contacts: true,
    };
    decl.verbs = vec![read_verb, search_verb];
    decl.grant_asked.powers.insert(powers::READ);

    let pack = pack_of(decl, |run| {
        let (target_verb, target_args) = if *run.verb == H6_READ {
            let key: RowKey = run.args();
            (READ_ROW, encode(&key))
        } else {
            let query: SearchQuery = run.args();
            (SEARCH, encode(&query))
        };
        let frame = ActInput {
            args: target_args,
            ..ActInput::default()
        }
        .encode();
        match run.core.call_verb(&target_verb, &frame) {
            InnerCall::Done(bytes) => Ok(Answer {
                output: bytes,
                ..Answer::default()
            }),
            InnerCall::Refused(refusal) => Err(refusal),
            other => panic!("unexpected nested call answer: {other:?}"),
        }
    });

    let mut lab = Lab::with_packs(vec![pack]);
    let vault_world = core_gate::open::vault_place();
    let (_project_id, project) = lab.start_project("H6 Project", None);

    // Project-only member: holds READ and the two pack read verbs at `project` alone (not vault-wide, not sealed).
    let local = lab.let_in("local_h6", &[]);
    let give_local = Give::new(
        local.holder(),
        None,
        [powers::READ, H6_READ, H6_SEARCH].into_iter().collect(),
        Reach::At(project),
        GrantKind::Ordinary,
    );
    lab.owner(GIVE, &give_local);

    // Room at `project` holds both Owner and `local`, so `ShownTo::Input` verbs at `project` carry a mixed-scope audience.
    let room: Id = lab
        .rows()
        .scan(&core_scope::TABLE_ROOM, b"")
        .into_iter()
        .find_map(|(_, row)| {
            core_scope::room::RoomRoster::from_bytes(&row.body)
                .ok()
                .filter(|r| *r.place() == project)
                .map(|r| r.room())
        })
        .unwrap_or_else(|| decode(&done(lab.call_at(OWNER, MAKE_ROOM, &Nothing, project)).0));
    done(lab.call_at(
        OWNER,
        ADD_TO_ROOM,
        &RoomAdd {
            room,
            who: local.person.0,
            history: History::Full,
            role: None,
        },
        project,
    ));

    // A SEALED source entity at `project`.
    let sealed_source: RowKey = decode(
        &done(lab.call_at(
            OWNER,
            PUT_ENTITY,
            &PutEntityInput {
                kind: H6_DOC,
                origin: b"h6-sealed-src".to_vec(),
                label: "sealed source".into(),
                fields: Default::default(),
                level: level::SEALED,
                written_from: Vec::new(),
            },
            project,
        ))
        .0,
    );

    // 1. Project entity with a visible edit followed by a SEALED-lineage `TABLE_DOCUMENT` edit.
    let entity_sealed = lab.keep_entity(OWNER, H6_DOC, "amber lantern", project);
    done(lab.call_at(
        OWNER,
        EDIT_DOCUMENT,
        &DocumentEditForm::splice(
            entity_of(&entity_sealed),
            0,
            0,
            "public base".into(),
            Source::UserStated,
            Vec::new(),
        ),
        project,
    ));
    done(lab.call_at(
        OWNER,
        EDIT_DOCUMENT,
        &DocumentEditForm::splice(
            entity_of(&entity_sealed),
            11,
            0,
            " sealed addendum".into(),
            Source::UserStated,
            vec![sealed_source],
        ),
        project,
    ));

    // 2. Project entity whose `TABLE_DOCUMENT` edit lives at Vault scope (outside `project`).
    let entity_vault = lab.keep_entity(OWNER, H6_DOC, "cedar compass", project);
    done(lab.call_at(
        OWNER,
        EDIT_DOCUMENT,
        &DocumentEditForm::splice(
            entity_of(&entity_vault),
            0,
            0,
            "vault only note".into(),
            Source::UserStated,
            Vec::new(),
        ),
        project,
    ));
    let vault_doc_ops: Vec<(Vec<u8>, core_rows::store::Row)> =
        lab.rows().scan(&TABLE_DOCUMENT, &entity_vault.key);
    assert!(
        !vault_doc_ops.is_empty(),
        "entity_vault must have a document op"
    );
    let mut move_to_vault = Batch::new();
    for (k, row) in vault_doc_ops {
        move_to_vault = move_to_vault.put(Draft::new(
            RowKey::new(TABLE_DOCUMENT, k),
            row.kind,
            vault_world,
            row.body,
        ));
    }
    lab.plant(move_to_vault);

    // 3. Project entity with only a visible project `TABLE_DOCUMENT` edit (control).
    let entity_public = lab.keep_entity(OWNER, H6_DOC, "maple bridge", project);
    done(lab.call_at(
        OWNER,
        EDIT_DOCUMENT,
        &DocumentEditForm::splice(
            entity_of(&entity_public),
            0,
            0,
            "open bridge text".into(),
            Source::UserStated,
            Vec::new(),
        ),
        project,
    ));

    // Direct Owner reads prove all three entities actually carry live `text_version` heads.
    let direct_version = |lab: &mut Lab, key: &RowKey| {
        let seen: Option<SeenRow> = decode(&done(lab.call_at(OWNER, READ_ROW, key, project)).0);
        seen.expect("owner sees entity")
            .row
            .read::<EntityBody>()
            .expect("entity body")
            .text_version
            .expect("owner sees document head")
    };
    let sealed_version = direct_version(&mut lab, &entity_sealed);
    let vault_version = direct_version(&mut lab, &entity_vault);
    let public_version = direct_version(&mut lab, &entity_public);
    assert!(!sealed_version.heads.is_empty());
    assert!(!vault_version.heads.is_empty());
    assert!(!public_version.heads.is_empty());

    // Nested `memory.read_row` under the mixed-scope room audience: zero `scope.audience_wider`,
    // zero SEALED or Vault-only `OpId` leakage, while public document head stays hydrated.
    let nested_read_sealed: Option<SeenRow> =
        decode(&done(lab.call_at(OWNER, H6_READ, &entity_sealed, project)).0);
    let body_sealed = nested_read_sealed
        .expect("entity_sealed itself is visible at project")
        .row
        .read::<EntityBody>()
        .expect("entity body");
    assert_eq!(
        body_sealed.text_version, None,
        "sealed TABLE_DOCUMENT OpIds must not leak into mixed-scope memory.read_row"
    );

    let nested_read_vault: Option<SeenRow> =
        decode(&done(lab.call_at(OWNER, H6_READ, &entity_vault, project)).0);
    let body_vault = nested_read_vault
        .expect("entity_vault itself is visible at project")
        .row
        .read::<EntityBody>()
        .expect("entity body");
    assert_eq!(
        body_vault.text_version, None,
        "vault-only TABLE_DOCUMENT OpIds must not leak into mixed-scope memory.read_row"
    );

    let nested_read_public: Option<SeenRow> =
        decode(&done(lab.call_at(OWNER, H6_READ, &entity_public, project)).0);
    let body_public = nested_read_public
        .expect("entity_public is visible")
        .row
        .read::<EntityBody>()
        .expect("entity body");
    assert_eq!(
        body_public.text_version,
        Some(public_version.clone()),
        "public project document head remains hydrated"
    );

    // Nested `memory.search` under the mixed-scope room audience: zero `scope.audience_wider`,
    // zero SEALED or Vault-only `OpId` leakage.
    let search_q = |words: &str| SearchQuery {
        words: Some(words.into()),
        vector: None,
        tables: vec![TABLE_ENTITY],
        limit: 10,
        inside: Vec::new(),
    };

    let hits_sealed: Vec<SearchHit> =
        decode(&done(lab.call_at(OWNER, H6_SEARCH, &search_q("lantern"), project)).0);
    for hit in &hits_sealed {
        if let Some(body) = hit.row.read::<EntityBody>()
            && let Some(ver) = &body.text_version
        {
            for op in &sealed_version.heads {
                assert!(
                    !ver.heads.contains(op),
                    "sealed OpId {op:?} leaked via mixed-scope memory.search"
                );
            }
        }
    }

    let hits_vault: Vec<SearchHit> =
        decode(&done(lab.call_at(OWNER, H6_SEARCH, &search_q("compass"), project)).0);
    let vault_hit = hits_vault
        .iter()
        .find(|hit| hit.key == entity_vault)
        .expect("visible entity_vault is returned by mixed-scope memory.search");
    let vault_hit_body = vault_hit.row.read::<EntityBody>().expect("entity body");
    assert_eq!(
        vault_hit_body.text_version, None,
        "vault-only TABLE_DOCUMENT OpIds must not leak via mixed-scope memory.search"
    );

    let hits_public: Vec<SearchHit> =
        decode(&done(lab.call_at(OWNER, H6_SEARCH, &search_q("maple"), project)).0);
    let public_hit = hits_public
        .iter()
        .find(|hit| hit.key == entity_public)
        .expect("entity_public is returned by mixed-scope memory.search");
    let public_hit_body = public_hit.row.read::<EntityBody>().expect("entity body");
    assert_eq!(
        public_hit_body.text_version,
        Some(public_version),
        "public project document head remains hydrated in memory.search"
    );
}
