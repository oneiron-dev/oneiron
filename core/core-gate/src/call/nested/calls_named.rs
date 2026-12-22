macro_rules! slot_named_outcome {
    () => {
        fn named_outcome(&self) -> Option<core_pack_api::outside::named::Outcome> {
            let key = crate::effect::IntentKey {
                call: self.outer,
                number: 0,
            };
            let held = key.awaited();
            let answer = self.handed.as_ref().filter(|(id, _)| *id == held);
            if self.named_taken.get()
                || (answer.is_none() && !self.dropped.as_ref().is_some_and(|(id, _)| *id == held))
            {
                return None;
            }
            let gate = self.gate.try_borrow().ok()?;
            let outcome = gate.named_answer(key, answer.map(|(_, h)| h.answer.as_slice()))?;
            self.named_taken.set(true);
            self.walk_stopped.set(true);
            if let Some((_, handed)) = answer {
                self.read_bytes
                    .set(self.read_bytes.get() || handed.read_bytes);
                self.read_inside.borrow_mut().push(handed.inner_read());
            }
            Some(outcome)
        }
    };
}
pub(super) use slot_named_outcome;

macro_rules! slot_duplex_outcome {
    () => {
        fn duplex_outcome(&self) -> Option<core_pack_api::outside::duplex::Outcome> {
            let key = crate::effect::IntentKey {
                call: self.outer,
                number: 0,
            };
            let held = key.awaited();
            let answer = self.handed.as_ref().filter(|(id, _)| *id == held);
            if self.named_taken.get()
                || (answer.is_none() && !self.dropped.as_ref().is_some_and(|(id, _)| *id == held))
            {
                return None;
            }
            let gate = self.gate.try_borrow().ok()?;
            let outcome = gate.duplex_answer(key, answer.map(|(_, h)| h.answer.as_slice()))?;
            self.named_taken.set(true);
            self.walk_stopped.set(true);
            if let Some((_, handed)) = answer {
                self.read_bytes
                    .set(self.read_bytes.get() || handed.read_bytes);
                self.read_inside.borrow_mut().push(handed.inner_read());
            }
            Some(outcome)
        }
    };
}
pub(super) use slot_duplex_outcome;
