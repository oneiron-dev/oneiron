//! The body of the agent-voices pack: one entry per verb. It writes through Memory's move for a table with a reader
//! rule, so every row names the rows it hangs on (a captured pack its person; a target the packs it was made from).

use crate::bank::{self, ref_key, ref_prefix, table_of, target_key};
use crate::forms::*;
use crate::{PACK, declaration, intake, keys, kinds, port, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::rows::memory::{TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    PortAnswer, PortCall, read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The kind of a person's row in Memory's entity table: the row a captured pack names as its source.
const PERSON_ROW: Name = Name::new("people.person");

pub struct AgentVoicesBody {
    declaration: Declaration,
}

impl AgentVoicesBody {
    pub fn new() -> AgentVoicesBody {
        AgentVoicesBody {
            declaration: declaration(),
        }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration
            .kinds
            .iter()
            .find(|kind| &kind.name == name)
            .expect("a kind this pack declares")
    }
}

impl Default for AgentVoicesBody {
    fn default() -> Self {
        Self::new()
    }
}

fn unreadable(what: &str) -> Refusal {
    Refusal::new(
        words::UNREADABLE,
        format!("{what} does not read as its form"),
    )
}

fn decode<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| unreadable(what))
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn answer<T: Serialize>(value: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer {
        output: encode(value),
        batch,
        ..Answer::default()
    })
}

/// The act's proved writer, as the Gate's door answers it; a body says no class of its own (an act no person made is
/// never written as a person's).
fn writer(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    WriteContext {
        writer: core.memory().writer().unwrap_or(Writer {
            id: cx.actor.id,
            class: WriterClass::Outside,
        }),
        at: cx.at,
    }
}

/// A row of a table of this pack, as this act's view gives it, cut to the call's place: a row out of reach is a row
/// that is not there.
fn shown(view: &dyn View, cx: &ActContext, key: &RowKey) -> Option<Row> {
    view.get(key).filter(|row| row.place.is_inside(&cx.place))
}

fn read_row<T: Serialize + DeserializeOwned>(row: &Row, what: &str) -> Result<T, Refusal> {
    row.read_in_form::<T>().map_err(|_| unreadable(what))
}

/// The packs of clips of `voice` this act is shown at the call's place, in key order (by register's fingerprint),
/// captured table first. A generated pack is left out unless asked for, and it is never the only source: a voice
/// with no captured or designed pack has none here. A stored pack that does not read is refused, not skipped (old
/// `ref_bank.rs`: "corrupt voice reference pack").
fn packs_of(
    view: &dyn View,
    cx: &ActContext,
    voice: &str,
    include_generated: bool,
) -> Result<Vec<(RowKey, RefRow)>, Refusal> {
    let prefix = ref_prefix(&cx.place, voice);
    let mut packs = Vec::new();
    for table in &kinds::REF_TABLES {
        for (key, row) in view
            .scan(table, &prefix)
            .into_iter()
            .filter(|(_, row)| row.place.is_inside(&cx.place))
        {
            let pack: RefRow = row
                .read_in_form()
                .map_err(|_| Refusal::new(words::UNREADABLE, "corrupt voice reference pack"))?;
            if pack.voice == voice && (include_generated || pack.origin != Origin::Generated) {
                packs.push((RowKey::new(table.clone(), key), pack));
            }
        }
    }
    if packs
        .iter()
        .all(|(_, pack)| pack.origin == Origin::Generated)
    {
        packs.clear();
    }
    Ok(packs)
}

/// The persons the captured packs among these were recorded from, once each.
fn persons_of(packs: &[(RowKey, RefRow)]) -> Vec<Id> {
    let mut persons: Vec<Id> = packs
        .iter()
        .filter_map(|(_, pack)| match pack.origin {
            Origin::Captured { person } => Some(person),
            _ => None,
        })
        .collect();
    persons.sort();
    persons.dedup();
    persons
}

/// The pointer of `voice` at `provider` this act is shown at the call's place, in either table of pointers.
fn target_of(
    view: &dyn View,
    cx: &ActContext,
    voice: &str,
    provider: &Name,
) -> Option<(RowKey, Row)> {
    kinds::TARGET_TABLES
        .iter()
        .map(|table| target_key(table, &cx.place, voice, provider))
        .find_map(|key| shown(view, cx, &key).map(|row| (key, row)))
}

fn no_such_target() -> Refusal {
    Refusal::new(
        words::NO_SUCH_TARGET,
        "no pointer for this voice at this provider here",
    )
}

/// The longest word a told end may carry: a provider's word is a name, not content.
const TOLD_WORD_BYTES: usize = 128;

/// A told word is a name: at most [`TOLD_WORD_BYTES`] of letters, digits and `. _ - :`.
fn is_a_word(word: &str) -> bool {
    word.len() <= TOLD_WORD_BYTES
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-:".contains(&b))
}

/// The first row of these tables, shown at the call's place, that reads as `T` and passes `waits`.
fn first_waiting<T: Serialize + DeserializeOwned>(
    view: &dyn View,
    cx: &ActContext,
    tables: &[Name],
    waits: impl Fn(&T) -> bool,
) -> Option<(RowKey, Row, T)> {
    tables
        .iter()
        .flat_map(|table| {
            view.scan(table, b"")
                .into_iter()
                .map(move |(key, row)| (RowKey::new(table.clone(), key), row))
        })
        .find_map(|(key, row)| {
            let value: T = row
                .read_in_form()
                .ok()
                .filter(|value| row.place.is_inside(&cx.place) && waits(value))?;
            Some((key, row, value))
        })
}

/// The key of a told make: the make's act and the teller, so only the end told by the pointer's own filler is met.
fn told_key(act: Id, teller: Holder) -> RowKey {
    RowKey::new(kinds::TOLD_MAKE, encode(&(act, teller)))
}

/// The end the pointer's filler told of its make, as this act is shown it.
fn told_of(view: &dyn View, cx: &ActContext, target: &TargetRow) -> Option<(RowKey, ToldMakeRow)> {
    let key = told_key(target.made_by_act, pack_holder(&target.filler));
    let told = shown(view, cx, &key)?.read_in_form().ok()?;
    Some((key, told))
}

/// A making pointer settled by its told make, as a look's answer settles it: none when told not done (the pointer
/// goes and the voice can be made again); with the provider's id, under the rule an id is settled by, when told done.
fn settled_by_told(target: TargetRow, told: &ToldMakeRow) -> Result<Option<TargetRow>, Refusal> {
    if !told.done {
        return Ok(None);
    }
    let made = CloneMade {
        provider_voice_id: told.provider_voice_id.clone(),
        state: TargetState::Verified,
    };
    let state = bank::settled(&made)?;
    if made.provider_voice_id.is_none() {
        return Err(unreadable("a make told done names the provider's id"));
    }
    Ok(Some(TargetRow {
        provider_voice_id: made.provider_voice_id,
        state,
        ..target
    }))
}

/// The table of a pointer: the one of a voice made from captured packs when it names a person.
fn table_of_target(target: &TargetRow) -> Name {
    if target.persons.is_empty() {
        kinds::DESIGNED_TARGET
    } else {
        kinds::TARGET
    }
}

/// Whether a pointer still waits for the end of its make.
fn is_making(target: &TargetRow) -> bool {
    target.state == TargetState::Making && target.provider_voice_id.is_none()
}

impl AgentVoicesBody {
    /// The batch that settles the pointer read as `row` under `key`: it goes, or it stands as `settled`.
    fn settle(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        key: &RowKey,
        row: &Row,
        settled: Option<&TargetRow>,
    ) -> Result<Batch, Refusal> {
        match settled {
            None => Ok(Batch::new()
                .delete(key.clone())
                .expect(key.clone(), Expected::Version(row.version()))),
            Some(target) => self.put_target(cx, view, core, target, Some(row)),
        }
    }

    /// The batch that puts a pointer: in the table of a voice made from captured packs when it names a person. It
    /// expects the row as this act read it (`over`: none, or that row), so two acts that make the same pointer at
    /// once cannot both commit: one make per pointer.
    fn put_target(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        target: &TargetRow,
        over: Option<&Row>,
    ) -> Result<Batch, Refusal> {
        let sources: Vec<RowKey> = target
            .persons
            .iter()
            .map(|person| RowKey::by_id(TABLE_ENTITY, *person))
            .collect();
        let table = table_of_target(target);
        // A pointer stays at its own place, whatever place the act that settles it was judged at.
        let place: Place = over.map_or(cx.place, |row| row.place);
        let key = target_key(&table, &place, &target.voice, &target.provider);
        let draft = Draft::in_form(key.clone(), table.clone(), place, target)
            .map_err(|_| unreadable("the pointer row"))?;
        let expected = over.map_or(Expected::Absent, |row| Expected::Version(row.version()));
        Ok(core
            .memory()
            .put_table_row(view, self.kind(&table), &writer(cx, core), draft, &sources)?
            .expect(key, expected))
    }

    fn ref_add(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let add: RefAdd = decode(args, "the pack of clips")?;
        bank::check_pack(&add)?;
        let rows = intake::in_force(cx.settings.get(&keys::REF_INTAKE));
        let added = intake::measure(&add, &rows);
        let table = table_of(&add.origin);
        let key = ref_key(&table, &cx.place, &add.voice, &add.register);
        let row = RefRow {
            voice: add.voice,
            register: add.register,
            origin: add.origin,
            clips: add.clips,
        };
        // One pack per voice and register, whichever table holds it (old: a register no other clip of the pack holds).
        // The same pack sent again answers the first counts and writes nothing (old: "an immutable retry").
        if let Some(stored) = shown(view, cx, &key) {
            if read_row::<RefRow>(&stored, "the stored pack")? == row {
                return answer(&added, Batch::new());
            }
        }
        if kinds::REF_TABLES.iter().any(|table| {
            view.get(&ref_key(table, &cx.place, &row.voice, &row.register))
                .is_some()
        }) {
            return Err(Refusal::new(
                words::REF_EXISTS,
                format!(
                    "this voice already holds a pack in this register: {} it first",
                    verbs::REF_REMOVE
                ),
            ));
        }
        let sources: Vec<RowKey> = match row.origin {
            Origin::Captured { person } => vec![RowKey::by_id(TABLE_ENTITY, person)],
            Origin::Designed { .. } | Origin::Generated => Vec::new(),
        };
        // A captured pack names the row of a person of the vault that this act is shown.
        if !sources
            .iter()
            .all(|key| view.get(key).is_some_and(|row| row.kind == PERSON_ROW))
        {
            return Err(Refusal::new(
                words::REF_INVALID,
                "a captured pack names a person of the vault",
            ));
        }
        let draft = Draft::in_form(key, table.clone(), cx.place, &row)
            .map_err(|_| unreadable("the pack row"))?;
        let batch = core.memory().put_table_row(
            view,
            self.kind(&table),
            &writer(cx, core),
            draft,
            &sources,
        )?;
        answer(&added, batch)
    }

    fn ref_remove(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let remove: RefRemove = decode(args, "the pack to remove")?;
        let (key, row) = kinds::REF_TABLES
            .iter()
            .map(|table| ref_key(table, &cx.place, &remove.voice, &remove.register))
            .find_map(|key| shown(view, cx, &key).map(|row| (key, row)))
            .ok_or_else(|| {
                Refusal::new(
                    words::NO_SUCH_REF,
                    "no pack of clips for this voice and register here",
                )
            })?;
        let pack: RefRow = read_row(&row, "the stored pack")?;
        // The subject removes their own clips without using an opening.
        if let Origin::Captured { person } = pack.origin
            && cx.actor.person_id() != Some(person)
            && !core.grant_basis().is_granted()
        {
            return Err(Refusal::new(
                words::NOT_SUBJECT,
                "removing another person's captured pack requires Owner access",
            ));
        }
        // Every pointer made from this pack is stale in this commit: its fingerprint no longer meets the packs shown.
        answer(
            &RefRemoved {
                clips: pack.clips.len() as u32,
            },
            Batch::new().delete(key),
        )
    }

    fn target_make(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let make: TargetMake = decode(args, "the make")?;
        bank::check_label(&make.name, "the voice's name at the provider")?;
        bank::check_label(&make.language, "the language")?;
        // A pointer stands: no second make is sent and no second price is held; its make is asked about with the
        // look, which declares no money.
        // A pointer whose make its filler told not done goes in this act, and the voice is made again.
        let mut told_not_done = None;
        if let Some((key, row)) = target_of(view, cx, &make.voice, &make.provider) {
            let stands: TargetRow = read_row(&row, "the stored pointer")?;
            match told_of(view, cx, &stands) {
                Some((told_key, told)) if is_making(&stands) && !told.done => {
                    told_not_done = Some((key, row, told_key))
                }
                _ => {
                    return Err(Refusal::new(
                        words::TARGET_EXISTS,
                        format!(
                            "the voice has a pointer at this provider: {} it, or {} it first",
                            verbs::TARGET_LOOK,
                            verbs::TARGET_DROP
                        ),
                    ));
                }
            }
        }
        let packs = packs_of(view, cx, &make.voice, make.include_generated)?;
        if packs.is_empty() {
            return Err(Refusal::new(
                words::NO_VOICE,
                "the voice holds no captured or designed clips here (a generated pack is never the only source)",
            ));
        }
        let clips = packs
            .iter()
            .flat_map(|(_, pack)| pack.clips.iter().cloned())
            .collect();
        let request = CloneMake {
            act: cx.act,
            provider: make.provider.clone(),
            route: make.route.clone(),
            name: make.name,
            language: make.language,
            clips,
        };
        let to = PortCall::new(port::CLONER, port::MAKE).filled_by(make.filler.clone());
        let made: CloneMade = match core.call_port(&to, &encode(&request), None) {
            PortAnswer::Answered(bytes) => decode(&bytes, "the filler's answer")?,
            PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
            // The filler's act was applied before and its answer is not at hand: the provider is asked later.
            PortAnswer::DoneNotAtHand(_) => CloneMade {
                provider_voice_id: None,
                state: TargetState::Making,
            },
            PortAnswer::Refused(refusal) => {
                return Err(Refusal::new(
                    words::MAKE_FAILED,
                    format!("the filler refused the make: {}", refusal.word),
                ));
            }
            PortAnswer::Journalled(_) => return Err(unreadable("the filler's answer")),
        };
        let state = bank::settled(&made)?;
        let crossed = intake::id_crossed(
            made.provider_voice_id.as_deref(),
            &intake::in_force(cx.settings.get(&keys::REF_INTAKE)),
        );
        let target = TargetRow {
            voice: make.voice,
            provider: make.provider,
            filler: make.filler,
            made_by_act: cx.act,
            provider_voice_id: made.provider_voice_id,
            state,
            persons: persons_of(&packs),
            route: make.route,
            clips_digest: Some(bank::clips_digest(&packs)),
            include_generated: make.include_generated,
        };
        // The pointer told not done is replaced in place, or goes from the other table of pointers.
        let batch = match told_not_done {
            Some((key, row, told_key)) if key.table == table_of_target(&target) => self
                .put_target(cx, view, core, &target, Some(&row))?
                .delete(told_key),
            Some((key, row, told_key)) => self
                .settle(cx, view, core, &key, &row, None)?
                .delete(told_key)
                .and(self.put_target(cx, view, core, &target, None)?),
            None => self.put_target(cx, view, core, &target, None)?,
        };
        answer(&TargetStateSeen { state, crossed }, batch)
    }

    /// What the provider says became of the make of a pointer, asked by the act that made it.
    fn seen_at_provider(
        &self,
        core: &dyn CoreCalls,
        target: &TargetRow,
    ) -> Result<CloneSeen, Refusal> {
        let to = PortCall::new(port::CLONER, port::LOOK).filled_by(target.filler.clone());
        let request = CloneLook {
            act: target.made_by_act,
            provider: target.provider.clone(),
            route: target.route.clone(),
        };
        decode(
            &core.call_port(&to, &encode(&request), None).answered()?,
            "the filler's look",
        )
    }

    /// `agentvoice.target.look`: ask the provider what became of the make of a pointer that is not verified, and
    /// settle the row by it. A make the provider documents it holds none of failed: the pointer goes in this batch.
    fn target_look(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let look: TargetLook = decode(args, "the pointer to look at")?;
        // No pointer stands: its last drop answers, with the end told of its delete so far.
        let Some((key, row)) = target_of(view, cx, &look.voice, &look.provider) else {
            let last = shown(
                view,
                cx,
                &target_key(&kinds::TARGET_DROP, &cx.place, &look.voice, &look.provider),
            )
            .ok_or_else(no_such_target)?;
            let last: DropRow = read_row(&last, "the pointer's last drop")?;
            return answer(
                &TargetLooked::Dropped {
                    dropped: TargetDropped {
                        asked_provider: true,
                        deleted: last.deleted,
                        word: last.word,
                    },
                },
                Batch::new(),
            );
        };
        let target: TargetRow = read_row(&row, "the stored pointer")?;
        let told = told_of(view, cx, &target);
        if let Some((told_key, told)) = told.filter(|_| is_making(&target)) {
            // Settled from the end its filler told, with no request to the provider; the told row goes with it.
            let settled = settled_by_told(target, &told)?;
            let batch = self
                .settle(cx, view, core, &key, &row, settled.as_ref())?
                .delete(told_key);
            let looked = match settled {
                None => TargetLooked::Failed,
                Some(target) => TargetLooked::Stands {
                    state: target.state,
                    crossed: intake::id_crossed(
                        target.provider_voice_id.as_deref(),
                        &intake::in_force(cx.settings.get(&keys::REF_INTAKE)),
                    ),
                },
            };
            return answer(&looked, batch);
        }
        if target.state == TargetState::Verified {
            return answer(
                &TargetLooked::Stands {
                    state: target.state,
                    crossed: Vec::new(),
                },
                Batch::new(),
            );
        }
        match self.seen_at_provider(core, &target)? {
            CloneSeen::Made {
                provider_voice_id,
                state,
            } => {
                let made = CloneMade {
                    provider_voice_id: Some(provider_voice_id),
                    state,
                };
                let state = bank::settled(&made)?;
                let crossed = intake::id_crossed(
                    made.provider_voice_id.as_deref(),
                    &intake::in_force(cx.settings.get(&keys::REF_INTAKE)),
                );
                let target = TargetRow {
                    provider_voice_id: made.provider_voice_id,
                    state,
                    ..target
                };
                answer(
                    &TargetLooked::Stands { state, crossed },
                    self.put_target(cx, view, core, &target, Some(&row))?,
                )
            }
            CloneSeen::NotThere => answer(&TargetLooked::Failed, Batch::new().delete(key)),
            CloneSeen::CannotTell => answer(
                &TargetLooked::Stands {
                    state: target.state,
                    crossed: Vec::new(),
                },
                Batch::new(),
            ),
        }
    }

    fn target_drop(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let drop: TargetDrop = decode(args, "the pointer to drop")?;
        let (key, row) =
            target_of(view, cx, &drop.voice, &drop.provider).ok_or_else(no_such_target)?;
        let target: TargetRow = read_row(&row, "the stored pointer")?;
        // A pointer still making names no id yet: the provider is asked by the make's act id first, so a copy it made
        // is deleted too. Without an id there is no provider delete, even when the pointer is cleared locally.
        let nothing_sent = TargetDropped {
            asked_provider: false,
            deleted: None,
            word: String::new(),
        };
        // A told make settles the pointer first, with no look sent; its told row goes with the pointer.
        let told = told_of(view, cx, &target).filter(|_| is_making(&target));
        let gone = told
            .as_ref()
            .map_or(Batch::new(), |(told_key, _)| {
                Batch::new().delete(told_key.clone())
            })
            .delete(key);
        let provider_voice_id = match (
            &target.provider_voice_id,
            told.map(|(_, told)| settled_by_told(target.clone(), &told))
                .transpose()?,
        ) {
            (Some(id), _) => id.clone(),
            (None, Some(None)) => return answer(&nothing_sent, gone),
            (None, Some(Some(settled))) => settled.provider_voice_id.unwrap_or_default(),
            (None, None) => match self.seen_at_provider(core, &target)? {
                CloneSeen::Made {
                    provider_voice_id, ..
                } => provider_voice_id,
                CloneSeen::NotThere => return answer(&nothing_sent, gone),
                // Only this uncertain lookup needs Owner access to discard the last local handle.
                CloneSeen::CannotTell if core.grant_basis().is_granted() => {
                    return answer(&nothing_sent, gone);
                }
                CloneSeen::CannotTell => {
                    return Err(Refusal::new(
                        words::CANNOT_TELL,
                        format!(
                            "the provider does not tell whether it holds this pointer's voice: the pointer stays; {} it later, or drop it with Owner access",
                            verbs::TARGET_LOOK
                        ),
                    ));
                }
            },
        };
        let to = PortCall::new(port::CLONER, port::DELETE).filled_by(target.filler.clone());
        let deleted = match core.call_port(
            &to,
            &encode(&CloneDelete {
                provider: target.provider,
                route: target.route,
                provider_voice_id,
                act: cx.act,
            }),
            None,
        ) {
            // `false` is "not known inside the act": the filler tells the end by `agentvoice.cloner.told`.
            PortAnswer::Answered(bytes) => decode::<CloneDeleted>(&bytes, "the filler's answer")?
                .deleted
                .then_some(true),
            PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
            PortAnswer::DoneNotAtHand(_) => None,
            other => {
                return Err(other
                    .answered()
                    .err()
                    .unwrap_or_else(|| unreadable("the filler's answer")));
            }
        };
        // The pointer goes; its last drop stays under its key, waiting for the end the filler tells.
        let last_key = target_key(&kinds::TARGET_DROP, &cx.place, &drop.voice, &drop.provider);
        let over = shown(view, cx, &last_key)
            .map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let last = DropRow {
            filler: target.filler,
            act: cx.act,
            deleted,
            word: String::new(),
        };
        let draft = Draft::in_form(last_key.clone(), kinds::TARGET_DROP, cx.place, &last)
            .map_err(|_| unreadable("the last drop"))?;
        let batch = Batch::new().put(draft).expect(last_key, over).and(gone);
        answer(
            &TargetDropped {
                asked_provider: true,
                deleted,
                word: String::new(),
            },
            batch,
        )
    }

    /// `agentvoice.cloner.told`, filled here: the end of a make or a delete that left after its act's commit, told by
    /// the pointer's filler from an act of its own. It is heard only for a row that waits for exactly that word; any
    /// other told changes nothing. It writes the end on the row as read, and nothing else.
    fn target_told(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let told: CloneTold = decode(args, "the told end")?;
        if !is_a_word(&told.word) || (told.done && !told.word.is_empty()) {
            return Err(unreadable(
                "the told word (a name of at most 128 bytes, empty when done)",
            ));
        }
        match told.what {
            ToldOf::Made => {
                let row = ToldMakeRow {
                    act: told.act,
                    teller: cx.actor,
                    done: told.done,
                    provider_voice_id: told.provider_voice_id,
                    word: told.word,
                    at: cx.at,
                };
                // Read by the rule a look's answer is settled by: done names the provider's id, not done names none.
                if row.done != row.provider_voice_id.is_some() {
                    return Err(unreadable(
                        "a make told done names the provider's id, and one told not done names none",
                    ));
                }
                bank::settled(&CloneMade {
                    provider_voice_id: row.provider_voice_id.clone(),
                    state: TargetState::Verified,
                })?;
                let waits = |target: &TargetRow| {
                    target.made_by_act == told.act
                        && is_making(target)
                        && cx.is_own_act_of(&target.filler)
                };
                // Shown the pointer, this act settles it (not today: the entry is shown no row under a reader rule, AV-5).
                if let Some((key, pointer, target)) =
                    first_waiting(view, cx, &kinds::TARGET_TABLES, waits)
                {
                    let settled = settled_by_told(target, &row)?;
                    return answer(
                        &(),
                        self.settle(cx, view, core, &key, &pointer, settled.as_ref())?,
                    );
                }
                // Else the end waits in a plain row of its own for the act shown the pointer; the first told stands.
                let key = told_key(told.act, cx.actor);
                if shown(view, cx, &key).is_some() {
                    return answer(&(), Batch::new());
                }
                let draft = Draft::in_form(key.clone(), kinds::TOLD_MAKE, cx.place, &row)
                    .map_err(|_| unreadable("the told make"))?;
                answer(&(), Batch::new().put(draft).expect(key, Expected::Absent))
            }
            ToldOf::Deleted => {
                let waits = |last: &DropRow| {
                    last.act == told.act && last.deleted.is_none() && cx.is_own_act_of(&last.filler)
                };
                let Some((key, row, last)) = first_waiting(view, cx, &[kinds::TARGET_DROP], waits)
                else {
                    return answer(&(), Batch::new());
                };
                let last = DropRow {
                    deleted: Some(told.done),
                    word: told.word,
                    ..last
                };
                let draft = Draft::in_form(key.clone(), kinds::TARGET_DROP, row.place, &last)
                    .map_err(|_| unreadable("the last drop"))?;
                answer(
                    &(),
                    Batch::new()
                        .put(draft)
                        .expect(key, Expected::Version(row.version())),
                )
            }
        }
    }

    fn voice_for(&self, cx: &ActContext, view: &dyn View, args: &[u8]) -> Result<Answer, Refusal> {
        let asked: VoiceFor = decode(args, "the call to speak")?;
        let fallback = cx
            .settings
            .get(&keys::FALLBACK_VOICE)
            .and_then(|value| value.as_text())
            .filter(|voice| !voice.is_empty());
        // The voice asked for first, then the fallback the Owner named; a voice this act is not shown is no voice.
        // NOT BUILT (need G35): the route of a clip to the provider is not asked before the attempt.
        let mut stale = false;
        for (voice, is_fallback) in std::iter::once((asked.voice.as_str(), false))
            .chain(fallback.map(|voice| (voice, true)))
        {
            // A fallback is a designed voice: one with a captured pack is passed over.
            if is_fallback
                && packs_of(view, cx, voice, true)?
                    .iter()
                    .any(|(key, _)| key.table == kinds::REF)
            {
                continue;
            }
            if !asked.clip_each_call {
                let Some((_, row)) = target_of(view, cx, voice, &asked.provider) else {
                    continue;
                };
                let mut target: TargetRow = read_row(&row, "the stored pointer")?;
                // A told make counts as a look would settle it; an act that writes settles the row.
                if let Some((_, told)) = told_of(view, cx, &target).filter(|_| is_making(&target)) {
                    let Some(settled) = settled_by_told(target, &told)? else {
                        continue;
                    };
                    target = settled;
                }
                let (TargetState::Verified, Some(provider_voice_id)) =
                    (target.state, target.provider_voice_id)
                else {
                    continue;
                };
                // Old `ref_bank.rs`: a pointer whose clips changed or were removed is evicted or stale, not handed.
                if target.clips_digest
                    != Some(bank::clips_digest(&packs_of(
                        view,
                        cx,
                        voice,
                        target.include_generated,
                    )?))
                {
                    stale = true;
                    continue;
                }
                return answer(&VoiceGiven::Target { provider_voice_id }, Batch::new());
            }
            let packs = packs_of(view, cx, voice, asked.include_generated)?;
            let chosen = match &asked.register {
                Some(register) => packs
                    .into_iter()
                    .find(|(_, pack)| &pack.register == register),
                None => packs.into_iter().next(),
            };
            if let Some((_, pack)) = chosen {
                if !pack.clips.iter().all(bank::is_wav_with_words) {
                    return Err(Refusal::new(
                        words::REF_INVALID,
                        "a voice reference is a WAV with its transcript",
                    ));
                }
                return answer(
                    &VoiceGiven::Clips {
                        voice: pack.voice,
                        register: pack.register,
                        clips: pack.clips,
                    },
                    Batch::new(),
                );
            }
        }
        let why = if stale {
            "the voice's pointer is evicted or stale: its clips changed or were removed"
        } else {
            "no voice this call may use"
        };
        Err(Refusal::new(
            words::NO_VOICE,
            format!("{why}; {} names none that stands", keys::FALLBACK_VOICE),
        ))
    }
}

impl CompiledBody for AgentVoicesBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        _pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        use core_pack_api::PowerRequirement;
        let Some(verb) = self.declaration.verbs.iter().find(|v| &v.name == name) else {
            return Ok(PowerRequirement::ordinary());
        };
        let frame = read_input(verb, &cx.place, input)?;
        if name == &verbs::REF_REMOVE {
            let remove: RefRemove = decode(&frame.args, "the pack to remove")?;
            let (key, row) = kinds::REF_TABLES
                .iter()
                .map(|table| ref_key(table, &cx.place, &remove.voice, &remove.register))
                .find_map(|key| shown(view, cx, &key).map(|row| (key, row)))
                .ok_or_else(|| {
                    Refusal::new(
                        words::NO_SUCH_REF,
                        "no pack of clips for this voice and register here",
                    )
                })?;
            let pack: RefRow = read_row(&row, "the stored pack")?;
            let bound = vec![(key, row.version())];
            if let Origin::Captured { person } = pack.origin
                && cx.actor.person_id() != Some(person)
            {
                return Ok(PowerRequirement::act_power_bound(bound));
            }
            return Ok(PowerRequirement::ordinary_bound(bound));
        }
        if name == &verbs::TARGET_DROP {
            let drop: TargetDrop = decode(&frame.args, "the pointer to drop")?;
            let (key, row) = target_of(view, cx, &drop.voice, &drop.provider).ok_or_else(|| {
                Refusal::new(
                    words::NO_SUCH_TARGET,
                    "no pointer for this voice and provider here",
                )
            })?;
            let target: TargetRow = read_row(&row, "the stored pointer")?;
            let bound = vec![(key, row.version())];
            let told = told_of(view, cx, &target).filter(|_| is_making(&target));
            if target.provider_voice_id.is_none() && told.is_none() {
                // Still-making target: never call provider while selecting; succeed without asking
                // when provider answers Made or NotThere, and allow CannotTell drop when power held.
                return Ok(PowerRequirement::optional_act_power_bound(bound));
            }
            return Ok(PowerRequirement::ordinary_bound(bound));
        }
        Ok(PowerRequirement::ordinary())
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
            .declaration
            .verbs
            .iter()
            .find(|verb| &verb.name == name)
            .ok_or_else(|| {
                Refusal::new(
                    words::NO_SUCH_ENTRY,
                    format!("the {PACK} pack has no entry {name}"),
                )
            })?;
        let args = read_input(verb, &cx.place, input)?.args;
        match name {
            n if n == &verbs::REF_ADD => self.ref_add(cx, view, &args, core),
            n if n == &verbs::REF_REMOVE => self.ref_remove(cx, view, &args, core),
            n if n == &verbs::TARGET_MAKE => self.target_make(cx, view, &args, core),
            n if n == &verbs::TARGET_LOOK => self.target_look(cx, view, &args, core),
            n if n == &verbs::TARGET_DROP => self.target_drop(cx, view, &args, core),
            n if n == &verbs::TARGET_TOLD => self.target_told(cx, view, &args, core),
            _ => self.voice_for(cx, view, &args),
        }
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
