//! A fold's read set, brought up to date and checked against the caller's live view.
//! Only a key survives loss of access. No manifest is a substitute for the next live check.

use core_pack_api::base::hex;
use core_pack_api::rows::store::RowKey;
use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseRecord {
    pub key: RowKey,
    pub version: u64,
    pub excerpt: String,
    pub compaction_count_since_change: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayChange {
    Updated {
        key: RowKey,
        from_version: u64,
        to_version: u64,
        new_excerpt: String,
    },
    Voided {
        key: RowKey,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveCheck {
    pub version: u64,
    pub excerpt: String,
    pub sealed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RebaseOptions {
    pub max_excerpt_bytes: usize,
    pub max_entries: usize,
}

impl Default for RebaseOptions {
    fn default() -> Self {
        Self {
            max_excerpt_bytes: 600,
            max_entries: 128,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupersededRef {
    pub key: RowKey,
    pub from_version: u64,
    pub to_version: u64,
    /// Only the first compaction may quote what the caller originally read.
    pub prior_excerpt: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RebaseManifest {
    /// The next read set in key order, counting this compaction.
    pub current_entries: Vec<BaseRecord>,
    pub superseded_entries: Vec<SupersededRef>,
    /// Neither a reason nor a version accompanies a voided key.
    pub voided_keys: Vec<RowKey>,
    pub capped: bool,
}

/// Borrow the original read and the latest value until access is known. An overlay
/// without a read supplies a version pointer but no prior text.
struct Merged<'a> {
    read: Option<&'a BaseRecord>,
    from_version: u64,
    version: u64,
    excerpt: &'a str,
}

fn merge<'a>(
    base: &'a [BaseRecord],
    overlays: &'a [OverlayChange],
) -> BTreeMap<&'a RowKey, Option<Merged<'a>>> {
    let mut rows = BTreeMap::new();
    for read in base {
        rows.insert(
            &read.key,
            Some(Merged {
                read: Some(read),
                from_version: read.version,
                version: read.version,
                excerpt: &read.excerpt,
            }),
        );
    }
    for change in overlays {
        match change {
            OverlayChange::Voided { key } => {
                // A later update may restore the key, but never the old read.
                rows.insert(key, None);
            }
            OverlayChange::Updated {
                key,
                from_version,
                to_version,
                new_excerpt,
            } => {
                let slot = rows.entry(key).or_default();
                *slot = Some(Merged {
                    read: slot.as_ref().and_then(|row| row.read),
                    from_version: *from_version,
                    version: *to_version,
                    excerpt: new_excerpt,
                });
            }
        }
    }
    rows
}

/// Overlays are chronological within each key. Check every survivor once, even past
/// the cap. Keep a correction and its current value together when space runs out.
pub fn build_rebase_manifest<F>(
    base: &[BaseRecord],
    overlays: &[OverlayChange],
    live_lookup: F,
    options: &RebaseOptions,
) -> RebaseManifest
where
    F: Fn(&RowKey) -> Option<LiveCheck>,
{
    let mut manifest = RebaseManifest::default();
    for (key, row) in merge(base, overlays) {
        let Some((row, live)) = row.and_then(|row| {
            let live = live_lookup(key)?;
            (!live.sealed).then_some((row, live))
        }) else {
            manifest.voided_keys.push(key.clone());
            continue;
        };
        if manifest.current_entries.len() == options.max_entries {
            manifest.capped = true;
            continue;
        }

        let (version, excerpt) = if live.version > row.version {
            (live.version, live.excerpt.as_str())
        } else {
            (row.version, row.excerpt)
        };
        let mut bounded = |text: &str| {
            let end = text.floor_char_boundary(options.max_excerpt_bytes);
            manifest.capped |= end < text.len();
            text[..end].to_owned()
        };
        let count = row
            .read
            .map_or(0, |read| read.compaction_count_since_change);
        manifest.current_entries.push(BaseRecord {
            key: key.clone(),
            version,
            excerpt: bounded(excerpt),
            compaction_count_since_change: count.saturating_add(1),
        });

        // Collapse intermediate updates into one pointer from the original read.
        let prior = row.read.filter(|read| read.version != version);
        let from_version = prior.map_or(row.from_version, |read| read.version);
        if from_version != version {
            manifest.superseded_entries.push(SupersededRef {
                key: key.clone(),
                from_version,
                to_version: version,
                prior_excerpt: prior
                    .filter(|_| count == 0)
                    .map(|read| bounded(&read.excerpt)),
            });
        }
    }
    manifest
}

fn reference(key: &RowKey) -> String {
    format!("{}:{}", key.table, hex::encode(&key.key))
}

/// One physical line, with markup escaped and runs of Markdown delimiters broken.
fn push_data(out: &mut String, excerpt: &str) {
    out.push_str(" <untrusted>");
    for c in excerpt.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '-' | '`' | '~' if out.ends_with(c) => write!(out, "&#{};", u32::from(c)).unwrap(),
            '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => out.push(' '),
            _ if c.is_control() => out.push(' '),
            _ => out.push(c),
        }
    }
    out.push_str("</untrusted>");
}

/// Each reference starts its own line. Only the renderer can open or close a data fence.
#[must_use]
pub fn render_rebase_manifest(manifest: &RebaseManifest) -> String {
    let mut out = format!("<rebase_manifest capped=\"{}\">\n", manifest.capped);
    for row in &manifest.current_entries {
        write!(out, "current {} v{}", reference(&row.key), row.version).unwrap();
        push_data(&mut out, &row.excerpt);
        out.push('\n');
    }
    for row in &manifest.superseded_entries {
        write!(
            out,
            "superseded {} {} -> {}",
            reference(&row.key),
            row.from_version,
            row.to_version
        )
        .unwrap();
        if let Some(prior) = &row.prior_excerpt {
            push_data(&mut out, prior);
        }
        out.push('\n');
    }
    for key in &manifest.voided_keys {
        writeln!(out, "voided {}", reference(key)).unwrap();
    }
    out.push_str("</rebase_manifest>");
    out
}
