//! A second machine of the same vault, paired the real way: the Owner shows a link on the first machine, the
//! joining machine's own host answers it, the Owner redeems the answer, and the two hosts carry the vault across
//! the path between them.

use crate::{Machine, Vault};
use core_gate::core_body::part_b::machine::{REDEEM, ResidenceArgs, SET_RESIDENCE, SHOW_LINK, ShowLinkArgs};
use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
use core_machine::{MachineClass, MachineId};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::scope::Place;
use core_replica::path::MemoryPort;
use host_node::outside::SharedPath;
use serde::Serialize;

impl Vault {
    /// Pairs a second machine of this vault and gives it back with its own folders, its own host and the same
    /// build, on the same clock. The link reaches the whole vault and is answered "yours, the first person's".
    /// This vault is closed and opened again on a path in memory that the two hosts share; the copies are
    /// exchanged until they rest ([`Vault::exchange_with`]). The second machine holds no Grant but the one the
    /// pairing gives it: a power a test wants it to hold is given by the Owner ([`Vault::give`] to
    /// [`Vault::this_machine`]) and carried over by one more exchange. One vault of a test pairs ONE second
    /// machine: a second pairing would take the first pair's path away and number two machines alike.
    pub fn pair_a_second_machine(&mut self) -> Vault {
        assert!(!self.paired && !self.joining, "the first machine of a test pairs one second machine, once");
        self.paired = true;
        self.path = SharedPath::new(MemoryPort::new());
        self.reopen();
        let mut second = Vault::on(Machine::beside(&self.machine), self.build.clone(), true, self.path.clone(), self.device.clone(), self.number + 1);
        let place = core_vault::log::log_place();
        let link = ShowLinkArgs { reach: Reach::Vault, answer: Some(LinkAnswer { owner: self.owner_person(), class: MachineClass::Yours }), temporary: None };
        let offer: ChallengeBoundPin = self.owner(SHOW_LINK, &link, place);
        let answer = second.host().answer_pairing(&offer).unwrap_or_else(|refusal| panic!("the joining machine answers the link: {refusal}"));
        let joined: MachineId = self.owner(REDEEM, &answer, place);
        assert_eq!(second.this_machine(), Holder::machine(joined.0), "the joining machine knows itself as the machine paired");
        self.exchange_with(&mut second);
        let report = second.host().gate().open_report().expect("the report of the joining copy");
        assert!(report.joined, "the second machine holds the vault");
        second
    }

    /// The vault's agents act only on a machine named for them, as GR-8 stood before `machine.agent_reach_default`
    /// was `any_admitted_machine` by default: the Owner puts the Setting to `named_only` and, while this machine is
    /// the only one in the vault (one machine counts as named for every agent there), pairs a second machine that
    /// only a key in memory answers for: no host runs it and nothing is exchanged with it. An agent not named on this
    /// machine then proposes here.
    pub fn agents_act_only_where_named(&mut self) {
        let named_only = core_machine::AgentReachDefault::NamedOnly;
        let word = core_pack_api::decls::setting::Value::Text(named_only.setting().into());
        self.put_setting(core_machine::KEY_AGENT_REACH_DEFAULT, word);
        let here = MachineId(self.host().gate().machine());
        if !self.host().gate().folded.machine.is_only_machine_in(&here) {
            return;
        }
        let place = core_vault::log::log_place();
        let answer = LinkAnswer { owner: self.owner_person(), class: MachineClass::Yours };
        let link = ShowLinkArgs { reach: Reach::Vault, answer: Some(answer), temporary: None };
        let offer: ChallengeBoundPin = self.owner(SHOW_LINK, &link, place);
        let mut keys = core_secret::Keystore::in_memory();
        let key = keys.generate();
        let answer = core_machine::pairing::answer_pin(&keys, &key, &offer)
            .expect("a key in memory answers the link");
        let joined: MachineId = self.owner(REDEEM, &answer, place);
        assert!(
            self.host().gate().folded.machine.is_in(&joined),
            "the second machine is in the vault"
        );
    }

    /// Each of the two machines sends the other what its Gate says it may and takes in what arrived, until a
    /// round takes nothing in. NOTHING either sends may be refused.
    /// Each machine answers the other's asks for the large bytes of the rows it sends (`Host::receive_asking`,
    /// `Host::piece_for`), so a row that uses large bytes arrives with them.
    pub fn exchange_with(&mut self, other: &mut Vault) {
        self.exchange(other, &[]);
    }

    /// The exchange of a test that erased a row on a machine holding a full copy: a copy of that row which crosses
    /// its own erase on the way is refused by the machine that erased it (`memory.row_erased`, `memory.row_deleted`),
    /// and the row stays out on both. Every other refusal fails the test, as in `exchange_with`.
    pub fn exchange_after_an_erase_with(&mut self, other: &mut Vault) {
        self.exchange(other, &[Name::new("memory.row_deleted"), Name::new("memory.row_erased")]);
    }

    fn exchange(&mut self, other: &mut Vault, late_copy: &[Name]) {
        let (here, there) = (MachineId(self.host().gate().machine()), MachineId(other.host().gate().machine()));
        for round in 0.. {
            self.host().send_to(there).expect("the path in memory carries it");
            other.host().send_to(here).expect("the path in memory carries it");
            let (first, second) = (self.host(), other.host());
            let mut received = second.receive_asking(&mut |_, ask| first.piece_for(there, ask));
            received.extend(first.receive_asking(&mut |_, ask| second.piece_for(here, ask)));
            let refused: Vec<_> = received.iter().flat_map(|(_, report)| &report.refused).filter(|refusal| !late_copy.contains(&refusal.word)).collect();
            assert!(refused.is_empty(), "nothing either machine sends is refused: {refused:?}");
            if received.iter().all(|(_, report)| report.taken == 0) {
                return;
            }
            assert!(round < 16, "the copies come to rest");
        }
    }

    /// Sends only the non-act units (rows, marks, catalogue) owed to `other`, holding back every
    /// signed act so content rows (such as a private thread's turn) arrive on `other` before the
    /// signed acts that fold its roster. A later [`Vault::exchange_with`] delivers the acts.
    pub fn deliver_rows_before_acts(&mut self, other: &mut Vault) {
        use core_replica::{Port, Unit};
        let (here, there) = (
            MachineId(self.host().gate().machine()),
            MachineId(other.host().gate().machine()),
        );
        self.host()
            .send_to(there)
            .expect("the path in memory carries it");
        let queued = self.path.take(there);
        let rows: Vec<Vec<u8>> = queued
            .into_iter()
            .filter_map(|(from, msg)| {
                (from == here).then_some(msg).filter(|msg| {
                    let raw = msg.strip_prefix(&[0u8]).unwrap_or(msg);
                    !matches!(core_replica::decode(raw), Ok(Unit::Act(_)))
                })
            })
            .collect();
        self.path
            .send(here, there, rows)
            .expect("the path in memory carries rows");
        let (first, second) = (self.host(), other.host());
        let received = second.receive_asking(&mut |_, ask| first.piece_for(there, ask));
        let refused: Vec<_> = received
            .iter()
            .flat_map(|(_, report)| &report.refused)
            .collect();
        assert!(refused.is_empty(), "nothing sent is refused: {refused:?}");
        assert!(
            received.iter().any(|(_, report)| report.taken > 0),
            "at least one row unit arrived before the acts"
        );
    }

    /// The Owner, on this machine, lets the second machine hold a full copy of the vault (its residence level), and
    /// the two exchange: rows of content then reach it, each with the large bytes it uses.
    pub fn give_a_full_copy(&mut self, second: &mut Vault) {
        let machine = MachineId(second.host().gate().machine());
        let level = ResidenceArgs { machine, level: core_machine::ResidenceLevel::FullCopy };
        crate::done(self.owner_answer(SET_RESIDENCE, &level, core_vault::log::log_place()), &SET_RESIDENCE);
        self.exchange_with(second);
    }

    /// This machine as the holder of a Grant.
    pub fn this_machine(&mut self) -> Holder {
        Holder::machine(self.host().gate().machine())
    }

    /// [`Vault::owner_answer`] under the name it has on a paired machine, where the key this machine signs with is
    /// the machine's own and not the Owner's: a call "as a machine". The Gate's answer as it is.
    pub fn as_this_machine<T: Serialize>(&mut self, verb: Name, args: &T, place: Place) -> CallAnswer {
        self.owner_answer(verb, args, place)
    }
}
