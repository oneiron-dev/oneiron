use core_gate::core_body::part_a::setting::SET;
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, HolderKind, Reach};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey};
use pack_talk::forms::{AskAgain, AskAgainArgs, AskHow, StreamAppendArgs, StreamBeginArgs, StreamEndArgs, StreamSeen, TurnPlacing};
use core_pack_api::decls::setting::{SettingPlace, Value};
use pack_talk::stream_text::stream_key;
use pack_talk::{body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, Vault, decode, done, holds, refused};
use serde::Serialize;

const TEST: Purpose = Purpose::new("talk.real_vault_test");
const IDLE_MS: u64 = 30_000;
const PARTS: [&str; 3] = ["The first part of a slow answer, ", "then the middle of it, ", "and its last words so far"];

/// A world of the vault where the room sits, and a second world.
fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}
fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// A rooted vault with the pack, installed with the core's verb and one tick.
fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

fn placing() -> TurnPlacing {
    TurnPlacing { room: Id::of(TEST, &[b"room"]), thread: None, head: None, answers: None, addressed: Vec::new(), once_for: None, continues: None, regenerates: None, started_session: None }
}

/// The frame of a verb whose place is read from its input.
fn at_the_room<T: Serialize>(args: &T, place: Place) -> ActInput {
    ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}
fn frame<T: Serialize>(args: &T) -> ActInput {
    ActInput { args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

type Who = Option<core_secret::KeyHandle>;

fn begin(vault: &mut Vault, who: Who, place: Place) -> CallAnswer {
    vault.call(who, verbs::STREAM_BEGIN, at_the_room(&StreamBeginArgs { placing: placing(), quote: None }, place), place)
}
fn begun(vault: &mut Vault, who: Who) -> StreamSeen {
    decode(&done(begin(vault, who, home()), &verbs::STREAM_BEGIN).0)
}
fn append(vault: &mut Vault, who: Who, stream: Id, text: &str, place: Place) -> CallAnswer {
    vault.call(who, verbs::STREAM_APPEND, at_the_room(&StreamAppendArgs { stream, text: text.to_string() }, place), place)
}
/// `talk.stream.finish` or `talk.stream.cancel`, at the room's place its frame names.
fn end(vault: &mut Vault, who: Who, verb: core_pack_api::base::register::Name, stream: Id, place: Place) -> CallAnswer {
    vault.call(who, verb, at_the_room(&StreamEndArgs { stream }, place), place)
}
fn appended(vault: &mut Vault, who: Who, stream: Id, text: &str) -> StreamSeen {
    decode(&done(append(vault, who, stream, text, home()), &verbs::STREAM_APPEND).0)
}

/// Every stored row of the pack's tables, in key order (a scan after a close; the vault is opened again).
fn rows_of_the_pack(vault: &mut Vault) -> Vec<(RowKey, Row)> {
    let mut rows: Vec<_> = vault.stored_rows().into_iter().filter(|(key, row)| key.table.as_str().starts_with("talk.") && !row.body.is_empty()).collect();
    vault.reopen();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows
}
fn in_table<'a>(rows: &'a [(RowKey, Row)], table: &core_pack_api::base::register::Name) -> Vec<&'a (RowKey, Row)> {
    rows.iter().filter(|(key, _)| &key.table == table).collect()
}

/// A tick half a second BEFORE the deadline, which may refuse nothing (so nothing fired early), then ticks a second
/// apart: how often the stream's deadline fired. At a place with no room's roster the firing finds its writer of no
/// room and arms the same deadline again (`turn_plan::plan_hand_over`), so it refuses nothing.
fn idle_ends_at(vault: &mut Vault, deadline: Moment) -> usize {
    let wait = deadline.0 - 500 - vault.now();
    let early = vault.tick_after(wait);
    assert!(early.receipts.iter().all(|receipt| receipt.verb != verbs::STREAM_END_IDLE), "nothing fires before the deadline");
    let (receipts, refusals) = vault.ticks_and_refusals(6);
    assert!(refusals.is_empty(), "{refusals:?}");
    receipts.iter().filter(|receipt| receipt.verb == verbs::STREAM_END_IDLE && receipt.actor.kind == HolderKind::Pack).count()
}

// Sentence 8 as far as the turn's write (need G50): the deadline, not the write.
#[test]
fn an_open_streams_one_deadline_is_armed_at_the_begin_moved_by_each_append_and_fires_idle_after_the_last_part() {
    let mut vault = vault();
    let set = vault.set(
        None,
        keys::STREAM_IDLE_AFTER,
        Value::Int(IDLE_MS as i64 / 1_000),
    );
    done(
        set,
        &core_pack_api::base::register::Name::new("setting.set"),
    );
    let started = vault.now();
    let stream = begun(&mut vault, None);
    assert!(stream.idle_at.0 >= started + IDLE_MS && stream.idle_at.0 <= vault.now() + IDLE_MS, "armed talk.stream.idle_after after the begin");
    vault.tick_after(20_000);
    let moved = appended(&mut vault, None, stream.stream, PARTS[0]);
    assert!(moved.idle_at.0 >= stream.idle_at.0 + 20_000, "the append moves the one deadline");
    vault.tick_after(20_000);
    assert!(vault.now() > stream.idle_at.0 && vault.now() < moved.idle_at.0, "past the first deadline, and nothing fired (a tick that refuses fails `tick_after`)");
    assert_eq!(idle_ends_at(&mut vault, moved.idle_at), 1, "the deadline fires once, idle_after after the last part");
    let rows = rows_of_the_pack(&mut vault);
    assert!(in_table(&rows, &kinds::STREAM_PART).iter().any(|(_, row)| holds(&row.body, PARTS[0].as_bytes())), "the saved text stands until its turn is written");
}

// `talk.stream.idle_after` is not set by default: no deadline is armed and a quiet stream is not ended.
#[test]
fn a_quiet_stream_is_not_ended_while_no_idle_time_is_set() {
    let mut vault = vault();
    let stream = begun(&mut vault, None);
    let moved = appended(&mut vault, None, stream.stream, PARTS[0]);
    assert_eq!(
        [stream.idle_at, moved.idle_at],
        [Moment(u64::MAX); 2],
        "no moment ends it"
    );
    let late = vault.tick_after(86_400_000);
    let ended = late
        .receipts
        .iter()
        .any(|receipt| receipt.verb == verbs::STREAM_END_IDLE);
    assert!(!ended, "a day of quiet ends nothing");
    assert_eq!(
        appended(&mut vault, None, stream.stream, PARTS[1]).parts,
        2,
        "and it goes on"
    );
}

/// Two idle streams of `writer` at their deadlines: the one that saved no text is dropped, and the text of the other
/// waits (no roster names its writer here) and is looked at again `next_ms` after that firing.
fn end_idle_and_look_again(
    vault: &mut Vault,
    writer: Id,
    [empty, waiting]: [&StreamSeen; 2],
    next_ms: u64,
) {
    assert_eq!(idle_ends_at(vault, waiting.idle_at), 2, "both fire");
    let rows = rows_of_the_pack(vault);
    let stands = |stream: &StreamSeen| {
        let key = stream_key(writer, stream.stream);
        rows.iter().any(|(stored, _)| *stored == key)
    };
    assert!(!stands(empty), "a stream with no text is dropped");
    assert!(stands(waiting), "a saved text is not");
    // They fired at the first tick past the deadline, half a second late (`idle_ends_at`).
    let again = Moment(waiting.idle_at.0 + 500 + next_ms);
    assert_eq!(idle_ends_at(vault, again), 1, "the text is looked at again");
}

// The firing is the pack's own act, whose values hold no person's: the moment stored in the stream's row ends it, and
// a text that waits is looked at again at the value its writer has by then.
#[test]
fn an_idle_time_a_person_set_for_themself_alone_ends_their_streams_and_paces_the_next_look() {
    let mut vault = vault();
    let mia = vault.let_in("mia", Some(home()));
    vault.give(Holder::person(mia.person), None, &[SET], Reach::Vault);
    vault.never_ask_for_reversible_work();
    let set = |vault: &mut Vault, seconds: i64| {
        let own = SettingPlace::Person(mia.person.0);
        let value = Value::Int(seconds);
        let set = vault.set_signed_at(Some(mia.key), keys::STREAM_IDLE_AFTER, own, value);
        done(set, &SET);
    };
    set(&mut vault, 30);
    let owners = begun(&mut vault, None);
    assert_eq!(owners.idle_at, Moment(u64::MAX), "the vault's is not set");
    let empty = begun(&mut vault, Some(mia.key));
    let waiting = begun(&mut vault, Some(mia.key));
    let waiting = appended(&mut vault, Some(mia.key), waiting.stream, PARTS[0]);
    set(&mut vault, 20);
    end_idle_and_look_again(&mut vault, mia.person.0, [&empty, &waiting], 20_000);
}

// The stream's row decides also once the key is cleared: its writer was told that moment. A text that waits is looked
// at again after the idle time its row was stored with.
#[test]
fn a_deadline_armed_before_the_idle_time_was_cleared_still_ends_its_stream() {
    let mut vault = vault();
    vault.put_setting(keys::STREAM_IDLE_AFTER, Value::Int(30));
    let empty = begun(&mut vault, None);
    let waiting = begun(&mut vault, None);
    let waiting = appended(&mut vault, None, waiting.stream, PARTS[0]);
    vault.clear_setting(keys::STREAM_IDLE_AFTER);
    let after = begun(&mut vault, None);
    assert_eq!(after.idle_at, Moment(u64::MAX), "the key is cleared");
    let owner = vault.owner_person().0;
    end_idle_and_look_again(&mut vault, owner, [&empty, &waiting], IDLE_MS);
}

// Sentence 7, the half that stands today: the scan meets a part before it is stored.
#[test]
fn a_part_whose_text_holds_a_planted_secret_meets_the_cores_scan_before_it_is_stored() {
    let mut vault = vault();
    let stream = begun(&mut vault, None);
    appended(&mut vault, None, stream.stream, PARTS[0]);
    // A value of the scan's pattern for an access key id, put together here so that no file holds one.
    let planted = format!("AKIA{}", "STANDIN0".repeat(2));
    let refusal = refused(append(&mut vault, None, stream.stream, &format!("my key is {planted} and more"), home()));
    assert!(refusal.word.as_str().starts_with("secret."), "the core's scan refuses the put: {refusal:?}");
    let holding = vault.tables_holding(planted.as_bytes());
    vault.reopen();
    assert!(holding.is_empty(), "no stored row holds the planted value: {holding:?}");
    let rows = rows_of_the_pack(&mut vault);
    let parts = in_table(&rows, &kinds::STREAM_PART);
    assert!(parts.len() == 1 && holds(&parts[0].1.body, PARTS[0].as_bytes()), "the part saved before it stands, alone");
    assert_eq!(appended(&mut vault, None, stream.stream, PARTS[1]).parts, 2, "and the stream goes on");
}

// A ceiling is smaller-is-stricter: a value of 0 or below reads as 1 at the door, never as the loosest value.
#[test]
fn a_ceiling_set_below_one_lets_a_stream_save_one_part_and_refuses_the_second_by_the_keys_name() {
    let mut vault = vault();
    let set = vault.set(None, keys::STREAM_PARTS_MAX, Value::Int(-5));
    done(set, &core_pack_api::base::register::Name::new("setting.set"));
    let stream = begun(&mut vault, None);
    appended(&mut vault, None, stream.stream, "the one part");
    let second = refused(append(&mut vault, None, stream.stream, "a second part", home()));
    assert!(second.word == words::TOO_MANY && second.why.contains("talk.stream.parts_max") && second.why.contains("at most 1"), "{second:?}");
}

// Sentence 9, its declaration half: no verb names money, a port, a loss or a guarded effect; a request turn about a
// turn that is not there is refused and leaves no row. The request turn that IS written takes no hold: keeper.rs.
#[test]
fn no_verb_declares_money_a_port_a_loss_or_a_guarded_effect_and_ask_again_about_no_turn_leaves_no_row() {
    let d = declaration();
    assert!(d.verbs.iter().all(|verb| verb.money.is_none() && !verb.can_make_money_leave()), "no verb can make money leave");
    assert!(d.verbs.iter().all(|verb| verb.losses.is_empty()), "no verb declares a loss: none hands a kept value over, and a pasted secret meets the scan at the put");
    assert!(
        d.verbs.iter().all(|verb| verb.ports.is_empty() && verb.on_outcome.is_none())
            && d.requests.shapes.is_empty()
            && d.ports_offered.iter().map(|p| &p.name).collect::<Vec<_>>()
                == [&pack_talk::ports::ROOM],
        "no verb calls a port or leaves the vault, and only talk.room is offered"
    );
    assert!(d.effects.iter().all(|effect| !effect.guarded) && d.sealed_formats.is_empty());
    assert!(d.keys.iter().all(|key| {
        (key.set_by == core_pack_api::decls::setting::SetBy::Risky)
            == [
                keys::WAKE_CLOCK,
                keys::LEAD_DEFAULTS,
                keys::LEAD_PLACES,
                keys::CARRY,
                keys::WATCH_RULES,
                keys::WAKE_PLACEMENT,
            ]
            .contains(&key.name)
    }));
    let own = |name: &str| name.starts_with("talk.");
    assert!(
        d.verbs.iter().all(|verb| own(verb.name.as_str())
            && verb.effects.iter().all(|effect| own(effect.as_str())))
            && d.kinds.iter().all(|kind| own(kind.name.as_str())
                && (own(kind.table.as_str())
                    || (kind.shape == core_pack_api::rows::store::Shape::Claim
                        && kind.table == core_pack_api::rows::memory::TABLE_CLAIM))),
        "every verb, effect, kind and table is the pack's own: none is a Grant's, a key's or a roster's"
    );
    assert_eq!(d.grant_asked.powers.iter().filter(|power| !own(power.as_str())).map(|power| power.as_str()).collect::<Vec<_>>(), ["gpu.result.delivery", "memory.read"], "it asks for its own entries, bound delivery read, and the core's read");

    let mut vault = vault();
    let before = vault.stored_rows();
    vault.reopen();
    let ask = AskAgainArgs { room: placing().room, ask: AskAgain { turn: Id::of(TEST, &[b"an old turn"]), how: AskHow::MakeAgain } };
    let answer = vault.call(None, verbs::TURN_ASK_AGAIN, at_the_room(&ask, home()), home());
    assert_eq!(refused(answer).word, words::LINK_REFUSED);
    let after = vault.stored_rows();
    vault.reopen();
    // The refused act left no row in these tables.
    let owed = |rows: &[(RowKey, Row)]| ["line.hold", "gate.held", "run.journal", "run.pack_work"].map(|table| rows.iter().filter(|(key, _)| key.table.as_str() == table).count());
    assert_eq!(owed(&before), owed(&after), "a refused act leaves no row in these tables");
    assert!(vault.ticks(3).iter().all(|receipt| receipt.actor.kind != HolderKind::Pack), "and no work of the pack's follows the refusal");
}
