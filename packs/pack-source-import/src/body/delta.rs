//! `import.folder.delta`: what a host's scan of a folder it watches found changed, landed as one run of the source.
//!
//! The host reads the folder; the vault never does. A delta names its files by their path INSIDE that folder and
//! hands the bytes of the ones that changed. Where the folder is on the machine is no word of it: an id that is a
//! path of the machine refuses the whole delta, and of an id the vault keeps its fingerprint alone (the item's
//! key), as of every source's.
//!
//! The delta is incremental: a file it does not name is left as it is. Nothing is retracted but what it names in
//! `deleted`, and nothing at all while its scan was not complete.

use super::adapters::{self, Gathered, Given, PATH_BYTES_CEILING};
use super::run::{self, Fed};
use super::{Act, item_id, refuse, takes_deltas};
use crate::forms::{FolderDelta, ItemState, LeftOutWhy};
use crate::normalized::sha256;
use crate::note_markdown::{frontmatter, split_frontmatter};
use crate::route::{self, Routed};
use crate::words;
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use std::collections::{BTreeMap, BTreeSet};

/// A ceiling in code on the files one delta names, and on the ids it names gone.
pub const DELTA_ITEMS_CEILING: usize = 1 << 16;

/// The kinds of file a folder delta reads as a page, by the end of its name.
const PAGES: [&str; 3] = ["md", "markdown", "txt"];

fn extension(own_id: &str) -> String {
    let name = route::file_name(own_id);
    name.rfind('.')
        .map_or("", |at| &name[at + 1..])
        .to_ascii_lowercase()
}

pub(super) fn folder_delta(act: &Act, args: FolderDelta) -> Result<Answer, Refusal> {
    let (place, source) = run::attached(act, args.source)?;
    if !takes_deltas(&source.adapter) {
        return refuse(
            words::NOT_A_FOLDER_SOURCE,
            "a folder delta feeds a source attached as a folder a host watches (`FolderDelta`)",
        );
    }
    act.theirs(source.by, "the source")?;
    if args.items.len() > DELTA_ITEMS_CEILING || args.deleted.len() > DELTA_ITEMS_CEILING {
        return refuse(
            words::OVER_CEILING,
            format!("one delta names at most {DELTA_ITEMS_CEILING} files and as many gone"),
        );
    }
    for id in args.items.iter().map(|item| &item.id).chain(&args.deleted) {
        // The id is never said back: what is refused here may be a path of the machine.
        if let Some(why) = route::not_a_relative_id(id) {
            return refuse(
                words::HOST_PATH,
                format!(
                    "an id of the delta is no path inside its folder: {why}. Nothing of the delta is read"
                ),
            );
        }
        if id.len() > PATH_BYTES_CEILING {
            return refuse(
                words::OVER_CEILING,
                format!("an id of a delta has at most {PATH_BYTES_CEILING} bytes"),
            );
        }
    }
    let at = &act.at(place);
    let ledger = at.ledger(args.source);
    let set = at.route_of(&source).unwrap_or_default();
    let (note_bytes, title_bytes) = (at.bound("note_bytes"), at.bound("title_bytes"));

    // The rolling drafts of one family are one item: of the ones a delta names, the highest number is read.
    let mut top: BTreeMap<String, u32> = BTreeMap::new();
    for item in &args.items {
        if let Some((family, number)) = route::draft_of(&set.drafts, &item.id) {
            let highest = top.entry(family).or_insert(number);
            *highest = (*highest).max(number);
        }
    }
    // The drafts named gone, by their family: where the one that stands is among them, a lower draft the delta gives
    // takes its place (and the page is retracted only where the delta gives none). All of them are kept: the one that
    // stands need not be the last named, nor the highest (a higher one may have been left out).
    let gone_drafts: BTreeSet<(String, u32)> = args
        .deleted
        .iter()
        .filter_map(|id| route::draft_of(&set.drafts, id))
        .collect();
    let mut gathered = Gathered {
        complete: args.complete,
        ..Gathered::default()
    };
    let (mut unchanged, mut fallen) = (BTreeMap::new(), BTreeMap::new());
    let nothing = sha256(b"");
    for (ordinal, item) in args.items.into_iter().enumerate() {
        let this = ordinal as u32;
        let (own_id, number) = match route::draft_of(&set.drafts, &item.id) {
            Some((family, number)) if top.get(&family) != Some(&number) => continue,
            Some((family, number)) => (family, Some(number)),
            None => (item.id.clone(), None),
        };
        let id = item_id(args.source, &own_id);
        let standing = ledger.get(&id).and_then(|row| row.draft);
        let falls = args.complete
            && number.is_some()
            && number < standing
            && standing.is_some_and(|standing| gone_drafts.contains(&(own_id.clone(), standing)));
        if item.bytes.is_empty() {
            // Named and not sent: the host holds it unchanged since the delta that landed this hash. Where the
            // vault does not hold that, the file is left out and the host sends it whole.
            let held = ledger.get(&id).is_some_and(|row| {
                at.landed(row.document).is_none_or(|landed| {
                    row.state == ItemState::Landed
                        && (landed.sha256 == Some(item.sha256)
                            || (number.is_some() && number < row.draft && !falls))
                })
            });
            if held {
                // The words of the draft that is gone, under a lower number: that one stands now.
                if let Some(number) = number.filter(|_| falls) {
                    fallen.insert(id, (this, number));
                }
                unchanged.insert(id, this);
            } else {
                let why = if item.sha256 == nothing {
                    LeftOutWhy::Empty
                } else {
                    LeftOutWhy::NotRead
                };
                gathered.left_out.push((own_id, this, why));
            }
            continue;
        }
        let kind = extension(&item.id);
        let json = set.wrap_json && kind == "json";
        let why = if sha256(&item.bytes) != item.sha256 {
            // The bytes are not the ones the host's scan hashed: nothing is landed under its name for them.
            Some(LeftOutWhy::Unreadable)
        } else if item.bytes.len() > note_bytes {
            Some(LeftOutWhy::PastBound)
        } else if !json && !PAGES.contains(&kind.as_str()) {
            Some(LeftOutWhy::NotRead)
        } else {
            None
        };
        if let Some(why) = why {
            gathered.left_out.push((own_id, this, why));
            continue;
        }
        // As the mirrors read a file: a byte that is no UTF-8 is replaced, and the original bytes are kept whole.
        let raw = String::from_utf8_lossy(&item.bytes);
        if raw.trim().is_empty() {
            gathered.left_out.push((own_id, this, LeftOutWhy::Empty));
            continue;
        }
        let (yaml, body) = if json {
            (None, raw.as_ref())
        } else {
            split_frontmatter(&raw)
        };
        let front = yaml.and_then(frontmatter);
        let stated = front
            .as_ref()
            .and_then(|front| front.title.clone())
            .filter(|title| !title.trim().is_empty());
        let title = stated.unwrap_or_else(|| set.title(&item.id, body));
        let short = |text: &String| text.len() <= PATH_BYTES_CEILING;
        let (stated_type, mut tags, project) = front.map_or_else(Default::default, |front| {
            (
                front.label.filter(short),
                front.tags,
                front.project.filter(short),
            )
        });
        tags.extend(item.tags.iter().cloned());
        // A rolling draft is routed by its own name, never by its family's.
        let routed = set.route(&Routed {
            own_id: &item.id,
            text: &raw,
            stated_type: stated_type.as_deref(),
            tags: &tags,
        });
        let wikilinks = if kind == "md" || kind == "markdown" {
            adapters::note_links(body)
        } else {
            Vec::new()
        };
        let text = if json {
            route::json_page(&item.id, &raw)
        } else {
            raw.into_owned()
        };
        gathered.items.push(Given {
            note_type: routed.kind.or(stated_type),
            wikilinks,
            tags: routed.tags,
            project: if set.front_project {
                project.or(routed.project)
            } else {
                routed.project
            },
            sha256: Some(item.sha256),
            draft: number,
            draft_falls: falls,
            no_chunks: routed.no_chunks,
            routed: true,
            ..Given::document(
                own_id,
                this,
                adapters::cut(&title, title_bytes),
                text,
                item.bytes,
            )
        });
    }
    // A draft that is gone takes its family with it only when it is the one that stands.
    let mut gone = BTreeSet::new();
    for id in &args.deleted {
        match route::draft_of(&set.drafts, id) {
            Some((family, number)) => {
                let item = item_id(args.source, &family);
                if ledger
                    .get(&item)
                    .is_some_and(|row| row.draft == Some(number))
                {
                    gone.insert(item);
                }
            }
            None => {
                gone.insert(item_id(args.source, id));
            }
        }
    }
    run::run_fed(
        act,
        args.source,
        Fed {
            gathered,
            unchanged,
            fallen,
            gone,
        },
    )
}
