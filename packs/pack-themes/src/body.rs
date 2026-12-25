//! The compiled body: one entry for each verb. A write changes one theme or one layer and nothing beside it, and what a
//! caller sees is laid together from the rows whenever it is read.

use crate::forms::{
    Layer, Look, Nothing, RegisterArgs, ReviseArgs, ThemeList, ThemeRef, ThemeSeen, Worn,
};
use crate::rows::{LayerRow, Sheet, containing, layer_key, list_prefix, sheet_key, theme_key};
use crate::{declaration, keys, kinds, stock, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    EntityId, NewEntity, Source, WriteContext, Writer, WriterClass, read_entity,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, View, subject_of_key};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

/// The body of the themes pack.
pub struct ThemesBody {
    declaration: Declaration,
}

impl ThemesBody {
    pub fn new() -> ThemesBody {
        ThemesBody {
            declaration: declaration(),
        }
    }

    /// The verb's own form: the frame read as the verb's declaration says, then the whole of its `args`.
    fn args<T: DeserializeOwned>(
        &self,
        verb: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<T, Refusal> {
        let mut declared = self.declaration.verbs.iter();
        let decl = declared
            .find(|v| &v.name == verb)
            .expect("a verb of this pack");
        let frame = read_input(decl, &cx.place, input)?;
        match postcard::take_from_bytes(&frame.args) {
            Ok((args, [])) => Ok(args),
            _ => Err(Refusal::new(
                words::INPUT_UNREADABLE,
                format!("the arguments of {verb} do not read as its form"),
            )),
        }
    }
}

impl Default for ThemesBody {
    fn default() -> Self {
        Self::new()
    }
}

impl CompiledBody for ThemesBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let act = Act {
            cx,
            view,
            core,
            kinds: &self.declaration.kinds,
        };
        // The two lists that can be dressed at a place: the caller's own, and the one for everybody.
        let (own, everybodys) = (Some(cx.for_whom.id), None);
        match name {
            n if *n == verbs::REGISTER => act.register(self.args(n, cx, input)?),
            n if *n == verbs::REVISE => act.revise(self.args(n, cx, input)?),
            n if *n == verbs::WITHDRAW => act.withdraw(self.args(n, cx, input)?, true),
            n if *n == verbs::RESTORE => act.withdraw(self.args(n, cx, input)?, false),
            n if *n == verbs::LIST => {
                let Nothing {} = self.args(n, cx, input)?;
                Ok(act.list())
            }
            n if *n == verbs::READ => act.read(self.args(n, cx, input)?),
            n if *n == verbs::WEAR => act.wear(self.args(n, cx, input)?, own),
            n if *n == verbs::TAKE_OFF => act.take_off(self.args(n, cx, input)?, own),
            n if *n == verbs::PLACE_WEAR => act.wear(self.args(n, cx, input)?, everybodys),
            n if *n == verbs::PLACE_TAKE_OFF => act.take_off(self.args(n, cx, input)?, everybodys),
            n if *n == verbs::WORN => {
                let Nothing {} = self.args(n, cx, input)?;
                Ok(act.worn())
            }
            other => Err(Refusal::new(
                words::NO_SUCH_ENTRY,
                format!("the themes pack has no verb {other}"),
            )),
        }
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// One act: what the Gate handed the body, and the kinds the pack declares.
struct Act<'a> {
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
    kinds: &'a [KindDecl],
}

impl Act<'_> {
    fn register(&self, args: RegisterArgs) -> Result<Answer, Refusal> {
        self.fits(Some(&args.name), Some(&args.look), Some(&args.style))?;
        let origin = self.cx.act;
        let (theme, named) = self.put_name(origin, args.name)?;
        let sheet = Sheet {
            origin,
            maker: self.cx.for_whom.id,
            look: args.look,
            style: args.style,
            withdrawn: false,
        };
        let sheet = self.written(sheet_key(theme), &sheet);
        Ok(answer(&ThemeRef { theme }, named.and(sheet)))
    }

    fn revise(&self, args: ReviseArgs) -> Result<Answer, Refusal> {
        let theme = args.theme;
        let sheet = self.to_change(theme)?;
        self.fits(
            args.name.as_deref(),
            args.look.as_ref(),
            args.style.as_deref(),
        )?;
        let named = match args.name {
            Some(name) => self.put_name(sheet.origin, name)?.1,
            None => Batch::new(),
        };
        let sheet = Sheet {
            look: args.look.unwrap_or(sheet.look),
            style: args.style.unwrap_or(sheet.style),
            ..sheet
        };
        let sheet = self.written(sheet_key(theme), &sheet);
        Ok(answer(&ThemeRef { theme }, named.and(sheet)))
    }

    /// Withdraws a theme, or restores it. The lists it is in are left as they are.
    fn withdraw(&self, about: ThemeRef, withdrawn: bool) -> Result<Answer, Refusal> {
        let sheet = Sheet {
            withdrawn,
            ..self.to_change(about.theme)?
        };
        let batch = self.written(sheet_key(about.theme), &sheet);
        Ok(answer(&about, batch))
    }

    fn list(&self) -> Answer {
        let places = containing(&self.cx.place);
        let sheets = self.view.scan(&kinds::SHEET, b"").into_iter();
        let found = sheets
            .filter(|(_, row)| places.contains(&row.place))
            .filter_map(|(key, _)| self.theme(subject_of_key(&key)?));
        let mut found: Vec<ThemeSeen> = found.collect();
        let width = |place: Option<Place>| places.iter().position(|of| Some(*of) == place);
        found.sort_by_cached_key(|theme| (width(theme.place), theme.name.clone(), theme.theme));
        let (withdrawn, registered): (Vec<_>, Vec<_>) =
            found.into_iter().partition(|theme| theme.withdrawn);
        let themes = stock::all().chain(registered).collect();
        answer(&ThemeList { themes, withdrawn }, Batch::new())
    }

    /// Whoever may read the theme's place reads the theme, from whichever place they ask.
    fn read(&self, about: ThemeRef) -> Result<Answer, Refusal> {
        let theme = self.theme(about.theme).ok_or_else(no_such_theme)?;
        Ok(answer(&theme, Batch::new()))
    }

    /// Lays a theme on top of one list of the call's place: a person's own, or everybody's. A withdrawn one is laid there
    /// like any other and shows once it is restored: only the read passes over it.
    fn wear(&self, about: ThemeRef, person: Option<Id>) -> Result<Answer, Refusal> {
        let place = &self.cx.place;
        let found_here = |theme: &ThemeSeen| {
            theme
                .place
                .is_none_or(|stands| containing(place).contains(&stands))
        };
        let theme = self
            .theme(about.theme)
            .filter(found_here)
            .ok_or_else(no_such_theme)?;
        let top = self.layers(place, person).last().map(|top| top.rank);
        let layer = LayerRow {
            theme: about.theme,
            rank: top.map_or(0, |top| top.saturating_add(1)),
            on: true,
        };
        // A layer names the theme it is of as its source, so an erase of the theme takes it off every list. A stock
        // theme is no row.
        let source = (!theme.stock).then(|| theme_key(about.theme));
        let batch = self.core.memory().put_table_row(
            self.view,
            self.kind(&kinds::LAYER),
            &self.writing(),
            self.draft(layer_key(place, person, about.theme), &layer),
            source.as_slice(),
        )?;
        Ok(answer(&about, batch))
    }

    /// Takes one theme off one list of the call's place. It need not be shown for that: a withdrawn one leaves too.
    fn take_off(&self, about: ThemeRef, person: Option<Id>) -> Result<Answer, Refusal> {
        let key = layer_key(&self.cx.place, person, about.theme);
        let layer = self.view.get(&key).and_then(|row| row.read_in_form().ok());
        let layer = layer
            .filter(|layer: &LayerRow| layer.on)
            .ok_or_else(|| Refusal::new(words::NOT_WORN, "the theme is not on this list"))?;
        let batch = self.written(key, &LayerRow { on: false, ..layer });
        Ok(answer(&about, batch))
    }

    fn worn(&self) -> Answer {
        let places = containing(&self.cx.place);
        let mut layers = vec![Layer {
            theme: stock::DEFAULT.seen(),
            place: None,
            person: None,
        }];
        for person in [None, Some(self.cx.for_whom.id)] {
            for place in &places {
                let list = self.layers(place, person).into_iter();
                let shown = list
                    .filter_map(|layer| self.theme(layer.theme))
                    .filter(|theme| !theme.withdrawn);
                layers.extend(shown.map(|theme| Layer {
                    theme,
                    place: Some(*place),
                    person,
                }));
            }
        }
        let look = folded(layers.iter().map(|layer| &layer.theme.look));
        answer(&Worn { layers, look }, Batch::new())
    }

    /// The theme `id`, when it is a stock one or the act's view shows it.
    fn theme(&self, id: Id) -> Option<ThemeSeen> {
        if let Some(stock) = stock::all().find(|stock| stock.theme == id) {
            return Some(stock);
        }
        let (row, body) = read_entity(self.view, &EntityId(id))?;
        let sheet = self.sheet(id)?;
        Some(ThemeSeen {
            theme: id,
            name: body.label,
            look: sheet.look,
            style: sheet.style,
            maker: Some(sheet.maker),
            place: Some(row.place),
            stock: false,
            withdrawn: sheet.withdrawn,
        })
    }

    fn sheet(&self, theme: Id) -> Option<Sheet> {
        self.view.get(&sheet_key(theme))?.read_in_form().ok()
    }

    /// The sheet of a theme this act may change: its maker's act, an Admin's or the Owner's, at exactly the place the
    /// theme stands at, by whose Grants and sizes the change is judged.
    fn to_change(&self, id: Id) -> Result<Sheet, Refusal> {
        let theme = self.theme(id).ok_or_else(no_such_theme)?;
        if theme.stock {
            return Err(Refusal::new(
                words::IS_STOCK,
                "nobody changes a stock theme: register one of your own from it",
            ));
        }
        if theme.place != Some(self.cx.place) {
            return Err(Refusal::new(
                words::AT_ANOTHER_PLACE,
                "the theme stands at another place, which themes.read shows: call there",
            ));
        }
        if theme.maker != Some(self.cx.for_whom.id) && !self.dresses_the_place() {
            return Err(Refusal::new(
                words::NOT_YOURS,
                "a theme is changed by its maker, an Admin of its place and the Owner",
            ));
        }
        self.sheet(id).ok_or_else(no_such_theme)
    }

    /// Whether this is an Admin's act or the Owner's: of all roles only theirs dress a place for everybody. An act for
    /// somebody else is, when both are.
    fn dresses_the_place(&self) -> bool {
        let holds = |person| self.core.person_has_own_power(person, &verbs::PLACE_WEAR);
        [self.cx.actor, self.cx.for_whom]
            .iter()
            .all(|who| who.person_id().is_some_and(holds))
    }

    /// The layers of one list that are on, the lowest first. Two that were laid on top of one list on two machines
    /// have one rank, and lie in the order they were laid.
    fn layers(&self, place: &Place, person: Option<Id>) -> Vec<LayerRow> {
        let rows = self.view.scan(&kinds::LAYER, &list_prefix(place, person));
        let layers = rows.into_iter().filter_map(|(_, row)| {
            let layer: LayerRow = row.read_in_form().ok()?;
            layer.on.then_some((row.stamp.when, layer))
        });
        let mut layers: Vec<_> = layers.collect();
        layers.sort_by_key(|(when, layer)| (layer.rank, *when, layer.theme));
        layers.into_iter().map(|(_, layer)| layer).collect()
    }

    /// Refuses what is larger than its Setting: the sizes are the only limits of a theme.
    fn fits(
        &self,
        name: Option<&str>,
        look: Option<&Look>,
        style: Option<&str>,
    ) -> Result<(), Refusal> {
        let whole = |look: &Look| {
            let pairs = look.iter().map(|(key, value)| key.len() + value.len());
            pairs.sum::<usize>()
        };
        let sizes: [(Name, Option<usize>); 3] = [
            (keys::NAME_MAX_BYTES, name.map(str::len)),
            (keys::LOOK_MAX_BYTES, look.map(whole)),
            (keys::STYLE_MAX_BYTES, style.map(str::len)),
        ];
        let too_large = sizes.into_iter().find_map(|(key, size)| {
            let most = self.cx.settings.get(&key).and_then(Value::as_int)?;
            let size = i64::try_from(size?).unwrap_or(i64::MAX);
            let why = || format!("{size} bytes are given, and {key} is {most} at this place");
            (size > most).then(|| Refusal::new(words::TOO_LARGE, why()))
        });
        too_large.map_or(Ok(()), Err)
    }

    /// The theme's own row, with its name: put, or written again in place.
    fn put_name(&self, origin: Id, name: String) -> Result<(Id, Batch), Refusal> {
        let writing = self.writing();
        let source = match writing.writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            _ => Source::ToolOutput,
        };
        let new = NewEntity {
            origin: origin.to_stored().to_vec(),
            place: self.cx.place,
            label: name,
            fields: BTreeMap::new(),
            level: level::PRIVATE,
            document: None,
            source,
            written_from: Vec::new(),
        };
        let memory = self.core.memory();
        let (EntityId(theme), batch) =
            memory.put_entity(self.view, self.kind(&kinds::THEME), &writing, new)?;
        Ok((theme, batch))
    }

    fn writing(&self) -> WriteContext {
        let writer = self.core.memory().writer().unwrap_or(Writer {
            id: self.cx.actor.id,
            class: WriterClass::Outside,
        });
        WriteContext {
            writer,
            at: self.cx.at,
        }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        let mut kinds = self.kinds.iter();
        let kind = kinds.find(|kind| kind.name == *name);
        kind.expect("a kind of this pack")
    }

    /// A row of one of the pack's own tables, at the place of the act.
    fn draft<T: Serialize>(&self, key: RowKey, value: &T) -> Draft {
        let kind = key.table.clone();
        Draft::in_form(key, kind, self.cx.place, value).expect("ids, texts and numbers encode")
    }

    /// The same, written over the row the act read at its key and over no other act's.
    fn written<T: Serialize>(&self, key: RowKey, value: &T) -> Batch {
        let read = self.view.get(&key);
        let read = read.map_or(Expected::Absent, |row| Expected::Version(row.version()));
        Batch::new()
            .expect(key.clone(), read)
            .put(self.draft(key, value))
    }
}

/// Looks laid over each other, the lowest first: a key has the value of the top-most look that names it.
pub(crate) fn folded<'a>(looks: impl Iterator<Item = &'a Look>) -> Look {
    let mut whole = Look::new();
    for (key, value) in looks.flatten() {
        whole.insert(key.clone(), value.clone());
    }
    whole
}

fn no_such_theme() -> Refusal {
    Refusal::new(
        words::NO_SUCH_THEME,
        "no such theme stands at this place or at one that contains it",
    )
}

fn answer<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer {
        output: postcard::to_allocvec(output).expect("a form encodes: every field is plain data"),
        batch,
        ..Answer::default()
    }
}
