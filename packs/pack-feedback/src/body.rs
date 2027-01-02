//! The compiled body of the `feedback` pack.
//!
//! Write answers carry ONLY IDs, timestamps, and journal queue metadata — never
//! user-authored words.

use crate::check::{
    build_global_request_frame, clamp_limit, decode_cursor, encode_cursor, resolve_global_host,
    validate_global_args, validate_local_args,
};
use crate::declaration::declaration;
use crate::forms::{
    FeedbackDetail, FeedbackScope, FeedbackSummary, GlobalArgs, GlobalSent, ListArgs, ListPage,
    LocalArgs, LocalFiled, ReadArgs,
};
use crate::{keys, kinds, ports, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{
    EntityBody, EntityId, Filter, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer,
    WriterClass,
};
use core_pack_api::rows::scope::{Moment, Place, Window, level};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    PortAnswer, PortCall, read_input,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BTreeMap;

mod field {
    pub const CATEGORY: &str = "category";
    pub const TAGS: &str = "tags";
    pub const CONTEXT: &str = "context";
    pub const ORIGIN: &str = "origin";
}

/// Stored audit row in `feedback.global_sent`, keyed by `RowKey::by_id(kinds::GLOBAL_SENT, cx.act)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredGlobalSent {
    pub item: Id,
    pub host: String,
    pub category: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub client_version: Option<String>,
    pub request_number: u32,
    pub sent_at: Moment,
}

/// Compiled body of `pack-feedback`.
#[derive(Clone, Debug)]
pub struct FeedbackBody {
    declaration: Declaration,
    pin: Pin,
}

impl FeedbackBody {
    pub fn new() -> FeedbackBody {
        let declaration = declaration();
        let pin = declaration.pin();
        FeedbackBody { declaration, pin }
    }
}

impl Default for FeedbackBody {
    fn default() -> FeedbackBody {
        FeedbackBody::new()
    }
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("feedback form encodes to postcard")
}

fn output<T: Serialize>(value: &T, batch: Batch) -> Answer {
    Answer {
        output: encode(value),
        batch,
        ..Answer::default()
    }
}

fn encode_tags(tags: &[String]) -> String {
    serde_json::to_string(tags).expect("tags serialize to JSON array")
}

fn decode_tags(raw: Option<&String>) -> Vec<String> {
    raw.and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
        .unwrap_or_default()
}

struct Act<'a> {
    body: &'a FeedbackBody,
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
    name: &'a Name,
    input: &'a [u8],
}

impl Act<'_> {
    fn args<T: DeserializeOwned>(&self) -> Result<T, Refusal> {
        postcard::from_bytes(self.input).map_err(|_| {
            Refusal::new(
                words::INVALID_INPUT,
                format!(
                    "the arguments of {} do not decode as its input form",
                    self.name
                ),
            )
        })
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.body
            .declaration
            .kinds
            .iter()
            .find(|k| &k.name == name)
            .expect("declared kind of pack-feedback")
    }

    fn writer(&self) -> Writer {
        self.core.memory().writer().unwrap_or(Writer {
            id: self.cx.actor.id,
            class: WriterClass::Outside,
        })
    }

    fn write_context(&self) -> WriteContext {
        WriteContext {
            writer: self.writer(),
            at: self.cx.at,
        }
    }

    fn local(&self, args: LocalArgs) -> Result<Answer, Refusal> {
        let checked =
            validate_local_args(args).map_err(|why| Refusal::new(words::INVALID_INPUT, why))?;

        // Idempotent on `origin`: if an unarchived `feedback.item` with that origin already
        // stands at `cx.place`, return its existing `{ item, created_at }` with no duplicate write.
        if let Some(origin) = checked.origin.as_deref() {
            let filter = Filter {
                kinds: vec![kinds::ITEM],
                inside: Some(self.cx.place),
                written: Window::ALWAYS,
            };
            let existing = self
                .core
                .memory()
                .read_rows(self.view, &TABLE_ENTITY, &filter, 0)
                .into_iter()
                .filter_map(|seen| {
                    if seen.row.kind != kinds::ITEM || seen.row.place != self.cx.place {
                        return None;
                    }
                    let id = Id::from_stored(&seen.key.key)?;
                    let body = seen.row.read::<EntityBody>()?;
                    if body.fields.get(field::ORIGIN).map(String::as_str) != Some(origin) {
                        return None;
                    }
                    Some((seen.row.stamp.when, id))
                })
                .min();
            if let Some((created_at, item)) = existing {
                return Ok(output(&LocalFiled { item, created_at }, Batch::new()));
            }
        }

        let mut fields = BTreeMap::new();
        fields.insert(field::CATEGORY.to_owned(), checked.category);
        if !checked.tags.is_empty() {
            fields.insert(field::TAGS.to_owned(), encode_tags(&checked.tags));
        }
        if let Some(context) = checked.context {
            fields.insert(field::CONTEXT.to_owned(), context);
        }
        if let Some(origin) = checked.origin {
            fields.insert(field::ORIGIN.to_owned(), origin);
        }

        let new_entity = NewEntity {
            origin: [b"act/".as_slice(), &self.cx.act.to_stored()].concat(),
            place: self.cx.place,
            label: checked.title,
            fields,
            level: level::PRIVATE,
            document: Some(checked.body),
            source: Source::UserStated,
            written_from: Vec::new(),
        };
        let (EntityId(item), batch) = self.core.memory().put_entity(
            self.view,
            self.kind(&kinds::ITEM),
            &self.write_context(),
            new_entity,
        )?;
        Ok(output(
            &LocalFiled {
                item,
                created_at: self.cx.at,
            },
            batch,
        ))
    }

    fn global(&self, args: GlobalArgs) -> Result<Answer, Refusal> {
        let enabled = self
            .cx
            .settings
            .get(&keys::GLOBAL_ENABLED)
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !enabled {
            return Err(Refusal::new(
                words::GLOBAL_DISABLED,
                "global feedback is disabled by feedback.global_enabled",
            ));
        }

        let host = resolve_global_host(self.cx.settings.get(&keys::GLOBAL_HOST))
            .map_err(|why| Refusal::new(words::INVALID_HOST, why))?;

        let checked =
            validate_global_args(args).map_err(|why| Refusal::new(words::INVALID_INPUT, why))?;

        let frame = build_global_request_frame(host.clone(), &checked);

        let call = PortCall::new(ports::ENDPOINT, ports::SEND);
        match self.core.call_port(&call, &frame.encode(), None) {
            PortAnswer::Journalled(request_key) => {
                let audit = StoredGlobalSent {
                    item: self.cx.act,
                    host,
                    category: checked.category,
                    title: checked.title,
                    body: checked.body,
                    tags: checked.tags,
                    client_version: checked.client_version,
                    request_number: request_key.number,
                    sent_at: self.cx.at,
                };
                let draft = Draft::in_form(
                    RowKey::by_id(kinds::GLOBAL_SENT, self.cx.act),
                    kinds::GLOBAL_SENT,
                    self.cx.place,
                    &audit,
                )
                .map_err(|_| {
                    Refusal::new(
                        words::INVALID_INPUT,
                        "could not encode global feedback audit row",
                    )
                })?;
                Ok(output(
                    &GlobalSent {
                        item: self.cx.act,
                        queued: true,
                        request_number: request_key.number,
                    },
                    Batch::new().put(draft),
                ))
            }
            PortAnswer::Refused(refusal) => Err(refusal),
            PortAnswer::Held(_) | PortAnswer::DoneNotAtHand(_) | PortAnswer::Answered(_) => {
                Err(Refusal::new(
                    words::SEND_NOT_CONFIRMED,
                    "global feedback send was not journalled by the outside port",
                ))
            }
        }
    }

    fn list(&self, args: ListArgs) -> Result<Answer, Refusal> {
        let scope = args.scope.unwrap_or(FeedbackScope::All);
        let category_filter = args
            .category
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let limit = clamp_limit(args.limit);
        let cursor = match args.after.as_deref() {
            None => None,
            Some(raw) => Some(decode_cursor(raw).ok_or_else(|| {
                Refusal::new(words::INVALID_INPUT, "malformed feedback.list after cursor")
            })?),
        };

        let mut entries: Vec<FeedbackSummary> = Vec::new();

        if matches!(scope, FeedbackScope::Local | FeedbackScope::All) {
            let filter = Filter {
                kinds: vec![kinds::ITEM],
                inside: Some(self.cx.place),
                written: Window::ALWAYS,
            };
            for seen in self
                .core
                .memory()
                .read_rows(self.view, &TABLE_ENTITY, &filter, 0)
            {
                if seen.row.kind != kinds::ITEM || !self.place_visible(seen.row.place) {
                    continue;
                }
                let Some(item) = Id::from_stored(&seen.key.key) else {
                    continue;
                };
                let Some(body) = seen.row.read::<EntityBody>() else {
                    continue;
                };
                let category = body
                    .fields
                    .get(field::CATEGORY)
                    .cloned()
                    .unwrap_or_default();
                if category_filter.is_some_and(|want| category != want) {
                    continue;
                }
                entries.push(FeedbackSummary {
                    item,
                    scope: FeedbackScope::Local,
                    category,
                    title: body.label,
                    tags: decode_tags(body.fields.get(field::TAGS)),
                    created_at: seen.row.stamp.when,
                    place: seen.row.place,
                    queued: None,
                    request_number: None,
                });
            }
        }

        if matches!(scope, FeedbackScope::Global | FeedbackScope::All) {
            for (_, row) in self.view.scan(&kinds::GLOBAL_SENT, &[]) {
                if row.kind != kinds::GLOBAL_SENT || !self.place_visible(row.place) {
                    continue;
                }
                let Ok(stored) = row.read_in_form::<StoredGlobalSent>() else {
                    continue;
                };
                if category_filter.is_some_and(|want| stored.category != want) {
                    continue;
                }
                entries.push(FeedbackSummary {
                    item: stored.item,
                    scope: FeedbackScope::Global,
                    category: stored.category,
                    title: stored.title,
                    tags: stored.tags,
                    created_at: stored.sent_at,
                    place: row.place,
                    queued: Some(true),
                    request_number: Some(stored.request_number),
                });
            }
        }

        entries.sort_by_key(|e| (Reverse(e.created_at), e.item));
        if let Some((cursor_at, cursor_item)) = cursor {
            entries.retain(|e| (Reverse(e.created_at), e.item) > (Reverse(cursor_at), cursor_item));
        }

        let has_more = entries.len() > limit;
        entries.truncate(limit);
        let next = if has_more {
            entries
                .last()
                .map(|last| encode_cursor(last.created_at, last.item))
        } else {
            None
        };

        Ok(output(
            &ListPage {
                items: entries,
                next,
            },
            Batch::new(),
        ))
    }

    fn place_visible(&self, place: Place) -> bool {
        place.is_inside(&self.cx.place)
    }

    fn read(&self, args: ReadArgs) -> Result<Answer, Refusal> {
        let local_key = RowKey::by_id(TABLE_ENTITY, args.item);
        if let Some(row) = self.core.memory().read_row(self.view, &local_key)
            && row.kind == kinds::ITEM
            && self.place_visible(row.place)
            && let Some(entity) = row.read::<EntityBody>()
        {
            let body = self
                .core
                .memory()
                .read_document(self.view, EntityId(args.item));
            let detail = FeedbackDetail {
                item: args.item,
                scope: FeedbackScope::Local,
                category: entity
                    .fields
                    .get(field::CATEGORY)
                    .cloned()
                    .unwrap_or_default(),
                title: entity.label,
                body,
                tags: decode_tags(entity.fields.get(field::TAGS)),
                context: entity.fields.get(field::CONTEXT).cloned(),
                origin: entity.fields.get(field::ORIGIN).cloned(),
                created_at: row.stamp.when,
                place: row.place,
                host: None,
                queued: None,
                request_number: None,
                client_version: None,
            };
            return Ok(output(&detail, Batch::new()));
        }

        let global_key = RowKey::by_id(kinds::GLOBAL_SENT, args.item);
        if let Some(row) = self.view.get(&global_key)
            && row.kind == kinds::GLOBAL_SENT
            && self.place_visible(row.place)
            && let Ok(stored) = row.read_in_form::<StoredGlobalSent>()
        {
            let detail = FeedbackDetail {
                item: stored.item,
                scope: FeedbackScope::Global,
                category: stored.category,
                title: stored.title,
                body: Some(stored.body),
                tags: stored.tags,
                context: None,
                origin: None,
                created_at: stored.sent_at,
                place: row.place,
                host: Some(stored.host),
                queued: Some(true),
                request_number: Some(stored.request_number),
                client_version: stored.client_version,
            };
            return Ok(output(&detail, Batch::new()));
        }

        Err(Refusal::new(
            words::NOT_FOUND,
            "no visible feedback item with that id exists at this place",
        ))
    }
}

impl CompiledBody for FeedbackBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let unknown = || {
            Refusal::new(
                words::INVALID_INPUT,
                format!("the feedback pack has no entry named {name}"),
            )
        };
        let verb = self
            .declaration
            .verbs
            .iter()
            .find(|v| &v.name == name)
            .ok_or_else(unknown)?;
        let frame = read_input(verb, &cx.place, input)?;
        let act = Act {
            body: self,
            cx,
            view,
            core,
            name,
            input: &frame.args,
        };
        match name {
            n if n == &verbs::LOCAL => act.local(act.args()?),
            n if n == &verbs::GLOBAL => act.global(act.args()?),
            n if n == &verbs::LIST => act.list(act.args()?),
            n if n == &verbs::READ => act.read(act.args()?),
            _ => Err(unknown()),
        }
    }

    fn hook(
        &self,
        hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(
            words::INVALID_INPUT,
            format!("the feedback pack declares no hook {hook}"),
        ))
    }
}
