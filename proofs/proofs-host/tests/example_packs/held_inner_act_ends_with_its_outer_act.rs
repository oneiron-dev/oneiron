//! A held inner act ends with its outer act (the packs' need SUM-HELD-ORPHAN: money left for an act nobody waited
//! for). A body whose inner call is held for an ask, that does NOT wait on it and ends REFUSED, leaves no held act
//! and no ask behind: the Owner's later yes runs nothing. A body that ends DONE left the held act to the Owner on
//! purpose, and it stands. Through the base host in a rooted vault: install, call, the Owner's answers, ticks.

use super::home;
use super::platform_filler::{Encodes, filler, table_encoded};
use super::platforms::{self, Choice, Sent, Text, verbs};
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::base::register::Name;
use proofs_host::{Build, LetIn, Vault};

/// A rooted vault with the pack that offers the port and one platform whose entry is a SEND: a member's call of
/// it is held for the Owner. Bea chose it.
fn vault() -> (Vault, LetIn) {
    let (platform, body) = filler("platform-a", Encodes::Sending);
    let build = Build::default().with_pack(platforms::declaration(), platforms::body()).with_pack(platform.clone(), body);
    let mut vault = Vault::open(build);
    for declaration in [platforms::declaration(), platform] {
        vault.install(&declaration);
    }
    let bea = vault.let_in("Bea", Some(home()));
    let _: Choice = vault.done_by(Some(bea.key), verbs::CHOOSE, &Choice { platform: Name::new("platform-a") }, home());
    (vault, bea)
}

/// After the outer act ended: no ask is open, nothing of the request is kept, and a yes to whatever asks, with the
/// ticks after it, reaches no platform. The entry's one end is "dropped".
fn nothing_is_left_of_the_held_entry(vault: &mut Vault) {
    let kept: Vec<String> = vault.tables_holding(b"zebra-quartz").into_iter().filter(|table| table.starts_with("gate.held")).collect();
    vault.reopen();
    assert_eq!(kept, Vec::<String>::new(), "the held entry's kept request is gone with its outer act");
    let asks = vault.open_asks();
    assert!(asks.is_empty(), "the ask of the held entry is withdrawn with its outer act: {asks:?}");
    let (after, _) = vault.confirm_every_open_ask();
    assert!(vault.rows_of::<u64>(&table_encoded("platform-a")).is_empty(), "the platform was not reached: nobody waited for it");
    assert!(after.iter().all(|receipt| receipt.verb != Name::new("platform-a.encode") || receipt.end != ReceiptEnd::Applied), "no tick applied the entry");
}
