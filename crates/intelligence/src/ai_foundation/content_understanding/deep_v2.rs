//! Reuse checks for saved L2 evidence.
use serde::Deserialize;
use serde_json::Value;

pub(crate) const BANNED_PATTERNS: [&str; 14] = [
    "标题要有吸引力",
    "内容要有情绪",
    "结构要清晰",
    "结构清晰",
    "多使用数字",
    "抓住痛点",
    "干货满满",
    "值得学习",
    "层层递进",
    "语言生动",
    "通俗易懂",
    "简洁明了",
    "引人入胜",
    "很有价值",
];
pub(crate) const CAUSAL_PATTERNS: [&str; 11] = [
    "导致",
    "带来流量",
    "带来了大量",
    "之所以火",
    "之所以受欢迎",
    "爆款原因",
    "因此爆",
    "因此获得",
    "必然",
    "一定会",
    "让笔记",
];

/// One finding may answer several sub-questions. Accept a list, or one string such as
/// "Q1,Q3" / "Q1、Q3" (the form models actually write), and keep an ordered, de-duplicated list.
fn answer_ids<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Raw {
        One(String),
        Many(Vec<String>),
    }
    let parts: Vec<String> = match Raw::deserialize(deserializer)? {
        Raw::One(text) => text
            .split(|c: char| c == ',' || c == '，' || c == '、' || c == ';' || c == '；' || c.is_whitespace())
            .map(str::to_string)
            .collect(),
        Raw::Many(list) => list,
    };
    let mut ids = Vec::new();
    for part in parts {
        let id = part.trim().to_string();
        if !id.is_empty() && !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}
pub(crate) fn answers_question(answers: &Value, question: &str) -> bool {
    use serde::de::IntoDeserializer;
    answer_ids(answers.clone().into_deserializer())
        .is_ok_and(|ids| ids.iter().any(|id| id == question))
}

pub(crate) fn reusable_expression_text(value: &str) -> bool {
    non_empty(value)
        && !contains_any(value, &BANNED_PATTERNS)
        && !contains_any(value, &CAUSAL_PATTERNS)
}

fn non_empty(value: &str) -> bool {
    !value.trim().is_empty()
}
fn contains_any(text: &str, patterns: &[&str]) -> bool {
    patterns.iter().any(|pattern| text.contains(pattern))
}
#[cfg(test)]
#[path = "deep_fixture.rs"]
pub(super) mod fixture;
