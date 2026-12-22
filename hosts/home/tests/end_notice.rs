//! `hook end` keeps a reply once and tells the truth of it: continued into its opening, or a turn of its own when
//! that opening was completed meanwhile; a refused reply leaves the ONE fixed line in the opening, which the next
//! start names, and no word of what was refused; an answer that is lost is never told again.
use host_node::hook;
use proofs_host::program::{Home, Seat, fed, text, world};
use proofs_host::seats::at_a_door;
use proofs_host::shows;
use serde_json::{Value, json};

const LOSS: &str = "its end is not kept";
const SAID: &str = r#"{"asked":"plant beans","said":"beans planted"}"#;

/// What stands between the hook and the door on one end.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Clear,
    /// The same session's other end completes the opening just before the post.
    Raced,
    /// The door keeps the post and its answer is lost.
    Lost,
    /// The same, and the answer is another word.
    Garbled,
    /// The post is refused with this word and never reaches the door.
    Refused(&'static str),
}

/// One `hook end` with this on its input and this model on the seat's stamp: what it says, and each post's word.
fn end(home: &Home, to: (&Seat, &Value), input: &str, model: &str, way: Way) -> [String; 3] {
    let mut posts = Vec::new();
    let run = |door: Option<&std::path::Path>, input: &str| {
        let mut command = home.hook(to.0, to.1, &["end", "--session", "garden"]);
        command.env("ONEIRON_MODEL", model);
        door.map(|door| command.env("ONEIRON_DOOR", door));
        fed(&mut command, input.as_bytes())
    };
    let answer = |request: &Value| {
        if request["params"]["verb"] != "talk.turn.post" {
            return Some(home.passes_on(request));
        }
        let first = posts.is_empty();
        if first && way == Way::Raced {
            run(None, "the other end");
        }
        let mut reply = json!({"error": {"code": 1, "message": "refused", "data": {"word": "a.word", "why": "secret-marker"}}});
        match way {
            Way::Refused(word) if first => reply["error"]["data"]["word"] = json!(word),
            _ => reply = home.passes_on(request),
        }
        let word = reply["error"]["data"]["word"].as_str();
        posts.push(word.unwrap_or("kept").to_owned());
        match way {
            Way::Lost => None,
            Way::Garbled => Some(json!({"error": {"code": 1, "message": "refused (gate.stale)"}})),
            _ => Some(reply),
        }
    };
    let out = at_a_door(home.machine.folder(), answer, |door| run(Some(door), input));
    // An end never blocks its harness.
    assert!(out.status.success(), "{out:?}");
    let [said, why] = [out.stdout, out.stderr].map(|bytes| String::from_utf8(bytes).unwrap());
    [said, why, posts.join(" ")]
}

#[test]
fn end_notice() {
    let mut home = Home::with(&["notes", "talk"]);
    home.never_ask();
    let seat = home.seat("gardener");
    // A value the door's secret scan refuses wherever it stands: it comes in with the seat's own stamp.
    let secret = format!("sk-{}", "Ab37".repeat(12));
    // The posts of one end, each kept or refused with a word, and how many turns stand after it.
    let twice = "secret.content_holds_a_secret kept";
    let raced = format!("gate.stale {twice}");
    for (way, input, model, posts, turns) in [
        (Way::Clear, SAID, "", "kept", 1),
        (Way::Raced, SAID, "", "talk.link_refused kept", 2),
        (Way::Lost, SAID, "", "kept", 1),
        (Way::Garbled, SAID, "", "kept", 1),
        (Way::Clear, SAID, &*secret, twice, 1),
        (Way::Refused("gate.stale"), SAID, &secret, &raced, 1),
        (Way::Refused("a.word"), SAID, "", "a.word kept", 1),
        (Way::Clear, &secret, "", "kept", 1),
        (Way::Clear, "{}", "", "", 1),
    ] {
        home.place = world();
        home.member(&seat);
        let room = home.room(&[&seat]);
        home.briefing(&seat, &room, "garden", "plant beans");
        let opening = home.turns(&room, 8)["turns"][0].take();
        let [said, why, words] = end(&home, (&seat, &room), input, model, way);
        let case = format!("{posts:?}: {words:?} {said} {why}");
        assert_eq!(words, posts, "{case}");
        assert!(
            !why.contains("secret-marker") && !why.contains(&secret),
            "{case}"
        );
        let now = home.turns(&room, 8)["turns"].take();
        assert_eq!(now.as_array().unwrap().len(), turns, "{case}");
        let next = home.briefing(&seat, &room, "garden", "plant beans");
        let newest = &now[turns - 1];
        let messages = newest["messages"].to_string();
        if posts.is_empty() {
            assert!(why.contains("the turn is empty"), "{case}");
            assert_eq!((said.as_str(), newest), ("", &opening));
        } else if said.starts_with(hook::NOT_KEPT_WHOLE) {
            shows!(newest, {"turn": opening["turn"], "end": "Incomplete"});
            let line = format!("{}{}", hook::UNREAD, hook::NOT_KEPT_WHOLE);
            assert!(messages.contains(&line), "{messages}");
            assert_eq!(next.matches(LOSS).count(), 1, "{next}");
        } else {
            let lost = matches!(way, Way::Lost | Way::Garbled);
            let unsure = said.is_empty() && why.contains("not confirmed");
            assert_eq!(unsure, lost, "{case}");
            assert!(lost || said.contains(text(&newest["turn"])), "{case}");
            assert!(messages.contains("beans planted"), "{messages}");
            assert!(
                newest["end"] == "Complete" && !next.contains(LOSS),
                "{case}"
            );
        }
    }
}
