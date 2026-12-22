//! One connected account is ONE source, with a level of its own at its own row (`<pack>.source.level`). What a pull of
//! it, an absence at it or a push to it states names that row, whether the Owner admitted the account or not; a file
//! handed in and a revision of an event a person wrote name none. Neither the level nor the name admits anything:
//! only the import Setting does.

#[allow(dead_code)]
#[path = "calendar/set_up.rs"]
mod set_up;
#[path = "calendar/wire_filler.rs"]
mod wire_filler;

use core_gate::core_body::part_a::setting::{
    CLEAR_AT_ROW, READ_AT_ROW, RowSlot, RowSlotValue, SET_AT_ROW, ValueInForce,
};
use core_memory::{Held, lineage_held};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Sync, Value, ValueType};
use core_pack_api::rows::memory::{EntityId, claim_key};
use core_pack_api::rows::store::{RowKey, View};
use pack_calendar::forms::{
    AccountArgs, AccountRef, AccountSeen, EventRef, EventSeen, PushArgs, ReviewList, ReviewRef,
    SourceTextRow, StatusSaid,
};
use pack_calendar::{keys, kinds, verbs};
use pack_rented_machine_providers::gce;
use proofs_host::{Vault, done, refused};
use set_up::*;

const STANDARD: Value = Value::Name(Name::new("standard"));
const TRUSTED: Value = Value::Name(Name::new("trusted"));

#[test]
fn levels_are_normal_install_settings_only_at_the_packs_own_account() {
    for (decl, name, kind) in [
        (
            pack_calendar::declaration(),
            "calendar.source.level",
            kinds::ACCOUNT,
        ),
        (
            pack_mail::declaration(),
            "mail.source.level",
            pack_mail::kinds::ACCOUNT,
        ),
        (
            pack_linear::declaration(),
            "linear.source.level",
            pack_linear::kinds::ACCOUNT,
        ),
        (
            gce::declaration(),
            "rented.gce.source.level",
            gce::kinds::ACCOUNT,
        ),
    ] {
        core_pack::validate(&decl).expect("valid account declaration");
        let key = decl
            .keys
            .iter()
            .find(|k| k.name.as_str() == name)
            .expect(name);
        assert_eq!(key.value_type, ValueType::Name);
        assert_eq!(key.default, STANDARD);
        assert!(key.admits(PlaceKind::Row));
        assert_eq!(key.places, [PlaceKind::Row]);
        assert_eq!(key.row_kinds, [kind]);
        assert_eq!(key.rule, CompareRule::NotComparable);
        assert_eq!(key.sync, Sync::Install);
        assert_eq!(key.set_by, SetBy::Normal);
    }
}

fn slot(key: Name, account: Id) -> RowSlot {
    RowSlot {
        key,
        kind: kinds::ACCOUNT,
        row: RowKey::by_id(kinds::ACCOUNT, account),
        person: None,
    }
}

fn value(vault: &mut Vault, at: &RowSlot) -> Value {
    let read: ValueInForce = owner(vault, READ_AT_ROW, at);
    read.value
}

fn trust(vault: &mut Vault, at: &RowSlot) {
    let args = RowSlotValue {
        at: at.clone(),
        value: TRUSTED,
    };
    done(vault.owner_answer(SET_AT_ROW, &args, home()), &SET_AT_ROW);
    assert_eq!(value(vault, at), TRUSTED);
}

/// Every claim that `system`'s revision of the review stated names `account`'s row as its one direct source, or no row
/// at all. The pack's own row of that revision, the one that waits or the admitted one, says which claims those are; the
/// source is read from the lineage of each.
fn check_revision(vault: &mut Vault, system: &str, waits: bool, account: Option<&RowKey>) {
    let view = vault.host().gate().store_snapshot();
    let event = event_of(REVIEW_UID);
    let mut claims = Vec::new();
    for (key, row) in view.scan(&kinds::SOURCE_TEXT, &event.to_stored()) {
        let revision: SourceTextRow = row.read_in_form().expect("the row of a revision");
        if revision.system == system && key.ends_with(b"/waiting") == waits {
            claims.extend(revision.claims);
        }
    }
    assert!(!claims.is_empty(), "{system}, waiting {waits}: no claim");
    for claim in claims {
        let named = match lineage_held(&view, &claim_key(EntityId(event), claim)) {
            Held::Ground => Vec::new(),
            Held::Lineage(lineage) => lineage.written_from.into_iter().collect(),
            Held::Unreadable => panic!("the sources of a claim do not read"),
        };
        assert_eq!(
            named,
            Vec::from_iter(account.cloned()),
            "{system}, waiting {waits}"
        );
    }
}

#[test]
fn a_trusted_account_still_waits_and_its_claims_name_that_account() {
    let (mut vault, account) = opened_with_an_account();
    let level = slot(keys::SOURCE_LEVEL, account);
    let admission = slot(keys::IMPORT_SETTLES, account);
    assert_eq!(value(&mut vault, &level), STANDARD);
    assert_eq!(value(&mut vault, &admission), Value::Bool(false));
    trust(&mut vault, &level);
    assert_eq!(value(&mut vault, &admission), Value::Bool(false));

    far_holds(&mut vault, false, &[REVIEW_UID]);
    let pulled = pull(&mut vault, account);
    assert_eq!((pulled.import.landed, pulled.import.proposed), (1, 1));
    vault.ticks(8);
    let review: ReviewList = owner(
        &mut vault,
        verbs::REVIEW_LIST,
        &ReviewRef {
            system: TEAM.into(),
        },
    );
    assert_eq!(review.events, [event_of(REVIEW_UID)]);
    let member = vault.let_in("a member of the place", Some(home()));
    let asked = EventRef {
        event: event_of(REVIEW_UID),
    };
    let seen: EventSeen = vault.done_by(Some(member.key), verbs::READ, &asked, home());
    assert!(seen.proposed && !seen.passports[0].admitted);
    assert_eq!(
        seen,
        read(&mut vault, asked.event),
        "a member reads what the Owner reads"
    );
    check_revision(&mut vault, TEAM, true, Some(&level.row));
    done(
        vault.owner_answer(CLEAR_AT_ROW, &level, home()),
        &CLEAR_AT_ROW,
    );
    assert_eq!(value(&mut vault, &level), STANDARD);
    assert_eq!(value(&mut vault, &admission), Value::Bool(false));
}

#[test]
fn the_slot_follows_the_account_across_reattach_but_not_to_another_account_or_reader() {
    let (mut vault, first) = opened_with_an_account();
    let second: AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &synced_account());
    let level = slot(keys::SOURCE_LEVEL, second.account);
    trust(&mut vault, &level);
    assert_eq!(
        value(&mut vault, &slot(keys::SOURCE_LEVEL, first)),
        STANDARD
    );
    let detached: AccountSeen = owner(
        &mut vault,
        verbs::ACCOUNT_DETACH,
        &AccountRef {
            account: second.account,
        },
    );
    assert!(!detached.attached);
    let again: AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &synced_account());
    assert_eq!(again.account, second.account);
    assert_eq!(value(&mut vault, &level), TRUSTED);

    let other = vault.let_in("member elsewhere", Some(elsewhere()));
    let hidden = vault.call_as(&other.key, READ_AT_ROW, &level, elsewhere());
    assert_eq!(refused(hidden).word.as_str(), "setting.no_row_there");
}

#[test]
fn admission_still_settles_the_pull_but_not_a_file_on_the_same_uid() {
    let (mut vault, account) = opened_with_an_account();
    admit(&mut vault, account);
    let level = slot(keys::SOURCE_LEVEL, account);
    assert_eq!(value(&mut vault, &level), STANDARD);
    far_holds(&mut vault, false, &[REVIEW_UID]);
    assert_eq!(pull_settled(&mut vault, account).import.landed, 1);
    assert!(!read(&mut vault, event_of(REVIEW_UID)).proposed);
    let file = resource(
        REVIEW_UID,
        "file copy",
        "20260312T090000Z",
        "20260312T100000Z",
    );
    assert_eq!(import(&mut vault, file, false).proposed, 1);
    check_revision(&mut vault, TEAM, false, Some(&level.row));
    check_revision(&mut vault, FILE, true, None);
}

#[test]
fn an_admitted_account_does_not_speak_over_a_person() {
    let (mut vault, account) = opened_with_an_account();
    let event = put(
        &mut vault,
        &timed(
            REVIEW_UID,
            "by hand",
            clock(2026, 3, 12, 9, 0),
            clock(2026, 3, 12, 10, 0),
        ),
    );
    admit(&mut vault, account);
    far_holds(&mut vault, false, &[REVIEW_UID]);
    assert_eq!(pull_settled(&mut vault, account).import.proposed, 1);
    let seen = read(&mut vault, event.event);
    assert_eq!((seen.summary.as_str(), seen.proposed), ("by hand", true));
    check_revision(&mut vault, TEAM, true, None);
}

/// What an admitted pull settled stays settled when the Owner takes the admission back. What the account says next (here:
/// that it no longer carries the event) waits, and names the account as before. The erase of that row takes them all.
#[test]
fn an_admission_taken_back_leaves_what_it_settled_and_the_next_word_waits_naming_the_account() {
    let (mut vault, account) = opened_with_an_account();
    admit(&mut vault, account);
    far_holds(&mut vault, false, &[REVIEW_UID]);
    assert_eq!(pull_settled(&mut vault, account).import.landed, 1);

    let admission = slot(keys::IMPORT_SETTLES, account);
    let taken_back = vault.owner_answer(CLEAR_AT_ROW, &admission, home());
    vault.done_or_confirmed(taken_back, &CLEAR_AT_ROW);
    assert_eq!(value(&mut vault, &admission), Value::Bool(false));
    far_holds(&mut vault, false, &[]);
    assert_eq!(pull_settled(&mut vault, account).import.cancelled, 1);

    let seen = read(&mut vault, event_of(REVIEW_UID));
    assert_eq!((seen.status, seen.proposed), (StatusSaid::Confirmed, true));
    for waits in [false, true] {
        check_revision(&mut vault, TEAM, waits, Some(&admission.row));
    }
    assert_eq!(occurrences(&mut vault, BERLIN).items.len(), 1);
    vault.erase(&admission.row, home());
    assert!(occurrences(&mut vault, BERLIN).items.is_empty());
}

/// A push's look-up finds the pack's own text at the service: the passport it states is that account's word.
#[test]
fn the_passport_of_a_push_names_the_account_it_went_to_while_admission_is_off() {
    let (mut vault, _) = opened_with_an_account();
    let both_ways = AccountArgs {
        read_only: false,
        ..synced_account()
    };
    let attached: AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &both_ways);
    let (start, end) = (clock(2026, 3, 12, 9, 0), clock(2026, 3, 12, 10, 0));
    let event = put(&mut vault, &timed(REVIEW_UID, "by hand", start, end)).event;
    let args = PushArgs {
        event,
        account: attached.account,
        version: read(&mut vault, event).version,
        destination_revision: None,
    };
    let pushed = vault.owner_answer(verbs::PUSH, &args, home());
    vault.done_or_confirmed(pushed, &verbs::PUSH);
    vault.ticks(8);
    vault.tick_after(901_000);

    let seen = read(&mut vault, event);
    assert_eq!(seen.passports.len(), 1);
    assert!(seen.passports[0].outbound && !seen.passports[0].admitted);
    let account = RowKey::by_id(kinds::ACCOUNT, attached.account);
    check_revision(&mut vault, SYNCED, true, Some(&account));
}
