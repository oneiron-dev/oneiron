//! A paid act as the issuer of its line makes it: what the act may cost is reserved on the line
//! first, and the act runs under that reservation. The paid request of a port's filler leaves
//! under no other hold (LN-4).

use core_gate::meter::{Mode, Quote};
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::types::{CallAnswer, CallId, CallReq, Times};
use core_gate::{Gate, Ports};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_secret::Keystore;
use proofs_host::Vault;

/// The Owner's call of `verb` at the place of his `line`, with `amount` reserved on it for this
/// one act. A host reserves but has no call under a reservation, so the CLOSED vault's own Gate
/// is opened for the act, with `ports`. The clock stays where it is.
pub fn paid_call(
    vault: &Vault,
    ports: Ports,
    line: LineId,
    amount: u64,
    call: CallId,
    verb: Name,
    input: Vec<u8>,
) -> CallAnswer {
    let now = Moment(vault.now());
    let times = Times {
        recording: now,
        authority: now,
    };
    let keys = Keystore::open(&vault.machine.keys()).unwrap();
    let args = OpenArgs::new(StoreAt::Folder(vault.machine.data()), keys, times)
        .compiled(vault.build.compiled.clone())
        .bodies(vault.build.bodies.clone())
        .ports(ports)
        .start(Start::OwnersKey);
    let mut gate = Gate::open_existing(args.into()).unwrap();
    let paying = core_line::read_line(&gate.store_snapshot(), &line).unwrap();
    let request = CallReq {
        call,
        verb,
        input,
        presented: gate.present_signing_key(call, times).unwrap(),
        for_whom: None,
        place: paying.place,
    };
    let hold = HoldRequest {
        line,
        amount,
        unit: paying.unit,
        held_for: HeldFor::Act(call.0),
    };
    let quote = Quote {
        request: IssuerRequest {
            issuer: paying.issuer,
            generation: paying.generation,
            hold,
        },
        effect: call.0,
        client: paying.issuer,
        person: paying.payer,
        provider: "the provider".into(),
        account: "the account".into(),
        parents: Vec::new(),
        mode: Mode::Measured,
        quantum_ms: 1_000,
        units: 1,
        restrictions: Vec::new(),
    };
    let admission = gate.reserve_metered(&request, &quote, times).unwrap();
    gate.call_metered(request, &quote, &admission, times)
}
