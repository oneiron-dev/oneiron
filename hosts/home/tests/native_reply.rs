#[path = "../src/native/reply.rs"]
mod reply;

use host_home as _;
use pack_model_routing::forms::{
    Failure, FailureClass, Finish, ImageContent, Part, ReasoningKind, SlotAnswer, Terminal,
};

const WIRE: &str = "chat-a";
const ACTION: &str = " \t{\"action\":\"reply\",\"text\":\"hello\"}\r\n";

fn text(value: &str) -> Part {
    Part::Text {
        text: value.into(),
        signature: None,
    }
}

#[test]
fn native_reply() {
    let stop = Terminal {
        finish: Finish::Stop,
        usage: None,
        model_answered: None,
        partial: None,
    };
    let single = |terminal| SlotAnswer::Served {
        parts: vec![text(ACTION)],
        terminal,
    };
    let plain = single(stop.clone());
    assert_eq!(reply::whole(&plain, WIRE), Some(ACTION));
    assert_eq!(reply::whole(&plain, ""), None);
    assert_eq!(reply::whole(&plain, " \t\n"), None);

    let reasoning = Part::Reasoning {
        text: "private".into(),
        signature: None,
        kind: ReasoningKind::Full,
        data: None,
    };
    let prose = "\n  café  \t";
    let mixed = SlotAnswer::Served {
        parts: vec![reasoning.clone(), text(prose), reasoning.clone()],
        terminal: Terminal {
            model_answered: Some(WIRE.into()),
            ..stop.clone()
        },
    };
    assert_eq!(reply::whole(&mixed, WIRE), Some(prose));
    assert_eq!(reply::whole(&mixed, "chat-b"), None);
    assert_eq!(reply::whole(&mixed, "chat-a "), None);

    for finish in [
        Finish::Length,
        Finish::ToolCalls,
        Finish::ContentFiltered,
        Finish::Cancelled,
        Finish::Other {
            name: "unreported".into(),
        },
        Finish::Incomplete,
    ] {
        let answer = single(Terminal {
            finish,
            ..stop.clone()
        });
        assert_eq!(reply::whole(&answer, WIRE), None, "{answer:?}");
    }
    let failure = Failure::of(FailureClass::CutAfterSend);
    let partial = single(Terminal {
        partial: Some(failure.clone()),
        ..stop.clone()
    });
    assert_eq!(reply::whole(&partial, WIRE), None);
    assert_eq!(reply::whole(&SlotAnswer::Failed(failure), WIRE), None);

    let served = |parts| SlotAnswer::Served {
        parts,
        terminal: stop.clone(),
    };
    for parts in [vec![], vec![reasoning], vec![text("")], vec![text(" \n\t")]] {
        let answer = served(parts);
        assert_eq!(reply::whole(&answer, WIRE), None, "{answer:?}");
    }

    let image = ImageContent::Base64 {
        data: "AA==".into(),
    };
    for extra in [
        text("second"),
        text(""),
        Part::ToolCall {
            call_id: "1".into(),
            name: "lookup".into(),
            input: "{}".into(),
            signature: None,
        },
        Part::ToolResult {
            call_id: "1".into(),
            output: "{}".into(),
            is_error: false,
        },
        Part::Image {
            media_type: "image/png".into(),
            image: image.clone(),
        },
        Part::ImageMask {
            media_type: "image/png".into(),
            image,
        },
        Part::Audio {
            media_type: "audio/wav".into(),
            data: "AA==".into(),
        },
        Part::Vector { values: vec![1.0] },
        Part::Score {
            index: 0,
            score: 1.0,
        },
    ] {
        let answer = served(vec![text(ACTION), extra]);
        assert_eq!(reply::whole(&answer, WIRE), None, "{answer:?}");
    }
}
