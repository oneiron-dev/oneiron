use core_pack_api::base::hex;
use pack_talk::forms::{
    RelayTurnRead, RoomPage, RoomPageWithFiles, RoomPageWithSources, WordSource,
};
use proofs_host::program::{Home, Seat, now_ms, with};
use serde_json::{Value, json};
use std::{thread::sleep, time::Duration};

const POST: &str = "talk.turn.post";
const SAY: &str = "talk.relay.say";
const PRESS: &str = "talk.relay.press";
const STOP: &str = "notes.relay_stop";
const BYLINE: &str = "Words carried from the Owner (not signed by the Owner):\n";

struct Room {
    home: Home,
    id: Value,
}

impl Room {
    fn call(&self, who: Option<&Seat>, verb: &str, args: Value) -> Value {
        let cmd = [
            "call",
            verb,
            "--place",
            &self.home.place.to_string(),
            &args.to_string(),
        ];
        let out = match who {
            Some(seat) => self.home.run_as(seat, cmd),
            None => self.home.run(cmd),
        };
        serde_json::from_slice(&out.stdout)
            .unwrap_or_else(|_| panic!("{verb}: {}", String::from_utf8_lossy(&out.stderr)))
    }

    fn done(&self, who: Option<&Seat>, verb: &str, args: Value) -> Value {
        let mut reply = self.call(who, verb, args);
        assert_eq!(reply["answer"], "done", "{verb}: {reply}");
        reply["output"].take()
    }

    fn post(&self, who: Option<&Seat>, text: &str, to: &[&Value]) -> Value {
        let to = to.iter().map(|person| json!({"Person":person})).collect();
        let args = self.home.post(&self.id, text, to);
        let owner = self.page(None, json!({"rows":1, "limit":0}));
        assert_eq!(json!(owner.page.head), args["placing"]["head"]);
        self.done(who, POST, args)["turn"].take()
    }

    fn page(&self, who: Option<&Seat>, ask: Value) -> RoomPageWithSources {
        let args = with(&json!({"room":self.id}), ask);
        let reply = self.call(who, "talk.read.room", args);
        assert_eq!(reply["answer"], "done", "{reply}");
        let raw = hex::decode_vec_any_case(reply["output_raw"].as_str().unwrap()).unwrap();
        let (old, tail) = postcard::take_from_bytes::<RoomPage>(&raw).unwrap();
        let page: RoomPageWithSources = postcard::from_bytes(&raw).expect("a page the form reads");
        assert_eq!(page.page, old);
        let text = serde_json::from_value::<RoomPageWithSources>(reply["output"].clone());
        assert_eq!(text.unwrap(), page);

        let full: RoomPageWithFiles =
            postcard::from_bytes(&raw).expect("a full page the form reads");
        assert_eq!(full.page, page);
        let (sources, rest) =
            postcard::take_from_bytes::<Vec<WordSource>>(tail).expect("word_sources tail");
        assert_eq!(sources, page.word_sources);
        if page.exchanges.is_empty() && full.turn_files.is_empty() {
            assert!(rest.is_empty());
        }
        assert_eq!(postcard::to_allocvec(&full).unwrap(), raw);
        assert_eq!(json!(full), reply["output"]);
        page
    }

    /// `who` is told of exactly these words, whole pages and headers alike, from either end.
    fn shows(&self, who: &Seat, words: &[(Value, bool)]) {
        let mut words: Vec<Value> = words
            .iter()
            .map(|(turn, relayed)| json!({"turn":turn, "relayed":relayed}))
            .collect();
        for order in ["OldestFirst", "NewestFirst"] {
            let whole = self.page(Some(who), json!({"order":order}));
            assert_eq!(json!(whole.word_sources), json!(words), "{order}");
            // Cut before, inside, right at and past the byline.
            for limit in [0, 1, 30, 54, 55, 56, 4096] {
                let cut = self.page(Some(who), json!({"order":order, "limit":limit}));
                assert!(cut.page.turns.is_empty());
                assert_eq!(
                    cut.word_sources, whole.word_sources,
                    "{order} limit {limit}"
                );
                let signed = cut.page.turn_headers.iter().map(|h| (h.turn, h.seat));
                let author = whole.page.turns.iter().map(|t| (t.turn, t.row.author));
                assert!(signed.eq(author));
            }
            words.reverse();
        }
    }
}

struct Phone<'a> {
    route: &'a str,
    grant: String,
    binding: Value,
    relay: &'a Seat,
    lead: &'a Seat,
}

impl<'a> Phone<'a> {
    fn bind(
        v: &Room,
        route: &'a str,
        relay: &'a Seat,
        lead: &'a Seat,
        powers: &[&str],
        ends: u64,
        ceiling: Option<u8>,
    ) -> Self {
        let kind = json!({"Delegate":{"ends":ends}});
        let grant = v.home.give_at(&v.home.place, relay.holder(), powers, kind);
        let mut bind = json!({"grant":grant, "room":v.id, "lead":lead.id, "route":route});
        if let Some(band) = ceiling {
            bind["ceiling"] = json!(band);
        }
        let binding = v.done(None, "talk.relay.bind", bind)["binding"].take();
        Self {
            route,
            grant,
            binding,
            relay,
            lead,
        }
    }

    fn event(&self, v: &Room, id: &str, at: u64, more: Value) -> Value {
        let args = json!({"binding":self.binding, "room":v.id,
            "source":{"route":self.route, "id":id, "at":at}});
        with(&args, more)
    }

    fn say(&self, v: &Room, id: &str, at: u64, text: &str) -> Value {
        let said = v.done(
            Some(self.relay),
            SAY,
            self.event(v, id, at, json!({"text":text})),
        );
        said["turn"].clone()
    }

    fn silent(&self, v: &Room) {
        let args = self.event(v, "late", 1, json!({"text":"too late"}));
        let reply = v.call(Some(self.relay), SAY, args);
        assert!(reply["data"]["word"].is_string(), "{}: {reply}", self.route);
    }

    /// Read alone the turn is the relay's, with whose words they are and where they came from.
    fn carried(&self, v: &Room, turn: &Value, id: &str, at: u64, text: &str) {
        let read = v.done(
            Some(self.lead),
            "talk.read.turn",
            json!({"room":v.id, "turn":turn}),
        );
        let seen = &read["turn"];
        assert_eq!(seen["row"]["author"], self.relay.id);
        assert_eq!(seen["messages"][0]["text"], format!("{BYLINE}{text}"));
        let proof = json!({"kind":"Words", "actor":self.relay.id, "owner":v.home.first_person(),
            "binding":self.binding, "grant":self.grant, "call":seen["relay"]["call"],
            "source":{"route":self.route, "id":id, "at":at}});
        assert_eq!(seen["relay"], proof);
        let typed: RelayTurnRead = serde_json::from_value(read).unwrap();
        assert!(typed.relay.is_some());
    }
}

#[test]
fn relayed_word_sources() {
    let home = Home::of_its_own(&["notes", "talk"]);
    home.set("talk.wake.debounce_ms", json!({"Int":0}));
    let owner = home.first_person().clone();
    let [lead, peer, relay, carrier] = ["lead", "peer", "relay", "carrier"].map(|key| {
        let seat = home.seat(key);
        let mode = json!({"Put":{"id":seat.id, "about":{"Class":"checkin.class.reversible_work"},
            "at":"Vault", "whom":{"Person":seat.id}, "mode":"NeverAsk",
            "author":{"PolicyHolder":owner}}});
        home.owner("checkin.write_mode_row", mode);
        seat
    });
    let id = home.room(&[&lead, &peer, &relay, &carrier]);
    home.member(&lead);
    home.member(&peer);
    home.give(
        carrier.holder(),
        &["talk.wake.read", "talk.turn.carry_answer"],
    );
    let mut v = Room { home, id };
    let hour = now_ms() + 3_600_000;
    let phone = Phone::bind(&v, "phone", &relay, &lead, &[SAY, PRESS, STOP], hour, None);

    // A forged byline alone must never trigger an Owner wake.
    let copy = format!("{BYLINE}/stop");
    let wake = json!({"room":v.id, "lead":lead.id});
    let due = |v: &Room| v.done(Some(&carrier), "talk.wake.read", wake.clone())["line"].clone();
    v.post(Some(&peer), &copy, &[]);
    assert_eq!(due(&v), "due now: an answer in the room");
    // Room order must survive duplicate delivery and reversed phone clocks.
    let first = phone.say(&v, "one", 4_000_000_000_000, "/stop");
    assert_eq!(due(&v), "due now: the Owner's words in the room");
    let signed = v.post(None, "This one I signed.", &[]);
    let second = phone.say(&v, "two", 0, "Leave the margin intact.\n\nAll of it.");
    assert_eq!(phone.say(&v, "one", 4_000_000_000_000, "/stop"), first);
    let mut words = vec![
        (first.clone(), true),
        (signed, false),
        (second.clone(), true),
    ];
    v.shows(&lead, &words);
    v.shows(&peer, &words);

    // The same text from the relay itself under its standing binding, and from the lead.
    v.home.member(&relay);
    for who in [&relay, &lead] {
        v.post(Some(who), &copy, &[]);
    }
    // Decisions, blanks and words for another seat must stay off the lead’s page.
    let options = json!([{"id":"blue", "then":"Hold it"}, {"id":"red", "then":"Ship it"}]);
    let card = json!({"room":v.id, "owner":owner, "what":"Which?", "options":options});
    let card = v.done(Some(&lead), "talk.turn.choice", card)["turn"].clone();
    let press = json!({"ask":card, "option":"red"});
    v.done(Some(&relay), PRESS, phone.event(&v, "press", 1, press));
    let ask = v.post(Some(&lead), "And the border?", &[&owner]);
    let answer = json!({"room":v.id, "ask":ask, "text":copy});
    v.done(Some(&carrier), "talk.turn.carry_answer", answer);
    v.post(None, "For the peer alone.", &[&peer.id]);
    phone.say(&v, "blank", 1, " \n\t");
    v.shows(&lead, &words);
    // What he signs is his own, whatever it is spelled like.
    words.push((v.post(None, &copy, &[]), false));

    // A ceiling of zero limits what leaves the room, never what the phone carries in.
    let ends = now_ms() + 20_000;
    let brief = Phone::bind(&v, "brief", &relay, &lead, &[SAY], ends, Some(0));
    let last = brief.say(&v, "one", 1, "Before it closed.");
    words.push((last.clone(), true));
    v.shows(&lead, &words);

    // The stop pauses the lead and is no word of the room. A delivery again finds its first turn.
    let page = v.page(Some(&lead), json!({}));
    v.done(Some(&relay), STOP, phone.event(&v, "halt", 1, json!({})));
    v.home.restart();
    assert_eq!(due(&v), "paused");
    assert_eq!(phone.say(&v, "one", 4_000_000_000_000, "/stop"), first);
    assert_eq!(v.page(Some(&lead), json!({})), page);

    // Revocation and expiry must leave the attribution of past turns intact.
    v.home.take_back(&phone.grant);
    sleep(Duration::from_millis(ends.saturating_sub(now_ms()) + 100));
    phone.silent(&v);
    brief.silent(&v);
    let gone = json!({"room":v.id, "who":relay.id});
    v.done(None, "scope.remove_from_room", gone);
    for restarted in [false, true] {
        if restarted {
            v.home.restart();
        }
        assert_eq!(v.page(Some(&lead), json!({})), page);
        v.shows(&lead, &words);
        phone.carried(&v, &first, "one", 4_000_000_000_000, "/stop");
        let margin = "Leave the margin intact.\n\nAll of it.";
        phone.carried(&v, &second, "two", 0, margin);
        brief.carried(&v, &last, "one", 1, "Before it closed.");
        assert_eq!(due(&v), "paused");
    }

    // One turn a page, headers alone: each word is told on the page its turn is on, and only there.
    let mut told = Vec::new();
    let mut after = Value::Null;
    loop {
        let one = v.page(Some(&lead), json!({"rows":1, "limit":0, "after":after}));
        told.extend(one.word_sources.iter().map(|s| (json!(s.turn), s.relayed)));
        let Some(next) = one.page.next_after else {
            break;
        };
        after = json!(next);
    }
    assert_eq!(told, words);
}
