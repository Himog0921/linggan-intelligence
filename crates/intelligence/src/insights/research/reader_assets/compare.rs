use super::{discovery::Task, publish::Target};
use sqlx::PgConnection;

pub(super) async fn task_comparison(
    conn: &mut PgConnection,
    target: &Target,
    identity: &str,
    task: &Task,
) -> sqlx::Result<String> {
    // The reader frame is already composed when this runs. Require an exact
    // audience, situation and decision before an existing task supplies an angle.
    sqlx::query_scalar(
        "WITH visible AS (
           SELECT DISTINCT ON (o.object_ref) r.object_ref,r.revision,r.payload,r.state
           FROM insights_research_object o
           JOIN insights_research_revision r USING(object_ref)
           JOIN insights_research_event e ON e.after_ref=r.revision_ref AND e.profile_ref IS NOT NULL
           JOIN insights_note_semantic_profile p ON p.profile_ref=e.profile_ref
           JOIN insights_external_scope s ON s.domain_ref=p.domain_ref AND s.content_public_ref=p.subject_ref
           WHERE o.domain_ref=$1 AND o.kind='task' AND o.business_key<>$2
             AND p.domain_ref=$1 AND p.visible AND s.role='primary'
             AND e.event_kind IN ('revision_accepted','projection_rechecked')
             AND btrim(r.payload->>'reader')=$3
             AND (btrim(r.payload->>'scene')=$4 OR btrim(r.payload->>'decision')=$5)
           ORDER BY o.object_ref,r.revision DESC
         ), comp AS (
           SELECT (btrim(v.payload->>'scene')=$4 AND btrim(v.payload->>'decision')=$5) AS exact,
                  (v.state IN ('ready','partial') AND v.payload->>'disposition'<>'hold'
                   AND NOT EXISTS(SELECT FROM insights_research_revision current
                     WHERE current.object_ref=v.object_ref AND current.revision>v.revision)) AS current
           FROM visible v
         )
         SELECT CASE
          WHEN EXISTS(SELECT FROM comp WHERE exact AND current) THEN 'existing'
          WHEN EXISTS(SELECT FROM comp WHERE exact) THEN 'archived'
          WHEN EXISTS(SELECT FROM comp WHERE current) THEN 'adjacent'
          ELSE 'distinct'
         END",
    ).bind(target.domain).bind(identity).bind(task.actor.trim()).bind(task.situation.trim())
     .bind(task.decision.trim()).fetch_one(conn).await
}
