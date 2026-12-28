//! Shared preflight and execution serializer for the two work research tasks.
use super::{FoundationError, Value};
use crate::ai_foundation::TaskKey;
use serde::Serialize;

pub(crate) fn render(
    task: TaskKey,
    mut system: String,
    instruction: String,
    skill: Option<&str>,
    payload: &mut Value,
) -> Result<(String, String), FoundationError> {
    if let Some(skill) = skill {
        system.push_str("\n\n");
        system.push_str(skill);
    }
    payload
        .as_object_mut()
        .ok_or(FoundationError::Invalid)?
        .entry("instruction")
        .or_insert_with(|| Value::String(instruction));
    let prompt = match task {
        TaskKey::ContentUnderstanding => super::render_prompt(payload),
        TaskKey::ContentUnderstandingDeep => render_deep(payload),
        _ => return Err(FoundationError::Invalid),
    }
    .map_err(|_| FoundationError::Invalid)?;
    Ok((system, prompt))
}

/// Keep method and schema ahead of the work and keep questions behind the shared materials.
fn render_deep(payload: &Value) -> Result<String, serde_json::Error> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct DeepPrompt<'a> {
        research_mode: &'a Value,
        base_mode: &'a Value,
        instruction: &'a Value,
        banned_patterns: &'a Value,
        causal_patterns: &'a Value,
        result_schema: &'a Value,
        core: &'a Value,
        materials: &'a Value,
        question: &'a Value,
        sub_questions: &'a Value,
    }
    serde_json::to_string(&DeepPrompt {
        research_mode: &payload["researchMode"],
        base_mode: &payload["baseMode"],
        instruction: &payload["instruction"],
        banned_patterns: &payload["bannedPatterns"],
        causal_patterns: &payload["causalPatterns"],
        result_schema: &payload["resultSchema"],
        core: &payload["core"],
        materials: &payload["materials"],
        question: &payload["question"],
        sub_questions: &payload["subQuestions"],
    })
}

#[cfg(test)]
#[path = "request_prompt_tests.rs"]
mod tests;
