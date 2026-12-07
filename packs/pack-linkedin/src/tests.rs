//! The pack's own tests, run alone: the declaration and the pure parts. The pack in a real vault is `tests/`.

use crate::*;
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::{CompiledBody, Declaration, NameTable, NameTables};

/// The names the core owns that the pack uses: Check-in's classes, Memory's `read`, and the box's verbs it calls
/// (NAMES[browser-automation]).
struct TheCore;

impl NameTables for TheCore {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        use crate::forms::{browser, identity};
        match table {
            NameTable::CheckinClass => classes::ALL.contains(name),
            NameTable::Power => [core_pack_api::decls::grant::powers::READ, browser::SEAT_READ, browser::OBSERVE, browser::ACT, browser::STEP_LIST, browser::PRESS_PREPARE, browser::PRESS_SEND, identity::READ_OWN].contains(name),
            NameTable::Port => name == &port::PLATFORM,
            _ => false,
        }
    }
}

/// The promise of the declaration: it validates, its pin is stable and the body's, its bytes read back, and every
/// name it uses is its own, the core's or one it calls by its published names.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the linkedin pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()));
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&TheCore), Vec::new());
    for word in words::ERROR_WORDS {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

// ---------------------------------------------------------------------------------------------
// The pure parts: the rules of the old connector's files, each numbered fix a case a property can produce
// ---------------------------------------------------------------------------------------------

use crate::conversation::{self, Connection, PageMessage};
use crate::forms::{Observed, ObservedRow};
use crate::page_text;
use crate::proof::{self, ConnectBefore, SendSeen};
use proptest::prelude::*;

fn row(role: &str, name: &str) -> ObservedRow {
    ObservedRow { role: role.into(), name: name.into(), ..ObservedRow::default() }
}

fn page_at(address: &str, rows: Vec<ObservedRow>) -> Observed {
    Observed { address: address.into(), origin: Some(conversation::ORIGIN.into()), rows, ..Observed::default() }
}

/// FIX 12329: page text counts a message only in turns that are not the counterparty's, and as a run of whole lines.
#[test]
fn page_text_counts_the_words_outside_the_counterpartys_turns() {
    let page = "Ada Example\n10:42 AM\nsee you at noon\nBo Sample\n10:43 AM\nsee you  at noon\nsee you\nat noon";
    assert_eq!(page_text::page_text_occurrences(page, &["Ada Example".into()], "see you at noon"), 1, "the counterparty's turn with the same words is not counted");
    assert_eq!(page_text::page_text_occurrences(page, &[], "see you at noon"), 2);
    assert_eq!(page_text::page_text_occurrences(page, &[], "see you\nat noon"), 1, "a message of two lines matches a run of two whole lines of one turn");
    assert!(page_text::conversation_ends_with_message(page, "see you\nat noon"));
    assert!(!page_text::conversation_ends_with_message(page, "   "), "blank words match nothing");
}

/// The time labels of the old reader: a clock time, today, yesterday, `ago`, a date with or without a year.
#[test]
fn a_time_label_reads_as_the_old_reader_read_it() {
    for label in ["10:42 AM", "9:05 pm", "Today", "yesterday", "3 days ago", "Mar 4", "March 4, 2025", "sept. 30"] {
        assert!(conversation::looks_like_linkedin_time(label), "{label}");
    }
    for line in ["Hello", "Mar 32", "May 4 2025 extra", "Mayday 4", "10:42", "March 4, 25"] {
        assert!(!conversation::looks_like_linkedin_time(line), "{line}");
    }
}

/// The page-text reader: a heading with a time label opens a turn; the page's title twice is skipped; the same page
/// gives the same ids (the same rows give the same state).
#[test]
fn a_conversation_page_reads_as_turns_with_stable_ids() {
    let page = "Ada Example\nAda Example\n10:40 AM\nhello\nthere\nBo Sample\n10:41 AM\nhi Ada";
    let messages = conversation::page_messages("2-abc", page);
    assert_eq!(messages.iter().map(|m| (m.sender.as_deref(), m.text.as_str())).collect::<Vec<_>>(), vec![(Some("Ada Example"), "hello there"), (Some("Bo Sample"), "hi Ada")]);
    assert_eq!(messages, conversation::page_messages("2-abc", page));
    assert_ne!(messages[0].id, conversation::page_messages("2-xyz", page)[0].id, "the thread is part of the id");
}

/// MED conversation.rs:193 (the fourth reading): a label that drifts is no part of an id; a clock time is; equal
/// words from two senders, or twice from one, are two ids.
#[test]
fn a_page_text_id_keeps_no_drifting_label_and_tells_equal_lines_apart() {
    let ids = |page: &str| conversation::page_messages("2-abc", page).into_iter().map(|m| m.id).collect::<Vec<_>>();
    assert_eq!(ids("Ada Example\n5m ago\nok"), ids("Ada Example\n6m ago\nok"), "`5m ago` drifts: not in the id");
    assert_eq!(ids("Ada Example\ntoday\nok"), ids("Ada Example\nyesterday\nok"), "`today` drifts: not in the id");
    assert_ne!(ids("Ada Example\n10:42 AM\nok"), ids("Ada Example\n10:43 AM\nok"), "a clock time stays in the id");
    let page = ids("Ada Example\n10:42 AM\nok\nBo Sample\n10:42 AM\nok\nAda Example\n10:42 AM\nok");
    assert!(page[0] != page[1] && page[0] != page[2] && page[1] != page[2], "{page:?}");
    assert_eq!(page[..2], ids("Ada Example\n10:42 AM\nok\nBo Sample\n10:42 AM\nok")[..], "a later line changes no earlier id");
}

/// FIX 8790's ids: a thread id from a conversation's address, trimmed and bounded; a message id bounded.
#[test]
fn ids_are_read_from_addresses_within_their_bounds() {
    assert_eq!(conversation::thread_id_from_url("https://www.linkedin.com/messaging/thread/2-abc==/?x=1").as_deref(), Some("2-abc=="));
    assert_eq!(conversation::thread_id_from_url("https://www.linkedin.com/feed/"), None);
    assert_eq!(conversation::normalize_thread_id(&"a".repeat(conversation::MAX_THREAD_ID_BYTES)).map(|t| t.len()), Some(256));
    assert_eq!(conversation::normalize_thread_id(&"a".repeat(conversation::MAX_THREAD_ID_BYTES + 1)), None);
    for reserved in ["a b", "a:b", "a#b", " "] {
        assert_eq!(conversation::normalize_thread_id(reserved), None, "{reserved:?}");
    }
    assert_eq!(conversation::normalize_message_id(&"m".repeat(conversation::MAX_MESSAGE_ID_BYTES + 1)), None);
    assert_eq!(conversation::profile_member("https://www.linkedin.com/in/ada-example-1/?mini=true").as_deref(), Some("ada-example-1"));
}

/// The reading's MED conversation.rs:87: a marker counts only at the START of the path of a LinkedIn address (or of
/// a path from its root): one in a query, a fragment, a deeper path or another host names no member and no thread.
#[test]
fn a_member_or_a_conversation_is_read_only_from_the_path_of_a_linkedin_address() {
    assert_eq!(conversation::profile_member("/in/ada-example/").as_deref(), Some("ada-example"));
    assert_eq!(conversation::thread_id_from_url("/messaging/thread/2-abc/").as_deref(), Some("2-abc"));
    for elsewhere in [
        "https://www.linkedin.com/feed/?next=/in/eve-example/",
        "https://www.linkedin.com/feed/#/in/eve-example/",
        "https://www.linkedin.com/company/x/in/eve-example/",
        "https://linkedin.example.com/in/eve-example/",
        "//linkedin.example.com/in/eve-example/",
    ] {
        assert_eq!(conversation::profile_member(elsewhere), None, "{elsewhere}");
    }
    assert_eq!(conversation::thread_id_from_url("https://www.linkedin.com/feed/?go=/messaging/thread/2-abc/"), None);
    assert_eq!(conversation::thread_id_from_url("https://linkedin.example.com/messaging/thread/2-abc/"), None);
}

/// HIGH body.rs:154 (A1, its third part): the account the page shows signed in is read from the navigation's own
/// profile link alone; none shown, or two different ones, is none (and a send is refused).
#[test]
fn the_account_signed_in_is_the_navigations_own_profile_link_and_none_when_it_is_not_shown_or_two() {
    let link = |name: &str, member: &str| ObservedRow { role: "link".into(), name: name.into(), href: Some(format!("https://www.linkedin.com/in/{member}/")), ..ObservedRow::default() };
    let at = |rows| page_at("https://www.linkedin.com/messaging/thread/2-abc/", rows);
    assert_eq!(conversation::signed_in_member(&at(vec![link("Ada Example", "ada-example"), link("Me", "mo-member")])).as_deref(), Some("mo-member"));
    assert_eq!(conversation::signed_in_member(&at(vec![link("Ada Example", "ada-example")])), None, "a profile link of another member is no account");
    assert_eq!(conversation::signed_in_member(&at(vec![link("Me", "mo-member"), link("View profile", "eve-example")])), None, "two accounts: none");
}

/// A session that ended: another origin, the sign-in page, a checkpoint (a second factor), the wall.
#[test]
fn only_a_signed_in_page_of_linkedin_is_a_session() {
    assert!(conversation::signed_in(&page_at("https://www.linkedin.com/messaging/thread/2-abc/", Vec::new())));
    for wall in ["https://www.linkedin.com/login", "https://www.linkedin.com/checkpoint/challenge/x", "https://www.linkedin.com/authwall?x", "https://www.linkedin.com/uas/login"] {
        assert!(!conversation::signed_in(&page_at(wall, Vec::new())), "{wall}");
    }
    let elsewhere = Observed { origin: Some("https://linkedin.example.com".into()), address: "https://linkedin.example.com/messaging/thread/2-abc/".into(), ..Observed::default() };
    assert!(!conversation::signed_in(&elsewhere));
}

/// FIX 8791 (verified_connect.rs) and HIGH conversation.rs:193: the state of a request to connect is read ONLY from
/// the TARGET's own control (it names the member of the profile's heading); a missing or ambiguous state is never
/// connectable; a `1st`, a `Pending` or a `Connect` elsewhere on the page (a sidebar, another member's control)
/// settles nothing, before the press or after it.
#[test]
fn a_request_to_connect_reads_only_the_targets_own_control() {
    let control = |name: &str| ObservedRow { role: "button".into(), name: name.into(), target: name.into(), press: Some(crate::forms::browser::PRESS_SEND), ..ObservedRow::default() };
    let profile = |rows: Vec<ObservedRow>| page_at("https://www.linkedin.com/in/ada-example/", [vec![row("heading", "Ada Example")], rows].concat());
    let invite = "Invite Ada Example to connect";
    let pending = "Pending, click to withdraw invitation sent to Ada Example";
    assert_eq!(conversation::connection(&profile(vec![control("Message"), control(invite)])), Some(Connection::Connectable(invite.into())));
    assert_eq!(conversation::connection(&profile(vec![control(pending)])), Some(Connection::Pending));
    assert_eq!(conversation::connection(&profile(vec![control(pending), control(invite)])), None, "two states: none");
    for elsewhere in
        [vec![row("text", "1st"), row("text", "1st degree connection")], vec![control("Pending")], vec![control("Connect")], vec![control("Invite Bo Sample to connect")], vec![control("Pending, click to withdraw invitation sent to Bo Sample")]]
    {
        assert_eq!(conversation::connection(&profile(elsewhere.clone())), None, "{elsewhere:?}");
    }
    let no_heading = page_at("https://www.linkedin.com/in/ada-example/", vec![control(pending)]);
    assert_eq!(conversation::connection(&no_heading), None, "no target named: none");
    assert_eq!(proof::connect_before(None), ConnectBefore::CannotTell);
    assert_eq!(proof::connect_before(Some(Connection::Pending)), ConnectBefore::AlreadyStands(Connection::Pending));
    assert!(proof::connect_proved(Some(Connection::Pending)) && !proof::connect_proved(Some(Connection::Connectable(invite.into()))) && !proof::connect_proved(None));
}

/// The reading's LOW tests.rs:153: the ceiling in code (rule 5 of the core's page 00). A look of more rows than
/// `MAX_ROWS_READ`, and a page text of more lines, are read up to the ceiling and no further.
#[test]
fn a_look_past_the_row_ceiling_is_read_up_to_the_ceiling_and_no_further() {
    let ceiling = conversation::MAX_ROWS_READ;
    let rows: Vec<ObservedRow> = (0..ceiling + 3).map(|n| row("text", if n < ceiling { "a" } else { "past the ceiling" })).collect();
    let page = conversation::read_page("https://www.linkedin.com/messaging/thread/2-abc/", &rows, "mo-member");
    assert_eq!(page.text.lines().count(), ceiling);
    assert!(!page.text.contains("past the ceiling"));
    let text = [vec!["a"; ceiling], vec!["past the ceiling"; 3]].concat().join("\n");
    let messages = conversation::page_messages("2-abc", &text);
    assert_eq!(messages.len(), ceiling);
    assert!(messages.iter().all(|m| m.text == "a"));
}

fn message(id: &str, text: &str) -> PageMessage {
    PageMessage { sender: None, id: id.into(), text: text.into() }
}

proptest! {
    /// LI-I1: a send is proved only by ONE message of this seat, with the words, whose id the read before did not
    /// show. The counterparty's same words, a message there before (also one edited to the words since), and two new
    /// ones prove nothing.
    #[test]
    fn a_send_is_proved_only_by_one_new_message_of_this_seat(words in "[a-z]{1,8}( [a-z]{1,8}){0,3}", other in "[a-z]{1,8}", old in 0usize..4) {
        let before_page: Vec<PageMessage> = (0..old).map(|n| message(&format!("m{n}"), &words)).collect();
        let before = proof::ids_before(&before_page, &[]);
        let fp = proof::fingerprint(&words);
        let mut after: Vec<(PageMessage, bool)> = before_page.iter().cloned().map(|m| (m, true)).collect();
        prop_assert_eq!(proof::judge_send(&after, &before, &fp), SendSeen::NotSeen);
        after.push((message("new-theirs", &words), false));
        after.push((message("new-other", &other), true));
        prop_assert_eq!(proof::judge_send(&after, &before, &fp), if other == words { SendSeen::Proved { id: "new-other".into() } } else { SendSeen::NotSeen });
        after.push((message("new-mine", &format!(" {words}  ")), true));
        let seen = proof::judge_send(&after, &before, &fp);
        prop_assert_eq!(seen, if other == words { SendSeen::Ambiguous } else { SendSeen::Proved { id: "new-mine".into() } });
    }

    /// The reading's MED proof.rs:49: an own message with the words that was NOT shown before but sits ABOVE the
    /// last message seen before (an older one scrolled into view) proves nothing; nor does one with a blank id; nor
    /// anything when none of the messages seen before is on the page now.
    #[test]
    fn an_older_message_scrolled_into_view_or_a_blank_id_proves_no_send(words in "[a-z]{1,8}( [a-z]{1,8}){0,3}") {
        let seen = message("m1", "an earlier turn");
        let before = proof::ids_before(&[seen.clone()], &[]);
        let fp = proof::fingerprint(&words);
        let older = (message("m0", &words), true);
        prop_assert_eq!(proof::judge_send(&[older.clone(), (seen.clone(), false)], &before, &fp), SendSeen::NotSeen);
        prop_assert_eq!(proof::judge_send(&[(seen.clone(), false), (message("  ", &words), true)], &before, &fp), SendSeen::NotSeen);
        prop_assert_eq!(proof::judge_send(&[(message("m2", &words), true)], &before, &fp), SendSeen::NotSeen, "the message seen before is gone: nothing can be placed");
        prop_assert_eq!(proof::judge_send(&[older, (seen, false), (message("m2", &words), true)], &before, &fp), SendSeen::Proved { id: "m2".into() });
    }

    /// The page-text reader keeps its bounds on any page: every message's id is a fallback id, and the same page
    /// gives the same messages.
    #[test]
    fn any_page_reads_the_same_twice(lines in proptest::collection::vec("[A-Za-z0-9: ]{0,12}", 0..24)) {
        let page = lines.join("\n");
        let messages = conversation::page_messages("2-abc", &page);
        prop_assert!(messages.iter().all(|m| m.id.starts_with("fallback-") && m.id.len() == 25 && !m.text.is_empty()));
        prop_assert_eq!(messages, conversation::page_messages("2-abc", &page));
    }
}

/// MED conversation.rs:132 (the second mend's reading): the message box is the text box named "Write a message…",
/// not the conversation list's "Search messages" above it; two boxes of that name are none.
#[test]
fn the_message_box_is_the_one_named_write_a_message_and_two_of_them_are_none() {
    use crate::forms::{Observed, ObservedRow};
    let textbox = |name: &str, target: &str| ObservedRow { role: "textbox".into(), name: name.into(), target: target.into(), ..ObservedRow::default() };
    let mut observed = Observed { rows: vec![textbox("Search messages", "search"), textbox("Write a message…", "composer")], ..Observed::default() };
    assert_eq!(crate::conversation::composer(&observed).map(|row| row.target.as_str()), Some("composer"));
    observed.rows.push(textbox("Write a message...", "another"));
    assert_eq!(crate::conversation::composer(&observed).map(|row| row.target.as_str()), None);
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 a2eee71722999bad36324d3cfec2a9a5f819ae5dd136e2006cd6a0f48b23cd74");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
