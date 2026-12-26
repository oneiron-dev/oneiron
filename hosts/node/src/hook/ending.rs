use super::*;

/// The arguments of `notes.list` for the notes written or revised from `at` on.
fn edited_since(at: &Value) -> String {
    json!({
        "kind": null,
        "tag": null,
        "about": null,
        "count": null,
        "order": "edited",
        "since": at.as_u64(),
    })
    .to_string()
}

/// The note IDs named on a formatted `wrote:` line.
fn booked_ids(wrote: &str) -> Vec<String> {
    wrote
        .trim()
        .strip_prefix(WROTE)
        .into_iter()
        .flat_map(|rest| rest.split(", "))
        .filter_map(|item| item.split_once(' ').map(|(_, id)| id.to_owned()))
        .filter(|id| !id.is_empty())
        .collect()
}

impl Hook {
    fn wrote_since(
        &self,
        person: &Value,
        at: &Value,
        session: Option<&str>,
        took: &[String],
        excluded: &BTreeSet<String>,
    ) -> String {
        let Ok(listed) = self.call("notes.list", &edited_since(at)) else {
            return String::new();
        };
        self.wrote_in(&listed, person, at, u64::MAX, session, took, excluded)
    }

    /// The `wrote:` line of `turn`, which `session` left open at `place`: what the session wrote in it `until` then
    /// (milliseconds), omitting notes in `excluded` already booked by another turn. A door that refuses the list names
    /// nothing, as at an end; one that does not answer is an error, and the turn is closed later.
    pub(super) fn wrote_until(
        &self,
        place: Option<&str>,
        turn: &Value,
        until: u64,
        session: &str,
        took: &[String],
        excluded: &BTreeSet<String>,
    ) -> Result<String, String> {
        let (person, at) = (&turn["row"]["author"], &turn["row"]["at"]);
        match self.call_at(place, "notes.list", &edited_since(at)) {
            Ok(listed) => {
                Ok(self.wrote_in(&listed, person, at, until, Some(session), took, excluded))
            }
            Err(e) if refusal_code(&e).is_some_and(|code| !code.starts_with("host.")) => {
                Ok(String::new())
            }
            Err(e) => Err(e),
        }
    }

    /// The `wrote:` line of the notes `listed` that `person` wrote or revised between `at` and `until`, those the
    /// session may name and not already booked by another turn (`excluded`).
    #[allow(clippy::too_many_arguments)]
    fn wrote_in(
        &self,
        listed: &Value,
        person: &Value,
        at: &Value,
        until: u64,
        session: Option<&str>,
        took: &[String],
        excluded: &BTreeSet<String>,
    ) -> String {
        let since =
            |moment: &Value| moment.as_u64() >= at.as_u64() && moment.as_u64() <= Some(until);
        // A note another session of the key wrote is that session's, however near in time; a session that noted its
        // own writes books those alone.
        let bookable = bookable_taking(self.folder.as_deref(), session, took);
        let mut wrote: Vec<(u64, String)> = listed["output"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| {
                let moment = if &n["editor"] == person && since(&n["edited"]) {
                    &n["edited"]
                } else if &n["writer"] == person && since(&n["written"]) {
                    &n["written"]
                } else {
                    return None;
                };
                let id = text_of(&n["note"]);
                if excluded.contains(&id) || !bookable.books(&id) {
                    return None;
                }
                Some((
                    moment.as_u64().unwrap_or(0),
                    format!("{} {}", text_of(&n["kind"]), text_of(&n["note"])),
                ))
            })
            .collect();
        wrote.sort();
        match wrote.is_empty() {
            true => String::new(),
            false => format!(
                "\n{WROTE}{}",
                wrote
                    .into_iter()
                    .map(|(_, n)| n)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    /// THE END WITHOUT A START BOOKS ITS WRITES (row hole-end-without-start-books-its-writes): the `wrote:` line of an
    /// end that keeps a turn of its own, having found no open turn of its own in the room (`turns`, the whole room it
    /// read): the notes its session noted ([`noted_without_turn`]) that no turn of the room names yet, each once,
    /// oldest first; nothing when there is none. The notes are asked for since the person's newest turn that no door
    /// start opened (none in the room: every note), and only when there is one to name. What was written in a turn that
    /// waits to be closed as cut is named there ([`resumed::interrupted_until`]).
    fn wrote_without_turn(
        &self,
        person: &Value,
        session: Option<&str>,
        asked: Option<&str>,
        took: &[String],
        turns: &[Value],
    ) -> String {
        let Some(folder) = self.folder.as_deref() else {
            return String::new();
        };
        let mine: BTreeSet<String> = noted_without_turn(folder, session, asked, took)
            .into_iter()
            .filter(|n| !turns.iter().any(|t| books_note(t, n)))
            .collect();
        if mine.is_empty() {
            return String::new();
        }
        let cut = resumed::interrupted_until(folder, session);
        let newest = turns
            .iter()
            .filter(|t| t["row"]["author"] == *person && !opened_at_door(t))
            .filter_map(|t| t["row"]["at"].as_u64())
            .max();
        let since = match (newest, cut) {
            (Some(newest), Some(cut)) => Some(newest.min(cut)),
            (newest, _) => newest,
        };
        let asked = json!({"kind": null, "tag": null, "about": null, "count": null, "order": "edited", "since": since});
        let Ok(listed) = self.call("notes.list", &asked.to_string()) else {
            return String::new();
        };
        let mut wrote: Vec<(u64, String)> = listed["output"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|n| {
                (&n["writer"] == person || &n["editor"] == person)
                    && mine.contains(&text_of(&n["note"]))
            })
            .map(|n| {
                (
                    n["edited"]
                        .as_u64()
                        .or_else(|| n["written"].as_u64())
                        .unwrap_or(0),
                    format!("{} {}", text_of(&n["kind"]), text_of(&n["note"])),
                )
            })
            .filter(|(moment, _)| cut.is_none_or(|cut| *moment > cut))
            .collect();
        wrote.sort();
        wrote.dedup_by(|a, b| a.1 == b.1);
        match wrote.is_empty() {
            true => String::new(),
            false => format!(
                "\n{WROTE}{}",
                wrote
                    .into_iter()
                    .map(|(_, n)| n)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    #[cfg(test)]
    pub(super) fn end(
        &self,
        handed: &Handed,
        session: Option<&str>,
        took: &[String],
    ) -> (ExitCode, bool) {
        let (code, kept, _) = self.end_recording(handed, session, took);
        (code, kept)
    }

    pub(super) fn end_recording(
        &self,
        handed: &Handed,
        session: Option<&str>,
        took: &[String],
    ) -> (ExitCode, bool, Vec<String>) {
        if let Some(why) = handed.rejected {
            return (said(&format!("{why}: nothing kept")), false, Vec::new());
        }
        if handed.log.alone() && handed.empty() {
            return (ExitCode::SUCCESS, false, Vec::new());
        }
        let Some(room) = &self.room else {
            return (
                said(&format!("no room: give --room <id> or set {ROOM_VAR}")),
                false,
                Vec::new(),
            );
        };
        if self.place.is_none() {
            return (
                said(&format!(
                    "no place: give --place <json> or set {PLACE_VAR} (it is what `id` prints)"
                )),
                false,
                Vec::new(),
            );
        }
        // The scan refuses private material before any post: refused as when both posts are.
        let restricted = handed.restricted();
        if handed.empty() && !restricted {
            return (said("the turn is empty: nothing kept"), false, Vec::new());
        }
        let whole_of = |t: &Value| -> String { whole_text(t) };
        let asked = handed.asked.as_deref().map(flat).filter(|a| !a.is_empty());
        let matcher = resumed::EndMatcher::new(
            self.folder.as_deref(),
            session,
            handed,
            asked.as_deref(),
            took,
            (room.as_str(), self.placing.thread()),
        );
        let target_thread = self.placing.thread().or_else(|| matcher.bound_thread());
        let own_open = |t: &Value, person: &Value| matcher.stops_scan(t, person);
        let mut limit = late_end::EndLimit::enter(self, handed, session);
        // The whole log first: the turn names what the vault keeps it as, whatever becomes of the turn.
        handed.log.deliver(self);
        let mut not_read = None;
        let mut read = RoomRead::Done;
        let read_res = match target_thread {
            Some(thread) => self.thread_turns(room, thread),
            None => self.room_turns(room, own_open),
        };
        let fallback_head = target_thread.map_or(Value::Null, |t| json!(t));
        let (turns, head, person) = match read_res {
            Ok(read) => read,
            // Private material is never posted, whatever the read: no open turn to mark.
            Err(_) if restricted => (Vec::new(), fallback_head, Value::Null),
            Err(e) => {
                read = match refusal_code(&e) {
                    Some(code) if !code.starts_with("host.") => RoomRead::Refused,
                    // Late, not lost: the turn is never dropped for the part that came too late.
                    _ if limit.passed() => RoomRead::Late,
                    _ => return (limit.unkept(&e, false), false, Vec::new()),
                };
                not_read = Some(e);
                (Vec::new(), fallback_head, Value::Null)
            }
        };
        let open = matcher.pick_open(&turns, &person);
        if let Some(open) = open {
            handed.log.turn(room, &text_of(&open["turn"]));
        }
        // An end that knows no thread goes on in the one its open turn was found in. A turn told
        // beside that one follows the thread's newest, which the pages read down to it hold, and
        // never the room's head.
        let effective_thread =
            target_thread.or_else(|| open.and_then(|t| t["row"]["thread"].as_str()));
        let head = match (target_thread, effective_thread) {
            (None, Some(thread)) => turns
                .iter()
                .find(|t| t["row"]["thread"] == thread)
                .map_or(head, |t| t["turn"].clone()),
            _ => head,
        };
        if restricted {
            let (code, kept) = self.refused_end(
                room,
                &head,
                open,
                end_notice::PRIVATE,
                &limit,
                effective_thread,
            );
            return (code, kept, Vec::new());
        }
        // NO MESSAGE IS ANSWERED IN A THREAD UNSEEN: the end keeps nothing unless the thread was read
        // and holds the one `--answers` names. A thread that was refused or came too late shows
        // none. The open turn and its mark wait for an end that can tell.
        if let (Some(thread), Some(answers)) = (effective_thread, self.placing.answers()) {
            let seen = match (&not_read, target_thread) {
                (Some(e), _) => Err(e.clone()),
                (None, Some(_)) => self.check_answers_in_thread(room, thread, answers, &turns),
                // The room's pages hold the thread down to the open turn alone.
                (None, None) => self.thread_turns(room, thread).and_then(|(replies, ..)| {
                    self.check_answers_in_thread(room, thread, answers, &replies)
                }),
            };
            if let Err(why) = seen {
                println!("{NOT_KEPT_WHOLE}");
                let line = format!("{NOT_KEPT_WHOLE}: {why}");
                return (limit.unkept(&line, false), false, Vec::new());
            }
        }
        // The writes since the open turn go on with it. With no open turn of its own, the end names
        // the writes its session noted that no turn of the room names (row
        // hole-end-without-start-books-its-writes: a start that never reached the vault leaves them
        // in no turn else).
        let wrote = match open {
            Some(open) => {
                self.wrote_since(&person, &open["row"]["at"], session, took, matcher.booked())
            }
            None if read == RoomRead::Done && matcher.may_book_without_turn() => {
                self.wrote_without_turn(&person, session, asked.as_deref(), took, &turns)
            }
            None => String::new(),
        };
        let posted =
            limit.keep(|| self.post_end(room, &head, open, handed, &wrote, read, effective_thread));
        // Keep the partial-read report, but never prefix a refusal receipt with it.
        if let Some(e) = not_read {
            let line = partial_line(&[Unread::of(
                "the room's turns, so no open turn of this session is gone on with",
                &e,
            )]);
            match posted {
                EndPost::Kept(_) => println!("{line}"),
                _ => eprintln!("oneiron hook: {line}"),
            }
        }
        let turn = match posted {
            EndPost::Kept(turn) => {
                handed.log.turn(room, &turn);
                turn
            }
            EndPost::Refused(why) => {
                let mark_open = open.filter(|_| {
                    !(self.placing.is_explicit() && end_notice::is_placing_refusal(why))
                });
                let (code, kept) =
                    self.refused_end(room, &head, mark_open, why, &limit, effective_thread);
                return (code, kept, Vec::new());
            }
            // The post may stand: it is told no second time, and no turn is named kept.
            EndPost::Unknown(digest) => {
                handed.log.unsure(room, digest.as_deref());
                return (limit.unkept(late_end::UNCONFIRMED, true), false, Vec::new());
            }
        };
        let booked = if open.is_none() {
            booked_ids(&wrote)
        } else {
            Vec::new()
        };
        // An open turn of another session is left as it is; the end says so by its own session's
        // name. With no open turn at all the end is a turn of its own, as ever, and says nothing.
        // Said once the turn is kept: an ask is never echoed for an end the door refused.
        let open_of = |t: &Value| -> Option<String> {
            (t["end"] == "Incomplete" && t["row"]["author"] == person && !closing::closed(t))
                .then(|| whole_of(t))
        };
        let left_open = turns
            .iter()
            .any(|t| open_of(t).is_some_and(|whole| whole.starts_with(OPENED)));
        if open.is_none() && left_open {
            let whose = match (session, &asked) {
                (Some(mine), _) => format!("the session {mine}"),
                (None, Some(asked)) => format!(
                    "the session that asked \"{}\" (it names no session id)",
                    one_line(asked, 120)
                ),
                (None, None) => "this end (it names no session id and no asks)".to_string(),
            };
            eprintln!(
                "oneiron hook: {whose} has no open turn of its own in room {room}: \
                 it closes none, and the turn is kept as one of its own"
            );
        }
        if let Some(Broken::Died(why)) = &handed.broken {
            return (
                said(&format!(
                    "{HARNESS_DIED}: turn {turn} in room {room} is kept NOT Complete, \
                     its harness ended without an answer: {why}; \
                     the person's next start tells it so"
                )),
                true,
                booked,
            );
        }
        if let Some(why) = &handed.unread {
            return (
                said(&format!(
                    "{TRANSCRIPT_UNREAD}: turn {turn} in room {room} is kept NOT Complete, \
                     its end is not known: {why}; the person's next start tells it so"
                )),
                true,
                booked,
            );
        }
        let unread = match read {
            RoomRead::Done => None,
            RoomRead::Refused => Some("the room read was refused"),
            RoomRead::Late => Some("the room was not read in time"),
        };
        if let Some(why) = unread {
            return (
                said(&format!(
                    "{NOT_KEPT_WHOLE}: {why}; the turn is NOT Complete"
                )),
                true,
                booked,
            );
        }
        if let Some(open) = open
            && open["turn"] == turn
            && open["row"]["author"] == person
        {
            outcome::complete(self, open, session, &handed.work.spoken(), &wrote);
        }
        println!("kept turn {turn} in room {room}");
        (ExitCode::SUCCESS, true, booked)
    }
}
