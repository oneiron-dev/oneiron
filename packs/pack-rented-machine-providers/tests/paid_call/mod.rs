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
use core_pack_api::{Answer, CompiledBody, OutsideOutcome};
use core_secret::Keystore;
use pack_rented_machine_providers::rent_port as rent;
use proofs_host::{Host, Vault};

/// The Owner's call of `verb` at the place of his `line`, with `amount` reserved on it for this
/// one act. A host reserves but has no call under a reservation, so the vault's own Gate
/// is opened for the act, with `ports`. The clock stays where it is.
pub fn paid_call(
    vault: &mut Vault,
    ports: Ports,
    line: LineId,
    amount: u64,
    call: CallId,
    verb: Name,
    input: Vec<u8>,
) -> CallAnswer {
    vault.close();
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
    let answer = gate.call_metered(request, &quote, &admission, times);
    drop(gate);
    vault.reopen();
    answer
}

/// Try a possible outcome against the pending create before the first tick. BodyAlone stands
/// in for the offerer, recording the port call without committing the provider's answer.
pub fn create_outcome(
    host: &Host,
    body: &dyn CompiledBody,
    outcome: OutsideOutcome,
) -> (rent::UpTold, Answer) {
    use core_gate::effect::IntentRow;
    use core_pack_api::rows::store::View;
    use core_pack_api::{OutcomeTold, PortAnswer, PortCall};
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode};

    let view = host.gate().store_snapshot();
    let intent = view
        .scan(&core_gate::kinds::TABLE_INTENT, b"")
        .into_iter()
        .map(|(_, row)| row.read_in_form::<IntentRow>().unwrap())
        .find(|intent| intent.outcome.is_none())
        .expect("pending create");
    let told = OutcomeTold {
        act: intent.key.call.0,
        request: intent.key.number.into(),
        port: intent.port,
        outcome,
    };
    let verb = intent.told.unwrap().entry;
    let cx = call_of_a_person(intent.place, intent.written.0, Default::default());
    let core = BodyAlone::new(body, cx, Rows::default(), [PortAnswer::Answered(vec![])]);
    let input = proofs_host::frame(encode(&told));
    let answer = body.call(&verb, &core.cx, &view, &input, &core).unwrap();
    let calls = core.ports.into_inner();
    let [(call, request, _)] = calls.as_slice() else {
        panic!("expected one up_told call")
    };
    let up_told = PortCall::new(rent::PORT, rent::UP_TOLD).filled_by(rent::OFFERER);
    assert_eq!(call, &up_told);
    (rent::read_whole(request).unwrap(), answer)
}
