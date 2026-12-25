//! The themes the pack ships, as data. A stock theme is no row of any vault: it is found at every place, and nobody
//! changes its name, look or style. A vault registers its own from it, and may add its own avatars to any stock theme.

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

pub(crate) const TEA_PAPER: Stock = Stock {
    name: "Tea paper",
    look: &[
        ("ground.day", "#FFFEF9"),
        ("raised.day", "#FFFFFF"),
        ("ink.day", "#1E2433"),
        ("line.day", "#E6E0D2"),
        ("accent.day", "#1E2433"),
        ("on-accent.day", "#FFFEF9"),
    ],
    style: "a picture book painted in gouache on warm cream paper, soft edges, quiet colours, a little grain",
};

pub(crate) const HARBOUR_NIGHT: Stock = Stock {
    name: "Harbour night",
    look: &[
        ("ground.night", "#14202B"),
        ("raised.night", "#1B2B38"),
        ("ink.night", "#E6EDF2"),
        ("quiet.night", "#A9B8C4"),
        ("line.night", "#2C3E4D"),
        ("accent.night", "#E2A23B"),
        ("on-accent.night", "#14202B"),
        ("accent.day", "#1F4E79"),
        ("on-accent.day", "#FFFFFF"),
    ],
    style: "a harbour at night in ink and watercolour, deep blue, one warm lamp, calm water",
};

pub(crate) const WINTER: Stock = Stock {
    name: "Winter",
    look: &[
        ("accent.day", "#1D3557"),
        ("on-accent.day", "#FFF8E7"),
        ("accent.night", "#E8C468"),
        ("on-accent.night", "#1B1815"),
        ("corner", "10"),
    ],
    style: "the same figure in a red knitted winter hat with a white bobble, light snow falling, picture-book gouache",
};

const ALL: [&Stock; 4] = [&DEFAULT, &TEA_PAPER, &HARBOUR_NIGHT, &WINTER];

/// Every stock theme, as a read shows it (before attaching any vault-local avatars).
pub(crate) fn all() -> impl Iterator<Item = ThemeSeen> {
    ALL.into_iter().map(Stock::seen)
}

impl Stock {
    pub(crate) fn id(&self) -> Id {
        Id::of(purposes::STOCK, &[self.name.as_bytes()])
    }

    pub(crate) fn seen(&self) -> ThemeSeen {
        let look = self.look.iter();
        ThemeSeen {
            theme: self.id(),
            name: self.name.to_owned(),
            look: look
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect(),
            style: self.style.to_owned(),
            maker: None,
            place: None,
            stock: true,
            withdrawn: false,
            avatars: Vec::new(),
        }
    }
}
