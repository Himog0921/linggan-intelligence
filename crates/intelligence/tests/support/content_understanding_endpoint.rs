#![allow(dead_code, unused_imports)]
//! Synthetic responses through the real SDK wire; not a model-quality or provider-capability proof.
#[path = "ai_writing_endpoint.rs"]
pub(crate) mod writing_wire;
use writing_wire::note_analysis_response as note_response;

use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use tokio::{
    io::AsyncWriteExt,
    net::TcpListener,
    sync::watch,
    task::{JoinHandle, JoinSet},
};
pub fn text(request: &Value, role: &str) -> String {
    let message = request["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["role"] == role)
        .unwrap();
    let content = &message["content"];
    content
        .as_str()
        .or_else(|| content[0]["text"].as_str())
        .unwrap()
        .into()
}

pub struct Endpoint {
    pub url: String,
    pub requests: Arc<Mutex<Vec<Value>>>,
    pub hold_response: Arc<AtomicBool>,
    pub payment_required: Arc<AtomicBool>,
    pub include_image_readings: Arc<AtomicBool>,
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}
impl Endpoint {
    pub async fn start() -> Self {
        Self::with_draft(draft).await
    }
    pub async fn with_draft(reply: fn(&Value) -> Value) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = requests.clone();
        let hold_response = Arc::new(AtomicBool::new(false));
        let hold = hold_response.clone();
        let payment_required = Arc::new(AtomicBool::new(false));
        let reject = payment_required.clone();
        let include_image_readings = Arc::new(AtomicBool::new(false));
        let image_mode = include_image_readings.clone();
        let (stop, mut stopping) = watch::channel(false);
        let task = tokio::spawn(async move {
            let mut clients = JoinSet::new();
            loop {
                tokio::select! {
                    _ = stopping.changed() => break,
                    socket = listener.accept() => {
                        let (mut socket, _) = socket.unwrap();
                        let recorded = recorded.clone();
                        let reject = reject.clone();
                        let hold = hold.clone();
                        let image_mode = image_mode.clone();
                        clients.spawn(async move {
                            // Reuse the bounded reader, synthetic-credential check and SSE
                            // response (including its actual wire model: synthetic-writing).
                            let request = writing_wire::read(&mut socket).await;
                            let prompt = text(&request, "user");
                            if reject.load(Ordering::SeqCst) {
                                recorded.lock().unwrap().push(request);
                                socket.write_all(b"HTTP/1.1 402 Payment Required\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap();
                                return;
                            }
                            let output = if prompt.contains("ai-probe.synthetic.v1") {
                                json!({"lingganProbe":"ok"})
                            } else {
                                let packet: Value = serde_json::from_str(&prompt).unwrap();
                                if packet["subQuestions"][0]["id"] == "cover_title" {
                                    assert_eq!(packet["subQuestions"].as_array().unwrap().len(), 1);
                                    let materials = packet["materials"].as_array().unwrap();
                                    let title = materials.iter().find(|entry| entry["materialKind"] == "title").unwrap();
                                    let cover = materials.iter().find(|entry| entry["materialKind"] == "cover").unwrap();
                                    assert!(request["messages"].as_array().unwrap().iter().any(|message| {
                                        message["content"].as_array().is_some_and(|content| content.iter().any(|part| part["type"] == "image_url"))
                                    }));
                                    json!({
                                        "subQuestionStatus":[{"id":"cover_title","status":"answered"}],
                                        "findings":[{"id":"F1","answers":["cover_title"],"findingType":"structure",
                                            "assertionKind":"observation","statement":"封面呈现单像素合成图，标题写明底稿验收。",
                                            "basisUnitIds":[],"basisFindingIds":[],"support":[
                                                {"materialRef":title["id"],"excerpt":title["text"]},
                                                {"materialRef":cover["id"],"observation":"一张单像素合成图。"}
                                            ]}]
                                    })
                                } else if let Some(question) = packet["question"].as_str() {
                                    let materials = packet["materials"].as_array().unwrap();
                                    let body = materials
                                        .iter()
                                        .find(|material| {
                                            material["materialKind"] == json!("body")
                                                && material["text"]
                                                    .as_str()
                                                    .is_some_and(|text| text.contains("先摆出材料"))
                                        })
                                        .expect("body material");
                                    let sub_question = packet["subQuestions"][0]["id"].clone();
                                    let reference = if question == "合成无效引用" {
                                        json!("missing")
                                    } else {
                                        body["id"].clone()
                                    };
                                    json!({
                                        "subQuestionStatus":[{"id":sub_question,"status":"answered"}],
                                        "findings":[{
                                            "id":"F1","answers":sub_question,
                                            "findingType":"structure","assertionKind":"observation",
                                            "statement":"作者用材料示范核对步骤。",
                                            "basisUnitIds":["u3"],"basisFindingIds":[],
                                            "support":[{
                                                "materialRef":reference,
                                                "excerpt":body["text"]
                                            }]
                                        }]
                                    })
                                } else if packet["material"]["texts"].is_array() {
                                    let images = packet["material"]["images"].as_array().unwrap();
                                    if !images.is_empty() {
                                        let content = &request["messages"].as_array().unwrap().iter()
                                            .find(|message| message["role"] == "user").unwrap()["content"];
                                        assert_eq!(content.as_array().unwrap().len(), 1 + images.len() * 2);
                                        for (index, image) in images.iter().enumerate() {
                                            assert!(content[1 + index * 2]["text"].as_str().unwrap().starts_with(
                                                &format!("inputCitationId={};", image["citationId"].as_str().unwrap())
                                            ));
                                            assert_eq!(content[2 + index * 2]["type"], "image_url");
                                        }
                                    }
                                    let mut output = reply(&packet);
                                    if image_mode.load(Ordering::SeqCst) {
                                        output["imageReadings"] = json!(images.iter().map(|image| json!({
                                            "inputCitationId":image["citationId"], "state":"readable", "text":"合成图片文字"
                                        })).collect::<Vec<_>>());
                                    }
                                    output
                                } else {
                                    assert!(packet["material"]["sources"].is_array());
                                    note_response::response(&packet)
                                }
                            };
                            let mut text = output.to_string();
                            if output.get("core").is_some() {
                                text.push('}');
                            }
                            recorded.lock().unwrap().push(request);
                            while hold.load(Ordering::SeqCst) { tokio::time::sleep(std::time::Duration::from_millis(20)).await; }
                            writing_wire::respond(&mut socket, &text).await;
                        });
                    }
                }
            }
            while let Some(result) = clients.join_next().await {
                result.unwrap();
            }
        });
        Self {
            url,
            requests,
            hold_response,
            payment_required,
            include_image_readings,
            stop,
            task,
        }
    }
    pub async fn finish(self) {
        self.stop.send_replace(true);
        self.task.await.unwrap();
    }
}

pub fn draft(packet: &Value) -> Value {
    let source = packet["material"]["texts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["kind"] == "body")
        .unwrap();
    let quote = source["text"].as_str().unwrap();
    assert!(!quote.is_empty() && quote.chars().count() <= 500);
    let images = packet["material"]["images"].as_array().unwrap();
    let vision: Vec<_> = images.iter().enumerate().map(|(i, image)| json!({
        "id": format!("ev_image{}", i + 1), "inputCitationId": image["citationId"],
        "modelQuote": null, "observation": "合成单像素图片，无额外可读内容。", "speakerRole": "unknown"
    })).collect();
    let contributions: Vec<_> = images.iter().enumerate().map(|(i, image)| json!({
        "inputCitationId": image["citationId"], "status": "no_new_information",
        "summary": "合成空白图片没有新增信息。", "unitIds": [], "evidenceRefs": [format!("ev_image{}", i + 1)]
    })).collect();
    json!({
        "core": {
            "summary": {"text":"合成材料说明步骤，仅验证数据链路。","unitIds":["u2","u3"]},
            "contentType":"practical_guide", "mainTopicUnitId":"u2",
            "knowledgeUnits":[
                {"id":"u1","unitType":"discussion","statement":"合成流程的背景。","assertionKind":"observation","speakerRole":"author","evidenceRefs":["ev1"]},
                {"id":"u2","unitType":"discussion","statement":"合成材料的主要步骤。","assertionKind":"interpretation","speakerRole":"unknown","evidenceRefs":["ev1"]},
                {"id":"u3","unitType":"provision","statement":"先摆出材料，再按步骤核对。","assertionKind":"author_claim","speakerRole":"author","evidenceRefs":["ev1"]}
            ],
            "candidateLabels":[{"dimension":"offered_value","label":"合成流程","retrievalUse":"只检索合成流程测试。","unitIds":["u3"]}]
        },
        "imageContributions":contributions,
        "evidenceCandidates":{
            "text":[
                {"id":"ev1","inputCitationId":source["citationId"],"quote":quote},
                {"id":"ev_unused","inputCitationId":source["citationId"],"quote":format!("{quote}”")}
            ],
            "vision":vision
        }
    })
}
