//! Requests to agents and suggestions on a passage of a note: what lands, what is refused with nothing written, what
//! an archive, a seal and an erase take, and what a page that watches the note is told.
use super::archive::{aging, proposals};
use super::laboratory::*;
use core_gate::call::{ReadDeps, SubscriptionEval};
use core_gate::core_body::part_a::memory::{
    DocumentEditForm, DocumentEdited as CoreEdited, EDIT_DOCUMENT,
};
use core_gate::types::{CallId, CallReq};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::document::{OpId, Version};
use core_pack_api::rows::memory::{EntityId, Source, document_op_key};
use core_pack_api::rows::readers::Readers;
use core_pack_api::rows::scope::{Moment, level};
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::rows::words::TABLE_LINEAGE;
use pack_notes::forms::*;
use pack_notes::{keys, kinds, verbs, words};
use proofs_host::{LetIn, decode, done, frame, models::encode, openings};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const TEXT: &str = "The fox jumps over the dog. The fox sleeps.";

/// A vault with a human member (Cal) and a live agent (Scribe), who both hold a member's powers at home.
struct Desk {
    n: Notes,
    cal: Who,
    scribe: LetIn,
}

/// The stored token, field for field.
#[derive(Debug, Serialize, Deserialize)]
struct Token {
    revision: u64,
    archived_gen: u64,
    open_request_ids: Vec<Id>,
    open_suggestion_ids: Vec<Id>,
    recent_requests: Vec<Id>,
    recent_suggestions: Vec<Id>,
    last_event_at: Moment,
    last_suggestion_id: Option<Id>,
    last_request_id: Option<Id>,
    last_edit_version: Option<Version>,
}

impl Desk {
    fn open() -> Desk {
        let mut n = Notes::open();
        n.v.never_ask_for_reversible_work();
        let cal = Some(n.member("Cal"));
        let scribe = n.v.let_in_agent("Scribe", Some(n.at));
        Desk { n, cal, scribe }
    }

    fn agent(&self) -> Who {
        Some(self.scribe)
    }

    fn note(&mut self, text: &str) -> Id {
        self.n.write(None, &note("observation", "State", text))
    }

    /// Each text is typed after the one before, so an edit on both sides of a passage is two edits.
    fn types(&mut self, note: Id, texts: &[&str]) {
        for text in texts {
            self.n.edit(None, note, text);
        }
    }

    /// A call of one of the core's own verbs, which reads its place from its input.
    fn core(&mut self, who: Who, verb: Name, args: &impl Serialize) -> Vec<u8> {
        let input = openings::at(home(), args);
        done(
            self.n
                .v
                .call(who.map(|who| who.key), verb.clone(), input, home()),
            &verb,
        )
        .0
    }

    fn head(&mut self, note: Id) -> NoteHead {
        self.n.call(None, verbs::HEAD_READ, &named(note))
    }

    fn text(&mut self, note: Id) -> String {
        self.n.view(None, note).text
    }

    /// The args of a request about the first `passage` of the note's text.
    fn about(
        &mut self,
        note: Id,
        passage: &str,
        mode: EditMode,
        once_for: &str,
    ) -> EditRequestArgs {
        let text = self.text(note);
        EditRequestArgs {
            note,
            at: self.head(note).version,
            offset: place_of(&text, passage),
            len: passage.chars().count(),
            addressed: self.scribe.person.0,
            instruction: "make it shorter".into(),
            mode,
            follows: None,
            once_for: once_for.into(),
        }
    }

    fn ask(&mut self, note: Id, passage: &str, mode: EditMode, once_for: &str) -> Id {
        let args = self.about(note, passage, mode, once_for);
        self.asked(None, &args)
    }

    fn asked(&mut self, who: Who, args: &EditRequestArgs) -> Id {
        self.n
            .call::<_, EditRequestNamed>(who, verbs::EDIT_REQUEST, args)
            .request
    }

    fn change(&mut self, note: Id, passage: &str, insert: &str) -> SuggestArgs {
        let text = self.text(note);
        SuggestArgs {
            entity: note,
            at: self.head(note).version,
            offset: place_of(&text, passage),
            remove: passage.chars().count(),
            insert: insert.into(),
            request: None,
            reason: None,
            replaces: None,
        }
    }

    fn suggested(&mut self, args: &SuggestArgs) -> Id {
        let agent = self.agent();
        self.n
            .call::<_, SuggestionNamed>(agent, verbs::SUGGEST, args)
            .suggestion
    }

    fn suggest(&mut self, note: Id, passage: &str, insert: &str) -> Id {
        let args = self.change(note, passage, insert);
        self.suggested(&args)
    }

    fn accept(&mut self, suggestion: Id) -> DocumentEdited {
        self.n.call(
            None,
            verbs::SUGGESTION_ACCEPT,
            &SuggestionNamed { suggestion },
        )
    }

    fn suggestion(&mut self, note: Id, suggestion: Id) -> NoteSuggestion {
        let args = SuggestionListArgs {
            note,
            state: None,
            count: 100,
            after: None,
        };
        let all: Vec<NoteSuggestion> = self.n.call(None, verbs::SUGGESTION_LIST, &args);
        all.into_iter()
            .find(|row| row.suggestion == suggestion)
            .unwrap()
    }

    fn suggestions(
        &mut self,
        note: Id,
        state: Option<SuggestionState>,
        count: usize,
        after: Option<Id>,
    ) -> Vec<Id> {
        let args = SuggestionListArgs {
            note,
            state,
            count,
            after,
        };
        let all: Vec<NoteSuggestion> = self.n.call(None, verbs::SUGGESTION_LIST, &args);
        all.into_iter().map(|row| row.suggestion).collect()
    }

    fn request(&mut self, request: Id) -> EditRequestView {
        self.n.call(
            None,
            verbs::EDIT_REQUEST_READ,
            &EditRequestNamed { request },
        )
    }

    fn state(&mut self, request: Id) -> RequestState {
        self.request(request).request.state
    }

    fn token(&mut self, note: Id) -> Token {
        let key = RowKey::new(
            kinds::COLLAB_TOKEN,
            [note.to_stored().as_slice(), b"/collab_token"].concat(),
        );
        self.n.snapshot()[&key].read_in_form().unwrap()
    }

    /// The rows of the notes pack and of Memory, without what a refused call leaves in the log.
    fn content(&mut self) -> BTreeMap<RowKey, Row> {
        let mut rows = self.n.snapshot();
        rows.retain(|key, _| {
            key.table.as_str().starts_with("notes.") || key.table.as_str().starts_with("memory.")
        });
        rows
    }

    /// Each call is refused with its word, and not one row of a note changed by all of them.
    #[track_caller]
    fn refused_whole(&mut self, calls: &[(Who, Name, ActArgs, Name)]) {
        let before = self.content();
        for (who, verb, args, word) in calls {
            match args {
                ActArgs::Request(args) => self.n.refuses(*who, verb.clone(), args, word.clone()),
                ActArgs::Suggest(args) => self.n.refuses(*who, verb.clone(), args, word.clone()),
                ActArgs::Suggestion(suggestion) => self.n.refuses(
                    *who,
                    verb.clone(),
                    &SuggestionNamed {
                        suggestion: *suggestion,
                    },
                    word.clone(),
                ),
                ActArgs::Reject(suggestion) => self.n.refuses(
                    *who,
                    verb.clone(),
                    &SuggestionRejectArgs {
                        suggestion: *suggestion,
                        reason: None,
                    },
                    word.clone(),
                ),
                ActArgs::Words(request, said) => self.n.refuses(
                    *who,
                    verb.clone(),
                    &EditRequestAnswerArgs {
                        request: *request,
                        words: said.clone(),
                    },
                    word.clone(),
                ),
            }
        }
        assert!(before == self.content(), "a refused call wrote a row");
    }

    fn watch(&mut self, who: Who, note: Id) -> Watch {
        let key = who.map(|who| who.key);
        self.n.v.with_subscriber(key.as_ref(), |gate, bound, at| {
            let seq = gate.seq();
            let eval = gate.eval_subscription_read(
                bound,
                &verbs::HEAD_READ,
                frame(encode(&named(note))),
                home(),
                at,
            );
            assert_eq!(gate.seq(), seq, "a watch commits nothing");
            Watch { seq, eval }
        })
    }

    /// The tables of the rows written since the watch that wake it.
    fn woken(&mut self, watch: &Watch) -> BTreeSet<String> {
        self.n.v.with_subscriber(None, |gate, _, _| {
            let feed = gate.feed_items_since(watch.seq);
            feed.iter()
                .filter(|item| watch.deps().matches_item(item))
                .map(|item| item.entry.key.table.to_string())
                .collect()
        })
    }
}

/// `notes.edit_request.apply` has the shape of an answer: a request and words.
#[derive(Clone)]
enum ActArgs {
    Request(EditRequestArgs),
    Suggest(SuggestArgs),
    Suggestion(Id),
    Reject(Id),
    Words(Id, String),
}

struct Watch {
    seq: u64,
    eval: SubscriptionEval,
}

impl Watch {
    fn deps(&self) -> &ReadDeps {
        match &self.eval {
            SubscriptionEval::Done { deps, .. } | SubscriptionEval::Refused { deps, .. } => deps,
            other => panic!("not watched: {other:?}"),
        }
    }

    fn output(&self) -> &[u8] {
        match &self.eval {
            SubscriptionEval::Done {
                output,
                partial: false,
                ..
            } => output,
            other => panic!("no whole read: {other:?}"),
        }
    }

    fn head(&self) -> NoteHead {
        decode(self.output())
    }
}

fn by_agent(note: CreateArgs) -> CreateArgs {
    CreateArgs {
        source: Source::Generated,
        ..note
    }
}

fn place_of(text: &str, passage: &str) -> usize {
    text[..text.find(passage).expect("the passage")]
        .chars()
        .count()
}

fn holds(bytes: &[u8], word: &str) -> bool {
    bytes.windows(word.len()).any(|at| at == word.as_bytes())
}

#[test]
fn a_suggestion_follows_its_words_through_typing_beside_them_and_lands_with_its_row_and_token() {
    let mut d = Desk::open();
    let note = d.note(TEXT);
    let request = d.ask(note, "jumps over", EditMode::Suggest, "one");
    let asked_at = d.request(request).request.at;
    // The person types on both sides while the agent works; the agent still names the version it was asked at.
    d.types(
        note,
        &[
            "🪵 Today: The fox jumps over the dog. The fox sleeps.",
            "🪵 Today: The fox jumps over the dog, twice. The fox sleeps.",
        ],
    );
    let seen = d.request(request);
    assert_eq!(
        (seen.selected_text.as_str(), seen.before_context.as_str()),
        ("jumps over", "🪵 Today: The fox ")
    );
    assert_eq!(seen.after_context, " the dog, twice. The fox sleeps.");
    let (at, offset) = (asked_at.clone(), place_of(TEXT, "jumps over"));
    let args = SuggestArgs {
        entity: note,
        at,
        offset,
        remove: 10,
        insert: "clears".into(),
        request: Some(request),
        reason: Some("one word".into()),
        replaces: None,
    };
    let suggestion = d.suggested(&args);
    d.n.edit(
        None,
        note,
        "🪵🪵 Today: The fox jumps over the dog, twice. The fox sleeps.",
    );

    let row = d.suggestion(note, suggestion);
    assert_eq!(
        (row.by, row.request, row.state, row.settled_by),
        (
            d.scribe.person.0,
            Some(request),
            SuggestionState::Open,
            None
        )
    );
    assert_eq!(
        (row.at, row.now),
        (
            asked_at,
            Some(TextRange {
                offset: 18,
                len: 10
            })
        )
    );
    assert_eq!(
        (
            row.before.as_str(),
            row.insert.as_str(),
            row.reason.as_deref()
        ),
        ("jumps over", "clears", Some("one word"))
    );
    let request_now = d.request(request).request;
    assert_eq!(
        (request_now.state, request_now.suggestion),
        (RequestState::Suggested, Some(suggestion))
    );

    // The Owner accepts: the text, the suggestion and the token are of ONE commit.
    let before = d.head(note);
    let args = encode(&SuggestionNamed { suggestion });
    let (edited, commit) = d.n.v.with_subscriber(None, |gate, _, at| {
        let before = gate.seq();
        let call = CallId::of(&[b"collab/accept"]);
        let presented = gate.present_signing_key(call, at).unwrap();
        let (verb, input) = (verbs::SUGGESTION_ACCEPT, frame(args));
        let req = CallReq {
            call,
            verb: verb.clone(),
            input,
            place: home(),
            for_whom: None,
            presented,
        };
        let edited: DocumentEdited = decode(&done(gate.call(req, at), &verb).0);
        let feed = gate.feed_items_since(before);
        (
            edited,
            feed.iter()
                .map(|item| (item.entry.key.table.to_string(), item.entry.seq))
                .collect::<Vec<_>>(),
        )
    });
    let seqs = |table: &str| -> BTreeSet<u64> {
        commit
            .iter()
            .filter(|(of, _)| of == table)
            .map(|(_, seq)| *seq)
            .collect()
    };
    let landed = seqs("notes.suggestion");
    assert_eq!(landed.len(), 1);
    assert_eq!(
        (&seqs("notes.collab_token"), &seqs("memory.document")),
        (&landed, &landed)
    );

    assert_eq!(
        d.text(note),
        "🪵🪵 Today: The fox clears the dog, twice. The fox sleeps."
    );
    let after = d.head(note);
    assert_eq!(
        (&edited.key, edited.stale, edited.version.as_ref()),
        (&key(note), false, Some(&after.version))
    );
    assert_eq!(
        (edited.pin, after.pin),
        (after.version.pin(), after.version.pin())
    );
    assert_eq!(
        (after.revision, after.last_edit_version.as_ref()),
        (before.revision + 1, Some(&after.version))
    );
    let row = d.suggestion(note, suggestion);
    assert_eq!(
        (row.by, row.state),
        (d.scribe.person.0, SuggestionState::Accepted)
    );
    assert_eq!(row.settled_by, Some(d.n.v.owner_person().0));
}

#[test]
fn words_changed_inside_a_passage_make_it_stale_and_nothing_lands() {
    let mut d = Desk::open();
    // A character typed inside, one taken out, and the whole typed anew letter for letter.
    for (then, last) in [
        ("The fox jumpsx over the dog. The fox sleeps.", None),
        ("The fox jumps ver the dog. The fox sleeps.", None),
        ("The fox  the dog. The fox sleeps.", Some(TEXT)),
    ] {
        let note = d.note(TEXT);
        let suggestion = d.suggest(note, "jumps over", "clears");
        let request = d.ask(note, "jumps over", EditMode::Direct, "one");
        d.types(
            note,
            &[Some(then), last].into_iter().flatten().collect::<Vec<_>>(),
        );
        let row = d.suggestion(note, suggestion);
        assert_eq!(
            (row.state, row.now, row.before.as_str()),
            (SuggestionState::Stale, None, "jumps over")
        );
        let agent = d.agent();
        d.refused_whole(&[
            (
                None,
                verbs::SUGGESTION_ACCEPT,
                ActArgs::Suggestion(suggestion),
                words::SUGGESTION_STALE,
            ),
            (
                agent,
                verbs::EDIT_REQUEST_APPLY,
                ActArgs::Words(request, "clears".into()),
                words::SUGGESTION_STALE,
            ),
        ]);
        let seen = d.request(request);
        assert_eq!(
            (seen.request.state, seen.request.now),
            (RequestState::Open, None)
        );
        assert_eq!(
            (
                seen.selected_text.as_str(),
                seen.before_context.as_str(),
                seen.after_context.as_str()
            ),
            ("jumps over", "", "")
        );
        // The state as read is what a list is asked for, and a stale one is still let go.
        for (state, count) in [(SuggestionState::Stale, 1), (SuggestionState::Open, 0)] {
            let args = SuggestionListArgs {
                note,
                state: Some(state),
                count: 10,
                after: None,
            };
            let listed: Vec<NoteSuggestion> = d.n.call(None, verbs::SUGGESTION_LIST, &args);
            assert_eq!(listed.len(), count, "{state:?}");
        }
        let _: SuggestionNamed = d.n.call(
            None,
            verbs::SUGGESTION_REJECT,
            &SuggestionRejectArgs {
                suggestion,
                reason: Some("old".into()),
            },
        );
        assert_eq!(
            d.suggestion(note, suggestion).state,
            SuggestionState::Rejected
        );
    }
}

#[test]
fn a_caret_lands_while_its_two_neighbours_stand_side_by_side() {
    let mut d = Desk::open();
    for (start, caret, then, end) in [
        ("ab", 1, &["xab", "xaby"][..], Some("xa-by")),
        ("ab", 1, &["axb"], None),
        ("ab", 1, &["b"], None),
        ("ab", 0, &["aby"], Some("-aby")),
        ("ab", 0, &["xab"], None),
        ("ab", 2, &["xab"], Some("xab-")),
        ("ab", 2, &["abx"], None),
        ("", 0, &[""], Some("-")),
        ("", 0, &["x"], None),
    ] {
        let note = d.note(start);
        let args = SuggestArgs {
            offset: caret,
            ..d.change(note, "", "-")
        };
        let suggestion = d.suggested(&args);
        d.types(note, then);
        match end {
            Some(end) => {
                d.accept(suggestion);
                assert_eq!(d.text(note), end);
            }
            None => d.refused_whole(&[(
                None,
                verbs::SUGGESTION_ACCEPT,
                ActArgs::Suggestion(suggestion),
                words::SUGGESTION_STALE,
            )]),
        }
    }
}

#[test]
fn a_passage_is_named_in_the_text_as_it_stands_two_heads_included() {
    let mut d = Desk::open();
    let note = d.note("ab cd");
    let birth = d.head(note).version;
    // Two edits of one version: the text stands at both.
    for (text, by) in [("ab cd!", None), ("ab cde", d.cal)] {
        let edit = DocumentEditForm::replace(
            EntityId(note),
            text.into(),
            Some(birth.clone()),
            Source::UserStated,
            vec![],
        );
        if by.is_some() {
            d.n.grant(by.unwrap(), &[EDIT_DOCUMENT]);
        }
        d.core(by, EDIT_DOCUMENT, &edit);
    }
    let head = d.head(note);
    assert_eq!((head.version.heads.len(), head.pin), (2, None));
    let good = d.change(note, "ab", "xy");
    let mut turned = head.version.clone();
    turned.heads.reverse();
    let agent = d.agent();
    let bad = |change: fn(&mut SuggestArgs)| {
        let mut args = good.clone();
        change(&mut args);
        args
    };
    let mut cases: Vec<_> = [birth.clone(), turned, Version::default()]
        .map(|at| {
            (
                agent,
                verbs::SUGGEST,
                ActArgs::Suggest(SuggestArgs { at, ..good.clone() }),
                words::ANCHOR_INVALID,
            )
        })
        .into();
    cases.extend([
        (
            agent,
            verbs::SUGGEST,
            ActArgs::Suggest(bad(|a| a.remove = 99)),
            words::ANCHOR_INVALID,
        ),
        (
            agent,
            verbs::SUGGEST,
            ActArgs::Suggest(bad(|a| a.offset = usize::MAX)),
            words::ANCHOR_INVALID,
        ),
        (
            agent,
            verbs::SUGGEST,
            ActArgs::Suggest(bad(|a| (a.remove, a.insert) = (0, String::new()))),
            words::REFUSED_BY_RULE,
        ),
        (
            agent,
            verbs::SUGGEST,
            ActArgs::Suggest(bad(|a| a.insert = "x".repeat(65_537))),
            words::TOO_LONG,
        ),
        (
            agent,
            verbs::SUGGEST,
            ActArgs::Suggest(bad(|a| a.reason = Some("x".repeat(2_049)))),
            words::TOO_LONG,
        ),
    ]);
    let asks = EditRequestArgs {
        at: birth,
        ..d.about(note, "ab", EditMode::Suggest, "old")
    };
    cases.push((
        None,
        verbs::EDIT_REQUEST,
        ActArgs::Request(asks),
        words::ANCHOR_INVALID,
    ));
    d.refused_whole(&cases);
    let suggestion = d.suggested(&good);
    let edited = d.accept(suggestion);
    assert!(d.text(note).starts_with("xy cd"));
    assert_eq!(edited.version, Some(d.head(note).version));
    // The note's most bytes hold for a change through a suggestion too.
    let long = d.suggest(note, "xy", &"z".repeat(40));
    d.n.v.put_setting(keys::NOTE_MAX_BYTES, Value::Int(20));
    d.refused_whole(&[(
        None,
        verbs::SUGGESTION_ACCEPT,
        ActArgs::Suggestion(long),
        words::TOO_LONG,
    )]);
}

#[test]
fn a_suggestion_settles_once_and_by_who_may() {
    let mut d = Desk::open();
    let note = d.note(TEXT);
    let [taken, left, old] = ["jumps", "dog", "sleeps"].map(|word| d.suggest(note, word, "x"));
    d.accept(taken);
    let _: SuggestionNamed = d.n.call(
        None,
        verbs::SUGGESTION_REJECT,
        &SuggestionRejectArgs {
            suggestion: left,
            reason: None,
        },
    );
    // Only its writer replaces a suggestion or takes it back.
    let newer = SuggestArgs {
        replaces: Some(old),
        ..d.change(note, "sleeps", "rests")
    };
    d.refused_whole(&[
        (
            d.cal,
            verbs::SUGGEST,
            ActArgs::Suggest(newer.clone()),
            words::NOT_ALLOWED,
        ),
        (
            d.cal,
            verbs::SUGGESTION_WITHDRAW,
            ActArgs::Suggestion(old),
            words::NOT_ALLOWED,
        ),
    ]);
    let new = d.suggested(&newer);
    let settled = d.suggestion(note, old);
    assert_eq!(
        (settled.state, settled.settled_by),
        (SuggestionState::Replaced, Some(d.scribe.person.0))
    );
    let agent = d.agent();
    let calls: Vec<_> = [taken, left, old]
        .into_iter()
        .flat_map(|id| {
            [
                (
                    None,
                    verbs::SUGGESTION_ACCEPT,
                    ActArgs::Suggestion(id),
                    words::SUGGESTION_SETTLED,
                ),
                (
                    None,
                    verbs::SUGGESTION_REJECT,
                    ActArgs::Reject(id),
                    words::SUGGESTION_SETTLED,
                ),
                (
                    agent,
                    verbs::SUGGESTION_WITHDRAW,
                    ActArgs::Suggestion(id),
                    words::SUGGESTION_SETTLED,
                ),
            ]
        })
        .collect();
    d.refused_whole(&calls);
    let _: SuggestionNamed = d.n.call(
        agent,
        verbs::SUGGESTION_WITHDRAW,
        &SuggestionNamed { suggestion: new },
    );
    let gone = d.suggestion(note, new);
    assert_eq!(
        (gone.state, gone.settled_by),
        (SuggestionState::Rejected, Some(d.scribe.person.0))
    );
    let token = d.token(note);
    assert_eq!(
        (
            token.revision,
            token.last_suggestion_id,
            token.open_request_ids.len()
        ),
        (7, Some(new), 0)
    );
    assert_eq!(token.recent_suggestions, [new, old, left, taken]);
    assert!(token.last_edit_version.is_some() && token.last_request_id.is_none());

    // A suggestion of an archived or a sealed note is not made, and an id nobody gave out is no note's.
    let last = d.suggest(note, "fox", "cat");
    d.n.status(None, verbs::ARCHIVE, note);
    d.refused_whole(&[
        (
            None,
            verbs::SUGGESTION_ACCEPT,
            ActArgs::Suggestion(last),
            words::ARCHIVED,
        ),
        (
            None,
            verbs::SUGGESTION_ACCEPT,
            ActArgs::Suggestion(id("nobody")),
            words::NO_SUCH_NOTE,
        ),
    ]);
    d.n.status(None, verbs::RESTORE, note);
    d.n.status(None, verbs::SEAL, note);
    d.refused_whole(&[(
        None,
        verbs::SUGGESTION_ACCEPT,
        ActArgs::Suggestion(last),
        words::SEALED,
    )]);
    let args = SuggestionListArgs {
        note,
        state: None,
        count: 0,
        after: None,
    };
    d.n.refuses(None, verbs::SUGGESTION_LIST, &args, words::REFUSED_BY_RULE);
}

#[test]
fn a_request_wakes_its_agent_once_and_the_same_word_for_another_is_refused() {
    let mut d = Desk::open();
    let note = d.note(TEXT);
    let args = d.about(note, "jumps over", EditMode::Suggest, "one");
    let request = d.asked(None, &args);
    let stands = d.content();
    assert_eq!(d.asked(None, &args), request);
    assert!(stands == d.content(), "asking again writes nothing");

    let deliveries: Vec<_> = stands
        .iter()
        .filter(|(key, _)| key.table == kinds::EDIT_DELIVERY)
        .collect();
    let [(at, row)] = deliveries[..] else {
        panic!("one delivery: {deliveries:?}")
    };
    #[derive(Serialize, Deserialize)]
    struct Delivery {
        contract: String,
        delivery_id: Id,
        request: Id,
        note: Id,
        sender: Id,
        recipient: Id,
    }
    let sent: Delivery = row.read_in_form().unwrap();
    let agent = d.scribe.person.0;
    assert_eq!(
        (sent.contract.as_str(), sent.request, sent.note),
        ("notes.edit_request.deliver", request, note)
    );
    assert_eq!(
        (sent.sender, sent.recipient, row.stamp.who),
        (d.n.v.owner_person().0, agent, sent.sender)
    );
    assert_eq!(
        at.key,
        [agent.to_stored(), sent.delivery_id.to_stored()].concat()
    );
    assert!(!holds(&row.body, "shorter") && !holds(&row.body, "jumps"));

    let other = |change: fn(&mut EditRequestArgs)| {
        let mut args = args.clone();
        change(&mut args);
        (
            None,
            verbs::EDIT_REQUEST,
            ActArgs::Request(args),
            words::CONFLICT,
        )
    };
    d.refused_whole(&[
        other(|a| a.instruction.push('!')),
        other(|a| a.len -= 1),
        other(|a| a.mode = EditMode::Direct),
    ]);
    // Another person's same word is their own request. A settled request still answers its id.
    let theirs = d.asked(d.cal, &args);
    assert_ne!(theirs, request);
    let _: EditRequestNamed = d.n.call(
        d.agent(),
        verbs::EDIT_REQUEST_ANSWER,
        &EditRequestAnswerArgs {
            request,
            words: "no".into(),
        },
    );
    d.n.edit(None, note, "moved on");
    assert_eq!(d.asked(None, &args), request);
    assert_eq!(d.n.rows(kinds::EDIT_DELIVERY), 2);
}

#[test]
fn a_request_is_for_a_live_agent_with_the_power_its_answer_needs() {
    let mut d = Desk::open();
    let note = d.note(TEXT);
    let home = d.n.at;
    let only = |d: &mut Desk, label: &str, powers: &[Name]| {
        let agent = d.n.v.let_in_agent(label, None);
        d.n.v
            .give(Holder::person(agent.person), None, powers, Reach::At(home));
        agent
    };
    let suggester = only(
        &mut d,
        "Suggester",
        &[powers::READ, verbs::BRIEF_VIEW, verbs::SUGGEST],
    );
    let blind = only(&mut d, "Blind", &[verbs::EDIT, verbs::SUGGEST]);
    let asker = only(
        &mut d,
        "Asker",
        &[powers::READ, verbs::BRIEF_VIEW, verbs::EDIT_REQUEST],
    );
    let to = |args: &EditRequestArgs, who: LetIn| EditRequestArgs {
        addressed: who.person.0,
        ..args.clone()
    };
    let [direct, suggest] =
        [EditMode::Direct, EditMode::Suggest].map(|mode| d.about(note, "jumps", mode, "matrix"));
    let cal = d.cal.unwrap();
    let no = |who: Who, args: EditRequestArgs| {
        (
            who,
            verbs::EDIT_REQUEST,
            ActArgs::Request(args),
            words::NOT_ALLOWED,
        )
    };
    d.refused_whole(&[
        no(None, to(&suggest, cal)),
        no(
            None,
            EditRequestArgs {
                addressed: id("nobody"),
                ..suggest.clone()
            },
        ),
        no(None, to(&direct, suggester)),
        no(None, to(&suggest, blind)),
        no(Some(asker), direct.clone()),
        (
            None,
            verbs::EDIT_REQUEST,
            ActArgs::Request(EditRequestArgs {
                follows: Some(id("none")),
                ..suggest.clone()
            }),
            words::REFUSED_BY_RULE,
        ),
        (
            None,
            verbs::EDIT_REQUEST,
            ActArgs::Request(EditRequestArgs {
                instruction: " ".into(),
                ..suggest.clone()
            }),
            words::REFUSED_BY_RULE,
        ),
        (
            None,
            verbs::EDIT_REQUEST,
            ActArgs::Request(EditRequestArgs {
                instruction: "x".repeat(8_193),
                ..suggest.clone()
            }),
            words::TOO_LONG,
        ),
        (
            None,
            verbs::EDIT_REQUEST,
            ActArgs::Request(EditRequestArgs {
                once_for: "x".repeat(257),
                ..suggest.clone()
            }),
            words::TOO_LONG,
        ),
    ]);
    d.asked(None, &to(&suggest, suggester));
    d.asked(Some(asker), &suggest);
    d.asked(d.cal, &direct);

    // Nobody asks themself. So a note locked by its writer, which no other agent is given, is asked about by nobody, and
    // another learns nothing of it.
    let agent = d.agent();
    let locked =
        d.n.write(agent, &by_agent(locked("observation", "Mine", TEXT)));
    let version =
        d.n.call::<_, NoteHead>(agent, verbs::HEAD_READ, &named(locked))
            .version;
    let about = EditRequestArgs {
        note: locked,
        at: version,
        ..suggest
    };
    d.refused_whole(&[no(agent, to(&about, suggester)), no(agent, about.clone())]);
    for who in [None, d.cal] {
        d.n.no_such_note(who, verbs::EDIT_REQUEST, &about);
        d.n.no_such_note(who, verbs::HEAD_READ, &named(locked));
        d.n.no_such_note(
            who,
            verbs::ATTACHMENT_VIEW,
            &AttachmentArgs {
                note: locked,
                pin: None,
            },
        );
    }
}

#[test]
fn only_the_asked_agent_settles_a_request_and_a_direct_change_lands_whole() {
    let mut d = Desk::open();
    let note = d.note(TEXT);
    let [direct, second, asked] = [
        ("jumps", EditMode::Direct),
        ("dog", EditMode::Direct),
        ("sleeps", EditMode::Suggest),
    ]
    .map(|(word, mode)| d.ask(note, word, mode, word));
    let other = Some(d.n.v.let_in_agent("Other", Some(d.n.at)));
    let agent = d.agent();
    let answers = |who, request| {
        (
            who,
            verbs::EDIT_REQUEST_ANSWER,
            ActArgs::Words(request, "done".into()),
            words::NOT_ALLOWED,
        )
    };
    let applies = |who, request, word| {
        (
            who,
            verbs::EDIT_REQUEST_APPLY,
            ActArgs::Words(request, "x".into()),
            word,
        )
    };
    let linked = |d: &mut Desk, request| {
        ActArgs::Suggest(SuggestArgs {
            request: Some(request),
            ..d.change(note, "fox", "cat")
        })
    };
    let (to_direct, to_asked) = (linked(&mut d, direct), linked(&mut d, asked));
    d.refused_whole(&[
        answers(None, direct),
        answers(other, direct),
        applies(None, direct, words::NOT_ALLOWED),
        applies(other, direct, words::NOT_ALLOWED),
        applies(agent, asked, words::NOT_ALLOWED),
        (agent, verbs::SUGGEST, to_direct, words::NOT_ALLOWED),
        (other, verbs::SUGGEST, to_asked, words::NOT_ALLOWED),
        (
            agent,
            verbs::EDIT_REQUEST_ANSWER,
            ActArgs::Words(direct, "  ".into()),
            words::REFUSED_BY_RULE,
        ),
        (
            agent,
            verbs::EDIT_REQUEST_ANSWER,
            ActArgs::Words(direct, "x".repeat(8_193)),
            words::TOO_LONG,
        ),
    ]);
    let edited: DocumentEdited = d.n.call(
        agent,
        verbs::EDIT_REQUEST_APPLY,
        &EditRequestApplyArgs {
            request: direct,
            insert: "leaps".into(),
        },
    );
    assert_eq!(d.text(note), TEXT.replace("jumps", "leaps"));
    let (seen, head) = (d.request(direct).request, d.head(note));
    assert_eq!(
        (seen.state, seen.applied_by, &seen.applied_version),
        (
            RequestState::Applied,
            Some(d.scribe.person.0),
            &edited.version
        )
    );
    assert_eq!(
        (head.editor, Some(&head.version), &head.last_edit_version),
        (d.scribe.person.0, edited.version.as_ref(), &edited.version)
    );
    let _: EditRequestNamed = d.n.call(
        agent,
        verbs::EDIT_REQUEST_ANSWER,
        &EditRequestAnswerArgs {
            request: second,
            words: "it is a dog".into(),
        },
    );
    let seen = d.request(second).request;
    assert_eq!(
        (seen.state, seen.answer.as_deref()),
        (RequestState::Answered, Some("it is a dog"))
    );
    assert_eq!(d.token(note).open_request_ids.len(), 1);
    d.refused_whole(&[
        applies(agent, direct, words::REQUEST_SETTLED),
        applies(agent, second, words::REQUEST_SETTLED),
        (
            agent,
            verbs::EDIT_REQUEST_ANSWER,
            ActArgs::Words(direct, "late".into()),
            words::REQUEST_SETTLED,
        ),
    ]);
    let args = EditRequestListArgs {
        note,
        state: Some(RequestState::Open),
        count: 9,
        after: None,
    };
    let open: Vec<EditRequestSeen> = d.n.call(None, verbs::EDIT_REQUEST_LIST, &args);
    assert_eq!(open.iter().map(|r| r.request).collect::<Vec<_>>(), [asked]);
    let args = EditRequestListArgs {
        note,
        state: None,
        count: 2,
        after: None,
    };
    let newest: Vec<EditRequestSeen> = d.n.call(None, verbs::EDIT_REQUEST_LIST, &args);
    assert_eq!(
        newest.iter().map(|r| r.request).collect::<Vec<_>>(),
        [asked, second]
    );
}

#[test]
fn a_direct_change_is_made_only_while_its_asker_could_make_it() {
    let mut d = Desk::open();
    let note = d.note(TEXT);
    let asker = d.n.v.let_in("Asker", None);
    let at = Reach::At(d.n.at);
    d.n.v.give(
        Holder::person(asker.person),
        None,
        &[powers::READ, verbs::BRIEF_VIEW, verbs::EDIT_REQUEST],
        at.clone(),
    );
    let edits =
        d.n.v
            .grant(Holder::person(asker.person), None, &[verbs::EDIT], at);
    let args = d.about(note, "jumps", EditMode::Direct, "one");
    let request = d.asked(Some(asker), &args);
    d.n.v.take_back(edits);
    let agent = d.agent();
    d.refused_whole(&[(
        agent,
        verbs::EDIT_REQUEST_APPLY,
        ActArgs::Words(request, "x".into()),
        words::NOT_ALLOWED,
    )]);
}

#[test]
fn no_more_than_32_requests_of_a_note_wait_at_once() {
    let mut d = Desk::open();
    let note = d.note(TEXT);
    let first = d.about(note, "jumps", EditMode::Suggest, "0");
    let nth = |n: usize| EditRequestArgs {
        once_for: n.to_string(),
        ..first.clone()
    };
    let requests: Vec<Id> = (0..32).map(|n| d.asked(None, &nth(n))).collect();
    d.refused_whole(&[(
        None,
        verbs::EDIT_REQUEST,
        ActArgs::Request(nth(32)),
        words::REFUSED_BY_RULE,
    )]);
    let _: EditRequestNamed = d.n.call(
        d.agent(),
        verbs::EDIT_REQUEST_ANSWER,
        &EditRequestAnswerArgs {
            request: requests[0],
            words: "no".into(),
        },
    );
    d.asked(None, &nth(32));
    assert_eq!(d.token(note).open_request_ids.len(), 32);
}

#[test]
fn an_archive_a_seal_and_an_approval_close_every_open_request_and_a_restore_opens_none() {
    let mut d = Desk::open();
    let agent = d.agent();
    let two = |d: &mut Desk, note| {
        [("jumps", EditMode::Direct), ("dog", EditMode::Suggest)]
            .map(|(word, mode)| d.ask(note, word, mode, word))
    };
    let closed = |d: &mut Desk, note, requests: [Id; 2], times: u64| {
        for request in requests {
            let seen = d.request(request).request;
            assert_eq!(
                (seen.state, seen.settled_at.is_some()),
                (RequestState::Closed, true)
            );
        }
        let token = d.token(note);
        assert_eq!(
            (token.open_request_ids.len(), token.archived_gen),
            (0, times)
        );
    };

    let archived = d.note(TEXT);
    let requests = two(&mut d, archived);
    d.n.status(None, verbs::ARCHIVE, archived);
    d.refused_whole(&[(
        agent,
        verbs::EDIT_REQUEST_APPLY,
        ActArgs::Words(requests[0], "x".into()),
        words::ARCHIVED,
    )]);
    d.n.status(None, verbs::RESTORE, archived);
    closed(&mut d, archived, requests, 1);
    d.refused_whole(&[(
        agent,
        verbs::EDIT_REQUEST_APPLY,
        ActArgs::Words(requests[0], "x".into()),
        words::REQUEST_SETTLED,
    )]);

    let sealed = d.note(TEXT);
    let requests = two(&mut d, sealed);
    let late = d.about(sealed, "fox", EditMode::Suggest, "late");
    d.n.status(None, verbs::SEAL, sealed);
    closed(&mut d, sealed, requests, 1);
    d.refused_whole(&[(
        None,
        verbs::EDIT_REQUEST,
        ActArgs::Request(late),
        words::SEALED,
    )]);

    // The core's own archive knows no request: the restore closes what it left.
    let core = d.note(TEXT);
    let requests = two(&mut d, core);
    d.core(None, Name::new("memory.archive"), &key(core));
    d.n.status(None, verbs::RESTORE, core);
    closed(&mut d, core, requests, 1);

    // An approval closes the draft's, and the note it takes the place of is moved with it.
    let rule = d.n.write(None, &note("conduct", "Rule", TEXT));
    let requests = two(&mut d, rule);
    d.n.status(None, verbs::APPROVE, rule);
    closed(&mut d, rule, requests, 1);
    let draft = d.n.edit(None, rule, "The fox jumps past the dog.").note;
    assert_ne!(draft, rule);
    let requests = two(&mut d, draft);
    d.n.status(None, verbs::APPROVE, draft);
    closed(&mut d, draft, requests, 1);
    assert_eq!(d.token(rule).archived_gen, 2);
}

#[test]
fn a_note_that_ages_closes_its_requests_and_is_still_proposed_for_its_delete() {
    let mut d = Desk::open();
    let aged = d.n.write(None, &aging(note("handoff", "Shift", TEXT), 60));
    let request = d.ask(aged, "jumps", EditMode::Suggest, "one");
    d.suggest(aged, "dog", "cat");
    d.n.days(68);
    assert_eq!(
        (d.n.rows(kinds::AGED), d.token(aged).open_request_ids.len()),
        (1, 0)
    );
    d.n.days(130);
    proposals(&mut d.n, None, &[(aged, Some("Shift"))]);
    d.n.status(None, verbs::RESTORE, aged);
    assert_eq!(d.state(request), RequestState::Closed);
}

#[test]
fn a_request_about_words_kept_from_a_reader_is_kept_from_them_too() {
    let mut d = Desk::open();
    let made = d.n.create(d.cal, &note("observation", "State", TEXT));
    let source = d.n.source("amaranth", level::SEALED, b"collab/source");
    d.n.replace_from(
        made.note,
        made.pin.unwrap(),
        source,
        "The fox jumps over amaranth.",
    );
    // The member is given the note's row and neither the text nor what stands on it: so no attachment of it either, with
    // a version named or with none.
    d.n.no_such_note(d.cal, verbs::HEAD_READ, &named(made.note));
    for pin in [None, Some(Version::of(made.pin))] {
        let args = AttachmentArgs {
            note: made.note,
            pin,
        };
        d.n.no_such_note(d.cal, verbs::ATTACHMENT_VIEW, &args);
        assert!(
            d.n.call::<_, NoteAttachmentView>(None, verbs::ATTACHMENT_VIEW, &args)
                .pin_valid
        );
    }
    let args = EditRequestArgs {
        offset: 19,
        len: 8,
        ..asks_of_the_start(&mut d.n, made.note, d.scribe)
    };
    let request = d.asked(None, &args);
    // The request copies the passage, so its row is written from the edit too, and nobody is given one without the other.
    let part = format!("/request/{}", request.to_hex());
    let row = RowKey::new(
        kinds::EDIT_REQUEST,
        [made.note.to_stored().as_slice(), part.as_bytes()].concat(),
    );
    let rows = d.n.snapshot();
    assert!(holds(&rows[&row].body, "amaranth"));
    let sources = postcard::take_from_bytes::<BTreeSet<RowKey>>(
        &rows[&RowKey::new(TABLE_LINEAGE, encode(&row))].body,
    )
    .unwrap()
    .0;
    assert!(
        sources.contains(&key(made.note))
            && sources
                .iter()
                .any(|key| key.table.as_str() == "memory.document")
    );
    let list = EditRequestListArgs {
        note: made.note,
        state: None,
        count: 9,
        after: None,
    };
    for who in [d.cal, d.agent()] {
        d.n.no_such_note(who, verbs::EDIT_REQUEST_READ, &EditRequestNamed { request });
        d.n.no_such_note(who, verbs::EDIT_REQUEST_LIST, &list);
    }
    // The member is not given the note's token, so his archive could not close the request: it is refused whole.
    let before = d.content();
    d.n.refusal(d.cal, verbs::ARCHIVE, &named(made.note));
    assert!(before == d.content(), "a refused archive wrote a row");
    assert_eq!(d.state(request), RequestState::Open);
    // The member archives it by the core's verb, which tells this pack nothing; the restore closes what was open.
    d.core(d.cal, Name::new("memory.archive"), &key(made.note));
    assert_eq!(d.n.status(None, verbs::RESTORE, made.note), Status::Active);
    assert_eq!(d.state(request), RequestState::Closed);
}

fn asks_of_the_start(n: &mut Notes, note: Id, scribe: LetIn) -> EditRequestArgs {
    let at = n
        .call::<_, NoteHead>(None, verbs::HEAD_READ, &named(note))
        .version;
    EditRequestArgs {
        note,
        at,
        offset: 0,
        len: 3,
        addressed: scribe.person.0,
        instruction: "shorter".into(),
        mode: EditMode::Suggest,
        follows: None,
        once_for: "one".into(),
    }
}

const SAID: [&str; 7] = [
    "quagga",
    "instructs",
    "explains",
    "proposes",
    "answers-so",
    "declines",
    "applied-so",
];

/// A note of `writer` with a row of each of the seven kinds, and words of its own in each that holds words.
fn worked_on(d: &mut Desk, writer: Who, note: Id) {
    let agent = d.agent();
    let version = |d: &mut Desk| {
        d.n.call::<_, NoteHead>(writer, verbs::HEAD_READ, &named(note))
            .version
    };
    let ask = |d: &mut Desk, offset, mode, once: &str| {
        let args = EditRequestArgs {
            note,
            at: version(d),
            offset,
            len: 6,
            addressed: d.scribe.person.0,
            instruction: "instructs".into(),
            mode,
            follows: None,
            once_for: once.into(),
        };
        d.asked(writer, &args)
    };
    let suggest = |d: &mut Desk, request: Option<Id>| {
        let args = SuggestArgs {
            entity: note,
            at: version(d),
            offset: 0,
            remove: 6,
            insert: "proposes".into(),
            request,
            reason: Some("explains".into()),
            replaces: None,
        };
        d.suggested(&args)
    };
    // Of the agent's own locked note nobody asks the agent: it has suggestions alone.
    let asks = writer.is_none_or(|who| who.person != d.scribe.person);
    let asked = asks.then(|| {
        [
            ask(d, 0, EditMode::Suggest, "a"),
            ask(d, 0, EditMode::Suggest, "b"),
            ask(d, 7, EditMode::Direct, "c"),
        ]
    });
    suggest(d, asked.map(|asked| asked[0]));
    let refused = suggest(d, None);
    let _: SuggestionNamed = d.n.call(
        writer,
        verbs::SUGGESTION_REJECT,
        &SuggestionRejectArgs {
            suggestion: refused,
            reason: Some("declines".into()),
        },
    );
    let Some([_, answered, applied]) = asked else {
        return;
    };
    let _: EditRequestNamed = d.n.call(
        agent,
        verbs::EDIT_REQUEST_ANSWER,
        &EditRequestAnswerArgs {
            request: answered,
            words: "answers-so".into(),
        },
    );
    let _: DocumentEdited = d.n.call(
        agent,
        verbs::EDIT_REQUEST_APPLY,
        &EditRequestApplyArgs {
            request: applied,
            insert: "applied-so".into(),
        },
    );
}

#[test]
fn an_erase_of_a_note_takes_every_row_and_word_asked_or_suggested_of_it() {
    let mut d = Desk::open();
    let agent = d.agent();
    let kept = d.note("quokka second");
    worked_on(&mut d, None, kept);
    let stands: Vec<usize> = kinds::COLLAB
        .iter()
        .map(|kind| d.n.rows(kind.clone()))
        .collect();
    assert_eq!(stands, [3, 3, 2, 2, 3, 1, 1]);
    // What the kept note says is not among the words looked for below, but for what both hold.
    for (writer, args, rows_of_it) in [
        (None, note("observation", "Open", "quagga second"), 15),
        (
            agent,
            by_agent(locked("observation", "Mine", "quagga second")),
            6,
        ),
    ] {
        let gone = d.n.write(writer, &args);
        worked_on(&mut d, writer, gone);
        let rows = d.n.snapshot();
        let of_note = |key: &RowKey, row: &Row| {
            let id = gone.to_stored();
            kinds::COLLAB.contains(&key.table)
                && (key.key.starts_with(&id) || holds_id(&row.body, gone))
        };
        let on_it: Vec<_> = rows.iter().filter(|(key, row)| of_note(key, row)).collect();
        assert_eq!(on_it.len(), rows_of_it);
        let readers = writer.map(|who| Readers::named([who.person.0]));
        for (at, row) in &on_it {
            let lineage = &rows[&RowKey::new(TABLE_LINEAGE, encode(*at))];
            let sources = postcard::take_from_bytes::<BTreeSet<RowKey>>(&lineage.body)
                .unwrap()
                .0;
            assert!(
                sources.contains(&key(gone)),
                "{at:?} is written from its note"
            );
            assert_eq!(row.readers, readers, "{at:?} is read by who reads the note");
        }
        let before: Vec<Vec<String>> = SAID.iter().map(|word| d.n.holding(word)).collect();
        assert!(
            before.iter().all(|tables| !tables.is_empty()),
            "each word stands first: {before:?}"
        );
        d.n.v.erase(&key(gone), home());
        let counts: Vec<usize> = kinds::COLLAB
            .iter()
            .map(|kind| d.n.rows(kind.clone()))
            .collect();
        assert_eq!(counts, stands, "the other note's rows stay, this one's go");
        let after = d.n.snapshot();
        assert!(
            !after.iter().any(|(key, row)| of_note(key, row)),
            "no row points at the erased note"
        );
        for (at, _) in on_it {
            assert!(
                !after.contains_key(&RowKey::new(TABLE_LINEAGE, encode(at))),
                "no lineage of {at:?}"
            );
        }
        assert_eq!(d.n.holding("quagga"), Vec::<String>::new());
    }
    d.n.v.erase(&key(kept), home());
    for kind in kinds::COLLAB {
        assert_eq!(d.n.rows(kind.clone()), 0, "{kind}");
    }
    for word in SAID.into_iter().chain(["quokka"]) {
        assert_eq!(d.n.holding(word), Vec::<String>::new(), "{word}");
    }
}

/// Whether a stored form names the id, in bytes or in the hex a named form writes it in.
fn holds_id(body: &[u8], id: Id) -> bool {
    let stored = id.to_stored();
    body.windows(stored.len()).any(|at| at == stored) || holds(body, &id.to_hex())
}

#[test]
fn a_page_that_watches_a_note_is_told_of_every_change_and_of_no_word() {
    let mut d = Desk::open();
    let scribe = d.scribe;
    d.n.grant(scribe, &[EDIT_DOCUMENT]);
    let note = d.note("quagga second");
    let mut last = d.watch(None, note);
    assert_eq!(
        (last.head().revision, last.head().suggestions.len()),
        (0, 0)
    );
    let quiet = d.note("another");
    d.n.edit(None, quiet, "another one");
    // Memory's own read of a text leans on every lineage there is; no row of the other note wakes this page.
    assert!(
        d.woken(&last)
            .is_subset(&BTreeSet::from(["memory.lineage".to_owned()]))
    );
    assert_eq!(d.watch(None, note).output(), last.output());

    // The core's own edit, by an agent: nothing of this pack ran, and the page still hears of it.
    let splice = DocumentEditForm::splice(
        EntityId(note),
        0,
        0,
        "raw ".into(),
        Source::Generated,
        vec![],
    );
    let edited: CoreEdited = decode(&d.core(Some(scribe), EDIT_DOCUMENT, &splice));
    assert!(d.woken(&last).contains("memory.document"));
    let now = d.watch(None, note);
    let (was, head) = (last.head(), now.head());
    assert_ne!(head.version, was.version);
    assert_eq!(
        (head.pin, head.editor, head.revision),
        (edited.pin, scribe.person.0, was.revision)
    );
    assert!(head.edited > was.edited);
    last = now;

    // Every verb that changes a request or a suggestion moves the revision by one.
    let mut told = |d: &mut Desk, what: &str| -> NoteHead {
        assert!(
            d.woken(&last).contains("notes.collab_token"),
            "{what} wakes the page"
        );
        let now = d.watch(None, note);
        assert_eq!(now.head().revision, last.head().revision + 1, "{what}");
        for word in SAID {
            assert!(
                !holds(now.output(), word),
                "{what}: the page is told {word:?}"
            );
        }
        last = now;
        last.head()
    };
    let agent = Some(scribe);
    let asks = |d: &mut Desk, word: &str, mode, once: &str| {
        let args = EditRequestArgs {
            instruction: "instructs".into(),
            ..d.about(note, word, mode, once)
        };
        d.asked(None, &args)
    };
    let request = asks(&mut d, "raw", EditMode::Direct, "a");
    let head = told(&mut d, "a request");
    let [pulse] = &head.requests[..] else {
        panic!("{head:?}")
    };
    assert_eq!(
        (pulse.request_id, pulse.state, pulse.addressed, pulse.mode),
        (
            request,
            RequestState::Open,
            scribe.person.0,
            EditMode::Direct
        )
    );
    let _: DocumentEdited = d.n.call(
        agent,
        verbs::EDIT_REQUEST_APPLY,
        &EditRequestApplyArgs {
            request,
            insert: "applied-so".into(),
        },
    );
    let head = told(&mut d, "an apply");
    assert_eq!(
        (head.requests[0].state, head.last_edit_version.as_ref()),
        (RequestState::Applied, Some(&head.version))
    );
    let request = asks(&mut d, "second", EditMode::Suggest, "b");
    told(&mut d, "a second request");
    let _: EditRequestNamed = d.n.call(
        agent,
        verbs::EDIT_REQUEST_ANSWER,
        &EditRequestAnswerArgs {
            request,
            words: "answers-so".into(),
        },
    );
    assert_eq!(told(&mut d, "an answer").last_request_id, Some(request));
    let make = |d: &mut Desk| {
        let args = SuggestArgs {
            reason: Some("explains".into()),
            ..d.change(note, "second", "proposes")
        };
        d.suggested(&args)
    };
    let suggestion = make(&mut d);
    let head = told(&mut d, "a suggestion");
    let [pulse] = &head.suggestions[..] else {
        panic!("{head:?}")
    };
    assert_eq!(
        (pulse.suggestion_id, pulse.state, pulse.by),
        (suggestion, SuggestionState::Open, scribe.person.0)
    );
    let _: SuggestionNamed = d.n.call(
        None,
        verbs::SUGGESTION_REJECT,
        &SuggestionRejectArgs {
            suggestion,
            reason: Some("declines".into()),
        },
    );
    assert_eq!(
        told(&mut d, "a reject").suggestions[0].state,
        SuggestionState::Rejected
    );
    let suggestion = make(&mut d);
    told(&mut d, "a second suggestion");
    let _: SuggestionNamed = d.n.call(
        agent,
        verbs::SUGGESTION_WITHDRAW,
        &SuggestionNamed { suggestion },
    );
    told(&mut d, "a withdraw");
    let suggestion = make(&mut d);
    told(&mut d, "a third suggestion");
    d.accept(suggestion);
    let head = told(&mut d, "an accept");
    assert_eq!(
        (head.last_suggestion_id, head.last_edit_version.as_ref()),
        (Some(suggestion), Some(&head.version))
    );
    asks(&mut d, "quagga", EditMode::Suggest, "c");
    told(&mut d, "a third request");
    d.n.status(None, verbs::SEAL, note);
    assert!(
        told(&mut d, "a seal")
            .requests
            .iter()
            .all(|pulse| pulse.state != RequestState::Open)
    );
    d.n.status(None, verbs::ARCHIVE, note);
    assert!(d.woken(&last).contains("notes.collab_token"));
    assert!(
        matches!(d.watch(None, note).eval, SubscriptionEval::Refused { refusal, .. } if refusal.word == words::ARCHIVED)
    );
}

#[test]
fn a_page_of_a_reader_whose_power_is_taken_back_is_refused() {
    let mut d = Desk::open();
    let note = d.note(TEXT);
    let reader = d.n.v.let_in("Reader", None);
    let grant = d.n.v.grant(
        Holder::person(reader.person),
        None,
        &[powers::READ, verbs::BRIEF_VIEW],
        Reach::At(d.n.at),
    );
    assert_eq!(d.watch(Some(reader), note).head().note, note);
    d.n.v.take_back(grant);
    let after = d.watch(Some(reader), note);
    assert!(
        matches!(after.eval, SubscriptionEval::Refused { .. }),
        "{:?}",
        after.eval
    );
}

#[test]
fn an_attachment_shows_what_a_message_needs_and_names_the_row_that_tells_of_an_erase() {
    let mut d = Desk::open();
    let note = d.note(TEXT);
    let birth = d.head(note).version;
    let view = |d: &mut Desk, who: Who, pin: Option<Version>| -> NoteAttachmentView {
        d.n.call(who, verbs::ATTACHMENT_VIEW, &AttachmentArgs { note, pin })
    };
    d.n.edit(None, note, "another text");
    let cal = d.cal;
    let shown = view(&mut d, cal, Some(birth.clone()));
    assert_eq!(
        (
            shown.note,
            shown.title.as_str(),
            shown.kind.as_str(),
            shown.place
        ),
        (note, "State", "observation", home())
    );
    assert!(shown.shared_at_place && shown.pin_valid);
    assert!(d.n.snapshot().contains_key(&shown.witness_key));
    assert!(view(&mut d, None, None).pin_valid);
    // One that is none of the note's own line is refused, with nothing of the note: none at all, of no note, of another.
    let elsewhere = d.note("elsewhere");
    let foreign = d.head(elsewhere).version;
    let mut turned = Version::of([birth.heads[0], foreign.heads[0]]);
    turned.heads.reverse();
    let mixed = Version::of([birth.heads[0], foreign.heads[0]]);
    for bad in [
        Version::default(),
        Version::of([OpId(id("no such edit"))]),
        foreign,
        turned,
        mixed,
    ] {
        d.n.refuses(
            None,
            verbs::ATTACHMENT_VIEW,
            &AttachmentArgs {
                note,
                pin: Some(bad),
            },
            words::ANCHOR_INVALID,
        );
    }
    // Every version it ever stood at is its own, also one whose every character is gone since.
    let mut pins = vec![birth.clone()];
    for text in ["a third", "", "a fourth"] {
        d.n.edit(None, note, text);
        pins.push(d.head(note).version);
    }
    for pin in pins {
        assert!(view(&mut d, None, Some(pin)).pin_valid);
    }
    let agent = d.agent();
    let private =
        d.n.write(agent, &by_agent(locked("observation", "Mine", TEXT)));
    let args = AttachmentArgs {
        note: private,
        pin: None,
    };
    let shown: NoteAttachmentView = d.n.call(agent, verbs::ATTACHMENT_VIEW, &args);
    assert!(
        !shown.shared_at_place,
        "a locked note is shared with nobody"
    );
    // Every way a note is born leaves its witness: a draft of an approved one, and a pad.
    let rule =
        d.n.write(None, &super::laboratory::note("conduct", "Rule", TEXT));
    d.n.status(None, verbs::APPROVE, rule);
    d.n.edit(None, rule, "another rule");
    let _: PadState =
        d.n.call(None, verbs::PAD_OPEN, &PadOpenArgs { run: id("run") });
    assert_eq!(d.n.rows(kinds::WITNESS), 6);
    d.n.v.erase(&key(note), home());
    assert_eq!(d.n.rows(kinds::WITNESS), 5);
}

#[test]
fn an_erase_of_one_edit_takes_the_copies_of_its_words_and_stops_no_archive() {
    let mut d = Desk::open();
    let note = d.note("The fox jumps.");
    let typed = d.n.edit(None, note, "The fox zebra jumps.").pin.unwrap();
    let request = d.ask(note, "zebra", EditMode::Suggest, "one");
    let suggestion = d.suggest(note, "zebra", "okapi");
    let beside = d.suggest(note, "The", "A");
    d.n.v.erase(&document_op_key(EntityId(note), typed), home());
    assert_eq!(d.n.holding("zebra"), Vec::<String>::new());
    let agent = d.agent();
    d.refused_whole(&[
        (
            None,
            verbs::SUGGESTION_ACCEPT,
            ActArgs::Suggestion(suggestion),
            words::NO_SUCH_NOTE,
        ),
        (
            agent,
            verbs::EDIT_REQUEST_ANSWER,
            ActArgs::Words(request, "no".into()),
            words::NO_SUCH_NOTE,
        ),
    ]);
    assert_eq!(
        (d.text(note).as_str(), d.suggestion(note, beside).state),
        ("The fox jumps.", SuggestionState::Open)
    );
    d.accept(beside);
    assert_eq!(d.n.status(None, verbs::ARCHIVE, note), Status::Archived);
    assert_eq!(d.n.status(None, verbs::RESTORE, note), Status::Active);
    assert_eq!(d.token(note).open_request_ids.len(), 0);
}

#[test]
fn a_suggestion_that_answers_a_request_is_about_the_requests_own_passage() {
    let mut d = Desk::open();
    let agent = d.agent();
    let note = d.note(TEXT);
    let request = d.ask(note, "jumps over", EditMode::Suggest, "one");
    let asked = d.request(request).request;
    assert_eq!(
        (asked.offset, asked.len),
        (place_of(TEXT, "jumps over"), 10)
    );
    let attested = SuggestArgs {
        entity: note,
        at: asked.at.clone(),
        offset: asked.offset,
        remove: asked.len,
        insert: "clears".into(),
        request: Some(request),
        reason: None,
        replaces: None,
    };
    d.types(note, &["Now: The fox jumps over the dog. The fox sleeps."]);
    let now = d.change(note, "jumps over", "clears");
    let linked = |args: SuggestArgs| SuggestArgs {
        request: Some(request),
        ..args
    };
    let dog = linked(d.change(note, "dog", "cat"));
    let no = |args: SuggestArgs| {
        (
            agent,
            verbs::SUGGEST,
            ActArgs::Suggest(args),
            words::ANCHOR_INVALID,
        )
    };
    d.refused_whole(&[
        no(dog),
        // The place of one version under the name of the other, a part of the passage, and more than it.
        no(SuggestArgs {
            at: now.at.clone(),
            ..attested.clone()
        }),
        no(SuggestArgs {
            offset: now.offset,
            ..attested.clone()
        }),
        no(SuggestArgs {
            remove: 5,
            ..attested.clone()
        }),
        no(linked(SuggestArgs {
            remove: 14,
            ..now.clone()
        })),
    ]);
    assert_eq!(d.state(request), RequestState::Open);
    for (args, once) in [(attested, None), (now, Some("two"))] {
        let request = once.map_or(request, |once| {
            d.ask(note, "jumps over", EditMode::Suggest, once)
        });
        let suggestion = d.suggested(&SuggestArgs {
            request: Some(request),
            ..args
        });
        let row = d.suggestion(note, suggestion);
        assert_eq!(
            (row.before.as_str(), row.now),
            (
                "jumps over",
                Some(TextRange {
                    offset: 13,
                    len: 10
                })
            )
        );
        assert_eq!(d.state(request), RequestState::Suggested);
    }
    // Once the passage is gone, no suggestion settles its request, whatever it is about.
    let gone = d.ask(note, "dog", EditMode::Suggest, "three");
    let was = d.request(gone).request;
    d.types(note, &["Now: The fox jumps over the dig. The fox sleeps."]);
    let fox = SuggestArgs {
        request: Some(gone),
        ..d.change(note, "fox", "cat")
    };
    let old = SuggestArgs {
        at: was.at,
        offset: was.offset,
        remove: was.len,
        ..fox.clone()
    };
    d.refused_whole(&[fox, old].map(|args| {
        (
            agent,
            verbs::SUGGEST,
            ActArgs::Suggest(args),
            words::SUGGESTION_STALE,
        )
    }));
    assert_eq!(d.state(gone), RequestState::Open);
}

#[test]
fn a_retry_and_a_change_ask_anew_who_may_and_a_settled_request_still_answers_its_id() {
    for (taken, direct) in [
        (verbs::EDIT, true),
        (verbs::BRIEF_VIEW, true),
        (verbs::BRIEF_VIEW, false),
    ] {
        for of_the_asker in [true, false] {
            let mut d = Desk::open();
            let (note, at) = (d.note(TEXT), Reach::At(d.n.at));
            let [asker, asked] = [
                d.n.v.let_in("Asker", None),
                d.n.v.let_in_agent("Asked", None),
            ];
            let mut grants = BTreeMap::new();
            for who in [asker, asked] {
                let rest = [
                    powers::READ,
                    verbs::EDIT_REQUEST,
                    verbs::EDIT_REQUEST_ANSWER,
                    verbs::SUGGEST,
                ];
                d.n.v
                    .give(Holder::person(who.person), None, &rest, at.clone());
                for power in [verbs::EDIT, verbs::BRIEF_VIEW] {
                    let grant = d.n.v.grant(
                        Holder::person(who.person),
                        None,
                        std::slice::from_ref(&power),
                        at.clone(),
                    );
                    grants.insert((who.person.0, power.to_string()), grant);
                }
            }
            let mode = if direct {
                EditMode::Direct
            } else {
                EditMode::Suggest
            };
            let args = EditRequestArgs {
                addressed: asked.person.0,
                ..d.about(note, "jumps", mode, "one")
            };
            let request = d.asked(Some(asker), &args);
            let other = EditRequestArgs {
                instruction: "another".into(),
                ..args.clone()
            };
            d.refused_whole(&[(
                Some(asker),
                verbs::EDIT_REQUEST,
                ActArgs::Request(other.clone()),
                words::CONFLICT,
            )]);
            let loses = if of_the_asker { asker } else { asked };
            let grant = grants.remove(&(loses.person.0, taken.to_string())).unwrap();
            d.n.v.take_back(grant);
            // Neither the id nor that one stands is told.
            let no = |args| {
                (
                    Some(asker),
                    verbs::EDIT_REQUEST,
                    ActArgs::Request(args),
                    words::NOT_ALLOWED,
                )
            };
            d.refused_whole(&[no(args.clone()), no(other)]);
            if of_the_asker && direct {
                d.refused_whole(&[(
                    Some(asked),
                    verbs::EDIT_REQUEST_APPLY,
                    ActArgs::Words(request, "x".into()),
                    words::NOT_ALLOWED,
                )]);
            }
            let holder = Holder::person(loses.person);
            d.n.v.give(holder, None, &[taken.clone()], at.clone());
            assert_eq!(d.asked(Some(asker), &args), request);
            // Settled by a seal: the same call still answers its id, and nothing is answered any more.
            d.n.status(None, verbs::SEAL, note);
            assert_eq!(d.asked(Some(asker), &args), request);
            let late = ActArgs::Words(request, "late".into());
            d.refused_whole(&[(Some(asked), verbs::EDIT_REQUEST_ANSWER, late, words::SEALED)]);
        }
    }
}

#[test]
fn what_was_asked_and_suggested_of_a_note_is_read_at_its_own_place() {
    let mut d = Desk::open();
    let note = d.note(TEXT);
    let request = d.ask(note, "jumps", EditMode::Suggest, "one");
    d.suggest(note, "dog", "cat");
    let above = d.n.at;
    let below = d.n.v.start_project("Orchard", above.world);
    d.n.at = below;
    let inner = d.note(TEXT);
    d.n.at = above;
    let all = SuggestionListArgs {
        note: inner,
        state: None,
        count: 9,
        after: None,
    };
    let asked = EditRequestListArgs {
        note: inner,
        state: None,
        count: 9,
        after: None,
    };
    d.n.refuses(None, verbs::HEAD_READ, &named(inner), words::NOT_ALLOWED);
    d.n.refuses(None, verbs::SUGGESTION_LIST, &all, words::NOT_ALLOWED);
    d.n.refuses(None, verbs::EDIT_REQUEST_LIST, &asked, words::NOT_ALLOWED);
    d.n.at = below;
    let head: NoteHead = d.n.call(None, verbs::HEAD_READ, &named(inner));
    assert_eq!(head.note, inner);
    d.n.no_such_note(
        None,
        verbs::EDIT_REQUEST_READ,
        &EditRequestNamed { request },
    );
}

#[test]
fn a_long_history_keeps_what_is_open_listed_and_its_page_short() {
    let mut d = Desk::open();
    let note = d.note(TEXT);
    let waits = d.ask(note, "fox", EditMode::Suggest, "waits");
    let change = d.change(note, "dog", "cat");
    let first = d.suggested(&change);
    let about = d.about(note, "jumps", EditMode::Suggest, "");
    let agent = d.agent();
    for n in 0..71 {
        let request = d.asked(
            None,
            &EditRequestArgs {
                once_for: format!("n{n}"),
                ..about.clone()
            },
        );
        let words = "no".to_owned();
        let _: EditRequestNamed = d.n.call(
            agent,
            verbs::EDIT_REQUEST_ANSWER,
            &EditRequestAnswerArgs { request, words },
        );
        let suggestion = d.suggested(&change);
        let _: SuggestionNamed = d.n.call(
            None,
            verbs::SUGGESTION_REJECT,
            &SuggestionRejectArgs {
                suggestion,
                reason: None,
            },
        );
    }
    let head = d.head(note);
    assert_eq!((head.requests.len(), head.suggestions.len()), (64, 64));
    assert!(head.requests.iter().all(|pulse| pulse.request_id != waits));
    assert!(
        head.suggestions
            .iter()
            .all(|pulse| pulse.suggestion_id != first)
    );
    assert!(
        head.requests
            .is_sorted_by_key(|pulse| std::cmp::Reverse(pulse.at))
    );
    let token = d.token(note);
    assert_eq!(
        (token.open_request_ids, token.open_suggestion_ids),
        (vec![waits], vec![first])
    );
    let open = EditRequestListArgs {
        note,
        state: Some(RequestState::Open),
        count: 1,
        after: None,
    };
    let open: Vec<EditRequestSeen> = d.n.call(None, verbs::EDIT_REQUEST_LIST, &open);
    assert_eq!(
        open.iter().map(|row| row.request).collect::<Vec<_>>(),
        [waits]
    );
    assert_eq!(
        d.suggestions(note, Some(SuggestionState::Open), 1, None),
        [first]
    );
    // Every open one and the last 64 that moved.
    let args = SuggestionListArgs {
        note,
        state: None,
        count: 100,
        after: None,
    };
    let all: Vec<NoteSuggestion> = d.n.call(None, verbs::SUGGESTION_LIST, &args);
    assert_eq!((all.len(), all.last().unwrap().suggestion), (65, first));
    assert!(all.is_sorted_by_key(|row| std::cmp::Reverse(row.written)));
    // Its words go: it is as far back as before, and is found as what it is now.
    d.types(note, &["The fox jumps over the cow. The fox sleeps."]);
    assert_eq!(
        d.suggestions(note, Some(SuggestionState::Open), 9, None),
        []
    );
    assert_eq!(
        d.suggestions(note, Some(SuggestionState::Stale), 9, None),
        [first]
    );
    d.n.status(None, verbs::ARCHIVE, note);
    d.n.status(None, verbs::RESTORE, note);
    assert_eq!(d.state(waits), RequestState::Closed);
    assert_eq!(d.head(note).requests[0].request_id, waits);
}

#[test]
fn a_list_goes_on_page_after_page_to_its_end() {
    let mut d = Desk::open();
    let note = d.note(TEXT);
    let change = d.change(note, "dog", "cat");
    let mut suggestions: Vec<Id> = (0..3).map(|_| d.suggested(&change)).collect();
    let mut requests: Vec<Id> = (0..3)
        .map(|n| d.ask(note, "fox", EditMode::Suggest, &format!("n{n}")))
        .collect();
    // A settled one of each, the newest: a page of the open ones does not count it.
    let suggestion = d.suggested(&change);
    let _: SuggestionNamed = d.n.call(
        None,
        verbs::SUGGESTION_REJECT,
        &SuggestionRejectArgs {
            suggestion,
            reason: None,
        },
    );
    suggestions.reverse();
    requests.reverse();
    d.n.v.put_setting(keys::LIST_COUNT_MAX, Value::Int(1));
    let open = Some(SuggestionState::Open);
    let (mut told, mut after) = (Vec::new(), None);
    // The Setting cuts the page, whatever is asked for.
    while let [one] = d.suggestions(note, open, 50, after)[..] {
        told.push(one);
        after = Some(one);
        assert!(told.len() < 9);
    }
    assert_eq!(told, suggestions);
    let (mut told, mut after) = (Vec::new(), None);
    loop {
        let args = EditRequestListArgs {
            note,
            state: Some(RequestState::Open),
            count: 50,
            after,
        };
        let page: Vec<EditRequestSeen> = d.n.call(None, verbs::EDIT_REQUEST_LIST, &args);
        assert!(page.len() <= 1 && told.len() < 9);
        let Some(one) = page.first() else { break };
        told.push(one.request);
        after = Some(one.request);
    }
    assert_eq!(told, requests);
    // What the same list does not hold has nothing after it: a settled one among the open, and no suggestion at all.
    for not_there in [suggestion, note] {
        assert_eq!(d.suggestions(note, open, 1, Some(not_there)), []);
    }
}

#[test]
fn no_more_than_64_suggestions_of_a_note_are_open_at_once_and_one_still_takes_anothers_place() {
    let mut d = Desk::open();
    let note = d.note(TEXT);
    let change = d.change(note, "dog", "cat");
    let first = d.suggested(&change);
    for _ in 1..64 {
        d.suggested(&change);
    }
    let agent = d.agent();
    d.refused_whole(&[(
        agent,
        verbs::SUGGEST,
        ActArgs::Suggest(change.clone()),
        words::REFUSED_BY_RULE,
    )]);
    let second = d.suggested(&SuggestArgs {
        replaces: Some(first),
        ..change.clone()
    });
    assert_eq!(d.suggestion(note, first).state, SuggestionState::Replaced);
    let open = d.token(note).open_suggestion_ids;
    assert_eq!((open.len(), open.last()), (64, Some(&second)));
    assert!(!open.contains(&first));
    d.refused_whole(&[(
        agent,
        verbs::SUGGEST,
        ActArgs::Suggest(change.clone()),
        words::REFUSED_BY_RULE,
    )]);
    // Each way to settle one makes room for one.
    let _: SuggestionNamed = d.n.call(
        agent,
        verbs::SUGGESTION_WITHDRAW,
        &SuggestionNamed { suggestion: second },
    );
    let third = d.suggested(&change);
    let _: SuggestionNamed = d.n.call(
        None,
        verbs::SUGGESTION_REJECT,
        &SuggestionRejectArgs {
            suggestion: third,
            reason: None,
        },
    );
    let fourth = d.suggested(&change);
    d.accept(fourth);
    assert_eq!(d.token(note).open_suggestion_ids.len(), 63);
}
