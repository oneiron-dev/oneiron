use leaf_analyzer::analyzer::{
    AnalyzerChannel::{self, *},
    AnalyzerContext, AnalyzerMode, LanguageHint, MultilingualAnalyzer, ScriptClass,
    ScriptRunSplitter, Token, TokenKind,
    detect::detect_with_whichlang,
    normalize::normalize_with_offset_map,
};

#[test]
fn stored_field_ids() {
    for (id, channel) in [
        Surface,
        Stem,
        NormalizedOverlay,
        CjkNgram,
        Shingle,
        Synonym,
        Phonetic,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(channel.field_id(), id as u16);
        assert_eq!(AnalyzerChannel::from_field_id(id as u16), Some(channel));
    }
    assert_eq!(AnalyzerChannel::from_field_id(u16::MAX), None);
}

#[test]
fn each_emoji_cluster_keeps_one_position_and_its_original_utf8_span() {
    use TokenKind::{Emoji, Word};
    let analyzer = MultilingualAnalyzer::portable();
    for (clusters, kind) in [
        (&["🦀", "🔥"][..], Emoji),
        (&["👨‍👩‍👧‍👦"], Emoji),
        (&["👍🏽"], Emoji),
        (&["🇺🇦"], Emoji),
        (&["🇺🇦", "🇯🇵"], Emoji),
        // ICU classifies the numeric keycap as one word.
        (&["1️⃣"], Word),
    ] {
        let mut tokens = Vec::new();
        let next = analyzer.analyze(
            &clusters.concat(),
            &AnalyzerContext::for_index(),
            &mut tokens,
        );
        assert_eq!(next as usize, clusters.len());
        assert_eq!(tokens.len(), clusters.len());
        let mut start = 0;
        for (position, &term) in clusters.iter().enumerate() {
            let end = start + term.len() as u32;
            let expected = Token::new(term, start, end, position as u32, Surface, kind);
            assert_eq!(tokens[position], expected);
            assert_eq!(tokens[position].length_increment, 1);
            start = end;
        }
    }
}

#[test]
fn normalized_terms_still_address_original_text() {
    let mut tokens = Vec::new();
    MultilingualAnalyzer::portable().analyze("ＡＢＣ", &AnalyzerContext::for_index(), &mut tokens);
    assert_eq!(
        tokens,
        [Token::new("abc", 0, 9, 0, Surface, TokenKind::Word)]
    );

    let normalize = |text| normalize_with_offset_map(text, &Default::default());
    for (typed, expected) in [
        ("\u{1780}\u{17C1}\u{17B8}", "\u{1780}\u{17BE}"),
        ("\u{1780}\u{17C1}\u{17B6}", "\u{1780}\u{17C4}"),
        ("\u{1780}\u{17BE}\u{17B6}", "\u{1780}\u{17C4}\u{17B8}"),
    ] {
        assert_eq!(normalize(typed).as_str(), expected);
    }
    // COENG RO typed first. Boundaries inside the syllable cover all six scalars.
    let khmer = normalize("\u{179F}\u{17D2}\u{179A}\u{17D2}\u{178F}\u{17B8} ok");
    assert_eq!(
        khmer.as_str(),
        "\u{179F}\u{17D2}\u{178F}\u{17D2}\u{179A}\u{17B8} ok"
    );
    assert_eq!(
        (khmer.remap(0), khmer.remap(3), khmer.remap(19)),
        (0, 0, 19)
    );
    assert_eq!((khmer.remap_end(3), khmer.remap_end(18)), (18, 18));
}

#[test]
fn each_run_uses_its_own_script_and_stemmer() {
    for text in [
        "running",
        "runs",
        &"apple ".repeat(20),
        "she runs every morning before work near the riverbank",
    ] {
        assert_eq!(detect_with_whichlang(text), Some(LanguageHint::En));
    }
    for (text, script) in [
        ("スーパー", ScriptClass::Katakana),
        ("らーめん", ScriptClass::Hiragana),
    ] {
        let runs = ScriptRunSplitter::new().runs(text);
        assert_eq!(runs.len(), 1);
        assert_eq!((runs[0].script, runs[0].as_slice(text)), (script, text));
    }
    for text in ["running とうきょう", "とうきょう running"] {
        let mut out = Vec::new();
        MultilingualAnalyzer::portable().analyze(text, &AnalyzerContext::for_index(), &mut out);
        assert!(
            out.iter().any(|t| t.channel == Stem && &*t.term == "run"),
            "{text}"
        );
    }
}

#[test]
fn japanese_hint_overrides_a_loaded_chinese_dictionary() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir(root.join("zh")).unwrap();
    std::fs::write(root.join("zh/jieba.dict.utf8"), "北京 100 ns\n大学 80 n\n").unwrap();
    let analyzer = MultilingualAnalyzer::discover(&[root.into()]).unwrap();
    assert_eq!(analyzer.chinese().mode(), AnalyzerMode::Morphological);
    for (hint, surface, next) in [
        (LanguageHint::Ja, &["北", "京", "大", "学"][..], 4),
        (LanguageHint::Zh, &["北京", "大学"][..], 3),
    ] {
        let mut tokens = Vec::new();
        let context = AnalyzerContext::for_index().with_language(hint);
        assert_eq!(analyzer.analyze("北京大学", &context, &mut tokens), next);
        let terms = |channel| {
            tokens
                .iter()
                .filter(|t| t.channel == channel)
                .map(|t| t.term.as_ref())
                .collect::<Vec<_>>()
        };
        assert_eq!(terms(Surface), surface);
        assert_eq!(terms(CjkNgram), ["北京", "京大", "大学"]);
        for token in tokens {
            assert_eq!(
                &"北京大学"[token.byte_start as usize..token.byte_end as usize],
                &*token.term
            );
        }
    }
}

#[test]
fn the_class_of_an_ascii_char_is_the_one_its_script_gives() {
    use unicode_script::{Script, UnicodeScript};
    for c in (0..128u8).map(char::from) {
        let expected = match c.script() {
            Script::Latin => ScriptClass::Latin,
            Script::Common => ScriptClass::Common,
            other => panic!("{c:?} is of the script {other:?}"),
        };
        assert_eq!(ScriptClass::from_char(c), expected, "{c:?}");
    }
}

#[test]
fn ascii_casefold_crlf_remap_matches_grapheme_boundaries_at_every_byte() {
    use leaf_analyzer::analyzer::manifest::NormalizationPolicy;
    use leaf_analyzer::analyzer::normalize::normalize_with_offset_map;
    let policy = NormalizationPolicy::default();
    let norm = normalize_with_offset_map("AB\r\nCD", &policy);
    assert_eq!(norm.as_str(), "ab\r\ncd");
    // Byte 3 lies inside the single CRLF grapheme [2, 4): remap rounds down to 2, remap_end rounds up to 4.
    assert_eq!((norm.remap(3), norm.remap_end(3)), (2, 4));
    for off in [0u32, 1, 2, 4, 5, 6] {
        assert_eq!((norm.remap(off), norm.remap_end(off)), (off, off));
    }
}
