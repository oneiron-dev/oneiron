//! The doors of the mend run: who is handed a link, what an erase of a shared place takes, which class governs a
//! withdrawal, what a redeem leaves alone, the bound on open offers, and that a link stays provisional.

use crate::sentences::{level, offer, terms, vault, withdraw};
use core_checkin::{Author, Mode, ModeRow, Subject, Whom, mode_row_id};
use core_gate::core_body::part_b::checkin::{self, ModeChange};
use core_pack_api::base::register::{Name};
use core_pack_api::decls::grant::{Reach};
use pack_vault_federation::forms::{OfferArgs};
use pack_vault_federation::{verbs};
use proofs_host::{Vault, refused};

/// A place keeps 64 open offers at most: the next is refused with the word that names the ceiling and the way
/// out, and after one withdrawal it is taken.
#[test]
fn a_place_keeps_sixty_four_open_offers_and_the_next_is_refused_until_one_is_withdrawn() {
    let mut vault = vault();
    let first = offer(&mut vault, &terms("opening-0"));
    for n in 1..64 {
        offer(&mut vault, &terms(&format!("opening-{n}")));
    }
    let over = refused(vault.owner_answer(verbs::OFFER_MAKE, &OfferArgs { terms: terms("opening-64") }, level()));
    assert_eq!(over.word.as_str(), "fed.too_many_open_offers");
    assert!(!offer(&mut vault, &terms("opening-7")).changed, "terms that stand open are answered, not counted again");
    withdraw(&mut vault, first.offer);
    assert!(offer(&mut vault, &terms("opening-64")).changed, "one withdrawn, the next is kept");
}

/// The Owner's row of the mode of a class, for everyone, at the vault.
pub(crate) fn mode_of_class(vault: &mut Vault, class: Name, mode: Mode) {
    let (about, whom, author) = (Subject::Class(class), Whom::Everyone, Author::PolicyHolder(vault.owner_person()));
    let row = ModeRow { id: mode_row_id(&about, &Reach::Vault, &whom, &author), about, at: Reach::Vault, whom, mode, author };
    let written = vault.owner_answer(checkin::WRITE_MODE_ROW, &ModeChange::Put(row), level());
    vault.done_or_confirmed(written, &checkin::WRITE_MODE_ROW);
}
