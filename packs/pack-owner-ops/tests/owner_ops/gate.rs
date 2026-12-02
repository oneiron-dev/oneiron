//! The sentences of the pack's gate, one test each where the core as it stands proves the sentence or a half of it.
//! Sentence 2 (the skills found by the find verb of the pack `skills`) has no test: `skills` is not in this
//! workspace, and no door serves a pack's declared file to another pack yet (NOTES.md).

use super::{entry, files_on_disk, install_answer, own_rows, pinned_declaration, vault_place};
use core_gate::core_body::part_a::pack::{self as pack_verbs, CatalogueAnswer, VerbListed};
use core_gate::core_body::part_a::setting as setting_verbs;
use core_gate::core_body::part_b::grant::{self as grant_verbs, Shown};
use core_gate::core_body::part_b::line::{self as line_verbs, LineArgs, LineSeen};
use core_gate::types::CallAnswer;
use core_grant::fold::Give;
use core_grant::{Grant, GrantKind, GrantState, Reach};
use core_line::{KEY_CAP, LineRow};
use core_pack::PackState;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::setting::Value;
use core_setting::{ChangeOf, ChangeRow, Direction, TABLE_CHANGE};
use pack_owner_ops::{PACK, declaration, skills};
use proofs_host::{Build, Unit, UnitClass, Vault, done, refused, setting_key_power};

/// The Grants that stand for `holder`, as `grant.show` gives them to the Owner.
fn standing_of(vault: &mut Vault, holder: Holder) -> Vec<Grant> {
    let shown: Shown = vault.owner(grant_verbs::SHOW, &(), vault_place());
    shown.grants.into_iter().filter(|(grant, state)| grant.holder == holder && *state == GrantState::Standing).map(|(grant, _)| grant).collect()
}

/// The entries of the vault's list of changes for the Setting `line.cap`, read from the closed store; the vault is
/// open again after it.
fn cap_changes(vault: &mut Vault) -> Vec<ChangeRow> {
    let rows = vault.stored_rows();
    vault.reopen();
    let entries = rows.into_iter().filter(|(key, _)| key.table == TABLE_CHANGE).map(|(_, row)| row.read_in_form::<ChangeRow>().expect("an entry of the list of changes"));
    entries.filter(|entry| entry.key == KEY_CAP).collect()
}

/// Sentence 1, with the last clause of sentence 6. The pack installs with no body: its files are in the catalogue,
/// pinned by hash; the install writes no row, declares no verb, asks for no power and arms nothing; and the pack
/// holds no row that remains after the Owner removes it.
#[test]
fn the_pack_installs_with_no_body_its_files_pinned_by_hash_and_it_writes_no_row_declares_no_verb_asks_no_power_arms_nothing() {
    let mut vault = Vault::open(Build::default());
    let (installed, receipt) = install_answer(&mut vault);
    assert_eq!(installed.row.as_ref().map(|row| row.state), Some(PackState::Active), "in force at once: no code, no candidate");
    assert!(installed.give_asked.is_empty(), "the install asks for no power: {:?}", installed.give_asked);
    assert!(!receipt.changed.is_empty(), "the install's receipt names what it put");
    assert!(receipt.changed.iter().all(|key| !key.table.is_under(&PACK)), "no row of the pack's: {:?}", receipt.changed);
    let after = vault.ticks(4);
    assert!(after.iter().all(|r| !r.verb.is_under(&PACK)), "nothing of the pack runs or is armed: {after:?}");
    assert!(vault.open_asks().is_empty(), "no ask of the Owner is opened");
    let verbs: Vec<VerbListed> = vault.owner(pack_verbs::LIST_VERBS, &pack_verbs::Nothing, vault_place());
    assert!(!verbs.is_empty() && verbs.iter().all(|verb| verb.owner != PACK), "the core's verbs are listed and none is the pack's");
    let in_force = entry(&mut vault);
    assert_eq!(in_force.pin_in_force.map(|pin| pin.hash), Some(declaration().content_hash()), "pinned by the declaration's hash");
    let pinned = pinned_declaration(&mut vault);
    assert_eq!(pinned.files, files_on_disk(), "each declared file is pinned by the hash of its bytes in the crate");
    assert_eq!(pinned.files.len(), 1 + skills::ALL.len(), "PACK.md and one file per skill");
    assert_eq!(own_rows(&mut vault), Vec::<String>::new(), "no stored row is the pack's");
    let removed: CatalogueAnswer = vault.owner(core_pack::verbs::REMOVE, &PACK, vault_place());
    assert_eq!(removed.row.map(|row| row.state), Some(PackState::Removed));
    vault.ticks(4);
    assert_eq!(own_rows(&mut vault), Vec::<String>::new(), "no row of the pack's remains after its removal");
}

/// Sentence 3, the half the core proves today: "the Grant exists only after the Owner gives it through the core's
/// verb, and the agent alone cannot give it". The skill on delegation rests on it ("You give no Grant. The Owner
/// gives it with `grant.give`"). The note, and an agent that holds the skills, wait for `skills`.
#[test]
fn an_agent_alone_cannot_give_a_grant_and_the_grant_exists_only_after_the_owner_gives_it() {
    let mut vault = Vault::open(Build::default());
    vault.install(&declaration());
    let agent = vault.let_in_agent("advising agent", Some(vault_place()));
    let holder = Holder::person(vault.let_in("worker", None).person);
    let give = Give::new(holder, None, [powers::READ].into(), Reach::Vault, GrantKind::Ordinary);
    let answer = vault.call_as(&agent.key, grant_verbs::GIVE, &give, vault_place());
    assert!(matches!(answer, CallAnswer::Refused { .. }), "the agent's own give is refused: {answer:?}");
    assert_eq!(standing_of(&mut vault, holder), Vec::new(), "no Grant stands after the agent's try");
    vault.give(holder, None, &[powers::READ], Reach::Vault);
    let given = standing_of(&mut vault, holder);
    assert!(matches!(given.as_slice(), [grant] if grant.powers.contains(&powers::READ) && grant.reach == Reach::Vault), "the Owner's give makes the Grant, and `grant.show` reads it: {given:?}");
}

/// Sentence 4, the half the core proves today, and the rule the skill on guard rails states. A member's and an
/// agent's change of the risky `line.cap` is refused `setting.risky_needs_owner` though each holds the power to set
/// a Setting; the Owner's lands, and the receipt and the entry in the list of changes name him. Then the holder of
/// a Grant of the Owner's that names `line.cap` RAISES the cap and nobody is asked: "A Grant that names `line.cap`
/// lets its holder raise the cap" (PACK.md). The agent's proposal as a note waits for `skills`.
#[test]
fn a_change_of_the_risky_line_cap_is_refused_for_a_member_and_an_agent_and_lands_for_the_owner_and_for_the_holder_of_his_grant_that_names_it() {
    let mut vault = Vault::open(Build::default());
    vault.install(&declaration());
    let owner = Holder::person(vault.owner_person());
    let member = vault.let_in("member", Some(vault_place()));
    let agent = vault.let_in_agent("advising agent", Some(vault_place()));
    for who in [member, agent] {
        vault.give(Holder::person(who.person), None, &[setting_verbs::SET], Reach::Vault);
        let refusal = refused(vault.set_signed(Some(who.key), KEY_CAP, Value::Int(1_000)));
        assert_eq!(refusal.word, Name::new("setting.risky_needs_owner"), "{refusal:?}");
    }
    assert_eq!(cap_changes(&mut vault), Vec::new(), "a refused change leaves no entry in the list of changes");
    let (_, receipt) = done(vault.set_signed(None, KEY_CAP, Value::Int(100)), &setting_verbs::SET);
    assert_eq!(receipt.actor, owner, "the receipt names the Owner");
    assert!(receipt.changed.iter().any(|key| key.table == TABLE_CHANGE), "his commit writes the entry: {:?}", receipt.changed);
    let entries = cap_changes(&mut vault);
    assert!(matches!(entries.as_slice(), [ChangeRow { under: None, of: ChangeOf::Value { to: Some(Value::Int(100)), .. }, .. }]), "the one entry is the Owner's own change, under no Grant: {entries:?}");
    vault.give(Holder::person(member.person), None, &[setting_key_power(&KEY_CAP).expect("the power that names the key")], Reach::Vault);
    let asks = vault.open_asks().len();
    let raised = vault.set_signed(Some(member.key), KEY_CAP, Value::Int(1_000_000));
    assert!(matches!(raised, CallAnswer::Done { .. }), "the holder of the Grant that names the key raises the cap: {raised:?}");
    assert_eq!(vault.open_asks().len(), asks, "and nobody is asked");
    let entries = cap_changes(&mut vault);
    let loosened = entries.iter().find(|entry| matches!(&entry.of, ChangeOf::Value { to: Some(Value::Int(1_000_000)), direction: Direction::Loosens, .. }));
    assert!(loosened.is_some_and(|entry| entry.under.is_some()), "the list of changes names the Grant the loosening was made under: {entries:?}");
    // The words that state it: the skill and PACK.md say what was just proved, not that relaxing takes the Owner.
    for (path, bytes) in [("PACK.md", pack_owner_ops::PACK_FILE.1), (skills::GUARD_RAILS.1, skills::GUARD_RAILS.2)] {
        let words = std::str::from_utf8(bytes).unwrap().split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(words.contains("by the holder of a Grant of his that names its key") && words.contains("only for someone who may relax it"), "{path} states the rule");
    }
}

/// Sentence 5, the half the core proves today: after a close, a reopen and a tick the Grant the Owner gave reads
/// back unchanged. The note waits for `skills`.
#[test]
fn after_a_close_a_reopen_and_a_tick_the_grant_the_owner_gave_reads_back_unchanged() {
    let mut vault = Vault::open(Build::default());
    vault.install(&declaration());
    let holder = Holder::person(vault.let_in("worker", None).person);
    vault.give(holder, None, &[powers::READ], Reach::Vault);
    let before = standing_of(&mut vault, holder);
    assert_eq!(before.len(), 1, "the Grant the Owner gave stands: {before:?}");
    vault.close();
    vault.reopen();
    vault.ticks(4);
    assert_eq!(standing_of(&mut vault, holder), before, "the Grant reads back unchanged");
}

/// What the skills on cash runway and on authority say a verb does NOT show, held by the forms themselves. Each
/// pattern names every field: a pace on a line or a use on a Grant added to the core stops this test compiling, and
/// the skills' words ("A line shows no pace", "The list does not say whether a power was ever used") are read again.
#[test]
fn a_line_read_shows_what_is_held_and_spent_of_one_line_and_no_pace_and_a_grant_shown_carries_no_use() {
    let mut vault = Vault::open(Build::default());
    let owner = vault.owner_person();
    let line = vault.open_line_with_cap(owner, Unit::new(UnitClass::Credit, Name::new("proofs.credit")), vault_place(), 100);
    let LineSeen { line: LineRow { line: read, payer: _, unit: _, place: _, issuer: _, generation: _ }, held, spent } = vault.owner(line_verbs::READ, &LineArgs { line }, vault_place());
    assert_eq!((read, held, spent), (line, 0, 0), "the one line named, with what is held and spent");
    let shown: Shown = vault.owner(grant_verbs::SHOW, &(), vault_place());
    let (Grant { id: _, holder: _, role: _, powers: _, reach: _, giver: _, parent: _, kind: _, line_maxima: _, narrowings: _ }, state) = shown.grants.into_iter().next().expect("the Owner's own Grant is shown");
    assert_eq!(state, GrantState::Standing);
}
