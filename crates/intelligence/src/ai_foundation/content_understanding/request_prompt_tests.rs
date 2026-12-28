use super::*;
use crate::{
    ai_foundation::{
        capability::Capability,
        provider_store::OutputMode,
        transport::{PiExecution, ResponseSchema},
    },
    pi_adapter::{PI_PROTOCOL, PiImage, PiRequest},
    research_text::content_hash,
};
use serde_json::json;
use std::collections::BTreeMap;
use uuid::Uuid;

const SYSTEM: &str = include_str!("frozen_r21/system.md");
const CORE: &str = include_str!("frozen_r21/l1.md");
const DEEP: &str = include_str!("frozen_r21/l2.md");
const DESIGN: &str = include_str!("frozen_r21/l2-design.md");
const VALUE: &str = include_str!("frozen_r21/l2-value.md");
const TRANSFER: &str = include_str!("frozen_r21/l2-transfer.md");
const PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

fn candidate(task: TaskKey, payload: &mut serde_json::Value) -> (String, String) {
    let skill = match task {
        TaskKey::ContentUnderstanding => CORE.to_owned(),
        TaskKey::ContentUnderstandingDeep => {
            let mode = payload["baseMode"]
                .as_str()
                .or(payload["researchMode"].as_str());
            let method = match mode {
                Some("content_design") => DESIGN,
                Some("content_value") => VALUE,
                Some("creation_method") => TRANSFER,
                _ => panic!("unexpected method"),
            };
            format!("{DEEP}\n{method}")
        }
        _ => panic!("unexpected work research task"),
    };
    render(
        task,
        SYSTEM.to_owned(),
        String::new(),
        Some(&skill),
        payload,
    )
    .unwrap()
}

#[test]
fn annex_bytes_match_the_frozen_baseline() {
    for (text, digest) in [
        (
            SYSTEM,
            "97339a98ef1d5e5cb907134c04678243f1eb98ad4d155e4729562ac78b0c9656",
        ),
        (
            CORE,
            "ac6b7715550cc61624bafdcf1721465397a1ecb68e4cc17063210fa38127cd45",
        ),
        (
            DEEP,
            "e5783d0fd1552e77b2619b7902fa9fc6a069942fabe009fb55f25e22e8c57c02",
        ),
        (
            DESIGN,
            "549a00ca400687126887c7e294d0acd0b87a2043ab7239f1f417e4738603e13a",
        ),
        (
            VALUE,
            "ab2522cc2db94e73090770b92ef4e5728d9ec1b437dd68f51d524518aded8108",
        ),
        (
            TRANSFER,
            "90019415005c4b603fa1d035264fbc388dae37c465a2256d00b2b2ab5ecd30d6",
        ),
        (
            include_str!("frozen_r21/comment.md"),
            "b5d80b98fb23ade442f6887c6ada8f22dc6b24bb042a0b55245b49bef80597e6",
        ),
        (
            include_str!("frozen_r21/discovery.md"),
            "01af04a5db07865a921eaa3c9001accf113f23185ab1dae88b85732b7aebf672",
        ),
        (
            include_str!("frozen_r21/topic.md"),
            "85b547a0f2459312d1d138d66a2bff51166f225954c4988c3881688508b59584",
        ),
        (
            include_str!("frozen_r21/method-review.md"),
            "0fa3dc67aed0bbbd233a62d2933d8e231ad0ab0f00ce4b211648f63ccbc63606",
        ),
        (
            include_str!("frozen_r21/04-冻结的研究方法与提示词基线.md"),
            "a1a6725d2a57a8ff9f9a746d9d3cea91211f38381cd68d8cacf6aa6272ba72c7",
        ),
    ] {
        assert_eq!(content_hash(text), digest);
    }
}

#[test]
fn system_and_only_the_selected_method_are_assembled() {
    let (system, _) = candidate(TaskKey::ContentUnderstanding, &mut json!({}));
    assert_eq!(system.matches(SYSTEM).count(), 1);
    assert!(system.ends_with(CORE));
    assert!(!system.contains(DEEP));
    for (mode, method) in [
        ("content_design", DESIGN),
        ("content_value", VALUE),
        ("creation_method", TRANSFER),
    ] {
        let (system, _) = candidate(
            TaskKey::ContentUnderstandingDeep,
            &mut json!({"researchMode":mode}),
        );
        assert_eq!(system, format!("{SYSTEM}\n\n{DEEP}\n{method}"));
        assert!(!system.contains(CORE));
    }
    let (system, _) = candidate(
        TaskKey::ContentUnderstandingDeep,
        &mut json!({"researchMode":"custom","baseMode":"creation_method"}),
    );
    assert!(system.ends_with(TRANSFER));
}

fn wire(mode: &str, work: &str, question: &str) -> Vec<u8> {
    use super::super::{deep_manifest::SubQuestion, deep_v2::fixture as deep_v2};
    let questions = [SubQuestion {
        id: "Q1".into(),
        text: question.into(),
    }];
    let mut payload = deep_v2::payload(
        question,
        mode,
        None,
        &questions,
        &json!({"core":{"summary":work,"knowledgeUnits":[]}}),
        &json!([{"id":"M01","materialKind":"body","text":"实际合成段落"},
                 {"id":"image_1","materialKind":"cover","text":null}]),
    );
    let schema = payload["resultSchema"].clone();
    let (system, prompt) = candidate(TaskKey::ContentUnderstandingDeep, &mut payload);
    PiRequest {
        version: PI_PROTOCOL,
        operation: "analyze".into(),
        api: "openai-responses".into(),
        base_url: "http://127.0.0.1:1234/v1".into(),
        local_endpoint: true,
        api_key: "synthetic".into(),
        model_id: "synthetic".into(),
        timeout_ms: 3000,
        max_output_tokens: 512,
        system,
        prompt,
        images: vec![PiImage {
            mime_type: "image/png".into(),
            data: PNG.into(),
        }],
        execution: Some(PiExecution {
            capability_ref: Uuid::nil(),
            limits: Capability {
                context_tokens: 101_024,
                max_output_tokens: 1024,
                max_timeout_seconds: 30,
                thinking_levels: ["high".into()].into(),
            },
            input_token_limit: 100_000,
            thinking_level: "high".into(),
            compat: json!({}),
            thinking_level_map: BTreeMap::new(),
            output_mode: OutputMode::JsonSchema,
            strict_schema: false,
            response_schema: Some(ResponseSchema {
                name: "content_understanding_deep".into(),
                schema,
            }),
        }),
    }
    .wire_bytes()
    .unwrap()
}

fn first_difference(left: &[u8], right: &[u8]) -> usize {
    left.iter()
        .zip(right)
        .take_while(|(left, right)| left == right)
        .count()
}

#[test]
fn actual_pi_envelope_keeps_schema_and_shared_materials_before_questions() {
    let first = wire("content_design", "物件甲", "问题甲");
    let another_work = wire("content_design", "物件乙", "问题甲");
    let another_question = wire("content_design", "物件甲", "问题乙");
    let another_mode = wire("content_value", "物件甲", "问题甲");
    let mode = first_difference(&first, &another_mode);
    let work = first_difference(&first, &another_work);
    let question = first_difference(&first, &another_question);
    assert!(mode < work && work < question);
    let rendered = String::from_utf8(first.clone()).unwrap();
    assert!(mode < rendered.find("\"prompt\"").unwrap());
    assert!(work > rendered.find("resultSchema").unwrap());
    assert!(question > rendered.find("实际合成段落").unwrap());
    assert!(question < rendered.find("\"images\"").unwrap());
    let envelope: serde_json::Value = serde_json::from_slice(&first).unwrap();
    assert_eq!(envelope["images"].as_array().unwrap().len(), 1);
    let payload: serde_json::Value =
        serde_json::from_str(envelope["prompt"].as_str().unwrap()).unwrap();
    assert_eq!(payload["materials"][1]["id"], "image_1");
    assert_eq!(payload["subQuestions"][0]["text"], "问题甲");
    for (label, bytes) in [
        ("不同模式", mode),
        ("不同作品", work),
        ("不同子问", question),
    ] {
        // Only synthetic envelope metadata leaves the test.
        use sha2::{Digest, Sha256};
        let digest: String = Sha256::digest(&first[..bytes])
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        eprintln!("{label} pi_prefix_bytes={bytes} sha256={digest}");
    }
}
