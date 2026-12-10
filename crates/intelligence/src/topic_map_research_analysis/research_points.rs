//! Shared compact author research-points contract for v6 replays and the independent task.
use super::{
    COMPACT_EXTRACT_CONTRACT, ResearchOutput, compact_output_schema, decode_compact_output,
    validate_output,
};
use linggan_evidence::creator_discovery::Fragment;
use serde_json::{Value, json};

pub(crate) const INSTRUCTIONS: &str = "根据本次窗口中可回读的证据生成场景、旅程、回应、内容角度、产品机会和限制。只输出 outputSchema 规定的 research 字段。f 填本次 units[].evidence[].fragmentIndex，q 必须逐字引用对应 text。材料不足以支持场景、角度或机会时相应数组留空，缺少可辨阶段时，j 仍须包含全部六个字段，如 {\"m\":\"unclear\",\"s\":[],\"o\":[],\"p\":\"unknown\",\"r\":\"材料未说明阶段\",\"e\":[]}。s 是明确涉及的阶段列表；p 按已有受众依据填写。rm 为空。";

pub(crate) fn schema() -> Value {
    let mut schema = compact_output_schema();
    let fields = schema["properties"].as_object_mut().unwrap();
    for key in ["contract", "o", "d"] {
        fields.remove(key);
    }
    fields.get_mut("rm").unwrap()["maxItems"] = json!(0);
    schema["required"] = json!(["s", "j", "rm", "a", "p", "l"]);
    schema
}

pub(crate) fn decode(
    mut research: Value,
    source: &ResearchOutput,
    fragments: &[Fragment],
) -> Result<ResearchOutput, &'static str> {
    let fields = research.as_object_mut().ok_or("research_output_required")?;
    if fields
        .keys()
        .any(|k| !matches!(k.as_str(), "s" | "j" | "rm" | "a" | "p" | "l"))
    {
        return Err("output_schema_invalid");
    }
    if !fields
        .get("rm")
        .and_then(Value::as_array)
        .is_some_and(Vec::is_empty)
    {
        return Err("response_commenter_evidence_missing");
    }
    fields.insert("d".into(), json!([]));
    fields.insert("o".into(), json!("analyzed"));
    fields.insert("contract".into(), json!(COMPACT_EXTRACT_CONTRACT));
    let mut projected =
        decode_compact_output(&research.to_string(), fragments).map_err(|e| e.code)?;
    projected.contract = source.contract.clone();
    projected.discussions = source.discussions.clone();
    validate_output(&projected, fragments, &[])?;
    Ok(projected)
}
