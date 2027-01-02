//! Only dispatch may move a cursor. A move is an inner act so a newly reserved
//! slot is durable before control passes to the seat.

use super::cursor::{Cursor, Kind, Origin, Run, Settlement};
use super::{Visit, call_cursor_move, memory_writer, run_key};
use crate::body::{encode, exhaust};
use crate::forms::{CursorMove, CursorMoved, CursorRow, ExhaustArgs};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Draft, RowKey};
use core_pack_api::{Answer, HeldAct};

#[derive(Clone, Copy)]
pub(super) enum Sources<'a> {
    Task(&'a RowKey),
    Room(&'a [RowKey]),
    Note(&'a RowKey),
}

impl Sources<'_> {
    pub(super) fn kind(self) -> Kind {
        match self {
            Self::Task(_) => Kind::Task,
            Self::Room(_) => Kind::Room,
            Self::Note(_) => Kind::Note,
        }
    }

    // The entity key of a task or a note is implied by its ID. A room wake can name many messages.
    fn stored(&self) -> &[RowKey] {
        match self {
            Self::Task(_) | Self::Note(_) => &[],
            Self::Room(keys) => keys,
        }
    }
}

impl Visit<'_> {
    fn put(&self, cursor: Cursor, sources: Sources<'_>) -> Result<Batch, Refusal> {
        let keys = match sources {
            Sources::Task(key) | Sources::Note(key) => std::slice::from_ref(key),
            Sources::Room([]) => {
                return Err(Refusal::new(
                    words::UNREADABLE,
                    "room run cursor requires source keys",
                ));
            }
            Sources::Room(keys) => keys,
        };
        let key = run_key(cursor.run.id);
        let draft = Draft::in_form(key, kinds::CURSOR, self.cx.place, &CursorRow::from(cursor))
            .map_err(|_| {
                Refusal::new(
                    words::UNREADABLE,
                    format!(
                        "{}run cursor does not encode in its stored form",
                        sources.kind().prefix()
                    ),
                )
            })?;
        self.core.memory().put_table_row(
            self.view,
            self.cursor_kind,
            &memory_writer(self.cx, self.core),
            draft,
            keys,
        )
    }

    fn check_actor(&self, agent: Id, kind: Kind, operation: &str) -> Result<(), Refusal> {
        if self.agent != agent {
            return Err(Refusal::new(
                words::NOT_HOLDER,
                format!(
                    "{}cursor {operation} actor does not match target agent",
                    kind.prefix()
                ),
            ));
        }
        Ok(())
    }

    fn prepare(
        &self,
        run: Run,
        sources: Sources<'_>,
        expected: u64,
        owner_act: Id,
        seat: Option<Name>,
        model_slot: Option<String>,
    ) -> Result<Answer, Refusal> {
        let kind = run.origin.kind();
        self.check_actor(run.agent, kind, "preparation")?;
        let existing = kind.read(self.view, run.id)?;
        let slot = run.slot(existing.as_ref(), sources.stored(), expected, self.cx.at)?;
        let prepared = CursorMoved::Prepared {
            generation: slot.generation,
            landed: slot.landed,
            left: slot.left.map(<[u8]>::to_vec),
        };
        let cursor = slot.reserve(run, sources.stored(), owner_act, seat, model_slot);
        Ok(Answer {
            output: encode(&prepared),
            batch: self.put(cursor, sources)?,
            ..Answer::default()
        })
    }

    pub(super) fn record(
        &self,
        mut cursor: Cursor,
        run: Id,
        sources: Sources<'_>,
        expected_generation: u64,
        owner_act: Id,
        outcome: Settlement<'_>,
    ) -> Result<(u64, Batch), Refusal> {
        cursor.settle(expected_generation, owner_act, outcome, self.cx.at)?;
        let landed = cursor.landed;
        let output = if let Settlement::Ended(ended) = outcome {
            let attempt = ExhaustArgs {
                agent: self.agent,
                run,
                landed,
            };
            exhaust::record(self.cx, self.core, attempt, ended)?
        } else {
            Batch::new()
        };
        Ok((landed, self.put(cursor, sources)?.and(output)))
    }

    fn settle(
        &self,
        run: Id,
        agent: Id,
        generation: u64,
        owner_act: Id,
        sources: Sources<'_>,
        outcome: Settlement<'_>,
    ) -> Result<Answer, Refusal> {
        let kind = sources.kind();
        self.check_actor(agent, kind, outcome.name())?;
        let cursor = kind.read(self.view, run)?.ok_or_else(|| {
            Refusal::new(
                words::UNREADABLE,
                format!("reserved {}run cursor is absent", kind.prefix()),
            )
        })?;
        let (landed, batch) = self.record(cursor, run, sources, generation, owner_act, outcome)?;
        Ok(Answer {
            output: encode(&CursorMoved::Settled { landed }),
            batch,
            ..Answer::default()
        })
    }

    pub(super) fn move_cursor(&self, movement: CursorMove) -> Result<Answer, Refusal> {
        let place = self.cx.place;
        match movement {
            CursorMove::Prepare {
                run: id,
                agent,
                wake,
                cause,
                task,
                attempt,
                expected,
                owner_act,
                source,
                seat,
            } => {
                let origin = Origin::Task { task, attempt };
                self.prepare(
                    Run {
                        id,
                        agent,
                        place,
                        wake,
                        cause,
                        origin,
                        facet_id: None,
                    },
                    Sources::Task(&source),
                    expected,
                    owner_act,
                    seat,
                    None,
                )
            }
            CursorMove::PrepareRoom {
                run: id,
                agent,
                wake,
                cause,
                room,
                turn,
                expected,
                owner_act,
                sources,
                seat,
                facet_id,
                model_slot,
            } => {
                let origin = Origin::Room { room, turn };
                self.prepare(
                    Run {
                        id,
                        agent,
                        place,
                        wake,
                        cause,
                        origin,
                        facet_id,
                    },
                    Sources::Room(&sources),
                    expected,
                    owner_act,
                    seat,
                    model_slot,
                )
            }
            CursorMove::PrepareNote {
                run: id,
                agent,
                wake,
                cause,
                delivery_id,
                request,
                note,
                expected,
                owner_act,
                source,
                seat,
            } => {
                let origin = Origin::Note {
                    delivery_id,
                    request,
                    note,
                };
                self.prepare(
                    Run {
                        id,
                        agent,
                        place,
                        wake,
                        cause,
                        origin,
                        facet_id: None,
                    },
                    Sources::Note(&source),
                    expected,
                    owner_act,
                    seat,
                    None,
                )
            }
            CursorMove::SettleEnded {
                run,
                agent,
                expected_generation,
                owner_act,
                ended,
                source,
            } => self.settle(
                run,
                agent,
                expected_generation,
                owner_act,
                Sources::Task(&source),
                Settlement::Ended(&ended),
            ),
            CursorMove::SettleRoomEnded {
                run,
                agent,
                expected_generation,
                owner_act,
                ended,
                sources,
            } => self.settle(
                run,
                agent,
                expected_generation,
                owner_act,
                Sources::Room(&sources),
                Settlement::Ended(&ended),
            ),
            CursorMove::SettleFailed {
                run,
                agent,
                expected_generation,
                owner_act,
                word,
                source,
            } => self.settle(
                run,
                agent,
                expected_generation,
                owner_act,
                Sources::Task(&source),
                Settlement::Failed(&word),
            ),
            CursorMove::SettleRoomFailed {
                run,
                agent,
                expected_generation,
                owner_act,
                word,
                sources,
            } => self.settle(
                run,
                agent,
                expected_generation,
                owner_act,
                Sources::Room(&sources),
                Settlement::Failed(&word),
            ),
            CursorMove::SettleUnknown {
                run,
                agent,
                expected_generation,
                owner_act,
                source,
            } => self.settle(
                run,
                agent,
                expected_generation,
                owner_act,
                Sources::Task(&source),
                Settlement::Unknown,
            ),
            CursorMove::SettleRoomUnknown {
                run,
                agent,
                expected_generation,
                owner_act,
                sources,
            } => self.settle(
                run,
                agent,
                expected_generation,
                owner_act,
                Sources::Room(&sources),
                Settlement::Unknown,
            ),
            CursorMove::SettleNoteEnded {
                run,
                agent,
                expected_generation,
                owner_act,
                ended,
                source,
            } => self.settle(
                run,
                agent,
                expected_generation,
                owner_act,
                Sources::Note(&source),
                Settlement::Ended(&ended),
            ),
            CursorMove::SettleNoteFailed {
                run,
                agent,
                expected_generation,
                owner_act,
                word,
                source,
            } => self.settle(
                run,
                agent,
                expected_generation,
                owner_act,
                Sources::Note(&source),
                Settlement::Failed(&word),
            ),
            CursorMove::SettleNoteUnknown {
                run,
                agent,
                expected_generation,
                owner_act,
                source,
            } => self.settle(
                run,
                agent,
                expected_generation,
                owner_act,
                Sources::Note(&source),
                Settlement::Unknown,
            ),
        }
    }

    pub(super) fn reserve(
        &self,
        run: &Run,
        existing: Option<&Cursor>,
        sources: Sources<'_>,
        expected: u64,
    ) -> Result<Result<super::Reservation, HeldAct>, Refusal> {
        let agent = self.agent;
        let owner_act = self.cx.act;
        let runs_on = crate::body::seat::resolve_run(self.core, agent, run.facet_id.as_deref())?;
        // Reject stale and premature attempts before making any write call.
        run.slot(existing, sources.stored(), expected, self.cx.at)?;
        let seat = Some(runs_on.seat.clone());
        let id = run.id;
        let wake = run.wake;
        let cause = run.cause.clone();
        let movement = match (run.origin, sources) {
            (Origin::Task { task, attempt }, Sources::Task(source)) => CursorMove::Prepare {
                run: id,
                agent,
                wake,
                cause,
                task,
                attempt,
                expected,
                owner_act,
                source: source.clone(),
                seat,
            },
            (Origin::Room { room, turn }, Sources::Room(keys)) => CursorMove::PrepareRoom {
                run: id,
                agent,
                wake,
                cause,
                room,
                turn,
                expected,
                owner_act,
                sources: keys.to_vec(),
                seat,
                facet_id: run.facet_id.clone(),
                model_slot: runs_on.model_slot.clone(),
            },
            (
                Origin::Note {
                    delivery_id,
                    request,
                    note,
                },
                Sources::Note(source),
            ) => CursorMove::PrepareNote {
                run: id,
                agent,
                wake,
                cause,
                delivery_id,
                request,
                note,
                expected,
                owner_act,
                source: source.clone(),
                seat,
            },
            _ => return Err(Refusal::new(words::UNREADABLE, "unsettled run cursor")),
        };
        match call_cursor_move(self.core, &movement)? {
            Ok(CursorMoved::Prepared {
                generation,
                landed,
                left,
            }) => Ok(Ok(super::Reservation {
                generation,
                landed,
                left,
                runs_on,
            })),
            Ok(CursorMoved::Settled { .. }) => Err(Refusal::new(
                words::UNREADABLE,
                format!(
                    "{}cursor preparation returned an unexpected response",
                    sources.kind().prefix()
                ),
            )),
            Err(held) => Ok(Err(held)),
        }
    }

    pub(super) fn finish(
        &self,
        run: Id,
        generation: u64,
        sources: Sources<'_>,
        outcome: Settlement<'_>,
    ) -> Result<Result<CursorMoved, HeldAct>, Refusal> {
        let expected_generation = generation;
        let owner_act = self.cx.act;
        let agent = self.agent;
        let movement = match (sources, outcome) {
            (Sources::Task(key), Settlement::Ended(ended)) => CursorMove::SettleEnded {
                run,
                agent,
                expected_generation,
                owner_act,
                ended: ended.clone(),
                source: key.clone(),
            },
            (Sources::Room(keys), Settlement::Ended(ended)) => CursorMove::SettleRoomEnded {
                run,
                agent,
                expected_generation,
                owner_act,
                ended: ended.clone(),
                sources: keys.to_vec(),
            },
            (Sources::Task(key), Settlement::Failed(word)) => CursorMove::SettleFailed {
                run,
                agent,
                expected_generation,
                owner_act,
                word: word.clone(),
                source: key.clone(),
            },
            (Sources::Room(keys), Settlement::Failed(word)) => CursorMove::SettleRoomFailed {
                run,
                agent,
                expected_generation,
                owner_act,
                word: word.clone(),
                sources: keys.to_vec(),
            },
            (Sources::Task(key), Settlement::Unknown) => CursorMove::SettleUnknown {
                run,
                agent,
                expected_generation,
                owner_act,
                source: key.clone(),
            },
            (Sources::Room(keys), Settlement::Unknown) => CursorMove::SettleRoomUnknown {
                run,
                agent,
                expected_generation,
                owner_act,
                sources: keys.to_vec(),
            },
            (Sources::Note(key), Settlement::Ended(ended)) => CursorMove::SettleNoteEnded {
                run,
                agent,
                expected_generation,
                owner_act,
                ended: ended.clone(),
                source: key.clone(),
            },
            (Sources::Note(key), Settlement::Failed(word)) => CursorMove::SettleNoteFailed {
                run,
                agent,
                expected_generation,
                owner_act,
                word: word.clone(),
                source: key.clone(),
            },
            (Sources::Note(key), Settlement::Unknown) => CursorMove::SettleNoteUnknown {
                run,
                agent,
                expected_generation,
                owner_act,
                source: key.clone(),
            },
        };
        call_cursor_move(self.core, &movement)
    }
}
