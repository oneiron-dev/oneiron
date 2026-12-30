//! Theme lifecycle and wearing verbs: `themes.register`, `themes.wear`, `themes.take_off`,
//! `themes.place.wear`, `themes.place.take_off`, `themes.withdraw`, and `themes.restore`.

use super::{
    Act, StoredPersonWorn, StoredPlaceWorn, StoredTheme, output, person_worn_key, place_worn_key,
    theme_key,
};
use crate::check::{ThemeFault, check_look, check_name, normalize_style};
use crate::forms::{
    RegisterArgs, RegisterOutput, RestoreOutput, TakeOffArgs, TakeOffOutput, ThemeRefArgs,
    WearOutput, WithdrawOutput, stock_theme_id,
};
use crate::{kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Draft};

/// Purpose used to derive each registered theme's unique identifier from its creating act.
const THEME_ID_PURPOSE: Purpose = Purpose::new("themes.theme");

impl Act<'_> {
    /// `themes.register`: validate name & look, store a new custom theme at `self.cx.place`.
    pub(super) fn register(&self, args: RegisterArgs) -> Result<Answer, Refusal> {
        let name = check_name(&args.name).map_err(|fault| {
            let why = match fault {
                ThemeFault::ReservedStockName => {
                    "the name 'default' is reserved for the stock theme"
                }
                _ => "a theme name must not be empty",
            };
            Refusal::new(words::BAD_NAME, why)
        })?;
        let look = check_look(&args.look).map_err(|fault| {
            Refusal::new(
                words::BAD_LOOK,
                format!("the theme's look failed validation ({fault:?})"),
            )
        })?;
        let style = normalize_style(args.style);
        let theme = Id::of(THEME_ID_PURPOSE, &[&self.cx.act.to_stored()]);
        let stored = StoredTheme {
            theme,
            name,
            look,
            style,
            maker: self.cx.actor.id,
            withdrawn: false,
            created_at: self.cx.at,
        };
        let draft = Draft::in_form(theme_key(theme), kinds::THEME, self.cx.place, &stored)
            .expect("plain data");
        Ok(output(&RegisterOutput { theme }, Batch::new().put(draft)))
    }

    /// `themes.wear`: set the caller's personal worn theme at `self.cx.place`.
    pub(super) fn wear(&self, args: ThemeRefArgs) -> Result<Answer, Refusal> {
        self.require_active_theme(args.theme)?;
        let stored = StoredPersonWorn {
            person: self.cx.actor.id,
            theme: args.theme,
            worn_at: self.cx.at,
        };
        let draft = Draft::in_form(
            person_worn_key(self.cx.place, self.cx.actor.id),
            kinds::PERSON_WORN,
            self.cx.place,
            &stored,
        )
        .expect("plain data");
        Ok(output(
            &WearOutput { theme: args.theme },
            Batch::new().put(draft),
        ))
    }

    /// `themes.take_off`: remove the caller's personal worn theme at `self.cx.place`.
    pub(super) fn take_off(&self, args: TakeOffArgs) -> Result<Answer, Refusal> {
        let key = person_worn_key(self.cx.place, self.cx.actor.id);
        let current = self.view.get(&key).and_then(|row| {
            if row.kind != kinds::PERSON_WORN || row.place != self.cx.place {
                return None;
            }
            row.read_in_form::<StoredPersonWorn>().ok()
        });
        if let Some(worn) = current {
            if args.theme.is_none() || args.theme == Some(worn.theme) {
                return Ok(output(
                    &TakeOffOutput {
                        theme: Some(worn.theme),
                        taken_off: true,
                    },
                    Batch::new().delete(key),
                ));
            }
        }
        Ok(output(
            &TakeOffOutput {
                theme: args.theme,
                taken_off: false,
            },
            Batch::new(),
        ))
    }

    /// `themes.place.wear`: set the place-level worn theme at `self.cx.place`.
    pub(super) fn place_wear(&self, args: ThemeRefArgs) -> Result<Answer, Refusal> {
        self.require_active_theme(args.theme)?;
        let stored = StoredPlaceWorn {
            theme: args.theme,
            worn_at: self.cx.at,
        };
        let draft = Draft::in_form(
            place_worn_key(self.cx.place),
            kinds::PLACE_WORN,
            self.cx.place,
            &stored,
        )
        .expect("plain data");
        Ok(output(
            &WearOutput { theme: args.theme },
            Batch::new().put(draft),
        ))
    }

    /// `themes.place.take_off`: remove the place-level worn theme at `self.cx.place`.
    pub(super) fn place_take_off(&self, args: TakeOffArgs) -> Result<Answer, Refusal> {
        let key = place_worn_key(self.cx.place);
        let current = self.view.get(&key).and_then(|row| {
            if row.kind != kinds::PLACE_WORN || row.place != self.cx.place {
                return None;
            }
            row.read_in_form::<StoredPlaceWorn>().ok()
        });
        if let Some(worn) = current {
            if args.theme.is_none() || args.theme == Some(worn.theme) {
                return Ok(output(
                    &TakeOffOutput {
                        theme: Some(worn.theme),
                        taken_off: true,
                    },
                    Batch::new().delete(key),
                ));
            }
        }
        Ok(output(
            &TakeOffOutput {
                theme: args.theme,
                taken_off: false,
            },
            Batch::new(),
        ))
    }

    /// `themes.withdraw`: mark a registered theme withdrawn (reversibly hiding it from lists and layers).
    pub(super) fn withdraw(&self, args: ThemeRefArgs) -> Result<Answer, Refusal> {
        if args.theme == stock_theme_id() {
            return Err(Refusal::new(
                words::STOCK_LOCKED,
                "the stock default theme cannot be withdrawn",
            ));
        }
        let key = theme_key(args.theme);
        let Some(row) = self.view.get(&key) else {
            return Err(Refusal::new(
                words::NO_SUCH_THEME,
                "no theme with that id is inside this place",
            ));
        };
        if row.kind != kinds::THEME || !row.place.is_inside(&self.cx.place) {
            return Err(Refusal::new(
                words::NO_SUCH_THEME,
                "no theme with that id is inside this place",
            ));
        }
        let mut stored: StoredTheme = row.read_in_form().map_err(|_| {
            Refusal::new(
                words::NO_SUCH_THEME,
                "no theme with that id is inside this place",
            )
        })?;
        if stored.withdrawn {
            return Ok(output(
                &WithdrawOutput {
                    theme: args.theme,
                    withdrawn: true,
                },
                Batch::new(),
            ));
        }
        stored.withdrawn = true;
        let draft = Draft::in_form(key, kinds::THEME, row.place, &stored).expect("plain data");
        Ok(output(
            &WithdrawOutput {
                theme: args.theme,
                withdrawn: true,
            },
            Batch::new().put(draft),
        ))
    }

    /// `themes.restore`: restore a previously withdrawn theme.
    pub(super) fn restore(&self, args: ThemeRefArgs) -> Result<Answer, Refusal> {
        if args.theme == stock_theme_id() {
            return Ok(output(
                &RestoreOutput {
                    theme: args.theme,
                    restored: false,
                },
                Batch::new(),
            ));
        }
        let key = theme_key(args.theme);
        let Some(row) = self.view.get(&key) else {
            return Err(Refusal::new(
                words::NO_SUCH_THEME,
                "no theme with that id is inside this place",
            ));
        };
        if row.kind != kinds::THEME || !row.place.is_inside(&self.cx.place) {
            return Err(Refusal::new(
                words::NO_SUCH_THEME,
                "no theme with that id is inside this place",
            ));
        }
        let mut stored: StoredTheme = row.read_in_form().map_err(|_| {
            Refusal::new(
                words::NO_SUCH_THEME,
                "no theme with that id is inside this place",
            )
        })?;
        if !stored.withdrawn {
            return Ok(output(
                &RestoreOutput {
                    theme: args.theme,
                    restored: false,
                },
                Batch::new(),
            ));
        }
        stored.withdrawn = false;
        let draft = Draft::in_form(key, kinds::THEME, row.place, &stored).expect("plain data");
        Ok(output(
            &RestoreOutput {
                theme: args.theme,
                restored: true,
            },
            Batch::new().put(draft),
        ))
    }
}
