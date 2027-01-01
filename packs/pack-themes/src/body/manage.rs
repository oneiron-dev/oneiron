use super::{
    Act, StoredPersonWorn, StoredPlaceWorn, StoredTheme, output, put, theme_key, worn_key,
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
use core_pack_api::rows::store::Batch;

const THEME_ID_PURPOSE: Purpose = Purpose::new("themes.theme");

impl Act<'_> {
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
        Ok(output(
            &RegisterOutput { theme },
            put(theme_key(theme), self.cx.place, &stored),
        ))
    }

    pub(super) fn wear(&self, args: ThemeRefArgs, person: Option<Id>) -> Result<Answer, Refusal> {
        let theme = args.theme;
        let place = self.cx.place;
        self.active_theme_at(theme, place)?;
        let key = worn_key(place, person);
        let worn_at = self.cx.at;
        let batch = match person {
            Some(person) => put(
                key,
                place,
                &StoredPersonWorn {
                    person,
                    theme,
                    worn_at,
                },
            ),
            None => put(key, place, &StoredPlaceWorn { theme, worn_at }),
        };
        Ok(output(&WearOutput { theme }, batch))
    }

    pub(super) fn take_off(&self, args: TakeOffArgs, person: Option<Id>) -> Answer {
        let key = worn_key(self.cx.place, person);
        let removed = self
            .view
            .get(&key)
            .filter(|row| row.kind == key.table && row.place == self.cx.place)
            .and_then(|row| match person {
                Some(_) => row.read_in_form::<StoredPersonWorn>().ok().map(|w| w.theme),
                None => row.read_in_form::<StoredPlaceWorn>().ok().map(|w| w.theme),
            })
            .filter(|theme| args.theme.is_none_or(|requested| requested == *theme));
        let batch = if removed.is_some() {
            Batch::new().delete(key)
        } else {
            Batch::new()
        };
        output(
            &TakeOffOutput {
                theme: removed.or(args.theme),
                taken_off: removed.is_some(),
            },
            batch,
        )
    }

    fn set_withdrawn(&self, theme: Id, withdrawn: bool) -> Result<Batch, Refusal> {
        let missing = || {
            Refusal::new(
                words::NO_SUCH_THEME,
                "no theme with that id is inside this place",
            )
        };
        let key = theme_key(theme);
        let row = self.view.get(&key).ok_or_else(missing)?;
        if row.kind != kinds::THEME || !row.place.is_inside(&self.cx.place) {
            return Err(missing());
        }
        let mut stored: StoredTheme = row.read_in_form().map_err(|_| missing())?;
        if stored.withdrawn == withdrawn {
            return Ok(Batch::new());
        }
        stored.withdrawn = withdrawn;
        Ok(put(key, row.place, &stored))
    }

    pub(super) fn withdraw(&self, args: ThemeRefArgs) -> Result<Answer, Refusal> {
        let theme = args.theme;
        if theme == stock_theme_id() {
            return Err(Refusal::new(
                words::STOCK_LOCKED,
                "the stock default theme cannot be withdrawn",
            ));
        }
        let batch = self.set_withdrawn(theme, true)?;
        Ok(output(
            &WithdrawOutput {
                theme,
                withdrawn: true,
            },
            batch,
        ))
    }

    pub(super) fn restore(&self, args: ThemeRefArgs) -> Result<Answer, Refusal> {
        let theme = args.theme;
        let batch = if theme == stock_theme_id() {
            Batch::new()
        } else {
            self.set_withdrawn(theme, false)?
        };
        Ok(output(
            &RestoreOutput {
                theme,
                restored: !batch.is_empty(),
            },
            batch,
        ))
    }
}
