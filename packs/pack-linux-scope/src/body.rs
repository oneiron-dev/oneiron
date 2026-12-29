use crate::forms::{
    JournalRow, Pending, ScopeFacts, ScopeKey, ScopeLaunch, ScopeLookedUp, ScopeOutputAsk,
    ScopeSignal, ScopeState, ScopeStop, StopKind,
};
use crate::{
    BAD_ANSWER, BAD_INPUT, BAD_ROW, FORCED_STOP, HOST, JOURNAL, LinuxScopeBody, OUTCOME, Op, PACK,
    PORT, RECEIPT, UNANSWERED,
};
use core_pack_api::base::{
    Id,
    register::{Name, Refusal},
};
use core_pack_api::decls::secret::RequestClass;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, FarAnswer, HookOutcome, HookPoint,
    LookUpFrame, LookUpVerdict, OutcomeTold, OutsideOutcome, Pin, PortCall, RequestFrame,
    RequestKey, read_input,
};
use serde::{Serialize, de::DeserializeOwned};

// Postcard accepts trailing bytes and overlong integers. Only the exact wire form is evidence.
fn decode<T: DeserializeOwned + Serialize>(bytes: &[u8]) -> Option<T> {
    let value = postcard::from_bytes::<T>(bytes).ok()?;
    (postcard::to_allocvec(&value).ok()? == bytes).then_some(value)
}

fn bad_input() -> Refusal {
    Refusal::new(BAD_INPUT, "expected the declared scope input")
}

fn bad_answer() -> Refusal {
    Refusal::new(BAD_ANSWER, "expected the host answer in the declared form")
}

fn input<T: DeserializeOwned + Serialize>(bytes: &[u8]) -> Result<T, Refusal> {
    decode(bytes).ok_or_else(bad_input)
}

/// The core supplies just the arguments for a fill or outcome, never caller bindings.
fn read_frame(bytes: &[u8]) -> Option<Vec<u8>> {
    let frame: ActInput = postcard::from_bytes(bytes).ok()?;
    let bare = ActInput {
        args: frame.args,
        ..ActInput::default()
    };
    (bare.encode() == bytes).then_some(bare.args)
}

impl Op {
    fn reads_args(self, args: &[u8]) -> bool {
        match self {
            Self::Describe => decode::<()>(args).is_some(),
            Self::Launch => decode::<ScopeLaunch>(args).is_some(),
            Self::LookUp | Self::Forget => decode::<ScopeKey>(args).is_some(),
            Self::Stop => decode::<ScopeStop>(args).is_some(),
            Self::Signal => decode::<ScopeSignal>(args).is_some(),
            Self::Output => decode::<ScopeOutputAsk>(args).is_some(),
        }
    }

    fn receipt(self, key: Id, act: Id) -> LookUpFrame {
        LookUpFrame {
            method: "GET".into(),
            path: RECEIPT.into(),
            query: vec![
                ("key".into(), key.to_hex()),
                ("op".into(), self.suffix().into()),
                ("act".into(), act.to_hex()),
            ],
            headers: Vec::new(),
        }
    }

    fn call_host(
        self,
        core: &dyn CoreCalls,
        body: Vec<u8>,
        look_up: Option<LookUpFrame>,
    ) -> core_pack_api::PortAnswer {
        let request = RequestFrame {
            host: HOST.into(),
            method: "POST".into(),
            path: self.path(),
            body,
            look_up,
            ..RequestFrame::default()
        };
        core.call_port(
            &PortCall::new(PORT, self.under(PORT)),
            &request.encode(),
            None,
        )
    }

    fn read_host(self, core: &dyn CoreCalls, args: Vec<u8>) -> Result<FarAnswer, Refusal> {
        let bytes = self.call_host(core, args, None).answered()?;
        let far = FarAnswer::read(&bytes).ok_or_else(bad_answer)?;
        if far.status != 200 {
            return Err(Refusal::new(
                UNANSWERED,
                format!("{} returned {}", self.path(), far.status),
            ));
        }
        Ok(far)
    }

    fn read_plain(self, core: &dyn CoreCalls, args: Vec<u8>) -> Result<Answer, Refusal> {
        let far = self.read_host(core, args)?;
        if self == Self::Describe {
            decode::<ScopeFacts>(&far.body).ok_or_else(bad_answer)?;
        }
        Ok(Answer {
            output: far.body,
            ..Answer::default()
        })
    }

    fn look_up(
        self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        key: Id,
        args: Vec<u8>,
    ) -> Result<Answer, Refusal> {
        let far = self.read_host(core, args)?;
        let ScopeLookedUp {
            state: observed, ..
        } = decode(&far.body).ok_or_else(bad_answer)?;
        let stored = view.get(&RowKey::by_id(JOURNAL, key));
        let mut journal = match &stored {
            Some(row) if row.place.is_inside(&cx.place) => read_journal(row, &key.to_stored())?,
            Some(_) => {
                return Ok(Answer {
                    output: far.body,
                    ..Answer::default()
                });
            }
            None => JournalRow {
                key,
                state: observed.clone(),
                pending: None,
                updated_at: cx.at,
            },
        };
        if stored.is_some() {
            journal.state = looked_up_state(&journal, observed);
            journal.updated_at = cx.at;
        }
        Ok(Answer {
            output: far.body,
            batch: save(cx, stored.as_ref(), &journal)?,
            ..Answer::default()
        })
    }

    /// Sends the effect to the host once, and journals it as pending under `operation`.
    fn request(
        self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        operation: Name,
        key: Id,
        args: Vec<u8>,
    ) -> Result<Answer, Refusal> {
        let stored = view.get(&RowKey::by_id(JOURNAL, key));
        let mut journal = match &stored {
            Some(row) if row.place.is_inside(&cx.place) => read_journal(row, &key.to_stored())?,
            Some(_) => return Err(bad_row()),
            None => JournalRow {
                key,
                state: ScopeState::CannotTell,
                pending: None,
                updated_at: cx.at,
            },
        };
        if stored.is_some()
            && let Some(answer) = self.already_requested(&journal, &operation)
        {
            return Ok(answer);
        }
        let request = self
            .call_host(core, args, Some(self.receipt(key, cx.act)))
            .journalled()?;
        if matches!(journal.state, ScopeState::NotKnown) {
            journal.state = ScopeState::CannotTell;
        }
        journal.pending = Some(Pending {
            operation,
            request,
            at: cx.at,
        });
        journal.updated_at = cx.at;
        Ok(Answer {
            batch: save(cx, stored.as_ref(), &journal)?,
            ..self.unconfirmed()
        })
    }

    fn unconfirmed(self) -> Answer {
        match self {
            Self::Launch => state_answer(&ScopeState::NotKnown),
            _ => state_answer(&ScopeState::CannotTell),
        }
    }

    fn already_requested(self, journal: &JournalRow, operation: &Name) -> Option<Answer> {
        // A launch spends the key, not the particular cutoff computed by the serving pass.
        // Until its outcome arrives a repeat keeps the attempt Asked, just like the first call.
        if let Some(pending) = &journal.pending {
            // A force passes a graceful stop that is pending. Nothing passes a pending force but the forget's own rule.
            let waits = matches!(self, Self::Launch | Self::Forget)
                || pending.operation == *operation
                || (self == Self::Stop && pending.operation == FORCED_STOP);
            return waits.then(|| self.unconfirmed());
        }
        // A unit that is stopping is not empty yet: a force still has something to end, and is asked until it has.
        if *operation == FORCED_STOP && journal.state == ScopeState::Stopping {
            return None;
        }
        match (self, &journal.state) {
            (Self::Launch, ScopeState::NotKnown) => None,
            (Self::Launch, state)
            | (
                Self::Stop | Self::Signal,
                state @ (ScopeState::Stopping | ScopeState::Ended { .. }),
            ) => Some(state_answer(state)),
            _ => None,
        }
    }
}

fn looked_up_state(journal: &JournalRow, observed: ScopeState) -> ScopeState {
    match (&journal.state, &observed) {
        // Preserve confirmed end across cleanup.
        (ScopeState::Ended { .. }, _) => journal.state.clone(),
        // While an effect is pending, NotKnown is not a release.
        (_, ScopeState::NotKnown) if journal.pending.is_some() => journal.state.clone(),
        (ScopeState::NotKnown, ScopeState::NotKnown) => ScopeState::NotKnown,
        // After a prior observation, NotKnown is unconfirmed rather than never-seen.
        (_, ScopeState::NotKnown) => ScopeState::CannotTell,
        _ => observed,
    }
}

fn state_answer(state: &ScopeState) -> Answer {
    Answer {
        output: postcard::to_allocvec(state).expect("scope state encodes"),
        ..Answer::default()
    }
}

fn bad_row() -> Refusal {
    Refusal::new(BAD_ROW, "expected a stored scope journal row")
}

fn read_journal(row: &Row, stored_key: &[u8]) -> Result<JournalRow, Refusal> {
    let journal: JournalRow = row.read_in_form().map_err(|_| bad_row())?;
    if row.kind != JOURNAL || journal.key.to_stored() != stored_key {
        return Err(bad_row());
    }
    Ok(journal)
}

/// The expectation and Gate's intent commit together, including when two launches saw no row.
fn save(cx: &ActContext, stored: Option<&Row>, journal: &JournalRow) -> Result<Batch, Refusal> {
    let key = RowKey::by_id(JOURNAL, journal.key);
    let (expected, place) = match stored {
        Some(row) => (Expected::Version(row.version()), row.place),
        None => (Expected::Absent, cx.place),
    };
    let draft = Draft::in_form(key.clone(), JOURNAL, place, journal).map_err(|_| bad_row())?;
    Ok(Batch::new().expect(key, expected).put(draft))
}

/// The scope state a 200 reply carries, read strictly; any other reply reports none.
fn reported(far: &FarAnswer) -> Option<ScopeState> {
    if far.status != 200 {
        return None;
    }
    decode(&far.body)
}

/// Whether an observed state settles the journal's pending effect. Only Running, Stopping or Ended is
/// concrete evidence. NotKnown is no release and CannotTell is unconfirmed: the effect stays pending, except
/// that a host which no longer knows a key whose end the journal confirmed has taken that key's forget.
fn settles(journal: &JournalRow, observed: &ScopeState) -> bool {
    let forget = Op::Forget.under(PORT);
    let forgetting = journal.pending.as_ref().map(|p| &p.operation) == Some(&forget);
    match observed {
        ScopeState::Running { .. } | ScopeState::Stopping | ScopeState::Ended { .. } => true,
        ScopeState::NotKnown => forgetting && matches!(journal.state, ScopeState::Ended { .. }),
        ScopeState::CannotTell => false,
    }
}

/// The stored journal row whose pending effect is `request`. Gate tells the request key, not the GPU key.
fn pending_for(
    cx: &ActContext,
    view: &dyn View,
    request: RequestKey,
) -> Result<Option<(Row, JournalRow)>, Refusal> {
    for (stored_key, row) in view.scan(&JOURNAL, &[]) {
        if !row.place.is_inside(&cx.place) {
            continue;
        }
        let journal = read_journal(&row, &stored_key)?;
        if journal.pending.as_ref().map(|p| p.request) == Some(request) {
            return Ok(Some((row, journal)));
        }
    }
    Ok(None)
}

fn outcome(cx: &ActContext, view: &dyn View, told: OutcomeTold) -> Result<Answer, Refusal> {
    let OutsideOutcome::Sent { answer } = told.outcome else {
        return Ok(Answer::default());
    };
    // Only a 200 reply of this pack's host port that reads as a scope state can be evidence.
    let observed = FarAnswer::read(&answer).as_ref().and_then(reported);
    let (Some(observed), true) = (observed, told.port == PORT) else {
        return Ok(Answer::default());
    };
    let request = RequestKey {
        act: told.act,
        number: told.request,
    };
    let Some((row, mut journal)) = pending_for(cx, view, request)? else {
        return Ok(Answer::default());
    };
    if !settles(&journal, &observed) {
        return Ok(Answer::default());
    }
    // A confirmed end stands across cleanup. Other concrete states are taken as reported.
    if !matches!(journal.state, ScopeState::Ended { .. }) {
        journal.state = observed;
    }
    journal.pending = None;
    journal.updated_at = cx.at;
    Ok(Answer {
        batch: save(cx, Some(&row), &journal)?,
        ..Answer::default()
    })
}

impl CompiledBody for LinuxScopeBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        bytes: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let entry = self
            .declaration
            .verbs
            .iter()
            .find(|v| &v.name == name)
            .ok_or_else(bad_input)?;
        let _ = read_input(entry, &cx.place, bytes).map_err(|_| bad_input())?;
        let args = read_frame(bytes).ok_or_else(bad_input)?;
        if name == &OUTCOME {
            return outcome(cx, view, input(&args)?);
        }
        let op = Op::ALL
            .into_iter()
            .find(|op| &op.under(PACK) == name)
            .ok_or_else(bad_input)?;
        match op {
            Op::Describe => {
                input::<()>(&args)?;
                op.read_plain(core, args)
            }
            Op::Output => {
                input::<ScopeOutputAsk>(&args)?;
                op.read_plain(core, args)
            }
            Op::LookUp => {
                let ScopeKey { key } = input(&args)?;
                op.look_up(cx, view, core, key, args)
            }
            Op::Launch => {
                let key = input::<ScopeLaunch>(&args)?.key;
                op.request(cx, view, core, op.under(PORT), key, args)
            }
            Op::Stop => {
                let ScopeStop { key, kind } = input(&args)?;
                let operation = match kind.unwrap_or_default() {
                    StopKind::Graceful => op.under(PORT),
                    StopKind::Force => FORCED_STOP,
                };
                op.request(cx, view, core, operation, key, args)
            }
            Op::Forget => {
                let key = input::<ScopeKey>(&args)?.key;
                op.request(cx, view, core, op.under(PORT), key, args)
            }
            Op::Signal => {
                let key = input::<ScopeSignal>(&args)?.key;
                op.request(cx, view, core, op.under(PORT), key, args)
            }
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

    fn read_look_up(&self, operation: &Name, answer: &FarAnswer) -> LookUpVerdict {
        use ScopeState::{Ended, Running, Stopping};
        // The receipt is asked by key, operation and act: an observed state affirms that send.
        let effect = Op::ALL
            .into_iter()
            .any(|op| op.class() != RequestClass::Read && &op.under(PORT) == operation);
        match reported(answer) {
            Some(Running { .. } | Stopping | Ended { .. }) if effect => {
                LookUpVerdict::Taken(answer.clone())
            }
            // Absence proves the postcondition of forget, not of any other send.
            Some(ScopeState::NotKnown) if operation == &Op::Forget.under(PORT) => {
                LookUpVerdict::Taken(answer.clone())
            }
            // Missing, unreadable, unknown or inconclusive: never permission to send again.
            _ => LookUpVerdict::CannotTell,
        }
    }

    fn reads_input(&self, verb: &Name, bytes: &[u8]) -> bool {
        let Some(args) = read_frame(bytes) else {
            return false;
        };
        if verb == &OUTCOME {
            return decode::<OutcomeTold>(&args).is_some();
        }
        Op::ALL
            .into_iter()
            .find(|op| &op.under(PACK) == verb)
            .is_some_and(|op| op.reads_args(&args))
    }
}
