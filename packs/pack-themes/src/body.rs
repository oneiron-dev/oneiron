//! The compiled body of the `themes` pack: core dispatch, stored row models, keys,
//! and the two top-level reads (`themes.worn` and `themes.list`).
//!
//! Lifecycle mutations live in [`manage`]; theme inspection, avatar mutations, and
//! capability checks live in [`faces`].
//!
//! A body writes nothing directly: each verb reads through the Gate's `View`, validates
//! its arguments, enforces place boundaries explicitly, and answers with postcard output
//! bytes and a `Batch` of table changes. No write answer returns user content words.

mod faces;
mod manage;

use crate::check::fold_look;
use crate::declaration::declaration;
use crate::forms::{
    EmptyArgs, Face, FileFace, ListOutput, ThemeRow, WornFace, WornLayer, WornOutput, WornSpare,
    stock_theme_id, stock_theme_row,
};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    read_input,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BTreeMap;

pub struct ThemesBody(Declaration);

impl ThemesBody {
    pub fn new() -> ThemesBody {
        ThemesBody(declaration())
    }
}

impl Default for ThemesBody {
    fn default() -> ThemesBody {
        ThemesBody::new()
    }
}

/// Stored row in `themes.theme`, serialized by field name (`Draft::in_form`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredTheme {
    pub theme: Id,
    pub name: String,
    pub look: BTreeMap<String, String>,
    #[serde(default)]
    pub style: Option<String>,
    pub maker: Id,
    #[serde(default)]
    pub withdrawn: bool,
    pub created_at: Moment,
}

impl StoredTheme {
    pub(super) fn to_row(&self) -> ThemeRow {
        ThemeRow {
            theme: self.theme,
            name: self.name.clone(),
            look: self.look.clone(),
            style: self.style.clone(),
            stock: false,
            maker: Some(self.maker),
            withdrawn: self.withdrawn,
        }
    }
}

/// Stored row in `themes.place_worn`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredPlaceWorn {
    pub theme: Id,
    pub worn_at: Moment,
}

/// Stored row in `themes.person_worn`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredPersonWorn {
    pub person: Id,
    pub theme: Id,
    pub worn_at: Moment,
}

/// Stored face value inside `themes.avatar`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StoredFace {
    Index(u32),
    File {
        file: Id,
        version: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<Place>,
    },
}

impl StoredFace {
    pub(super) fn from_wire(face: Face) -> StoredFace {
        match face {
            Face::Index(n) => StoredFace::Index(n),
            Face::File(FileFace {
                file,
                version,
                place,
            }) => StoredFace::File {
                file,
                version,
                place,
            },
        }
    }

    pub(super) fn to_read_face(&self, row_place: Place) -> Face {
        match self {
            StoredFace::Index(n) => Face::Index(*n),
            StoredFace::File {
                file,
                version,
                place,
            } => Face::File(FileFace {
                file: *file,
                version: *version,
                place: (*place).or(Some(row_place)),
            }),
        }
    }
}

/// Stored row in `themes.avatar`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredAvatar {
    pub avatar: Id,
    pub theme: Id,
    #[serde(default)]
    pub who: Option<Id>,
    pub face: StoredFace,
    #[serde(default)]
    pub label: String,
    pub created_at: Moment,
}

/// Stored row in `themes.pick`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredPick {
    pub theme: Id,
    pub who: Id,
    pub avatar: Id,
    pub picked_at: Moment,
}

/// Row key for one registered theme.
pub fn theme_key(theme: Id) -> RowKey {
    RowKey::by_id(kinds::THEME, theme)
}

/// Row key for a place's worn theme.
pub fn place_worn_key(place: Place) -> RowKey {
    RowKey::new(
        kinds::PLACE_WORN,
        postcard::to_allocvec(&place).expect("plain data"),
    )
}

/// Row key for one person's worn theme at a place.
pub fn person_worn_key(place: Place, person: Id) -> RowKey {
    RowKey::new(
        kinds::PERSON_WORN,
        postcard::to_allocvec(&(place, person)).expect("plain data"),
    )
}

/// Row key for one avatar.
pub fn avatar_key(avatar: Id) -> RowKey {
    RowKey::by_id(kinds::AVATAR, avatar)
}

/// Row key for one member's active avatar pick in a theme at a place.
pub fn pick_key(place: Place, theme: Id, who: Id) -> RowKey {
    RowKey::new(
        kinds::PICK,
        postcard::to_allocvec(&(place, theme, who)).expect("plain data"),
    )
}

pub(super) fn output<T: Serialize>(value: &T, batch: Batch) -> Answer {
    Answer {
        output: postcard::to_allocvec(value).expect("plain data"),
        batch,
        ..Answer::default()
    }
}

/// Orders enclosing places from broadest (underneath) to narrowest (on top).
fn compare_enclosing(a: Place, b: Place) -> Ordering {
    if a == b {
        Ordering::Equal
    } else if b.is_inside(&a) && !a.is_inside(&b) {
        Ordering::Less
    } else if a.is_inside(&b) && !b.is_inside(&a) {
        Ordering::Greater
    } else {
        a.cmp(&b)
    }
}

impl CompiledBody for ThemesBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let act = Act {
            decl: &self.0,
            cx,
            view,
        };
        match name.as_str() {
            "themes.worn" => {
                let _: EmptyArgs = act.args(name, input)?;
                act.worn()
            }
            "themes.list" => {
                let _: EmptyArgs = act.args(name, input)?;
                act.list()
            }
            "themes.register" => act.register(act.args(name, input)?),
            "themes.wear" => act.wear(act.args(name, input)?),
            "themes.take_off" => act.take_off(act.args(name, input)?),
            "themes.place.wear" => act.place_wear(act.args(name, input)?),
            "themes.place.take_off" => act.place_take_off(act.args(name, input)?),
            "themes.withdraw" => act.withdraw(act.args(name, input)?),
            "themes.restore" => act.restore(act.args(name, input)?),
            "themes.read" => act.read(act.args(name, input)?),
            "themes.avatar.add" => act.avatar_add(act.args(name, input)?),
            "themes.avatar.remove" => act.avatar_remove(act.args(name, input)?),
            "themes.avatar.pick" => act.avatar_pick(act.args(name, input)?),
            "themes.can_paint" => {
                let _: EmptyArgs = act.args(name, input)?;
                act.can_paint()
            }
            "themes.can_draft" => {
                let _: EmptyArgs = act.args(name, input)?;
                act.can_draft()
            }
            _ => Err(Refusal::new(
                words::NO_SUCH_ENTRY,
                format!("the themes pack has no entry named {name}"),
            )),
        }
    }

    fn hook(
        &self,
        hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(
            words::NO_SUCH_ENTRY,
            format!("the themes pack declares no hook {hook}"),
        ))
    }
}

pub(super) struct Act<'a> {
    pub(super) decl: &'a Declaration,
    pub(super) cx: &'a ActContext,
    pub(super) view: &'a dyn View,
}

impl Act<'_> {
    fn args<T: DeserializeOwned>(&self, verb: &Name, input: &[u8]) -> Result<T, Refusal> {
        let decl = self
            .decl
            .verbs
            .iter()
            .find(|each| each.name == *verb)
            .expect("a verb of the declaration");
        let frame = read_input(decl, &self.cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| {
            Refusal::new(
                words::INPUT_UNREADABLE,
                format!("the arguments of {verb} do not read as its input form"),
            )
        })
    }

    /// Reads an active (non-withdrawn) theme visible at `at` (either stock `"default"`
    /// or a registered theme at `at` or an enclosing place).
    fn active_theme_at(&self, theme: Id, at: Place) -> Option<ThemeRow> {
        if theme == stock_theme_id() {
            return Some(stock_theme_row());
        }
        let row = self.view.get(&theme_key(theme))?;
        if row.kind != kinds::THEME || !at.is_inside(&row.place) {
            return None;
        }
        let stored: StoredTheme = row.read_in_form().ok()?;
        (!stored.withdrawn).then(|| stored.to_row())
    }

    /// Validates that `theme` exists, is visible at `self.cx.place`, and is not withdrawn.
    pub(super) fn require_active_theme(&self, theme: Id) -> Result<(), Refusal> {
        if theme == stock_theme_id() {
            return Ok(());
        }
        let Some(row) = self.view.get(&theme_key(theme)) else {
            return Err(Refusal::new(
                words::NO_SUCH_THEME,
                "no theme with that id is visible at this place",
            ));
        };
        if row.kind != kinds::THEME || !self.cx.place.is_inside(&row.place) {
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
        if stored.withdrawn {
            return Err(Refusal::new(
                words::THEME_WITHDRAWN,
                "that theme is withdrawn; restore it before wearing or changing its avatars",
            ));
        }
        Ok(())
    }

    /// `themes.worn`: layers worn bottom-first (stock, enclosing place layers, caller's personal
    /// layers), folded CSS look, resolved active face per member from top layer down, and spares.
    fn worn(&self) -> Result<Answer, Refusal> {
        let mut layers = vec![WornLayer {
            theme: stock_theme_row(),
            place: None,
            person: None,
        }];

        // Middle layers: place-worn themes at this place and enclosing places, broadest first.
        let mut place_worn: Vec<(Place, StoredPlaceWorn)> = self
            .view
            .scan(&kinds::PLACE_WORN, &[])
            .into_iter()
            .filter_map(|(_, row)| {
                if row.kind != kinds::PLACE_WORN || !self.cx.place.is_inside(&row.place) {
                    return None;
                }
                let worn: StoredPlaceWorn = row.read_in_form().ok()?;
                Some((row.place, worn))
            })
            .collect();
        place_worn.sort_by(|(a_place, a), (b_place, b)| {
            compare_enclosing(*a_place, *b_place).then_with(|| a.worn_at.cmp(&b.worn_at))
        });
        for (place, worn) in place_worn {
            if let Some(theme) = self.active_theme_at(worn.theme, place) {
                layers.push(WornLayer {
                    theme,
                    place: Some(place),
                    person: None,
                });
            }
        }

        // Top layers: caller's personal worn theme at this place (or enclosing places), broadest first.
        let mut person_worn: Vec<(Place, StoredPersonWorn)> = self
            .view
            .scan(&kinds::PERSON_WORN, &[])
            .into_iter()
            .filter_map(|(_, row)| {
                if row.kind != kinds::PERSON_WORN || !self.cx.place.is_inside(&row.place) {
                    return None;
                }
                let worn: StoredPersonWorn = row.read_in_form().ok()?;
                (worn.person == self.cx.actor.id).then_some((row.place, worn))
            })
            .collect();
        person_worn.sort_by(|(a_place, a), (b_place, b)| {
            compare_enclosing(*a_place, *b_place).then_with(|| a.worn_at.cmp(&b.worn_at))
        });
        for (place, worn) in person_worn {
            if let Some(theme) = self.active_theme_at(worn.theme, place) {
                layers.push(WornLayer {
                    theme,
                    place: Some(place),
                    person: Some(self.cx.actor.id),
                });
            }
        }

        let look = fold_look(&layers);

        // Distinct worn themes from TOP layer to BOTTOM layer.
        let mut top_themes: Vec<Id> = Vec::new();
        for layer in layers.iter().rev() {
            if !top_themes.contains(&layer.theme.theme) {
                top_themes.push(layer.theme.theme);
            }
        }

        // Visible avatars at `self.cx.place` (and enclosing places), deterministically ordered.
        let mut avatars: Vec<(Place, StoredAvatar)> = self
            .view
            .scan(&kinds::AVATAR, &[])
            .into_iter()
            .filter_map(|(_, row)| {
                if row.kind != kinds::AVATAR || !self.cx.place.is_inside(&row.place) {
                    return None;
                }
                let avatar: StoredAvatar = row.read_in_form().ok()?;
                top_themes
                    .contains(&avatar.theme)
                    .then_some((row.place, avatar))
            })
            .collect();
        avatars.sort_by(|(_, a), (_, b)| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.avatar.to_stored().cmp(&b.avatar.to_stored()))
        });

        // Visible picks at `self.cx.place` (and enclosing places), narrowest place first.
        let mut picks: Vec<(Place, StoredPick)> = self
            .view
            .scan(&kinds::PICK, &[])
            .into_iter()
            .filter_map(|(_, row)| {
                if row.kind != kinds::PICK || !self.cx.place.is_inside(&row.place) {
                    return None;
                }
                let pick: StoredPick = row.read_in_form().ok()?;
                top_themes
                    .contains(&pick.theme)
                    .then_some((row.place, pick))
            })
            .collect();
        picks.sort_by(|(a_place, a), (b_place, b)| {
            compare_enclosing(*b_place, *a_place).then_with(|| b.picked_at.cmp(&a.picked_at))
        });

        // Spares: unassigned avatars (`who == None`) across worn themes, top layer first.
        let mut spares = Vec::new();
        for theme_id in &top_themes {
            for (av_place, av) in &avatars {
                if av.theme == *theme_id && av.who.is_none() {
                    spares.push(WornSpare {
                        avatar: av.avatar,
                        face: av.face.to_read_face(*av_place),
                        theme: av.theme,
                    });
                }
            }
        }

        // All members referenced by any avatar or pick across worn layers, in deterministic order.
        let mut members: BTreeMap<[u8; 33], Id> = BTreeMap::new();
        for (_, av) in &avatars {
            if let Some(who) = av.who {
                members.insert(who.to_stored(), who);
            }
        }
        for (_, pick) in &picks {
            members.insert(pick.who.to_stored(), pick.who);
        }

        // Active face per member: walk worn themes from top layer down; explicit pick wins over first avatar.
        let mut faces = Vec::new();
        for who in members.into_values() {
            for theme_id in &top_themes {
                let chosen = picks
                    .iter()
                    .filter(|(_, pick)| pick.theme == *theme_id && pick.who == who)
                    .find_map(|(_, pick)| {
                        avatars.iter().find(|(_, av)| {
                            av.avatar == pick.avatar
                                && av.theme == *theme_id
                                && (av.who == Some(who) || av.who.is_none())
                        })
                    })
                    .or_else(|| {
                        avatars
                            .iter()
                            .find(|(_, av)| av.theme == *theme_id && av.who == Some(who))
                    });
                if let Some((av_place, av)) = chosen {
                    faces.push(WornFace {
                        who,
                        avatar: av.avatar,
                        face: av.face.to_read_face(*av_place),
                        theme: *theme_id,
                    });
                    break;
                }
            }
        }

        Ok(output(
            &WornOutput {
                layers,
                look,
                faces,
                spares,
                place: Some(self.cx.place),
                person: Some(self.cx.actor.id),
            },
            Batch::new(),
        ))
    }

    /// `themes.list`: stock `"default"` followed by all visible non-withdrawn registered themes.
    fn list(&self) -> Result<Answer, Refusal> {
        let mut registered: Vec<(Moment, [u8; 33], ThemeRow)> = self
            .view
            .scan(&kinds::THEME, &[])
            .into_iter()
            .filter_map(|(_, row)| {
                if row.kind != kinds::THEME || !self.cx.place.is_inside(&row.place) {
                    return None;
                }
                let stored: StoredTheme = row.read_in_form().ok()?;
                (!stored.withdrawn)
                    .then(|| (stored.created_at, stored.theme.to_stored(), stored.to_row()))
            })
            .collect();
        registered.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

        let mut themes = Vec::with_capacity(registered.len() + 1);
        themes.push(stock_theme_row());
        themes.extend(registered.into_iter().map(|(_, _, row)| row));
        Ok(output(&ListOutput { themes }, Batch::new()))
    }
}
