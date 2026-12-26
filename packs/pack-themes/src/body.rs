//! The compiled body: one entry for each verb. A write changes one theme, one layer, one avatar or one pick and
//! nothing beside it, and what a caller sees is laid together from the rows whenever it is read.

use crate::forms::{
    AvatarAddArgs, AvatarPickArgs, AvatarRef, AvatarSeen, CanServe, DraftArgs, Face, FaceSeen,
    Layer, Look, Nothing, PaintArgs, Painted, RegisterArgs, ReviseArgs, ThemeList, ThemeRef,
    ThemeSeen, Worn, WornFace,
};
use crate::model_calls::{
    ArtifactBytesRead, ArtifactReadAsked, ArtifactUpload, ArtifactUploaded, draft_reply_schema,
    draft_request_json, extract_painted_image, normalized_image_media_type, paint_prompt_parts,
    painted_file_name, parse_bind, parse_draft_reply,
};
use crate::rows::{
    AvatarRow, LayerRow, PickRow, Sheet, avatar_id, avatar_key, containing, layer_key, list_prefix,
    narrowness, pick_key, sheet_key, theme_key,
};
use crate::{declaration, keys, kinds, stock, theirs, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass, read_entity,
};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, View, subject_of_key};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HeldAct, HookOutcome,
    HookPoint, InnerCall, Pin, read_input,
};
use forms_model_call::{
    Bind, BoundHead, CallAnswered, CallAsked, CallKind, Message, OffersAsked, OffersShown, Part,
    Role,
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
            n if *n == verbs::AVATAR_ADD => act.avatar_add(self.args(n, cx, input)?),
            n if *n == verbs::AVATAR_REMOVE => act.avatar_remove(self.args(n, cx, input)?),
            n if *n == verbs::AVATAR_PICK => act.avatar_pick(self.args(n, cx, input)?),
            n if *n == verbs::PAINT => act.paint(self.args(n, cx, input)?),
            n if *n == verbs::CAN_PAINT => {
                let Nothing {} = self.args(n, cx, input)?;
                act.can_serve(&keys::PAINT_BIND, CallKind::Image)
            }
            n if *n == verbs::DRAFT => act.draft_theme(self.args(n, cx, input)?),
            n if *n == verbs::CAN_DRAFT => {
                let Nothing {} = self.args(n, cx, input)?;
                act.can_serve(&keys::DRAFT_BIND, CallKind::Generate)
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

/// Stored avatar rows and picks scanned once for a read act, plus memoized picture-file checks.
struct CastCache {
    avatars: BTreeMap<Id, Vec<(Place, Moment, AvatarRow)>>,
    picks: BTreeMap<(Id, Place), Vec<PickRow>>,
    files: BTreeMap<(Id, u64), Option<Place>>,
}

impl CastCache {
    fn load(act: &Act<'_>, with_picks: bool) -> Self {
        let mut avatars: BTreeMap<Id, Vec<(Place, Moment, AvatarRow)>> = BTreeMap::new();
        for (_, row) in act.view.scan(&kinds::AVATAR, b"") {
            let Ok(parsed) = row.read_in_form::<AvatarRow>() else {
                continue;
            };
            if parsed.on {
                avatars
                    .entry(parsed.theme)
                    .or_default()
                    .push((row.place, row.stamp.when, parsed));
            }
        }
        let mut picks: BTreeMap<(Id, Place), Vec<PickRow>> = BTreeMap::new();
        if with_picks {
            for (_, row) in act.view.scan(&kinds::PICK, b"") {
                let Ok(parsed) = row.read_in_form::<PickRow>() else {
                    continue;
                };
                picks
                    .entry((parsed.theme, row.place))
                    .or_default()
                    .push(parsed);
            }
        }
        Self {
            avatars,
            picks,
            files: BTreeMap::new(),
        }
    }

    fn face_seen(&mut self, act: &Act<'_>, face: Face) -> Option<FaceSeen> {
        match face {
            Face::Number(n) => Some(FaceSeen::Number(n)),
            Face::File { file, version } => {
                let place = *self
                    .files
                    .entry((file, version))
                    .or_insert_with(|| act.core.artifact_file_place(file, version));
                place.map(|place| FaceSeen::File {
                    file,
                    version,
                    place,
                })
            }
        }
    }

    /// Readable avatars of `theme` (at `theme_place` for a registered theme, or at any place in
    /// `places` for a stock theme), ordered deterministically from oldest/widest to newest/narrowest.
    fn avatars_for(
        &mut self,
        act: &Act<'_>,
        theme: Id,
        theme_place: Option<Place>,
        places: &[Place],
    ) -> Vec<AvatarSeen> {
        let Some(entries) = self.avatars.get(&theme) else {
            return Vec::new();
        };
        let mut kept: Vec<(Place, Moment, AvatarRow)> = entries
            .iter()
            .filter(|(place, _, _)| match theme_place {
                Some(at) => *place == at,
                None => places.contains(place),
            })
            .cloned()
            .collect();
        kept.sort_by_key(|(place, when, row)| (narrowness(place), row.seq, *when, row.avatar));
        let mut seen = Vec::with_capacity(kept.len());
        for (_, _, row) in kept {
            if let Some(face) = self.face_seen(act, row.face) {
                seen.push(AvatarSeen {
                    avatar: row.avatar,
                    theme: row.theme,
                    who: row.who,
                    face,
                    label: row.label,
                });
            }
        }
        seen
    }

    /// Per-person ordered pick candidates (narrowest place first) for `theme`.
    fn picks_for(
        &self,
        theme: Id,
        theme_place: Option<Place>,
        places: &[Place],
    ) -> BTreeMap<Id, Vec<Id>> {
        let mut out: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
        let mut cleared: std::collections::BTreeSet<Id> = std::collections::BTreeSet::new();
        let search_places: Vec<Place> = match theme_place {
            Some(at) => vec![at],
            None => places.iter().rev().copied().collect(),
        };
        for place in search_places {
            let Some(rows) = self.picks.get(&(theme, place)) else {
                continue;
            };
            for pick in rows {
                if cleared.contains(&pick.who) {
                    continue;
                }
                match pick.avatar {
                    Some(avatar) => out.entry(pick.who).or_default().push(avatar),
                    None => {
                        cleared.insert(pick.who);
                    }
                }
            }
        }
        out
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
        let mut cast = CastCache::load(self, false);
        let sheets = self.view.scan(&kinds::SHEET, b"").into_iter();
        let found = sheets
            .filter(|(_, row)| places.contains(&row.place))
            .filter_map(|(key, _)| self.theme_with_cast(subject_of_key(&key)?, &places, &mut cast));
        let mut found: Vec<ThemeSeen> = found.collect();
        let width = |place: Option<Place>| places.iter().position(|of| Some(*of) == place);
        found.sort_by_cached_key(|theme| (width(theme.place), theme.name.clone(), theme.theme));
        let (withdrawn, registered): (Vec<_>, Vec<_>) =
            found.into_iter().partition(|theme| theme.withdrawn);
        let stock_themes = stock::all().map(|mut theme| {
            theme.avatars = cast.avatars_for(self, theme.theme, None, &places);
            theme
        });
        let themes = stock_themes.chain(registered).collect();
        answer(&ThemeList { themes, withdrawn }, Batch::new())
    }

    /// Whoever may read the theme's place reads the theme and its readable avatars, from whichever place they ask.
    fn read(&self, about: ThemeRef) -> Result<Answer, Refusal> {
        let places = containing(&self.cx.place);
        let mut cast = CastCache::load(self, false);
        let theme = self
            .theme_with_cast(about.theme, &places, &mut cast)
            .ok_or_else(no_such_theme)?;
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
            .theme_meta(about.theme)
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
        let mut cast = CastCache::load(self, true);
        let mut default = stock::DEFAULT.seen();
        default.avatars = cast.avatars_for(self, default.theme, None, &places);
        let mut layers = vec![Layer {
            theme: default,
            place: None,
            person: None,
        }];
        for person in [None, Some(self.cx.for_whom.id)] {
            for place in &places {
                let list = self.layers(place, person).into_iter();
                let shown = list
                    .filter_map(|layer| self.theme_with_cast(layer.theme, &places, &mut cast))
                    .filter(|theme| !theme.withdrawn);
                layers.extend(shown.map(|theme| Layer {
                    theme,
                    place: Some(*place),
                    person,
                }));
            }
        }
        let look = folded(layers.iter().map(|layer| &layer.theme.look));
        let layer_picks: Vec<BTreeMap<Id, Vec<Id>>> = layers
            .iter()
            .map(|layer| cast.picks_for(layer.theme.theme, layer.theme.place, &places))
            .collect();
        let layer_casts: Vec<LayerCast<'_>> = layers
            .iter()
            .zip(&layer_picks)
            .map(|(layer, picks)| LayerCast {
                avatars: &layer.theme.avatars,
                picks,
            })
            .collect();
        let (faces, spares) = resolve_cast(&layer_casts);
        answer(
            &Worn {
                layers,
                look,
                faces,
                spares,
            },
            Batch::new(),
        )
    }

    /// Shared validation for `themes.avatar.add` and `themes.paint`: theme existence, place,
    /// label size, person existence, and row 2's permission rule of who may add for `who`.
    fn validate_avatar_add(
        &self,
        theme_id: Id,
        who: Option<Id>,
        label: &str,
    ) -> Result<ThemeSeen, Refusal> {
        let theme = self.theme_meta(theme_id).ok_or_else(no_such_theme)?;
        if let Some(place) = theme.place
            && place != self.cx.place
        {
            return Err(at_another_place());
        }
        self.fits_label(label)?;
        match who {
            Some(target) => {
                if !self.core.person_is_in(target) {
                    return Err(no_such_person());
                }
                if !self.acts_for_person(target) && !self.manages_theme(&theme) {
                    return Err(not_yours(concat!(
                        "an avatar for another person is added by that person, ",
                        "the person behind an agent, the theme's maker, an Admin or the Owner"
                    )));
                }
            }
            None => {
                if !self.manages_theme(&theme) {
                    return Err(not_yours(concat!(
                        "a spare figure is added by the theme's maker, ",
                        "an Admin of its place or the Owner"
                    )));
                }
            }
        }
        Ok(theme)
    }

    /// Writes a new `themes.avatar` row for `who` in `theme`, returning its id and batch.
    fn put_avatar_row(
        &self,
        theme: &ThemeSeen,
        who: Option<Id>,
        face: Face,
        label: String,
    ) -> Result<(Id, Batch), Refusal> {
        let next_seq = self
            .view
            .scan(&kinds::AVATAR, b"")
            .into_iter()
            .filter(|(_, row)| row.place == self.cx.place)
            .filter_map(|(_, row)| row.read_in_form::<AvatarRow>().ok())
            .filter(|row| row.theme == theme.theme)
            .map(|row| row.seq)
            .max()
            .map_or(0, |top| top.saturating_add(1));
        let avatar = avatar_id(self.cx.act);
        let row = AvatarRow {
            avatar,
            theme: theme.theme,
            who,
            face,
            label,
            seq: next_seq,
            on: true,
        };
        let key = avatar_key(who, theme.theme, avatar);
        // Name the registered theme as source so erasing the theme erases its avatars. A picture
        // file is never named as a source or pinned, so erasing the file is never held back and a
        // held picture never narrows who reads any row here.
        let source = (!theme.stock).then(|| theme_key(theme.theme));
        let batch = self.core.memory().put_table_row(
            self.view,
            self.kind(&kinds::AVATAR),
            &self.writing(),
            self.draft(key, &row),
            source.as_slice(),
        )?;
        Ok((avatar, batch))
    }

    /// `themes.avatar.add`: adds an avatar for a person of the vault, or a spare figure
    /// (`who: None`), to a registered or stock theme.
    fn avatar_add(&self, args: AvatarAddArgs) -> Result<Answer, Refusal> {
        let theme = self.validate_avatar_add(args.theme, args.who, &args.label)?;
        if let Face::File { file, version } = args.face {
            self.core
                .expect_picture_file(file, version, no_such_picture())?;
        }
        let (avatar, batch) = self.put_avatar_row(&theme, args.who, args.face, args.label)?;
        Ok(answer(&AvatarRef { avatar }, batch))
    }

    /// `themes.can_paint` and `themes.can_draft`: reads `model.offers` for the pack's bound role
    /// or purpose and call kind, sending nothing outside and writing nothing.
    fn can_serve(&self, bind_key: &Name, kind: CallKind) -> Result<Answer, Refusal> {
        let bind = self.bind_setting(bind_key)?;
        let asked = OffersAsked { bind, kind };
        match self.core.call_verb(&theirs::MODEL_OFFERS, &framed(&asked)) {
            InnerCall::Done(bytes) => {
                let (shown, _) =
                    postcard::take_from_bytes::<OffersShown>(&bytes).map_err(|_| {
                        Refusal::new(
                            words::INPUT_UNREADABLE,
                            "the answer of model.offers did not read as OffersShown",
                        )
                    })?;
                let offers: Vec<String> = shown.able.into_iter().map(|o| o.offer).collect();
                let out = CanServe {
                    able: !offers.is_empty(),
                    offers,
                    unable: shown.unable,
                    word: None,
                    why: None,
                };
                Ok(answer(&out, Batch::new()))
            }
            InnerCall::Refused(refusal) if refusal.word == theirs::MODEL_NO_OFFER => {
                let out = CanServe {
                    able: false,
                    offers: Vec::new(),
                    unable: Vec::new(),
                    word: Some(refusal.word),
                    why: Some(refusal.why),
                };
                Ok(answer(&out, Batch::new()))
            }
            InnerCall::Refused(refusal) => Err(refusal),
            InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
            InnerCall::DoneNotAtHand(_) => Err(not_confirmed(
                "model.offers ran before and its answer is not at hand",
            )),
        }
    }

    /// `themes.paint`: paints one avatar picture through `model.image` as the caller, keeps the
    /// returned bytes as a vault file via `artifacts.upload`, and adds it as an avatar of `who`.
    fn paint(&self, args: PaintArgs) -> Result<Answer, Refusal> {
        let theme = self.validate_avatar_add(args.theme, args.who, &args.label)?;
        let bind = self.bind_setting(&keys::PAINT_BIND)?;
        if theme.style.trim().is_empty() && args.words.trim().is_empty() {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                "themes.paint requires non-empty style or words",
            ));
        }
        let reference = match self.read_reference_picture(args.from)? {
            Ok(reference) => reference,
            Err(held) => return Ok(Answer::waiting_on(held)),
        };
        let parts = paint_prompt_parts(&theme.style, &args.words, reference)?;
        let bound_at = match self.bind_for(&bind, CallKind::Image)? {
            Ok(at) => at,
            Err(held) => return Ok(Answer::waiting_on(held)),
        };
        let deadline = self.deadline_from(bound_at, &keys::PAINT_DEADLINE_SECS);
        let call = CallAsked {
            bind,
            messages: vec![Message {
                role: Role::User,
                parts,
            }],
            tools: Vec::new(),
            params: BTreeMap::new(),
            schema: None,
            deadline,
            nobody_waits: false,
            voice: None,
        };
        let raw_answer = match self.core.call_verb(&theirs::MODEL_IMAGE, &framed(&call)) {
            InnerCall::Done(bytes) => bytes,
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            InnerCall::DoneNotAtHand(_) => {
                return Err(not_confirmed(
                    "model.image ran before and its answer is not at hand",
                ));
            }
            InnerCall::Refused(refusal) => return Err(refusal),
        };
        let (answered, _) =
            postcard::take_from_bytes::<CallAnswered>(&raw_answer).map_err(|_| {
                Refusal::new(
                    words::PAINT_UNREADABLE,
                    "the answer of model.image did not read as CallAnswered",
                )
            })?;
        let (media_type, image_bytes) = extract_painted_image(&answered)?;
        let upload = ArtifactUpload {
            file: None,
            name: painted_file_name(&args.label, &media_type),
            media_type,
            bytes: image_bytes,
            fork_from: None,
            made_from: None,
        };
        let raw_upload = match self
            .core
            .call_verb(&theirs::ARTIFACTS_UPLOAD, &framed(&upload))
        {
            InnerCall::Done(bytes) => bytes,
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            InnerCall::DoneNotAtHand(_) => {
                return Err(not_confirmed(
                    "artifacts.upload ran before and its answer is not at hand",
                ));
            }
            InnerCall::Refused(refusal) => return Err(refusal),
        };
        let uploaded: ArtifactUploaded = postcard::from_bytes(&raw_upload).map_err(|_| {
            Refusal::new(
                words::PAINT_UNREADABLE,
                "the answer of artifacts.upload did not read as Uploaded",
            )
        })?;
        let face = Face::File {
            file: uploaded.file,
            version: uploaded.version,
        };
        let (avatar, batch) = self.put_avatar_row(&theme, args.who, face, args.label)?;
        let painted = Painted {
            avatar,
            face: FaceSeen::File {
                file: uploaded.file,
                version: uploaded.version,
                place: self.cx.place,
            },
            served: answered.served,
        };
        Ok(answer(&painted, batch))
    }

    /// `themes.draft`: proposes `{name, look, style}` through `model.generate` as the caller.
    /// Writes no theme, list, or file; keeps only keys from the caller's handed `keys` list.
    fn draft_theme(&self, args: DraftArgs) -> Result<Answer, Refusal> {
        let from_theme = match args.from {
            Some(id) => Some(self.theme_meta(id).ok_or_else(no_such_theme)?),
            None => None,
        };
        let bind = self.bind_setting(&keys::DRAFT_BIND)?;
        let instruction = self.text_setting(&keys::DRAFT_INSTRUCTION)?;
        let from_parts = from_theme
            .as_ref()
            .map(|theme| (&theme.look, theme.style.as_str()));
        let user_text = draft_request_json(&args.words, &args.keys, from_parts);
        let bound_at = match self.bind_for(&bind, CallKind::Generate)? {
            Ok(at) => at,
            Err(held) => return Ok(Answer::waiting_on(held)),
        };
        let deadline = self.deadline_from(bound_at, &keys::DRAFT_DEADLINE_SECS);
        let call = CallAsked {
            bind,
            messages: vec![
                Message {
                    role: Role::System,
                    parts: vec![Part::Text {
                        text: instruction,
                        signature: None,
                    }],
                },
                Message {
                    role: Role::User,
                    parts: vec![Part::Text {
                        text: user_text,
                        signature: None,
                    }],
                },
            ],
            tools: Vec::new(),
            params: BTreeMap::new(),
            schema: Some(draft_reply_schema()),
            deadline,
            nobody_waits: false,
            voice: None,
        };
        let raw_answer = match self.core.call_verb(&theirs::MODEL_GENERATE, &framed(&call)) {
            InnerCall::Done(bytes) => bytes,
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            InnerCall::DoneNotAtHand(_) => {
                return Err(not_confirmed(
                    "model.generate ran before and its answer is not at hand",
                ));
            }
            InnerCall::Refused(refusal) if refusal.word == theirs::MODEL_SCHEMA_NOT_MET => {
                return Err(Refusal::new(
                    words::DRAFT_UNREADABLE,
                    format!(
                        "the text model's reply did not match the theme draft form ({})",
                        refusal.why
                    ),
                ));
            }
            InnerCall::Refused(refusal) => return Err(refusal),
        };
        let (answered, _) =
            postcard::take_from_bytes::<CallAnswered>(&raw_answer).map_err(|_| {
                Refusal::new(
                    words::DRAFT_UNREADABLE,
                    "the answer of model.generate did not read as CallAnswered",
                )
            })?;
        let draft = parse_draft_reply(&answered, &args.keys)?;
        Ok(answer(&draft, Batch::new()))
    }

    /// Reads the reference picture bytes when `from` names a readable picture file; refuses
    /// unreadable, absent, archived, or non-image files before anything is sent.
    fn read_reference_picture(
        &self,
        from: Option<Face>,
    ) -> Result<Result<Option<(String, Vec<u8>)>, HeldAct>, Refusal> {
        let Some(Face::File { file, version }) = from else {
            return Ok(Ok(None));
        };
        if self.core.artifact_file_place(file, version).is_none() {
            return Err(no_such_picture());
        }
        let read_req = ArtifactReadAsked {
            artifact: RowKey::by_id(TABLE_ENTITY, file),
            version: Some(version),
            from: 0,
            len: None,
        };
        let raw = match self
            .core
            .call_verb(&theirs::ARTIFACTS_READ, &framed(&read_req))
        {
            InnerCall::Done(bytes) => bytes,
            InnerCall::Held(held) => return Ok(Err(held)),
            InnerCall::DoneNotAtHand(_) => {
                return Err(not_confirmed(
                    "artifacts.read ran before and its bytes are not at hand",
                ));
            }
            InnerCall::Refused(refusal)
                if refusal.word == theirs::ARTIFACTS_NO_SUCH_ARTIFACT
                    || refusal.word == theirs::ARTIFACTS_NO_SUCH_VERSION =>
            {
                return Err(no_such_picture());
            }
            InnerCall::Refused(refusal) => return Err(refusal),
        };
        let read: ArtifactBytesRead = postcard::from_bytes(&raw).map_err(|_| no_such_picture())?;
        if read.bytes.is_empty() || read.bytes.len() as u64 != read.total {
            return Err(no_such_picture());
        }
        let Some(mime) = normalized_image_media_type(&read.media_type) else {
            return Err(no_such_picture());
        };
        Ok(Ok(Some((mime, read.bytes))))
    }

    /// Calls `model.bind` once to pin the bind moment for deadline computation across held retries.
    fn bind_for(&self, bind: &Bind, kind: CallKind) -> Result<Result<Moment, HeldAct>, Refusal> {
        let asked = OffersAsked {
            bind: bind.clone(),
            kind,
        };
        match self.core.call_verb(&theirs::MODEL_BIND, &framed(&asked)) {
            InnerCall::Done(bytes) => {
                let (bound, _) = postcard::take_from_bytes::<BoundHead>(&bytes).map_err(|_| {
                    Refusal::new(
                        words::INPUT_UNREADABLE,
                        "the answer of model.bind did not read as BoundHead",
                    )
                })?;
                Ok(Ok(bound.at))
            }
            InnerCall::Held(held) => Ok(Err(held)),
            InnerCall::DoneNotAtHand(_) => Err(not_confirmed(
                "model.bind ran before and its answer is not at hand",
            )),
            InnerCall::Refused(refusal) => Err(refusal),
        }
    }

    fn bind_setting(&self, key: &Name) -> Result<Bind, Refusal> {
        let raw = match self.cx.settings.get(key) {
            Some(Value::Text(text)) => text.as_str(),
            Some(Value::Name(name)) => name.as_str(),
            _ => "",
        };
        parse_bind(raw)
    }

    fn text_setting(&self, key: &Name) -> Result<String, Refusal> {
        match self.cx.settings.get(key) {
            Some(Value::Text(text)) => Ok(text.clone()),
            _ => Err(Refusal::new(
                words::INPUT_UNREADABLE,
                format!("Setting {key} is missing or not text"),
            )),
        }
    }

    fn deadline_from(&self, start: Moment, key: &Name) -> Option<Moment> {
        let secs = self.cx.settings.get(key).and_then(Value::as_int)?;
        let ms = u64::try_from(secs.max(0)).unwrap_or(0).saturating_mul(1000);
        Some(Moment(start.0.saturating_add(ms)))
    }

    /// `themes.avatar.remove`: removes a standing avatar. A person can always remove an avatar of
    /// itself that another added; the theme's maker, an Admin or the Owner may also remove avatars
    /// (and spares) in the theme.
    fn avatar_remove(&self, about: AvatarRef) -> Result<Answer, Refusal> {
        let found = self
            .view
            .scan(&kinds::AVATAR, b"")
            .into_iter()
            .find_map(|(k, row)| {
                let parsed: AvatarRow = row.read_in_form().ok()?;
                (parsed.on && parsed.avatar == about.avatar).then_some((
                    RowKey::new(kinds::AVATAR, k),
                    row.place,
                    parsed,
                ))
            });
        let Some((key, place, avatar)) = found else {
            return Err(no_such_avatar());
        };
        if place != self.cx.place {
            return Err(at_another_place());
        }
        let theme = self.theme_meta(avatar.theme).ok_or_else(no_such_theme)?;
        match avatar.who {
            Some(target) => {
                if !self.acts_for_person(target) && !self.manages_theme(&theme) {
                    return Err(not_yours(
                        "an avatar is removed by the person it is for, the person behind an agent, the theme's maker, an Admin or the Owner",
                    ));
                }
            }
            None => {
                if !self.manages_theme(&theme) {
                    return Err(not_yours(
                        "a spare figure is removed by the theme's maker, an Admin of its place or the Owner",
                    ));
                }
            }
        }
        let removed = AvatarRow {
            on: false,
            face: Face::Number(0),
            label: String::new(),
            ..avatar
        };
        let batch = self.written(key, &removed);
        Ok(answer(&about, batch))
    }

    /// `themes.avatar.pick`: picks which of `who`'s avatars in `theme` shows (or `None` to clear).
    /// Only the person itself, the person behind a bound companion agent, or a Grant acting for them.
    fn avatar_pick(&self, args: AvatarPickArgs) -> Result<Answer, Refusal> {
        let theme = self.theme_meta(args.theme).ok_or_else(no_such_theme)?;
        if let Some(place) = theme.place
            && place != self.cx.place
        {
            return Err(at_another_place());
        }
        if !self.core.person_is_in(args.who) {
            return Err(no_such_person());
        }
        if !self.acts_for_person(args.who) {
            return Err(not_yours(
                "a person's avatar is picked by that person, the person behind a bound agent, or a Grant for them",
            ));
        }
        if let Some(picked) = args.avatar {
            let places = containing(&self.cx.place);
            let key = avatar_key(Some(args.who), args.theme, picked);
            let avatar = self
                .view
                .get(&key)
                .filter(|row| match theme.place {
                    Some(at) => row.place == at,
                    None => places.contains(&row.place),
                })
                .and_then(|row| row.read_in_form::<AvatarRow>().ok())
                .filter(|row| {
                    row.on
                        && row.theme == args.theme
                        && row.avatar == picked
                        && row.who == Some(args.who)
                })
                .ok_or_else(no_such_avatar)?;
            if let Face::File { file, version } = avatar.face {
                self.core
                    .expect_picture_file(file, version, no_such_avatar())?;
            }
        }
        let key = pick_key(args.who, &self.cx.place, args.theme);
        let expected = self
            .view
            .get(&key)
            .map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let pick = PickRow {
            theme: args.theme,
            who: args.who,
            avatar: args.avatar,
        };
        let source = (!theme.stock).then(|| theme_key(args.theme));
        let batch = self
            .core
            .memory()
            .put_table_row(
                self.view,
                self.kind(&kinds::PICK),
                &self.writing(),
                self.draft(key.clone(), &pick),
                source.as_slice(),
            )?
            .expect(key, expected);
        Ok(answer(&args, batch))
    }

    /// The theme `id` with its metadata alone (empty `avatars`), when it is stock or the act's view shows it.
    fn theme_meta(&self, id: Id) -> Option<ThemeSeen> {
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
            avatars: Vec::new(),
        })
    }

    /// The theme `id` whole, with its readable avatars attached.
    fn theme_with_cast(&self, id: Id, places: &[Place], cast: &mut CastCache) -> Option<ThemeSeen> {
        let mut theme = self.theme_meta(id)?;
        theme.avatars = cast.avatars_for(self, theme.theme, theme.place, places);
        Some(theme)
    }

    fn sheet(&self, theme: Id) -> Option<Sheet> {
        self.view.get(&sheet_key(theme))?.read_in_form().ok()
    }

    /// The sheet of a theme this act may change: its maker's act, an Admin's or the Owner's, at exactly the place the
    /// theme stands at, by whose Grants and sizes the change is judged.
    fn to_change(&self, id: Id) -> Result<Sheet, Refusal> {
        let theme = self.theme_meta(id).ok_or_else(no_such_theme)?;
        if theme.stock {
            return Err(Refusal::new(
                words::IS_STOCK,
                "nobody changes a stock theme: register one of your own from it",
            ));
        }
        if theme.place != Some(self.cx.place) {
            return Err(at_another_place());
        }
        if !self.manages_theme(&theme) {
            return Err(not_yours(
                "a theme is changed by its maker, an Admin of its place and the Owner",
            ));
        }
        self.sheet(id).ok_or_else(no_such_theme)
    }

    /// True when this act acts for `target` itself (including via a Grant carrying `for_whom`), or
    /// for the person behind a bound companion agent `target` (using the narrower yes/no helper so
    /// the pack never learns who stands behind another person's agent).
    fn acts_for_person(&self, target: Id) -> bool {
        self.cx.for_whom.person_id() == Some(target) || self.core.is_companion_of_for_whom(target)
    }

    /// True when this act is the theme's maker, an Admin of its place, or the Owner.
    fn manages_theme(&self, theme: &ThemeSeen) -> bool {
        let is_maker = theme
            .maker
            .is_some_and(|maker| self.cx.for_whom.person_id() == Some(maker));
        is_maker || self.dresses_the_place()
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

    fn fits_label(&self, label: &str) -> Result<(), Refusal> {
        if let Some(most) = self
            .cx
            .settings
            .get(&keys::LABEL_MAX_BYTES)
            .and_then(Value::as_int)
        {
            let size = i64::try_from(label.len()).unwrap_or(i64::MAX);
            if size > most {
                return Err(Refusal::new(
                    words::TOO_LARGE,
                    format!(
                        "{size} bytes are given, and {} is {most} at this place",
                        keys::LABEL_MAX_BYTES
                    ),
                ));
            }
        }
        Ok(())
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

/// One layer's readable avatars (addition order: oldest first) and per-person pick candidates
/// (most preferred pick first).
pub(crate) struct LayerCast<'a> {
    pub avatars: &'a [AvatarSeen],
    pub picks: &'a BTreeMap<Id, Vec<Id>>,
}

/// Resolves `(faces, spares)` for `themes.worn` from the ordered layers (lowest first).
///
/// - For each person who has a readable avatar in any layer, chooses the shown avatar of the
///   top-most layer that has one for that person: the first picked avatar that stands and is
///   readable in that layer, else the last-added readable avatar for that person in that layer.
/// - For `spares`, chooses the readable spare figures (`who.is_none()`) of the top-most layer
///   that has any.
pub(crate) fn resolve_cast(layers: &[LayerCast<'_>]) -> (Vec<WornFace>, Vec<AvatarSeen>) {
    let mut by_person: BTreeMap<Id, WornFace> = BTreeMap::new();
    let mut spares: Vec<AvatarSeen> = Vec::new();
    for layer in layers.iter().rev() {
        if spares.is_empty() {
            spares.extend(
                layer
                    .avatars
                    .iter()
                    .filter(|avatar| avatar.who.is_none())
                    .cloned(),
            );
        }
        let mut in_layer: BTreeMap<Id, Vec<&AvatarSeen>> = BTreeMap::new();
        for avatar in layer.avatars {
            if let Some(who) = avatar.who
                && !by_person.contains_key(&who)
            {
                in_layer.entry(who).or_default().push(avatar);
            }
        }
        for (who, candidates) in in_layer {
            let picked = layer.picks.get(&who).and_then(|preferred| {
                preferred
                    .iter()
                    .find_map(|id| candidates.iter().copied().find(|a| a.avatar == *id))
            });
            let chosen = picked
                .or_else(|| candidates.last().copied())
                .expect("non-empty candidate list");
            by_person.insert(
                who,
                WornFace {
                    who,
                    avatar: chosen.avatar,
                    theme: chosen.theme,
                    face: chosen.face,
                    label: chosen.label.clone(),
                },
            );
        }
    }
    (by_person.into_values().collect(), spares)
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

fn no_such_avatar() -> Refusal {
    Refusal::new(
        words::NO_SUCH_AVATAR,
        "no such avatar stands in this theme for this person",
    )
}

fn no_such_person() -> Refusal {
    Refusal::new(
        words::NO_SUCH_PERSON,
        "no such active person stands in the vault",
    )
}

fn no_such_picture() -> Refusal {
    Refusal::new(
        words::NO_SUCH_PICTURE,
        "no such readable picture file version stands for this caller",
    )
}

fn at_another_place() -> Refusal {
    Refusal::new(
        words::AT_ANOTHER_PLACE,
        "the theme or avatar stands at another place, which themes.read shows: call there",
    )
}

fn not_yours(why: &str) -> Refusal {
    Refusal::new(words::NOT_YOURS, why)
}

fn not_confirmed(why: &str) -> Refusal {
    Refusal::new(words::NOT_CONFIRMED, why)
}

fn framed<T: Serialize>(args: &T) -> Vec<u8> {
    ActInput {
        args: postcard::to_allocvec(args).expect("a form encodes: every field is plain data"),
        ..ActInput::default()
    }
    .encode()
}

fn answer<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer {
        output: postcard::to_allocvec(output).expect("a form encodes: every field is plain data"),
        batch,
        ..Answer::default()
    }
}
