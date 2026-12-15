//! Opportunity V2 snapshot, weekly selection, commands, pseudonymous mention projection,
//! platform-time projection, and shared Wilson statistics.

mod commenter_hash;
mod invariants;
mod mentions;
mod outcome;
mod platform_time;
mod stats;
pub mod topic_pool;
pub mod v2_commands;
pub mod v2_read;
mod v2_refresh;
mod weekly_selection;

pub use commenter_hash::{COMMENTER_DIGEST_VERSION, CommenterDigest, CommenterDigestError};
pub use invariants::{InvariantCheck, InvariantReport, check_invariants};
pub use mentions::{
    MentionEligibilityCount, MentionProblemReconciliation, MentionSyncError, MentionSyncReport,
    project_comment_mentions_for_domain, sync_comment_mentions, sync_comment_mentions_for_domain,
};
pub use platform_time::{
    DisplayTextAgreement, DisplayTextMismatch, PlatformTimeCoverageRow, PlatformTimeProjection,
    PlatformTimeReport, current_as_of, project_comment_platform_times, read_platform_time_report,
};
pub use stats::{
    EvidenceTier, Interval, StatsError, TierInput, TierParams, evidence_tier, rate_per_1k,
    wilson_interval,
};
pub use topic_pool::{
    BucketCounts, CandidatePoolRefresh, ManualSeedInput, ManualSeedRecord, SourceKind,
    TopicPoolError, TopicPoolPolicy, TopicPoolPolicyUpdate, active_domains, create_manual_seed_in,
    list_manual_seeds_in, refresh_topic_pool_candidates, refresh_topic_pool_candidates_at,
    save_policy_in, withdraw_manual_seed_in,
};
pub(crate) use v2_refresh::{mark_v2_projection_pending, refresh_v2_snapshot};
pub(crate) use weekly_selection::tick_weekly_selection;
pub use weekly_selection::{
    SelectionError,
    manual::{ManualPlacement, submit_manual_seed_in},
    select_week_for_domain,
};
