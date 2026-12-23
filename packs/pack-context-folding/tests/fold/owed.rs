//! What every pack owes (the guide, part 6), proved on the run's ledger rows.

use crate::set_up::{elsewhere, holding, log, run, vault};
use pack_context_folding::{kinds, verbs};

const NOTE: &str = "fold the heirloom tomato planning";

/// The brief's rows give `fold.write` and `fold.compact` the loss "money leaving" (the writer's nested model call)
/// and `fold.write` the undo OneWay. Both stay out, each for the reason this test pins (the order's piece H):
/// a money loss needs a quote and a payer, and the nested call's money is the hub's (the chief, 02:28); and a work
/// entry that declares itself one-way is never tried with no ask (measured: every try ends gate.work_entry_guarded).
#[test]
fn the_writers_money_is_the_hubs_so_no_loss_is_declared_and_fold_write_stays_undo_unstated() {
    use core_pack_api::decls::setting::Loss;
    use core_pack_api::{Access, Undo};
    let declared = pack_context_folding::declaration();
    let verb = |name: &core_pack_api::base::register::Name| declared.verbs.iter().find(|verb| &verb.name == name).expect("declared").clone();
    for name in [verbs::WRITE, verbs::COMPACT] {
        assert!(verb(&name).losses.is_empty(), "{name} declares no loss");
        let mut with_money = declared.clone();
        with_money.verbs.iter_mut().filter(|verb| verb.name == name).for_each(|verb| verb.losses = vec![Loss::MoneyLeaving]);
        let refused = core_pack::validate::validate(&with_money).expect_err("a money loss with no quote and no payer");
        assert_eq!(refused.word.as_str(), "pack.money_without_quote", "{refused}");
    }
    assert!(matches!(verb(&verbs::WRITE).access, Access::Write { undo: Undo::Unstated, .. }), "fold.write stays Unstated while a one-way work is never tried");
}

/// (the second reading's MED, the half of the outside reading's HIGH 2) `fold.idle.note` and `fold.packet.put` take a
/// run id from the caller and are in the member's preset: a member at a shared place names the Owner's parked run. Its
/// note that the run came back (which would disarm the Owner's idle check) and its second park (which would move the
/// deadline) are refused `fold.not_your_run`, and the Owner's wait row is the same, byte for byte; its packet for the
/// Owner's run is refused and no packet is written. Run red: both notes were taken and the packet stored.
#[test]
fn a_member_who_names_the_owners_run_in_an_idle_note_or_a_packet_is_refused_and_the_owners_wait_row_is_unchanged() {
    use pack_context_folding::forms::{IdleNoteArgs, IdleNoted, PacketArgs};
    let mut vault = vault();
    let turns = log(&mut vault, &["read the seed catalogue", "console of the soil test"], elsewhere());
    let expires = vault.now() + 300_000;
    let idle = |parked: bool, cache_expires_ms: u64| IdleNoteArgs { run: run(), parked, class: "user".into(), session: "connected".into(), cache_expires_ms };
    let parked: IdleNoted = vault.owner(verbs::IDLE_NOTE, &idle(true, expires), elsewhere());
    assert!(parked.armed_for_ms.is_some(), "the Owner's run parked with a deadline");
    let wait_rows = |vault: &mut proofs_host::Vault| {
        let rows: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::WAIT && key.key != b"estimates").map(|(key, row)| (key, row.to_stored())).collect();
        vault.reopen();
        rows
    };
    let before = wait_rows(&mut vault);
    assert_eq!(before.len(), 1, "the Owner's one wait row");
    // Turn off the shipped `fold.power.{idle.note,packet.put}` defaults on `member` so this test
    // exercises a member holding only the ordinary powers at the shared place.
    for verb in [verbs::IDLE_NOTE, verbs::PACKET_PUT] {
        vault.set_role_power(
            &verb,
            core_pack_api::decls::grant::roles::MEMBER,
            proofs_host::Reach::Vault,
            false,
        );
    }
    let member = vault.let_in("member-one", Some(elsewhere()));
    let came_back = vault.call_as(
        &member.key,
        verbs::IDLE_NOTE,
        &idle(false, expires),
        elsewhere(),
    );
    vault.deny_held_power(came_back, &verbs::IDLE_NOTE);
    let moved = proofs_host::refused(vault.call_as(
        &member.key,
        verbs::IDLE_NOTE,
        &idle(true, expires + 600_000),
        elsewhere(),
    ));
    assert_eq!(
        moved.word.as_str(),
        "checkin.opening_asked_too_soon",
        "repeated idle.note after denial is refused during cooldown: {moved}"
    );
    assert_eq!(wait_rows(&mut vault), before, "the Owner's wait row is unchanged: not returned, its deadline not moved");
    let text = "keep the order of the heirloom seed trays";
    let packet_args = PacketArgs {
        run: run(),
        text: text.into(),
        read: turns,
    };
    let packet = vault.call_as(&member.key, verbs::PACKET_PUT, &packet_args, elsewhere());
    vault.deny_held_power(packet, &verbs::PACKET_PUT);
    assert!(holding(&mut vault, text.as_bytes()).is_empty(), "no packet was written");
}
