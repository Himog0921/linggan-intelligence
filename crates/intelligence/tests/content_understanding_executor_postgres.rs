//! Historical L2 migrations remain available for replay and readback.
use sha2::{Digest, Sha256};

/// The L2 migrations must stay identical across the file, the runtime applier and
/// the API full-schema fixture ledger; a hand-copied digest drifts silently.
#[test]
fn full_schema_fixtures_record_the_actual_deep_v2_migration_digest() {
    let fixture = include_str!("../../../apps/api/src/local_web/full_schema_fixture.rs");
    let runtime = include_str!("../../../scripts/local-runtime.sh");
    for (id, sql) in [
        (
            "0224_content_understanding_deep_v2",
            include_str!("../../../database/migrations/0224_content_understanding_deep_v2.sql"),
        ),
        (
            "0225_content_understanding_deep_outcome",
            include_str!(
                "../../../database/migrations/0225_content_understanding_deep_outcome.sql"
            ),
        ),
    ] {
        let digest: String = Sha256::digest(sql.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert!(
            fixture.contains(&format!("('{id}','{digest}')")),
            "api fixture migration ledger differs from the actual {id} SQL"
        );
        assert!(
            fixture.contains(&format!("database/migrations/{id}.sql")),
            "api fixture does not load the {id} migration"
        );
        assert!(
            runtime.contains(&format!("apply_migration_once \"{id}\"")),
            "local runtime does not apply the {id} migration"
        );
    }
}


#[allow(dead_code)]
#[path = "../../evidence/tests/support/research_dossier_fixture.rs"]
mod dossier;

#[tokio::test]
#[ignore = "owned PostgreSQL full-schema migration only"]
async fn single_research_schema_retires_legacy_tasks_and_cannot_restart_old_automation() {
    let db = dossier::fixture::proof_database("single_research_schema").await;
    let keys: Vec<(String, String)> = sqlx::query_as(
        "SELECT task_key,lifecycle FROM linggan_ai_task WHERE task_key IN
          ('content_understanding','content_understanding_deep','comment_understanding',
           'comment_problem_consolidation','topic_research','topic_work_research_points')
         ORDER BY task_key",
    ).fetch_all(db.pool()).await.unwrap();
    assert_eq!(keys, [
        ("comment_problem_consolidation".into(), "retired".into()),
        ("comment_understanding".into(), "active".into()),
        ("content_understanding".into(), "retired".into()),
        ("content_understanding_deep".into(), "active".into()),
        ("topic_research".into(), "active".into()),
        ("topic_work_research_points".into(), "retired".into()),
    ]);
    let footprint: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM insights_research_dispatch_approval),
                (SELECT count(*) FROM insights_research_dispatch_active_scope),
                (SELECT count(*) FROM insights_research_dispatch_job),
                (SELECT count(*) FROM linggan_content_understanding_request)",
    ).fetch_one(db.pool()).await.unwrap();
    assert_eq!(footprint, (0, 0, 0, 0));
    sqlx::query("INSERT INTO observation_domain(domain_ref,name) VALUES($1,'SYNTHETIC retirement fixture') ON CONFLICT (domain_ref) DO NOTHING")
        .bind(dossier::DOMAIN).execute(db.pool()).await.unwrap();
    for statement in [
        "INSERT INTO linggan_content_understanding_automation(domain_ref,enabled)
         VALUES($1,true) ON CONFLICT(domain_ref) DO UPDATE SET enabled=true",
        "INSERT INTO linggan_comment_research_automation(domain_ref,enabled,auto_submit,enabled_from,next_run_at)
         VALUES($1,true,true,scope_001_now(),scope_001_now()) ON CONFLICT(domain_ref)
         DO UPDATE SET enabled=true,auto_submit=true,enabled_from=scope_001_now(),next_run_at=scope_001_now()",
        "INSERT INTO linggan_topic_research_automation(domain_ref,enabled)
         VALUES($1,true) ON CONFLICT(domain_ref) DO UPDATE SET enabled=true",
    ] {
        let error = sqlx::query(sqlx::AssertSqlSafe(statement))
            .bind(dossier::DOMAIN).execute(db.pool()).await.unwrap_err();
        assert_eq!(error.as_database_error().and_then(|error| error.code()).as_deref(), Some("23514"));
    }
}
