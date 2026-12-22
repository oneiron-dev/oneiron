//! A pack that hears a row asks for it AT THE ROW'S PLACE (the packs' needs C-9 and TASK-FILL-PLACE), from a
//! pack's seat: `shelfreader` hears the library's shelves, calls the library's read of the shelf and a platform's
//! fill at the shelf's place, and keeps what each answered. Install, call, tick; a rooted vault.

use super::library::{self, BareArgs, LOAN_DAYS_DEFAULT, verbs};
use super::memory_from_a_body::elsewhere;
use super::platform_filler::{Encodes, filler, table_encoded};
use super::shelf_reader::{self, FILLER, HEARD, KIND_KEPT, Kept, RELAY, Relay};
use super::{home, platforms, vault_place};
use core_gate::types::ReceiptEnd;
use core_grant::fold::TakeBack;
use core_grant::{GrantId, Reach};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{HolderKind, powers};
use core_pack_api::rows::scope::Place;
use proofs_host::{Build, Vault};

const OUTSIDE_THE_PLACE: Name = Name::new("gate.outside_the_place");
const MISSING_POWER: Name = Name::new("grant.missing_power");
/// The platform the example names as its filler (`shelf_reader::FILLER`).
const PLATFORM: &str = "platform-a";

fn vault() -> Vault {
    let (platform, platform_body) = filler(PLATFORM, Encodes::Counting);
    let packs = [library::declaration(), platforms::declaration(), platform.clone(), shelf_reader::declaration()];
    let build = Build::default().with_pack(library::declaration(), library::body()).with_pack(platforms::declaration(), platforms::body());
    let mut vault = Vault::open(build.with_pack(platform, platform_body).with_pack(shelf_reader::declaration(), shelf_reader::body(elsewhere())));
    for pack in &packs {
        vault.install(pack);
    }
    vault
}

fn shelf(vault: &mut Vault, key: &[u8], place: Place) {
    let () = vault.owner(verbs::PUT_SHELF, &BareArgs { key: key.to_vec(), note: "books".into() }, place);
}

/// What the pack kept, by the shelf's key, with the place of the kept row; and the places of the platform's rows.
fn kept(vault: &mut Vault) -> (Vec<(Vec<u8>, Place, Kept)>, Vec<Place>) {
    let rows = vault.stored_rows();
    vault.reopen();
    let counted = rows.iter().filter(|(key, _)| key.table == table_encoded(PLATFORM)).map(|(_, row)| row.place).collect();
    (rows.into_iter().filter(|(key, _)| key.table == KIND_KEPT).map(|(key, row)| (key.key, row.place, row.read::<Kept>().expect("a kept row reads"))).collect(), counted)
}
