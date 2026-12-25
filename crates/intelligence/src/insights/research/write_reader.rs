//! The Channel B publisher has already selected a current, authorized target and
//! a persisted, accepted result in this transaction. It can only write P12
//! reader objects. The common ledger checks still revalidate every dependency.
use super::*;

pub(in crate::insights::research) async fn reader_evidence(
    conn: &mut PgConnection,
    change: Option<Uuid>,
    command: &EvidenceCommand,
) -> Result<WriteOutcome> {
    if !command.actor_ref.is_nil() {
        return Ok(WriteOutcome::Rejected("invalid_reader_output"));
    }
    accept_evidence(conn, command, change).await
}

pub(in crate::insights::research) async fn reader_revision(
    conn: &mut PgConnection,
    change: Option<Uuid>,
    domain: Uuid,
    work: Uuid,
    command: &RevisionCommand,
) -> Result<WriteOutcome> {
    if !command.actor_ref.is_nil()
        || command.projection.is_some()
        || !matches!(
            (command.kind.as_str(), command.schema_version.as_str()),
            ("material", "insights-reader-material.v1") | ("task", "insights-reader-task.v1")
        )
        || !matches!(command.origin.as_str(), "computed" | "imported" | "fixture")
    {
        return Ok(WriteOutcome::Rejected("invalid_reader_output"));
    }
    apply_revision(conn, command, change, domain, work).await
}
