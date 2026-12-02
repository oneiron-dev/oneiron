//! Pack's Setting keys, named once here so the Gate and a pack's builder read the same name.

/// Pack's Setting keys. `core_pack::setting_keys` declares them.
pub mod keys {
    use core_base::register::Name;
    /// Whether code an install, a replace or an upgrade brings waits as a candidate until its own tests pass (PK-2).
    /// A boolean, the Owner's (risky); off by default. Off: a pack with code comes into force at once, its answer
    /// carries [`crate::pack::warnings::CODE_NOT_TESTED_YET`], and its tests still run at their tick with the verdict
    /// recorded. On: the code waits as a candidate until a passing verdict or a lifted hold. An unreadable value reads on.
    pub const HOLD_CODE_UNTIL_ITS_TESTS_PASS: Name = Name::new("pack.hold_code_until_its_tests_pass");
}

/// The plain warning words of Pack's answers: the act went through, and the answer says what to know.
pub mod warnings {
    use core_base::register::Name;
    /// The pack's code is in force and its own tests have not passed yet: they run at the next tick and their verdict
    /// is recorded on the catalogue row (`keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS` is off).
    pub const CODE_NOT_TESTED_YET: Name = Name::new("pack.code_not_tested_yet");
    /// `pack.lift_hold` found no hold on the pack (it is in force, off, or nothing of it waits): nothing was written.
    pub const NOTHING_WAS_HELD: Name = Name::new("pack.nothing_was_held");
}
