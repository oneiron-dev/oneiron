//! Write answers carry only ids and booleans. The Gate retains them beyond erase.

mod faces;
mod manage;

use crate::check::fold_look;
use crate::declaration::declaration;
use crate::forms::{
    AbleOutput, EmptyArgs, Face, FileFace, ListOutput, ThemeRow, WornLayer, WornOutput,
    stock_theme_id, stock_theme_row,
};
use crate::{kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Moment, Place, Relation};
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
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
    fn into_row(self) -> ThemeRow {
        ThemeRow {
            theme: self.theme,
            name: self.name,
            look: self.look,
            style: self.style,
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

fn theme_key(theme: Id) -> RowKey {
    RowKey::by_id(kinds::THEME, theme)
}

fn worn_key(place: Place, person: Option<Id>) -> RowKey {
    match person {
        None => RowKey::new(kinds::PLACE_WORN, encode(&place)),
        Some(person) => RowKey::new(kinds::PERSON_WORN, encode(&(place, person))),
    }
}

fn avatar_key(avatar: Id) -> RowKey {
    RowKey::by_id(kinds::AVATAR, avatar)
}

fn pick_key(place: Place, theme: Id, who: Id) -> RowKey {
    RowKey::new(kinds::PICK, encode(&(place, theme, who)))
}

fn put(key: RowKey, place: Place, value: &impl Serialize) -> Batch {
    let kind = key.table.clone();
    Batch::new().put(Draft::in_form(key, kind, place, value).expect("plain data"))
}

fn encode(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn output(value: &impl Serialize, batch: Batch) -> Answer {
    Answer {
        output: encode(value),
        batch,
        ..Answer::default()
    }
}

/// Orders enclosing places from broadest (underneath) to narrowest (on top).
fn compare_enclosing(a: Place, b: Place) -> Ordering {
    match a.relation(&b) {
        Relation::Inside => Ordering::Greater,
        Relation::Contains => Ordering::Less,
        Relation::Same | Relation::Apart => a.cmp(&b),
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
        let unknown = || {
            Refusal::new(
                words::NO_SUCH_ENTRY,
                format!("the themes pack has no entry named {name}"),
            )
        };
        let verb = self
            .0
            .verbs
            .iter()
            .find(|v| v.name == *name)
            .ok_or_else(unknown)?;
        let frame = read_input(verb, &cx.place, input)?;
        let act = Act {
            cx,
            view,
            name,
            input: &frame.args,
        };
        let person = Some(cx.actor.id);
        match name {
            n if n == &verbs::WORN => {
                let _: EmptyArgs = act.args()?;
                Ok(output(&act.worn(), Batch::new()))
            }
            n if n == &verbs::LIST => {
                let _: EmptyArgs = act.args()?;
                Ok(output(&act.list(), Batch::new()))
            }
            n if n == &verbs::REGISTER => act.register(act.args()?),
            n if n == &verbs::WEAR => act.wear(act.args()?, person),
            n if n == &verbs::TAKE_OFF => Ok(act.take_off(act.args()?, person)),
            n if n == &verbs::PLACE_WEAR => act.wear(act.args()?, None),
            n if n == &verbs::PLACE_TAKE_OFF => Ok(act.take_off(act.args()?, None)),
            n if n == &verbs::WITHDRAW => act.withdraw(act.args()?),
            n if n == &verbs::RESTORE => act.restore(act.args()?),
            n if n == &verbs::READ => act.read(act.args()?),
            n if n == &verbs::AVATAR_ADD => act.avatar_add(act.args()?),
            n if n == &verbs::AVATAR_REMOVE => act.avatar_remove(act.args()?),
            n if n == &verbs::AVATAR_PICK => act.avatar_pick(act.args()?),
            n if n == &verbs::CAN_PAINT || n == &verbs::CAN_DRAFT => {
                let _: EmptyArgs = act.args()?;
                Ok(output(&AbleOutput::default(), Batch::new()))
            }
            _ => Err(unknown()),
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

struct Act<'a> {
    cx: &'a ActContext,
    view: &'a dyn View,
    name: &'a Name,
    input: &'a [u8],
}

impl Act<'_> {
    fn args<T: DeserializeOwned>(&self) -> Result<T, Refusal> {
        postcard::from_bytes(self.input).map_err(|_| {
            Refusal::new(
                words::INPUT_UNREADABLE,
                format!(
                    "the arguments of {} do not read as its input form",
                    self.name
                ),
            )
        })
    }

    fn rows<T: Serialize + DeserializeOwned>(
        &self,
        kind: Name,
        visible: impl Fn(Place) -> bool,
    ) -> impl Iterator<Item = (Place, T)> {
        self.view
            .scan(&kind, &[])
            .into_iter()
            .filter_map(move |(_, row)| {
                if row.kind != kind || !visible(row.place) {
                    return None;
                }
                Some((row.place, row.read_in_form().ok()?))
            })
    }

    fn active_theme_at(&self, theme: Id, at: Place) -> Result<ThemeRow, Refusal> {
        if theme == stock_theme_id() {
            return Ok(stock_theme_row());
        }
        let stored = self
            .view
            .get(&theme_key(theme))
            .filter(|row| row.kind == kinds::THEME && at.is_inside(&row.place))
            .and_then(|row| row.read_in_form::<StoredTheme>().ok())
            .ok_or_else(no_visible_theme)?;
        if stored.withdrawn {
            return Err(Refusal::new(
                words::THEME_WITHDRAWN,
                "that theme is withdrawn; restore it before wearing or changing its avatars",
            ));
        }
        Ok(stored.into_row())
    }

    fn worn(&self) -> WornOutput {
        let enclosing = |place| self.cx.place.is_inside(&place);
        let places = self
            .rows::<StoredPlaceWorn>(kinds::PLACE_WORN, enclosing)
            .map(|(place, row)| (None, place, row.worn_at, row.theme));
        let personal = self
            .rows::<StoredPersonWorn>(kinds::PERSON_WORN, enclosing)
            .filter(|(_, row)| row.person == self.cx.actor.id)
            .map(|(place, row)| (Some(row.person), place, row.worn_at, row.theme));
        let mut worn: Vec<_> = places.chain(personal).collect();
        worn.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| compare_enclosing(a.1, b.1))
                .then_with(|| a.2.cmp(&b.2))
        });

        let mut layers = vec![WornLayer {
            theme: stock_theme_row(),
            place: None,
            person: None,
        }];
        for (person, place, _, theme) in worn {
            // Withdrawal hides a layer without deleting the wearer's preference.
            if let Ok(theme) = self.active_theme_at(theme, place) {
                layers.push(WornLayer {
                    theme,
                    place: Some(place),
                    person,
                });
            }
        }
        let (faces, spares) = self.worn_faces(&layers);
        WornOutput {
            look: fold_look(&layers),
            layers,
            faces,
            spares,
            place: Some(self.cx.place),
            person: Some(self.cx.actor.id),
        }
    }

    fn list(&self) -> ListOutput {
        let mut registered: Vec<_> = self
            .rows::<StoredTheme>(kinds::THEME, |at| self.cx.place.is_inside(&at))
            .filter_map(|(_, row)| (!row.withdrawn).then_some(row))
            .collect();
        registered.sort_by_key(|row| (row.created_at, row.theme));
        let themes = std::iter::once(stock_theme_row())
            .chain(registered.into_iter().map(StoredTheme::into_row))
            .collect();
        ListOutput { themes }
    }
}

fn no_visible_theme() -> Refusal {
    Refusal::new(
        words::NO_SUCH_THEME,
        "no theme with that id is visible at this place",
    )
}
