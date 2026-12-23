//! A phone of the Owner's: a second machine that holds the index of the things at home and asks the home for the rest.

use super::{Device, Lab, call_on_at, joining};
use core_base::register::{Name, Refusal};
use core_decls::grant::Reach;
use core_gate::host::{PeerFetchPort, PeerReadRequest, PeerReadResponse};
use core_gate::{CallAnswer, Gate, Ports, Times};
use core_machine::MachineId;
use core_rows::scope::Place;
use serde::Serialize;
use std::sync::{Arc, Mutex};

/// The line from a phone to its home: the home is at its end while the phone is called ([`Lab::call_on_phone`]).
#[derive(Default)]
struct Line(Mutex<Option<(Gate, Times)>>);

impl PeerFetchPort for Line {
    fn fetch_read(
        &self,
        _: MachineId,
        request: &PeerReadRequest,
    ) -> Result<PeerReadResponse, Refusal> {
        let mut line = self.0.lock().unwrap();
        let (home, t) = line.as_mut().expect("a phone is called through its lab");
        home.serve_peer_read(request.from_machine, request.clone(), *t)
    }
}

/// A paired phone and its line home.
pub struct Phone {
    pub gate: Gate,
    line: Arc<Line>,
}

impl Lab {
    /// A phone let to carry the whole vault, in step with this machine ([`Lab::exchange`] keeps it so).
    pub fn phone(&mut self) -> Phone {
        let line = Arc::<Line>::default();
        let ports = Ports {
            peer_fetch: Some(line.clone()),
            ..Ports::default()
        };
        let mut gate = self.pair_shallow(Reach::Vault, ports);
        self.exchange(&mut gate);
        Phone { gate, line }
    }

    /// A call of `who` on the phone, which asks this machine for what it lacks.
    pub fn call_on_phone<T: Serialize>(
        &mut self,
        phone: &mut Phone,
        who: &Device,
        verb: Name,
        args: &T,
        place: Place,
    ) -> CallAnswer {
        let t = self.next();
        let home = std::mem::replace(&mut self.gate, joining(t));
        *phone.line.0.lock().unwrap() = Some((home, t));
        let answer = call_on_at(&mut phone.gate, who, verb, args, place, t.recording.0);
        let (home, _) = phone.line.0.lock().unwrap().take().unwrap();
        self.gate = home;
        answer
    }
}
