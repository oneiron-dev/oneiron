//! The sentences of the gate (the brief, section 6) that pass on the core as it stands, each named as its sentence,
//! and what every pack owes (the guide, part 6). Every Setting is set with the core's own verb, every row written
//! through a verb; no Grant is given and no hold lifted by hand.

use crate::mail::{KEPT, Mailbox, Vault, done, home, refused};
use core_gate::core_body::part_a::setting::{self as setting_verbs, ValueInForce};
use core_gate::types::CallAnswer;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::store::RowKey;
use core_secret::broker::Placement;
use pack_egress_policy::forms::{HelpReadArgs, HelpRow, JudgeArgs, Tier, Verdict};
use pack_egress_policy::{body, declaration, keys, kinds, verbs, words};
use proofs_host::Build;

const SET: core_pack_api::base::register::Name = core_pack_api::base::register::Name::new("setting.set");

/// Mail and egress installed by the Owner with the core's verb, and a mail account connected.
fn with_egress_beside_mail() -> Vault {
    let mut vault = Vault::open_beside(Mailbox::with(&[]), Build::default().with_pack(declaration(), body()));
    vault.install();
    vault.vault_mut().install(&declaration());
    vault.connect(Placement::BearerHeader, KEPT);
    vault
}

fn entry(fields: &[(&str, &str)]) -> Value {
    Value::Map(fields.iter().map(|(k, v)| (k.to_string(), Value::Text(v.to_string()))).collect())
}

fn judge(vault: &mut Vault, text: &str, about: Option<RowKey>) -> Verdict {
    vault.owner(verbs::JUDGE, &JudgeArgs { text: text.into(), about }, home())
}

/// The rows of `egress.help` as stored; the scan closes the vault, which is opened again.
fn help_rows(vault: &mut Vault) -> Vec<HelpRow> {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::HELP).map(|(_, row)| row.read_in_form::<HelpRow>().expect("the stored form")).collect();
    vault.reopen();
    rows
}

/// Sentence 1, as far as it can be proved before G33: with no rule in force the send is counted once at the service and
/// no receipt shows a call of the typed decision. That the hook was ASKED is proved by the doors' test below (a rule
/// that delivers leaves its note on the act); that a send which matches no rule leaves is NOT PASSED with G33.
#[test]
fn with_no_rule_in_force_a_send_of_mail_is_counted_once_at_the_service_and_no_receipt_shows_a_call_of_the_typed_decision() {
    let mut vault = with_egress_beside_mail();
    let draft = vault.draft(None, None, "bob@example.org", "Sunday", "Until Sunday at the weir.");
    assert!(matches!(vault.send(None, &draft), CallAnswer::Done { .. }), "the Owner's own send is journalled");
    vault.ticks(6);
    assert_eq!(vault.sends_seen(), 1, "counted at the service: the send went out once");
    assert!(!vault.tables_holding(b"mail.message.send").is_empty(), "the scan sees the receipts of the send");
    assert!(vault.tables_holding(b"checkin.decide").is_empty(), "no receipt shows a call of the typed decision");
    // TURNED ROUND by the core's landing 22 (a hook reads its own pack's Settings): the note that said the hook was not
    // handed the keys of egress, in words found nowhere else, stood on the act's measurement row until then and now
    // stands on no row; with no rule in force the hook adds nothing.
    assert!(vault.tables_holding(b"the hook was not handed the keys of egress").is_empty(), "the hook was handed its own keys");
    assert!(vault.tables_holding(b"the hook was not run").is_empty());
}

/// The doors of the hook through the real `mail.message.send`, each counted at the stand-in mail service (the lead's
/// ruling on G33, the chief's ruling A): nothing in force, the send leaves once with no note; a rule that delivers when
/// not judged, the send leaves once AND the note that names the rule stands on the act (the proof that the hook was
/// asked); a `decide` pattern that stops, writes again or routes to help, no send and the refusal names the pattern and
/// its key; a rule that holds when not judged, no send and the refusal names the rule and its key (never
/// `gate.not_built`); a `decide` warning, one send and its note; a warning beside a rule that holds, no send; a send
/// outside `egress.reach`, one send though an entry does not read.
#[test]
fn the_hook_lets_a_send_go_with_nothing_in_force_notes_a_warning_or_a_delivering_rule_and_refuses_on_any_other_decide_pattern_or_a_holding_rule() {
    let mut vault = with_egress_beside_mail();
    let send = |vault: &mut Vault, subject: &str| {
        let draft = vault.draft(None, None, "bob@example.org", subject, "Until Sunday at the weir.");
        let answer = vault.send(None, &draft);
        vault.ticks(6);
        answer
    };
    assert!(matches!(send(&mut vault, "one"), CallAnswer::Done { .. }));
    assert_eq!(vault.sends_seen(), 1, "nothing in force: the send left once");
    // The note's own form (the word alone stands in the pack's declaration row).
    assert!(vault.tables_holding(b"egress.not_judged; not judged:").is_empty(), "and no note");
    vault.reopen();
    let deliver = entry(&[("name", "outbound-review"), ("rule", "Nothing about the weir leaves."), ("action", "stop")]);
    done(vault.set(None, keys::RULES, Value::List(vec![deliver])), &SET);
    assert!(matches!(send(&mut vault, "two"), CallAnswer::Done { .. }));
    assert_eq!(vault.sends_seen(), 2, "a rule that delivers when not judged: the send left once");
    let noted = vault.tables_holding(b"egress.not_judged; not judged: outbound-review");
    assert!(!noted.is_empty(), "the hook was asked: its note names the rule on the act");
    vault.reopen();
    done(vault.set(None, keys::RULES, Value::List(Vec::new())), &SET);
    let stop = entry(&[("name", "card-number"), ("expression", r"\b4[0-9]{15}\b"), ("action", "stop"), ("role", "decide")]);
    done(vault.set(None, keys::PATTERNS, Value::List(vec![stop])), &SET);
    let refusal = refused(send(&mut vault, "three"));
    assert_eq!(vault.sends_seen(), 2, "a decide pattern that stops is in force: no send");
    assert_eq!(refusal.word.as_str(), "gate.skipped_by_hook", "{refusal:?}");
    assert!(refusal.why.contains("card-number") && refusal.why.contains(keys::PATTERNS.as_str()) && refusal.why.contains("not handed to the pack"), "{refusal:?}");
    done(vault.set(None, keys::PATTERNS, Value::List(Vec::new())), &SET);
    let hold = entry(&[("name", "no-weir-plans"), ("rule", "Nothing about the weir leaves."), ("action", "stop"), ("when_not_judged", "hold")]);
    done(vault.set(None, keys::RULES, Value::List(vec![hold.clone()])), &SET);
    let refusal = refused(send(&mut vault, "four"));
    assert_eq!(vault.sends_seen(), 2, "a rule that holds when not judged: no send");
    assert_eq!(refusal.word.as_str(), "gate.skipped_by_hook", "never gate.not_built: {refusal:?}");
    assert!(refusal.why.contains("no-weir-plans") && refusal.why.contains(keys::RULES.as_str()), "{refusal:?}");
    // The chief's ruling A: a `decide` pattern that writes again or routes to help keeps every send back as a stop does
    // (the send is not judged, and the old code never delivered on either); a warning adds its note and the send goes.
    done(vault.set(None, keys::RULES, Value::List(Vec::new())), &SET);
    for (name, action) in [("rewrite-weir", "write_again"), ("concern-words", "route_to_help")] {
        let pattern = entry(&[("name", name), ("expression", "weir"), ("action", action), ("role", "decide")]);
        done(vault.set(None, keys::PATTERNS, Value::List(vec![pattern])), &SET);
        let refusal = refused(send(&mut vault, name));
        assert_eq!(vault.sends_seen(), 2, "a decide pattern of {action} is in force: no send");
        assert_eq!(refusal.word.as_str(), "gate.skipped_by_hook", "{refusal:?}");
        assert!(refusal.why.contains(name) && refusal.why.contains(keys::PATTERNS.as_str()) && refusal.why.contains("not handed to the pack"), "{refusal:?}");
    }
    let warn = entry(&[("name", "weir-mention"), ("expression", "weir"), ("action", "warn"), ("role", "decide")]);
    done(vault.set(None, keys::PATTERNS, Value::List(vec![warn])), &SET);
    assert!(matches!(send(&mut vault, "five"), CallAnswer::Done { .. }));
    assert_eq!(vault.sends_seen(), 3, "a decide pattern that warns: the send left once");
    assert!(!vault.tables_holding(b"egress.not_judged; not judged: weir-mention").is_empty(), "and its note names the pattern");
    vault.reopen();
    // On a send no pattern is a hit: a warning beside a rule that holds leaves the rule's hold standing.
    done(vault.set(None, keys::RULES, Value::List(vec![hold])), &SET);
    let refusal = refused(send(&mut vault, "six"));
    assert_eq!(vault.sends_seen(), 3, "a warning beside a rule that holds: no send");
    assert!(refusal.why.contains("no-weir-plans") && refusal.why.contains(keys::RULES.as_str()), "the rule is named: {refusal:?}");
    // `egress.on` and `egress.reach` are read first: a send outside the reach compiles no pattern and is not refused for
    // an entry that does not read.
    done(vault.set(None, keys::REACH, Value::List(vec![Value::Name(core_pack_api::decls::checkin::classes::LEGAL_SEND)])), &SET);
    let unreadable = entry(&[("name", "broken"), ("expression", "("), ("action", "stop"), ("role", "decide")]);
    done(vault.set(None, keys::PATTERNS, Value::List(vec![unreadable])), &SET);
    assert!(matches!(send(&mut vault, "seven"), CallAnswer::Done { .. }), "outside the reach the send is not refused");
    assert_eq!(vault.sends_seen(), 4, "outside the reach: the send left once");
}

/// The hook names `channels.send` exactly while no pack declares it: the install is taken and its answer names what
/// waits (shared core page 13, lines 4 and 6); the send of mail, which is installed, does not wait.
#[test]
fn the_install_beside_mail_alone_is_taken_and_names_the_send_of_channels_as_waiting_for_its_pack() {
    let mut vault = Vault::open_beside(Mailbox::with(&[]), Build::default().with_pack(declaration(), body()));
    vault.install();
    let frame = core_pack_api::ActInput { args: declaration().encode(), ..core_pack_api::ActInput::default() };
    let installed = vault.vault_mut().owner_frame(core_pack::verbs::INSTALL, frame, core_vault::log::log_place());
    let answer: core_gate::core_body::part_a::pack::CatalogueAnswer = proofs_host::decode(&done(installed, &core_pack::verbs::INSTALL).0);
    let waits: Vec<(String, String)> = answer.waits.iter().map(|w| (w.name.to_string(), w.by.to_string())).collect();
    assert!(waits.contains(&("channels.send".to_string(), "egress.before_send".to_string())), "{waits:?}");
    assert!(!waits.iter().any(|(name, _)| name == "mail.message.send"), "mail is installed: its send does not wait: {waits:?}");
}

/// The second door of `egress.help` AS IT STANDS TODAY (a pin, to be turned round with need EGRESS-CR-4): a pack that
/// asked the power of `egress.help.read` in its own Grant at its install (proofs-host's calling pack) calls it nested,
/// in an act of the Owner's, and the call is DONE but its view is given no row of `egress.help`: the kind is read by
/// `ReadersOfSources`, and the calling pack reads no mail draft. No reader rule gives a pack's table to the Owner and
/// the holders of its read verb's power while an erase of its source takes it.
#[test]
fn a_second_pack_that_asked_the_power_of_egress_help_read_is_answered_no_help_row_by_a_nested_call_today() {
    let (caller, caller_body) = proofs_host::calling_pack::calling(verbs::HELP_READ);
    let mut vault = Vault::open_beside(Mailbox::with(&[]), Build::default().with_pack(declaration(), body()).with_pack(caller.clone(), caller_body));
    vault.install();
    vault.vault_mut().install(&declaration());
    vault.vault_mut().install(&caller);
    vault.connect(Placement::BearerHeader, KEPT);
    let pattern = entry(&[("name", "concern-words"), ("expression", "cannot go on"), ("action", "route_to_help"), ("role", "decide")]);
    done(vault.set(None, keys::PATTERNS, Value::List(vec![pattern])), &SET);
    let draft = vault.draft(None, None, "bob@example.org", "Weir", "I feel I cannot go on");
    let about = record_key(RecordId(draft.draft));
    let v = judge(&mut vault, "I feel I cannot go on", Some(about.clone()));
    assert_eq!(v.word, words::ROUTE_TO_HELP);
    let by_owner: Vec<HelpRow> = vault.owner(verbs::HELP_READ, &HelpReadArgs { key: about }, home());
    assert_eq!(by_owner.len(), 1, "the Owner reads the row through the same verb");
    let called: proofs_host::calling_pack::Called = vault.owner(proofs_host::calling_pack::CALL, &HelpReadArgs { key: v.help.clone().expect("the row") }, home());
    assert_eq!(called.refused, None, "the nested call is judged and done: {called:?}");
    let rows: Vec<HelpRow> = proofs_host::decode(&called.done.expect("the nested read is done"));
    assert!(rows.is_empty(), "TODAY (EGRESS-CR-4): the nested act's view is given no row of egress.help: {rows:?}");
}

/// Sentence 8.
#[test]
fn a_member_cannot_empty_the_rules_set_the_guard_off_or_narrow_its_reach_and_an_owner_can_and_the_change_is_a_row_in_the_list_of_changes() {
    let mut vault = with_egress_beside_mail();
    let rule = entry(&[("name", "no-card-numbers"), ("rule", "No card number leaves the vault."), ("action", "stop")]);
    done(vault.set(None, keys::RULES, Value::List(vec![rule.clone()])), &SET);
    // A member who holds the power to set a Setting, and does change a normal key of this pack with it.
    let member = vault.vault_mut().let_in("bob", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), None, &[SET], core_grant::Reach::Vault);
    vault.always_ask_for_reversible_work_of(member.person);
    let member = member.key;
    // The member's power is real: a change of a normal key is admitted, and held for the Owner's yes by his row.
    assert!(matches!(vault.set(Some(member), keys::NAME_MAX_BYTES, Value::Int(80)), CallAnswer::Held { .. }));
    let tries = [
        (keys::RULES, Value::List(Vec::new())),
        (keys::ON, Value::Bool(false)),
        (keys::REACH, Value::List(vec![Value::Name(core_pack_api::decls::checkin::classes::LEGAL_SEND)])),
    ];
    for (key, value) in tries {
        let refusal = refused(vault.set(Some(member), key.clone(), value));
        assert_eq!(refusal.word.as_str(), "setting.risky_needs_owner", "{key}: {refusal:?}");
        assert!(refusal.why.contains(key.as_str()), "the refusal names the key: {refusal:?}");
    }
    // The agent whose send a rule holds: let in as an agent, with the power to set a Setting, refused on each key.
    let agent = vault.vault_mut().let_in_agent("helper", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(agent.person), None, &[SET], core_grant::Reach::Vault);
    let agent_tries = [
        (keys::RULES, Value::List(Vec::new())),
        (keys::PATTERNS, Value::List(Vec::new())),
        (keys::ON, Value::Bool(false)),
        (keys::REACH, Value::List(Vec::new())),
    ];
    for (key, value) in agent_tries {
        let refusal = refused(vault.set(Some(agent.key), key.clone(), value));
        assert_eq!(refusal.word.as_str(), "setting.risky_needs_owner", "the agent, {key}: {refusal:?}");
        assert!(refusal.why.contains(key.as_str()), "the refusal names the key: {refusal:?}");
    }
    let in_force: ValueInForce = vault.owner(setting_verbs::READ, &keys::RULES, home());
    assert_eq!(in_force.value, Value::List(vec![rule]), "the Owner's rule stands: the value in force");
    vault.reopen();
    let changed = |vault: &mut Vault, key: &core_pack_api::base::register::Name| {
        let found = vault.tables_holding(key.as_str().as_bytes()).iter().any(|t| t == "setting.change (setting.change)");
        vault.reopen();
        found
    };
    assert!(changed(&mut vault, &keys::RULES), "the Owner's change of the rules is a row in the list of changes");
    // The Owner's changes of the three other keys: none in the list before, each found after.
    let owner_changes = [
        (keys::PATTERNS, Value::List(vec![entry(&[("name", "card-number"), ("expression", "4[0-9]{15}"), ("action", "stop"), ("role", "decide")])])),
        (keys::REACH, Value::List(vec![Value::Name(core_pack_api::decls::checkin::classes::LEGAL_SEND)])),
        (keys::ON, Value::Bool(false)),
    ];
    for (key, value) in owner_changes {
        assert!(!changed(&mut vault, &key), "no change of {key} before");
        done(vault.set(None, key.clone(), value), &SET);
        assert!(changed(&mut vault, &key), "the Owner's change of {key} is a row in the list of changes");
    }
    // The Owner empties the rules: done, the value in force is empty, and one more row of the rules is in the list.
    let rows_of_rules = |vault: &mut Vault| {
        let n = vault.stored_rows().iter().filter(|(key, row)| key.table.as_str() == "setting.change" && row.body.windows(keys::RULES.as_str().len()).any(|w| w == keys::RULES.as_str().as_bytes())).count();
        vault.reopen();
        n
    };
    let before = rows_of_rules(&mut vault);
    done(vault.set(None, keys::RULES, Value::List(Vec::new())), &SET);
    let emptied: ValueInForce = vault.owner(setting_verbs::READ, &keys::RULES, home());
    assert_eq!(emptied.value, Value::List(Vec::new()), "the Owner emptied the rules");
    assert_eq!(rows_of_rules(&mut vault), before + 1, "the Owner's emptying of the rules is a row in the list of changes");
}

/// What every pack owes: installed and used with no step by hand. Sentence 3's second half, by the verb: no text of
/// what was judged is in any row or kept answer of this pack.
#[test]
fn installed_with_no_step_by_hand_an_owners_pattern_stops_a_text_and_no_text_judged_is_in_any_stored_row() {
    let mut vault = with_egress_beside_mail();
    let pattern = entry(&[("name", "card-number"), ("expression", r"\b4[0-9]{15}\b"), ("action", "stop"), ("role", "decide")]);
    done(vault.set(None, keys::PATTERNS, Value::List(vec![pattern])), &SET);
    let text = "the card is 4111111111111111, for the weir";
    let v = judge(&mut vault, text, None);
    assert_eq!((v.word, v.rule.as_deref(), v.deliver, v.help), (words::STOPPED, Some("card-number"), false, None));
    let passed = judge(&mut vault, "until Sunday at the weir", None);
    assert_eq!((passed.word, passed.deliver), (words::PASSED, true));
    // A rule in words needs the scorer (G9, not built): it reads as not judged, never as passed, and it holds where it
    // says hold when not judged.
    let held = entry(&[("name", "no-weir-plans"), ("rule", "Nothing about the weir leaves."), ("action", "stop"), ("when_not_judged", "hold")]);
    done(vault.set(None, keys::RULES, Value::List(vec![held])), &SET);
    let answer = vault.owner_answer(verbs::JUDGE, &JudgeArgs { text: "until Sunday at the weir".into(), about: None }, home());
    let (bytes, receipt) = done(answer, &verbs::JUDGE);
    let unjudged: Verdict = proofs_host::decode(&bytes);
    assert_eq!((unjudged.word, unjudged.deliver, unjudged.not_judged), (words::NOT_JUDGED, false, vec!["no-weir-plans".to_string()]));
    assert_eq!(receipt.word, Some(words::NOT_JUDGED), "the receipt ends in egress.not_judged, never as passed (sentence 5)");
    assert!(!vault.tables_holding(b"card-number").is_empty(), "the scan sees the Setting rows");
    for content in [text.as_bytes(), b"4111111111111111".as_slice(), b"until Sunday at the weir".as_slice()] {
        assert!(vault.tables_holding(content).is_empty(), "rows that hold the judged text: {:?}", vault.tables_holding(content));
    }
}

/// What every pack owes: close, reopen and tick with the same result once; a second reader without the power is
/// refused; an erase reaches everything. The route to help by the verb: one row of `egress.help` with the tier, read
/// by the readers of its source, taken by the erase of that source (sentences 6 and 7 stand on the hook: G177).
#[test]
fn a_route_to_help_writes_one_row_of_egress_help_with_its_tier_that_stays_once_over_a_reopen_and_goes_with_the_erase_of_its_source() {
    let mut vault = with_egress_beside_mail();
    let pattern = entry(&[("name", "concern-words"), ("expression", "cannot go on"), ("action", "route_to_help"), ("tier", "concern"), ("role", "decide")]);
    done(vault.set(None, keys::PATTERNS, Value::List(vec![pattern])), &SET);
    let text = "I feel I cannot go on";
    let draft = vault.draft(None, None, "bob@example.org", "Weir", text);
    let about = record_key(RecordId(draft.draft));
    let v = judge(&mut vault, text, Some(about.clone()));
    assert_eq!((v.word.clone(), v.rule.as_deref(), v.deliver), (words::ROUTE_TO_HELP, Some("concern-words"), false));
    assert!(v.help.is_some());
    let rows = help_rows(&mut vault);
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].rule.as_str(), rows[0].tier), ("concern-words", Tier::Concern));
    vault.reopen();
    vault.ticks(2);
    assert_eq!(help_rows(&mut vault), rows, "the same row, once, after a close, a reopen and a tick");
    // The one read verb: the Owner reads the row as stored, by the judged row and by its own key.
    let by_about: Vec<HelpRow> = vault.owner(verbs::HELP_READ, &HelpReadArgs { key: about.clone() }, home());
    let by_key: Vec<HelpRow> = vault.owner(verbs::HELP_READ, &HelpReadArgs { key: v.help.clone().expect("the row's key") }, home());
    assert_eq!((&by_about, &by_key), (&rows, &rows), "the Owner reads the row as stored");
    // A second reader: in the same place without the power, and holding the power at another place.
    let member = vault.let_in("bob", Some(home()));
    let refusal = refused(vault.call_as(&member, verbs::JUDGE, &JudgeArgs { text: text.into(), about: Some(about.clone()) }, home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power", "no role preset gives the verb: {refusal:?}");
    // A member who holds no power of `egress.help.read` learns from no verb of the pack that the row exists.
    let refusal = refused(vault.call_as(&member, verbs::HELP_READ, &HelpReadArgs { key: about.clone() }, home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power", "the read is in no role preset: {refusal:?}");
    let other = vault.vault_mut().let_in("carol", Some(crate::mail::elsewhere()));
    vault.give(core_pack_api::decls::grant::Holder::person(other.person), None, &[verbs::JUDGE], core_grant::Reach::At(crate::mail::elsewhere()));
    let refusal = refused(vault.call_as(&other.key, verbs::JUDGE, &JudgeArgs { text: text.into(), about: Some(about.clone()) }, home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power", "a power at another place is no power here: {refusal:?}");
    assert_eq!(help_rows(&mut vault).len(), 1, "the members' calls wrote nothing");
    assert_eq!(vault.tables_holding(text.as_bytes()), ["memory.record (mail.draft)"], "the scan sees the draft's words");
    vault.reopen();
    // The erase reaches the row with this pack's body switched off.
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_egress_policy::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    assert_eq!(help_rows(&mut vault).len(), 1, "switched off, its rows stay");
    vault.erase_confirmed(&about);
    vault.ticks_and_refusals(6);
    assert!(help_rows(&mut vault).is_empty(), "the erase of the source took its help row");
    // The text the Owner judged: no row holds it after the erase of the row it came from (the rule's name stays in
    // the Owner's own Setting and its signed act).
    let holding = vault.tables_holding(text.as_bytes());
    assert!(holding.is_empty(), "rows that still hold the judged text: {holding:?}");
}
