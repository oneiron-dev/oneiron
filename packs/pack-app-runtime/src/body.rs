//! One proved actor, one artifact and one prospective commit per Gate call.

use crate::forms::*;
use crate::{PACK, keys, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

pub struct AppBody(pub(crate) Declaration);

pub fn body() -> AppBody {
    AppBody(crate::declaration())
}

pub(crate) fn invalid() -> Refusal {
    Refusal::new(
        words::SCHEMA_VIOLATION,
        "invalid app schema, document or request",
    )
}

pub(crate) fn hidden() -> Refusal {
    Refusal::new(words::NOT_SHOWN, "not shown at this place")
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    match postcard::take_from_bytes(bytes) {
        Ok((args, [])) => Ok(args),
        _ => Err(invalid()),
    }
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("app forms are plain data")
}

pub(crate) enum Stop {
    Refused(Refusal),
    OverFuel,
}
impl From<Refusal> for Stop {
    fn from(value: Refusal) -> Self {
        Self::Refused(value)
    }
}
pub(crate) type Work<T> = Result<T, Stop>;

pub(crate) struct Act<'a> {
    pub body: &'a AppBody,
    pub cx: &'a ActContext,
    pub core: &'a dyn CoreCalls,
    pub view: &'a dyn View,
    pub owner: bool,
    pub artifact: RowKey,
    pub place: Place,
    pub pending: BTreeMap<RowKey, (Draft, Vec<RowKey>)>,
    pub batch: Batch,
    pub remaining: u64,
    used: u64,
    status: QueryStatus,
}

fn setting(cx: &ActContext, key: Name) -> u64 {
    cx.settings
        .get(&key)
        .and_then(|v| v.as_int())
        .unwrap_or(0)
        .max(0) as u64
}

impl Act<'_> {
    pub fn window(&self) -> u64 {
        setting(self.cx, keys::COMMIT_WINDOW_MS)
    }

    pub fn charge(&mut self, cost: u64) -> Work<()> {
        if cost > self.remaining {
            return Err(Stop::OverFuel);
        }
        self.remaining -= cost;
        self.used += cost;
        Ok(())
    }

    pub fn pause(&mut self, resume_cursor: Vec<u8>) {
        self.status = QueryStatus::PausedOverFuel {
            fuel_used: self.used,
            resume_cursor,
        };
    }

    fn run<T: Serialize + Default>(
        mut self,
        cost: u64,
        f: impl FnOnce(&mut Self) -> Work<T>,
    ) -> Result<Answer, Refusal> {
        let value = match self.charge(cost).and_then(|()| f(&mut self)) {
            Ok(value) => value,
            Err(Stop::Refused(reason)) => return Err(reason),
            Err(Stop::OverFuel) => {
                // Writes restart from the beginning: not even a prefix may commit.
                self.pause(Vec::new());
                T::default()
            }
        };
        let batch = if self.status == QueryStatus::Complete && !self.pending.is_empty() {
            self.finish()?
        } else {
            Batch::new()
        };
        Ok(Answer {
            output: encode(&Reply {
                status: self.status,
                value,
            }),
            batch,
            ..Answer::default()
        })
    }

    pub fn admits(&self, audience: &RowAudience) -> bool {
        match audience {
            RowAudience::ArtifactViewers => true,
            RowAudience::WriterOnly { writer } => *writer == self.cx.actor.id,
            RowAudience::Named { readers } => self.owner || readers.contains(&self.cx.actor.id),
        }
    }

    pub fn bind(&self, mode: &AudienceMode) -> RowAudience {
        match mode {
            AudienceMode::ArtifactViewers => RowAudience::ArtifactViewers,
            AudienceMode::WriterOnly => RowAudience::WriterOnly {
                writer: self.cx.actor.id,
            },
            AudienceMode::Named { readers } => RowAudience::Named {
                readers: readers.clone(),
            },
        }
    }
}

impl CompiledBody for AppBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self
            .0
            .verbs
            .iter()
            .find(|v| &v.name == name)
            .ok_or_else(invalid)?;
        let frame = read_input(verb, &cx.place, input)?;
        let cost = if verb.is_write() {
            frame.args.len() as u64
        } else {
            1
        };
        let start = |key: &RowKey| -> Result<Act<'_>, Refusal> {
            if key.table.is_under(&PACK) {
                return Err(hidden());
            }
            let artifact = view
                .get(key)
                .filter(|r| r.place.is_inside(&cx.place))
                .ok_or_else(hidden)?;
            Ok(Act {
                body: self,
                cx,
                view,
                core,
                artifact: key.clone(),
                place: artifact.place,
                owner: cx.actor_is_owner(&core.owners()?),
                pending: BTreeMap::new(),
                batch: Batch::new(),
                remaining: setting(cx, keys::FUEL),
                used: 0,
                status: QueryStatus::Complete,
            })
        };
        macro_rules! serve {
            ($form:ty, $method:ident) => {{
                let args: $form = decode(&frame.args)?;
                start(&args.artifact)?.run(cost, |act| act.$method(args))
            }};
        }
        match name {
            n if n == &verbs::SCHEMA_PUT => serve!(SchemaPut, put_schema),
            n if n == &verbs::SCHEMA_GET => serve!(SchemaGet, get_schema),
            n if n == &verbs::ROW_PUT => serve!(RowPut, put),
            n if n == &verbs::ROW_BATCH => serve!(RowBatch, group),
            n if n == &verbs::ROW_DELETE => serve!(RowDelete, delete),
            n if n == &verbs::ROW_GET => serve!(RowGet, get),
            n if n == &verbs::ROW_QUERY => serve!(RowQuery, query),
            n if n == &verbs::INTENT_UNDO => serve!(IntentUndo, undo),
            n if n == &verbs::STREAM_PUSH => serve!(StreamPush, push),
            n if n == &verbs::STREAM_READ => serve!(StreamRead, read_stream),
            _ => Err(invalid()),
        }
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
