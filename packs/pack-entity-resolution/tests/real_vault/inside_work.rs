//! A name nobody confirmed holds no work INSIDE the vault: only an act that LEAVES the vault
//! (`NeedArgs::leaves_vault`) waits for a person's answer. Each test asks both of the same mention:
//! the work inside goes ahead and changes no link, and the act that leaves is held until the name
//! is settled.

use super::{home, observe, person, someone_new, stored_links, turn, vault};
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use core_pack_api::forms::FormWalker;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY};
use core_pack_api::rows::store::RowKey;
use pack_entity_resolution::forms::{
    Binding, Choice, LinkState, MentionAt, Need, NeedArgs, NeedOutput, SettleArgs, SettleOutput,
    UnsettleArgs, UnsettleOutput, names,
};
use pack_entity_resolution::{verbs, words};
use proofs_host::{Vault, decode, done};
use serde::Serialize;

/// What `resolve.need` answered, and the word its receipt ended in.
type Answered = (Need, Option<Name>);

/// The arguments as they were first published: the mention alone, and nothing of the vault.
#[derive(Serialize)]
struct FirstForm<'a> {
    mention: &'a MentionAt,
}

/// The arguments as a caller writes them in JSON, `leaves_vault` as it is given or left out.
fn json(mention: &MentionAt, leaves_vault: Option<&str>) -> String {
    let (table, key) = (&mention.turn.table, &mention.turn.key);
    let (message, start, end) = (mention.message, mention.start, mention.end);
    let at = format!(r#""message":{message},"start":{start},"end":{end}"#);
    let mention = format!(r#"{{"turn":{{"table":"{table}","key":{key:?}}},{at}}}"#);
    match leaves_vault {
        Some(flag) => format!(r#"{{"mention":{mention},"leaves_vault":{flag}}}"#),
        None => format!(r#"{{"mention":{mention}}}"#),
    }
}

/// The bytes the door makes of a caller's JSON, or why it refuses the text. The door reads text by
/// the forms its host is handed, and this pack lists none: the test hands it the verb's.
fn at_the_door(vault: &mut Vault, text: &str) -> Result<Vec<u8>, String> {
    let mut door = vault.host().forms().clone();
    door.form::<NeedArgs>(names::NEED_ARGS);
    let read = door.args(&verbs::NEED, text, None);
    read.expect("the door has the verb's form")
        .map_err(|refused| refused.to_string())
}

/// What the verb answers the Owner on these bytes, as they are.
fn need_of(vault: &mut Vault, args: Vec<u8>) -> Answered {
    let frame = ActInput {
        args,
        ..ActInput::default()
    };
    let answer = vault.owner_frame(verbs::NEED, frame, home());
    let (output, receipt) = done(answer, &verbs::NEED);
    let answer: NeedOutput = decode(&output);
    (answer.need, receipt.word)
}

fn need(vault: &mut Vault, args: &impl Serialize) -> Answered {
    need_of(vault, postcard::to_allocvec(args).expect("plain data"))
}

fn need_in_json(vault: &mut Vault, text: &str) -> Answered {
    let args = at_the_door(vault, text).expect("the text reads as the verb's form");
    need_of(vault, args)
}

/// The need of work inside the vault, asked in every way a caller has: said, left out of the JSON,
/// and in the first form's bytes. Each is answered the same, never "asked", and changes no link.
fn inside(vault: &mut Vault, mention: &MentionAt) -> Answered {
    let before = stored_links(vault);
    let said = NeedArgs {
        mention: mention.clone(),
        leaves_vault: false,
    };
    let said = need(vault, &said);
    let left_out = need_in_json(vault, &json(mention, None));
    assert_eq!(left_out, said, "JSON that leaves it out is work inside");
    let first_form = need(vault, &FirstForm { mention });
    assert_eq!(first_form, said, "and so are the first form's bytes");
    assert!(
        !matches!(said.0, Need::Asked { .. }),
        "never held: {said:?}"
    );
    assert_ne!(said.1, Some(words::ASKED), "nor said to be");
    assert_eq!(stored_links(vault), before, "and it changes no link");
    said
}

/// The need of an act that leaves the vault, said by a Rust caller and in JSON.
fn leaving(vault: &mut Vault, mention: &MentionAt) -> Answered {
    let said = NeedArgs {
        mention: mention.clone(),
        leaves_vault: true,
    };
    let said = need(vault, &said);
    let in_json = need_in_json(vault, &json(mention, Some("true")));
    assert_eq!(in_json, said, "JSON says the same");
    said
}

/// The answer that lets work inside go ahead on a name nobody confirmed.
fn ahead(candidates: &[EntityId]) -> Answered {
    let candidates = candidates.to_vec();
    (Need::Proceed { candidates }, Some(words::CANDIDATES))
}

/// The answer that holds an act that leaves the vault.
fn held(candidates: &[EntityId]) -> Answered {
    let candidates = candidates.to_vec();
    (Need::Asked { candidates }, Some(words::ASKED))
}

fn known(entity: EntityId) -> Answered {
    (Need::Settled(entity), Some(words::KNOWN))
}

fn settle(vault: &mut Vault, mention: &MentionAt, choice: Choice) -> Binding {
    let mention = mention.clone();
    let settled: SettleOutput = vault.owner(verbs::SETTLE, &SettleArgs { mention, choice }, home());
    settled.binding
}

fn state_of(vault: &mut Vault, mention: &MentionAt) -> LinkState {
    let links = stored_links(vault);
    let link = links.iter().find(|link| &link.mention == mention);
    link.expect("the mention has a stored link").state
}

/// So many people of one name, in the order of their ids.
fn people(vault: &mut Vault, name: &str, count: usize) -> Vec<EntityId> {
    let mut all: Vec<EntityId> = (0..count).map(|_| person(vault, name, home())).collect();
    all.sort();
    all
}

#[test]
fn a_name_two_people_share_holds_an_act_that_leaves_the_vault_until_settled_and_no_work_inside() {
    let mut vault = vault();
    let both = people(&mut vault, "Ann Lee", 2);
    let said = turn(&mut vault, "send it to Ann Lee");
    let ann = observe(&mut vault, &said, &[(11, 18)]).remove(0);
    vault.tick_after(1_000);

    assert_eq!(inside(&mut vault, &ann), ahead(&both));
    assert_eq!(state_of(&mut vault, &ann), LinkState::Suggested);
    assert_eq!(leaving(&mut vault, &ann), held(&both), "the same mention");
    assert_eq!(state_of(&mut vault, &ann), LinkState::Unsure);
    // While the act that leaves waits, the work inside goes on, and lets nothing out.
    assert_eq!(inside(&mut vault, &ann), ahead(&both));
    assert_eq!(leaving(&mut vault, &ann), held(&both), "held until settled");

    let chosen = settle(&mut vault, &ann, Choice::Entity(both[1]));
    assert_eq!(chosen, Binding::Known(both[1]));
    assert_eq!(
        leaving(&mut vault, &ann),
        known(both[1]),
        "settled: it goes"
    );
    assert_eq!(inside(&mut vault, &ann), known(both[1]));
}

#[test]
fn a_name_nobody_goes_by_holds_an_act_that_leaves_the_vault_until_settled_and_no_work_inside() {
    let mut vault = vault();
    let said = turn(&mut vault, "Bo Quint called");
    let bo = observe(&mut vault, &said, &[(0, 8)]).remove(0);
    vault.tick_after(1_000);
    let stored = stored_links(&mut vault);
    assert!(matches!(stored[0].binding, Binding::Provisional(_)));

    assert_eq!(inside(&mut vault, &bo), ahead(&[]));
    assert_eq!(state_of(&mut vault, &bo), LinkState::Suggested);
    assert_eq!(leaving(&mut vault, &bo), held(&[]), "the same mention");
    assert_eq!(state_of(&mut vault, &bo), LinkState::Unsure);
    assert_eq!(inside(&mut vault, &bo), ahead(&[]));

    let someone = someone_new(&mut vault, &bo);
    assert_eq!(leaving(&mut vault, &bo), known(someone), "settled: it goes");
    assert_eq!(inside(&mut vault, &bo), known(someone));
}

#[test]
fn a_known_name_is_known_to_work_inside_while_another_mention_of_it_holds_the_act_that_leaves() {
    let mut vault = vault();
    let ann = person(&mut vault, "Ann Lee", home());
    let first = turn(&mut vault, "Ann Lee called");
    let one = observe(&mut vault, &first, &[(0, 7)]).remove(0);
    vault.tick_after(1_000);
    let mut both = vec![ann, person(&mut vault, "Ann Lee", home())];
    both.sort();
    let second = turn(&mut vault, "Ann Lee wrote");
    let two = observe(&mut vault, &second, &[(0, 7)]).remove(0);
    vault.tick_after(1_000);

    assert_eq!(state_of(&mut vault, &one), LinkState::Suggested);
    assert_eq!(
        inside(&mut vault, &one),
        known(ann),
        "the lookup's own link"
    );
    assert_eq!(leaving(&mut vault, &one), held(&both));
    settle(&mut vault, &one, Choice::Entity(ann));
    assert_eq!(inside(&mut vault, &one), known(ann), "a person's answer");
    assert_eq!(leaving(&mut vault, &one), held(&both));
    assert_eq!(inside(&mut vault, &two), ahead(&both), "the open mention");
}

#[test]
fn a_name_told_apart_or_whose_entity_is_gone_holds_no_work_inside() {
    let mut vault = vault();
    let anns = people(&mut vault, "Ann Lee", 3);
    person(&mut vault, "Cy Dunn", home());
    let said = turn(&mut vault, "Ann Lee met Cy Dunn and Bo Quint");
    let mentions = observe(&mut vault, &said, &[(0, 7), (12, 19), (24, 32)]);
    let [ann, cy, bo] = mentions.as_slice() else {
        panic!("three mentions: {mentions:?}")
    };
    vault.tick_after(1_000);

    settle(&mut vault, ann, Choice::Apart(anns[2]));
    assert_eq!(inside(&mut vault, ann), ahead(&anns[..2]), "two are left");
    assert_eq!(leaving(&mut vault, ann), held(&anns[..2]));

    let not_cy = UnsettleArgs {
        mention: cy.clone(),
    };
    let undone: UnsettleOutput = vault.owner(verbs::UNSETTLE, &not_cy, home());
    assert!(undone.restored, "the only candidate is said not to be him");
    assert_eq!(inside(&mut vault, cy), ahead(&[]), "nobody is left");
    assert_eq!(leaving(&mut vault, cy), held(&[]));

    let gone = someone_new(&mut vault, bo);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, gone.0), home());
    let stored = stored_links(&mut vault);
    let names_gone = |link: &_| link == &Binding::Known(gone);
    assert!(stored.iter().any(|link| names_gone(&link.binding)));
    assert_eq!(inside(&mut vault, bo), ahead(&[]), "no erased entity");
    assert_eq!(leaving(&mut vault, bo), held(&[]));
}

#[test]
fn a_mention_with_no_link_the_caller_is_shown_holds_no_work_inside_and_names_nobody() {
    let mut vault = vault();
    let unseen = person(&mut vault, "Ann Lee", super::elsewhere());
    let said = turn(&mut vault, "I met Ann Lee today");
    let ann = observe(&mut vault, &said, &[(6, 13)]).remove(0);
    let none: Answered = (Need::NoLink, None);
    assert_eq!(inside(&mut vault, &ann), none, "no link is stored yet");
    assert_eq!(leaving(&mut vault, &ann), none, "and nobody to send to");

    vault.tick_after(1_000);
    assert_eq!(
        inside(&mut vault, &ann),
        known(unseen),
        "the Owner reads her"
    );
    let member = vault.let_in("a member at home", Some(home()));
    let args = FirstForm { mention: &ann };
    let answer = vault.call_signed(&member.key, verbs::NEED, &args, home());
    let (output, receipt) = done(answer, &verbs::NEED);
    let answer: NeedOutput = decode(&output);
    assert_eq!((answer.need, receipt.word), none, "a member who does not");
}

#[test]
fn arguments_that_say_nothing_of_the_vault_are_work_inside_and_a_flag_that_is_none_is_refused() {
    let mention = MentionAt {
        turn: RowKey::new(TABLE_ENTITY, b"a turn".to_vec()),
        message: 0,
        start: 3,
        end: 8,
    };
    let args = |leaves_vault| NeedArgs {
        mention: mention.clone(),
        leaves_vault,
    };
    let first_form = postcard::to_allocvec(&FirstForm { mention: &mention }).unwrap();
    let read = |flag: &[u8]| {
        let bytes = [first_form.as_slice(), flag].concat();
        postcard::from_bytes::<NeedArgs>(&bytes).ok()
    };
    assert_eq!(read(&[]), Some(args(false)), "the first form still reads");
    assert_eq!(read(&[0]), Some(args(false)));
    assert_eq!(read(&[1]), Some(args(true)));
    assert_eq!(read(&[2]), None, "no flag is not taken for work inside");
    let cut = &first_form[..first_form.len() - 1];
    assert!(postcard::from_bytes::<NeedArgs>(cut).is_err());

    let mut vault = vault();
    for (flag, read) in [
        (None, Some(args(false))),
        (Some("false"), Some(args(false))),
        (Some("true"), Some(args(true))),
        (Some("\"true\""), None),
        (Some("1"), None),
        (Some("null"), None),
    ] {
        let text = json(&mention, flag);
        let bytes = at_the_door(&mut vault, &text).ok();
        let found = bytes.map(|bytes| decode::<NeedArgs>(&bytes));
        assert_eq!(found, read, "{text}");
    }
}

#[test]
fn the_answers_published_first_keep_their_numbers() {
    let number = |need: Need| postcard::to_allocvec(&need).unwrap()[0];
    let candidates = Vec::new;
    let answers = [
        Need::Settled(EntityId(home().world)),
        Need::Asked {
            candidates: candidates(),
        },
        Need::NoLink,
        Need::Proceed {
            candidates: candidates(),
        },
    ];
    assert_eq!(answers.map(number), [0, 1, 2, 3], "the new one is last");
}
