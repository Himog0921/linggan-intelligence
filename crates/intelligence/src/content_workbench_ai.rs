//! Explicit single-call writing suggestions. Reading/saving never enters this executor.
use crate::{
    content_workbench::{self, types::*},
    content_workbench_sources as sources,
};
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;
pub const METHOD: &str = "content-workbench-writing.v2";
pub const TITLE_METHOD: &str = "creation-title.v1";
#[derive(Debug, thiserror::Error)]
pub enum AiError {
    #[error("creation_ai_invalid")]
    Invalid,
    #[error("creation_ai_stale")]
    Stale,
    #[error("creation_ai_target_changed")]
    TargetChanged,
    #[error("creation_ai_not_found")]
    NotFound,
    #[error("creation_ai_conflict")]
    Conflict,
    #[error("creation_ai_source_unavailable")]
    Source,
    #[error("creation_ai_material_quote_forbidden")]
    MaterialQuoteForbidden,
    #[error("creation_ai_model_unavailable")]
    Model,
    #[error("creation_ai_input_limit")]
    InputLimit,
    #[error("creation_ai_admission_denied")]
    AdmissionDenied(Vec<String>),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}
impl From<crate::ai_foundation::store::FoundationError> for AiError {
    fn from(error: crate::ai_foundation::store::FoundationError) -> Self {
        use crate::ai_foundation::store::FoundationError as F;
        match error {
            F::Database(e) => Self::Database(e),
            F::Conflict => Self::Stale,
            F::Invalid | F::Rule(_) => Self::Invalid,
            F::NotFound => Self::NotFound,
            F::AdmissionDenied(reasons) => Self::AdmissionDenied(reasons),
            _ => Self::Model,
        }
    }
}
impl AiError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Invalid => "creation_ai_invalid",
            Self::Stale => "creation_ai_stale",
            Self::TargetChanged => "creation_ai_target_changed",
            Self::NotFound => "creation_ai_not_found",
            Self::Conflict => "creation_ai_conflict",
            Self::Source => "creation_ai_source_unavailable",
            Self::MaterialQuoteForbidden => "creation_ai_material_quote_forbidden",
            Self::Model => "creation_ai_model_unavailable",
            Self::InputLimit => "creation_ai_input_limit",
            Self::AdmissionDenied(_) => "creation_ai_admission_denied",
            Self::Database(_) => "creation_ai_unavailable",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum WritingAction {
    Draft,
    RewriteSelection,
    PageCopy,
    TitleIdeas,
}
impl WritingAction {
    pub(crate) fn task(&self) -> crate::ai_foundation::TaskKey {
        if *self == Self::TitleIdeas {
            crate::ai_foundation::TaskKey::CreationTitle
        } else {
            crate::ai_foundation::TaskKey::WritingLegacy
        }
    }
    pub(crate) fn method(&self) -> &'static str {
        if *self == Self::TitleIdeas {
            TITLE_METHOD
        } else {
            METHOD
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RewriteSelection {
    pub paragraph_id: Uuid,
    pub start: usize,
    pub end: usize,
    pub text_hash: String,
}
fn selected_text<'a>(
    paragraph: &'a Paragraph,
    selection: &RewriteSelection,
) -> Result<String, AiError> {
    let selected: String = paragraph
        .text
        .chars()
        .skip(selection.start)
        .take(selection.end.saturating_sub(selection.start))
        .collect();
    if paragraph.id != selection.paragraph_id
        || selection.start >= selection.end
        || selection.end > paragraph.text.chars().count()
        || sources::text_hash(&selected) != selection.text_hash
    {
        return Err(AiError::Invalid);
    }
    Ok(selected)
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewRequest {
    /// New draft previews opt in; stored previews without this field retain their exact payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_context_excerpt_ids: Option<Vec<Uuid>>,
    #[serde(default)]
    pub selection: Option<RewriteSelection>,
    pub preview_ref: Uuid,
    pub work_ref: Uuid,
    pub expected_revision: Uuid,
    pub action: WritingAction,
    pub config_ref: Uuid,
    pub citations: Vec<Citation>,
    pub paragraph_ids: Vec<Uuid>,
    pub instruction: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExecuteRequest {
    pub request_id: Uuid,
    pub preview_ref: Uuid,
    pub expected_revision: Uuid,
    pub confirmed_input_hash: String,
    pub budget_tokens: i64,
    pub confirmed: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SuggestedParagraph {
    pub paragraph_id: Option<Uuid>,
    pub text: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SuggestedPage {
    pub page_id: Option<Uuid>,
    pub heading: String,
    pub body: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WritingSuggestion {
    pub title: Option<String>,
    pub paragraphs: Vec<SuggestedParagraph>,
    pub pages: Vec<SuggestedPage>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdoptRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_edits: Option<Vec<DraftParagraphEdit>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rewrite_text: Option<String>,
    pub request_id: Uuid,
    pub expected_revision: Uuid,
    pub paragraph_indices: Option<Vec<usize>>,
    pub page_indices: Option<Vec<usize>>,
    pub adopt_title: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DraftParagraphEdit {
    pub index: usize,
    pub text: String,
}

mod adoption;
mod material_quotes;
pub use adoption::{AdoptTitleRequest, TitleKind};
use material_quotes::validate_material_quotes;
pub(crate) mod execution;
mod queue;
mod read;
mod title;

pub async fn readiness(db: &Database) -> Result<Value, AiError> {
    queue::readiness(db, crate::ai_foundation::TaskKey::WritingLegacy).await
}

pub async fn title_readiness(db: &Database) -> Result<Value, AiError> {
    queue::readiness(db, crate::ai_foundation::TaskKey::CreationTitle).await
}

fn instruction_valid(r: &PreviewRequest) -> bool {
    r.draft_context_excerpt_ids
        .as_ref()
        .is_none_or(|ids| r.action == WritingAction::Draft && ids.len() <= 50)
        && r.instruction.chars().count() <= 2000
        && r.citations.len() <= 50
        && r.paragraph_ids.len() <= 200
        && r.selection.as_ref().is_none_or(|selection| {
            r.action == WritingAction::RewriteSelection
                && r.paragraph_ids == vec![selection.paragraph_id]
        })
        && (r.action != WritingAction::RewriteSelection || !r.paragraph_ids.is_empty())
}
/// Include a card only when its exact source citation was selected for this draft preview.
fn selected_draft_cards<'a>(
    doc: &'a WorkDocument,
    request: &PreviewRequest,
) -> impl Iterator<Item = (&'a CanvasBlock, &'a Citation)> {
    doc.canvas.iter().filter_map(|card| {
        let ids = request.draft_context_excerpt_ids.as_ref()?;
        let excerpt = doc
            .excerpts
            .iter()
            .find(|excerpt| Some(excerpt.id) == card.excerpt_id && ids.contains(&excerpt.id))?;
        request
            .citations
            .contains(&excerpt.citation)
            .then_some((card, &excerpt.citation))
    })
}

/// Corresponds to the canonical source blocks sent in materials, which include
/// the original block even when a request supplies only an excerpt of it.
fn restricted_draft_materials(
    doc: &WorkDocument,
    request: &PreviewRequest,
) -> std::collections::HashSet<String> {
    if request.action != WritingAction::Draft {
        return Default::default();
    }
    let sent: std::collections::HashSet<_> =
        request.citations.iter().map(quote_source_key).collect();
    doc.canvas
        .iter()
        .filter(|card| {
            matches!(
                card.group,
                CanvasGroup::ReferenceOnly | CanvasGroup::Counterexample
            )
        })
        .filter_map(|card| {
            doc.excerpts
                .iter()
                .find(|excerpt| Some(excerpt.id) == card.excerpt_id)
        })
        .map(|excerpt| quote_source_key(&excerpt.citation))
        .filter(|key| sent.contains(key))
        .collect()
}

// Version and block identity are stable across equivalent timestamps and optional work refs.
fn quote_source_key(citation: &Citation) -> String {
    json!([
        citation.source_kind,
        citation.source_ref,
        citation.field,
        citation.source_version,
        citation.block_ref,
    ])
    .to_string()
}

async fn draft_template_steps(
    tx: &mut Transaction<'_, Postgres>,
    doc: &WorkDocument,
    request: &PreviewRequest,
) -> Result<Option<Vec<crate::creation_assets::StructuralStep>>, AiError> {
    if request.draft_context_excerpt_ids.is_none() || request.action != WritingAction::Draft {
        return Ok(None);
    }
    let Some(selection) = &doc.writing_template else {
        return Ok(None);
    };
    // Source validation traverses the template's original revision. Keep that large
    // future out of the shared preview/status futures used by every writing action.
    Box::pin(
        crate::creation_assets::templates::approved_writing_steps_in(
            tx,
            request.work_ref,
            selection,
        ),
    )
    .await
    .map_err(|error| match error {
        content_workbench::WorkbenchError::Database(error) => AiError::Database(error),
        _ => AiError::Source,
    })?
    .map(Some)
    .ok_or(AiError::Source)
}

/// Inspect only text actually sent by this action, against already known exact Citation text.
fn outbound_known_citations(
    doc: &WorkDocument,
    request: &PreviewRequest,
) -> Result<Vec<Citation>, AiError> {
    let mut texts = vec![
        doc.title.clone(),
        doc.angle.clone(),
        request.instruction.clone(),
    ];
    texts.extend(doc.outline.iter().cloned());
    for paragraph in doc.paragraphs.iter().filter(|p| {
        request.action != WritingAction::RewriteSelection || request.paragraph_ids.contains(&p.id)
    }) {
        texts.push(if let Some(selection) = &request.selection {
            selected_text(paragraph, selection)?
        } else {
            paragraph.text.clone()
        });
    }
    let selected_notes: std::collections::HashSet<_> = selected_draft_cards(doc, request)
        .map(|(card, _)| {
            texts.push(card.note.clone());
            card.id
        })
        .collect();
    let mut citations = request.citations.clone();
    for usage in &doc.uses {
        if let UseTarget::CanvasNote { canvas_id } = usage.target
            && selected_notes.contains(&canvas_id)
            && let Some(excerpt) = doc.excerpts.iter().find(|e| Some(e.id) == usage.excerpt_id)
            && !citations.contains(&excerpt.citation)
        {
            citations.push(excerpt.citation.clone());
        }
    }
    // Derived text may contain no verbatim source words; carry the explicitly recorded
    // lineage when that target is part of the next model input.
    for derived in &doc.derived_sources {
        let sent = match &derived.target {
            UseTarget::Title | UseTarget::Angle | UseTarget::Outline { .. } => true,
            UseTarget::CanvasNote { canvas_id } => selected_notes.contains(canvas_id),
            UseTarget::Paragraph { paragraph_id } => {
                request.action != WritingAction::RewriteSelection
                    || request.paragraph_ids.contains(paragraph_id)
            }
            _ => false,
        };
        if sent && !citations.contains(&derived.citation) {
            citations.push(derived.citation.clone());
        }
    }
    for excerpt in &doc.excerpts {
        if excerpt
            .selected_text
            .as_ref()
            .is_some_and(|raw| !raw.is_empty() && texts.iter().any(|text| text.contains(raw)))
            && !citations.contains(&excerpt.citation)
        {
            citations.push(excerpt.citation.clone());
        }
    }
    Ok(citations)
}
/// The first erasable AI path only rewrites the existing paragraph belonging to one experience.
/// Other actions remain closed until their output targets have equivalent erasure support.
fn protected_experience(
    doc: &WorkDocument,
    request: &PreviewRequest,
) -> Result<Option<Uuid>, AiError> {
    if !doc.experience_gaps.is_empty() {
        return Err(AiError::Source);
    }
    if doc.experience_slots.is_empty() {
        return Ok(None);
    }
    if request.action != WritingAction::RewriteSelection
        || doc.experience_slots.len() != 1
        || request.paragraph_ids != vec![doc.experience_slots[0].paragraph_id]
    {
        return Err(AiError::Source);
    }
    Ok(Some(doc.experience_slots[0].experience_ref))
}
/// A publication can be inspected manually, but neither a ledger citation
/// nor a published draft revision may be passed to a model or reused as a result.
async fn contains_publication(
    tx: &mut Transaction<'_, Postgres>,
    revision: Uuid,
    citations: &[Citation],
) -> Result<bool, AiError> {
    if citations
        .iter()
        .any(|c| c.source_kind == SourceKind::OpsPublication)
    {
        return Ok(true);
    }
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM linggan_creation_publication_link WHERE revision_ref=$1)",
    )
    .bind(revision)
    .fetch_one(&mut **tx)
    .await?)
}

async fn inputs_in(
    tx: &mut Transaction<'_, Postgres>,
    r: &PreviewRequest,
) -> Result<(Revision, Value, String, Vec<String>), AiError> {
    let (domain, revision) = content_workbench::read_revision_in(tx, r.work_ref, None)
        .await
        .map_err(|_| AiError::NotFound)?;
    content_workbench::topic_handoff::qualify_outbound_in(
        tx,
        domain,
        &revision.document,
        &r.instruction,
    )
    .await
    .map_err(|_| AiError::Source)?;
    let protected = protected_experience(&revision.document, r)?;
    if protected.is_some()
        && !content_workbench::experience_fragments_available_in(
            tx,
            revision.id,
            &revision.document,
        )
        .await
        .map_err(|_| AiError::Source)?
    {
        return Err(AiError::Source);
    }
    if revision.id != r.expected_revision {
        return Err(AiError::Stale);
    }
    if !instruction_valid(r)
        || r.paragraph_ids
            .iter()
            .any(|id| !revision.document.paragraphs.iter().any(|p| p.id == *id))
    {
        return Err(AiError::Invalid);
    }
    if r.draft_context_excerpt_ids.as_ref().is_some_and(|ids| {
        ids.iter().any(|id| {
            !revision
                .document
                .excerpts
                .iter()
                .any(|excerpt| excerpt.id == *id && r.citations.contains(&excerpt.citation))
        })
    }) {
        return Err(AiError::Invalid);
    }
    let outbound = outbound_known_citations(&revision.document, r)?;
    if contains_publication(tx, revision.id, &outbound).await? {
        return Err(AiError::Source);
    }
    for citation in outbound {
        sources::validate_citation_in_domain(tx, &citation, domain)
            .await
            .map_err(|_| AiError::Source)?;
    }
    let mut materials = Vec::new();
    let mut material_indexes = std::collections::BTreeMap::new();
    let restricted_materials = restricted_draft_materials(&revision.document, r);
    let mut restricted = Vec::new();
    for c in &r.citations {
        let v = sources::validate_citation_in_domain(tx, c, domain)
            .await
            .map_err(|_| AiError::Source)?;
        if restricted_materials.contains(&quote_source_key(c)) {
            material_quotes::collect(&mut restricted, &v);
        }
        append_canonical_material(&mut materials, &mut material_indexes, c, v)?;
    }
    if let Some(selection) = &r.selection {
        let paragraph = revision
            .document
            .paragraphs
            .iter()
            .find(|p| p.id == selection.paragraph_id)
            .ok_or(AiError::Invalid)?;
        selected_text(paragraph, selection)?;
    }
    let paragraphs: Vec<_> = revision
        .document
        .paragraphs
        .iter()
        .filter(|p| r.action != WritingAction::RewriteSelection || r.paragraph_ids.contains(&p.id))
        .map(|p| {
            let text = if let Some(selection) = &r.selection {
                selected_text(p, selection)?
            } else {
                p.text.clone()
            };
            Ok(json!({"id":p.id,"text":text}))
        })
        .collect::<Result<Vec<_>, AiError>>()?;
    let mut payload = json!({"action":r.action,"title":revision.document.title,"angle":revision.document.angle,"outline":revision.document.outline,"paragraphs":paragraphs,"selection":r.selection,"pages":revision.document.pages.iter().map(|p|json!({"pageId":p.id,"kind":p.kind})).collect::<Vec<_>>(),"materials":materials,"authorInstruction":r.instruction});
    if r.draft_context_excerpt_ids.is_some() {
        let doc = &revision.document;
        let steps = draft_template_steps(tx, doc, r).await?;
        let cards: Vec<_> = selected_draft_cards(doc, r)
            .map(|(card, citation)| json!({"citation":citation,"purpose":card.group,"note":card.note}))
            .collect();
        payload["draftContext"] = json!({
            "writingTemplate": doc.writing_template.as_ref().zip(steps).map(|(selection, steps)|
                json!({"code":selection.code,"revision":selection.revision,"steps":steps})),
            "materialCards": cards,
            "materialGuidance": "按材料卡的用途和思路使用对应材料。reference_only 仅供理解，counterexample 仅用于识别应避免的写法。不要把两类材料的原话写进正文。不得把参考经历当作该账号的亲身经历。"
        });
    }
    let hash = sources::text_hash(
        &json!([
            r.action.method(),
            r.expected_revision,
            r.config_ref,
            &payload
        ])
        .to_string(),
    );
    Ok((revision, payload, hash, restricted))
}

fn canonical_material_key(citation: &Citation) -> String {
    json!([
        citation.source_kind,
        citation.source_ref,
        citation.work_ref,
        citation.field,
        citation.source_version,
        citation.block_ref,
        citation.as_of
    ])
    .to_string()
}

fn append_canonical_material(
    materials: &mut Vec<Value>,
    indexes: &mut std::collections::BTreeMap<String, usize>,
    citation: &Citation,
    source: sources::ValidatedCitation,
) -> Result<(), AiError> {
    let identity = canonical_material_key(citation);
    if let Some(index) = indexes.get(&identity) {
        let material = &mut materials[*index];
        if material["content"] != source.content
            || material["speaker"] != source.speaker
            || material["issues"] != json!(source.issues)
        {
            return Err(AiError::Source);
        }
        let citations = material["citations"]
            .as_array_mut()
            .expect("canonical citations");
        let value = json!(citation);
        if !citations.contains(&value) {
            citations.push(value);
        }
    } else {
        indexes.insert(identity, materials.len());
        materials.push(json!({"citations":[citation],"content":source.content,
            "speaker":source.speaker,"issues":source.issues}));
    }
    Ok(())
}
pub async fn preview(db: &Database, r: &PreviewRequest) -> Result<Value, AiError> {
    queue::preview(db, r).await
}
pub async fn execute(db: &Database, r: &ExecuteRequest) -> Result<Value, AiError> {
    queue::enqueue(db, r).await
}
pub async fn status(db: &Database, id: Uuid) -> Result<Value, AiError> {
    read::status(db, id).await
}
async fn qualify_frozen_inputs(
    tx: &mut Transaction<'_, Postgres>,
    input: &PreviewRequest,
) -> Result<bool, AiError> {
    let (domain, revision) =
        content_workbench::read_revision_in(tx, input.work_ref, Some(input.expected_revision))
            .await
            .map_err(|_| AiError::NotFound)?;
    match content_workbench::topic_handoff::qualify_outbound_in(
        tx,
        domain,
        &revision.document,
        &input.instruction,
    )
    .await
    {
        Ok(()) => {}
        Err(content_workbench::WorkbenchError::Database(error)) => {
            return Err(AiError::Database(error));
        }
        Err(_) => return Ok(false),
    }
    let protected = match protected_experience(&revision.document, input) {
        Ok(value) => value,
        Err(_) => return Ok(false),
    };
    if protected.is_some()
        && !content_workbench::experience_fragments_available_in(
            tx,
            revision.id,
            &revision.document,
        )
        .await
        .map_err(|_| AiError::Source)?
    {
        return Ok(false);
    }
    match draft_template_steps(tx, &revision.document, input).await {
        Ok(_) => {}
        Err(AiError::Source) => return Ok(false),
        Err(error) => return Err(error),
    }
    let citations = outbound_known_citations(&revision.document, input)?;
    if contains_publication(tx, revision.id, &citations).await? {
        return Ok(false);
    }
    Ok(sources::qualify_citations_in_domain(tx, &citations, domain)
        .await
        .map_err(|_| AiError::Source)?
        .iter()
        .all(|q| q.state == "readable"))
}
pub async fn cancel(db: &Database, id: Uuid) -> Result<Value, AiError> {
    queue::cancel(db, id).await
}

fn validate_suggestion(
    action: &WritingAction,
    value: &str,
    paragraph_ids: &[Uuid],
    page_ids: &[Uuid],
) -> Result<WritingSuggestion, AiError> {
    let output: WritingSuggestion = serde_json::from_str(value).map_err(|_| AiError::Invalid)?;
    if output
        .title
        .as_ref()
        .is_some_and(|s| s.chars().count() > 300)
        || output.paragraphs.len() > 200
        || output.pages.len() > 30
        || output
            .paragraphs
            .iter()
            .any(|p| p.text.is_empty() || p.text.chars().count() > 16000)
        || output
            .pages
            .iter()
            .any(|p| p.heading.chars().count() > 300 || p.body.chars().count() > 16000)
    {
        return Err(AiError::Invalid);
    }
    let mut seen = std::collections::HashSet::new();
    if output
        .paragraphs
        .iter()
        .filter_map(|p| p.paragraph_id)
        .any(|id| !seen.insert(id))
    {
        return Err(AiError::Invalid);
    }
    let mut seen = std::collections::HashSet::new();
    if output
        .pages
        .iter()
        .filter_map(|p| p.page_id)
        .any(|id| !seen.insert(id))
    {
        return Err(AiError::Invalid);
    }
    match action {
        WritingAction::TitleIdeas => return Err(AiError::Invalid),
        WritingAction::Draft if output.paragraphs.is_empty() || !output.pages.is_empty() => {
            return Err(AiError::Invalid);
        }
        WritingAction::RewriteSelection
            if output.paragraphs.is_empty()
                || output
                    .paragraphs
                    .iter()
                    .any(|p| !p.paragraph_id.is_some_and(|id| paragraph_ids.contains(&id)))
                || !output.pages.is_empty() =>
        {
            return Err(AiError::Invalid);
        }
        WritingAction::PageCopy
            if output.pages.is_empty()
                || output
                    .pages
                    .iter()
                    .any(|p| !p.page_id.is_some_and(|id| page_ids.contains(&id)))
                || !output.paragraphs.is_empty() =>
        {
            return Err(AiError::Invalid);
        }
        _ => {}
    }
    let ids: Vec<_> = output
        .paragraphs
        .iter()
        .filter_map(|p| p.paragraph_id)
        .collect();
    if ids.iter().collect::<std::collections::HashSet<_>>().len() != ids.len() {
        return Err(AiError::Invalid);
    }
    Ok(output)
}

pub async fn adopt(db: &Database, id: Uuid, r: &AdoptRequest) -> Result<Value, AiError> {
    adoption::adopt(db, id, r).await
}
pub async fn adopt_title(db: &Database, id: Uuid, r: &AdoptTitleRequest) -> Result<Value, AiError> {
    adoption::adopt_title(db, id, r).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn several_quotes_share_one_full_block_without_dropping_tail_roles_or_issues() {
        let text = format!("{}最后才出现的否定🙂", "完整正文。".repeat(4000));
        let content = json!({"kind":"quote","text":text,"speaker":"other"});
        let issue = json!({"key":"unclear","code":"unclear","message":"归属待确认","resolution":"reading_edit"});
        let source = || sources::ValidatedCitation {
            selected_text: "完整正文。".into(),
            text_hash: "selected".into(),
            speaker: "other".into(),
            content: content.clone(),
            issues: vec![issue.clone()],
        };
        let mut first = Citation {
            block_ref: "work.reading.0".into(),
            as_of: "2026-10-23T00:00:00Z".into(),
            source_kind: SourceKind::Ocr,
            source_ref: Uuid::from_u128(1),
            work_ref: Some(Uuid::from_u128(2)),
            field: SourceField::Ocr,
            source_version: Uuid::from_u128(3).to_string(),
            start: 0,
            end: 5,
            text_hash: "quote-1".into(),
            location: None,
        };
        let mut materials = vec![];
        let mut indexes = std::collections::BTreeMap::new();
        append_canonical_material(&mut materials, &mut indexes, &first, source()).unwrap();
        first.start = 10;
        first.end = 15;
        first.text_hash = "quote-2".into();
        append_canonical_material(&mut materials, &mut indexes, &first, source()).unwrap();
        append_canonical_material(&mut materials, &mut indexes, &first, source()).unwrap();
        assert_eq!(materials.len(), 1);
        assert_eq!(materials[0]["citations"].as_array().unwrap().len(), 2);
        assert_eq!(materials[0]["content"], content);
        assert_eq!(materials[0]["speaker"], "other");
        assert_eq!(materials[0]["issues"][0], issue);
        assert_eq!(
            serde_json::to_string(&materials)
                .unwrap()
                .matches("最后才出现的否定🙂")
                .count(),
            1
        );
    }
    #[test]
    fn writing_contract_never_accepts_research_json() {
        assert!(
            validate_suggestion(
                &WritingAction::Draft,
                r#"{"outcome":"no_signal"}"#,
                &[],
                &[]
            )
            .is_err()
        );
    }
    #[test]
    fn rewrites_preserve_frozen_paragraph_identity() {
        let id = Uuid::new_v4();
        let text =
            json!({"title":null,"paragraphs":[{"paragraphId":id,"text":"改写😀"}],"pages":[]})
                .to_string();
        assert!(validate_suggestion(&WritingAction::RewriteSelection, &text, &[id], &[]).is_ok());
        assert!(
            validate_suggestion(
                &WritingAction::RewriteSelection,
                &text,
                &[Uuid::new_v4()],
                &[]
            )
            .is_err()
        );
    }
}

#[cfg(test)]
pub(crate) async fn assert_handoff_outbound_unavailable(
    tx: &mut Transaction<'_, Postgres>,
    work: Uuid,
    current: Uuid,
    frozen: Uuid,
) {
    let mut request = PreviewRequest {
        draft_context_excerpt_ids: None,
        selection: None,
        preview_ref: Uuid::new_v4(),
        work_ref: work,
        expected_revision: current,
        action: WritingAction::Draft,
        config_ref: Uuid::new_v4(),
        citations: vec![],
        paragraph_ids: vec![],
        instruction: "生成合成草稿".into(),
    };
    assert!(matches!(
        inputs_in(tx, &request).await,
        Err(AiError::Source)
    ));
    request.expected_revision = frozen;
    assert!(!qualify_frozen_inputs(tx, &request).await.unwrap());
}

#[cfg(test)]
pub(crate) async fn assert_handoff_instruction_recheck(
    tx: &mut Transaction<'_, Postgres>,
    work: Uuid,
    current: Uuid,
    quote: &str,
) {
    let mut request = PreviewRequest {
        draft_context_excerpt_ids: None,
        selection: None,
        preview_ref: Uuid::new_v4(),
        work_ref: work,
        expected_revision: current,
        action: WritingAction::Draft,
        config_ref: Uuid::new_v4(),
        citations: vec![],
        paragraph_ids: vec![],
        instruction: "生成合成草稿".into(),
    };
    assert!(inputs_in(tx, &request).await.is_ok());
    assert!(qualify_frozen_inputs(tx, &request).await.unwrap());
    request.instruction = format!("请沿用这个角度：{quote}");
    assert!(matches!(
        inputs_in(tx, &request).await,
        Err(AiError::Source)
    ));
    assert!(!qualify_frozen_inputs(tx, &request).await.unwrap());
}
