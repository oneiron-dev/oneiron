use super::{
    Act, StoredAvatar, StoredFace, StoredPick, StoredTheme, avatar_key, compare_enclosing,
    no_visible_theme, output, pick_key, put, theme_key,
};
use crate::check::normalize_label;
use crate::forms::{
    Avatar, AvatarAddArgs, AvatarAddOutput, AvatarPickArgs, AvatarPickOutput, AvatarRemoveArgs,
    AvatarRemoveOutput, ReadOutput, ThemeRefArgs, WornFace, WornLayer, WornSpare, stock_theme_id,
    stock_theme_row,
};
use crate::{kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, RowKey};

use std::collections::{BTreeMap, BTreeSet};

const AVATAR_ID_PURPOSE: Purpose = Purpose::new("themes.avatar");

impl Act<'_> {
    fn avatars(
        &self,
        visible: impl Fn(Place) -> bool,
        include_theme: impl Fn(Id) -> bool,
    ) -> Vec<(Place, StoredAvatar)> {
        let mut rows: Vec<_> = self
            .rows::<StoredAvatar>(kinds::AVATAR, visible)
            .filter(|(_, av)| include_theme(av.theme))
            .collect();
        rows.sort_by_key(|(_, av)| (av.created_at, av.avatar));
        rows
    }

    pub(super) fn worn_faces(&self, layers: &[WornLayer]) -> (Vec<WornFace>, Vec<WornSpare>) {
        let mut seen = BTreeSet::new();
        let top: Vec<_> = layers
            .iter()
            .rev()
            .map(|layer| layer.theme.theme)
            .filter(|theme| seen.insert(*theme))
            .collect();
        let enclosing = |place| self.cx.place.is_inside(&place);
        let avatars = self.avatars(enclosing, |theme| seen.contains(&theme));
        let mut picks: Vec<_> = self
            .rows::<StoredPick>(kinds::PICK, enclosing)
            .filter(|(_, pick)| seen.contains(&pick.theme))
            .collect();
        picks.sort_by(|(at, a), (bt, b)| {
            compare_enclosing(*bt, *at).then_with(|| b.picked_at.cmp(&a.picked_at))
        });

        // The first eligible face wins: higher layers before lower, then
        // explicit picks before assigned defaults within the same layer.
        let mut faces = BTreeMap::new();
        let mut spares = Vec::new();
        for theme in top {
            let mut choose = |who, (place, av): &(Place, StoredAvatar)| {
                faces.entry(who).or_insert_with(|| WornFace {
                    who,
                    theme,
                    avatar: av.avatar,
                    face: av.face.to_read_face(*place),
                });
            };
            for (_, pick) in picks.iter().filter(|(_, p)| p.theme == theme) {
                if let Some(entry) = avatars.iter().find(|(_, av)| {
                    av.theme == theme
                        && av.avatar == pick.avatar
                        && av.who.is_none_or(|who| who == pick.who)
                }) {
                    choose(pick.who, entry);
                }
            }
            for entry @ (place, av) in avatars.iter().filter(|(_, av)| av.theme == theme) {
                match av.who {
                    Some(who) => choose(who, entry),
                    None => spares.push(WornSpare {
                        theme,
                        avatar: av.avatar,
                        face: av.face.to_read_face(*place),
                    }),
                }
            }
        }
        (faces.into_values().collect(), spares)
    }

    pub(super) fn read(&self, args: ThemeRefArgs) -> Result<Answer, Refusal> {
        let (theme_row, include_children) = if args.theme == stock_theme_id() {
            (stock_theme_row(), false)
        } else {
            let row = self
                .view
                .get(&theme_key(args.theme))
                .ok_or_else(no_visible_theme)?;
            let enclosing = self.cx.place.is_inside(&row.place);
            let inside = row.place.is_inside(&self.cx.place);
            if row.kind != kinds::THEME || (!enclosing && !inside) {
                return Err(no_visible_theme());
            }
            let stored: StoredTheme = row.read_in_form().map_err(|_| no_visible_theme())?;
            (stored.into_row(), inside && !enclosing)
        };

        let visible = |place: Place| {
            if include_children {
                place.is_inside(&self.cx.place)
            } else {
                self.cx.place.is_inside(&place)
            }
        };
        let avatars = self
            .avatars(visible, |theme| theme == args.theme)
            .into_iter()
            .map(|(av_place, av)| Avatar {
                avatar: av.avatar,
                theme: av.theme,
                who: av.who,
                face: av.face.to_read_face(av_place),
                label: av.label,
            })
            .collect();

        Ok(output(
            &ReadOutput {
                theme: theme_row,
                avatars,
            },
            Batch::new(),
        ))
    }

    pub(super) fn avatar_add(&self, args: AvatarAddArgs) -> Result<Answer, Refusal> {
        self.active_theme_at(args.theme, self.cx.place)?;
        let Some(face) = args.face else {
            return Err(Refusal::new(
                words::BAD_FACE,
                "an avatar requires a face index or picture file {file, version}",
            ));
        };
        let avatar = Id::of(AVATAR_ID_PURPOSE, &[&self.cx.act.to_stored()]);
        let stored = StoredAvatar {
            avatar,
            theme: args.theme,
            who: args.who,
            face: StoredFace::from_wire(face),
            label: normalize_label(args.label),
            created_at: self.cx.at,
        };
        Ok(output(
            &AvatarAddOutput { avatar },
            put(avatar_key(avatar), self.cx.place, &stored),
        ))
    }

    pub(super) fn avatar_remove(&self, args: AvatarRemoveArgs) -> Result<Answer, Refusal> {
        let key = avatar_key(args.avatar);
        if self
            .view
            .get(&key)
            .is_none_or(|row| row.kind != kinds::AVATAR || !row.place.is_inside(&self.cx.place))
        {
            return Err(Refusal::new(
                words::NO_SUCH_AVATAR,
                "no avatar with that id is inside this place",
            ));
        }

        let mut batch = Batch::new().delete(key);
        for (raw_key, pick_row) in self.view.scan(&kinds::PICK, &[]) {
            if pick_row.kind != kinds::PICK || !pick_row.place.is_inside(&self.cx.place) {
                continue;
            }
            if let Ok(pick) = pick_row.read_in_form::<StoredPick>()
                && pick.avatar == args.avatar
            {
                batch = batch.delete(RowKey::new(kinds::PICK, raw_key));
            }
        }

        Ok(output(
            &AvatarRemoveOutput {
                avatar: args.avatar,
                removed: true,
            },
            batch,
        ))
    }

    pub(super) fn avatar_pick(&self, args: AvatarPickArgs) -> Result<Answer, Refusal> {
        self.active_theme_at(args.theme, self.cx.place)?;
        let avatar = self
            .view
            .get(&avatar_key(args.avatar))
            .filter(|row| row.kind == kinds::AVATAR && self.cx.place.is_inside(&row.place))
            .and_then(|row| row.read_in_form::<StoredAvatar>().ok())
            .ok_or_else(|| {
                Refusal::new(
                    words::NO_SUCH_AVATAR,
                    "no avatar with that id is visible at this place",
                )
            })?;
        if avatar.theme != args.theme {
            return Err(Refusal::new(
                words::AVATAR_MISMATCH,
                "that avatar does not belong to the named theme",
            ));
        }
        if avatar.who.is_some_and(|owner| owner != args.who) {
            return Err(Refusal::new(
                words::AVATAR_MISMATCH,
                "that avatar belongs to another member",
            ));
        }

        let stored = StoredPick {
            theme: args.theme,
            who: args.who,
            avatar: args.avatar,
            picked_at: self.cx.at,
        };
        let key = pick_key(self.cx.place, args.theme, args.who);
        Ok(output(
            &AvatarPickOutput {
                theme: args.theme,
                who: args.who,
                avatar: args.avatar,
            },
            put(key, self.cx.place, &stored),
        ))
    }
}
