//! Memory written from a pack's body, through the Gate: the doors of the `library` example pack.

use super::home;
use super::library::{self, BareArgs, CardArgs, PageArgs, card_key, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use proofs_host::{Vault, refused};

/// A rooted vault with the library pack installed with the core's verb and one tick.
pub fn vault() -> Vault {
    super::installed([library::body()])
}

pub fn page(vault: &mut Vault, text: &str) -> Id {
    vault.owner(
        verbs::ADD_PAGE,
        &PageArgs {
            text: text.to_string(),
        },
        home(),
    )
}

pub fn card(page: Id, note: &str) -> CardArgs {
    CardArgs {
        page,
        note: note.to_string(),
        made_up_view: false,
        scan: Vec::new(),
        filed_under: None,
    }
}

/// A world the member of these tests does not reach.
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(
        Purpose::new("proofs.example_packs"),
        &[b"elsewhere"],
    ))
}

#[test]
fn a_bare_draft_at_an_erased_rows_key_and_one_under_it_are_refused() {
    let mut vault = vault();
    let page = page(&mut vault, "a page that is erased");
    let () = vault.owner(verbs::MAKE_CARD, &card(page, "its card"), home());
    vault.erase(&card_key(page), home());
    for (key, note) in [
        (card_key(page).key, "again"),
        ([card_key(page).key, b"/2".to_vec()].concat(), "under"),
    ] {
        let args = BareArgs {
            key,
            note: note.into(),
        };
        let refusal = refused(vault.owner_answer(verbs::BARE_CARD, &args, home()));
        assert_eq!(
            refusal.word.as_str(),
            "memory.row_erased",
            "{note}: {refusal}"
        );
    }
    let other = self::page(&mut vault, "another page");
    let no_source = refused(vault.owner_answer(
        verbs::BARE_CARD,
        &BareArgs {
            key: card_key(other).key,
            note: "a card by hand".into(),
        },
        home(),
    ));
    assert_eq!(
        no_source.word.as_str(),
        "memory.no_source_named",
        "a bare draft of a new row of a kind read by its sources: {}",
        no_source.why
    );
    let () = vault.owner(
        verbs::MAKE_CARD,
        &card(other, "the same card through Memory's move"),
        home(),
    );
}
