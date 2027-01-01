//! A call index follows the normal frozen call id through asks and waits. The
//! effect record also names the exact intent, so a retry cannot add a second send.
use super::*;
use core_rows::store::Want;

pub(super) fn drafts(batch: &Batch) -> impl Iterator<Item = &Draft> {
    batch.wants.iter().filter_map(|w| match w {
        Want::Put(d) => Some(d),
        _ => None,
    })
}
pub(super) fn held_in(batch: &Batch) -> Result<HoldRow, Refusal> {
    let draft = drafts(batch)
        .find(|d| d.kind == core_line::KIND_HOLD)
        .ok_or_else(unavailable)?;
    core_rows::form::decode(&draft.body).map_err(|_| unavailable())
}

pub(super) fn claim(view: &dyn View, meter: &Meter, k: RowKey) -> Result<Batch, Refusal> {
    let expected = if let Some(old) = view.get(&k) {
        let (previous, _) = load(view, old.read().ok_or_else(unavailable)?)?;
        if !matches!(previous.closed, Some((End::NotSent { .. }, _))) {
            return Err(conflict());
        }
        Expected::Version(old.version())
    } else {
        Expected::Absent
    };
    Ok(Batch::new().expect(k.clone(), expected).put(meter.link(k)))
}

pub(crate) fn metered_hold(view: &dyn View, h: &HoldId) -> bool {
    view.get(&key(b'h', h.0)).is_some()
}

/// True when `call` is linked to a metered reservation or quote hold in `view`.
pub(crate) fn has_entry(view: &dyn View, call: CallId) -> bool {
    view.get(&key(b'c', call.0)).is_some()
        || view.get(&quote_hold_key(&judge::held_of(call))).is_some()
}

pub(crate) fn at_entry(gate: Option<&Gate>, view: &dyn View, call: CallId) -> Result<(), Refusal> {
    if let Some(effect) = pointer(view, &key(b'c', call.0))?
        && gate.and_then(|g| g.metered) != Some(effect)
    {
        return Err(conflict());
    }
    if view.get(&quote_hold_key(&judge::held_of(call))).is_some()
        && gate.and_then(|g| g.quoted_call.as_ref()).map(|a| a.call) != Some(call)
    {
        return Err(conflict());
    }
    Ok(())
}

pub(crate) fn continuation(gate: &Gate, f: &call::Flight) -> Result<Option<Id>, Refusal> {
    let view = gate.store.snapshot();
    let linked = pointer(&view, &key(b'c', f.call.0))?;
    let Some(effect) = gate.metered.or(linked) else {
        return Ok(None);
    };
    let (m, _) = load(&view, effect)?;
    if m.terminal().is_some() || (f.call == m.call && m.request != f.request) {
        return Err(conflict());
    }
    Ok(Some(effect))
}

/// The reservation this act goes on under was given back unused: the act may only end.
pub(crate) fn given_back(gate: &Gate, call: CallId) -> bool {
    let view = gate.store.snapshot();
    let Ok(Some(effect)) = pointer(&view, &key(b'c', call.0)) else {
        return false;
    };
    load(&view, effect).is_ok_and(|(m, _)| m.went_back())
}

pub(crate) fn attach(
    gate: &Gate,
    view: &dyn View,
    effect: Id,
    j: &judge::Judged,
) -> Result<HoldId, Refusal> {
    let (m, _) = load(view, effect)?;
    m.live(gate, view, j.times.authority)?;
    limits::authorize(gate, view, &m.quote, j)?;
    Ok(m.admission.lease.hold)
}

fn verb_priced(gate: &Gate, verb: &Name) -> bool {
    gate.tables
        .verbs
        .get(verb)
        .is_some_and(|v| v.decl.money.is_some() || v.decl.can_make_money_leave())
}

fn port_metered(gate: &Gate, row: &IntentRow) -> bool {
    gate.ports
        .outside
        .get(&row.port)
        .is_some_and(|p| p.meters_operation(row.operation.as_ref()))
}

/// True when `row` is priced, metered by its host port, or classified as a paid request.
pub(crate) fn is_egress_guarded(gate: &Gate, view: &dyn View, row: &IntentRow) -> bool {
    row.hold.is_some()
        || verb_priced(gate, &row.verb)
        || port_metered(gate, row)
        || effect::broker::is_paid_intent(gate, view, row)
}

#[allow(clippy::result_large_err)]
pub(crate) fn before_send_checked(
    gate: &Gate,
    view: &dyn View,
    row: &IntentRow,
    times: Times,
) -> Result<(), (Refusal, Option<EgressDecision>)> {
    limits::still_authorized(gate, &row.under, times.authority).map_err(|r| (r, None))?;
    let priced = verb_priced(gate, &row.verb);
    let metered = port_metered(gate, row);
    let paid_frame = effect::broker::is_paid_intent(gate, view, row);
    let Some(hold) = row.hold else {
        if paid_frame {
            return Err((
                Refusal::new(
                    core_secret::words::PAID_WITHOUT_HOLD,
                    "a paid use needs a hold on its line (LN-4)",
                ),
                None,
            ));
        }
        if priced || metered {
            return Err((unavailable(), None));
        }
        return Ok(());
    };
    crate::switch::dispatches(gate, view, Some(hold), times.authority).map_err(|r| (r, None))?;
    if let Some(effect) = pointer(view, &key(b'h', hold.0)).map_err(|r| (r, None))? {
        let (m, _) = load(view, effect).map_err(|r| (r, None))?;
        if named::exists(view, effect)
            || m.admission.lease.hold != hold
            || m.intent != Some(row.key)
            || row.tries != 1
            || row.place != m.place
            || row.for_whom.person_id() != Some(m.quote.person)
            || (m.auto_settle && (effect != row.key.sent_under() || m.quote.effect != effect))
        {
            return Err((conflict(), None));
        }
        if m.auto_settle {
            return awaited::verify_dispatch(gate, row, &m, times);
        }
        return m.live(gate, view, times.authority).map_err(|r| (r, None));
    }
    if metered {
        return Err((unavailable(), None));
    }
    let hold_row = core_line::read_hold_row(view, &hold).ok_or_else(|| (unavailable(), None))?;
    if hold_row.stage != HoldStage::Held || hold_row.amount == 0 {
        return Err((conflict(), None));
    }
    let matches_act = match hold_row.held_for {
        HeldFor::Act(act) => act == row.key.call.0,
        HeldFor::Try { work, .. } => work == row.work.0,
    };
    if !matches_act {
        return Err((conflict(), None));
    }
    let line = core_line::read_line(view, &hold_row.line).ok_or_else(|| (unavailable(), None))?;
    if line.generation != hold_row.generation || line.payer != hold_row.payer {
        return Err((unavailable(), None));
    }
    if let Some(money) = gate
        .tables
        .verbs
        .get(&row.verb)
        .and_then(|v| v.decl.money.as_ref())
    {
        let declared_unit = match &money.quote {
            core_pack_api::Quote::Input { unit } | core_pack_api::Quote::Setting { unit, .. } => {
                unit
            }
        };
        if declared_unit.as_str() != "line.unit_of_payer" && line.unit.name != *declared_unit {
            return Err((conflict(), None));
        }
    }
    if line.issuer == MachineId(gate.machine) {
        core_line::check_issuer(
            view,
            &line.line,
            line.generation,
            &effect::this_machine(gate),
        )
        .map_err(|r| (r, None))?;
        if gate.tables.keys.get(&core_line::KEY_CAP).is_some() {
            let cap = budget::limit_in(gate, view, &line).map_err(|r| (r, None))?;
            let room = budget::Room::on_line(view, &line, cap, 0)
                .map_err(|r| (limits::hold_error(r), None))?;
            if room.short() {
                return Err((no_room(), None));
            }
        }
    }
    Ok(())
}

/// The row the paying act named to the fill whose request is journalled here, at the version that fill was
/// admitted at. A fill that was held is journalled under its held act, which keeps the same row.
fn named_row(view: &dyn View, origin: &Origin) -> Option<(RowKey, Id)> {
    let of_a_fill = |origin: &Origin| match origin {
        Origin::Nested {
            fills: Some(_),
            bound,
            ..
        } => bound.last().cloned(),
        _ => None,
    };
    match origin {
        Origin::HeldResume(held) => of_a_fill(&call::read_held(view, held)?.0.origin.thaw()),
        nested => of_a_fill(nested),
    }
}

/// Whether the first send of a paid request may start.
pub(crate) enum Release {
    Go,
    /// The act that pays has not ended: its own writes are not in the store yet.
    Wait,
    Refuse(Refusal),
}

/// A fill commits its request before the act that called it commits its own rows. When that act named a row to the
/// fill, the request leaves only after the act ended done, and only while the row stands as the fill was admitted
/// with it or as that act itself wrote it. The Gate compares versions and ends; what the row says is its pack's.
/// An act kept waiting on the answer of this very request (MW-1) ends only after it: its wait is in the store, and
/// the request leaves while the row stands.
pub(crate) fn release(view: &dyn View, row: &IntentRow) -> Result<Release, Refusal> {
    let Some(hold) = row.hold.filter(|_| row.tries == 0) else {
        return Ok(Release::Go);
    };
    let Some(effect) = pointer(view, &key(b'h', hold.0))? else {
        return Ok(Release::Go);
    };
    let (m, _) = load(view, effect)?;
    if m.bound_row.is_none() || m.call == row.key.call {
        return Ok(Release::Go);
    }
    if !m.bound_row_stands(view) {
        return Ok(Release::Refuse(call::nested::bound_row_changed()));
    }
    Ok(
        match commit::find_call(view, &m.call).map(|kept| kept.end) {
            Some(ReceiptEnd::Applied | ReceiptEnd::OutcomeRecorded) => Release::Go,
            Some(ReceiptEnd::Refused | ReceiptEnd::Dropped) => Release::Refuse(conflict()),
            _ if crate::live::awaited_key(view, m.call) == Some(row.key) => Release::Go,
            _ => Release::Wait,
        },
    )
}

impl Meter {
    /// The row named to the metered fill is the admitted one: at its admitted version, or last written by the act
    /// that pays, whose own commit expected it so.
    pub(super) fn bound_row_stands(&self, view: &dyn View) -> bool {
        let Some((key, version)) = &self.bound_row else {
            return true;
        };
        let written_by_the_payer = |row: &core_rows::store::Row| {
            self.intent.is_some_and(|i| i.call != self.call)
                && stored(view, &ReceiptId(row.stamp.basis)).is_ok_and(|r| r.call == self.call)
        };
        view.get(key).is_some_and(|row| {
            row.place == self.place && (row.version() == *version || written_by_the_payer(&row))
        })
    }
    fn went_back(&self) -> bool {
        matches!(self.closed, Some((End::NotSent { .. }, _)))
    }
    fn one_bill(&mut self, call: CallId) -> Result<(), Refusal> {
        if *self.bill.get_or_insert(call) != call {
            return Err(conflict());
        }
        Ok(())
    }
    // Incrementing tries before a send keeps the intent written. The issuer treats
    // a crash there conservatively, but the start receipt is not an unknown outcome.
    fn recorded_stage(&self, intent: Option<&IntentRow>) -> Stage {
        match intent {
            Some(i) if i.state == IntentState::IntentWritten => Stage::Intended,
            _ => self.stage(intent),
        }
    }
    fn advance(
        &mut self,
        gate: &Gate,
        view: &dyn View,
        plan: &CommitPlan,
        receipt: ReceiptId,
        times: Times,
    ) -> Result<Batch, Refusal> {
        let now = times.authority;
        let call = plan.header.call;
        let mut current = self.intent(view)?;
        let before = self.recorded_stage(current.as_ref());
        for d in drafts(&plan.batch).filter(|d| d.kind == crate::kinds::KIND_INTENT) {
            let intent: IntentRow = core_rows::form::decode(&d.body).map_err(|_| unavailable())?;
            self.note_intent(&intent, now)?;
            if self.bound_row.is_none() && intent.key.call != self.call {
                self.bound_row = named_row(view, &plan.header.origin);
            }
            current = Some(intent);
        }
        if plan.end == ReceiptEnd::Applied
            && call != self.call
            && gate
                .verbs
                .get(&plan.header.verb)
                .is_some_and(|v| v.entry.decl.money.is_some())
        {
            self.one_bill(call)?;
        }
        if plan.end == ReceiptEnd::Applied
            && self.intent.is_none()
            && (call == self.call || self.bill == Some(call))
        {
            self.started.get_or_insert(now);
        }
        let after = self.recorded_stage(current.as_ref());
        if after == before {
            return Ok(Batch::new());
        }
        let transition = match after {
            Stage::Intended => Transition::Intended,
            Stage::Accepted => Transition::Accepted,
            Stage::Unknown => Transition::Unknown,
            _ => return Err(conflict()),
        };
        self.append(view, (call, receipt, times.recording), transition)
    }
    fn note_intent(&mut self, i: &IntentRow, now: Moment) -> Result<(), Refusal> {
        if self.intent.is_none() && self.started.is_some() {
            return Err(conflict());
        }
        self.one_bill(i.key.call)?;
        if i.hold != Some(self.admission.lease.hold) || i.key.number != 0 || i.tries > 1 {
            return Err(conflict());
        }
        if self.intent.is_some_and(|k| k != i.key) {
            return Err(conflict());
        }
        self.intent = Some(i.key);
        if i.tries > 0 {
            self.started.get_or_insert(now);
        }
        Ok(())
    }
}

// At the one writer, add the link to the *same* change as the intent, held
// continuation or answer. No scan of timestamps or guessed receipt ordering.
pub(crate) fn transition(
    gate: &Gate,
    view: &dyn View,
    plan: &CommitPlan,
    receipt: ReceiptId,
    times: Times,
) -> Result<Batch, Refusal> {
    let batch = &plan.batch;
    if drafts(batch).any(|d| d.kind == TABLE) {
        named::check_join(view, plan, receipt)?;
        return Ok(Batch::new());
    } // reservation or verified end
    // Even a manual Line give-back or write-off must not consume an issuer lease.
    for d in drafts(batch).filter(|d| d.kind == core_line::KIND_HOLD) {
        if let Some(id) = Id::from_stored(&d.key.key)
            && metered_hold(view, &HoldId(id))
        {
            return Err(conflict());
        }
    }
    let call = plan.header.call;
    let k = key(b'c', call.0);
    let linked = pointer(view, &k)?;
    let Some(effect) = gate.metered.or(linked) else {
        return Ok(Batch::new());
    };
    let (mut m, version) = load(view, effect)?;
    // An act whose reservation went back still ends, refused or dropped, and writes no request.
    let ends = matches!(plan.end, ReceiptEnd::Refused | ReceiptEnd::Dropped)
        && drafts(batch).all(|d| d.kind != crate::kinds::KIND_INTENT);
    if ends && linked == Some(effect) && m.went_back() {
        return Ok(Batch::new());
    }
    if m.terminal().is_some() || linked.is_some_and(|id| id != effect) {
        return Err(conflict());
    }
    let change = m.advance(gate, view, plan, receipt, times)?;
    m.receipts.push(receipt);
    let mut extra = m.write(Expected::Version(version))?.and(change);
    if linked.is_none() {
        extra = extra.expect(k.clone(), Expected::Absent).put(m.link(k))
    }
    Ok(extra)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::tests::{
        at,
        rooted::{Vault, open_args},
    };
    use crate::effect::{LookUp, OutsidePort, RequestFrame, SendOutcome};
    use crate::tick::{self, CoreCommit};
    use crate::walk::verbs::verbs;
    use core_decls::secret::{RequestClass, RequestShape};
    use core_decls::setting::Loss;
    use core_line::{HoldRequest, LineSpec, Unit};
    use core_pack_api::{
        Answer, BodyForm, Declaration, EffectDecl, MoneyOut, PayerLine, PortDecl, PortOperation,
        Quote as PackQuote, Reach, Undo, VerbDecl, Version,
    };
    use proofs_harness::{claim, hold};
    use std::sync::Arc;

    const PACK: Name = Name::new("egressfix");
    const VERB_PRICED: Name = Name::new("egressfix.priced");
    const VERB_PLAIN: Name = Name::new("egressfix.plain");
    const PORT: Name = Name::new("egressfix.port");
    const OP_METERED: Name = Name::new("egressfix.port.metered");
    const OP_SEND: Name = Name::new("egressfix.port.send");
    const FORM: Name = Name::new("egressfix.form");
    const EFF: Name = Name::new("egressfix.eff");
    const UNIT: Name = Name::new("egressfix.cents");

    fn decl() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: EFF,
            guarded: false,
        }];
        let operation = |op| PortOperation::new(op, Reach::EffectOutside, FORM, FORM);
        d.ports_offered = vec![
            PortDecl::new(PORT, FORM, FORM)
                .with(operation(OP_METERED))
                .with(operation(OP_SEND)),
        ];
        d.requests.shapes = [
            ("/charge", RequestClass::Pay),
            ("/ping", RequestClass::Send),
        ]
        .into_iter()
        .map(|(path, class)| RequestShape {
            host: "pay.example".into(),
            method: "POST".into(),
            path: path.into(),
            class,
        })
        .collect();
        let send = |name| {
            VerbDecl::write(
                name,
                FORM,
                FORM,
                core_checkin::classes::OUTBOUND_SEND,
                Undo::OneWay,
                &[EFF],
            )
            .calling(PORT, OP_SEND)
        };
        let mut priced = send(VERB_PRICED);
        priced.losses = vec![Loss::MoneyLeaving];
        priced.money = Some(MoneyOut {
            quote: PackQuote::Input { unit: UNIT },
            payer: PayerLine::Input,
        });
        let plain = send(VERB_PLAIN).calling(PORT, OP_METERED);
        d.verbs = vec![priced, plain];
        d
    }

    struct MeteredPort;
    impl OutsidePort for MeteredPort {
        fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
            SendOutcome::Failed {
                why: "unexpected".into(),
            }
        }
        fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
            LookUp::CannotTell
        }
        fn meters_operation(&self, op: Option<&Name>) -> bool {
            op == Some(&OP_METERED)
        }
    }

    fn open_gate() -> Gate {
        let declaration = decl();
        let body = verbs(declaration.pin(), |_| Ok(Answer::default()));
        let mut args = open_args(vec![declaration], vec![Arc::new(body)]);
        args.first_person = "Anne".into();
        args.ports.outside.insert(PORT, Arc::new(MeteredPort));
        Vault::installed(args).gate
    }

    // A mismatched hold can only occur across the journal/dispatch boundary.
    fn dispatch(
        gate: &Gate,
        tag: &str,
        verb: Name,
        operation: Name,
        path: &str,
        hold: Option<HoldId>,
        ms: u64,
    ) -> Result<(), Name> {
        let call = CallId::of(&[tag.as_bytes()]);
        let owner = core_decls::grant::Holder::person(gate.first_person().unwrap());
        let header = ActHeader {
            call,
            verb,
            actor: owner,
            for_whom: owner,
            place: core_vault::log::log_place(),
            under: vec![],
            origin: Origin::Host,
            proved: None,
        };
        let frame = RequestFrame {
            host: "pay.example".into(),
            method: "POST".into(),
            path: path.into(),
            ..Default::default()
        };
        let mut send = effect::OutsideRequest::new(PORT, frame.encode());
        send.operation = Some(operation);
        send.look_up = Some(false);
        send.never_sent_again = true;
        let view = gate.store.snapshot();
        let batch = effect::journal(&view, &header, &[send], hold, at(1100)).unwrap();
        let key = IntentKey { call, number: 0 }.row_key();
        let draft = drafts(&batch).find(|d| d.key == key).unwrap();
        let mut intent: IntentRow = core_rows::form::decode(&draft.body).unwrap();
        intent.tries = 1;
        before_send_checked(gate, &view, &intent, at(ms)).map_err(|(r, _)| r.word)
    }

    fn land(gate: &mut Gate, batch: Batch, ms: u64) {
        let commit = CoreCommit::new(gate, Name::new("test.meter"), &ms.to_le_bytes()).batch(batch);
        tick::land(gate, commit, at(ms)).unwrap();
    }

    fn take(gate: &mut Gate, tag: &str, unit: Unit, ms: u64) -> (LineId, HoldId) {
        let call = CallId::of(&[tag.as_bytes()]);
        let spec = LineSpec {
            payer: gate.first_person().unwrap().0,
            issuer: Some(MachineId(gate.machine)),
            unit,
            place: core_vault::log::log_place(),
        };
        let here = effect::this_machine(gate);
        let (line, open) =
            core_line::open_line(&gate.store.snapshot(), &here, &spec, call.0).unwrap();
        land(gate, open, ms);
        let req = HoldRequest {
            line,
            amount: 10,
            unit: spec.unit,
            held_for: HeldFor::Act(call.0),
        };
        let core_line::HoldAnswer::Held { batch, hold } = core_line::hold(
            &gate.store.snapshot(),
            &effect::this_machine(gate),
            &req,
            core_line::Cap::Uncapped,
            None,
        )
        .unwrap() else {
            panic!("expected held")
        };
        land(gate, batch, ms + 1);
        (line, hold.hold)
    }

    #[test]
    fn before_send_refuses_missing_dead_wrong_unit_and_over_tightened_holds() {
        let mut gate = open_gate();
        for (verb, op, path, expected) in [
            (
                VERB_PLAIN,
                OP_SEND,
                "/charge",
                Err(core_secret::words::PAID_WITHOUT_HOLD),
            ),
            (VERB_PRICED, OP_SEND, "/ping", Err(unavailable().word)),
            (VERB_PLAIN, OP_METERED, "/ping", Err(unavailable().word)),
            (VERB_PLAIN, OP_SEND, "/ping", Ok(())),
        ] {
            assert_eq!(
                dispatch(&gate, "without", verb, op, path, None, 1200),
                expected
            );
        }
        let (line, hold) = take(&mut gate, "priced", Unit::new(UnitClass::Cash, UNIT), 1210);
        let ping = dispatch(
            &gate,
            "priced",
            VERB_PLAIN,
            OP_METERED,
            "/ping",
            Some(hold),
            1230,
        );
        assert_eq!(ping, Err(unavailable().word));
        let charge = |gate: &Gate, tag, ms| {
            dispatch(gate, tag, VERB_PRICED, OP_SEND, "/charge", Some(hold), ms)
        };
        assert_eq!(charge(&gate, "different", 1230), Err(conflict().word));
        charge(&gate, "priced", 1230).unwrap();
        let cap = |gate: &Gate, amount| {
            core_setting::set(
                &gate.store.snapshot(),
                &gate.tables.keys,
                &core_line::KEY_CAP,
                core_line::cap_place(&line),
                core_setting::Value::Int(amount),
            )
            .unwrap()
        };
        let tight = cap(&gate, 5);
        land(&mut gate, tight, 1240);
        assert_eq!(charge(&gate, "priced", 1250), Err(no_room().word));
        let returned = core_line::give_back(
            &gate.store.snapshot(),
            &effect::this_machine(&gate),
            &hold,
            NotHappened::SurelyNotSent,
        )
        .unwrap();
        let raised = cap(&gate, 20);
        land(&mut gate, raised.and(returned), 1260);
        assert_eq!(charge(&gate, "priced", 1270), Err(conflict().word));
    }

    #[test]
    fn a_send_priced_in_one_unit_is_refused_on_a_hold_of_another_unit() {
        let mut gate = open_gate();
        for (ms, tag, unit, expected) in [
            (1200, "right", Unit::new(UnitClass::Cash, UNIT), Ok(())),
            (
                1210,
                "wrong",
                Unit::new(UnitClass::Credit, Name::new("egressfix.seconds")),
                Err(conflict().word),
            ),
        ] {
            let (_, hold) = take(&mut gate, tag, unit, ms);
            let result = dispatch(
                &gate,
                tag,
                VERB_PRICED,
                OP_SEND,
                "/charge",
                Some(hold),
                ms + 2,
            );
            assert_eq!(result, expected, "{tag}");
        }
    }

    #[test]
    fn budget_bound_integer_shortfall_and_overflow_laws_hold() {
        use proofs_harness::proptest::prelude::any;
        let cases = (any::<u64>(), any::<u64>(), any::<u64>());
        let result = hold("integer bound laws", cases, |(held, spent, cap)| {
            let bound = budget::Bound {
                used: LineCount { held, spent },
                cap,
            };
            match held.checked_add(spent) {
                None => claim(bound.total().is_err(), "overflow must fail closed")?,
                Some(total) => {
                    claim(bound.total() == Ok(total), "exact integer sum")?;
                    claim(
                        bound.left() == i128::from(cap) - i128::from(total),
                        "exact signed shortfall without wrap",
                    )?;
                }
            }
            Ok(())
        });
        assert!(result.is_ok(), "{result:?}");
    }
}
