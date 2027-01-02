//! The body: it judges no permission and writes nothing itself; it answers output bytes and a batch, inside the
//! place the Gate judged for its act.

mod carrier;
mod choice;
mod edits;
mod facets;
mod imported;
mod inward;
mod job_end;
mod kept;
mod placed_wake;
mod reactions;
mod relay;
mod room_standing;
mod stream;
mod turn_files;
mod watch;

use crate::forms::{
    AskAgainArgs, HeadMoveArgs, PartsNoteSupported, ReadRepliesArgs, ReadRoomInput, ReadSpanArgs,
    ReadThreadInput, ReadTurnArgs, ReadTurnModelsArgs, SessionCloseArgs,
};
use crate::turn_plan::Ceilings;
use crate::{declaration, keys, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    read_input,
};
use kept::{Ask, ReadAsk, board_section};
use serde::Serialize;
use serde::de::DeserializeOwned;

// First-line prefixes shared with tools/m3/company_asks.sh.
const ASK_ANSWER: &str = "answer to ask ";
const REQUEST_ANSWER: &str = "answer to request ";

/// The compiled body of the pack `talk`.
pub struct TalkBody {
    decl: Declaration,
}

/// One call as its verb's code is handed it.
pub(crate) struct Call<'a> {
    pub body: &'a TalkBody,
    /// The verb called: a read of a room that a wake or a carried answer makes inside itself is not its caller's.
    pub verb: &'a Name,
    pub cx: &'a ActContext,
    /// The act's view, watched: it records the strictest band of every row it gives (`Served`).
    pub view: &'a Served<'a>,
    /// The core's calls: the scoped roster read goes through it (`kept::keep`).
    pub core: &'a dyn CoreCalls,
    /// The optional plans for the post's texts. Only the keeper that writes those messages
    /// attaches their views, in the same batch and at the same place.
    pub views: &'a [crate::turn_files::PlacedView],
    /// The notes of the post as its input names them: nothing is known of them yet.
    pub notes: &'a [crate::turn_files::PlacedNote],
    /// The same notes, each once the post may carry it. `turn_files::looked_for` puts them here, after the poster was
    /// let into the room, and `turn_files::rows` writes these alone.
    pub validated_notes: &'a std::cell::RefCell<Vec<turn_files::LookedNote>>,
    pub headers_only: bool,
    /// The facets a stream's turn is addressed to, as its begin resolved them: its post names people by id.
    pub facets: &'a [crate::forms::FacetMention],
}

impl TalkBody {
    pub fn new() -> TalkBody {
        TalkBody {
            decl: declaration(),
        }
    }

    /// An Int Setting's value in force for this act; a value that does not read as an Int is the declared default.
    pub(crate) fn int(&self, cx: &ActContext, key: &Name) -> Result<i64, Refusal> {
        crate::declaration::int_in_force(&self.decl.keys, cx.settings.get(key), key)
            .ok_or_else(|| no_entry(key))
    }

    /// A ceiling's value as a count: a stored 0 or less reads as 1, as the strictest value of the key, and a
    /// ceiling that is not set as `usize::MAX`.
    pub(crate) fn most(&self, cx: &ActContext, key: &Name) -> Result<usize, Refusal> {
        crate::declaration::ceiling_in_force(&self.decl.keys, cx.settings.get(key), key)
            .ok_or_else(|| no_entry(key))
    }

    /// The rows a page is served at: the ask, cut to the Setting `key`'s value where one is set; a zero ask is
    /// refused. A call that names no count is served that ceiling, or without one a first page of 256; either
    /// way the rest is behind the cursor.
    fn page_rows(&self, cx: &ActContext, asked: Option<u32>, key: &Name) -> Result<usize, Refusal> {
        let most = self.most(cx, key)?;
        let unasked = if most == usize::MAX {
            crate::room_pages::FIRST_PAGE_ROWS
        } else {
            most
        };
        crate::room_pages::served_page_rows(
            asked.map(u64::from),
            unasked,
            i64::try_from(most).unwrap_or(i64::MAX),
        )
        .map_err(|refused| refuse(words::PAGE_REFUSED, refused.reason().into()))
    }

    pub(crate) fn ceilings(&self, cx: &ActContext) -> Result<Ceilings, Refusal> {
        Ok(Ceilings {
            addressed_max: self.most(cx, &keys::TURN_ADDRESSED_MAX)?,
            parts_max: self.most(cx, &keys::TURN_PARTS_MAX)?,
        })
    }

    /// The verb's raw arguments from the core's frame, before inner-form decoding.
    pub(crate) fn raw_args(
        &self,
        verb: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<Vec<u8>, Refusal> {
        let decl = self
            .decl
            .verbs
            .iter()
            .find(|v| v.name == *verb)
            .ok_or_else(|| no_entry(verb))?;
        Ok(read_input(decl, &cx.place, input)?.args)
    }

    fn args<T: DeserializeOwned>(
        &self,
        verb: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<T, Refusal> {
        let raw = self.raw_args(verb, cx, input)?;
        postcard::from_bytes(&raw).map_err(|_| {
            refuse(
                words::INPUT_UNREADABLE,
                format!("the arguments of {verb} do not decode"),
            )
        })
    }
}

impl Default for TalkBody {
    fn default() -> Self {
        TalkBody::new()
    }
}

/// The act's view, and the strictest band of every row it gave the body: a kept row at the band its keeper
/// stamped, any other row at the core's unstamped floor (a plain table's row carries no band). A turn this act
/// writes is stamped no lower (`kept::keep`), as the core's commit asks of it.
pub(crate) struct Served<'a> {
    view: &'a dyn View,
    strictest: std::cell::Cell<Option<u8>>,
    /// Only verbs that can write kept rows inspect `strictest()`; read-only and non-kept verbs
    /// skip per-row `stamped_level` decoding completely.
    track_strictest: bool,
}

impl Served<'_> {
    fn served_kept(&self, table: &Name, body: &[u8]) {
        self.raise(
            core_pack_api::rows::conversation::stamped_level(table, body)
                .unwrap_or(core_pack_api::rows::scope::level::UNSTAMPED),
        );
    }
    fn served_rows(&self, table: &Name, rows: &[(Vec<u8>, core_pack_api::rows::store::Row)]) {
        if !self.track_strictest || rows.is_empty() {
            return;
        }
        if core_pack_api::rows::conversation::KEPT_TABLES.contains(table) {
            for (_, row) in rows {
                self.served_kept(table, &row.body);
            }
        } else {
            self.raise(core_pack_api::rows::scope::level::UNSTAMPED);
        }
    }
    /// An inner call's read (the roster's): the core counts it at the unstamped floor, so the stamp counts it too.
    pub(crate) fn inner_read(&self) {
        if self.track_strictest {
            self.raise(core_pack_api::rows::scope::level::UNSTAMPED);
        }
    }
    fn raise(&self, band: u8) {
        self.strictest.set(Some(
            self.strictest.get().map_or(band, |held| held.max(band)),
        ));
    }
    /// The strictest band of every row given so far; `None`: none was given.
    pub(crate) fn strictest(&self) -> Option<u8> {
        debug_assert!(
            self.track_strictest,
            "Served::strictest called on a verb missing from tracks_strictest"
        );
        self.strictest.get()
    }
}

/// Verbs whose execution can reach `kept::write_post` and therefore stamp kept rows with `Served::strictest`.
fn tracks_strictest(name: &Name) -> bool {
    name == &verbs::TURN_POST
        || name == &verbs::TURN_JOB_END
        || name == &verbs::TURN_ASK_AGAIN
        || name == &verbs::TURN_CARRY_ANSWER
        || name == &verbs::TURN_CHOICE
        || name == &verbs::RELAY_SAY
        || name == &verbs::RELAY_PRESS
        || name == &verbs::STREAM_APPEND
        || name == &verbs::STREAM_FINISH
        || name == &verbs::STREAM_CANCEL
        || name == &verbs::STREAM_END_IDLE
}

impl View for Served<'_> {
    fn get(
        &self,
        key: &core_pack_api::rows::store::RowKey,
    ) -> Option<core_pack_api::rows::store::Row> {
        let row = self.view.get(key)?;
        if self.track_strictest {
            if core_pack_api::rows::conversation::KEPT_TABLES.contains(&key.table) {
                self.served_kept(&key.table, &row.body);
            } else {
                self.raise(core_pack_api::rows::scope::level::UNSTAMPED);
            }
        }
        Some(row)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, core_pack_api::rows::store::Row)> {
        let rows = self.view.scan(table, prefix);
        self.served_rows(table, &rows);
        rows
    }
    fn scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, core_pack_api::rows::store::Row)> {
        let rows = self.view.scan_range(table, from, to, limit);
        self.served_rows(table, &rows);
        rows
    }
    /// A hint to the store alone: it gives no row, so it raises no band.
    fn ahead(&self, keys: &[core_pack_api::rows::store::RowKey]) {
        self.view.ahead(keys);
    }
    fn seq(&self) -> u64 {
        self.view.seq()
    }
    fn callers_value(
        &self,
        key: &core_pack_api::rows::store::RowKey,
    ) -> Option<core_pack_api::rows::scope::ScopeValue> {
        self.view.callers_value(key)
    }
    fn kind_of(&self, kind: &Name) -> Option<core_pack_api::rows::store::ReaderRule> {
        self.view.kind_of(kind)
    }
}

/// What a read of a room with rows 0 is told after the refusal's own words: the read that gives headers alone.
pub(crate) const ROWS_ZERO_SAYS: &str = ": rows 0 reads no turn; for each turn's header alone (no body), give `limit` 0 with rows 1 or more (and `order` NewestFirst for the newest first)";

pub(crate) fn refuse(word: Name, why: String) -> Refusal {
    Refusal::new(word, why)
}

pub(crate) fn no_entry(name: &Name) -> Refusal {
    refuse(
        words::NO_SUCH_ENTRY,
        format!("{name} is none of this pack's entries"),
    )
}

pub(crate) fn done<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer {
        output: postcard::to_allocvec(output).expect("plain data"),
        batch,
        ..Answer::default()
    }
}

impl CompiledBody for TalkBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let served = Served {
            view,
            strictest: std::cell::Cell::new(None),
            track_strictest: tracks_strictest(name),
        };
        let validated_notes = Default::default();
        let call = Call {
            body: self,
            verb: name,
            cx,
            view: &served,
            core,
            views: &[],
            notes: &[],
            validated_notes: &validated_notes,
            headers_only: false,
            facets: &[],
        };
        let is = |verb: &Name| name == verb;
        if is(&verbs::TURN_POST) {
            turn_files::post(&call, self.args(name, cx, input)?)
        } else if is(&verbs::TURN_FILE_TAKE_OUT) {
            kept::keep(&call, Ask::TakeOut(self.args(name, cx, input)?))
        } else if is(&verbs::EDIT) {
            edits::edit(&call, self.args(name, cx, input)?)
        } else if is(&verbs::EDIT_PURGE) {
            edits::purge(&call, self.args(name, cx, input)?)
        } else if is(&verbs::TURN_STAMP_FACET) {
            facets::stamp(&call, self.args(name, cx, input)?)
        } else if is(&verbs::READ_TURN_FACETS) {
            facets::read(&call, self.args(name, cx, input)?)
        } else if is(&verbs::TURN_JOB_END) {
            job_end::call(&call, &self.raw_args(name, cx, input)?)
        } else if is(&verbs::TURN_ASK_AGAIN) {
            kept::keep(
                &call,
                Ask::AskAgain(self.args::<AskAgainArgs>(name, cx, input)?),
            )
        } else if is(&verbs::REACTION_PUT) || is(&verbs::REACTION_TAKE_BACK) {
            let ask = Ask::React {
                args: self.args(name, cx, input)?,
                put: is(&verbs::REACTION_PUT),
            };
            kept::keep(&call, ask)
        } else if is(&verbs::STREAM_BEGIN) {
            stream::begin(&call, self.args(name, cx, input)?)
        } else if is(&verbs::STREAM_APPEND) {
            stream::append(&call, self.args(name, cx, input)?)
        } else if is(&verbs::STREAM_FINISH) {
            stream::end_by_its_writer(
                &call,
                self.args(name, cx, input)?,
                crate::turn_plan::HandOver::Finish,
            )
        } else if is(&verbs::STREAM_CANCEL) {
            stream::end_by_its_writer(
                &call,
                self.args(name, cx, input)?,
                crate::turn_plan::HandOver::Cancel,
            )
        } else if is(&verbs::STREAM_END_IDLE) {
            stream::end_idle(&call, input)
        } else if is(&verbs::HEAD_MOVE) {
            kept::keep(
                &call,
                Ask::HeadMove(self.args::<HeadMoveArgs>(name, cx, input)?),
            )
        } else if is(&verbs::SESSION_INGEST) {
            imported::ingest(&call, self.args(name, cx, input)?)
        } else if is(&verbs::SESSION_KEEP) && core.calling_pack().as_ref() == Some(&crate::PACK) {
            imported::keep(&call, self.args(name, cx, input)?)
        } else if is(&verbs::READ_SESSION) {
            imported::read(&call, self.args(name, cx, input)?)
        } else if is(&verbs::SESSION_CLOSE) {
            kept::keep(
                &call,
                Ask::SessionClose(self.args::<SessionCloseArgs>(name, cx, input)?),
            )
        } else if is(&verbs::ROOM_LINK_ORIGIN) {
            kept::room_threads::link_origin(&call, self.args(name, cx, input)?)
        } else if is(&verbs::READ_ROOM) {
            let args: ReadRoomInput = self.args(name, cx, input)?;
            // rows 0 stays refused in its own words; after them it names the read that gives headers alone.
            let rows = self
                .page_rows(cx, args.rows, &keys::READ_ROOM_PAGE_MAX)
                .map_err(|refused| {
                    if args.rows == Some(0) {
                        Refusal {
                            why: format!("{}{ROWS_ZERO_SAYS}", refused.why),
                            ..refused
                        }
                    } else {
                        refused
                    }
                })?;
            let call = Call {
                headers_only: args.limit.is_some(),
                ..call
            };
            let rows = if args.roots_only {
                rows.min(crate::room_pages::FIRST_PAGE_ROWS)
            } else {
                rows
            };
            kept::keep(&call, Ask::Read(ReadAsk::Room(args), rows))
        } else if is(&verbs::READ_THREAD) {
            let args: ReadThreadInput = self.args(name, cx, input)?;
            let rows = self.page_rows(cx, args.rows, &keys::READ_ROOM_PAGE_MAX)?;
            kept::keep(&call, Ask::Read(ReadAsk::Thread(args), rows))
        } else if is(&verbs::READ_THREADS) {
            kept::room_threads::read(&call, self.args(name, cx, input)?)
        } else if is(&verbs::READ_REPLIES) {
            let args: ReadRepliesArgs = self.args(name, cx, input)?;
            let rows = self.page_rows(cx, args.rows, &keys::REPLY_STRIPS_PAGE_MAX)?;
            kept::keep(&call, Ask::Read(ReadAsk::Replies(args), rows))
        } else if is(&verbs::READ_TURN) {
            kept::keep(
                &call,
                Ask::Read(
                    ReadAsk::Turn(self.args::<ReadTurnArgs>(name, cx, input)?),
                    1,
                ),
            )
        } else if is(&verbs::EDIT_HISTORY) {
            edits::history(&call, self.args(name, cx, input)?)
        } else if is(&verbs::READ_SPAN) {
            kept::keep(
                &call,
                Ask::Read(
                    ReadAsk::Span(self.args::<ReadSpanArgs>(name, cx, input)?),
                    1,
                ),
            )
        } else if is(&verbs::READ_TURN_FILE) {
            turn_files::read(&call, self.args(name, cx, input)?)
        } else if is(&verbs::PARTS_NOTE) {
            self.args::<()>(name, cx, input)?;
            Ok(done(&PartsNoteSupported { supported: true }, Batch::new()))
        } else if is(&verbs::READ_TURN_MODELS) {
            let rows = self.most(cx, &keys::READ_TURN_MODELS_MAX)?;
            kept::keep(
                &call,
                Ask::Read(
                    ReadAsk::TurnModels(self.args::<ReadTurnModelsArgs>(name, cx, input)?),
                    rows,
                ),
            )
        } else if is(&verbs::READ_ASKS) {
            self.args::<()>(name, cx, input)?;
            kept::open_asks(&call)
        } else if is(&verbs::READ_LAST_ACTIVITY) {
            Ok(kept::last_activity(&call, self.args(name, cx, input)?))
        } else if is(&verbs::TURN_CHOICE) {
            choice::create(&call, self.args(name, cx, input)?)
        } else if is(&verbs::RELAY_SAY) {
            inward::say(&call, input)
        } else if is(&verbs::RELAY_PRESS) {
            inward::press(&call, input)
        } else if is(&verbs::WAKE_READ) {
            placed_wake::read(&call, &self.raw_args(name, cx, input)?)
        } else if is(&verbs::WAKE_TAKE) {
            placed_wake::take(&call, &self.raw_args(name, cx, input)?)
        } else if is(&verbs::READ_PLACE_ASKS) {
            carrier::place_asks(&call, self.args(name, cx, input)?)
        } else if is(&verbs::WATCH_SAMPLE) {
            watch::sample(&call, self.args(name, cx, input)?)
        } else if is(&verbs::TURN_CARRY_ANSWER) {
            let ceilings = self.ceilings(cx)?;
            kept::keep(
                &call,
                carrier::carry(&call, self.args(name, cx, input)?, ceilings)?,
            )
        } else if is(&verbs::BOARD_SECTION) {
            board_section::fill(&call, self.args(name, cx, input)?)
        } else if is(&verbs::ROOM_STANDING) {
            room_standing::standing(&call, self.args(name, cx, input)?)
        } else {
            relay::dispatch(&call, name, input)
        }
    }

    fn hook(
        &self,
        hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_entry(hook))
    }

    /// Whether `input`, the frame `call` is handed, reads as `verb`'s input form: the Gate
    /// asks before it holds an act. The frame of `talk.read.last_activity` is read as its
    /// call reads it; every other verb is answered yes, as before this pack named a form.
    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        placed_wake::reads_input(verb, input)
    }
}
