//! A pack says plain facts of its own kinds, verbs and keys in its declaration, and the core reads the fact where it
//! would otherwise have to know the pack by its name: a pack nobody here has heard of gets what the packs of the
//! program get, and in a vault that accepted a pack before it said anything all stays as it was.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_decls::grant::powers;
use core_decls::setting::{CompareRule, KeyDecl, SlotValue, Value};
use core_gate::Gate;
use core_gate::core_body::part_a::setting::SET;
use core_gate::open::vault_place;
use core_pack::read_row;
use core_pack::verbs::REMOVE;
use core_pack_api::{Answer, Citation, VerbMark, Version};
use core_rows::memory::{EntityBody, TABLE_ENTITY};
use core_rows::scope::Place;
use core_rows::store::{KindDecl, RowKey, Shape, View};
use core_setting::SettingPlace;
use core_setting::words::WRONG_TYPE;
use laboratory::*;
use std::sync::Arc;
use std::thread;

const SUNDIAL: Name = Name::new("sundial");
const HOUR: Name = Name::new("sundial.hour");
const LIST: Name = Name::new("sundial.list");
const GLANCE: Name = Name::new("sundial.glance");
const WIND: Name = Name::new("sundial.wind");
const TURN: Name = Name::new("sundial.turn");

/// Where the things of these tests are kept.
fn garden() -> Place {
    world("garden")
}

/// The declaration of one kind of thing, and of the letters its pack asks for.
fn things(kind: &Name, letters: &str) -> (Vec<KindDecl>, Vec<(Name, Citation)>) {
    let thing = KindDecl::new(kind.clone(), TABLE_ENTITY, Shape::Entity { document: None });
    (
        vec![thing],
        vec![(kind.clone(), Citation::As(letters.into()))],
    )
}

/// A pack the core has never heard of: an hour is cited `hr`, and `sundial.list` lists rows. `sundial.glance` is the
/// same read, and its pack says nothing of it.
fn sundial() -> Pack {
    let mut d = declared(SUNDIAL, &[LIST, GLANCE]);
    (d.kinds, d.cited) = things(&HOUR, "hr");
    d.verb_marks = vec![(LIST, VerbMark::ListsRows)];
    d.grant_asked.powers.insert(powers::READ);
    pack_of(d, |run| {
        let mut hours = Vec::new();
        for (_, row) in run.view.scan(&TABLE_ENTITY, b"") {
            if row.kind == HOUR {
                hours.push(row.read::<EntityBody>().unwrap().label);
            }
        }
        hours.sort();
        Ok(says(&hours))
    })
}

/// The short id of the thing kept at `key`.
fn number(lab: &Lab, key: &RowKey) -> Option<String> {
    Gate::model_id(&lab.rows(), Id::from_stored(&key.key).unwrap())
}

/// The letters of the short id that a new thing of `kind` is given.
fn letters(lab: &mut Lab, kind: Name) -> String {
    let key = lab.keep_entity(OWNER, kind, "new", garden());
    let number = number(lab, &key).unwrap();
    number.trim_end_matches(|c: char| c.is_ascii_digit()).into()
}

#[test]
fn an_unknown_packs_thing_has_its_letters_and_its_list_is_whole_on_a_phone() {
    let mut lab = Lab::with_packs(vec![sundial()]);
    let owner = lab.next_owner_device();
    let dawn = lab.keep_entity(OWNER, HOUR, "dawn", garden());
    assert_eq!(number(&lab, &dawn).as_deref(), Some("hr1"));

    let mut phone = lab.phone();
    assert!(
        phone.gate.store_snapshot().get(&dawn).is_none(),
        "only its index is there"
    );
    let hours = |lab: &mut Lab, phone: &mut Phone, verb| -> Vec<String> {
        decode(&done(lab.call_on_phone(phone, &owner, verb, &(), garden())).0)
    };
    assert_eq!(hours(&mut lab, &mut phone, LIST), ["dawn"]);
    // The phone has opened one hour now, and of the next it holds the index alone.
    lab.keep_entity(OWNER, HOUR, "noon", garden());
    lab.exchange(&mut phone.gate);
    assert_eq!(hours(&mut lab, &mut phone, GLANCE), ["dawn"]);
    assert_eq!(hours(&mut lab, &mut phone, LIST), ["dawn", "noon"]);
}

/// A pack as a vault accepted it once: an older version, whose declaration says none of the facts.
fn silent(pack: Pack) -> Pack {
    let mut d = pack.0;
    d.version = Version::new(0, 0, 1);
    d.verb_marks.clear();
    d.cited.clear();
    for key in &mut d.keys {
        key.map_holds_names = false;
    }
    pack_of(d, |_| Ok(Answer::default()))
}

fn tasks() -> Pack {
    Pack(pack_tasks::declaration(), Arc::new(pack_tasks::body()))
}

/// The facts are the program's word at once: its Owner has accepted no version that says them. A number given before
/// stays, whatever its letters.
#[test]
fn an_old_vault_cites_its_tasks_and_notes_as_ever_and_a_skills_load_not_at_all() {
    let notes = || Pack(pack_notes::declaration(), Arc::new(pack_notes::body()));
    let skills = || Pack(pack_skills::declaration(), Arc::new(pack_skills::body()));
    let mut lab = Lab::with_packs([tasks(), notes(), skills()].map(silent).to_vec());
    let old = lab.keep_entity(OWNER, pack_tasks::kinds::TASK, "old", garden());
    let given = number(&lab, &old);
    assert!(given.is_some());

    let mut lab = lab.reopen_with(vec![tasks(), notes(), skills()]);
    // They ask nothing new, so this open took all three by itself and none waits for a yes.
    assert_eq!(lab.gate.changed_packs().len(), 0);
    for Pack(program, _) in [tasks(), notes(), skills()] {
        let (_, row) = read_row(&lab.rows(), &program.name).unwrap().unwrap();
        assert_eq!(row.pin_in_force(), Some(program.pin()));
    }
    let task = lab.keep_entity(OWNER, pack_tasks::kinds::TASK, "new", garden());
    let note = lab.keep_entity(OWNER, pack_notes::kinds::NOTE, "new", garden());
    let load = lab.keep(OWNER, pack_skills::kinds::LOAD, "shown", garden());
    lab.tick();
    let numbers = [&task, &note, &load, &old].map(|key| number(&lab, key));
    assert_eq!(
        numbers,
        [Some("tk1".into()), Some("no1".into()), None, given]
    );
}

#[test]
fn a_key_that_says_its_map_holds_names_takes_names_alone_whatever_it_is_called() {
    let [keepers, shades] = ["sundial.keepers", "sundial.shades"].map(Name::new);
    let empty = || Value::Map(Default::default());
    let key =
        |name: &Name| KeyDecl::new(name.clone(), empty(), empty(), CompareRule::NotComparable);
    let mut d = declared(SUNDIAL, &[]);
    d.keys = vec![key(&keepers).map_holds_names(), key(&shades)];
    let mut lab = Lab::with_packs(vec![pack_of(d, |_| Ok(Answer::default())), tasks()]);

    let text = |text: &str| Value::Text(text.into());
    let under_noon = |value| Value::Map([("noon".to_string(), value)].into());
    let no_names = [
        Value::List(vec![text("Ada")]),
        under_noon(text("Ada")),
        text(" \t"),
    ];
    for (key, names_alone) in [
        (keepers, true),
        (pack_tasks::keys::FORK_TEMPLATE, true),
        (shades, false),
    ] {
        let mut set = |value| {
            let (key, place) = (key.clone(), SettingPlace::Vault);
            lab.call(
                OWNER,
                SET,
                &SlotValue {
                    key,
                    place,
                    value: under_noon(value),
                },
            )
        };
        done(set(text("Ada")));
        for value in no_names.clone() {
            match names_alone {
                true => assert_eq!(refused(set(value)).word, WRONG_TYPE),
                false => drop(done(set(value))),
            }
        }
    }
}

/// The core's own letters are nobody else's, and of two packs that ask for the same the one that came into force first
/// has them. The others' things are cited as ordinary things of their table, and no pack is refused.
#[test]
fn letters_are_the_cores_then_the_first_packs_and_no_pack_is_refused_for_them() {
    let citing = |[pack, kind]: [&'static str; 2], letters| {
        let mut d = declared(Name::new(pack), &[]);
        (d.kinds, d.cited) = things(&Name::new(kind), letters);
        pack_of(d, |_| Ok(Answer::default()))
    };
    // The almanac came second, though its name comes first.
    let asks = [
        (["sundial", "sundial.hour"], "hr", "hr"),
        (["almanac", "almanac.day"], "hr", "en"),
        (["zodiac", "zodiac.sign"], "pr", "en"),
    ];
    let packs = asks.map(|(names, asked, _)| citing(names, asked)).to_vec();
    let mut lab = Lab::with_packs(packs).reopen();
    for ([_, kind], _, given) in asks {
        assert_eq!(letters(&mut lab, Name::new(kind)), given, "{kind}");
    }
}

/// The program's next version of the pack has the kind no more, and later the pack is removed and gone from the
/// program: the kind stays for its rows, and its letters with it.
#[test]
fn a_kind_that_its_pack_left_behind_is_cited_as_before() {
    let mut lab = Lab::with_packs(vec![sundial()]);
    assert_eq!(letters(&mut lab, HOUR), "hr");
    let mut next = declared(SUNDIAL, &[]);
    next.version = Version::new(1, 1, 0);
    let mut lab = lab.reopen_with(vec![pack_of(next, |_| Ok(Answer::default()))]);
    assert_eq!(letters(&mut lab, HOUR), "hr");
    lab.owner(REMOVE, &SUNDIAL);
    let mut lab = lab.reopen_with(vec![]);
    assert_eq!(letters(&mut lab, HOUR), "hr");
}

/// Of the marked reads one runs on a thread of its own, the other first on the Gate's. A mark opens nothing that a
/// check beside it closes: a read that is logged and a write go alone, whatever their pack says.
#[test]
fn marked_reads_go_beside_each_other_and_a_mark_opens_no_check() {
    let [pace, watched, log] = ["sundial.pace", "sundial.watched", "sundial.log"].map(Name::new);
    let mut d = declared(SUNDIAL, &[LIST, pace.clone(), GLANCE, watched.clone()]);
    d.kinds = vec![table(&log)];
    d.verbs[3].logged_in = Some(log);
    d.verbs.push(writes(&SUNDIAL, &WIND));
    d.verb_marks = [LIST, watched.clone(), WIND]
        .map(|verb| (verb, VerbMark::ReadBeside))
        .to_vec();
    d.verb_marks
        .push((pace.clone(), VerbMark::ReadBesideOnTheGatesThread));
    let here = thread::current().id();
    let mut lab = Lab::with_packs(vec![pack_of(d, move |_| {
        Ok(says(&(thread::current().id() == here)))
    })]);
    let beside = [&LIST, &pace, &GLANCE, &watched, &WIND].map(|verb| lab.gate.recall_read(verb));
    assert_eq!(beside, [true, true, false, false, false]);

    let t = lab.next();
    let requests = [LIST, pace].map(|verb| {
        let frame = lab.frame(&verb, encode(&()), vault_place());
        let mut request = lab.request(verb, frame, vault_place());
        request.presented = lab.proof(OWNER, request.call, t);
        request
    });
    let answers = lab
        .gate
        .recall_reads(&requests, |_| (t, t), &|_, _: &Name| || ());
    let on_the_gates = answers
        .unwrap()
        .into_iter()
        .map(|answer| decode(&done(answer).0));
    assert_eq!(on_the_gates.collect::<Vec<bool>>(), [false, true]);
}

/// Before its write waits for anybody and in its run: the body of a verb its pack marks for it is told who is a live
/// agent, and that of the pack's other verb is told of nobody.
#[test]
fn a_marked_verb_alone_is_told_who_is_a_live_agent() {
    use core_pack_api::{ActPowerDecl, PowerRequirement};
    let mut d = declared(SUNDIAL, &[]);
    d.verbs = [WIND, TURN].map(|verb| writes(&SUNDIAL, &verb)).to_vec();
    d.act_powers = [WIND, TURN].map(ActPowerDecl::open).to_vec();
    d.verb_marks = vec![(WIND, VerbMark::AsksLiveAgent)];
    let run = |run: Run| Ok(says(&run.core.person_is_live_agent(run.args())));
    let select = move |_verb: &Name,
                       _cx: &core_pack_api::ActContext,
                       _view: &dyn core_rows::store::View,
                       input: &[u8],
                       pick: &dyn core_pack_api::PowerSelect| {
        let frame: core_pack_api::ActInput = postcard::from_bytes(input).unwrap();
        let who: core_base::fingerprint::Id = postcard::from_bytes(&frame.args).unwrap();
        if pick.person_is_live_agent(who) {
            Ok(PowerRequirement::act_power())
        } else {
            Ok(PowerRequirement::ordinary())
        }
    };
    let mut lab = Lab::with_packs(vec![pack_with_select_power(d, run, select)]);
    let scout = lab.let_in_agent("Scout", &[]).person.0;
    let mina = lab.let_in("Mina", &[WIND, TURN]);
    let asked = [(WIND, scout), (WIND, mina.person.0), (TURN, scout)];
    let told = asked.map(|(verb, who)| lab.read::<_, bool>(OWNER, verb, &who));
    assert_eq!(told, [true, false, false]);

    lab.asks_first(mina.person, true);
    let mut seen = std::collections::BTreeSet::new();
    let mut next_is_power = |lab: &mut Lab, verb: Name, arg: &core_base::fingerprint::Id| {
        held(lab.call(&mina, verb, arg));
        let ask = lab
            .asks(OWNER)
            .into_iter()
            .find(|a| !seen.contains(&a.ask))
            .expect("new open ask");
        seen.insert(ask.ask);
        ask.opening.is_some()
    };
    assert!(
        next_is_power(&mut lab, WIND, &scout),
        "marked WIND on live agent must trigger act-power hold"
    );
    assert!(
        !next_is_power(&mut lab, WIND, &mina.person.0),
        "marked WIND on non-agent must stay on ordinary hold"
    );
    assert!(
        !next_is_power(&mut lab, TURN, &scout),
        "unmarked TURN on live agent must not see live-agent fact"
    );
}
