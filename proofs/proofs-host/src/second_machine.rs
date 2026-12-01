//! A second machine of the same vault, paired the real way: the Owner shows a link on the first machine, the
//! joining machine's own host answers it, the Owner redeems the answer, and the two hosts carry the vault across
//! the path between them.

use crate::{Machine, Vault};
use core_gate::core_body::part_b::machine::ShowLinkArgs;
use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
use core_machine::{MachineClass, MachineId};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::scope::Place;
use core_people::{PersonId, PersonKind};
use core_replica::path::MemoryPort;
use host_node::outside::SharedPath;
use serde::Serialize;

impl Vault {
    /// Pairs a second machine of this vault and gives it back with its own folders, its own host and the same
    /// build, on the same clock. The link reaches the whole vault and is answered "yours, the first person's".
    /// This vault is closed and opened again on a path in memory that the two hosts share; the copies are
    /// exchanged until they rest ([`Vault::exchange_with`]) and the second machine is opened once more, so that the
    /// defaults of its build are in force. The second machine holds no Grant but the one the
    /// pairing gives it: a power a test wants it to hold is given by the Owner ([`Vault::give`] to
    /// [`Vault::this_machine`]) and carried over by one more exchange.
    pub fn pair_a_second_machine(&mut self) -> Vault {
        self.path = SharedPath::new(MemoryPort::new());
        self.reopen();
        let mut second = Vault::on(Machine::beside(&self.machine), self.build.clone(), true, self.path.clone(), self.device.clone(), self.number + 1);
        let place = core_vault::log::log_place();
        let people: Vec<(PersonId, PersonKind)> = self.owner(Name::new("people.read"), &(), place);
        let link = ShowLinkArgs { reach: Reach::Vault, answer: Some(LinkAnswer { owner: people[0].0, class: MachineClass::Yours }), temporary: None };
        let offer: ChallengeBoundPin = self.owner(Name::new("machine.show_link"), &link, place);
        let answer = second.host().answer_pairing(&offer).unwrap_or_else(|refusal| panic!("the joining machine answers the link: {refusal}"));
        let joined: MachineId = self.owner(Name::new("machine.redeem"), &answer, place);
        assert_eq!(second.this_machine(), Holder::machine(joined.0), "the joining machine knows itself as the machine paired");
        self.exchange_with(&mut second);
        // A copy that joined writes the defaults of its build at its next open, once its log is in: until then a
        // person's Grant by a role is not in force there. The second machine is closed and opened once, as a
        // machine that was restarted after its pairing.
        second.reopen();
        let report = second.host().gate().open_report().expect("the report of the joining copy");
        assert!(report.joined, "the second machine holds the vault");
        second
    }

    /// Each of the two machines sends the other what its Gate says it may and takes in what arrived, until a
    /// round takes nothing in. Nothing either sends may be refused.
    pub fn exchange_with(&mut self, other: &mut Vault) {
        let (here, there) = (MachineId(self.host().gate().machine()), MachineId(other.host().gate().machine()));
        for round in 0.. {
            self.host().send_to(there).expect("the path in memory carries it");
            other.host().send_to(here).expect("the path in memory carries it");
            let received: Vec<_> = other.host().receive().into_iter().chain(self.host().receive()).collect();
            let refused: Vec<_> = received.iter().flat_map(|(_, report)| &report.refused).collect();
            assert!(refused.is_empty(), "nothing either machine sends is refused: {refused:?}");
            if received.iter().all(|(_, report)| report.taken == 0) {
                return;
            }
            assert!(round < 16, "the copies come to rest");
        }
    }

    /// This machine as the holder of a Grant.
    pub fn this_machine(&mut self) -> Holder {
        Holder::machine(self.host().gate().machine())
    }

    /// One call proved by the key this machine signs with: on a paired machine, a call "as a machine". The Gate's
    /// answer as it is.
    pub fn as_this_machine<T: Serialize>(&mut self, verb: Name, args: &T, place: Place) -> CallAnswer {
        self.owner_answer(verb, args, place)
    }
}
