//! The same nested verb runs under a worker's grant or the intersection with a caller's.

use crate::laboratory::*;
use core_base::register::Name;
use core_checkin::{
    Mode, Subject, Whom,
    classes::{OUTBOUND_SEND, REVERSIBLE_WORK},
};
use core_decls::grant::powers;
use core_decls::schedule::{JobDecl, When};
use core_gate::commit::every_receipt;
use core_gate::judge::pack_holder;
use core_gate::{Receipt, ReceiptEnd};
use core_pack_api::{
    Access, ActInput, Answer, EffectDecl, HeardChanges, HeardHow, InnerCall, Undo,
};
use core_rows::store::{Batch, Draft, RowKey, View};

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

fn target() -> Pack {
    let mut d = declared(TARGET, &[]);
    d.kinds.push(table(&TARGET_LOG));
    d.effects.push(EffectDecl {
        name: TARGET_PACK_GUARDED_EFFECT,
        guarded: true,
    });
    let mut core_guarded = writes(&TARGET, &TARGET_CORE_GUARDED);
    core_guarded.effects.push(core_checkin::effects::ERASE);
    let mut pack_guarded = writes(&TARGET, &TARGET_PACK_GUARDED);
    pack_guarded.effects = vec![TARGET_PACK_GUARDED_EFFECT];
    let mut once = writes(&TARGET, &TARGET_ONE_WAY);
    once.access = Access::Write {
        class: REVERSIBLE_WORK,
        undo: Undo::OneWay,
    };
    let mut outbound = writes(&TARGET, &TARGET_OUTBOUND);
    outbound.access = Access::Write {
        class: OUTBOUND_SEND,
        undo: Undo::ByVerb {
            verb: TARGET_OUTBOUND,
        },
    };
    d.verbs = vec![
        writes(&TARGET, &TARGET_RECORD),
        core_guarded,
        pack_guarded,
        once,
        outbound,
        writes(&TARGET, &TARGET_UNHELD),
    ];
    pack_of(d, |run| {
        let tag: String = run.args();
        let key = RowKey::new(TARGET_LOG, tag.as_bytes().to_vec());
        let row = Draft::of(key, TARGET_LOG, run.cx.place, &tag);
        Ok(Answer {
            batch: Batch::new().put(row),
            ..says(&tag)
        })
    })
}

fn worker() -> Pack {
    let mut d = hears(WORKER, &[WORKER_TRIGGER]);
    d.kinds = vec![table(&WORKER_TRIGGER), table(&WORKER_ORDER)];
    for verb in [WORKER_FIRE, WORKER_SET_ORDER, WORKER_PROXY, WORKER_SWEEP] {
        d.verbs.push(writes(&WORKER, &verb));
    }
    d.jobs.push(
        JobDecl::new(WORKER_SWEEP, When::Every { period_ms: 60_000 }).under_power(powers::WORK),
    );
    d.grant_asked.powers.extend([
        TARGET_RECORD,
        TARGET_CORE_GUARDED,
        TARGET_PACK_GUARDED,
        TARGET_ONE_WAY,
        TARGET_OUTBOUND,
    ]);
    pack_of(d, |run| {
        let nested = |(verb, tag): (Name, String)| {
            let frame = plain_input(&tag);
            run.core.call_verb(&verb, &frame.encode())
        };
        match run.verb.as_str() {
            "worker.fire" => {
                let order: (Name, String) = run.args();
                let key = RowKey::new(WORKER_TRIGGER, encode(&order));
                let row = Draft::of(key, WORKER_TRIGGER, run.cx.place, &order.1);
                Ok(Answer {
                    batch: Batch::new().put(row),
                    ..Answer::default()
                })
            }
            "worker.set_order" => Ok(run.put(&WORKER_ORDER, &run.args::<(Name, String)>())),
            "worker.proxy" => match nested(run.args()) {
                InnerCall::Done(output) => Ok(Answer {
                    output,
                    ..Answer::default()
                }),
                InnerCall::Held(h) => Ok(Answer::waiting_on(h)),
                InnerCall::Refused(r) => Err(r),
                InnerCall::DoneNotAtHand(why) => panic!("missing nested result: {why:?}"),
            },
            "worker.heard" => {
                for change in HeardChanges::read(run.input)?.changes {
                    if change.kind == WORKER_TRIGGER && change.how == HeardHow::Written {
                        drop(nested(decode(&change.key.key)));
                    }
                }
                Ok(Answer::default())
            }
            "worker.sweep" => {
                let key = item(&WORKER_ORDER);
                let Some(row) = run.view.get(&key) else {
                    return Ok(Answer::default());
                };
                drop(nested(row.read().unwrap()));
                Ok(Answer {
                    batch: Batch::new().delete(key),
                    ..Answer::default()
                })
            }
            _ => unreachable!("unexpected verb {}", run.verb),
        }
    })
}

fn bare_lab() -> Lab {
    let packs = vec![target(), worker()];
    let mut lab = Lab::bare(Rooting::Rooted, packs.clone());
    for Pack(d, _) in packs {
        lab.install(&d);
    }
    lab.rest();
    lab
}

fn recorded(lab: &Lab, tag: &str) -> bool {
    lab.rows()
        .get(&RowKey::new(TARGET_LOG, tag.as_bytes().to_vec()))
        .is_some()
}

fn receipts_of(lab: &Lab, verb: Name) -> Vec<Receipt> {
    every_receipt(&lab.rows())
        .into_iter()
        .filter(|r| r.verb == verb)
        .collect()
}

fn run_work(lab: &mut Lab, entry: Name, verb: Name, tag: &str, expected: ReceiptEnd) -> Receipt {
    let asks = lab.footprint()[0];
    let before = receipts_of(lab, verb.clone());
    lab.owner(entry.clone(), &(verb.clone(), tag));
    if entry == WORKER_SET_ORDER {
        lab.later(60_000);
    }
    lab.rest();
    let after = receipts_of(lab, verb);
    assert_eq!(after.len(), before.len() + 1, "{tag}");
    let receipt = after
        .into_iter()
        .find(|r| !before.iter().any(|old| old.id == r.id))
        .unwrap();
    assert_eq!(receipt.actor, pack_holder(&WORKER), "{tag}");
    assert_eq!(receipt.end, expected, "{tag}");
    assert_eq!(recorded(lab, tag), expected == ReceiptEnd::Applied, "{tag}");
    assert_eq!(
        lab.footprint()[0],
        asks + usize::from(expected == ReceiptEnd::Held),
        "{tag}"
    );
    receipt
}

#[test]
fn the_same_nested_act_inside_a_persons_call_is_judged_as_today() {
    let mut lab = bare_lab();
    for (entry, tag) in [(WORKER_FIRE, "heard_ok"), (WORKER_SET_ORDER, "job_ok")] {
        let receipt = run_work(&mut lab, entry, TARGET_RECORD, tag, ReceiptEnd::Applied);
        assert_eq!(receipt.under.len(), 1);
    }
    let denied = run_work(
        &mut lab,
        WORKER_FIRE,
        TARGET_UNHELD,
        "no_power",
        ReceiptEnd::Refused,
    );
    assert_eq!(denied.word, Some(core_grant::words::MISSING_POWER));

    let bea = lab.let_in("Bea", &[WORKER_PROXY]);
    let no_power = lab.call(&bea, WORKER_PROXY, &(TARGET_RECORD, "bea_missing"));
    assert_eq!(refused(no_power).word, core_grant::words::MISSING_POWER);
    assert!(!recorded(&lab, "bea_missing"));
    lab.give(bea.holder(), &[TARGET_RECORD]);
    lab.mode(
        Whom::Person(bea.person),
        Subject::Effect(TARGET_WRITE_EFFECT),
        Mode::AlwaysAsk,
    );
    let asks = lab.footprint()[0];
    held(lab.call(&bea, WORKER_PROXY, &(TARGET_RECORD, "bea_held")));
    assert!(!recorded(&lab, "bea_held"));
    assert_eq!(lab.footprint()[0], asks + 1);
    run_work(
        &mut lab,
        WORKER_FIRE,
        TARGET_RECORD,
        "heard_still_ok",
        ReceiptEnd::Applied,
    );

    let cal = lab.let_in("Cal", &[WORKER_PROXY, TARGET_RECORD]);
    let (_, outer) = done(lab.call(&cal, WORKER_PROXY, &(TARGET_RECORD, "cal_ok")));
    assert_eq!(outer.actor, cal.holder());
    assert!(recorded(&lab, "cal_ok"));
    let inner = receipts_of(&lab, TARGET_RECORD)
        .into_iter()
        .find(|r| r.actor == cal.holder() && r.end == ReceiptEnd::Applied)
        .unwrap();
    assert_eq!(inner.under.len(), 2);
}

#[test]
fn a_nested_act_with_a_guarded_effect_from_inside_own_work_is_not_let_go() {
    let mut lab = bare_lab();
    for verb in [
        TARGET_CORE_GUARDED,
        TARGET_PACK_GUARDED,
        TARGET_ONE_WAY,
        TARGET_OUTBOUND,
    ] {
        for entry in [WORKER_FIRE, WORKER_SET_ORDER] {
            let tag = format!("{entry}:{verb}");
            run_work(&mut lab, entry, verb.clone(), &tag, ReceiptEnd::Held);
        }
        let receipts = receipts_of(&lab, verb);
        assert_eq!(receipts.len(), 2);
        assert!(receipts.iter().all(|r| r.end == ReceiptEnd::Held));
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
        DocumentEditForm, EDIT_DOCUMENT, PUT_ENTITY, READ_ROW, SEARCH, SearchHit, SearchQuery,
        SeenRow,
    };
    use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd};
    use core_memory::shapes::TABLE_DOCUMENT;
    use core_pack_api::ShownTo;
    use core_rows::memory::{EntityBody, Source, TABLE_ENTITY};
    use core_rows::scope::level;
    use core_rows::store::{DocumentForm, KindDecl, Shape};

    const H6_PACK: Name = Name::new("h6_reader");
    const H6_DOC: Name = Name::new("h6_reader.doc");
    const H6_READ: Name = Name::new("h6_reader.nested_read");
    const H6_SEARCH: Name = Name::new("h6_reader.nested_search");

    let mut decl = declared(H6_PACK, &[H6_READ, H6_SEARCH]);
    let mut doc = KindDecl::new(
        H6_DOC,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    doc.indexed.words = true;
    decl.kinds.push(doc);
    for verb in &mut decl.verbs {
        verb.shows_to = ShownTo::Input {
            people: true,
            contacts: true,
        };
    }
    decl.grant_asked.powers.insert(powers::READ);
    let pack = pack_of(decl, |run| {
        let target = if run.verb == &H6_READ {
            READ_ROW
        } else {
            SEARCH
        };
        let args = decode::<ActInput>(run.input).args;
        let frame = ActInput {
            args,
            ..ActInput::default()
        };
        run.relay(&target, &frame.encode())
    });
    let mut lab = Lab::with_packs(vec![pack]);
    let vault_world = core_gate::open::vault_place();
    let (_project_id, project) = lab.start_project("H6 Project", None);

    // Project-only member: holds READ and the two pack read verbs at `project` alone (not vault-wide, not sealed).
    let local = lab.let_in("local_h6", &[]);
    lab.give_at(local.holder(), &[powers::READ, H6_READ, H6_SEARCH], project);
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
        .unwrap_or_else(|| lab.read_at(OWNER, MAKE_ROOM, &Nothing, project));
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

    let sealed_source: RowKey = lab.read_at(
        OWNER,
        PUT_ENTITY,
        &entity_input(H6_DOC, b"h6-sealed-src", "sealed source", level::SEALED),
        project,
    );

    let edit = |lab: &mut Lab, key: &RowKey, at, text: &str, sources| {
        let edit = DocumentEditForm::splice(
            entity_of(key),
            at,
            0,
            text.into(),
            Source::UserStated,
            sources,
        );
        done(lab.call_at(OWNER, EDIT_DOCUMENT, &edit, project));
    };
    let sealed = lab.keep_entity(OWNER, H6_DOC, "amber lantern", project);
    edit(&mut lab, &sealed, 0, "public base", vec![]);
    edit(
        &mut lab,
        &sealed,
        11,
        " sealed addendum",
        vec![sealed_source],
    );
    let public = lab.keep_entity(OWNER, H6_DOC, "maple bridge", project);
    edit(&mut lab, &public, 0, "open bridge text", vec![]);
    let entity_vault = lab.keep_entity(OWNER, H6_DOC, "cedar compass", project);
    edit(&mut lab, &entity_vault, 0, "vault only note", vec![]);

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

    for (key, term) in [
        (&sealed, "lantern"),
        (&entity_vault, "compass"),
        (&public, "maple"),
    ] {
        let visible = key == &public;
        let version = |lab: &mut Lab, verb| {
            let seen: Option<SeenRow> = lab.read_at(OWNER, verb, key, project);
            seen.expect("entity visible at project")
                .row
                .read::<EntityBody>()
                .unwrap()
                .text_version
        };
        let direct = version(&mut lab, READ_ROW).expect("owner sees document head");
        assert!(!direct.heads.is_empty());
        let expected = visible.then_some(&direct);
        assert_eq!(version(&mut lab, H6_READ).as_ref(), expected, "read {term}");
        let query = SearchQuery {
            limit: 10,
            ..word_query(TABLE_ENTITY, term)
        };
        let hits: Vec<SearchHit> = lab.read_at(OWNER, H6_SEARCH, &query, project);
        let hit = hits.iter().find(|hit| &hit.key == key);
        // A sealed source can suppress the entire search hit. The vault-only edit cannot.
        if key != &sealed {
            assert!(hit.is_some(), "missing search hit for {term}");
        }
        if let Some(hit) = hit {
            assert_eq!(
                hit.row.read::<EntityBody>().unwrap().text_version.as_ref(),
                expected,
                "search {term}"
            );
        }
        if !visible {
            for hit in hits {
                let body = hit.row.read::<EntityBody>().expect("entity search");
                if let Some(version) = body.text_version {
                    assert!(
                        version.heads.iter().all(|h| !direct.heads.contains(h)),
                        "{term} leaked"
                    );
                }
            }
        }
    }
}
