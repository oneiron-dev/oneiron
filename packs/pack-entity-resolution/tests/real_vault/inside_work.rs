//! `resolve.need` wire compatibility: the default for an omitted `leaves_vault` flag, valid
//! and invalid flag encodings in postcard and JSON, and the published `Need` variant numbers.

use super::{home, vault};
use core_pack_api::forms::FormWalker;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY};
use core_pack_api::rows::store::RowKey;
use pack_entity_resolution::forms::{MentionAt, Need, NeedArgs, names};
use pack_entity_resolution::verbs;
use proofs_host::{Vault, decode};
use serde::Serialize;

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
