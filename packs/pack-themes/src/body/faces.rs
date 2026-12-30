//! Theme face and capability verbs: `themes.read`, `themes.avatar.add`,
//! `themes.avatar.remove`, `themes.avatar.pick`, `themes.can_paint`, and `themes.can_draft`.

use super::{
    Act, StoredAvatar, StoredFace, StoredPick, StoredTheme, avatar_key, output, pick_key, theme_key,
};
use crate::check::normalize_label;
use crate::forms::{
    AbleOutput, Avatar, AvatarAddArgs, AvatarAddOutput, AvatarPickArgs, AvatarPickOutput,
    AvatarRemoveArgs, AvatarRemoveOutput, ReadOutput, ThemeRefArgs, stock_theme_id,
    stock_theme_row,
};
use crate::{kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, RowKey};

/// Purpose used to derive each avatar's unique identifier from its creating act.
const AVATAR_ID_PURPOSE: Purpose = Purpose::new("themes.avatar");

impl Act<'_> {
    /// `themes.read`: read one theme together with its visible avatars (picture faces carry `place`).
    pub(super) fn read(&self, args: ThemeRefArgs) -> Result<Answer, Refusal> {
        let (theme_row, include_children) = if args.theme == stock_theme_id() {
            (stock_theme_row(), false)
        } else {
            let Some(row) = self.view.get(&theme_key(args.theme)) else {
                return Err(Refusal::new(
                    words::NO_SUCH_THEME,
                    "no theme with that id is visible at this place",
                ));
            };
            let enclosing = self.cx.place.is_inside(&row.place);
            let inside = row.place.is_inside(&self.cx.place);
            if row.kind != kinds::THEME || (!enclosing && !inside) {
                return Err(Refusal::new(
                    words::NO_SUCH_THEME,
                    "no theme with that id is visible at this place",
                ));
            }
            let stored: StoredTheme = row.read_in_form().map_err(|_| {
                Refusal::new(
                    words::NO_SUCH_THEME,
                    "no theme with that id is visible at this place",
                )
            })?;
            (stored.to_row(), inside && !enclosing)
        };

        let mut avatars: Vec<(Place, StoredAvatar)> = self
            .view
            .scan(&kinds::AVATAR, &[])
            .into_iter()
            .filter_map(|(_, row)| {
                if row.kind != kinds::AVATAR {
                    return None;
                }
                let visible = if include_children {
                    row.place.is_inside(&self.cx.place)
                } else {
                    self.cx.place.is_inside(&row.place)
                };
                if !visible {
                    return None;
                }
                let av: StoredAvatar = row.read_in_form().ok()?;
                (av.theme == args.theme).then_some((row.place, av))
            })
            .collect();
        avatars.sort_by(|(_, a), (_, b)| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.avatar.to_stored().cmp(&b.avatar.to_stored()))
        });

        let avatars = avatars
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

    /// `themes.avatar.add`: attach a member avatar (`who: Some`) or spare (`who: None`) to a theme.
    pub(super) fn avatar_add(&self, args: AvatarAddArgs) -> Result<Answer, Refusal> {
        self.require_active_theme(args.theme)?;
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
        let draft = Draft::in_form(avatar_key(avatar), kinds::AVATAR, self.cx.place, &stored)
            .expect("plain data");
        Ok(output(&AvatarAddOutput { avatar }, Batch::new().put(draft)))
    }

    /// `themes.avatar.remove`: delete an avatar inside `self.cx.place` and clear picks pointing to it.
    pub(super) fn avatar_remove(&self, args: AvatarRemoveArgs) -> Result<Answer, Refusal> {
        let key = avatar_key(args.avatar);
        let Some(row) = self.view.get(&key) else {
            return Err(Refusal::new(
                words::NO_SUCH_AVATAR,
                "no avatar with that id is inside this place",
            ));
        };
        if row.kind != kinds::AVATAR || !row.place.is_inside(&self.cx.place) {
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
            if let Ok(pick) = pick_row.read_in_form::<StoredPick>() {
                if pick.avatar == args.avatar {
                    batch = batch.delete(RowKey::new(kinds::PICK, raw_key));
                }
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

    /// `themes.avatar.pick`: choose an avatar (member's own or spare) as `who`'s active face in `theme`.
    pub(super) fn avatar_pick(&self, args: AvatarPickArgs) -> Result<Answer, Refusal> {
        self.require_active_theme(args.theme)?;
        let Some(row) = self.view.get(&avatar_key(args.avatar)) else {
            return Err(Refusal::new(
                words::NO_SUCH_AVATAR,
                "no avatar with that id is visible at this place",
            ));
        };
        if row.kind != kinds::AVATAR || !self.cx.place.is_inside(&row.place) {
            return Err(Refusal::new(
                words::NO_SUCH_AVATAR,
                "no avatar with that id is visible at this place",
            ));
        }
        let avatar: StoredAvatar = row.read_in_form().map_err(|_| {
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
        let draft = Draft::in_form(
            pick_key(self.cx.place, args.theme, args.who),
            kinds::PICK,
            self.cx.place,
            &stored,
        )
        .expect("plain data");
        Ok(output(
            &AvatarPickOutput {
                theme: args.theme,
                who: args.who,
                avatar: args.avatar,
            },
            Batch::new().put(draft),
        ))
    }

    /// `themes.can_paint`: image generation routing is not wired yet, so answers `able: false`.
    pub(super) fn can_paint(&self) -> Result<Answer, Refusal> {
        Ok(output(&AbleOutput::default(), Batch::new()))
    }

    /// `themes.can_draft`: theme drafting routing is not wired yet, so answers `able: false`.
    pub(super) fn can_draft(&self) -> Result<Answer, Refusal> {
        Ok(output(&AbleOutput::default(), Batch::new()))
    }
}
