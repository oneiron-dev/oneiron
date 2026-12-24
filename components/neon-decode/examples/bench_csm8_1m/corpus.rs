// SPDX-License-Identifier: Apache-2.0
//! The benchmark's corpus: a deterministic stream of turns of one scope, mixed like an assistant's vault
//! (English prose, Japanese, mixed English and Japanese, source code with indentation, logs, JSON, markdown
//! with dash rules, tool-call tags as plain text, footers that end many turns), with planted cues whose
//! ground truth the generator knows: rare unique ids with a known continuation, overwritten facts (one key,
//! an older and a newer value), normal cues and common ones.
//!
//! Everything comes from one SplitMix64 stream and integer arithmetic only, so a seed gives the same bytes
//! on every host. No byte is 0xFF (the text is UTF-8) and no turn is cut inside a character.

/// SplitMix64 (Steele, Lea, Flood 2014).
#[derive(Clone)]
pub struct SplitMix64(u64);

impl SplitMix64 {
    pub fn new(seed: u64) -> Self { Self(seed) }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `0..n` (`n > 0`), by the high half of a 128-bit product.
    pub fn below(&mut self, n: u64) -> u64 {
        ((u128::from(self.next()) * u128::from(n)) >> 64) as u64
    }

    pub fn range(&mut self, lo: u64, hi: u64) -> u64 { lo + self.below(hi - lo) }

    /// True with probability `per_mille / 1000`.
    pub fn chance(&mut self, per_mille: u64) -> bool { self.below(1000) < per_mille }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T { &items[self.below(items.len() as u64) as usize] }
}

/// Sampling by rank with weights `W / (rank + offset)` (a Zipf law of exponent 1), integers only.
pub struct Zipf {
    cumulative: Vec<u64>,
}

impl Zipf {
    pub fn new(n: usize, offset: u64) -> Self {
        let mut total = 0u64;
        let cumulative = (0..n as u64).map(|rank| {
            total += 1_000_000_000_000 / (rank + offset);
            total
        }).collect();
        Self { cumulative }
    }

    pub fn sample(&self, rng: &mut SplitMix64) -> usize {
        let target = rng.below(*self.cumulative.last().unwrap());
        self.cumulative.partition_point(|&c| c <= target)
    }
}

const ENGLISH_COMMON: &[&str] = &[
    "the", "of", "and", "to", "a", "in", "is", "that", "for", "it", "as", "with", "be", "on", "not", "this",
    "are", "by", "or", "at", "from", "an", "which", "can", "if", "you", "we", "have", "has", "was", "but",
    "all", "one", "will", "they", "more", "when", "there", "so", "each", "its", "than", "only", "into", "also",
    "any", "other", "then", "these", "two", "some", "may", "would", "should", "must", "what", "how", "new",
    "first", "after", "before", "where", "here", "every", "no", "out", "use", "used", "same", "like", "time",
    "number", "way", "part", "case", "point", "line", "end", "order", "set", "file", "value", "name", "list",
    "run", "make", "take", "give", "keep", "read", "write", "check", "change", "need", "find", "show", "call",
    "data", "test", "result", "error", "page", "index", "query", "cache", "memory", "model", "token", "turn",
    "request", "response", "server", "client", "worker", "segment", "anchor", "offset", "length", "bytes",
    "build", "commit", "branch", "version", "release", "config", "setting", "option", "default", "limit",
    "function", "method", "type", "field", "key", "table", "row", "column", "record", "stream", "frame",
    "user", "session", "message", "system", "process", "thread", "lock", "queue", "task", "job", "host",
    "path", "folder", "report", "letter", "rule", "step", "plan", "answer", "question", "reason", "fact",
];

const TECH_WORDS: &[&str] = &[
    "API", "Rust", "cargo", "commit", "deploy", "LZ4", "zstd", "JSON", "HTTP", "TLS", "GPU", "CPU", "cache",
    "index", "token", "prompt", "vault", "tail", "segment", "fence", "mmap", "SHA-256", "XXH64", "UTF-8",
    "Linux", "Docker", "nginx", "Postgres", "SQLite", "Redis", "Python", "TypeScript", "WebSocket", "gRPC",
];

const ONSETS: &[&str] = &["b", "c", "d", "f", "g", "h", "j", "k", "l", "m", "n", "p", "r", "s", "t", "v", "w",
    "z", "bl", "br", "ch", "cl", "cr", "dr", "fl", "fr", "gl", "gr", "pl", "pr", "sh", "sk", "sl", "sp", "st",
    "str", "th", "tr", "wh", "qu", "", ""];
const VOWELS: &[&str] = &["a", "e", "i", "o", "u", "a", "e", "i", "o", "ai", "ea", "ee", "ie", "oo", "ou", "y"];
const CODAS: &[&str] = &["", "", "", "", "n", "r", "s", "t", "l", "m", "nd", "ng", "nt", "rt", "st", "ck",
    "ct", "ll", "ss", "x", "p", "d"];
const SUFFIXES: &[&str] = &["", "", "", "", "s", "ed", "ing", "er", "ly", "tion", "ment", "able", "ness", "al"];

const PARTICLES: &[&str] = &["の", "に", "は", "を", "が", "で", "と", "も", "から", "まで", "より", "へ", "や",
    "として", "について", "による", "では", "には", "とは", "の", "の", "に", "は", "を", "が"];
const JA_ENDINGS: &[&str] = &["する。", "します。", "した。", "しました。", "される。", "されています。",
    "できます。", "です。", "でした。", "である。", "ではありません。", "になります。", "と考えられる。",
    "を行う。", "が必要です。", "を確認してください。", "があります。", "ています。", "でしょう。", "です。"];
const JA_WORDS: &[&str] = &["こと", "もの", "ため", "よう", "これ", "それ", "この", "その", "ここ", "とき",
    "ところ", "など", "さらに", "また", "しかし", "そして", "つまり", "ただし", "まず", "次に", "最後に",
    "すべて", "それぞれ", "いくつか", "あとで"];

const LEVELS: &[&str] = &["INFO ", "INFO ", "INFO ", "DEBUG", "WARN ", "ERROR"];
const COMPONENTS: &[&str] = &["gateway", "scheduler", "indexer", "vault", "decoder", "auth", "storage",
    "worker-1", "worker-2", "worker-3", "planner", "fetcher", "compactor", "router"];
const JSON_KEYS: &[&str] = &["id", "name", "type", "status", "created_at", "updated_at", "owner", "tags",
    "score", "count", "enabled", "path", "size_bytes", "version", "parent", "items", "message", "level"];
const TOOL_NAMES: &[&str] = &["search_files", "read_file", "run_command", "web_search", "list_dir",
    "write_file", "query_index", "get_weather", "calendar_lookup", "send_message"];
const PY_KEYWORDS_TYPES: &[&str] = &["int", "str", "bytes", "list", "dict", "bool", "float", "None"];
const RUST_TYPES: &[&str] = &["u32", "u64", "usize", "Vec<u8>", "String", "bool", "Option<u64>", "&[u8]"];

/// Closing lines that end many turns (a common cue that ends its turn: N1 drops it after the cut).
pub const FOOTERS: &[(&str, u64)] = &[
    ("\n\nLet me know if you have any other questions!", 40),
    ("\n\n---\n*This answer was drawn from the project notes. Check the source before acting on it.*", 24),
    ("\n\nHope this helps.", 12),
    ("\n\nご不明な点があればお知らせください。", 16),
];

/// What one planted cue is for, and the class its occurrence count gives it.
#[derive(Clone, Debug)]
pub struct CueSpec {
    pub bytes: Vec<u8>,
    pub class: &'static str,
    pub kind: &'static str,
    /// For an overwritten fact: the values in the order they were written (the last is the newest).
    pub versions: Vec<String>,
}

/// One planted snippet: inserted whole into the turn of index `turn_index`.
#[derive(Clone, Debug)]
struct Planting {
    turn_index: u64,
    text: String,
}

/// Normal cues: `(cue, the line planted, rate per 10,000 turns)`. A planted line starts a line of its turn.
pub const NORMAL_CUES: &[(&str, &str, u64)] = &[
    ("the migration window", "Open the migration window after the nightly compaction.", 30),
    ("retry budget of", "Keep a retry budget of three attempts per request.", 20),
    ("p95 latency", "The p95 latency stayed below ten milliseconds.", 10),
    ("the staging cluster", "Drain the staging cluster before the schema change.", 15),
    ("rollback plan", "Write the rollback plan into the change ticket first.", 8),
    ("quarterly review", "The quarterly review moved to the second week of March.", 5),
    ("rebuild_index(", "Call rebuild_index(segment_id, depth=32) after the merge.", 20),
    ("cache_pages=", "Start the reader with cache_pages=1024 for the cold run.", 10),
    ("--sync-dir", "Pass --sync-dir to keep the results beside the log.", 10),
    ("fn open_vault(", "    fn open_vault(path: &Path) -> io::Result<Vault> {", 12),
    ("assert_eq!(digest", "        assert_eq!(digest, expected_digest);", 8),
    ("import numpy as np", "import numpy as np", 6),
    ("SELECT id, name FROM", "SELECT id, name FROM users WHERE active = 1;", 6),
    ("整合性チェック", "整合性チェックは毎晩三時に実行されます。", 20),
    ("段階的な移行", "段階的な移行を推奨します。", 10),
    ("バックアップの復元", "バックアップの復元手順を確認してください。", 8),
    ("障害報告書", "障害報告書は翌営業日までに提出します。", 6),
    ("設定ファイルの", "設定ファイルの場所は環境によって異なります。", 12),
    ("デプロイ前にtest", "デプロイ前にtestを全部通してください。", 5),
    ("APIキーの更新", "APIキーの更新は月に一度です。", 4),
];

/// Common cues the content gives by itself; their counts come from the scan.
const COMMON_CUES: &[&str] = &[
    "                ", "----------------", "<tool_call>", "</tool_call>", "<think>",
    "Let me know if you have any other questions!", "Hope this helps.", "ご不明な点があればお知らせください。",
    "the ", " of the ", "です。", "\"name\": ", "INFO  [", "    return ", "fn main() {", "# TODO",
];

/// Unique ids and overwritten facts planted, and how many have their newest copy in the tail (one in two).
const UNIQUE_IDS: u64 = 460;
const UNIQUE_IDS_JA: u64 = 60;
const FACTS: u64 = 120;
const FACTS_JA: u64 = 40;
/// A planted cue whose newest copy goes to the tail lands in the last this many turns; one that goes to a part
/// lands before the last `PART_SPOT_GUARD` turns (the tail holds about 1,800 turns at a million).
const TAIL_SPOT_TURNS: u64 = 1500;
const PART_SPOT_GUARD: u64 = 2500;

fn hex_id(rng: &mut SplitMix64, digits: usize) -> String {
    (0..digits).map(|_| b"0123456789ABCDEF"[rng.below(16) as usize] as char).collect()
}

/// The planted cues and where each lands. A unique id lands in 1 turn (in 3 for one in five, the two older
/// copies with other continuations); a fact in 2 to 4 turns with a new value each time. The newest copy of
/// every other cue lies in the tail, of the rest in a part (spread over all parts).
fn plan(seed: u64, n_turns: u64) -> (Vec<CueSpec>, Vec<Planting>) {
    let mut rng = SplitMix64::new(seed ^ 0x5052_414E_5445_4421);
    let mut cues = Vec::new();
    let mut plantings = Vec::new();
    let tail_turns = TAIL_SPOT_TURNS.min(n_turns / 2).max(1);
    let newest_spot = |rng: &mut SplitMix64, in_tail: bool| -> u64 {
        if in_tail {
            n_turns - 1 - rng.below(tail_turns)
        } else {
            rng.below(n_turns.saturating_sub(PART_SPOT_GUARD).max(n_turns / 2).max(1))
        }
    };
    let prefixes = ["ORX", "KV", "TCK", "ZQ", "NB", "DLT", "QPRM", "HX"];
    let tails = ["the rollback key is kept in vault slot", "the on-call engineer for that night was",
                 "the build was signed on host", "the page count of the frozen snapshot is",
                 "the shard map was last rotated at"];
    for i in 0..UNIQUE_IDS {
        let prefix = prefixes[i as usize % prefixes.len()];
        let id = format!("{prefix}-{}", hex_id(&mut rng, 16 - prefix.len() - 1));
        let newest = newest_spot(&mut rng, i % 2 == 0);
        let mut spots = vec![newest];
        if i % 5 == 3 {
            spots.extend((0..2).map(|_| rng.below(newest.max(1))));
        }
        spots.sort_unstable();
        spots.dedup();
        for (c, &turn_index) in spots.iter().enumerate() {
            let tail = tails[(i as usize + c) % tails.len()];
            let value = rng.range(10, 99_999);
            plantings.push(Planting { turn_index, text: format!("Reference {id}: {tail} {value}.") });
        }
        cues.push(CueSpec { bytes: id.into_bytes(), class: "rare", kind: "unique_id", versions: Vec::new() });
    }
    let places = ["第三倉庫", "大阪の拠点", "東京本社の地下", "旧サーバー室", "福岡の分室"];
    for i in 0..UNIQUE_IDS_JA {
        let id = format!("整理番号{}の", hex_id(&mut rng, 6));
        let turn_index = newest_spot(&mut rng, i % 2 == 0);
        let place = places[rng.below(places.len() as u64) as usize];
        plantings.push(Planting { turn_index, text: format!("{id}保管場所は{place}です。") });
        cues.push(CueSpec { bytes: id.into_bytes(), class: "rare", kind: "unique_id", versions: Vec::new() });
    }
    let services = ["orion", "vega", "lyra", "atlas", "nova", "kepler", "draco", "hydra"];
    let surnames = ["佐藤", "鈴木", "高橋", "田中", "伊藤", "渡辺", "山本", "中村", "小林", "加藤"];
    for i in 0..FACTS + FACTS_JA {
        let english = i < FACTS;
        let key = if english {
            format!("The deploy target of service {}-{} is ", services[i as usize % services.len()], 100 + i)
        } else {
            format!("案件{}番の担当者は", 100 + i)
        };
        let n_versions = 2 + rng.below(3);
        let newest = newest_spot(&mut rng, i % 2 == 0);
        let mut spots: Vec<u64> = (1..n_versions).map(|_| rng.below(newest.max(1))).collect();
        spots.push(newest);
        spots.sort_unstable();
        spots.dedup();
        let mut versions: Vec<String> = Vec::new();
        for &turn_index in &spots {
            let value = loop {
                let value = if english {
                    format!("host-{}{:02}.internal", (b'a' + rng.below(26) as u8) as char, rng.below(100))
                } else {
                    format!("{}さん", surnames[rng.below(surnames.len() as u64) as usize])
                };
                if versions.last() != Some(&value) {
                    break value;
                }
            };
            let text = if english { format!("{key}{value}.") } else { format!("{key}{value}です。") };
            plantings.push(Planting { turn_index, text });
            versions.push(value);
        }
        cues.push(CueSpec { bytes: key.into_bytes(), class: "rare", kind: "overwritten_fact", versions });
    }
    for &(cue, _, _) in NORMAL_CUES {
        cues.push(CueSpec { bytes: cue.as_bytes().to_vec(), class: "normal", kind: "planted_phrase", versions: Vec::new() });
    }
    for &cue in COMMON_CUES {
        cues.push(CueSpec { bytes: cue.as_bytes().to_vec(), class: "common", kind: "natural", versions: Vec::new() });
    }
    plantings.sort_by_key(|p| p.turn_index);
    (cues, plantings)
}

const TOPIC_WORDS: usize = 24;
const TOPIC_IDENTIFIERS: usize = 12;
const TOPIC_PHRASES: usize = 8;
/// How often a word, noun, identifier or phrase is drawn from the turn's topic instead of the whole vocabulary.
const TOPIC_PER_MILLE: u64 = 650;

/// The kinds of turn, with their share in per mille.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Prose,
    Japanese,
    Mixed,
    Code,
    Log,
    Json,
    Markdown,
    ToolCall,
}

pub const KINDS: &[(Kind, u64)] = &[(Kind::Prose, 290), (Kind::Japanese, 150), (Kind::Mixed, 80), (Kind::Code, 160),
    (Kind::Log, 70), (Kind::Json, 70), (Kind::Markdown, 120), (Kind::ToolCall, 60)];

/// Turn lengths: `(low, high, per mille)`, uniform inside a bucket; the buckets follow a log-normal shape
/// around 2.2 KB with a few tiny turns and a few of tens of kilobytes.
const LENGTHS: &[(u64, u64, u64)] = &[(2, 24, 40), (24, 200, 80), (200, 600, 140), (600, 1200, 187),
    (1200, 2000, 180), (2000, 3000, 150), (3000, 4500, 110), (4500, 7000, 70), (7000, 12000, 30),
    (12000, 24000, 10), (24000, 48000, 3)];

pub struct Corpus {
    rng: SplitMix64,
    n_turns: u64,
    next_index: u64,
    english: Vec<String>,
    english_rank: Zipf,
    phrases: Vec<String>,
    phrase_rank: Zipf,
    kanji: Vec<char>,
    nouns: Vec<String>,
    noun_rank: Zipf,
    katakana: Vec<String>,
    katakana_rank: Zipf,
    identifiers: Vec<String>,
    identifier_rank: Zipf,
    clock_ms: u64,
    /// The words, nouns, identifiers and phrases a turn keeps coming back to (its topic): text repeats its
    /// own words, which is what a page's compression finds.
    topic_words: Vec<usize>,
    topic_nouns: Vec<usize>,
    topic_identifiers: Vec<usize>,
    topic_phrases: Vec<usize>,
    ja_phrases: Vec<String>,
    ja_phrase_rank: Zipf,
    topic_ja_phrases: Vec<usize>,
    /// Turns left in the current conversation, and its main kind: consecutive turns share a topic.
    conversation_left: u64,
    conversation_kind: Kind,
    pub cues: Vec<CueSpec>,
    /// Every turn of this one kind (for the corpus statistics), else the mix of `KINDS`.
    pub only_kind: Option<Kind>,
    /// Whether the planted cues and the normal lines go in (the vault's corpus); fresh text has none.
    plant: bool,
    plantings: Vec<Planting>,
    next_planting: usize,
}

impl Corpus {
    pub fn new(seed: u64, n_turns: u64) -> Self {
        let mut rng = SplitMix64::new(seed);
        let mut seen = std::collections::HashSet::new();
        let mut english: Vec<String> = ENGLISH_COMMON.iter().map(|w| w.to_string()).collect();
        english.iter().for_each(|w| { seen.insert(w.clone()); });
        while english.len() < 24_000 {
            let syllables = 1 + rng.below(3) + u64::from(rng.chance(200));
            let mut word = String::new();
            for _ in 0..syllables {
                word.push_str(rng.pick(ONSETS));
                word.push_str(rng.pick(VOWELS));
                word.push_str(rng.pick(CODAS));
            }
            word.push_str(rng.pick(SUFFIXES));
            if word.len() >= 2 && seen.insert(word.clone()) {
                english.push(word);
            }
        }
        let english_rank = Zipf::new(english.len(), 3);
        let mut phrases = Vec::new();
        for _ in 0..6000 {
            let n = 2 + rng.below(4);
            let words: Vec<&str> = (0..n).map(|_| english[english_rank.sample(&mut rng)].as_str()).collect();
            phrases.push(words.join(" "));
        }
        let phrase_rank = Zipf::new(phrases.len(), 5);

        let mut kanji = Vec::new();
        let mut kanji_seen = std::collections::HashSet::new();
        while kanji.len() < 2500 {
            let cp = 0x4E00 + rng.below(0x9FA5 - 0x4E00) as u32;
            if kanji_seen.insert(cp) {
                kanji.push(char::from_u32(cp).unwrap());
            }
        }
        let kanji_rank = Zipf::new(kanji.len(), 8);
        let nouns: Vec<String> = (0..9000).map(|_| {
            let n = match rng.below(20) { 0 => 1, 1..=3 => 3, _ => 2 };
            (0..n).map(|_| kanji[kanji_rank.sample(&mut rng)]).collect()
        }).collect();
        let noun_rank = Zipf::new(nouns.len(), 4);
        let ja_phrases: Vec<String> = (0..4000).map(|_| {
            let mut phrase = String::new();
            for i in 0..2 + rng.below(2) {
                if i > 0 {
                    phrase.push_str(PARTICLES[rng.below(PARTICLES.len() as u64) as usize]);
                }
                phrase.push_str(&nouns[noun_rank.sample(&mut rng)]);
            }
            phrase
        }).collect();
        let ja_phrase_rank = Zipf::new(ja_phrases.len(), 5);
        let katakana: Vec<String> = (0..2000).map(|_| {
            let n = 2 + rng.below(5);
            let mut word: String = (0..n).map(|_| char::from_u32(0x30A1 + rng.below(0x30F3 - 0x30A1) as u32).unwrap()).collect();
            if rng.chance(300) {
                word.push('ー');
            }
            word
        }).collect();
        let katakana_rank = Zipf::new(katakana.len(), 4);
        let identifiers: Vec<String> = (0..5000).map(|_| {
            let n = 1 + rng.below(3);
            let parts: Vec<&str> = (0..n).map(|_| english[english_rank.sample(&mut rng) % 3000].as_str()).collect();
            parts.join("_").to_lowercase().replace(['-', ' '], "_")
        }).collect();
        let identifier_rank = Zipf::new(identifiers.len(), 3);
        let (cues, plantings) = plan(seed, n_turns);
        Self {
            rng, n_turns, next_index: 0, english, english_rank, phrases, phrase_rank, kanji, nouns, noun_rank,
            katakana, katakana_rank, identifiers, identifier_rank,
            clock_ms: 1_766_448_000_000, topic_words: Vec::new(), topic_nouns: Vec::new(),
            topic_identifiers: Vec::new(), topic_phrases: Vec::new(), ja_phrases, ja_phrase_rank,
            topic_ja_phrases: Vec::new(), conversation_left: 0, conversation_kind: Kind::Prose, cues, only_kind: None, plant: true, plantings, next_planting: 0,
        }
    }

    /// The next turn: its index (0-based; the turn id is the index plus one) and its bytes.
    /// Text the vault does not hold as such: the same language (vocabulary, phrases, kinds, footers) from
    /// another content stream, with no planted cue and no normal line.
    pub fn fresh(seed: u64, content_seed: u64, n_turns: u64) -> Self {
        let mut corpus = Self::new(seed, n_turns);
        corpus.rng = SplitMix64::new(content_seed);
        corpus.plant = false;
        corpus
    }

    pub fn next_turn(&mut self) -> Option<(u64, Vec<u8>)> {
        if self.next_index >= self.n_turns {
            return None;
        }
        let index = self.next_index;
        self.next_index += 1;
        let target = self.target_length();
        if self.conversation_left == 0 {
            self.new_topic();
            self.conversation_left = 2 + self.rng.below(11);
            self.conversation_kind = self.random_kind();
        }
        self.conversation_left -= 1;
        let kind = if self.rng.chance(550) { self.conversation_kind } else { self.random_kind() };
        let kind = self.only_kind.unwrap_or(kind);
        let mut text = String::with_capacity(target as usize + 256);
        while (text.len() as u64) < target {
            self.block(kind, &mut text);
        }
        cut_at_char_boundary(&mut text, target as usize);
        while self.plant && self.next_planting < self.plantings.len()
            && self.plantings[self.next_planting].turn_index == index {
            let planted = self.plantings[self.next_planting].text.clone();
            self.next_planting += 1;
            let at = self.line_start_near(&text);
            let joiner = if at == 0 || text.as_bytes()[at - 1] == b'\n' { "" } else { "\n" };
            text.insert_str(at, &format!("{joiner}{planted}\n"));
        }
        for &(_, planted, per_10k) in NORMAL_CUES {
            if self.plant && self.rng.below(10_000) < per_10k {
                let at = self.line_start_near(&text);
                text.insert_str(at, &format!("{planted}\n"));
            }
        }
        for &(footer, per_mille) in FOOTERS {
            if self.rng.below(1000) < per_mille {
                text.push_str(footer);
                break;
            }
        }
        Some((index, text.into_bytes()))
    }

    fn random_kind(&mut self) -> Kind {
        let roll = self.rng.below(1000);
        let mut acc = 0;
        KINDS.iter().find(|(_, share)| { acc += share; roll < acc }).map_or(Kind::Prose, |k| k.0)
    }

    fn new_topic(&mut self) {
        let rng = &mut self.rng;
        let common = ENGLISH_COMMON.len();
        self.topic_words = (0..TOPIC_WORDS).map(|_| common + self.english_rank.sample(rng) % (self.english.len() - common)).collect();
        self.topic_nouns = (0..TOPIC_WORDS).map(|_| self.noun_rank.sample(rng)).collect();
        self.topic_identifiers = (0..TOPIC_IDENTIFIERS).map(|_| self.identifier_rank.sample(rng)).collect();
        self.topic_phrases = (0..TOPIC_PHRASES).map(|_| self.phrase_rank.sample(rng)).collect();
        self.topic_ja_phrases = (0..TOPIC_PHRASES).map(|_| self.ja_phrase_rank.sample(rng)).collect();
    }

    fn target_length(&mut self) -> u64 {
        let roll = self.rng.below(1000);
        let mut acc = 0;
        let (lo, hi, _) = LENGTHS.iter().find(|b| { acc += b.2; roll < acc }).copied().unwrap_or((600, 1200, 0));
        self.rng.range(lo, hi)
    }

    /// The start of a line near a random position of `text` (0 when there is none before it).
    fn line_start_near(&mut self, text: &str) -> usize {
        if text.is_empty() {
            return 0;
        }
        let at = self.rng.below(text.len() as u64) as usize;
        text.as_bytes()[..at].iter().rposition(|&b| b == b'\n').map_or(0, |p| p + 1)
    }

    fn word(&mut self) -> &str {
        let rank = if self.rng.chance(TOPIC_PER_MILLE) {
            *self.rng.pick(&self.topic_words)
        } else {
            self.english_rank.sample(&mut self.rng)
        };
        &self.english[rank]
    }

    fn identifier(&mut self) -> String {
        let rank = if self.rng.chance(TOPIC_PER_MILLE) {
            *self.rng.pick(&self.topic_identifiers)
        } else {
            self.identifier_rank.sample(&mut self.rng)
        };
        self.identifiers[rank].clone()
    }

    fn phrase(&mut self) -> String {
        let rank = if self.rng.chance(TOPIC_PER_MILLE) {
            *self.rng.pick(&self.topic_phrases)
        } else {
            self.phrase_rank.sample(&mut self.rng)
        };
        self.phrases[rank].clone()
    }

    fn noun(&mut self) -> String {
        let rank = if self.rng.chance(TOPIC_PER_MILLE) {
            *self.rng.pick(&self.topic_nouns)
        } else {
            self.noun_rank.sample(&mut self.rng)
        };
        self.nouns[rank].clone()
    }

    fn sentence(&mut self, out: &mut String) {
        let n = 5 + self.rng.below(18);
        for w in 0..n {
            if w > 0 {
                if self.rng.chance(60) && w + 1 < n {
                    out.push(',');
                }
                out.push(' ');
            }
            let start = out.len();
            match self.rng.below(1000) {
                0..=249 => {
                    let phrase = self.phrase();
                    out.push_str(&phrase);
                }
                250..=264 => {
                    let id = self.identifier();
                    out.push('`');
                    out.push_str(&id);
                    out.push('`');
                }
                265..=274 => out.push_str(&self.rng.below(100_000).to_string()),
                275..=289 => out.push_str(self.rng.pick(TECH_WORDS)),
                _ => {
                    let word = self.word().to_string();
                    out.push_str(&word);
                }
            }
            if w == 0 {
                capitalize_at(out, start);
            }
        }
        out.push(if self.rng.chance(80) { '?' } else { '.' });
    }

    fn prose(&mut self, out: &mut String) {
        if self.rng.chance(150) {
            for i in 0..2 + self.rng.below(4) {
                if self.rng.chance(500) {
                    out.push_str(&format!("{}. **", i + 1));
                } else {
                    out.push_str("- **");
                }
                let term = self.word().to_string();
                out.push_str(&term);
                out.push_str("**: ");
                self.sentence(out);
                out.push('\n');
            }
            out.push('\n');
            return;
        }
        for i in 0..2 + self.rng.below(5) {
            if i > 0 {
                out.push(' ');
            }
            self.sentence(out);
        }
        out.push_str("\n\n");
    }

    fn ja_chunk(&mut self, out: &mut String, mixed: bool) {
        match self.rng.below(100) {
            0..=19 => {
                let rank = if self.rng.chance(TOPIC_PER_MILLE) {
                    *self.rng.pick(&self.topic_ja_phrases)
                } else {
                    self.ja_phrase_rank.sample(&mut self.rng)
                };
                out.push_str(&self.ja_phrases[rank].clone());
            }
            20..=54 => {
                let noun = self.noun();
                out.push_str(&noun);
            }
            55..=69 => {
                let rank = self.katakana_rank.sample(&mut self.rng);
                out.push_str(&self.katakana[rank].clone());
            }
            70..=84 => out.push_str(self.rng.pick(JA_WORDS)),
            _ if mixed => {
                if self.rng.chance(500) {
                    out.push_str(self.rng.pick(TECH_WORDS));
                } else {
                    let id = self.identifier();
                    out.push('`');
                    out.push_str(&id);
                    out.push('`');
                }
            }
            _ => {
                let at = self.rng.below(300) as usize;
                out.push(self.kanji[at]);
                out.push_str(&self.rng.below(1000).to_string());
            }
        }
    }

    fn ja_sentence(&mut self, out: &mut String, mixed: bool) {
        let n = 2 + self.rng.below(5);
        for i in 0..n {
            self.ja_chunk(out, mixed);
            if self.rng.chance(800) || i + 1 < n {
                out.push_str(self.rng.pick(PARTICLES));
            }
            if self.rng.chance(200) && i + 1 < n {
                out.push('、');
            }
        }
        out.push_str(self.rng.pick(JA_ENDINGS));
    }

    fn japanese(&mut self, out: &mut String, mixed: bool) {
        if mixed && self.rng.chance(300) {
            self.sentence(out);
            out.push(' ');
        }
        for _ in 0..2 + self.rng.below(5) {
            self.ja_sentence(out, mixed);
        }
        out.push_str("\n\n");
    }

    fn indent(out: &mut String, depth: usize) {
        for _ in 0..depth {
            out.push_str("    ");
        }
    }

    fn python_body(&mut self, out: &mut String, depth: usize) {
        for _ in 0..2 + self.rng.below(4) {
            Self::indent(out, depth);
            let v = self.identifier();
            match self.rng.below(100) {
                0..=29 => {
                    let f = self.identifier();
                    let n = self.rng.below(512);
                    out.push_str(&format!("{v} = {f}({v}, {n})\n"));
                }
                30..=44 if depth < 5 => {
                    let w = self.identifier();
                    out.push_str(&format!("if {v} is not None and {w} > {}:\n", self.rng.below(64)));
                    self.python_body(out, depth + 1);
                }
                45..=59 if depth < 5 => {
                    out.push_str(&format!("for {v} in range(len(items)):\n"));
                    self.python_body(out, depth + 1);
                }
                60..=69 => {
                    out.push_str("# ");
                    let w1 = self.word().to_string();
                    let w2 = self.word().to_string();
                    let note = if self.rng.chance(150) { "TODO" } else { "note" };
                    out.push_str(&format!("{note}: {w1} {w2}\n"));
                }
                70..=79 => {
                    let f = self.identifier();
                    out.push_str(&format!("self.{f}.append({v})\n"));
                }
                80..=86 if depth < 5 => {
                    out.push_str("try:\n");
                    self.python_body(out, depth + 1);
                    Self::indent(out, depth);
                    out.push_str("except ValueError as exc:\n");
                    Self::indent(out, depth + 1);
                    out.push_str("raise RuntimeError(str(exc)) from exc\n");
                }
                _ => out.push_str(&format!("{v}: {} = {}\n", self.rng.pick(PY_KEYWORDS_TYPES), self.rng.below(10_000))),
            }
        }
    }

    fn rust_body(&mut self, out: &mut String, depth: usize) {
        for _ in 0..2 + self.rng.below(4) {
            Self::indent(out, depth);
            let v = self.identifier();
            match self.rng.below(100) {
                0..=29 => {
                    let f = self.identifier();
                    out.push_str(&format!("let {v} = self.{f}(&{v}, {})?;\n", self.rng.below(512)));
                }
                30..=49 if depth < 5 => {
                    out.push_str(&format!("if {v}.len() > {} {{\n", self.rng.below(64)));
                    self.rust_body(out, depth + 1);
                    Self::indent(out, depth);
                    out.push_str("}\n");
                }
                50..=64 if depth < 5 => {
                    out.push_str(&format!("for {v} in items.iter() {{\n"));
                    self.rust_body(out, depth + 1);
                    Self::indent(out, depth);
                    out.push_str("}\n");
                }
                65..=74 => {
                    let w = self.word().to_string();
                    out.push_str(&format!("// {w}: keep the order of the entries\n"));
                }
                _ => out.push_str(&format!("let mut {v}: {} = Default::default();\n", self.rng.pick(RUST_TYPES))),
            }
        }
    }

    fn code(&mut self, out: &mut String) {
        if self.rng.chance(150) {
            out.push_str("Here is the change:\n\n");
        }
        let name = self.identifier();
        let a = self.identifier();
        if self.rng.chance(600) {
            out.push_str("```python\n");
            out.push_str(&format!("def {name}(self, {a}, limit=32):\n    \"\"\""));
            self.sentence(out);
            out.push_str("\"\"\"\n");
            self.python_body(out, 1);
            out.push_str(&format!("    return {a}\n```\n\n"));
        } else {
            out.push_str("```rust\n");
            if self.rng.chance(50) {
                out.push_str("fn main() {\n    run().unwrap();\n}\n\n");
            }
            out.push_str(&format!("pub fn {name}(&mut self, {a}: {}) -> Result<u64, Error> {{\n",
                                  self.rng.pick(RUST_TYPES)));
            self.rust_body(out, 1);
            out.push_str(&format!("    Ok({a}.len() as u64)\n}}\n```\n\n"));
        }
    }

    fn log(&mut self, out: &mut String) {
        for _ in 0..3 + self.rng.below(12) {
            self.clock_ms += self.rng.below(4000);
            let ms = self.clock_ms;
            let (secs, millis) = (ms / 1000, ms % 1000);
            let (days, rem) = (secs / 86_400, secs % 86_400);
            let day = 1 + days % 28;
            out.push_str(&format!("2026-12-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z {} [{}] ", rem / 3600,
                                  rem / 60 % 60, rem % 60, self.rng.pick(LEVELS), self.rng.pick(COMPONENTS)));
            let w1 = self.word().to_string();
            let w2 = self.word().to_string();
            out.push_str(&format!("{w1} {w2} request_id={} status={} latency_ms={}.{}\n", hex_id(&mut self.rng, 16),
                                  [200, 200, 200, 204, 404, 500][self.rng.below(6) as usize],
                                  self.rng.below(900), self.rng.below(10)));
        }
    }

    fn json_value(&mut self, out: &mut String, depth: usize) {
        match self.rng.below(10) {
            0..=3 => {
                let w = self.word().to_string();
                let x = self.identifier();
                out.push_str(&format!("\"{w} {x}\""));
            }
            4 | 5 => out.push_str(&self.rng.below(1_000_000).to_string()),
            6 => out.push_str(&format!("{}.{:03}", self.rng.below(100), self.rng.below(1000))),
            7 => out.push_str(if self.rng.chance(500) { "true" } else { "false" }),
            _ if depth < 3 => self.json_object(out, depth + 1),
            _ => out.push_str("null"),
        }
    }

    fn json_object(&mut self, out: &mut String, depth: usize) {
        out.push_str("{\n");
        let n = 2 + self.rng.below(6);
        for i in 0..n {
            for _ in 0..depth + 1 {
                out.push_str("  ");
            }
            out.push_str(&format!("\"{}\": ", self.rng.pick(JSON_KEYS)));
            self.json_value(out, depth);
            out.push_str(if i + 1 < n { ",\n" } else { "\n" });
        }
        for _ in 0..depth {
            out.push_str("  ");
        }
        out.push('}');
    }

    fn json(&mut self, out: &mut String) {
        self.json_object(out, 0);
        out.push_str("\n\n");
    }

    fn markdown(&mut self, out: &mut String) {
        out.push_str(if self.rng.chance(500) { "## " } else { "### " });
        for _ in 0..2 + self.rng.below(4) {
            let w = self.word().to_string();
            out.push_str(&w);
            out.push(' ');
        }
        out.push_str("\n\n");
        match self.rng.below(5) {
            0 => out.push_str("----------------\n\n"),
            1 => out.push_str("--------------------------------\n\n"),
            2 => {
                out.push_str("| name | value | note |\n|---|---|---|\n");
                for _ in 0..2 + self.rng.below(5) {
                    let (a, b) = (self.identifier(), self.word().to_string());
                    out.push_str(&format!("| {a} | {} | {b} |\n", self.rng.below(10_000)));
                }
                out.push('\n');
            }
            _ => {}
        }
        self.prose(out);
    }

    fn tool_call(&mut self, out: &mut String) {
        if self.rng.chance(400) {
            out.push_str("<think>\n");
            self.sentence(out);
            out.push_str("\n</think>\n\n");
        }
        if self.rng.chance(550) {
            let q = self.word().to_string();
            out.push_str(&format!("<tool_call>\n{{\"name\": \"{}\", \"arguments\": {{\"query\": \"{q} {}\", \"limit\": {}}}}}\n</tool_call>\n",
                                  self.rng.pick(TOOL_NAMES), self.identifier(), 1 + self.rng.below(50)));
        } else {
            out.push_str("<tool_response>\n");
            if self.rng.chance(500) {
                self.json_object(out, 0);
                out.push('\n');
            } else {
                self.log(out);
            }
            out.push_str("</tool_response>\n");
        }
    }

    fn block(&mut self, kind: Kind, out: &mut String) {
        match kind {
            Kind::Prose => self.prose(out),
            Kind::Japanese => self.japanese(out, false),
            Kind::Mixed => self.japanese(out, true),
            Kind::Code => {
                if self.rng.chance(300) {
                    self.prose(out);
                }
                self.code(out);
            }
            Kind::Log => self.log(out),
            Kind::Json => self.json(out),
            Kind::Markdown => self.markdown(out),
            Kind::ToolCall => self.tool_call(out),
        }
    }
}

fn capitalize_at(out: &mut String, at: usize) {
    if let Some(c) = out[at..].chars().next() {
        if c.is_ascii_lowercase() {
            out.replace_range(at..at + 1, &c.to_ascii_uppercase().to_string());
        }
    }
}

/// Cuts `text` to at most `len` bytes at a character boundary (at least one character stays when it had any).
fn cut_at_char_boundary(text: &mut String, len: usize) {
    if text.len() <= len {
        return;
    }
    let mut end = len;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    if end == 0 {
        end = text.chars().next().map_or(0, char::len_utf8);
    }
    text.truncate(end);
}

/// The ground truth of every cue, counted over the turns as they are generated: all occurrences (overlapping
/// ones included), the newest one, the newest one with a byte after it in its own turn, and for normal and
/// common cues a seeded sample of occurrences (reservoir sampling), each with its bytes before and after.
pub struct CueCounter {
    pub cues: Vec<CueSpec>,
    by_first_two: Vec<Vec<u16>>,
    pub truth: Vec<CueTruth>,
    rng: SplitMix64,
}

/// One occurrence: `(turn index, offset in the turn)`, up to `CONTEXT_BYTES` of its turn before it and up to
/// `CONTINUATION_BYTES` after it.
#[derive(Clone, Debug, Default)]
pub struct Occurrence {
    pub turn_index: u64,
    pub off: u32,
    pub context: Vec<u8>,
    pub continuation: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct CueTruth {
    pub count: u64,
    pub newest: Option<Occurrence>,
    /// The newest occurrence that has a byte after it in its turn (N1 drops the others).
    pub newest_continued: Option<Occurrence>,
    pub samples: Vec<Occurrence>,
}

pub const CONTINUATION_BYTES: usize = 256;
pub const CONTEXT_BYTES: usize = 96;
/// Occurrences kept a normal or common cue.
pub const SAMPLES_PER_CUE: usize = 24;

impl CueCounter {
    pub fn new(cues: Vec<CueSpec>) -> Self {
        let mut by_first_two = vec![Vec::new(); 1 << 16];
        for (i, cue) in cues.iter().enumerate() {
            assert!(cue.bytes.len() >= 3, "a cue is at least the stride long");
            by_first_two[usize::from(cue.bytes[0]) << 8 | usize::from(cue.bytes[1])].push(i as u16);
        }
        let truth = vec![CueTruth::default(); cues.len()];
        Self { cues, by_first_two, truth, rng: SplitMix64::new(0x5341_4D50_4C45_5331) }
    }

    pub fn scan(&mut self, turn_index: u64, turn: &[u8]) {
        if turn.len() < 2 {
            return;
        }
        for i in 0..turn.len() - 1 {
            let candidates = &self.by_first_two[usize::from(turn[i]) << 8 | usize::from(turn[i + 1])];
            for &c in candidates {
                let cue = &self.cues[c as usize];
                if !turn[i..].starts_with(&cue.bytes) {
                    continue;
                }
                let end = i + cue.bytes.len();
                let occurrence = || Occurrence {
                    turn_index,
                    off: i as u32,
                    context: turn[i.saturating_sub(CONTEXT_BYTES)..i].to_vec(),
                    continuation: turn[end..(end + CONTINUATION_BYTES).min(turn.len())].to_vec(),
                };
                let truth = &mut self.truth[c as usize];
                truth.count += 1;
                if end < turn.len() {
                    truth.newest_continued = Some(occurrence());
                }
                truth.newest = Some(occurrence());
                if cue.class != "rare" {
                    if truth.samples.len() < SAMPLES_PER_CUE {
                        truth.samples.push(occurrence());
                    } else {
                        let j = self.rng.below(truth.count) as usize;
                        if j < SAMPLES_PER_CUE {
                            truth.samples[j] = occurrence();
                        }
                    }
                }
            }
        }
    }
}
