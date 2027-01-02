//! Scope and routing for `talk.read.place_asks`.

mod laboratory;
#[path = "laboratory/watch.rs"]
mod watch;

use core_gate::core_body::part_a::setting::SET;
use core_pack_api::decls::grant::Reach;
use core_pack_api::decls::setting::place_key;
use laboratory::*;
use pack_talk::forms::*;
use pack_talk::kept_forms::turn_row_key;
use pack_talk::{keys, kinds, powers, verbs, words};
use proofs_host::setting_key_power;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use watch::{Access, watched};

struct Office {
    lab: Lab,
    lead: LetIn,
    carrier: LetIn,
    fetcher: LetIn,
}

fn office() -> Office {
    let mut lab = Lab::open();
    Office {
        lead: lab.lead("lead"),
        carrier: lab.carrier("carrier"),
        fetcher: lab.person("fetcher"),
        lab,
    }
}

fn person(kind: &str, who: LetIn) -> Value {
    json!({"via": "person", "accepts": [kind], "to": who.person})
}

impl Office {
    fn entry(&self, handlers: Value) -> (String, Value) {
        let entry =
            json!({"room": self.lab.room.id, "lead": self.lead.person, "handlers": handlers});
        (place_key(&self.lab.room.place), entry)
    }

    /// The Owner signs `talk.carry` with these handlers for the room: the revision the read tells.
    fn carry(&mut self, handlers: Value) -> Id {
        let (key, entry) = self.entry(handlers);
        let set = self
            .lab
            .vault
            .set_signed(None, keys::CARRY, setting(&json!({ (key): entry })));
        let (_, receipt) = done(set, &SET);
        receipt.acts[0].0
    }

    fn handlers(&self) -> Value {
        json!({
            "ask": {"via": "relay", "accepts": ["ask"]},
            "job": {"via": "ticket", "accepts": ["job"]},
            "fetch": person("fetch", self.fetcher),
        })
    }

    fn ask(&mut self, text: &str) -> Posted {
        self.lab
            .post(Some(self.lead.key), self.lab.to(&[self.lab.owner]), text)
    }

    fn request(&mut self, who: LetIn, kind: &str) -> Id {
        let (title, tag) = (format!("request {kind}: x"), format!("request-{kind}"));
        self.lab.note(
            Some(who.key),
            &title,
            &["request", &tag],
            "the words of the request",
        )
    }

    /// The words that answer a request, by `who` to `to`.
    fn answer(&mut self, who: LetIn, to: &[Id], request: Id, kind: &str, end: End) {
        let text = format!("answer to request {} ({kind}): here", request.to_hex());
        let args = PostArgs {
            end,
            ..turn(self.lab.to(to), &text)
        };
        self.lab.post_with(Some(who.key), verbs::TURN_POST, &args);
    }

    fn read_of(&mut self, room: Option<Id>) -> RoutedAsks {
        let args = PlaceAsksArgs { room };
        self.lab
            .done(Some(self.carrier.key), verbs::READ_PLACE_ASKS, &args)
    }

    fn read(&mut self) -> RoutedAsks {
        self.read_of(Some(self.lab.room.id))
    }

    fn open(&mut self) -> Vec<Id> {
        self.read().items.iter().map(|item| item.id).collect()
    }

    fn decisions(&mut self) -> BTreeMap<Id, (Option<Id>, Decision)> {
        let decisions = self.read().decisions.into_iter();
        decisions
            .map(|d| (d.id, (d.revision, d.decision)))
            .collect()
    }

    fn to(&self, handler: Handler) -> Decision {
        Decision::Route {
            room: self.lab.room.id,
            lead: self.lead.person.0,
            handler,
        }
    }
}

#[test]
fn place_asks_projects_open_items_once_oldest_first() {
    for indexed in [true, false] {
        pack_talk::writes_room_index(indexed);
        let mut o = office();
        let mut wanted = Vec::new();
        for (at, kind) in [
            (30_000, "ask"),
            (30_000, "job"),
            (30_000, "job"),
            (30_000, "fetch"),
            (20_000, "fetch"),
            (40_000, "picture"),
        ] {
            o.lab.vault.machine.at(at);
            let id = match kind {
                "ask" => o.ask("May we?").turn,
                kind => o.request(o.lead, kind),
            };
            wanted.push((Moment(at + 10), id, kind.to_string()));
        }
        wanted.sort();
        o.lab.vault.machine.at(50_000);
        let read = o.read();
        let told = read
            .items
            .iter()
            .map(|item| (item.at, item.id, item.kind.clone()));
        assert_eq!(told.collect::<Vec<_>>(), wanted);
        let items = read.items.clone();
        assert_eq!(raw(&read), raw(&PlaceAsks { items }));
        o.carry(o.handlers());
        for n in 0..3 {
            o.lab.say(None, &format!("chatter {n}"));
        }
        let routed = o.read();
        assert_eq!(routed.items, read.items);
        let of: Vec<_> = routed.decisions.iter().map(|d| d.id).collect();
        assert_eq!(of, wanted.iter().map(|(_, id, _)| *id).collect::<Vec<_>>());
        pack_talk::writes_room_index(true);
    }
}

#[test]
fn place_asks_omits_closed_foreign_and_writer_only_items() {
    for indexed in [true, false] {
        pack_talk::writes_room_index(indexed);
        let mut o = office();
        let (peer, to) = (o.lab.person("peer"), [o.lead.person.0]);
        o.carry(o.handlers());
        let elsewhere = o.lab.make_room(world("elsewhere"));
        let home = o.lab.enter(elsewhere);
        o.lab.note(
            None,
            "request fetch: x",
            &["request", "request-fetch"],
            "of another place",
        );
        o.lab.enter(home);

        let [open, direct, carried] = ["open", "direct", "carried"].map(|text| o.ask(text));
        let [job, ended, fetch, fetched] =
            ["job", "job", "fetch", "fetch"].map(|kind| o.request(o.lead, kind));
        let room = o.lab.room.id;
        o.lab.post(None, o.lab.answering(&direct, &to), "yes");
        let carry = carry_args(room, carried.turn, "yes");
        let by = Some(o.carrier.key);
        let answered: Posted = o.lab.done(by, verbs::TURN_CARRY_ANSWER, &carry);
        assert!(answered.head_moved);
        o.lab
            .job_end(by, &format!("job end {}: done", ended.to_hex()));
        o.answer(o.fetcher, &to, fetched, "fetch", End::Complete);

        // No answer: by another, of another kind, not whole, to more than the lead, or in words alone.
        o.lab
            .post(Some(peer.key), o.lab.answering(&open, &to), "by another");
        for (who, to, request, kind, end) in [
            (peer, &to[..], fetch, "fetch", End::Complete),
            (o.fetcher, &to, fetch, "job", End::Complete),
            (o.fetcher, &to, fetch, "picture", End::Complete),
            (o.fetcher, &to, fetch, "fetch, carried", End::Complete),
            (o.fetcher, &to, id("wrong request"), "fetch", End::Complete),
            (o.fetcher, &to, fetch, "fetch", End::Incomplete),
            (
                o.fetcher,
                &[to[0], o.lab.owner],
                fetch,
                "fetch",
                End::Complete,
            ),
            (o.fetcher, &to, job, "job", End::Complete),
        ] {
            o.answer(who, to, request, kind, end);
        }
        let blank = format!("answer to request {} (fetch):   ", fetch.to_hex());
        o.lab.post(Some(o.fetcher.key), o.lab.to(&to), &blank);
        let token = job.to_hex();
        for extra in [format!("{token}a"), format!("a{token}")] {
            o.lab.job_end(by, &format!("job end {extra}: done"));
        }
        let part = half(
            placing(room, None),
            &format!("job end {}: running", job.to_hex()),
        );
        o.lab.post_with(by, verbs::TURN_JOB_END, &part);
        assert_eq!(o.open(), [open.turn, job, fetch], "indexed {indexed}");
        pack_talk::writes_room_index(true);
    }
}

#[test]
fn place_asks_shows_only_matched_route_and_revision() {
    let mut o = office();
    let items = [
        o.ask("May we?").turn,
        o.request(o.lead, "job"),
        o.request(o.lead, "fetch"),
    ];
    let mut valid = o.handlers();
    valid["fetch"]["accepts"] = json!(["fetch", "picture"]);
    let (key, entry) = o.entry(valid);
    let other = json!({"room": id("other room"), "lead": id("other lead"), "handlers": {}});
    let both = json!({(key): entry, (place_key(&world("other"))): other});
    o.lab.set(keys::CARRY, both.clone());
    let read = o.read();
    let handlers = [
        Handler::Relay,
        Handler::Ticket,
        Handler::Person(o.fetcher.person.0),
    ];
    assert_eq!(read.decisions.len(), items.len());
    for ((item, handler), told) in items.iter().zip(handlers).zip(&read.decisions) {
        assert_eq!((told.id, &told.decision), (*item, &o.to(handler)));
        assert!(told.revision.is_some());
    }
    let told = json!(read).to_string();
    assert!(!told.contains(&id("other lead").to_hex()) && !told.contains("accepts"));

    let delegate = o.lab.vault.let_in("delegate", None);
    let setter = o.lab.vault.let_in("setter", None);
    let power = setting_key_power(&keys::CARRY).unwrap();
    for (who, powers) in [(delegate, vec![SET, power]), (setter, vec![SET])] {
        o.lab.grant(who, &powers, Reach::Vault);
    }
    let set = |o: &mut Office, who: LetIn| {
        o.lab
            .vault
            .set_signed(Some(who.key), keys::CARRY, setting(&both))
    };
    let asked = set(&mut o, setter);
    assert!(
        matches!(asked, core_gate::CallAnswer::Held { .. }),
        "the Owner is asked: {asked:?}"
    );
    done(set(&mut o, delegate), &SET);
    let wait = (None, Decision::Wait(WaitReason::InvalidRule));
    let decisions = o.decisions();
    assert_eq!(decisions.len(), items.len());
    for item in &items {
        assert_eq!(decisions.get(item), Some(&wait));
    }
}

#[test]
fn place_asks_unrouted_item_stays_with_reason() {
    let mut o = office();
    let (owner, lead, fetcher) = (o.lab.owner, Some(o.lead.key), o.fetcher);
    let outside = o
        .lab
        .vault
        .let_in("outside the room", Some(o.lab.room.place));
    let silent = o.lab.agent("may not post", &[powers::READ]);
    let good = o.ask("May we?").turn;
    let many = o
        .lab
        .post(lead, o.lab.to(&[owner, fetcher.person.0]), "to two")
        .turn;
    let peer = o
        .lab
        .post(lead, o.lab.to(&[fetcher.person.0]), "to a peer")
        .turn;
    let other = o
        .lab
        .post(Some(fetcher.key), o.lab.to(&[owner]), "not the lead's")
        .turn;
    let theirs = o.request(fetcher, "fetch");
    let tags = ["request", "request-fetch", "request-picture"];
    let two_kinds = o
        .lab
        .note(lead, "request fetch: x", &tags, "a request of two kinds");
    let [picture, fetch, publish] =
        ["picture", "fetch", "publish"].map(|kind| o.request(o.lead, kind));
    let rev = o.carry(json!({
        "ask": {"via": "relay", "accepts": ["ask"]},
        "fetch": person("fetch", outside),
        "publish": person("publish", silent),
    }));
    let told = o.decisions();
    assert_eq!(told[&good], (Some(rev), o.to(Handler::Relay)));
    use WaitReason::*;
    for (item, reason) in [
        (many, NotEligible),
        (peer, NotEligible),
        (other, NotEligible),
        (theirs, NotEligible),
        (two_kinds, NotEligible),
        (picture, NoHandler),
        (fetch, NotPermitted),
        (publish, NotPermitted),
    ] {
        assert_eq!(told[&item], (Some(rev), Decision::Wait(reason)));
    }
    let unnamed = o.read_of(None);
    let wrong = Decision::Wait(WrongRoom);
    assert!(!unnamed.items.is_empty() && unnamed.decisions.iter().all(|d| d.decision == wrong));
    let to = o.fetcher.person.0;
    for (key, via, accepts, receiver) in [
        ("ask", "ticket", json!(["ask"]), None),
        ("ask", "relay", json!("ask"), None),
        ("ask", "relay", json!(["ask"]), Some(to)),
        ("ask", "relay", json!(["ask", "job"]), None),
        ("job", "relay", json!(["job"]), None),
        ("job", "ticket", json!(["job"]), Some(to)),
        ("fetch", "person", json!(["fetch"]), None),
        ("fetch", "person", json!(["fetch", "ask"]), Some(to)),
        ("fetch", "person", json!(["fetch", "job"]), Some(to)),
        ("fetch", "person", json!(["picture"]), Some(to)),
        ("fetch", "person", json!(["fetch", "fetch"]), Some(to)),
        ("unknown", "person", json!(["fetch"]), Some(to)),
        ("fetch", "shell", json!(["fetch"]), None),
    ] {
        let mut handler = json!({"via":via,"accepts":accepts});
        if let Some(id) = receiver {
            handler["to"] = json!(id);
        }
        let revision = o.carry(json!({(key):handler}));
        let decisions = o.decisions();
        assert_eq!(decisions.len(), told.len());
        let wait = (Some(revision), Decision::Wait(InvalidRule));
        assert!(decisions.values().all(|d| *d == wait), "{key}/{via}");
    }
    let (place, mut entry) = o.entry(o.handlers());
    entry["url"] = json!("https://example.invalid");
    o.lab.set(keys::CARRY, json!({(place):entry}));
    assert_eq!(o.decisions()[&good].1, Decision::Wait(InvalidRule));
}

#[test]
fn place_asks_reroute_applies_without_restart() {
    let mut o = office();
    let second = o.lab.person("second fetcher");
    let to = [o.lead.person.0];
    let request = o.request(o.lead, "fetch");
    let first = o.carry(json!({"fetch": person("fetch", o.fetcher)}));
    let rev = o.carry(json!({"fetch": person("fetch", second)}));
    assert_ne!(first, rev);
    let route = o.to(Handler::Person(second.person.0));
    assert_eq!(o.decisions()[&request], (Some(rev), route));
    o.answer(o.fetcher, &to, request, "fetch", End::Complete);
    assert_eq!(o.open(), [request]);
    o.answer(second, &to, request, "fetch", End::Complete);
    assert!(o.open().is_empty());

    let old = o.request(o.lead, "fetch");
    o.lab.leave(o.lead);
    assert_eq!(
        o.decisions()[&old].1,
        Decision::Wait(WaitReason::InvalidRule)
    );
    o.lead = o.lab.lead("next lead");
    let new = o.request(o.lead, "fetch");
    o.carry(json!({"fetch": person("fetch", second)}));
    o.lab.vault.reopen();
    let told = o.decisions();
    assert_eq!(told[&old].1, Decision::Wait(WaitReason::NotEligible));
    assert_eq!(told[&new].1, o.to(Handler::Person(second.person.0)));
    o.lab.set(
        keys::CARRY,
        json!({(place_key(&world("other"))): {"room": id("r"), "lead": id("l"), "handlers": {}}}),
    );
    assert_eq!(
        o.decisions()[&new],
        (None, Decision::Wait(WaitReason::NoRule))
    );
    o.lab.set(keys::CARRY, json!({}));
    assert!(o.read().decisions.is_empty());
}

struct LegacyMessages<'a> {
    view: &'a dyn View,
    turn: RowKey,
    seen: std::cell::Cell<usize>,
    turns: std::cell::Cell<usize>,
}

impl View for LegacyMessages<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        if key.table == kinds::TURN {
            self.turns.set(self.turns.get() + 1);
        }
        self.view.get(key)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let mut rows = self.view.scan(table, prefix);
        if *table == kinds::MESSAGE {
            for (key, row) in &mut rows {
                if key.starts_with(&self.turn.key) {
                    row.body.clear();
                    self.seen.set(self.seen.get() + 1);
                }
            }
        }
        rows
    }
    fn kept(&self, what: &[u8]) -> Option<Vec<u8>> {
        self.view.kept(what)
    }
    fn keep(&self, what: &[u8], sum: &[u8]) {
        self.view.keep(what, sum);
    }
    fn seq(&self) -> u64 {
        self.view.seq()
    }
}

#[test]
fn asks_by_index_deletes_answered_ask_and_decodes_only_open_asks() {
    let mut o = office();
    let room = o.lab.room.id;
    let prefix = under(kinds::ROOM_INDEX, room, "/index/k/").key;
    let candidates = |o: &mut Office| {
        o.lab
            .rows(&kinds::ROOM_INDEX)
            .into_iter()
            .filter(|(key, _)| key.key.starts_with(&prefix))
            .collect::<Vec<_>>()
    };
    let to = [o.lead.person.0];
    let parts = multipart(o.lab.to(&[o.lab.owner]), &["First part. ", "Second part?"]);
    let first = o.lab.post_with(Some(o.lead.key), verbs::TURN_POST, &parts);
    let (key, row) = candidates(&mut o).pop().unwrap();
    let legacy = Draft::new(key, kinds::ROOM_INDEX, row.place, row.body);
    o.lab.post(None, o.lab.answering(&first, &to), "yes");
    for n in 1..50 {
        let ask = o.ask(&format!("old {n}?"));
        o.lab.post(None, o.lab.answering(&ask, &to), "yes");
    }
    assert!(candidates(&mut o).is_empty());

    let mut expected = Vec::new();
    for (at, text) in [(90_000, "late"), (80_000, "one"), (80_000, "two")] {
        o.lab.vault.machine.at(at);
        let open = o.ask(text);
        expected.push(PlaceAsk {
            id: open.turn,
            kind: "ask".into(),
            at: Moment(at + 10),
            asker: o.lead.person.0,
            text: text.into(),
            messages: open.messages,
        });
    }
    expected.sort_by_key(|a| (a.at, a.id));
    o.lab.vault.machine.at(100_000);
    assert_eq!(candidates(&mut o).len(), 3);
    assert_eq!(o.read().items, expected);

    o.lab.plant(vec![legacy]);
    assert_eq!(o.read().items, expected);
    o.lab.steps.next(verbs::READ_PLACE_ASKS, move |call| {
        let view = LegacyMessages {
            view: call.view,
            turn: turn_row_key(room, first.turn),
            seen: std::cell::Cell::new(0),
            turns: std::cell::Cell::new(0),
        };
        let answer = call.answer_over(&view)?;
        assert_eq!(view.seen.get(), 2);
        // A repeat poll needs just the three open turns, the legacy one and its answer.
        assert!(view.turns.get() <= 5, "walked the answered history");
        Ok(answer)
    });
    assert_eq!(raw(&o.read()), raw(&PlaceAsks { items: expected }));
}

#[test]
fn erasing_the_last_shown_answer_reopens_an_indexed_ask() {
    let mut o = office();
    let ask = o.ask("Again?");
    let to = [o.lead.person.0];
    let answer = o.lab.post(None, o.lab.answering(&ask, &to), "yes");
    let other = o.lab.post(None, o.lab.answering(&ask, &to), "also yes");
    assert!(o.open().is_empty());
    o.lab.erase_turn(answer.turn);
    assert!(o.open().is_empty());
    o.lab.erase_turn(other.turn);
    assert_eq!(o.open(), [ask.turn]);
}

#[test]
fn place_asks_upgrades_legacy_asks_marker_and_serves_flat_indexed_job_ends() {
    let mut o = office();
    o.carry(o.handlers());
    let by = Some(o.carrier.key);
    let [ended, open] = ["job", "job"].map(|kind| o.request(o.lead, kind));
    o.lab
        .job_end(by, &format!("job end {}: done", ended.to_hex()));
    for n in 0..8 {
        o.lab.say(None, &format!("chatter {n}"));
    }
    let marker = under(kinds::ROOM_INDEX, o.lab.room.id, "/index/asks");
    let ends = under(kinds::ROOM_INDEX, o.lab.room.id, "/index/j/").key;
    let (key, prefix, place) = (marker.clone(), ends.clone(), o.lab.room.place);
    o.lab.steps.next(verbs::TURN_POST, move |call| {
        let was = |row: &Row| Expected::Version(row.version());
        let old = Draft::new(
            key.clone(),
            kinds::ROOM_INDEX,
            place,
            b"indexed by ask".to_vec(),
        );
        let mut batch = Batch::new()
            .expect(key.clone(), was(&call.view.get(&key).unwrap()))
            .put(old);
        for (key, row) in call.view.scan(&kinds::ROOM_INDEX, &prefix) {
            let key = RowKey::new(kinds::ROOM_INDEX, key);
            batch = batch.expect(key.clone(), was(&row)).delete(key);
        }
        Ok(core_pack_api::Answer {
            batch,
            ..Default::default()
        })
    });
    let args = turn(placing(o.lab.room.id, None), "");
    done(o.lab.call(None, verbs::TURN_POST, &args), &verbs::TURN_POST);

    let scanned = |o: &mut Office| {
        let args = PlaceAsksArgs {
            room: Some(o.lab.room.id),
        };
        let key = Some(o.carrier.key);
        let (page, looks) = watched(&mut o.lab, verbs::READ_PLACE_ASKS, vec![], |lab| {
            lab.done::<RoutedAsks>(key, verbs::READ_PLACE_ASKS, &args)
        });
        assert_eq!(
            page.items.iter().map(|item| item.id).collect::<Vec<_>>(),
            [open]
        );
        looks
            .into_iter()
            .filter(|l| l.table == kinds::TURN)
            .map(|l| match l.access {
                Access::Scan(n) => n,
                Access::Range => panic!("unexpected range scan of every turn"),
                _ => 0,
            })
            .sum::<usize>()
    };
    assert!(scanned(&mut o) > 8);
    o.lab.say(None, "completes the index");
    let rows = o.lab.rows(&kinds::ROOM_INDEX);
    assert_eq!(
        rows.keys().filter(|key| key.key.starts_with(&ends)).count(),
        1
    );
    assert_eq!(rows[&marker].body, b"indexed by ask and job end");
    assert_eq!(scanned(&mut o), 0);
}

#[test]
fn place_asks_closes_non_return_room_ask_by_direct_answer_only() {
    let mut o = office();
    let ask = o.ask("May we?");
    let request = o.request(o.lead, "fetch");
    let (room, by) = (o.lab.room.id, Some(o.carrier.key));
    let carry = |ask| carry_args(room, ask, "yes");
    let missing = carry(id("no ask"));
    o.lab
        .assert_refused(by, verbs::TURN_CARRY_ANSWER, &missing, words::NOT_AN_ASK);
    let elsewhere = o.lab.make_room(world("elsewhere"));
    let home = o.lab.enter(elsewhere);
    o.lab.join(o.lead);
    let across = turn(o.lab.answering(&ask, &[o.lead.person.0]), "yes");
    o.lab
        .assert_refused(None, verbs::TURN_POST, &across, words::LINK_REFUSED);
    o.lab.enter(home);
    let _: Posted = o.lab.done(by, verbs::TURN_CARRY_ANSWER, &carry(request));
    assert_eq!(o.open(), [ask.turn]);
}

#[test]
fn a_turn_of_notes_alone_is_no_ask_that_a_carrier_brings_or_answers() {
    for indexed in [true, false] {
        pack_talk::writes_room_index(indexed);
        let mut o = office();
        o.carry(o.handlers());
        let note = o.lab.note(None, "Winter plan", &[], "its words");
        let mut post_of = |parts: Value| {
            let placing = o.lab.to(&[o.lab.owner]);
            let input: pack_talk::turn_files::PostInput =
                of_json(json!({"placing": placing, "parts": parts, "end": "Complete"}));
            o.lab.post_with(Some(o.lead.key), verbs::TURN_POST, &input)
        };
        let alone = post_of(json!([{"note": {"note": note}}]));
        let worded = post_of(json!([{"note": {"note": note}}, {"text": "May we?"}]));
        assert_eq!(o.open(), [worded.turn]);
        let to = o.to(Handler::Relay);
        let routed: Vec<_> = o
            .decisions()
            .into_iter()
            .map(|(id, (_, to))| (id, to))
            .collect();
        assert_eq!(routed, [(worded.turn, to)]);
        let room = o.lab.room.id;
        let carry = |ask: &Posted| carry_args(room, ask.turn, "yes");
        let by = Some(o.carrier.key);
        o.lab.assert_refused(
            by,
            verbs::TURN_CARRY_ANSWER,
            &carry(&alone),
            words::NOT_AN_ASK,
        );
        let _: Posted = o.lab.done(by, verbs::TURN_CARRY_ANSWER, &carry(&worded));
        assert!(o.open().is_empty());
        pack_talk::writes_room_index(true);
    }
}
