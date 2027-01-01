use super::{Act, Example, answer, home};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::{JobDecl, RETRY_FIRST_MS, When};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActInput, Answer, BodyForm, Callers, Declaration, EffectDecl, Undo, VerbDecl, Version, WorkDecl, WorkTry,
};
use proofs_host::{Vault, done};

const PACK: Name = Name::new("reminders");
const KIND_NOTE: Name = Name::new("reminders.note");
const KIND_SENT: Name = Name::new("reminders.sent");
const KEEP: Name = Name::new("reminders.keep");
const SEND: Name = Name::new("reminders.send");
const SENT: Name = Name::new("reminders.sent_so_far");
const EFFECT_ROWS: Name = Name::new("reminders.rows");
const FORM: Name = Name::new("reminders.form");
const UNREADABLE: Name = Name::new("reminders.unreadable");
const KIND_DELIVERED: Name = Name::new("reminders.delivered");
const POST: Name = Name::new("reminders.post");
const DELIVER: Name = Name::new("reminders.deliver");
const DELIVERED: Name = Name::new("reminders.delivered_so_far");
const BUSY: Name = Name::new("reminders.busy");

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = [KIND_NOTE, KIND_SENT, KIND_DELIVERED]
        .map(|kind| KindDecl::new(kind.clone(), kind, Shape::Table))
        .to_vec();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    // The job fires at the place of the note it was armed for; its entry is a send, which asks every time.
    d.jobs = vec![
        JobDecl::new(SEND, When::PerArming)
            .at_its_subject()
            .under_power(powers::WORK),
    ];
    d.verbs = vec![
        VerbDecl::write(KEEP, FORM, FORM, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: KEEP }, &[EFFECT_ROWS]),
        VerbDecl::write(SEND, FORM, FORM, classes::OUTBOUND_SEND, Undo::OneWay, &[EFFECT_ROWS]),
        VerbDecl::read(SENT, FORM, FORM),
        VerbDecl::write(POST, FORM, FORM, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: POST }, &[EFFECT_ROWS]),
        VerbDecl::read(DELIVERED, FORM, FORM),
    ];
    d.grant_asked.powers = [powers::WORK].into_iter().collect();
    // The kind of work, and its entry: the verb of the kind's name, which only the core calls, under a power the
    // pack asks for itself. `WorkDecl::new`: not taken again, and no refusal of its entry is tried again.
    let deliver = VerbDecl::write(DELIVER, FORM, FORM, classes::STANDING_GRANT_WORK, Undo::Unstated, &[EFFECT_ROWS]);
    d.grant_asked.powers.insert(deliver.power.clone());
    d.verbs.push(VerbDecl { callers: Callers::CoreOnly, ..deliver });
    d.work = vec![WorkDecl::new(DELIVER)];
    d.words.error_words = vec![UNREADABLE, BUSY];
    d
}

fn call(Act { name, cx, input, view, core, .. }: Act<'_>) -> Result<Answer, Refusal> {
    let sent = view.scan(&KIND_SENT, b"").len() as u64;
    if name == &SEND {
        // The firing: one line for the note it was armed for, with the moment it went.
        let note = core_pack_api::armed_about(input)?;
        let line = RowKey::new(KIND_SENT, format!("{sent:04}").into_bytes());
        return Ok(answer(&sent, Batch::new().put(Draft::of(line, KIND_SENT, cx.place, &(note.key, cx.at.0)))));
    }
    if name == &SENT {
        return Ok(answer(&sent, Batch::new()));
    }
    if name == &DELIVER {
        // One try of the work: it refuses bytes that say "busy", and writes one line for a try that lands.
        let handed = WorkTry::read(input)?;
        if handed.bytes == b"busy" {
            return Err(Refusal::new(BUSY, "the far side is busy"));
        }
        let line = format!(
            "{} try {} {}",
            String::from_utf8_lossy(&handed.key),
            handed.number,
            String::from_utf8_lossy(&handed.bytes)
        );
        let key = RowKey::new(KIND_DELIVERED, handed.key);
        let draft = Draft::of(key, KIND_DELIVERED, cx.place, &line);
        return Ok(answer(&sent, Batch::new().put(draft)));
    }
    if name == &DELIVERED {
        let lines: Vec<String> = view
            .scan(&KIND_DELIVERED, b"")
            .into_iter()
            .map(|(_, row)| row.read::<String>().expect("a delivered line"))
            .collect();
        return Ok(answer(&lines, Batch::new()));
    }
    let unreadable = || Refusal::new(UNREADABLE, "a note's name and its due time");
    let frame: ActInput = postcard::from_bytes(input).map_err(|_| unreadable())?;
    if name == &POST {
        let (key, bytes): (String, String) = postcard::from_bytes(&frame.args).map_err(|_| unreadable())?;
        // The body says in its own answer why its enqueue will make nothing, where the core tells it so.
        let told = core
            .work_not_asked_again(&DELIVER, key.as_bytes())
            .map(|word| word.to_string());
        let answer = answer(&told, Batch::new());
        return Ok(answer.enqueuing(DELIVER, key.as_bytes(), bytes.into_bytes()));
    }
    let (note, due_at): (String, u64) = postcard::from_bytes(&frame.args).map_err(|_| unreadable())?;
    let key = RowKey::new(KIND_NOTE, note.clone().into_bytes());
    Ok(answer(&due_at, Batch::new().put(Draft::of(key.clone(), KIND_NOTE, cx.place, &note))).arming(
        SEND,
        key,
        Moment(due_at),
    ))
}

fn installed() -> Vault {
    let mut vault = super::installed([Example(declaration(), call)]);
    vault.never_ask_for_reversible_work();
    vault
}

#[test]
fn rearming_a_held_firing_only_sends_again_for_a_new_due_time() {
    let keep = |v: &mut Vault, due: u64| {
        done(v.owner_answer(KEEP, &("tea", due), home()), &KEEP);
    };
    let state = |v: &mut Vault| (v.open_asks().len(), v.owner::<_, u64>(SENT, &(), home()));

    for later in [false, true] {
        let mut vault = installed();
        let first = vault.now() + 500;
        keep(&mut vault, first);
        vault.tick_after(1_000);
        assert_eq!(state(&mut vault), (1, 0), "the first firing waits");

        let due = if later { vault.now() + 600_000 } else { first };
        keep(&mut vault, due);
        if later {
            vault.ticks(4);
            assert_eq!(state(&mut vault), (1, 0), "same pending firing");
        }
        vault.confirm_the_one_open_ask();
        assert_eq!(state(&mut vault), (0, 1), "only the held firing lands");
        vault.ticks(4);
        if later {
            assert_eq!(state(&mut vault), (0, 1), "nothing is due yet");
            vault.tick_after(600_000);
            vault.ticks(4);
            assert_eq!(state(&mut vault), (1, 1), "a new firing waits");
            vault.confirm_the_one_open_ask();
            assert_eq!(state(&mut vault), (0, 2));
        }
        vault.tick_after(3_600_000);
        vault.ticks(4);
        assert_eq!(state(&mut vault), (0, if later { 2 } else { 1 }), "one send per due time");
    }
}

fn post(vault: &mut Vault, bytes: &str) {
    done(vault.owner_answer(POST, &("account-7", bytes), home()), &POST);
}

fn queued(vault: &mut Vault) -> usize {
    vault
        .host()
        .gate()
        .store_snapshot()
        .scan(&Name::new("run.pack_work"), b"")
        .len()
}

#[track_caller]
fn busy_once(vault: &mut Vault) {
    let (_, refusals) = vault.ticks_and_refusals(6);
    assert!(matches!(refusals.as_slice(), [r] if r.word == BUSY), "{refusals:?}");
}

#[track_caller]
fn delivery(vault: &mut Vault, lines: &[&str], outstanding: usize) {
    let delivered: Vec<String> = vault.owner(DELIVERED, &(), home());
    assert_eq!(delivered, lines);
    assert_eq!(queued(vault), outstanding);
}

#[test]
fn work_refused_with_a_word_its_kind_does_not_list_leaves_nothing_queued_and_the_same_key_posted_again_runs() {
    let mut vault = installed();
    post(&mut vault, "busy");
    assert_eq!(queued(&mut vault), 1);
    busy_once(&mut vault);
    delivery(&mut vault, &[], 0);

    post(&mut vault, "now");
    assert_eq!(queued(&mut vault), 1);
    vault.ticks(6);
    delivery(&mut vault, &[], 1);
    vault.tick_after(RETRY_FIRST_MS);
    vault.ticks(6);
    delivery(&mut vault, &["account-7 try 2 now"], 0);

    post(&mut vault, "later");
    vault.ticks(6);
    delivery(&mut vault, &["account-7 try 2 now"], 0);
}

#[test]
fn refused_work_leaves_both_machines_and_its_ask_again_stands_after_they_exchange() {
    let mut first = installed();
    let mut second = first.pair_a_second_machine();
    first.give_a_full_copy(&mut second);
    post(&mut first, "busy");
    first.exchange_with(&mut second);
    assert_eq!((queued(&mut first), queued(&mut second)), (1, 1));

    // Queue deletions are local. Each machine must see the failure and retire its own entry.
    busy_once(&mut first);
    first.exchange_with(&mut second);
    second.ticks(6);
    first.ticks(6);
    first.exchange_with(&mut second);
    assert_eq!((queued(&mut first), queued(&mut second)), (0, 0));

    post(&mut first, "now");
    first.exchange_with(&mut second);
    second.ticks(6);
    first.exchange_with(&mut second);
    first.tick_after(RETRY_FIRST_MS);
    first.ticks(6);
    delivery(&mut first, &["account-7 try 2 now"], 0);
    first.exchange_with(&mut second);
    second.ticks(6);
    first.ticks(6);
    assert_eq!((queued(&mut first), queued(&mut second)), (0, 0));
}
