//! The declaration's own tests, and the properties of the stored forms (the ported rules carry theirs in their modules).

use crate::*;
use core_pack::validate;
use core_pack_api::{CompiledBody, Declaration};

/// The declaration validates, its pin is stable and the body's, and its bytes read back.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_its_bytes_read_back() {
    let decl = declaration();
    validate(&decl).expect("the code pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()));
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    for word in words::ERROR_WORDS.iter().chain(words::RECEIPT_WORDS) {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

/// A member's preset holds the reads and the writes of code, and not the move of a pointer, a repository's
/// registration, capture, archive or restore, or an entry only the core calls.
#[test]
fn a_members_preset_holds_no_pointer_move_no_power_over_a_repository_and_no_entry_of_the_cores() {
    let decl = declaration();
    let member = &decl.words.role_presets.iter().find(|preset| preset.role == core_pack_api::decls::grant::roles::MEMBER).expect("a member's preset").powers;
    for held_back in [verbs::POINTER_ADVANCE, verbs::REPO_REGISTER, verbs::REPO_CAPTURE, verbs::REPO_ARCHIVE, verbs::REPO_RESTORE, verbs::SYMBOLS_INGEST, verbs::ARTIFACT_VERSIONS] {
        assert!(!member.contains(&held_back), "{held_back} is given by name");
    }
    assert_eq!(member.len() + 7, decl.verbs.len(), "every other verb is a member's");
}

/// Sentence 8, its second half: no verb moves money, calls a port or sends a request; no key is risky.
#[test]
fn no_verb_moves_money_calls_a_port_or_sends_and_no_key_is_risky() {
    let decl = declaration();
    assert!(decl.verbs.iter().all(|verb| verb.money.is_none() && verb.ports.is_empty() && verb.losses.is_empty()));
    assert!(decl.requests.shapes.is_empty() && decl.ports_offered.is_empty() && decl.effects.iter().all(|effect| !effect.guarded));
    assert!(decl.keys.iter().all(|key| key.set_by != core_pack_api::decls::setting::SetBy::Risky));
}

/// No byte of a file past the ceiling is read: the stretch read as text is the whole file or nothing, decided by
/// the two lengths alone (the one the tree names and the one the bytes' own row holds).
#[test]
fn the_stretch_read_as_text_is_the_whole_file_or_nothing_by_the_lengths_alone() {
    use crate::body::reads::text_stretch;
    let ceiling = keys::FILE_DOCUMENT_BYTES_DEFAULT as u64;
    assert_eq!(text_stretch(ceiling, 10, 10), Some(10));
    assert_eq!(text_stretch(ceiling, ceiling, ceiling), Some(ceiling));
    assert_eq!(text_stretch(ceiling, ceiling + 1, ceiling + 1), None, "past the ceiling");
    assert_eq!(text_stretch(ceiling, 1 << 40, 10), None, "a tree that names a huge length");
    assert_eq!(text_stretch(ceiling, 10, 1 << 40), None, "a row that holds a huge length");
    assert_eq!(text_stretch(ceiling, 9, 10), None, "a tree that names another length names other bytes");
    assert_eq!(text_stretch(0, 1 << 40, 1 << 40), Some(1 << 40), "0 is no ceiling");
}

/// The keys are today's numbers, and the ceiling of a chain's walk has a word of its own.
#[test]
fn the_keys_hold_todays_numbers_each_is_offered_where_its_reader_reads_it_and_the_file_kinds_declare_no_reader_rule() {
    use core_pack_api::decls::setting::Value;
    let decl = declaration();
    let default = |name: &Name| decl.keys.iter().find(|key| &key.name == name).map(|key| key.default.clone());
    assert_eq!(default(&keys::FILE_DOCUMENT_BYTES), Some(Value::Int(64 << 20)));
    assert!(words::ERROR_WORDS.contains(&words::CHAIN_TOO_LONG));
    // The old rule "a walk is never refused past a step count": the chain's ceiling is 0, none, until the Owner sets
    // one. Its default refuses nothing, so no key says that its default refuses work, and an unreadable row (the
    // strictest value) reads as that default: no ceiling, never a ceiling of one commit.
    use core_pack_api::decls::setting::PlaceKind;
    let key = |name: &Name| decl.keys.iter().find(|key| &key.name == name).expect("a declared key");
    assert_eq!((default(&keys::CHAIN_COMMITS), key(&keys::CHAIN_COMMITS).strictest.clone()), (Some(Value::Int(0)), Value::Int(0)));
    assert!(decl.keys.iter().all(|key| key.refuses_work.is_none()), "no key's default refuses work");
    // A key is offered where its reader reads it: the ingest is a job that hears at the vault, so the key it reads
    // sits at the vault ALONE; the keys only a verb's act reads sit at a project too. No key that no code reads.
    let places: Vec<(&str, &[PlaceKind])> = decl.keys.iter().map(|key| (key.name.as_str(), key.places.as_slice())).collect();
    let verbs_place = [PlaceKind::Vault, PlaceKind::Project];
    assert_eq!(places, [("code.snapshot.files", &verbs_place[..]), ("code.file.document_bytes", &[PlaceKind::Vault][..]), ("code.chain.commits", &verbs_place[..])]);
    // A reader rule on a kind hands its rows to any pack that hears it: only the pointer, the kind others hear, has one.
    let with_a_rule: Vec<&Name> = decl.kinds.iter().filter(|kind| !kind.readers.is_undeclared()).map(|kind| &kind.name).collect();
    assert_eq!(with_a_rule, [&kinds::POINTER]);
}

mod properties {
    use crate::commit_chain::CommitKind;
    use crate::forms::{TreeMap, TreePath};
    use crate::rows::*;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::document::{OpId, Version};
    use proptest::prelude::*;

    const TEST: Purpose = Purpose::new("code.tests");

    fn id(seed: u8) -> Id {
        Id::of(TEST, &[&[seed]])
    }

    /// A path the pack's one path rule lets through: parts of letters, digits, dots after a letter, and spaces inside.
    fn path() -> impl Strategy<Value = String> {
        proptest::collection::vec("[a-z][a-z0-9 _.-]{0,6}[a-z0-9]", 1..4).prop_map(|parts| parts.join("/"))
    }

    fn mode() -> impl Strategy<Value = u32> {
        prop_oneof![Just(0o100_644u32), Just(0o100_755), Just(0o120_000)]
    }

    /// A path of bytes, or a file document pinned at a version of 0 to 3 operations.
    fn entry() -> impl Strategy<Value = TreePath> {
        let bytes = (any::<[u8; 32]>(), any::<u64>(), mode()).prop_map(|(hash, bytes, mode)| TreePath::Bytes { hash, bytes, mode });
        let document = (any::<u8>(), proptest::collection::vec(any::<u8>(), 0..4), mode()).prop_map(|(file, ops, mode)| TreePath::Document { file: id(file), version: Version::of(ops.iter().map(|op| OpId::of(&[&[*op]]))), mode });
        prop_oneof![bytes, document]
    }

    fn tree() -> impl Strategy<Value = TreeMap> {
        proptest::collection::btree_map(path(), entry(), 0..12)
    }

    /// A tree as its rows keep it, each path under a name row's id made from it; bytes whose hash starts with an
    /// even byte as a tree written before 0.2.0 named its bytes keeps them, by path.
    fn stored(tree: &TreeMap) -> StoredTree {
        let mut stored = StoredTree::default();
        for (path, entry) in tree {
            match entry {
                TreePath::Bytes { hash, .. } if hash[0] % 2 == 0 => stored.bytes.insert(path.clone(), entry.clone()),
                _ => stored.named.insert(Id::of(TEST, &[path.as_bytes()]), entry.clone()),
            };
        }
        stored
    }

    proptest! {
        /// A tree's text reads back as the same tree, whole or cut into parts at any line, its file documents with
        /// their pins; and that text holds a named entry's entity or hash, operations or length and name row: never
        /// its path. Only bytes kept as a tree written before 0.2.0 named its bytes keep their path in a line.
        #[test]
        fn a_trees_manifest_reads_back_as_the_same_tree_in_any_parts_and_names_no_path_of_a_named_entry(tree in tree(), part in 1usize..5) {
            prop_assert!(check_tree(&tree).is_ok());
            let (stored, lines) = (stored(&tree), manifest_lines(&stored(&tree)));
            let mut read = StoredTree::default();
            for lines in lines.chunks(part) {
                prop_assert_eq!(read_manifest(&lines.concat(), &mut read), Some(()));
            }
            prop_assert_eq!(&read, &stored);
            for line in lines.iter().filter(|line| line.contains(" doc:") || line.contains(" blob:")) {
                prop_assert_eq!(line.split(' ').count(), 4, "mode, file or hash, version or length, name row: {}", line);
                let digits = |part: &str| part.strip_prefix("doc:").or_else(|| part.strip_prefix("blob:")).unwrap_or(part).bytes().all(|byte| byte.is_ascii_hexdigit());
                prop_assert!(line.trim_end().split(' ').skip(1).all(digits), "a named entry's line is ids, a hash and a length: {}", line);
            }
            let paths_kept = lines.iter().filter(|line| !line.contains(" doc:") && !line.contains(" blob:")).count();
            prop_assert_eq!(paths_kept, stored.bytes.len(), "a path stands in a line of a tree written before 0.2.0 named its bytes alone");
        }

        /// A commit's fields read back as the same link, with and without its optional ids.
        #[test]
        fn a_commits_fields_read_back_as_the_same_link(seeds in any::<[u8; 6]>(), revert in any::<bool>(), parent in any::<bool>(), snapshots in 0usize..4, tree_hash in any::<[u8; 32]>()) {
            let stored = CommitStored {
                repository: id(seeds[0]),
                kind: if revert { CommitKind::Revert } else { CommitKind::Commit },
                parent: parent.then(|| id(seeds[1])),
                reverted_to: revert.then(|| id(seeds[2])),
                snapshots: (0..snapshots).map(|n| id(seeds[3].wrapping_add(n as u8))).collect(),
                tree_hash,
                fold: id(seeds[4]),
                receipt: id(seeds[5]),
                evidence: vec![id(seeds[0]), id(seeds[5])],
            };
            prop_assert_eq!(CommitStored::from_fields(&stored.to_fields()), Some(stored.clone()));
            // A field that is gone or does not read is no commit, never a commit with a default in its place.
            for name in ["repository", "kind", "snapshots", "tree_hash", "fold", "receipt", "evidence"] {
                let mut fields = stored.to_fields();
                fields.remove(name);
                prop_assert_eq!(CommitStored::from_fields(&fields), None);
                fields.insert(name.to_owned(), "zz".to_owned());
                prop_assert_eq!(CommitStored::from_fields(&fields), None);
            }
        }

        /// Hex reads back, and text that is no hex is refused, never read short.
        #[test]
        fn hex_reads_back_and_other_text_is_refused(bytes in proptest::collection::vec(any::<u8>(), 0..40), other in "[g-z ]{1,5}") {
            prop_assert_eq!(unhex(&hex(&bytes)), Some(bytes.clone()));
            prop_assert_eq!(unhex(&format!("{}{other}", hex(&bytes))), None);
        }

        /// The tree's hash changes with the message, a path, a hash, a length and a mode.
        #[test]
        fn a_trees_hash_changes_with_every_part(tree in tree().prop_filter("a path", |tree| !tree.is_empty()), message in "[a-z ]{0,12}") {
            let hashed = tree_hash(&message, &stored(&tree));
            prop_assert_ne!(tree_hash(&format!("{message}!"), &stored(&tree)), hashed);
            let (path, entry) = tree.iter().next().map(|(path, entry)| (path.clone(), entry.clone())).expect("a path");
            let changes = match entry {
                TreePath::Bytes { hash, bytes, mode } => vec![TreePath::Bytes { hash: hash.map(|byte| byte ^ 1), bytes, mode }, TreePath::Bytes { hash, bytes: bytes ^ 1, mode }, TreePath::Bytes { hash, bytes, mode: mode ^ 0o111 }],
                // A document's pin is its entity, every operation of its version, and its mode.
                TreePath::Document { file, version, mode } => {
                    let more = Version::of(version.heads.iter().copied().chain([OpId::of(&[b"another"])]));
                    vec![TreePath::Document { file: Id::of(TEST, &[b"another file"]), version: version.clone(), mode }, TreePath::Document { file, version: more, mode }, TreePath::Document { file, version, mode: mode ^ 0o111 }]
                }
            };
            for changed in changes {
                let mut other = tree.clone();
                other.insert(path.clone(), changed);
                prop_assert_ne!(tree_hash(&message, &stored(&other)), hashed);
            }
            let mut renamed = tree.clone();
            let entry = renamed.remove(&path).expect("the path");
            renamed.insert(format!("{path}x"), entry);
            // A renamed document is under another name row: the hash changes with it, never with the path's text.
            prop_assert_ne!(tree_hash(&message, &stored(&renamed)), hashed);
        }
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.2.0 d5a7bda0b59c48a96f8d9cf9a46edf1c0ce292707247a9d12fb3acd96e0b6d27");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
