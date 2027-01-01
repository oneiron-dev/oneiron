//! A narrow bridge from JOIN to the same admission and redeem code as the door.
//! All Gate access and pending state live on the host's turn, never on tokio.
use super::*;
use crate::outside::iroh::IrohPath;
use core_gate::types::Times;
use host_iroh_transport::join::{LIFETIME, Listener, Request, Step};
use std::collections::BTreeMap;
use std::time::Instant;

enum Pending {
    Challenge(CallId, Times),
    Admitted(AdmittedMachineJoin),
}

pub(crate) struct JoinDesk {
    path: IrohPath,
    listener: Listener,
    pending: BTreeMap<[u8; 32], (Instant, Pending)>,
}

impl JoinDesk {
    pub(crate) fn new(path: IrohPath, listener: Listener) -> Self {
        Self {
            path,
            listener,
            pending: BTreeMap::new(),
        }
    }
    pub(crate) fn ticket(&self, machine: MachineId) -> Option<String> {
        let ticket = self.path.ticket_now()?;
        if ticket.machine() != machine || (ticket.direct.is_empty() && ticket.relays.is_empty()) {
            return None;
        }
        let text = ticket.to_text();
        (text.len() <= 4096).then_some(text)
    }
    pub(crate) fn serve(&mut self, host: &mut Host) {
        self.pending
            .retain(|_, (start, _)| start.elapsed() < LIFETIME);
        // A disconnected preflight occupies at most one slot until expiry.
        for _ in 0..4 {
            let Some(req) = self.listener.take() else {
                break;
            };
            if req.abandoned() {
                self.pending.remove(&req.binding);
                continue;
            }
            let response = self
                .step(host, &req)
                .unwrap_or_else(|r| line(Err(refused(r))));
            // Do not send the inviter's local Unix path or free-form Gate details.
            let Ok(mut value) = serde_json::from_str::<Value>(&response) else {
                continue;
            };
            let ok = value.get("result").is_some();
            if let Some(object) = value.get_mut("result").and_then(Value::as_object_mut) {
                object.remove("peer_door");
            }
            if !ok {
                let word = value
                    .pointer("/error/data/word")
                    .and_then(Value::as_str)
                    .unwrap_or("path.join_refused");
                value = json!({"error":{"data":{"word":word, "why":"iroh machine join refused"}}});
            }
            req.answer(ok, value.to_string().into_bytes());
        }
    }
    fn step(&mut self, host: &mut Host, req: &Request) -> Result<String, Refusal> {
        let bad = || Refusal::new(core_people::words::BAD_PROOF, "invalid iroh join");
        let prior = self.pending.remove(&req.binding);
        match (req.step, prior) {
            (Step::Hello, None) if self.pending.len() < 16 => {
                let call = CallId::of(&[b"iroh.join", &fresh_bytes()]);
                let at = host.clock.now();
                let challenge = host.gate.challenge_for(call, at);
                self.pending
                    .insert(req.binding, (Instant::now(), Pending::Challenge(call, at)));
                Ok(line(Ok(json!(challenge))))
            }
            (Step::Prove, Some((start, Pending::Challenge(call, at)))) => {
                let proof: MachineJoinProof =
                    serde_json::from_slice(&req.body).map_err(|_| bad())?;
                // Restore our own challenge only for the existing one-shot verifier.
                host.asked.insert(call, at);
                let admitted = bind_machine_join_connection(host, call, proof, Some(req.binding))?;
                self.pending
                    .insert(req.binding, (start, Pending::Admitted(admitted)));
                Ok(line(Ok(json!(true))))
            }
            (Step::Confirm, Some((_, Pending::Admitted(admitted)))) => {
                // No RPC parser: the only possible answer is the one already proved.
                let answer = PairingAnswer {
                    link: admitted.link,
                    key: admitted.key,
                    device: admitted.device,
                    possession: admitted.possession.clone(),
                };
                let redeem = MachineJoinRedeem {
                    admitted,
                    answer,
                    peer_door: None,
                };
                Ok(host.answer_machine_redeem(&redeem).0)
            }
            _ => Err(bad()),
        }
    }
}
