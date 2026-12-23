macro_rules! methods {
    () => {
    /// Need G80: the value in force of one of the calling pack's OWN keys at one row of a kind the pack declared
    /// (`person: None`), or one person's own value at that row. The key declares the kind (`KeyDecl::rows_of`); the
    /// row is named by its key, and the core reads it through the view it made for this act. A value at a row is
    /// in force only while that row stands: after the row was removed or erased, and for a row made again under the
    /// same key, the answer is the key's value at the row's place as if nothing had been set at the row.
    /// It can NOT read: a key another pack declared (`setting.unknown_key`), a row of a kind the key does not name
    /// (`setting.place_not_admitted`), a row the act's own view does not give, which reads as a row that is not there
    /// (`setting.no_row_there`), or a value another machine of the vault wrote: a value at a pack's row is kept
    /// on the machine it was set on.
    fn setting_at_row(
        &self,
        _key: &Name,
        _kind: &Name,
        _row: &RowKey,
        _person: Option<Id>,
    ) -> Result<Value, Refusal> {
        Err(Refusal::new(
            words::NO_SETTING_AT_ROW,
            "this core reads no Setting at a row",
        ))
    }
    /// Need TAG-N4 of the fan-out: the value in force of one of the calling pack's OWN keys at `place`, a place
    /// INSIDE the place this act was judged at (`ActContext::place`), for the person the act is for and on this
    /// machine: what `ActContext::settings` would hold for an act at `place`. A job at the vault's level reads a
    /// project's value so. One entry of a Map key is `Value::as_map` of the answer.
    /// It can NOT read: a key another pack declared (`setting.unknown_key`), or a place that is not inside the
    /// place the act was judged at (`setting.outside_the_judged_place`): another world, a project that does not
    /// descend from the act's, a wider facet or relationship.
    fn setting_at(&self, _key: &Name, _place: &Place) -> Result<Value, Refusal> {
        Err(Refusal::new(
            words::NO_SETTING_AT_ROW,
            "this core reads no Setting at a named place",
        ))
    }
    /// Need SHARE-PERSON-KEY of the fan-out: the value in force for ONE person of one of the calling pack's OWN
    /// keys that is kept at a person's place, at this act's place and on this machine.
    /// It can NOT read: a key another pack declared (`setting.unknown_key`); a key that admits no person's place
    /// (`setting.place_not_admitted`); and, unless the act is the pack's own (`ActContext::is_own_act_of`) and no
    /// body called it ([`CoreCalls::called_by_a_body`]), the value of any person but the act's actor and the one the
    /// act is for (`setting.another_persons_value`).
    fn setting_of_person(&self, _key: &Name, _person: Id) -> Result<Value, Refusal> {
        Err(Refusal::new(
            words::NO_SETTING_AT_ROW,
            "this core reads no Setting of a named person",
        ))
    }
    /// Needs AV-3, C-4 and OPS-MARK-READ of the fan-out: the value in force of one of the calling pack's OWN keys
    /// for this act, with the signed acts that set it (each with its id, its moment and its signer) and the key's
    /// mark in force (risky or normal).
    /// It can NOT read a key another pack declared (`setting.unknown_key`), and it names no act where no signed
    /// act decided the value ([`crate::SettingOrigin::acts`]).
    fn setting_origin(&self, _key: &Name) -> Result<crate::SettingOrigin, Refusal> {
        Err(Refusal::new(
            words::NO_SETTING_AT_ROW,
            "this core reads no origin of a Setting",
        ))
    }
    /// The value in force of one of the calling pack's OWN keys for this act, with every place whose own value decided
    /// it and the signed acts behind each. It is the one read of a key the pack retired
    /// (`Declaration::retired_keys`), whose values are edits of a preset and stand in no `ActContext::settings`.
    /// It can NOT read a key another pack declared (`setting.unknown_key`), nor name a place this act was not judged
    /// to read.
    fn setting_decided(&self, _key: &Name) -> Result<crate::SettingDecided, Refusal> {
        Err(Refusal::new(
            words::NO_SETTING_AT_ROW,
            "this core does not say where a Setting was set",
        ))
    }
    /// The value in force and signing origin of one of the calling pack's OWN machine-admitting keys
    /// for a named `machine` of the vault (reading `SettingPlace::Machine(machine)`, falling back to
    /// vault/place/default by Setting's normal precedence).
    /// Refused for a key another pack declared (`setting.unknown_key`) or a key that admits no machine slot
    /// (`setting.place_not_admitted`).
    fn setting_origin_for_machine(
        &self,
        _key: &Name,
        _machine: Id,
    ) -> Result<crate::SettingOrigin, Refusal> {
        Err(Refusal::new(
            words::NO_SETTING_AT_ROW,
            "this core reads no machine-specific origin of a Setting",
        ))
    }
    };
}
pub(super) use methods;
