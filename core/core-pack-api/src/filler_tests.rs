use crate::{Callers, Declaration, PortCall, VerbDecl, Version};
use core_base::register::Name;

const PLATFORM: Name = Name::new("channels.platform");
const ENCODE: Name = Name::new("channels.platform.encode");

fn pack(verb: VerbDecl) -> Declaration {
    let mut decl = Declaration::new(Name::new("postbox"), Version::new(1, 0, 0));
    decl.verbs = vec![verb];
    decl
}

#[test]
fn g1_a_call_names_one_filler_and_a_verb_says_which_operation_it_fills() {
    let line = PortCall::new(PLATFORM, ENCODE);
    let call = line.clone().filled_by(Name::new("postbox"));
    assert_eq!(call.filler, Some(Name::new("postbox")));
    assert_eq!(call.line(), line);
    assert_ne!(call, line);

    let entry = VerbDecl::read(Name::new("postbox.encode"), Name::new("form.in"), Name::new("form.out"));
    let before = pack(entry.clone().calling(PLATFORM, ENCODE)).encode();
    let has = |bytes: &[u8], word: &[u8]| bytes.windows(word.len()).any(|w| w == word);
    assert!(!has(&before, b"filler") && !has(&before, b"fills"));

    let entry = entry.filling(PLATFORM, ENCODE);
    assert_eq!(entry.fills, Some(line));
    assert_eq!(entry.callers, Callers::CoreOnly);
    let filled = pack(entry.clone());
    assert!(has(&filled.encode(), b"fills"));
    assert_eq!(Declaration::decode(&filled.encode()).unwrap().verbs, [entry]);
    assert_eq!(filled.names_used().iter().filter(|used| used.name == PLATFORM).count(), 1);
}
