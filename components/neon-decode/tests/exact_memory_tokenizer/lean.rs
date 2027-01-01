// SPDX-License-Identifier: Apache-2.0
//! The tokenizer contract exercised through the same JSON loader as exact memory.
//! The hand-computed corpus ids are carried forward from the original Python cross-check.
use super::{load, tokenizers, Tokenizer};
use neon_decode::exact_memory::EntryKind::{Absent, Exact, Inexact};
use serde_json::{json, Value};

const QWEN: &str = r"(?i:'s|'t|'re|'ve|'m|'ll|'d)|[^\r\n\p{L}\p{N}]?\p{L}+|\p{N}| ?[^\s\p{L}\p{N}]+[\r\n]*|\s*[\r\n]+|\s+(?!\S)|\s+";
const GPT2: &str = r"'s|'t|'re|'ve|'m|'ll|'d| ?\p{L}+| ?\p{N}+| ?[^\s\p{L}\p{N}]+|\s+(?!\S)|\s+";

fn encoded(tok: &Tokenizer, cases: &[(&str, &[u32])]) {
    for &(text, expected) in cases {
        assert_eq!(tok.encode(text).unwrap(), expected, "{text:?}");
        assert_eq!(tok.encode_first(text).unwrap(), expected.first().copied(), "{text:?}");
    }
}

#[test]
fn encode_first_is_the_first_id_of_encode() {
    let tok = load(&json!({
        "added_tokens":[{"id":100,"content":"<|im_end|>","special":true},{"id":101,"content":"<tool_call>"}],
        "normalizer":{"type":"NFC"},
        "pre_tokenizer":{"type":"Sequence","pretokenizers":[
            {"type":"Split","pattern":{"Regex":QWEN},"behavior":"Isolated","invert":false},
            {"type":"ByteLevel","add_prefix_space":false,"trim_offsets":false,"use_regex":false}]},
        "post_processor":{"type":"TemplateProcessing","single":[{"Sequence":{"id":"A"}}],"pair":[],"special_tokens":{}},
        "model":{"type":"BPE","continuing_subword_prefix":"","end_of_word_suffix":"",
            "vocab":{"h":1,"e":2,"l":3,"o":4,"he":5,"hell":6,"hello":7,"hel":8,
                "Ġ":10,"Ġw":11,"w":12,"r":13,"d":14,"Ġwo":16,"Ġwor":17,"Ġworl":18,"Ġworld":19,
                "1":20,"2":21,"3":22,"4":23,"5":24,"n":30,"do":31,"don":32,"t":33,"'t":34,"'":35,"Ċ":40},
            "merges":[["h","e"],["he","l"],["hel","l"],["hell","o"],["Ġ","w"],["Ġw","o"],
                ["Ġwo","r"],["Ġwor","l"],["Ġworl","d"],["d","o"],["do","n"],["'","t"]]}
    }));
    encoded(
        &tok,
        &[
            ("hello world", &[7, 19]),
            ("hello<|im_end|>world", &[7, 100, 12, 4, 13, 3, 14]),
            ("<tool_call>hello", &[101, 7]),
            ("<tool_call>", &[101]),
            ("don't", &[32, 34]),
            ("12345", &[20, 21, 22, 23, 24]),
            ("hello  world", &[7, 10, 19]),
            ("hello\nworld", &[7, 40, 12, 4, 13, 3, 14]),
            ("", &[]),
            ("  hello", &[10, 10, 7]),
            ("\n\nhello", &[40, 40, 7]),
            ("'t hello", &[34, 10, 7]),
        ],
    );
    assert!(tok.encode("Hello").is_err());
    assert!(tok.encode("hello Hello").is_err());
    assert_eq!(tok.encode_first("hello Hello").unwrap(), Some(7));
}

#[test]
fn contractions_and_marks_control_which_merges_can_cross_a_boundary() {
    let split = |regex| {
        load(&json!({
            "pre_tokenizer":{"type":"Split","pattern":{"Regex":regex},"behavior":"Isolated"},
            "model":{"type":"BPE","vocab":{"'":1,"ſ":2,"o":3,"u":4,"n":5,"d":6,"'ſ":7,"'ſo":8,"a":9,"ิ":10,"aิ":11},
                     "merges":["' ſ","'ſ o","a ิ"]}
        }))
    };
    encoded(&split(GPT2), &[("'ſound", &[1, 2, 3, 4, 5, 6]), ("aิ", &[9, 10])]);
    encoded(&split(QWEN), &[("'ſound", &[7, 3, 4, 5, 6]), ("aิ", &[9, 10])]);
    encoded(&split(tokenizers::QWEN35_SPLIT), &[("'ſound", &[7, 3, 4, 5, 6]), ("aิ", &[11])]);
}

#[test]
fn gemma_and_gpt2_whitespace_and_bytes() {
    let gemma = load(&json!({
        "added_tokens":[{"id":100,"content":"<bos>","special":true}],
        "normalizer":{"type":"Replace","pattern":{"String":" "},"content":"▁"},
        "pre_tokenizer":{"type":"Split","pattern":{"String":" "},"behavior":"MergedWithPrevious","invert":false},
        "post_processor":{"type":"TemplateProcessing","single":[{"Sequence":{"id":"A"}}],"pair":[],"special_tokens":{}},
        "model":{"type":"BPE","unk_token":"<unk>","fuse_unk":true,"byte_fallback":true,
            "continuing_subword_prefix":null,"end_of_word_suffix":null,
            "vocab":{"<unk>":0,"▁":1,"h":2,"e":3,"l":4,"o":5,"▁h":6,"▁he":7,"▁hel":9,"▁hell":10,
                "▁hello":11,"w":12,"r":13,"d":14,"▁w":15,"▁wo":16,"▁wor":17,"▁worl":18,"▁world":19,
                "<0xC3>":20,"<0xA9>":21},
            "merges":[["▁","h"],["▁h","e"],["▁he","l"],["▁hel","l"],["▁hell","o"],
                ["▁","w"],["▁w","o"],["▁wo","r"],["▁wor","l"],["▁worl","d"]]}
    }));
    encoded(
        &gemma,
        &[
            (" hello world", &[11, 19]),
            ("<bos>hello world", &[100, 2, 3, 4, 4, 5, 19]),
            (" é", &[1, 20, 21]),
            ("é", &[20, 21]),
        ],
    );
    let gpt = load(&json!({
        "pre_tokenizer":{"type":"ByteLevel","add_prefix_space":false,"trim_offsets":false,"use_regex":true},
        "model":{"type":"BPE",
            "vocab":{"h":1,"i":2,"t":3,"e":4,"r":5,"Ġ":6,"hi":7,"Ġt":8,"Ġth":9,"Ġthe":10,
                "Ġther":11,"Ġthere":12,"1":13,"2":14,"3":15},
            "merges":[["h","i"],["Ġ","t"],["Ġt","h"],["Ġth","e"],["Ġthe","r"],["Ġther","e"]]}
    }));
    encoded(&gpt, &[("hi there", &[7, 12]), ("hi  there", &[7, 6, 12]), ("hi 123", &[7, 6, 13, 14, 15])]);
}

#[test]
fn unigram_metaspace_and_unknown_spans() {
    let tok = |byte_fallback, fuse_unk| {
        load(&json!({
            "pre_tokenizer":{"type":"Metaspace","replacement":"▁","prepend_scheme":"always","split":true},
            "model":{"type":"Unigram","unk_id":0,"byte_fallback":byte_fallback,"fuse_unk":fuse_unk,
                "vocab":[["<unk>",-20.0],["▁",-10.0],["▁hello",-1.0],["▁world",-1.0],["▁h",-4.0],
                    ["h",-5.0],["l",-5.0],["o",-5.0],["<0xC3>",-20.0],["<0xA9>",-20.0]]}
        }))
    };
    encoded(
        &tok(true, false),
        &[
            ("hello world", &[2, 3]),
            ("hello", &[2]),
            (" héllo", &[4, 8, 9, 6, 6, 7]),
            ("héllo", &[4, 8, 9, 6, 6, 7]),
            (" hello", &[2]),
            ("▁hello", &[2]),
            ("  hello", &[1, 2]),
        ],
    );
    for fuse in [false, true] {
        encoded(&tok(false, fuse), &[("éé", &[1, 0])]);
    }
    let first = load(&json!({
        "pre_tokenizer":{"type":"Sequence","pretokenizers":[{"type":"WhitespaceSplit"},
            {"type":"Metaspace","replacement":"▁","prepend_scheme":"first","split":true}]},
        "model":{"type":"BPE","vocab":{"▁":1,"a":2,"b":3,"c":4},"merges":[]}
    }));
    encoded(&first, &[("abc abc", &[1, 2, 3, 4, 2, 3, 4])]);
}

#[test]
fn bpe_priority_and_added_token_boundaries() {
    let stale = load(&json!({"model":{"type":"BPE","vocab":{"a":1,"b":2,"c":3,"ab":4,"bc":5,"abc":6},
                                      "merges":["a b","b c","ab c"]}}));
    encoded(&stale, &[("abcabc", &[6, 6])]);
    let cat = load(&json!({
        "added_tokens":[{"id":99,"content":"cat","single_word":true}],
        "pre_tokenizer":{"type":"WhitespaceSplit"},
        "model":{"type":"BPE","vocab":{"c":1,"o":2,"n":3,"a":4,"t":5,"e":6,"ca":8,"cat":9},
                 "merges":[["c","a"],["ca","t"]]}
    }));
    encoded(&cat, &[("concatenate cat", &[1, 2, 3, 9, 6, 3, 4, 5, 6, 99]), ("cat", &[99])]);
    let lower = load(&json!({
        "added_tokens":[{"id":50,"content":"<special>","special":true,"normalized":true}],
        "normalizer":{"type":"Lowercase"},"pre_tokenizer":{"type":"WhitespaceSplit"},
        "model":{"type":"BPE","vocab":{"h":1,"e":2,"l":3,"o":4},"merges":[]}
    }));
    encoded(&lower, &[("HELLO <SPECIAL>", &[1, 2, 3, 3, 4, 50])]);
    let nfc = load(&json!({"normalizer":{"type":"NFC"},
                           "model":{"type":"BPE","vocab":{"é":1,"e":2,"\u{301}":3},"merges":[]}}));
    encoded(&nfc, &[("é", &[1]), ("e\u{301}", &[1])]);
}

#[test]
fn reject_invalid_models_and_unsupported_transforms() {
    assert!(Tokenizer::load(b"not json").is_err());
    let bpe = json!({"type":"BPE","vocab":{"a":0},"merges":[]});
    for spec in [
        json!({"model":{"type":"WordPiece","vocab":{"a":0},"unk_token":"a"}}),
        json!({"model":bpe,"normalizer":{"type":"Precompiled","precompiled_charsmap":"AAAA"}}),
        json!({"model":bpe,"pre_tokenizer":{"type":"Split","pattern":{"Regex":"^foo+$"},"behavior":"Isolated"}}),
        json!({"model":{"type":"BPE","dropout":0.5,"vocab":{"a":0},"merges":[]}}),
    ] {
        assert!(Tokenizer::load(&serde_json::to_vec(&spec).unwrap()).is_err(), "{spec}");
    }
}

fn decoder(spec: Value) -> neon_decode::Result<Tokenizer> {
    let json = json!({"model":{"type":"BPE","merges":[],"vocab":{
        "a":0,"b":1,"▁a▁":2,"▁b":3,"ééxéé":4,"<0xC3>":5,"<0xA9>":6,"<0xFF>":7,
        "Ã":8,"©":9,"Ġ":10,"ab":11}},
        "added_tokens":[{"id":12,"content":"<s>","special":true},{"id":13,"content":"Ġ雪","special":false}],
        "decoder":spec});
    Tokenizer::load(&serde_json::to_vec(&json).unwrap())
}

#[test]
fn reject_unknown_or_malformed_decoder_at_load() {
    for spec in [
        json!({"type":"WordPiece"}),
        json!({"type":"ByteFallback","errors":"ignore"}),
        json!({"type":"Sequence","decoders":[{"type":"Fuse"},{"type":"Mystery"}]}),
        json!({"type":"Sequence","decoders":null}),
        json!({"type":"Replace","pattern":{"Regex":".+"},"content":"_"}),
        json!({"type":"Replace","pattern":{"String":"a","Regex":"b"},"content":""}),
        json!({"type":"Strip","content":"xx","start":1,"stop":0}),
        json!({"type":"Strip","content":"x","start":-1,"stop":0}),
        json!({"type":"Metaspace","replacement":"▁","prepend_scheme":"sometimes"}),
        json!({"type":"ByteLevel","add_prefix_space":1}),
    ] {
        assert!(decoder(spec).err().unwrap().contains("lean decoder"));
    }
}

fn streamed(tok: &Tokenizer, ids: &[u32], skip: bool) -> String {
    let mut stream = tok.stream_decoder(skip);
    let mut text = String::new();
    for &id in ids {
        text.push_str(&stream.push(id).unwrap());
    }
    text.push_str(&stream.finish().unwrap());
    text
}

#[test]
fn streams_match_whole_decodes_including_specials_and_malformed_bytes() {
    let replace = json!({"type":"Replace","pattern":{"String":"ab"},"content":"X"});
    let fuse = json!({"type":"Fuse"});
    let byte = json!({"type":"ByteLevel"});
    let fallback = json!({"type":"ByteFallback"});
    let cases: &[(Value, &[u32], &str)] = &[
        (Value::Null, &[0, 12, 1], "a b"),
        (json!({"type":"Identity"}), &[0, 12, 1], "ab"),
        (json!({"type":"Strip","content":"é","start":2,"stop":1}), &[4, 4], "xéxé"),
        (json!({"type":"Metaspace","replacement":"▁","prepend_scheme":"first"}), &[12, 2, 3], "a b"),
        (json!({"type":"Metaspace","replacement":"▁","add_prefix_space":false}), &[2, 3], " a  b"),
        (json!({"type":"Sequence","decoders":[replace,fuse]}), &[0, 1, 11], "abX"),
        (
            json!({"type":"Sequence","decoders":[fuse,{"type":"Sequence","decoders":[replace]}]}),
            &[0, 1, 11],
            "XX",
        ),
        (json!({"type":"Sequence","decoders":[byte,replace]}), &[0, 1], "X"),
        (fallback.clone(), &[5, 12, 6, 0, 5], "éa�"),
        (fallback, &[5, 6, 7, 1], "���b"),
        (byte, &[8, 12, 9], "é"),
    ];
    for (spec, ids, expected) in cases {
        let tok = decoder(spec.clone()).unwrap();
        assert_eq!(tok.decode(ids, true).unwrap(), *expected, "{spec}");
        assert_eq!(streamed(&tok, ids, true), *expected, "{spec}");
        for skip in [true, false] {
            for n in 0..14u32.pow(3) {
                let ids = [n / 196, n / 14 % 14, n % 14];
                assert_eq!(
                    streamed(&tok, &ids, skip),
                    tok.decode(&ids, skip).unwrap(),
                    "{spec} {ids:?} {skip}"
                );
            }
        }
    }
}

#[test]
fn byte_level_retains_partial_utf8_but_fallback_waits_for_the_run() {
    let bytes = load(&tokenizers::byte_level().json);
    for b in 0..=255u8 {
        let mut out = Vec::new();
        assert_eq!(bytes.continuation_bytes(u32::from(b), &mut out), Exact);
        assert_eq!(out, [b]);
    }
    let tok = decoder(json!({"type":"ByteLevel","add_prefix_space":true})).unwrap();
    let mut stream = tok.stream_decoder(true);
    for (id, expected) in [(10, " "), (8, ""), (12, ""), (9, "é"), (13, "Ġ雪"), (8, ""), (0, "�a"), (8, "")]
    {
        assert_eq!(stream.push(id).unwrap(), expected);
    }
    assert_eq!(stream.finish().unwrap(), "�");
    assert!(stream.push(0).is_err());
    assert!(tok.decode(&[u32::MAX], false).is_err());
    assert_eq!(tok.decode(&[12], false).unwrap(), "<s>");
    let fallback = decoder(json!({"type":"ByteFallback"})).unwrap();
    let mut stream = fallback.stream_decoder(false);
    for (id, expected) in [(5, ""), (6, ""), (0, "éa")] {
        assert_eq!(stream.push(id).unwrap(), expected);
    }
    assert_eq!(stream.finish().unwrap(), "");
}

#[test]
fn continuation_bytes_in_mid_sequence() {
    let byte = json!({"type":"ByteLevel"});
    let fallback = json!({"type":"ByteFallback"});
    let fuse = json!({"type":"Fuse"});
    let space = json!({"type":"Metaspace","replacement":"▁","prepend_scheme":"first"});
    let strip = json!({"type":"Sequence","decoders":[{"type":"Replace","pattern":{"String":"▁"},"content":" "},
        fallback,fuse,{"type":"Strip","content":" ","start":1,"stop":0}]});
    let replace = json!({"type":"Sequence","decoders":[fallback,{"type":"Replace","pattern":{"String":"é"},"content":"e"}]});
    let check = |spec, entries: &[(u32, &[u8])]| {
        let tok = decoder(spec).unwrap();
        assert_eq!(tok.vocab_len(), 14);
        tok.continuation_chain().unwrap();
        for &(id, expected) in entries {
            let mut bytes = Vec::new();
            assert_eq!(tok.continuation_bytes(id, &mut bytes), Exact);
            assert_eq!(bytes, expected);
        }
        assert_eq!(tok.continuation_bytes(99, &mut Vec::new()), Absent);
        tok
    };
    check(byte.clone(), &[(8, &[0xc3]), (10, b" "), (2, "▁a▁".as_bytes())]);
    check(space.clone(), &[(3, b" b"), (2, b" a ")]);
    check(strip, &[(3, b" b"), (5, &[0xc3]), (7, &[0xff])]);
    check(Value::Null, &[(0, b" a")]);
    let tok = check(replace, &[(7, &[0xff]), (4, b"eexee")]);
    for id in [5, 6] {
        assert_eq!(tok.continuation_bytes(id, &mut Vec::new()), Inexact);
    }
    let replace = json!({"type":"Replace","pattern":{"String":"ab"},"content":"X"});
    for ops in [json!([byte, replace]), json!([fuse, replace]), json!([byte, space])] {
        let tok = decoder(json!({"type":"Sequence","decoders":ops})).unwrap();
        assert!(tok.continuation_chain().is_err());
        assert_eq!(tok.continuation_bytes(0, &mut Vec::new()), Inexact);
    }
}
