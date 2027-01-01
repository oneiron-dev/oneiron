use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{GuestPower, PactParty, PactShare, PactTerms};
use core_pack_api::rows::scope::Place;
use pack_vault_federation::{body, declaration};
use proofs_host::{Build, Vault};

pub fn vault() -> Vault {
    let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
    v.install(&declaration());
    v
}

pub fn terms(place: Place, opening: Id) -> PactTerms {
    let party = |label: &[u8]| PactParty {
        vault: Id::of(
            Purpose::new("fed.opening_test"),
            &[label, &0u32.to_le_bytes()],
        ),
        key: vec![],
    };
    let share = PactShare {
        place,
        powers: [GuestPower::Read].into(),
    };
    PactTerms::new(
        opening,
        1,
        (party(b"near"), [share].into()),
        (party(b"far"), Default::default()),
    )
}
