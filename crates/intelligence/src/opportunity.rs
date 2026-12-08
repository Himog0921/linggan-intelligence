//! Opportunity metric definitions and period helpers. Thresholds come from the database (R3);
//! this module never embeds a time zone or a period constant.

mod card;
mod commenter_hash;
mod invariants;
mod mentions;
mod metric_definition;
mod platform_time;
mod problem_metrics;
mod stats;
pub mod v2_commands;
pub mod v2_read;
mod v2_refresh;
mod weekly_selection;

pub use card::{
    CARD_BATCH_PROBLEMS, CardError, CardRebuildMode, CardRebuildReport, EvidenceKind,
    EvidenceQuery, OpportunityListQuery, OpportunityReadError, UnparseableObservations, read_card,
    read_card_in_domain, read_card_summary_in_domain, read_evidence, read_evidence_in_domain,
    read_opportunities, rebuild_due_card_batch, rebuild_opportunity_cards,
};
pub(crate) use card::{enqueue_period_index_repairs, enqueue_source_events};
pub use commenter_hash::{COMMENTER_DIGEST_VERSION, CommenterDigest, CommenterDigestError};
pub use invariants::{InvariantCheck, InvariantReport, check_invariants};
pub use mentions::{
    MentionEligibilityCount, MentionProblemReconciliation, MentionSyncError, MentionSyncReport,
    project_comment_mentions_for_domain, sync_comment_mentions, sync_comment_mentions_for_domain,
};
pub use metric_definition::{
    OpportunityMetricDefinition, OpportunityMetricError, OpportunityMetricParams, Period,
    PeriodBasis, WeekStart, load_current_metric_definition,
};
pub use platform_time::{
    DisplayTextAgreement, DisplayTextMismatch, PlatformTimeCoverageRow, PlatformTimeProjection,
    PlatformTimeReport, current_as_of, project_comment_platform_times, read_platform_time_report,
};
pub use problem_metrics::{
    CreatorDensity, CreatorDensityGroup, CreatorWindowExclusions, MetricCalculationError,
    MetricChangeReport, MetricExclusion, MetricIdentityConflicts, MetricPeriod,
    MetricRebuildReport, RebuildMode, queue_metric_changes, rebuild_problem_metrics,
    sort_creator_density_group,
};
pub use stats::{
    EvidenceTier, Interval, StatsError, TierInput, TierParams, evidence_tier, rate_per_1k,
    wilson_interval,
};
pub(crate) use v2_refresh::{mark_v2_projection_pending, refresh_v2_snapshot};
pub(crate) use weekly_selection::tick_weekly_selection;
