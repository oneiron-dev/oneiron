//! A phone of the Owner's: a second machine that holds the index of the things at home and asks the home for the rest.

use super::{Device, Lab, call_on_at, decode, encode, joining};
use core_base::register::{Name, Refusal};
use core_decls::grant::Reach;
use core_gate::host::{PeerFetchPort, PeerReadOutcome, PeerReadRequest, PeerReadResponse};
use core_gate::{CallAnswer, Gate, Ports, Times};
use core_machine::MachineId;
use core_rows::scope::Place;
use core_rows::store::RowKey;
use serde::Serialize;
use std::sync::{Arc, Mutex};

/// The line from a phone to its home, which is at its end while the phone is called ([`Lab::call_on_phone`]), and
/// whether that home is one of before ([`Phone::home_of_before`]). An answer crosses it as bytes.
#[derive(Default)]
struct Line(Mutex<Option<(Gate, Times, bool)>>);

/// An answer as a program wrote and read it before the marks of what its body was handed whole.
type AnswerOfBefore = (PeerReadOutcome, Vec<Vec<u8>>, Vec<RowKey>);

impl PeerFetchPort for Line {
    fn fetch_read(
        &self,
        _: MachineId,
        request: &PeerReadRequest,
    ) -> Result<PeerReadResponse, Refusal> {
        let mut line = self.0.lock().unwrap();
        let (home, t, of_before) = line.as_mut().expect("a phone is called through its lab");
        let mut said = encode(&home.serve_peer_read(request.from_machine, request.clone(), *t)?);
        if *of_before {
            said = encode(&decode::<AnswerOfBefore>(&said));
        }
        Ok(decode(&said))
    }
}

/// A paired phone and its line home.
pub struct Phone {
    pub gate: Gate,
    /// The home answers as a program from before it said what its body was handed whole (objective 52).
    pub home_of_before: bool,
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
        Phone {
            gate,
            home_of_before: false,
            line,
        }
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
        *phone.line.0.lock().unwrap() = Some((home, t, phone.home_of_before));
        let answer = call_on_at(&mut phone.gate, who, verb, args, place, t.recording.0);
        let (home, ..) = phone.line.0.lock().unwrap().take().unwrap();
        self.gate = home;
        answer
    }
}
