use crate::set_up::{elsewhere, log, run, vault};
use pack_context_folding::{kinds, verbs};

#[test]
fn the_writers_money_is_the_hubs_so_no_loss_is_declared_and_fold_write_stays_undo_unstated() {
    use core_pack_api::decls::setting::Loss;
    use core_pack_api::{Access, Undo};
    let declared = pack_context_folding::declaration();
    for name in [verbs::WRITE, verbs::COMPACT] {
        let mut with_money = declared.clone();
        let verb = with_money.verbs.iter_mut().find(|v| v.name == name).unwrap();
        assert!(verb.losses.is_empty());
        if name == verbs::WRITE {
            assert!(matches!(verb.access, Access::Write { undo: Undo::Unstated, .. }));
        }
        verb.losses = vec![Loss::MoneyLeaving];
        let refused = core_pack::validate::validate(&with_money).expect_err("a money loss with no quote and no payer");
        assert_eq!(refused.word.as_str(), "pack.money_without_quote", "{refused}");
    }
}

#[test]
fn a_member_who_names_the_owners_run_in_an_idle_note_or_a_packet_is_refused_and_the_owners_wait_row_is_unchanged() {
    use pack_context_folding::forms::{IdleNoteArgs, IdleNoted, PacketArgs};
    let mut vault = vault();
    let turns = log(&mut vault, &["read the seed catalogue", "console of the soil test"], elsewhere());
    let expires = vault.now() + 300_000;
    let idle = |parked: bool, cache_expires_ms: u64| IdleNoteArgs { run: run(), parked, class: "user".into(), session: "connected".into(), cache_expires_ms, fence_generation: None };
    let parked: IdleNoted = vault.owner(verbs::IDLE_NOTE, &idle(true, expires), elsewhere());
    assert!(parked.armed_for_ms.is_some(), "the Owner's run parked with a deadline");
    let wait_rows = |vault: &mut proofs_host::Vault| {
        vault.rows_and_reopen().into_iter()
            .filter(|(key, _)| key.table == kinds::WAIT && key.key != b"estimates")
            .map(|(key, row)| (key, row.to_stored()))
            .collect::<Vec<_>>()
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
        fence_generation: None,
    };
    let packet = vault.call_as(&member.key, verbs::PACKET_PUT, &packet_args, elsewhere());
    vault.deny_held_power(packet, &verbs::PACKET_PUT);
    assert!(vault.tables_holding(text.as_bytes()).is_empty(), "no packet was written");
}
