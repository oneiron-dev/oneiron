macro_rules! methods {
    () => {
    /// Require this act's local batch to stand on exactly these Grant ids, in order, at
    /// entry, at any earlier hold and at the write. An empty slice requires no Grant ids.
    /// This is an extra precondition, not a power check or leave to write. It does not
    /// cover separate acts this body calls.
    fn expect_grants(&self, expected: &[Id]) -> Result<(), Refusal> {
        let _ = expected;
        Err(Refusal::new(
            Name::new("gate.power_ended"),
            "this core cannot bind a batch to its Grants",
        ))
    }
    /// The ids of the vault's Owners who are in, in id order, as the Gate read them for this act (the packs' needs
    /// CRIT-OWNER, HEALTH-OWNER-ID, SPKR-N1, VIEWS-N6): the people an ask to the Owner goes to, and the list a
    /// body holds an id against ([`ActContext::actor_is_owner`] does that for the proved actor). `Ok` of an empty
    /// list: no Owner is in. `Err` (`pack.owners_not_told`): this core tells of none (the default body, a
    /// stand-in of a test), which is not "no Owner".
    /// It can NOT tell: the role, the Grants or the kind (human or agent) of anyone, an Owner included; who else is
    /// in the vault; an Owner's name, key or account; how any act was proved. It gives no power: an ask, and
    /// every act of the Owner's, is still judged by the Gate. A hook is handed no core and cannot ask.
    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        Err(Refusal::new(
            words::OWNERS_NOT_TOLD,
            "this core tells of no Owners",
        ))
    }
    /// Checks whether `person` is active in the vault and currently holds `power` (a power of a
    /// verb declared by the calling pack) at this act's judged place (`false` for any other
    /// pack's power, any inactive person, or when no standing Grant or Owner role admits it).
    fn person_has_own_power(&self, person: Id, power: &Name) -> bool {
        let _ = (person, power);
        false
    }
    /// The Gate's call-bound Owner-access decision for this act (`Direct`,
    /// `Named { grant, giver }`, `SettingOpen`, or `Closed`). Calling it in a body records an
    /// actual opening (`Named` or `SettingOpen`) once on this act's receipt; the default body
    /// answers `Closed`.
    fn owner_access(&self) -> core_decls::grant::OwnerAccess {
        core_decls::grant::OwnerAccess::Closed
    }
    /// Terminal refusal signal when a body refuses an Owner-gated action at its own `Closed` end
    /// after calling [`CoreCalls::owner_access`]. Returns `family` verbatim for the body to
    /// propagate; the default body arms nothing and never checks `owner_access()`.
    fn deny_opening(&self, family: Refusal) -> Refusal {
        family
    }
    /// Narrow read-back yes/no for a shown row version's making receipt: true ONLY when `row` is
    /// given by this act's own narrowed view at `version` (serving the row into what the act was
    /// shown) AND its making receipt (`Row::stamp.basis`) recorded an Owner-opened act (`Direct`,
    /// `Named`, or `SettingOpen`). False alike for absent, hidden, stale-version, or non-opened
    /// rows; exposes no other field of the receipt. The default body answers `false`.
    fn version_made_by_owner_access(&self, view: &dyn View, row: &RowKey, version: Id) -> bool {
        let _ = (view, row, version);
        false
    }
    };
}
pub(super) use methods;
