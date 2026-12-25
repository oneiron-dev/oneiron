//! The themes the pack ships, as data. A stock theme is no row of any vault: it is found at every place, and nobody
//! changes it. A vault registers its own from it.

use crate::forms::ThemeSeen;
use crate::purposes;
use core_pack_api::base::fingerprint::Id;

/// One theme the pack ships. Its name makes its id, so a name that shipped stays.
pub(crate) struct Stock {
    name: &'static str,
    look: &'static [(&'static str, &'static str)],
    style: &'static str,
}

/// The theme that lies under every list. It names no key: what nobody dressed looks as its host has it.
pub(crate) const DEFAULT: Stock = Stock {
    name: "default",
    look: &[],
    style: "",
};

const ALL: [&Stock; 1] = [&DEFAULT];

/// Every stock theme, as a read shows it.
pub(crate) fn all() -> impl Iterator<Item = ThemeSeen> {
    ALL.into_iter().map(Stock::seen)
}

impl Stock {
    pub(crate) fn seen(&self) -> ThemeSeen {
        let look = self.look.iter();
        ThemeSeen {
            theme: Id::of(purposes::STOCK, &[self.name.as_bytes()]),
            name: self.name.to_owned(),
            look: look
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect(),
            style: self.style.to_owned(),
            maker: None,
            place: None,
            stock: true,
            withdrawn: false,
        }
    }
}
