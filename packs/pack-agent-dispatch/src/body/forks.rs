//! Reference-only fork starts. The Gate proves the same anchor and selection independently.
use super::*;
use crate::fork_forms::{Entry, ForkArgs, ForkSeal, Patch};

#[derive(Serialize)]
enum Resolve<'a> {
    Select {
        own: VersionRef,
        kind: &'a str,
        template: Option<&'a str>,
        one_shot: Option<&'a Patch>,
    },
}

#[derive(Serialize, Deserialize)]
struct Resolved {
    kind: String,
    chain: Vec<VersionRef>,
    fields: Definition,
    entries: Vec<Entry>,
    delta: Option<Patch>,
    from_child: Option<Id>,
}

const TEMPLATE: Name = Name::new("tasks.fork_template");

fn choice<'a>(value: Option<&'a Value>, kind: &str) -> Option<&'a str> {
    let Value::Map(map) = value? else {
        return Some("");
    };
    Some(match map.get(kind)? {
        Value::Text(name) => name,
        _ => "",
    })
}

/// The template that stands for `kind`: the Setting's where it names one, an empty name ("own") too, else the dial's.
fn standing<'a>(
    setting: Option<&'a Value>,
    dial: Option<&'a Value>,
    kind: &str,
) -> Option<&'a str> {
    choice(setting, kind)
        .or_else(|| choice(dial, kind))
        .filter(|name| !name.is_empty())
}

fn template<'a>(
    args: &'a ForkArgs,
    named: bool,
    setting: Option<&'a Value>,
    fields: &'a Definition,
) -> Option<&'a str> {
    if args.one_shot.is_some() {
        return None;
    }
    if named || args.template.is_some() {
        return args.template.as_deref();
    }
    let dial = fields.dials.iter().find(|d| d.key == TEMPLATE);
    standing(setting, dial.map(|dial| &dial.value), &args.kind)
}

// Before agentdef publishes resolve, a plain fork has exactly the saved instructions block.
fn plain(kind: &str, seen: &DefinitionSeen) -> Resolved {
    Resolved {
        kind: kind.to_owned(),
        chain: vec![seen.made],
        fields: seen.fields.clone(),
        entries: vec![Entry {
            id: "instructions".into(),
            parent: None,
            key: "instructions".into(),
            labels: vec![],
            text: Some(seen.fields.instructions.clone()),
        }],
        delta: None,
        from_child: None,
    }
}

fn own(core: &dyn CoreCalls, view: &dyn View, asker: Id) -> Result<(VersionRef, Name), Refusal> {
    if let Some(run) = core.agent_run()
        && let Some(row) = view.get(&RowKey::by_id(kinds::CHILD, run.id))
    {
        let active: ChildRecord = row.read_in_form().map_err(|_| unavailable())?;
        if run.agent != asker || active.agent != asker || active.child != run.id {
            return Err(unavailable());
        }
        return Ok((
            VersionRef {
                definition: active.definition,
                version: active.resolved_version,
            },
            active.seat,
        ));
    }
    let seat: SeatOf = call_read(
        core,
        &outside::AGENTDEF_SEAT_OF,
        &SeatOfArgs { agent: asker },
        "agentdef.seat_of",
    )?;
    if seat.retired || !seat.on {
        return Err(unavailable());
    }
    Ok((
        VersionRef {
            definition: seat.definition,
            version: seat.version,
        },
        seat.seat,
    ))
}

fn unavailable() -> Refusal {
    Refusal::new(
        words::NO_SUCH_AGENT,
        "the caller's admitted start is not available here",
    )
}

fn select(
    cx: &ActContext,
    core: &dyn CoreCalls,
    named: bool,
    fork: &ForkArgs,
    seen: &DefinitionSeen,
) -> Result<Resolved, Refusal> {
    let mut template = template(fork, named, cx.settings.get(&TEMPLATE), &seen.fields);
    let ask = |template| -> Result<Option<Resolved>, Refusal> {
        let req = Resolve::Select {
            own: seen.made,
            kind: &fork.kind,
            template,
            one_shot: fork.one_shot.as_ref(),
        };
        call_read(core, &outside::AGENTDEF_RESOLVE, &req, "agentdef.resolve")
    };
    let mut result = ask(template);
    // A standing choice names a definition the caller never asked for: where nobody saved one under that name, it
    // stops no spawn, and the caller's own is started.
    if fork.template.is_none()
        && template.is_some()
        && matches!(&result, Err(why) if why.word == outside::AGENTDEF_NO_SUCH_DEFINITION)
    {
        template = None;
        result = ask(template);
    }
    let selected = match result {
        Err(why)
            if why.word.as_str() == "gate.no_such_verb"
                && template.is_none()
                && fork.one_shot.is_none() =>
        {
            plain(&fork.kind, seen)
        }
        other => other?.ok_or_else(unavailable)?,
    };
    if selected.kind != fork.kind || selected.chain.is_empty() {
        return Err(unavailable());
    }
    if selected.fields.bound.propose_only {
        return Err(Refusal::new(
            words::NOT_BUILT,
            "propose-only definition bounds are not supported in dispatch yet",
        ));
    }
    Ok(selected)
}

pub(super) fn launch(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    anchor: Option<(Id, Option<u32>)>,
    fork: ForkArgs,
    request: ContentHash,
) -> Result<Answer, Refusal> {
    let child = child_id(&cx.actor.id, &fork.id.unwrap_or(cx.act));
    let key = RowKey::by_id(kinds::CHILD, child);
    // A replay consults no defaults and performs no new Select.
    if let Some(row) = view.get(&key) {
        let record: ChildRecord = row.read_in_form().map_err(|_| unavailable())?;
        if record.child != child
            || record.asker != cx.actor.id
            || record.place != cx.place
            || record.parent != core.agent_run().map(|r| r.id)
            || !record.fork.is_some_and(|seal| seal.request == request)
        {
            return Err(conflict());
        }
        return Ok(Answer {
            output: encode(&Spawned { child }),
            ..Answer::default()
        });
    }
    let (definition, version, inherited) = match anchor {
        Some((definition, version)) => (definition, version, None),
        None => {
            let (own, seat) = own(core, view, cx.actor.id)?;
            (own.definition, Some(own.version), Some(seat))
        }
    };
    let seen = read_definition(core, definition, version)?;
    let selected = select(cx, core, anchor.is_some(), &fork, &seen)?;
    let seal = ForkSeal {
        request,
        resolution: ContentHash::of(&encode(&selected)),
    };
    let args = SpawnArgs {
        definition,
        version,
        need: fork.need,
        prompt: fork.prompt,
        narrowing: fork.narrowing,
        id: fork.id,
    };
    let agent = resolve_admitted_agent(core, &args, &seen)?;
    let seat = match inherited {
        Some(seat) if agent == cx.actor.id => seat,
        Some(_) => return Err(unavailable()),
        None => resolve_seat(core, &args, &seen, agent)?,
    };
    enqueue(cx, view, core, args, seen, agent, seat, Some(seal))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Setting that is in conflict or cannot be read is handed on as an empty name. It says "own", so the dial has no
    /// say; only a kind the Setting does not name is the dial's.
    #[test]
    fn an_empty_standing_name_is_own_and_no_absence() {
        let map = |name: &str| Value::Map([("solo".to_owned(), Value::Text(name.into()))].into());
        let (own, dial) = (map(""), map("scribe"));
        assert_eq!(standing(Some(&own), Some(&dial), "solo"), None);
        assert_eq!(
            standing(Some(&map("critic")), Some(&dial), "solo"),
            Some("critic")
        );
        assert_eq!(standing(None, Some(&dial), "solo"), Some("scribe"));
        assert_eq!(standing(None, Some(&dial), "reviewer"), None);
    }
}
