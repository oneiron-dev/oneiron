// SPDX-License-Identifier: Apache-2.0
//! `vocab_token_bytes` and the static byte trie of step B (rule page 4.4, with N3 of answer 29).
//!
//! The entry of a token is the exact raw bytes it adds to the decoded text in mid-sequence context: the bytes
//! of the text the package's own detokenizer gives for the token inside a run, never as the first token of a
//! sequence (N3 a). A byte-level piece keeps its raw bytes, also half of a multi-byte character (no U+FFFD).
//! Emptied entries (B3 as N3 b restates it): every id of the tokenizer's added-token array, special or not,
//! collected before the loader's dedup of contents; for a GGUF every token of type 3 (CONTROL) or 4
//! (USER_DEFINED). The chat-template-marker clause is withdrawn by N3 and not applied.
use super::params::ModeError;

const MODE_NAME: &str = super::MODE;
const NONE: u32 = u32::MAX;

/// What one token id is to the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum EntryKind {
    /// Its bytes are exact (possibly none).
    Exact = 0,
    /// Emptied by B3: an added token or a GGUF control or user-defined token. It adds nothing to the cursor.
    Emptied = 1,
    /// The detokenizer cannot give its mid-sequence bytes per token. Its entry is empty; committed, it puts
    /// the separator 0xFF into the cursor so that no window spans the bytes it stands for (B5's rule).
    Inexact = 2,
    /// No token has this id.
    Absent = 3,
}

/// The token-bytes table of one loaded model and its byte trie, built once and shared by its sessions.
pub struct Vocab {
    bytes: Vec<u8>,
    /// Entry `v` is `bytes[offsets[v] .. offsets[v + 1]]`.
    offsets: Vec<u32>,
    kinds: Vec<EntryKind>,
    emptied: Vec<u32>,
    inexact: Vec<u32>,
    trie: VocabByteTrie,
    source: String,
}

impl std::fmt::Debug for Vocab {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vocab").field("len", &self.len()).field("emptied", &self.emptied.len())
            .field("inexact", &self.inexact.len()).field("source", &self.source).finish()
    }
}

impl Vocab {
    /// Build the table of `len` ids. `emptied` (B3) are emptied without asking `entry`; for every other id
    /// `entry(id, out)` appends the token's exact mid-sequence bytes to `out` and says what the id is.
    pub fn build(
        len: usize, emptied: &[u32], source: &str,
        mut entry: impl FnMut(u32, &mut Vec<u8>) -> EntryKind,
    ) -> Result<Self, ModeError> {
        let n = u32::try_from(len).ok().filter(|&n| n < NONE)
            .ok_or_else(|| ModeError::unsupported(format!("{MODE_NAME}: a vocabulary of {len} tokens")))?;
        let mut kinds = vec![EntryKind::Exact; len];
        let mut emptied_ids = Vec::with_capacity(emptied.len());
        for &id in emptied {
            if (id as usize) < len {
                kinds[id as usize] = EntryKind::Emptied;
                emptied_ids.push(id);
            }
        }
        emptied_ids.sort_unstable();
        emptied_ids.dedup();
        let mut bytes = Vec::with_capacity(len * 8);
        let mut offsets = Vec::with_capacity(len + 1);
        let mut inexact = Vec::new();
        offsets.push(0);
        for id in 0..n {
            if kinds[id as usize] != EntryKind::Emptied {
                let start = bytes.len();
                let kind = entry(id, &mut bytes);
                if kind != EntryKind::Exact {
                    bytes.truncate(start);
                }
                if kind == EntryKind::Inexact {
                    inexact.push(id);
                }
                kinds[id as usize] = kind;
            }
            offsets.push(u32::try_from(bytes.len())
                .map_err(|_| ModeError::unsupported(format!("{MODE_NAME}: token bytes above 4 GiB")))?);
        }
        bytes.shrink_to_fit();
        let trie = VocabByteTrie::build(&bytes, &offsets);
        Ok(Self { bytes, offsets, kinds, emptied: emptied_ids, inexact, trie, source: source.to_owned() })
    }

    /// The table of entries given in id order: `Some(bytes)` exact, `None` inexact.
    pub fn from_entries<I, B>(entries: I, emptied: &[u32], source: &str) -> Result<Self, ModeError>
    where I: IntoIterator<Item = Option<B>>, B: AsRef<[u8]> {
        let entries: Vec<Option<B>> = entries.into_iter().collect();
        Self::build(entries.len(), emptied, source, |id, out| match &entries[id as usize] {
            Some(b) => { out.extend_from_slice(b.as_ref()); EntryKind::Exact }
            None => EntryKind::Inexact,
        })
    }

    /// The byte fixture codec (`tokenizer: "bytes"`): token id = byte, 256 tokens, none emptied.
    pub fn bytes_codec() -> Self {
        Self::build(256, &[], "bytes", |id, out| { out.push(id as u8); EntryKind::Exact })
            .expect("256 one-byte entries")
    }

    /// The table of the prompt's own tokenizer, the one that decodes the session's tokens. A codec that cannot
    /// give exact mid-sequence bytes refuses the mode ([`super::UNSUPPORTED_MODE`]).
    pub fn from_prompt(prompt: &crate::prompt::Prompt) -> Result<Self, ModeError> { prompt.exact_memory_vocab() }

    /// The table of a lean tokenizer (`tokenizer.json`, or the GGUF records through `Tokenizer::qwen35`).
    #[cfg(feature = "lean")]
    pub fn from_lean(tokenizer: &crate::lean::Tokenizer, source: &str) -> Result<Self, ModeError> {
        tokenizer.continuation_chain().map_err(|why| ModeError::unsupported(format!(
            "{MODE_NAME}: the tokenizer's decoder cannot give a token's bytes in mid-sequence context: {why}")))?;
        Self::build(tokenizer.vocab_len(), tokenizer.added_token_ids(), source,
            |id, out| tokenizer.continuation_bytes(id, out))
    }

    /// The table of a GGUF model's own tokenizer records. For a GGUF-only load the added-token array is the set
    /// of tokens of type 3 (CONTROL) or 4 (USER_DEFINED): that is how a converter writes the array, and the
    /// records carry no other list of it.
    #[cfg(feature = "qwen35")]
    pub fn from_gguf(model: &neon_decode_qwen35_gguf::Model) -> Result<Self, ModeError> {
        let tokenizer = crate::lean::Tokenizer::qwen35(model).map_err(|e| ModeError::unsupported(format!(
            "{MODE_NAME}: the GGUF tokenizer records do not load: {e}")))?;
        Self::from_lean(&tokenizer, "lean:gguf")
    }

    /// The number of ids of the table.
    pub fn len(&self) -> usize { self.kinds.len() }

    pub fn is_empty(&self) -> bool { self.kinds.is_empty() }

    /// `vocab_token_bytes[id]`: empty for an emptied, inexact or absent id and for an id outside the table.
    pub fn token_bytes(&self, id: u32) -> &[u8] {
        let i = id as usize;
        if i >= self.kinds.len() { return &[]; }
        &self.bytes[self.offsets[i] as usize..self.offsets[i + 1] as usize]
    }

    /// What the id is to the table; `Absent` outside it.
    pub fn kind(&self, id: u32) -> EntryKind { self.kinds.get(id as usize).copied().unwrap_or(EntryKind::Absent) }

    /// The ids emptied by B3, ascending.
    pub fn emptied_ids(&self) -> &[u32] { &self.emptied }

    /// The ids whose bytes the detokenizer cannot give per token, ascending (empty for every supported chain
    /// but a text operation that follows ByteFallback).
    pub fn inexact_ids(&self) -> &[u32] { &self.inexact }

    /// The codec the table was made from.
    pub fn source(&self) -> &str { &self.source }

    pub fn trie(&self) -> &VocabByteTrie { &self.trie }

    /// Step B: the longest ordinary token whose bytes are a prefix of `tail` (the smallest id among equal bytes).
    pub fn longest_prefix_token(&self, tail: &[u8]) -> Option<u32> { self.trie.longest_prefix_token(tail) }

    /// The ordinary token whose bytes are exactly `bytes` (the smallest id among equal bytes).
    pub fn token_with_bytes(&self, bytes: &[u8]) -> Option<u32> { self.trie.token_with_bytes(bytes) }
}

/// The raw bytes of a GPT-2 byte-level piece: each character is the byte the byte-level alphabet gives it; a
/// piece with a character outside the alphabet is its own UTF-8 as a whole (as the ByteLevel decoder does).
pub fn byte_level_bytes(piece: &str, out: &mut Vec<u8>) {
    let start = out.len();
    for c in piece.chars() {
        let b = match c as u32 {
            n @ (33..=126 | 161..=172 | 174..=255) => n as u8,
            n @ 256..=288 => (n - 256) as u8,
            n @ 289..=322 => (n - 289 + 127) as u8,
            323 => 173,
            _ => {
                out.truncate(start);
                out.extend_from_slice(piece.as_bytes());
                return;
            }
        };
        out.push(b);
    }
}

/// A static byte prefix trie over the non-empty entries of a [`Vocab`] (`VocabByteTrie` of the reference).
/// Nodes are numbered in depth-first order; the edges of a node are contiguous and sorted by byte.
#[derive(Clone, Debug)]
pub struct VocabByteTrie {
    /// The root's child per first byte.
    root: Box<[u32; 256]>,
    /// The edges of node `n` are `first_edge[n] .. first_edge[n + 1]`.
    first_edge: Vec<u32>,
    labels: Vec<u8>,
    targets: Vec<u32>,
    /// The token that ends at a node, the smallest id among equal bytes.
    token: Vec<u32>,
}

impl VocabByteTrie {
    fn build(bytes: &[u8], offsets: &[u32]) -> Self {
        let entry = |id: u32| &bytes[offsets[id as usize] as usize..offsets[id as usize + 1] as usize];
        let mut ids: Vec<u32> = (0..offsets.len().saturating_sub(1) as u32).filter(|&id| !entry(id).is_empty()).collect();
        ids.sort_unstable_by(|&a, &b| entry(a).cmp(entry(b)).then(a.cmp(&b)));
        let mut token = vec![NONE];
        let mut edges: Vec<(u32, u8, u32)> = Vec::new();
        let mut path: Vec<u32> = vec![0];
        let mut previous: &[u8] = &[];
        for id in ids {
            let key = entry(id);
            let common = previous.iter().zip(key).take_while(|(a, b)| a == b).count();
            path.truncate(common + 1);
            for &b in &key[common..] {
                let child = token.len() as u32;
                token.push(NONE);
                edges.push((path[path.len() - 1], b, child));
                path.push(child);
            }
            let node = path[key.len()] as usize;
            if token[node] == NONE {
                token[node] = id;
            }
            previous = key;
        }
        // The keys are sorted, so each node's edges were made in byte order; a stable counting sort by parent
        // makes them contiguous.
        let nodes = token.len();
        let mut first_edge = vec![0u32; nodes + 1];
        for &(parent, _, _) in &edges { first_edge[parent as usize + 1] += 1; }
        for n in 0..nodes { first_edge[n + 1] += first_edge[n]; }
        let mut fill = first_edge.clone();
        let mut labels = vec![0u8; edges.len()];
        let mut targets = vec![0u32; edges.len()];
        let mut root = Box::new([NONE; 256]);
        for &(parent, b, child) in &edges {
            let at = fill[parent as usize] as usize;
            fill[parent as usize] += 1;
            labels[at] = b;
            targets[at] = child;
            if parent == 0 { root[b as usize] = child; }
        }
        Self { root, first_edge, labels, targets, token }
    }

    fn child(&self, node: u32, b: u8) -> u32 {
        let (s, e) = (self.first_edge[node as usize] as usize, self.first_edge[node as usize + 1] as usize);
        let labels = &self.labels[s..e];
        let found = if labels.len() <= 16 {
            labels.iter().position(|&x| x == b)
        } else {
            labels.binary_search(&b).ok()
        };
        found.map_or(NONE, |i| self.targets[s + i])
    }

    /// The longest token whose bytes are a prefix of `tail`.
    pub fn longest_prefix_token(&self, tail: &[u8]) -> Option<u32> {
        let (&first, rest) = tail.split_first()?;
        let mut node = self.root[first as usize];
        if node == NONE { return None; }
        let mut best = self.token[node as usize];
        for &b in rest {
            node = self.child(node, b);
            if node == NONE { break; }
            let t = self.token[node as usize];
            if t != NONE { best = t; }
        }
        (best != NONE).then_some(best)
    }

    /// The token whose bytes are exactly `bytes`.
    pub fn token_with_bytes(&self, bytes: &[u8]) -> Option<u32> {
        let (&first, rest) = bytes.split_first()?;
        let mut node = self.root[first as usize];
        for &b in rest {
            if node == NONE { return None; }
            node = self.child(node, b);
        }
        if node == NONE { return None; }
        let t = self.token[node as usize];
        (t != NONE).then_some(t)
    }

    /// Nodes of the trie, the root included.
    pub fn nodes(&self) -> usize { self.token.len() }

    /// Bytes the trie holds in memory.
    pub fn heap_bytes(&self) -> usize {
        256 * 4 + self.first_edge.len() * 4 + self.labels.len() + self.targets.len() * 4 + self.token.len() * 4
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reference's map-of-maps trie, as a second implementation.
    fn reference_longest(entries: &[Option<Vec<u8>>], tail: &[u8]) -> Option<u32> {
        let mut best: Option<(usize, u32)> = None;
        for (id, e) in entries.iter().enumerate() {
            if let Some(e) = e.as_ref().filter(|e| !e.is_empty() && tail.starts_with(e)) {
                let better = match best { None => true, Some((len, _)) => e.len() > len };
                if better { best = Some((e.len(), id as u32)); }
            }
        }
        best.map(|(_, id)| id)
    }

    #[test]
    fn trie_matches_a_scan_and_keeps_the_smallest_id() {
        let entries: Vec<Option<Vec<u8>>> = [
            "a", "ab", "abc", "b", "ab", "", "abd", "\u{65e5}", "\u{65e5}\u{672c}", "z", "abcde",
        ].iter().map(|s| Some(s.as_bytes().to_vec())).chain([None, Some(vec![0xE6])]).collect();
        let v = Vocab::from_entries(entries.clone(), &[9], "test").unwrap();
        assert_eq!(v.kind(9), EntryKind::Emptied);
        assert_eq!(v.kind(11), EntryKind::Inexact);
        assert_eq!(v.kind(5), EntryKind::Exact);
        assert!(v.token_bytes(9).is_empty());
        assert_eq!(v.token_with_bytes(b"ab"), Some(1));
        assert_eq!(v.token_with_bytes(b"abcd"), None);
        let mut entries = entries;
        entries[9] = Some(Vec::new());
        for tail in [&b"abcdef"[..], b"abx", b"abdz", b"zz", b"q", b"", "\u{65e5}\u{672c}\u{8a9e}".as_bytes(),
                     &[0xE6, 0x97], b"abcde"] {
            assert_eq!(v.longest_prefix_token(tail), reference_longest(&entries, tail), "{tail:?}");
        }
    }
}
