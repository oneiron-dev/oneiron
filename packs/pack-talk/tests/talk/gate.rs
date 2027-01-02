use core_gate::core_body::part_a::setting::SET;
use crate::laboratory::{Build, Id, LetIn, Moment, Place, Row, Vault, decode, done, id, placing, world};
use core_gate::types::CallAnswer;
use core_pack_api::decls::grant::{Holder, HolderKind, Reach};
use core_pack_api::decls::setting::{SettingPlace, Value};
use pack_talk::forms::{AskAgain, AskAgainArgs, AskHow, StreamAppendArgs, StreamBeginArgs, StreamSeen};
use pack_talk::stream_text::stream_key;
use pack_talk::{body, declaration, keys, kinds, verbs, words};
use proofs_host::{holds, refused};

const IDLE_MS: u64 = 30_000;
const FIRST: &str = "The first part of a slow answer, ";
const NEXT: &str = "then the middle of it, ";

fn home() -> Place {
    world("home world")
}

// No roster. At idle, a stream with text must wait for its writer to be admitted.
fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

fn begun(vault: &mut Vault, who: Option<LetIn>) -> StreamSeen {
    let args = StreamBeginArgs { placing: placing(id("room"), None), quote: None };
    let begin = vault.call_at(who, verbs::STREAM_BEGIN, &args, home());
    decode(&done(begin, &verbs::STREAM_BEGIN).0)
}

fn append(vault: &mut Vault, who: Option<LetIn>, stream: Id, text: &str) -> CallAnswer {
    let args = StreamAppendArgs { stream, text: text.into() };
    vault.call_at(who, verbs::STREAM_APPEND, &args, home())
}

fn appended(vault: &mut Vault, who: Option<LetIn>, stream: Id, text: &str) -> StreamSeen {
    decode(&done(append(vault, who, stream, text), &verbs::STREAM_APPEND).0)
}

fn saved_parts(vault: &mut Vault) -> Vec<Row> {
    vault.rows_and_reopen().into_iter()
        .filter(|(key, row)| key.table == kinds::STREAM_PART && !row.body.is_empty())
        .map(|(_, row)| row)
        .collect()
}

fn idle_ends_at(vault: &mut Vault, deadline: Moment) -> usize {
    let wait = deadline.0 - 500 - vault.now();
    let early = vault.tick_after(wait);
    assert!(early.receipts.iter().all(|receipt| receipt.verb != verbs::STREAM_END_IDLE), "nothing fires before the deadline");
    let (receipts, refusals) = vault.ticks_and_refusals(6);
    assert!(refusals.is_empty(), "{refusals:?}");
    receipts.iter().filter(|receipt| receipt.verb == verbs::STREAM_END_IDLE && receipt.actor.kind == HolderKind::Pack).count()
}

#[test]
fn an_open_streams_one_deadline_is_armed_at_the_begin_moved_by_each_append_and_fires_idle_after_the_last_part() {
    let mut vault = vault();
    let seconds = Value::Int(IDLE_MS as i64 / 1_000);
    done(vault.set(None, keys::STREAM_IDLE_AFTER, seconds), &SET);
    let started = vault.now();
    let stream = begun(&mut vault, None);
    assert!(stream.idle_at.0 >= started + IDLE_MS && stream.idle_at.0 <= vault.now() + IDLE_MS, "armed talk.stream.idle_after after the begin");
    vault.tick_after(20_000);
    let moved = appended(&mut vault, None, stream.stream, FIRST);
    assert!(moved.idle_at.0 >= stream.idle_at.0 + 20_000, "the append moves the one deadline");
    vault.tick_after(20_000);
    assert!(vault.now() > stream.idle_at.0 && vault.now() < moved.idle_at.0, "past the first deadline, and nothing fired (a tick that refuses fails `tick_after`)");
    assert_eq!(idle_ends_at(&mut vault, moved.idle_at), 1, "the deadline fires once, idle_after after the last part");
    assert!(saved_parts(&mut vault).iter().any(|row| holds(&row.body, FIRST.as_bytes())));
}

#[test]
fn a_quiet_stream_is_not_ended_while_no_idle_time_is_set() {
    let mut vault = vault();
    let stream = begun(&mut vault, None);
    let moved = appended(&mut vault, None, stream.stream, FIRST);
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
        appended(&mut vault, None, stream.stream, NEXT).parts,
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
    let rows = vault.rows_and_reopen();
    let stands = |stream: &StreamSeen| {
        let key = stream_key(writer, stream.stream);
        rows.iter().any(|(stored, row)| *stored == key && !row.body.is_empty())
    };
    assert!(!stands(empty), "a stream with no text is dropped");
    assert!(stands(waiting), "a saved text is not");
    // They fired at the first tick past the deadline, half a second late (`idle_ends_at`).
    let again = Moment(waiting.idle_at.0 + 500 + next_ms);
    assert_eq!(idle_ends_at(vault, again), 1, "the text is looked at again");
}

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
    let empty = begun(&mut vault, Some(mia));
    let waiting = begun(&mut vault, Some(mia));
    let waiting = appended(&mut vault, Some(mia), waiting.stream, FIRST);
    set(&mut vault, 20);
    end_idle_and_look_again(&mut vault, mia.person.0, [&empty, &waiting], 20_000);
}

#[test]
fn a_deadline_armed_before_the_idle_time_was_cleared_still_ends_its_stream() {
    let mut vault = vault();
    vault.put_setting(keys::STREAM_IDLE_AFTER, Value::Int(30));
    let empty = begun(&mut vault, None);
    let waiting = begun(&mut vault, None);
    let waiting = appended(&mut vault, None, waiting.stream, FIRST);
    vault.clear_setting(keys::STREAM_IDLE_AFTER);
    let after = begun(&mut vault, None);
    assert_eq!(after.idle_at, Moment(u64::MAX), "the key is cleared");
    let owner = vault.owner_person().0;
    end_idle_and_look_again(&mut vault, owner, [&empty, &waiting], IDLE_MS);
}

#[test]
fn a_part_whose_text_holds_a_planted_secret_meets_the_cores_scan_before_it_is_stored() {
    let mut vault = vault();
    let stream = begun(&mut vault, None);
    appended(&mut vault, None, stream.stream, FIRST);
    // A value of the scan's pattern for an access key id, put together here so that no file holds one.
    let planted = format!("AKIA{}", "STANDIN0".repeat(2));
    let refusal = refused(append(&mut vault, None, stream.stream, &format!("my key is {planted} and more")));
    assert!(refusal.word.as_str().starts_with("secret."), "the core's scan refuses the put: {refusal:?}");
    let holding = vault.tables_holding(planted.as_bytes());
    vault.reopen();
    assert!(holding.is_empty(), "no stored row holds the planted value: {holding:?}");
    let parts = saved_parts(&mut vault);
    assert_eq!(parts.len(), 1);
    assert!(holds(&parts[0].body, FIRST.as_bytes()));
    assert_eq!(appended(&mut vault, None, stream.stream, NEXT).parts, 2, "and the stream goes on");
}

#[test]
fn a_ceiling_set_below_one_lets_a_stream_save_one_part_and_refuses_the_second_by_the_keys_name() {
    let mut vault = vault();
    let set = vault.set(None, keys::STREAM_PARTS_MAX, Value::Int(-5));
    done(set, &SET);
    let stream = begun(&mut vault, None);
    appended(&mut vault, None, stream.stream, "the one part");
    let second = refused(append(&mut vault, None, stream.stream, "a second part"));
    assert!(second.word == words::TOO_MANY && second.why.contains("talk.stream.parts_max") && second.why.contains("at most 1"), "{second:?}");
}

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
    assert_eq!(
        d.grant_asked
            .powers
            .iter()
            .filter(|power| !own(power.as_str()))
            .map(|power| power.as_str())
            .collect::<Vec<_>>(),
        ["gpu.result.delivery", "memory.read", "notes.brief.view"],
        concat!(
            "it asks for its own entries, bound delivery read, the core's read, ",
            "and the notes pack's read of a note part",
        ),
    );

    let mut vault = vault();
    let owed = |vault: &mut Vault| {
        let rows = vault.rows_and_reopen();
        ["line.hold", "gate.held", "run.journal", "run.pack_work"].map(|table| {
            rows.iter().filter(|(key, _)| key.table.as_str() == table).count()
        })
    };
    let before = owed(&mut vault);
    let ask = AskAgainArgs {
        room: id("room"),
        ask: AskAgain { turn: id("an old turn"), how: AskHow::MakeAgain },
    };
    let answer = vault.call_at(None, verbs::TURN_ASK_AGAIN, &ask, home());
    assert_eq!(refused(answer).word, words::LINK_REFUSED);
    assert_eq!(before, owed(&mut vault), "a refused act leaves no row in these tables");
    assert!(vault.ticks(3).iter().all(|receipt| receipt.actor.kind != HolderKind::Pack), "and no work of the pack's follows the refusal");
}
