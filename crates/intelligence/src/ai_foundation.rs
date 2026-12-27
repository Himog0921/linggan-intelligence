//! AI-GEN1 execution boundaries: pure decisions and explicit persisted control.
//! A configured task is not permission to send material, nor proof its handler is connected.
use serde::{Deserialize, Serialize};
pub(crate) mod admission;

// The unit tests exercise all three research paths against the same loopback SDK.
#[cfg(test)]
#[path = "../tests/support/ai_writing_fixture.rs"]
pub(crate) mod writing_fixture;
#[cfg(test)]
#[path = "../tests/support/content_understanding_endpoint.rs"]
pub(crate) mod content_endpoint;
pub mod batch_control;
pub mod batch_store;
pub mod capability;
pub mod catalog;
pub mod comment_research_overview;
pub mod comment_understanding;
pub mod control;
pub mod control_store;
mod creator_account_input;
pub mod creator_account_research;
pub mod creator_research;
pub mod executor;
mod number;
pub mod operating_direction;
pub mod prompt;
pub mod provider_store;
pub mod rounds;
mod selected_collection_scope;
pub mod settings_inputs;
pub mod settings_read;
pub mod skill_binding;
pub mod skill_package;
pub mod skill_store;
pub mod store;
pub mod task_config;
pub mod topic_comment_source;
pub mod topic_g4_shadow;
pub mod topic_research;
pub mod topic_research_automation;
mod topic_research_packet;
pub(crate) mod topic_work_research_points;
pub(crate) use topic_research_packet::ASSIGNMENT_CONTRACT;
pub(crate) use topic_research_packet::assignment_unit::CONTRACT as ASSIGNMENT_UNIT_CONTRACT;
pub mod transport;
pub mod transport_store;
pub mod usage;
pub mod work_comparison;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RuleError {
    #[error("ai_invalid_usage")]
    Usage,
    #[error("ai_arithmetic_overflow")]
    Overflow,
    #[error("ai_invalid_capability")]
    Capability,
    #[error("ai_capacity_unavailable")]
    Capacity,
    #[error("ai_thinking_level_unsupported")]
    Thinking,
    #[error("ai_invalid_round")]
    Round,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TaskKey {
    ContentUnderstanding,
    ContentUnderstandingDeep,
    /// Legacy key retained only to decode historical batch records; the task is retired.
    NoteInterpretation,
    DirectionListDraft,
    DirectionProposal,
    AuthorOrgIdentity,
    WritingAssistant,
    WritingLegacy,
    CreationTitle,
    CreationTemplateReplication,
    ModelProbe,
    OcrRecognition,
    WorkComparison,
    CommentUnderstanding,
    CommentProblemConsolidation,
    OpsTitleLabel,
    TopicResearch,
    TopicWorkResearchPoints,
    TopicResearchExtractReview,
    TopicResearchResolve,
    TopicResearchResolveReview,
    CreatorResearch,
    CreatorAccountResearch,
    CommentEmbedding,
    LegacyCreatorDiscovery,
    LegacyTopicMap,
    LegacyUnclassified,
}
impl TaskKey {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ContentUnderstanding => "content_understanding",
            Self::ContentUnderstandingDeep => "content_understanding_deep",
            Self::NoteInterpretation => "note_interpretation",
            Self::DirectionListDraft => "direction_list_draft",
            Self::DirectionProposal => "direction_proposal",
            Self::AuthorOrgIdentity => "author_org_identity",
            Self::WritingAssistant => "writing_assistant",
            Self::WritingLegacy => "writing_legacy",
            Self::CreationTitle => "creation_title",
            Self::CreationTemplateReplication => "creation_template_replication",
            Self::ModelProbe => "model_probe",
            Self::OcrRecognition => "ocr_recognition",
            Self::WorkComparison => "work_comparison",
            Self::CommentUnderstanding => "comment_understanding",
            Self::OpsTitleLabel => "ops_title_label",
            Self::CommentProblemConsolidation => "comment_problem_consolidation",
            Self::TopicResearch => "topic_research",
            Self::TopicWorkResearchPoints => "topic_work_research_points",
            Self::TopicResearchExtractReview => "topic_research_extract_review",
            Self::TopicResearchResolve => "topic_research_resolve",
            Self::TopicResearchResolveReview => "topic_research_resolve_review",
            Self::CreatorResearch => "creator_research",
            Self::CreatorAccountResearch => "creator_account_research",
            Self::CommentEmbedding => "comment_embedding",
            Self::LegacyCreatorDiscovery => "legacy_creator_discovery",
            Self::LegacyTopicMap => "legacy_topic_map",
            Self::LegacyUnclassified => "legacy_unclassified",
        }
    }
    pub(crate) fn is_retired_topic_stage(self) -> bool {
        matches!(
            self,
            Self::TopicResearchExtractReview
                | Self::TopicResearchResolve
                | Self::TopicResearchResolveReview
        )
    }
    pub fn uses_automatic_brake(self) -> bool {
        matches!(
            self,
            Self::DirectionListDraft | Self::DirectionProposal | Self::AuthorOrgIdentity
        )
    }
}
pub mod invocation_read;
pub mod ocr_recognition;

mod billing_pause;
pub mod content_understanding;
