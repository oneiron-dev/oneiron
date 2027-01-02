//! Task, room and note cursors have different durable forms, but the same single-use fence.
//! A reservation advances the fence. Only an answered try advances the landed count.

use crate::forms::{
    Cause, CursorRow, NoteRunCursor, RoomRunCursor, RunCursor, RunPhase, SeatEnd, SeatEnded,
};
use crate::words;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{RowKey, View};

use super::run_key;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Origin {
    Task {
        task: Id,
        attempt: Id,
    },
    Room {
        room: Id,
        turn: Id,
    },
    Note {
        delivery_id: Id,
        request: Id,
        note: Id,
    },
}

impl Origin {
    pub(super) fn kind(self) -> Kind {
        match self {
            Self::Task { .. } => Kind::Task,
            Self::Room { .. } => Kind::Room,
            Self::Note { .. } => Kind::Note,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Task,
    Room,
    Note,
}

impl Kind {
    pub(super) fn prefix(self) -> &'static str {
        match self {
            Self::Task => "",
            Self::Room => "room ",
            Self::Note => "note ",
        }
    }

    fn mismatch(self) -> Refusal {
        let why = match self {
            Self::Task => "stored run cursor identity does not match the proved run",
            Self::Room => "stored room run cursor identity does not match the proved wake",
            Self::Note => "stored note run cursor identity does not match the proved delivery",
        };
        Refusal::new(words::UNREADABLE, why)
    }

    pub(super) fn ended(self) -> Refusal {
        Refusal::new(
            words::RUN_ENDED,
            format!("this {}run has already ended", self.prefix()),
        )
    }

    pub(super) fn read(self, view: &dyn View, run: Id) -> Result<Option<Cursor>, Refusal> {
        let Some(row) = view.get(&run_key(run)) else {
            return Ok(None);
        };
        let cursor = match (self, row.read_in_form::<CursorRow>()) {
            (Self::Task, Ok(CursorRow::Run(c))) => Cursor {
                run: Run {
                    id: c.run,
                    agent: c.agent,
                    place: c.place,
                    wake: c.wake,
                    cause: c.cause,
                    origin: Origin::Task {
                        task: c.task,
                        attempt: c.attempt,
                    },
                    facet_id: None,
                },
                sources: Vec::new(),
                generation: c.generation,
                landed: c.landed,
                sequence_fence: c.sequence_fence,
                phase: c.phase,
            },
            (Self::Room, Ok(CursorRow::RoomRun(c))) => Cursor {
                run: Run {
                    id: c.run,
                    agent: c.agent,
                    place: c.place,
                    wake: c.wake,
                    cause: c.cause,
                    origin: Origin::Room {
                        room: c.room,
                        turn: c.turn,
                    },
                    facet_id: c.facet_id,
                },
                sources: c.sources,
                generation: c.generation,
                landed: c.landed,
                sequence_fence: c.sequence_fence,
                phase: c.phase,
            },
            (Self::Note, Ok(CursorRow::NoteRun(c))) => Cursor {
                run: Run {
                    id: c.run,
                    agent: c.agent,
                    place: c.place,
                    wake: c.wake,
                    cause: c.cause,
                    origin: Origin::Note {
                        delivery_id: c.delivery_id,
                        request: c.request,
                        note: c.note,
                    },
                    facet_id: None,
                },
                sources: Vec::new(),
                generation: c.generation,
                landed: c.landed,
                sequence_fence: c.sequence_fence,
                phase: c.phase,
            },
            _ => {
                return Err(Refusal::new(
                    words::UNREADABLE,
                    format!(
                        "stored {}run cursor in dispatch.cursor does not decode",
                        self.prefix()
                    ),
                ));
            }
        };
        Ok(Some(cursor))
    }
}

#[derive(PartialEq, Eq)]
pub(super) struct Run {
    pub id: Id,
    pub agent: Id,
    pub place: Place,
    pub wake: Id,
    pub cause: Cause,
    pub origin: Origin,
    /// The facet of the agent that runs; only a room's wake has one.
    pub facet_id: Option<String>,
}

pub(super) struct Cursor {
    pub(super) run: Run,
    pub sources: Vec<RowKey>,
    pub generation: u64,
    pub landed: u64,
    pub sequence_fence: u64,
    pub phase: RunPhase,
}

impl From<Cursor> for CursorRow {
    fn from(cursor: Cursor) -> Self {
        let Cursor {
            run:
                Run {
                    id: run,
                    agent,
                    place,
                    wake,
                    cause,
                    origin,
                    facet_id,
                },
            sources,
            generation,
            landed,
            sequence_fence,
            phase,
        } = cursor;
        match origin {
            Origin::Task { task, attempt } => Self::Run(RunCursor {
                run,
                agent,
                place,
                wake,
                cause,
                task,
                attempt,
                generation,
                landed,
                sequence_fence,
                phase,
            }),
            Origin::Room { room, turn } => Self::RoomRun(RoomRunCursor {
                run,
                agent,
                place,
                wake,
                cause,
                room,
                turn,
                sources,
                generation,
                landed,
                sequence_fence,
                phase,
                facet_id,
            }),
            Origin::Note {
                delivery_id,
                request,
                note,
            } => Self::NoteRun(NoteRunCursor {
                run,
                agent,
                place,
                wake,
                cause,
                delivery_id,
                request,
                note,
                generation,
                landed,
                sequence_fence,
                phase,
            }),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Settlement<'a> {
    Ended(&'a SeatEnded),
    Failed(&'a Name),
    Unknown,
}

impl Settlement<'_> {
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Ended(..) => "settlement",
            Self::Failed(_) => "failure settlement",
            Self::Unknown => "unknown settlement",
        }
    }
}

pub(super) struct Slot<'a> {
    pub generation: u64,
    pub landed: u64,
    sequence_fence: u64,
    pub left: Option<&'a [u8]>,
    undone: &'a [Id],
}

impl Slot<'_> {
    pub(super) fn reserve(
        self,
        run: Run,
        sources: &[RowKey],
        owner_act: Id,
        seat: Option<Name>,
        model_slot: Option<String>,
    ) -> Cursor {
        Cursor {
            run,
            sources: sources.to_vec(),
            generation: self.generation,
            landed: self.landed,
            sequence_fence: self.sequence_fence,
            phase: RunPhase::Reserved {
                owner_act,
                seat,
                model_slot,
                left: self.left.map(<[u8]>::to_vec),
                undone: self.undone.to_vec(),
            },
        }
    }
}

impl Run {
    pub(super) fn slot<'a>(
        &self,
        existing: Option<&'a Cursor>,
        sources: &[RowKey],
        expected: u64,
        now: Moment,
    ) -> Result<Slot<'a>, Refusal> {
        let kind = self.origin.kind();
        if kind == Kind::Room && sources.is_empty() {
            return Err(Refusal::new(
                words::UNREADABLE,
                "room run cursor requires at least one source key",
            ));
        }
        let Some(cur) = existing else {
            if expected != 0 {
                return Err(Refusal::new(
                    words::EXPECTED_MISMATCH,
                    "first advance of a run must pass expected == 0",
                ));
            }
            return Ok(Slot {
                generation: 1,
                landed: 0,
                sequence_fence: 1,
                left: None,
                undone: &[],
            });
        };
        if cur.run != *self || cur.sources != sources {
            return Err(kind.mismatch());
        }
        let prefix = kind.prefix();
        match &cur.phase {
            RunPhase::Idle {
                due_at,
                left,
                undone,
                ..
            } => {
                if expected != cur.landed || expected != cur.sequence_fence {
                    return Err(Refusal::new(
                        words::EXPECTED_MISMATCH,
                        format!("expected try count does not match the {prefix}run cursor"),
                    ));
                }
                if now < *due_at {
                    return Err(Refusal::new(
                        words::NOT_DUE,
                        format!("the parked {prefix}run is not due yet"),
                    ));
                }
                let generation = cur.next_generation()?;
                let sequence_fence = cur.sequence_fence.checked_add(1).ok_or_else(|| {
                    Refusal::new(
                        words::RUN_ENDED,
                        format!("{prefix}run cursor sequence fence exhausted"),
                    )
                })?;
                Ok(Slot {
                    generation,
                    landed: expected,
                    sequence_fence,
                    left: left.as_deref(),
                    undone,
                })
            }
            RunPhase::Reserved { .. } => Err(Refusal::new(
                words::RUN_BUSY,
                format!("a single-use try reservation is already active for this {prefix}run"),
            )),
            RunPhase::Terminal { .. } => Err(kind.ended()),
            RunPhase::Unknown => Err(Refusal::new(
                words::OUTCOME_UNKNOWN,
                format!(
                    "a prior reserved {prefix}attempt has an unknown outcome; refusing auto-resend"
                ),
            )),
        }
    }
}

impl Cursor {
    fn next_generation(&self) -> Result<u64, Refusal> {
        self.generation.checked_add(1).ok_or_else(|| {
            Refusal::new(
                words::RUN_ENDED,
                format!(
                    "{}run cursor generation exhausted",
                    self.run.origin.kind().prefix()
                ),
            )
        })
    }

    pub(super) fn check_resume(&self, run: &Run, expected: u64) -> Result<(), Refusal> {
        let kind = run.origin.kind();
        if &self.run != run {
            return Err(kind.mismatch());
        }
        let prefix = kind.prefix();
        if self.landed != expected {
            return Err(Refusal::new(
                words::EXPECTED_MISMATCH,
                format!("expected try count does not match the reserved {prefix}run cursor"),
            ));
        }
        if self.landed.checked_add(1) != Some(self.sequence_fence) {
            return Err(Refusal::new(
                words::UNREADABLE,
                format!("reserved {prefix}run cursor sequence fence disagrees with landed count"),
            ));
        }
        Ok(())
    }

    pub(super) fn settle(
        &mut self,
        expected_generation: u64,
        owner_act: Id,
        outcome: Settlement<'_>,
        now: Moment,
    ) -> Result<(), Refusal> {
        let prefix = self.run.origin.kind().prefix();
        if self.generation != expected_generation {
            return Err(Refusal::new(
                words::RUN_BUSY,
                format!(
                    "{prefix}run cursor generation changed before {}",
                    outcome.name()
                ),
            ));
        }
        if !matches!(self.phase, RunPhase::Reserved { owner_act: o, .. } if o == owner_act) {
            return Err(Refusal::new(
                words::RUN_BUSY,
                format!("{prefix}run cursor is not reserved by this act"),
            ));
        }
        let generation = self.next_generation()?;
        self.phase = match outcome {
            Settlement::Ended(SeatEnded { end, undone, .. }) => {
                let landed = self.landed.checked_add(1).ok_or_else(|| {
                    Refusal::new(
                        words::RUN_ENDED,
                        format!("{prefix}run cursor landed count exhausted"),
                    )
                })?;
                if self.sequence_fence != landed {
                    return Err(Refusal::new(
                        words::UNREADABLE,
                        format!(
                            "{prefix}run cursor sequence fence disagrees with reserved landed count"
                        ),
                    ));
                }
                self.landed = landed;
                match end {
                    SeatEnd::Parked { after_ms, left } => RunPhase::Idle {
                        due_at: Moment(now.0.saturating_add(*after_ms)),
                        left: Some(left.clone()),
                        undone: undone.to_vec(),
                        seat: self.phase.seat(),
                    },
                    _ => RunPhase::Terminal {
                        end: end.clone(),
                        owner_act: None,
                        undone: undone.to_vec(),
                        seat: self.phase.seat(),
                    },
                }
            }
            Settlement::Failed(word) => RunPhase::Terminal {
                end: SeatEnd::Failed { word: word.clone() },
                owner_act: Some(owner_act),
                undone: self.phase.pending().to_vec(),
                seat: self.phase.seat(),
            },
            Settlement::Unknown => RunPhase::Unknown,
        };
        self.generation = generation;
        Ok(())
    }
}
