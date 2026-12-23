//! The compiled body: the reads here, the claims an act is shown in `claims`, the writes in `writes`.

mod cards;
mod claims;
mod continuity;
mod kit;
mod seat;
mod writes;

use crate::expression::{self, Candidate};
use crate::forms::board::{Cell, CellValue, SectionAnswer, SectionRequest, TypedRow};
use crate::forms::{
    CardArgs, CaseRef, ClaimState, ExpressionGetArgs, ExpressionLive, ExpressionRef, ExpressionSet,
    ExpressionValue, ExpressionWritten, OfPerson, SaidBy, StandingBlock, StandingClaimArgs,
    StandingCompileArgs, StandingRef, StandingWritten,
};
use crate::{declaration, keys, kinds, standing, verbs, words};
use claims::{Claims, Read};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::WriterClass;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{KindDecl, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use writes::{ClaimWrite, written};

/// The persona pack's body.
pub struct PersonaBody {
    declaration: Declaration,
    pin: Pin,
}

impl PersonaBody {
    pub fn new() -> PersonaBody {
        let declaration = declaration();
        let pin = declaration.pin();
        PersonaBody { declaration, pin }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration
            .kinds
            .iter()
            .find(|k| &k.name == name)
            .expect("a kind this pack declares")
    }

    /// The verb's own form, read off the core's frame as its declaration says.
    fn args<T: DeserializeOwned>(
        &self,
        name: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<T, Refusal> {
        let verb = self
            .declaration
            .verbs
            .iter()
            .find(|v| &v.name == name)
            .expect("a verb this pack declares");
        let frame = read_input(verb, &cx.place, input)?;
        postcard::from_bytes(&frame.args)
            .map_err(|e| Refusal::new(words::INPUT_UNREADABLE, format!("{name}: {e}")))
    }
}

/// WHO READS A PERSON'S BOOK (its exchanges, cases, rulings and kit): the person, an Owner (in his own act or in a
/// body's act he started: a read decides nothing), and the persons he names in the risky Setting
/// `persona.books.readers`. Any other member of the world is refused at these four verbs; the core's own reads of the
/// kinds (`memory.read_by_kind`, `memory.search`) are not stopped by it (need PERSON-BOOK-BAND).
fn may_read_the_book_of(cx: &ActContext, core: &dyn CoreCalls, person: &Id) -> Result<(), Refusal> {
    if &cx.actor.id == person || core.grant_basis().is_granted() {
        return Ok(());
    }
    Err(Refusal::new(
        words::NOT_THE_SUBJECT,
        format!(
            "a person's exchanges, cases, rulings and kit are read by the person or an authorized reader"
        ),
    ))
}

/// True when the Gate's single chosen Grant basis is granted on a direct call (never a nested call).
pub(crate) fn direct_owner_access(core: &dyn CoreCalls) -> bool {
    !core.called_by_a_body() && core.grant_basis().is_granted()
}

/// A read's answer.
pub(super) fn read<T: Serialize>(output: &T) -> Result<Answer, Refusal> {
    Ok(Answer {
        output: postcard::to_allocvec(output).expect("plain data encodes"),
        ..Answer::default()
    })
}

/// The values that stand among `live` claims of the expression family about ONE subject, in the family's order.
fn standing_values(live: &[&Read]) -> Vec<ExpressionLive> {
    let moment = |m: Option<Moment>| m.unwrap_or(Moment(0));
    let read: Vec<(Candidate, ExpressionValue, SaidBy)> = live
        .iter()
        .filter_map(|r| {
            let value = expression::from_claim(&r.claim.predicate, &r.claim.value)?;
            // CHOICE[persona-accepted-proposal]: a claim a model wrote that waited (a model's inference, a model's
            // value beside the person's word) is live only by a person's accept, which stamps its row: from that
            // moment it ranks as the person's word. A model's claim that was live at birth carries its own stamp and
            // ranks as what it is, whatever moment it says it holds from.
            let accepted =
                r.claim.writer.class != WriterClass::Human && r.stamped_by != r.claim.writer.id;
            // The accept is the person's act, whoever proposed: an accepted claim of a source this family does not
            // write (a pack's proposal under its own Grant is a tool's output) acts, said as a proposal; an
            // unaccepted one never acts.
            let said_by = expression::said_by(r.claim.source)
                .or_else(|| accepted.then_some(SaidBy::Inferred))?;
            let (rank, from) = if accepted {
                (SaidBy::Stated, moment(r.claim.believed.from))
            } else {
                (said_by, moment(r.claim.holds.from))
            };
            Some((
                Candidate {
                    predicate: r.claim.predicate.clone(),
                    said_by: rank,
                    from,
                    learned: moment(r.claim.believed.from),
                    claim: r.key.clone(),
                },
                value,
                said_by,
            ))
        })
        .collect();
    let candidates: Vec<Candidate> = read.iter().map(|(c, _, _)| c.clone()).collect();
    let of = |key: &RowKey| read.iter().find(|(c, _, _)| &c.claim == key);
    expression::live_values(&candidates)
        .into_iter()
        .filter_map(|w| {
            of(&w.claim).map(|(_, value, said_by)| ExpressionLive {
                value: value.clone(),
                said_by: *said_by,
                claim: w.claim.clone(),
                since: w.from,
            })
        })
        .collect()
}

impl PersonaBody {
    /// `persona.standing.compile`: the block of `args.agent` at the place of the call, for that agent alone (old
    /// `standing.rs` lines 346 to 347). A pair with no name set, or no room kept for it, gives no block. Else the
    /// live claims the reader is shown, in `standing::rank`'s order (the core's claim holds no salience to rank by),
    /// whole claims cut from the end to the room: the reserve, or the session's room when that is smaller. A reserve
    /// larger than a session is cut and refuses no turn (design choice 6).
    fn standing_block(
        &self,
        claims: &Claims,
        args: StandingCompileArgs,
    ) -> Result<Answer, Refusal> {
        let cx = claims.cx;
        if cx.actor.id != args.agent {
            return Err(Refusal::new(
                words::NOT_THE_SUBJECT,
                "a standing block is compiled for its own agent",
            ));
        }
        let name = cx
            .settings
            .get(&keys::STANDING_NAME)
            .and_then(Value::as_text)
            .unwrap_or_default();
        let reserve = cx
            .settings
            .get(&keys::STANDING_RESERVE)
            .and_then(Value::as_int)
            .unwrap_or(0);
        let room = standing::room(reserve, args.room_tokens);
        if !standing::names_a_block(name) || room == 0 {
            return read(&StandingBlock::default());
        }
        let live = claims.live_about(&kinds::STANDING, &args.agent).into_iter();
        let ranked = standing::rank(
            live.map(|r| standing::Ranked {
                persons_own: r.claim.writer.class == WriterClass::Human,
                believed_from: r.claim.believed.from,
                line: format!("{}: {}", r.claim.predicate, r.claim.value),
                key: r.key,
            })
            .collect(),
        );
        let (text, used, cut) = standing::compile(&ranked, room);
        read(&StandingBlock {
            name: name.to_string(),
            text,
            claims: used,
            cut,
            tokens: room,
        })
    }

    /// `persona.expression.get`: at most one value for each predicate, among the live claims about the subject that
    /// the reader is shown at the place of the call.
    fn expression_get(&self, claims: &Claims, args: ExpressionGetArgs) -> Result<Answer, Refusal> {
        let live = claims.live_about(&kinds::EXPRESSION, &args.subject);
        read(&ExpressionSet {
            live: standing_values(&live.iter().collect::<Vec<_>>()),
        })
    }

    /// `persona.board_section`, the filler's entry of `board.section`: how each person the reader is shown at the
    /// place wants to be spoken to, one typed row for each value that stands (the claim's key, whose it is, the
    /// value, who said it). It reads under the pack's own power narrowed by the caller's audience, so a claim of a
    /// world the reader may not see is no row and no source. The section rides the state part of a frame.
    fn board_section(&self, claims: &Claims, request: SectionRequest) -> Result<Answer, Refusal> {
        if request.part != crate::forms::board::Part::State {
            return read(&SectionAnswer::default());
        }
        let live = claims.live(&kinds::EXPRESSION);
        let mut people: std::collections::BTreeMap<_, Vec<&Read>> = Default::default();
        for read in &live {
            people.entry(read.subject).or_default().push(read);
        }
        let mut rows = Vec::new();
        for (person, theirs) in people {
            for value in standing_values(&theirs) {
                let (label, words) = expression::to_claim(&value.value)?;
                let cells = vec![
                    Cell {
                        label: "person".into(),
                        value: CellValue::Person(person),
                    },
                    Cell {
                        label: label.as_str().rsplit('.').next().unwrap_or_default().into(),
                        value: CellValue::Text(words),
                    },
                    Cell {
                        label: "said_by".into(),
                        value: CellValue::Text(format!("{:?}", value.said_by).to_lowercase()),
                    },
                ];
                rows.push(TypedRow {
                    key: value.claim,
                    cells,
                    verbs: Vec::new(),
                    pinned: false,
                });
            }
        }
        let total = rows.len() as u64;
        let after = request
            .after
            .and_then(|key| rows.iter().position(|row| row.key == key))
            .map_or(0, |at| at + 1);
        let rows = rows
            .into_iter()
            .skip(after)
            .take(request.rows_max as usize)
            .collect();
        read(&SectionAnswer {
            rows,
            total,
            counts: Vec::new(),
        })
    }
}

impl Default for PersonaBody {
    fn default() -> PersonaBody {
        PersonaBody::new()
    }
}

impl CompiledBody for PersonaBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        use core_pack_api::PowerRequirement;
        let actor = cx.actor.id;
        let nested = pick.called_by_a_body();
        if name == &verbs::RULING_ADD {
            let args: crate::forms::RulingArgs = self.args(name, cx, input)?;
            if nested {
                let word = if args.person != actor {
                    words::NOT_THE_SUBJECT
                } else {
                    words::RULING_IS_THE_OWNERS
                };
                return Err(Refusal::new(word, "a ruling requires a direct call"));
            }
            return Ok(PowerRequirement::act_power());
        }
        if name == &verbs::SEAT_ADMIT {
            let _: crate::forms::SeatAdmitArgs = self.args(name, cx, input)?;
            if nested {
                return Err(Refusal::new(
                    words::SEAT_IS_THE_OWNERS,
                    "admitting a seat requires a direct call",
                ));
            }
            return Ok(PowerRequirement::act_power());
        }
        if name == &verbs::PROBE_ADD {
            let _: crate::forms::ProbeArgs = self.args(name, cx, input)?;
            if nested {
                return Err(Refusal::new(
                    words::PROBE_IS_SEALED,
                    "authoring a probe requires a direct call",
                ));
            }
            return Ok(PowerRequirement::act_power());
        }
        if name == &verbs::PROBE_LIST {
            let _: OfPerson = self.args(name, cx, input)?;
            if nested {
                return Err(Refusal::new(
                    words::PROBE_IS_SEALED,
                    "reading probes requires a direct call",
                ));
            }
            return Ok(PowerRequirement::act_power());
        }
        if name == &verbs::STANDING_SET {
            let args: StandingClaimArgs = self.args(name, cx, input)?;
            if args.text.trim().is_empty() {
                return Err(Refusal::new(
                    words::VALUE_REFUSED,
                    "a standing claim has words",
                ));
            }
            let writer_id = pick.writer().map_or(actor, |w| w.id);
            if args.agent == writer_id {
                return Ok(PowerRequirement::ordinary());
            }
            if nested {
                return Err(Refusal::new(
                    words::NOT_THE_SUBJECT,
                    "a standing fact requires a direct call",
                ));
            }
            return Ok(PowerRequirement::act_power());
        }
        if name == &verbs::EXCHANGE_ADD {
            let args: crate::forms::ExchangeArgs = self.args(name, cx, input)?;
            let writer_id = pick.writer().map_or(actor, |w| w.id);
            if args.person != writer_id && nested {
                return Err(Refusal::new(
                    words::NOT_THE_SUBJECT,
                    "requires a direct call",
                ));
            }
            if args.signal != crate::forms::Signal::Unmarked && args.next.is_none() {
                return Err(Refusal::new(
                    words::SIGNAL_IS_THE_OWNERS,
                    "a signal says what the owner's next message meant: an Owner states it, with that message named in `next`; anyone else adds the exchange unmarked",
                ));
            }
            let needs = args.person != writer_id || args.signal != crate::forms::Signal::Unmarked;
            if !needs {
                return Ok(PowerRequirement::ordinary());
            }
            if nested {
                return Err(Refusal::new(
                    words::NOT_THE_SUBJECT,
                    "requires a direct call",
                ));
            }
            return Ok(PowerRequirement::act_power());
        }
        if name == &verbs::EXCHANGE_ADD_ALL {
            let args: crate::forms::ExchangesArgs = self.args(name, cx, input)?;
            if args.exchanges.len() > continuity::EXCHANGES_MAX {
                return Err(Refusal::new(
                    words::VALUE_REFUSED,
                    format!(
                        "one call adds at most {} exchanges (the ceiling EXCHANGES_MAX)",
                        continuity::EXCHANGES_MAX
                    ),
                ));
            }
            let writer_id = pick.writer().map_or(actor, |w| w.id);
            for e in &args.exchanges {
                if e.person != writer_id && nested {
                    return Err(Refusal::new(
                        words::NOT_THE_SUBJECT,
                        "requires a direct call",
                    ));
                }
                if e.signal != crate::forms::Signal::Unmarked && e.next.is_none() {
                    return Err(Refusal::new(
                        words::SIGNAL_IS_THE_OWNERS,
                        "a signal says what the owner's next message meant: an Owner states it, with that message named in `next`; anyone else adds the exchange unmarked",
                    ));
                }
            }
            let needs = args
                .exchanges
                .iter()
                .any(|e| e.person != writer_id || e.signal != crate::forms::Signal::Unmarked);
            if !needs {
                return Ok(PowerRequirement::ordinary());
            }
            if nested {
                return Err(Refusal::new(
                    words::NOT_THE_SUBJECT,
                    "requires a direct call",
                ));
            }
            return Ok(PowerRequirement::act_power());
        }
        if name == &verbs::CASE_PROPOSE {
            let args: crate::forms::CaseArgs = self.args(name, cx, input)?;
            if let Some(why) = crate::case::refused(&args) {
                return Err(Refusal::new(words::VALUE_REFUSED, why));
            }
            let by_owner = cx
                .settings
                .get(&keys::CASE_ACCEPT_BY)
                .and_then(Value::as_text)
                .unwrap_or(crate::declaration::ACCEPT_BY_OWNER)
                == crate::declaration::ACCEPT_BY_OWNER;
            let writer = pick.writer();
            if writer.is_some_and(|w| w.class == WriterClass::Human) {
                if by_owner {
                    if nested {
                        return Err(Refusal::new(
                            words::ACCEPT_IS_THE_OWNERS,
                            "requires a direct call",
                        ));
                    }
                    return Ok(PowerRequirement::act_power());
                }
                if writer.is_some_and(|w| w.id != args.person) {
                    if nested {
                        return Err(Refusal::new(
                            words::NOT_THE_SUBJECT,
                            "requires a direct call",
                        ));
                    }
                    return Ok(PowerRequirement::act_power());
                }
            }
            return Ok(PowerRequirement::ordinary());
        }
        if name == &verbs::CASE_ACCEPT {
            let args: CaseRef = self.args(name, cx, input)?;
            let by_owner = cx
                .settings
                .get(&keys::CASE_ACCEPT_BY)
                .and_then(Value::as_text)
                .unwrap_or(crate::declaration::ACCEPT_BY_OWNER)
                == crate::declaration::ACCEPT_BY_OWNER;
            if by_owner {
                if nested {
                    return Err(Refusal::new(
                        words::ACCEPT_IS_THE_OWNERS,
                        "requires a direct call",
                    ));
                }
                return Ok(PowerRequirement::act_power());
            }
            let Some(row) = pick
                .read_row(view, &args.claim)
                .filter(|r| r.kind == kinds::CASE && r.place.is_inside(&cx.place))
            else {
                return Err(Refusal::new(
                    words::NO_SUCH_ROW,
                    "no claim of this kind with that key is shown to the caller here",
                ));
            };
            let bound = vec![(args.claim.clone(), row.version())];
            if let Some(claim) = row.read::<core_pack_api::rows::memory::ClaimBody>() {
                let subj = view
                    .get(&RowKey::by_id(
                        core_pack_api::rows::memory::TABLE_ENTITY,
                        claim.subject.0,
                    ))
                    .and_then(|r| r.read::<core_pack_api::rows::memory::EntityBody>())
                    .and_then(|e| e.fields.get("person").cloned());
                if subj.as_deref() == Some(&claims::subject_field(&actor)) {
                    return Ok(PowerRequirement::ordinary_bound(bound));
                }
            }
            if nested {
                return Err(Refusal::new(
                    words::NOT_THE_SUBJECT,
                    "requires a direct call",
                ));
            }
            return Ok(PowerRequirement::act_power_bound(bound));
        }
        if name == &verbs::CASE_STRIKE {
            let args: CaseRef = self.args(name, cx, input)?;
            let Some(row) = pick
                .read_row(view, &args.claim)
                .filter(|r| r.kind == kinds::CASE && r.place.is_inside(&cx.place))
            else {
                return Err(Refusal::new(
                    words::NO_SUCH_ROW,
                    "no case with that key is shown to the caller here",
                ));
            };
            let bound = vec![(args.claim.clone(), row.version())];
            let writer = pick
                .writer()
                .unwrap_or(core_pack_api::rows::memory::Writer {
                    id: actor,
                    class: WriterClass::Outside,
                });
            if let Some(claim) = row.read::<core_pack_api::rows::memory::ClaimBody>() {
                let own_proposal = claim.writer.id == writer.id
                    && claim.approval == core_pack_api::rows::memory::ApprovalState::Proposed;
                let subj = view
                    .get(&RowKey::by_id(
                        core_pack_api::rows::memory::TABLE_ENTITY,
                        claim.subject.0,
                    ))
                    .and_then(|r| r.read::<core_pack_api::rows::memory::EntityBody>())
                    .and_then(|e| e.fields.get("person").cloned());
                let own_casebook = writer.class == WriterClass::Human
                    && subj.as_deref() == Some(&claims::subject_field(&writer.id));
                if own_proposal || own_casebook {
                    return Ok(PowerRequirement::ordinary_bound(bound));
                }
            }
            if nested {
                return Err(Refusal::new(
                    words::NOT_THE_SUBJECT,
                    "requires a direct call",
                ));
            }
            return Ok(PowerRequirement::act_power_bound(bound));
        }
        if name == &verbs::SEAT_PROPOSE {
            let args: crate::forms::SeatProposeArgs = self.args(name, cx, input)?;
            let writer_id = pick.writer().map_or(actor, |w| w.id);
            if args.person == writer_id {
                return Ok(PowerRequirement::ordinary());
            }
            if nested {
                return Err(Refusal::new(
                    words::NOT_THE_SUBJECT,
                    "requires a direct call",
                ));
            }
            return Ok(PowerRequirement::act_power());
        }
        if name == &verbs::ANSWER_CHECK {
            let args: crate::forms::AnswerCheckArgs = self.args(name, cx, input)?;
            let writer_id = pick.writer().map_or(actor, |w| w.id);
            if args.person == writer_id {
                return Ok(PowerRequirement::ordinary());
            }
            if nested {
                return Err(Refusal::new(
                    words::NOT_THE_SUBJECT,
                    "requires a direct call",
                ));
            }
            return Ok(PowerRequirement::act_power());
        }
        if name == &verbs::EXCHANGE_LIST || name == &verbs::CASE_LIST || name == &verbs::RULING_LIST
        {
            let person = self.args::<OfPerson>(name, cx, input)?.person;
            if person == actor {
                return Ok(PowerRequirement::ordinary());
            }
            return Ok(PowerRequirement::act_power_or_named_readers(
                keys::BOOKS_READERS,
            ));
        }
        if name == &verbs::SEAT_LIST
            || name == &verbs::SEAT_THING
            || name == &verbs::UNADMITTED_LIST
        {
            let person = self.args::<OfPerson>(name, cx, input)?.person;
            if person == actor {
                return Ok(PowerRequirement::ordinary());
            }
            return Ok(PowerRequirement::act_power());
        }
        if name == &verbs::KIT_COMPILE {
            let args: crate::forms::KitCompileArgs = self.args(name, cx, input)?;
            if args.person == actor {
                return Ok(PowerRequirement::ordinary());
            }
            return Ok(PowerRequirement::act_power_or_named_readers(
                keys::BOOKS_READERS,
            ));
        }
        if name == &verbs::SNAPSHOT_PREVIEW || name == &verbs::SNAPSHOT_EXPORT {
            let args: CardArgs = if name == &verbs::SNAPSHOT_PREVIEW {
                self.args(name, cx, input)?
            } else {
                self.args::<crate::forms::CardExportArgs>(name, cx, input)?
                    .card
            };
            if cx.actor.id != args.subject {
                return Err(Refusal::new(
                    words::NOT_THE_SUBJECT,
                    "a card is previewed and exported by the person it is of",
                ));
            }
            if args.for_contact.is_some() {
                return Err(Refusal::new(
                    words::CONTACT_CARD_NOT_BUILT,
                    "a card for a contact is not built: no declared read answers that contact's Scope",
                ));
            }
            if pick.writer().map(|w| w.class) != Some(WriterClass::Human) {
                return Err(Refusal::new(words::NOT_A_PERSON, "a card is of a person"));
            }
            let restricted = cx
                .settings
                .get(&keys::SNAPSHOT_RESTRICTED)
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !restricted {
                return Ok(PowerRequirement::ordinary());
            }
            return Ok(PowerRequirement::optional_act_power());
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
        let write = ClaimWrite {
            cx,
            view,
            memory: core.memory(),
            subject_kind: self.kind(&kinds::SUBJECT),
            core,
        };
        let claims = Claims {
            cx,
            view,
            memory: core.memory(),
        };
        if name == &verbs::STANDING_PROPOSE || name == &verbs::STANDING_SET {
            write.standing(
                name,
                self.kind(&kinds::STANDING),
                self.args(name, cx, input)?,
            )
        } else if name == &verbs::EXPRESSION_SET || name == &verbs::EXPRESSION_PROPOSE {
            write.expression(
                name,
                self.kind(&kinds::EXPRESSION),
                self.args(name, cx, input)?,
            )
        } else if name == &verbs::STANDING_ACCEPT {
            let args: StandingRef = self.args(name, cx, input)?;
            let (claim, batch) = write.accept(self.kind(&kinds::STANDING), &args.claim, false)?;
            written(
                &StandingWritten {
                    claim,
                    state: ClaimState::Live,
                },
                ClaimState::Live,
                batch,
            )
        } else if name == &verbs::EXPRESSION_ACCEPT {
            let args: ExpressionRef = self.args(name, cx, input)?;
            let (claim, batch) = write.accept(self.kind(&kinds::EXPRESSION), &args.claim, true)?;
            written(
                &ExpressionWritten {
                    claim,
                    state: ClaimState::Live,
                },
                ClaimState::Live,
                batch,
            )
        } else if name == &verbs::EXPRESSION_RETRACT {
            write.retract(self.kind(&kinds::EXPRESSION), self.args(name, cx, input)?)
        } else if name == &verbs::EXPRESSION_GET {
            self.expression_get(&claims, self.args(name, cx, input)?)
        } else if name == &verbs::STANDING_COMPILE {
            self.standing_block(&claims, self.args(name, cx, input)?)
        } else if name == &verbs::SNAPSHOT_PREVIEW {
            claims.card_preview(core, self.args(name, cx, input)?)
        } else if name == &verbs::SNAPSHOT_EXPORT {
            claims.card_export(
                core,
                self.kind(&kinds::SNAPSHOT),
                write.write_context(),
                self.args(name, cx, input)?,
            )
        } else if name == &verbs::SNAPSHOT_GET {
            claims.card_get(self.args(name, cx, input)?)
        } else if name == &verbs::TURN_LIST {
            write.turn_list(self.args(name, cx, input)?)
        } else if name == &verbs::EXCHANGE_ADD {
            write.exchange_add(self.kind(&kinds::EXCHANGE), self.args(name, cx, input)?)
        } else if name == &verbs::EXCHANGE_ADD_ALL {
            write.exchange_add_all(self.kind(&kinds::EXCHANGE), self.args(name, cx, input)?)
        } else if name == &verbs::EXCHANGE_LIST {
            let person = self.args::<OfPerson>(name, cx, input)?.person;
            may_read_the_book_of(cx, core, &person)?;
            write.exchange_list(person)
        } else if name == &verbs::CASE_PROPOSE {
            write.case_propose(self.kind(&kinds::CASE), self.args(name, cx, input)?)
        } else if name == &verbs::CASE_ACCEPT {
            write.case_accept(self.kind(&kinds::CASE), self.args(name, cx, input)?)
        } else if name == &verbs::CASE_STRIKE {
            write.case_strike(self.kind(&kinds::CASE), self.args(name, cx, input)?)
        } else if name == &verbs::CASE_LIST {
            let person = self.args::<OfPerson>(name, cx, input)?.person;
            may_read_the_book_of(cx, core, &person)?;
            write.case_list(person)
        } else if name == &verbs::RULING_ADD {
            write.ruling_add(self.kind(&kinds::RULING), self.args(name, cx, input)?)
        } else if name == &verbs::RULING_LIST {
            let person = self.args::<OfPerson>(name, cx, input)?.person;
            may_read_the_book_of(cx, core, &person)?;
            write.ruling_list(person)
        } else if name == &verbs::KIT_COMPILE {
            let args: crate::forms::KitCompileArgs = self.args(name, cx, input)?;
            may_read_the_book_of(cx, core, &args.person)?;
            write.kit_compile(args)
        } else if name == &verbs::BOARD_SECTION {
            self.board_section(&claims, self.args(name, cx, input)?)
        } else if name == &verbs::SEAT_PROPOSE {
            write.seat_propose(self.kind(&kinds::SEAT_VERSION), self.args(name, cx, input)?)
        } else if name == &verbs::SEAT_ADMIT {
            write.seat_admit(self.kind(&kinds::SEAT), self.args(name, cx, input)?)
        } else if name == &verbs::SEAT_LIST
            || name == &verbs::SEAT_THING
            || name == &verbs::UNADMITTED_LIST
        {
            let person = self.args::<OfPerson>(name, cx, input)?.person;
            may_read_the_book_of(cx, core, &person)?;
            if name == &verbs::SEAT_LIST {
                write.seat_list(person)
            } else if name == &verbs::SEAT_THING {
                write.seat_thing(person)
            } else {
                write.unadmitted_list(person)
            }
        } else if name == &verbs::PROBE_ADD {
            write.probe_add(self.kind(&kinds::PROBE), self.args(name, cx, input)?)
        } else if name == &verbs::PROBE_LIST {
            write.probe_list(self.args::<OfPerson>(name, cx, input)?.person)
        } else if name == &verbs::ANSWER_CHECK {
            write.answer_check(self.kind(&kinds::UNADMITTED), self.args(name, cx, input)?)
        } else if name == &verbs::SEAT_MAKE {
            write.seat_make(self.args(name, cx, input)?)
        } else if name == &verbs::SEAT_COMPARE {
            write.seat_compare(self.args(name, cx, input)?)
        } else if name == &verbs::SEAT_RUN {
            write.seat_run(self.kind(&kinds::PROBE_ANSWER), self.args(name, cx, input)?)
        } else {
            Err(Refusal::new(
                words::NO_SUCH_ENTRY,
                format!("the persona pack has no entry {name}"),
            ))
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
            words::NO_SUCH_ENTRY,
            format!("the persona pack declares no hook {hook}"),
        ))
    }
}
