//! A name nobody confirmed holds no work INSIDE the vault: only an act that LEAVES the vault
//! (`NeedArgs::leaves_vault`) waits for a person's answer. Each test asks both of the same mention:
//! the work inside goes ahead and changes no link, and the act that leaves is held until the name
//! is settled.

use super::{home, person, stored_links, vault};
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use core_pack_api::forms::FormWalker;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY};
use core_pack_api::rows::store::RowKey;
use pack_entity_resolution::forms::{
    Binding, Choice, MentionAt, Need, NeedArgs, NeedOutput, SettleArgs, SettleOutput, names,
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

/// So many people of one name, in the order of their ids.
fn people(vault: &mut Vault, name: &str, count: usize) -> Vec<EntityId> {
    let mut all: Vec<EntityId> = (0..count).map(|_| person(vault, name, home())).collect();
    all.sort();
    all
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
