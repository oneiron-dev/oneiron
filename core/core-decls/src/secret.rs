//! Secret's declared forms: a pack's table of request classes (the pack contract's handle D10).
//!
//! Owner: Secret (`core-secret`). Data only. Sorting a request by the table, admitting a use of a kept value and
//! placing it in a request are the broker's rules, and stay in `core-secret`. No key bytes are named here.

use core_base::register::Name;
use serde::{Deserialize, Serialize};

/// The class of an outside request: the accepted page's five (ARCH-0069 `#door-reads-action`:
/// "maps (host, method, path pattern) to read, write, destructive, send or pay").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RequestClass {
    Read,
    Write,
    Destructive,
    Send,
    Pay,
}

/// One row of a pack's table of request classes (handle D10): a shape of outside request and its
/// class. A path pattern is segments split by `/`; `*` matches one segment, a last `**` matches the
/// rest (none or more); every other segment matches itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestShape {
    pub host: String,
    pub method: String,
    pub path: String,
    pub class: RequestClass,
}

impl RequestShape {
    /// The host of a row whose host is known only at run time (a mail server, a registered tool server): the
    /// destination of the kept login the request carries. A marker, never a name a host can have. Such a row covers
    /// only a request that names a kept login, sent to its binding's destination; a request without a login, or to
    /// another host, it does not cover. Its method and path are fixed as in any row.
    pub const BOUND_LOGIN_DESTINATION: &'static str = "@bound-login-destination";

    /// A row at [`RequestShape::BOUND_LOGIN_DESTINATION`]: `method` and `path` (a pattern) of `class`.
    pub fn at_the_bound_logins_destination(method: &str, path: &str, class: RequestClass) -> RequestShape {
        RequestShape { host: Self::BOUND_LOGIN_DESTINATION.into(), method: method.into(), path: path.into(), class }
    }

    /// MW-1, the host of a row that a Setting of the pack's own names (the Owner's own server, reached with no key):
    /// this marker and the key's name. The Gate reads such a row with the host put in from that key's value at the
    /// vault; a row whose key is unset, empty or not the pack's own covers nothing. A marker, never a host's name.
    pub const NAMED_BY_SETTING: &'static str = "@setting:";

    /// A row at the host the Setting `key` names ([`RequestShape::NAMED_BY_SETTING`]): `method` and `path` of `class`.
    pub fn at_the_host_a_setting_names(key: &Name, method: &str, path: &str, class: RequestClass) -> RequestShape {
        RequestShape { host: format!("{}{}", Self::NAMED_BY_SETTING, key.as_str()), method: method.into(), path: path.into(), class }
    }

    /// The name of the Setting whose value is this row's host, for a row at [`RequestShape::NAMED_BY_SETTING`].
    pub fn setting_naming_the_host(&self) -> Option<&str> {
        self.host.strip_prefix(Self::NAMED_BY_SETTING)
    }
}

/// A pack's table of request classes, as data (step 2, 5.2, D10). The Gate hands it down.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RequestTable {
    pub shapes: Vec<RequestShape>,
}

/// Where a kept value may be sent: a host, with or without its subdomains ("A paid connector binds its exact host,
/// not its subdomains ... Other handles keep the subdomain match", ARCH-0069 `#door-reads-model`). The value only:
/// whether a request's host goes there is the broker's rule (`core-secret`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Destination {
    pub host: String,
    pub subdomains: bool,
}

/// The class of a capsule as a declaration states it: the three classes of the encryption switch (design version 2,
/// part 6), a closed list; a pack cannot add one. One notion at two levels: this is the declaration's value, and the
/// byte a capsule's header carries is the cryptography leaf's; `core-secret` maps the one to the other in one function.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CapsuleClass {
    KeptForYears,
    BetweenYourMachines,
    ToSomeoneElse,
}

/// One sealed format of a pack: the purpose its capsules are sealed for, and the class they are registered under.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealedFormatDecl {
    pub purpose: Name,
    pub class: CapsuleClass,
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_rows::form;

    /// The stored form of a sealed format: its purpose, and its class by name, never by a number a longer list could
    /// shift. A class outside the three does not read.
    #[test]
    fn a_sealed_format_is_stored_with_its_class_by_name_and_reads_back() {
        for (class, name) in [(CapsuleClass::KeptForYears, "KeptForYears"), (CapsuleClass::BetweenYourMachines, "BetweenYourMachines"), (CapsuleClass::ToSomeoneElse, "ToSomeoneElse")] {
            assert_eq!(form::encode(&class).unwrap()[2..], *name.as_bytes());
            let declared = SealedFormatDecl { purpose: Name::new("notes.sealed_note"), class };
            assert_eq!(form::decode::<SealedFormatDecl>(&form::encode(&declared).unwrap()), Ok(declared));
        }
        assert!(form::decode::<CapsuleClass>(&form::encode(&"KeptForDays").unwrap()).is_err(), "a pack cannot add a class");
    }
}
