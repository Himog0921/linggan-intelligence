//! T1.4 standard snapshot, debounce and source-withdrawal proofs.
use super::{database, opportunity_creator_dataset, opportunity_dataset};
use linggan_intelligence::opportunity::{
    CardError, CardRebuildMode, CommenterDigest, check_invariants, rebuild_opportunity_cards,
    sync_comment_mentions, sync_comment_mentions_for_domain,
};
use serde_json::Value;
use uuid::Uuid;

async fn prepare() -> (linggan_storage_postgres::Database, Uuid, CommenterDigest) {
    prepare_with_migrations(super::full_schema_fixture::FULL_MIGRATIONS).await
}

async fn prepare_with_migrations(
    migrations: &str,
) -> (linggan_storage_postgres::Database, Uuid, CommenterDigest) {
    let db = super::database_with_migrations(true, migrations).await;
    sqlx::raw_sql(r#"
      CREATE OR REPLACE FUNCTION scope_001_now() RETURNS timestamptz LANGUAGE sql VOLATILE
      AS $$ SELECT timestamptz '2026-11-10T00:00:00Z' $$;
      ALTER TABLE linggan_material_comment DISABLE TRIGGER USER;
      UPDATE linggan_material_comment SET body_text='SYNTHETIC 原声 '||comment_external_id,body_state='KNOWN'
      WHERE comment_external_id IN ('c-work-0-1','c-work-0-2','c-work-0-3','c-work-0-4');
      ALTER TABLE linggan_material_comment ENABLE TRIGGER USER;
      INSERT INTO linggan_comment_clean_cache(source_ref,cleaner_version,raw_sha256,research_text,clean_state,clean_reasons,created_at)
      SELECT material_ref,'comment-clean.v2',repeat('a',64),body_text,'direct','[]'::jsonb,'2026-11-09T00:00:00Z'
      FROM linggan_material_comment WHERE comment_external_id IN ('c-work-0-1','c-work-0-2','c-work-0-3','c-work-0-4');
      INSERT INTO linggan_material_comment_engagement(material_ref,like_count,like_count_state,parser_version,created_at)
      SELECT material_ref,CASE comment_external_id WHEN 'c-work-0-1' THEN 40 WHEN 'c-work-0-2' THEN 30
        WHEN 'c-work-0-3' THEN 20 ELSE 10 END,'KNOWN','comment-like.v1','2026-11-09T00:00:00Z'
      FROM linggan_material_comment WHERE comment_external_id IN ('c-work-0-1','c-work-0-2','c-work-0-3','c-work-0-4');
    "#).execute(db.pool()).await.unwrap();
    preserve_synthetic_marketing(&db).await;
    (
        db,
        Uuid::parse_str(opportunity_dataset::DOMAIN).unwrap(),
        CommenterDigest::from_key(vec![42; 32]).unwrap(),
    )
}

async fn preserve_synthetic_marketing(db: &linggan_storage_postgres::Database) {
    // D-013 does not classify marketing in v1; the fixed §8.2 fixture contains pre-labelled rows.
    sqlx::raw_sql(r#"
        CREATE FUNCTION synthetic_preserve_marketing() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
          IF OLD.excluded_reason='marketing' AND NEW.excluded_reason IS NULL AND
             NEW.comment_external_id IN ('c-work-0-13','creator-comment-c1-a-58') THEN
            RETURN NULL;
          END IF;
          RETURN NEW;
        END $$;
        CREATE TRIGGER synthetic_preserve_marketing BEFORE UPDATE ON linggan_opportunity_comment_mention
        FOR EACH ROW EXECUTE FUNCTION synthetic_preserve_marketing();
    "#).execute(db.pool()).await.unwrap();
}

async fn p1(db: &linggan_storage_postgres::Database) -> Value {
    sqlx::query_scalar("SELECT payload FROM linggan_opportunity_opportunity_card WHERE problem_ref=md5('metric-problem:1')::uuid")
        .fetch_one(db.pool()).await.unwrap()
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn pending_change_is_a_read_only_stale_flag_for_card_and_list() {
    use linggan_intelligence::opportunity::{OpportunityListQuery, read_card, read_opportunities};
    let (db, domain, digest) = prepare().await;
    let report = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    assert_eq!(
        report.flag_counts.get("not_calibrated"),
        Some(&report.cards_built)
    );
    assert_eq!(
        serde_json::to_value(&report).unwrap()["flagCounts"]["not_calibrated"],
        report.cards_built
    );
    let problem: Uuid = sqlx::query_scalar("SELECT md5('metric-problem:1')::uuid")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let original = p1(&db).await;
    let stale = |value: &Value| {
        value["flags"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|flag| *flag == "stale_read_model")
            .count()
    };
    assert_eq!(stale(&read_card(&db, problem).await.unwrap()), 0);

    let mut gate = db.pool().acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock(linggan_opportunity_card_event_gate_key())")
        .execute(&mut *gate)
        .await
        .unwrap();
    let task = Uuid::new_v4();
    let attempt = Uuid::new_v4();
    let package = Uuid::new_v4();
    let producer = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_runtime_task(task_id,task_spec_hash,task_spec,source,platform,page_type,created_at) VALUES($1,md5($1::text)||md5($1::text||'task'),'{}'::jsonb,'manual','xhs','seed','2026-11-09T23:58:00Z')").bind(task).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_runtime_attempt(attempt_id,task_id,producer_instance_id,started_at) VALUES($1,$2,$3,'2026-11-09T23:58:00Z')").bind(attempt).bind(task).bind(producer).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_runtime_capture_package(package_ref,attempt_id,task_id,producer_instance_id,package_kind,platform,package_hash,observed_at,captured_at,coverage,payload,accepted_at) VALUES($1,$2,$3,$4,'comments','xhs',md5($1::text)||md5($1::text||'package'),'2026-11-09T23:59:00Z','2026-11-09T23:59:00Z','{}','{}','2026-11-09T23:59:00Z')").bind(package).bind(attempt).bind(task).bind(producer).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_runtime_record_disposition(package_ref,record_ordinal,disposition,reason,created_at) VALUES($1,0,'accepted_for_library_content','synthetic','2026-11-09T23:59:00Z')").bind(package).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_material_comment(material_ref,content_public_ref,package_ref,record_ordinal,comment_external_id,root_comment_external_id,parent_comment_external_id,parent_identity_source_field,is_reply,body_text,body_state,author_external_id,observed_at,created_at) SELECT $1,content_public_ref,$2,0,comment_external_id,root_comment_external_id,parent_comment_external_id,parent_identity_source_field,is_reply,body_text,body_state,author_external_id,'2026-11-09T23:59:00Z','2026-11-09T23:59:00Z' FROM linggan_material_comment WHERE comment_external_id='c-work-0-1' LIMIT 1").bind(Uuid::new_v4()).bind(package).execute(db.pool()).await.unwrap();
    sqlx::query(include_str!("../../src/opportunity/card/source_events.sql"))
        .bind(1024_i64)
        .execute(db.pool())
        .await
        .unwrap();
    sqlx::query("SELECT pg_advisory_unlock(linggan_opportunity_card_event_gate_key())")
        .execute(&mut *gate)
        .await
        .unwrap();
    assert_eq!(stale(&read_card(&db, problem).await.unwrap()), 1);
    let list = read_opportunities(&db, domain, &OpportunityListQuery::default())
        .await
        .unwrap();
    let item = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["problem"]["id"] == problem.to_string())
        .unwrap();
    assert_eq!(stale(item), 1);
    assert_eq!(p1(&db).await, original);
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    assert_eq!(stale(&read_card(&db, problem).await.unwrap()), 0);
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn list_orders_by_cross_protocol_mentioners_and_pages_by_position() {
    use linggan_intelligence::opportunity::{OpportunityListQuery, read_opportunities};
    let (db, domain, digest) = prepare().await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let whole = read_opportunities(&db, domain, &OpportunityListQuery::default())
        .await
        .unwrap();
    let expected: Vec<(String, u64)> = whole["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["problem"]["id"].as_str().unwrap().to_owned(),
                item["demand"]["mentionersTotal"].as_u64().unwrap(),
            )
        })
        .collect();
    assert!(
        expected.len() >= 2,
        "the fixture must have several problems"
    );
    assert!(
        expected.windows(2).all(|pair| pair[0].1 >= pair[1].1),
        "D-068: the list is ordered by cross-protocol mentioners, high to low: {expected:?}"
    );
    assert!(expected.windows(2).any(|pair| pair[0].1 > pair[1].1));
    let mut query = OpportunityListQuery {
        limit: Some(1),
        ..Default::default()
    };
    let mut paged = Vec::new();
    loop {
        let page = read_opportunities(&db, domain, &query).await.unwrap();
        let item = &page["items"][0];
        paged.push((
            item["problem"]["id"].as_str().unwrap().to_owned(),
            item["demand"]["mentionersTotal"].as_u64().unwrap(),
        ));
        match page["page"]["nextCursor"].as_str() {
            Some(next) => query.cursor = Some(next.to_owned()),
            None => break,
        }
    }
    assert_eq!(
        paged, expected,
        "one-row pages must walk the same order without gaps or repeats"
    );
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn home_card_and_author_evidence_use_the_same_positive_mentions() {
    use linggan_intelligence::opportunity::{
        EvidenceKind, EvidenceQuery, OpportunityListQuery, read_card, read_card_summary_in_domain,
        read_evidence, read_opportunities,
    };
    let (db, domain, digest) = prepare().await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let list = read_opportunities(
        &db,
        domain,
        &OpportunityListQuery {
            summary: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let home = &list["items"][0];
    let id = Uuid::parse_str(home["problem"]["id"].as_str().unwrap()).unwrap();
    let card = read_card(&db, id).await.unwrap();
    let summary = &card["evidenceSummary"];
    let detail = read_card_summary_in_domain(&db, domain, id).await.unwrap();
    assert_eq!(detail["evidenceSummary"], *summary);
    assert!(detail.get("channel").is_none());
    assert!(detail["demand"].get("groups").is_none());
    let authors = summary["authors"].as_array().unwrap();
    assert!(!authors.is_empty());
    assert!(
        authors
            .iter()
            .all(|author| author["mentioners"].as_u64().unwrap() > 0)
    );
    assert_eq!(
        home["evidenceSummary"]["authors"],
        serde_json::json!(&authors[..authors.len().min(2)])
    );
    assert_eq!(home["evidenceSummary"]["works"], summary["works"]);
    assert_eq!(home["mentionersTotal"], card["demand"]["mentionersTotal"]);
    assert!(home.get("channel").is_none());
    assert!(list.get("weeklyComparisons").is_none());
    let author_page = read_evidence(
        &db,
        id,
        &EvidenceQuery {
            kind: EvidenceKind::CreatorMentions,
            cursor: None,
            limit: Some(1),
        },
    )
    .await
    .unwrap();
    assert_eq!(author_page["items"][0], authors[0]);
    let voices = read_evidence(
        &db,
        id,
        &EvidenceQuery {
            kind: EvidenceKind::Comments,
            cursor: None,
            limit: None,
        },
    )
    .await
    .unwrap();
    let voices = voices["items"].as_array().unwrap();
    assert!(
        voices
            .iter()
            .all(|voice| voice.get("collectionProtocol").is_some())
    );
    assert_eq!(
        voices
            .iter()
            .map(|voice| voice["commentRef"].to_string())
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        voices.len()
    );
    assert!(summary.get("sourceRefs").is_none());
    assert_summary_withdrawn_with_off_preview_source(&db, id, &card, voices).await;
}

async fn assert_summary_withdrawn_with_off_preview_source(
    db: &linggan_storage_postgres::Database,
    id: Uuid,
    card: &Value,
    voices: &[Value],
) {
    use linggan_intelligence::opportunity::read_card;
    let displayed = card["demand"]["sampleVoices"].as_array().unwrap();
    let hidden = voices
        .iter()
        .find(|source| {
            !displayed
                .iter()
                .any(|sample| sample["commentRef"] == source["commentRef"])
        })
        .expect("the fixture must supply one source outside the preview");
    sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason,restricted_at) VALUES($1,$2,'withdrawn source from outside preview','2026-11-09T00:00:00Z')")
        .bind(Uuid::parse_str(hidden["commentRef"]["contentRef"].as_str().unwrap()).unwrap())
        .bind(hidden["commentRef"]["commentExternalId"].as_str().unwrap())
        .execute(db.pool()).await.unwrap();
    let hidden_card = read_card(db, id).await.unwrap();
    assert!(hidden_card.get("evidenceSummary").is_none());
    assert!(hidden_card["demand"].get("mentionersTotal").is_none());
    assert!(
        hidden_card["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|flag| flag == "stale_read_model")
    );
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn list_cursor_restarts_when_pending_card_state_changes() {
    use linggan_intelligence::opportunity::{
        OpportunityListQuery, OpportunityReadError, read_opportunities,
    };
    let (db, domain, digest) = prepare().await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let mut query = OpportunityListQuery {
        limit: Some(1),
        ..Default::default()
    };
    let first = read_opportunities(&db, domain, &query).await.unwrap();
    query.cursor = first["page"]["nextCursor"].as_str().map(str::to_owned);
    assert!(query.cursor.is_some());
    let second = read_opportunities(&db, domain, &query).await.unwrap();
    assert_eq!(first["page"]["asOf"], second["page"]["asOf"]);
    let item = &second["items"][0];
    assert!(
        !item["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f == "stale_read_model")
    );
    let problem = Uuid::parse_str(item["problem"]["id"].as_str().unwrap()).unwrap();
    sqlx::query("INSERT INTO linggan_opportunity_card_change(problem_ref) VALUES ($1)")
        .bind(problem)
        .execute(db.pool())
        .await
        .unwrap();
    assert!(matches!(
        read_opportunities(&db, domain, &query).await,
        Err(OpportunityReadError::PageChanged)
    ));
    query.cursor = None;
    let refreshed = read_opportunities(&db, domain, &query).await.unwrap();
    query.cursor = refreshed["page"]["nextCursor"].as_str().map(str::to_owned);
    let changed = read_opportunities(&db, domain, &query).await.unwrap();
    assert!(
        changed["items"][0]["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f == "stale_read_model")
    );
    sqlx::query("DELETE FROM linggan_opportunity_card_change WHERE problem_ref=$1")
        .bind(problem)
        .execute(db.pool())
        .await
        .unwrap();
    assert!(matches!(
        read_opportunities(&db, domain, &query).await,
        Err(OpportunityReadError::PageChanged)
    ));
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn exclusion_upgrade_requeues_existing_cards_and_rebuilds_counts() {
    use linggan_intelligence::opportunity::read_card;
    let migration =
        include_str!("../../../../database/migrations/0227_opportunity_exclusion_precedence.sql");
    let before = super::full_schema_fixture::FULL_MIGRATIONS
        .replace(migration, "")
        .lines()
        .filter(|line| !line.contains("VALUES ('0227_opportunity_exclusion_precedence'"))
        .collect::<Vec<_>>()
        .join("\n");
    let (db, domain, digest) = prepare_with_migrations(&before).await;
    let inserted = sqlx::query(
        "INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,restricted_at,reason) \
         SELECT content_ref,comment_external_id,'2026-11-09T00:00:00Z','synthetic' \
         FROM linggan_opportunity_comment_eligibility($1,'2026-11-10T00:00:00Z','Asia/Shanghai','work_published_cohort') \
         WHERE exclusion_reason='work_author_unknown' LIMIT 1",
    )
    .bind(domain)
    .execute(db.pool())
    .await
    .unwrap();
    assert_eq!(inserted.rows_affected(), 1);
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let problem: Uuid = sqlx::query_scalar("SELECT md5('metric-problem:1')::uuid")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let old = p1(&db).await;
    sqlx::query("INSERT INTO linggan_opportunity_card_change(problem_ref,revision) VALUES($1,7)")
        .bind(problem)
        .execute(db.pool())
        .await
        .unwrap();
    sqlx::raw_sql(migration).execute(db.pool()).await.unwrap();
    let (problems, queued, revision): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM linggan_opportunity_problem), \
         (SELECT count(*) FROM linggan_opportunity_card_change), \
         (SELECT revision FROM linggan_opportunity_card_change WHERE problem_ref=$1)",
    )
    .bind(problem)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(queued, problems);
    assert_eq!(revision, 7);
    assert_eq!(p1(&db).await, old);
    assert!(
        read_card(&db, problem).await.unwrap()["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|flag| flag == "stale_read_model")
    );
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let updated = p1(&db).await;
    let count = |card: &Value, reason: &str| {
        card["exclusions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["reason"] == reason)
            .unwrap()["comments"]
            .as_i64()
            .unwrap()
    };
    assert_eq!(count(&updated, "restricted"), count(&old, "restricted") + 1);
    assert_eq!(
        count(&updated, "work_author_unknown"),
        count(&old, "work_author_unknown") - 1
    );
    assert_eq!(
        updated["demand"]["groups"][0]["current"]["n"],
        old["demand"]["groups"][0]["current"]["n"]
    );
    let remaining: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_opportunity_card_change")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(remaining, 0);
    assert!(
        !read_card(&db, problem).await.unwrap()["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|flag| flag == "stale_read_model")
    );
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn invariant_violations_prevent_metric_and_card_commits() {
    use linggan_intelligence::opportunity::{RebuildMode, rebuild_problem_metrics};
    let (db, domain, digest) = prepare().await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let original = p1(&db).await;
    let metric_digest = || async {
        sqlx::query_scalar::<_, Option<String>>("SELECT md5(string_agg(to_jsonb(metric)::text, ',' ORDER BY to_jsonb(metric)::text)) FROM linggan_opportunity_problem_metric_period metric")
            .fetch_one(db.pool()).await.unwrap()
    };
    let original_metrics = metric_digest().await;
    let updated = sqlx::query("UPDATE linggan_opportunity_creator_problem_density SET sufficient=true WHERE creator_id='creator-C2' AND protocol_version IS NULL AND metric_def_version=1 AND problem_ref=md5('metric-problem:1')::uuid")
        .execute(db.pool()).await.unwrap();
    assert_eq!(updated.rows_affected(), 1);
    let report = check_invariants(&db).await.unwrap();
    assert!(
        report
            .checks
            .iter()
            .any(|check| check.id == "I7" && check.violations > 0)
    );
    let metrics = rebuild_problem_metrics(
        &db,
        domain,
        "2026-11-10T00:00:00Z",
        &digest,
        RebuildMode::Incremental,
    )
    .await;
    assert!(metrics.is_err());
    let card = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full).await;
    assert!(card.is_err());
    assert_eq!(p1(&db).await, original);
    assert_eq!(metric_digest().await, original_metrics);
    sqlx::query("UPDATE linggan_opportunity_creator_problem_density SET sufficient=false WHERE creator_id='creator-C2' AND protocol_version IS NULL AND metric_def_version=1 AND problem_ref=md5('metric-problem:1')::uuid").execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_opportunity_problem_lineage(operation_ref,from_problem_ref,to_problem_ref,relation,created_at) VALUES(gen_random_uuid(),md5('metric-problem:1')::uuid,md5('metric-problem:2')::uuid,'rename','2026-11-09T00:00:00Z'),(gen_random_uuid(),md5('metric-problem:2')::uuid,md5('metric-problem:1')::uuid,'rename','2026-11-09T00:00:00Z')").execute(db.pool()).await.unwrap();
    let report = check_invariants(&db).await.unwrap();
    assert!(
        report
            .checks
            .iter()
            .any(|check| check.id == "I8" && check.violations > 0)
    );
    let metrics = rebuild_problem_metrics(
        &db,
        domain,
        "2026-11-10T00:00:00Z",
        &digest,
        RebuildMode::Incremental,
    )
    .await;
    assert!(metrics.is_err());
    let card = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full).await;
    assert!(card.is_err());
    assert_eq!(p1(&db).await, original);
    assert_eq!(metric_digest().await, original_metrics);
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn quality_flags_track_missing_work_metadata() {
    let (db, domain, digest) = prepare().await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let has =
        |value: &Value, flag: &str| value["flags"].as_array().unwrap().iter().any(|v| v == flag);
    let initial = p1(&db).await;
    assert!(!has(&initial, "period_anchor_missing"));
    assert!(!has(&initial, "author_unknown_share_high"));
    sqlx::raw_sql("CREATE TABLE synthetic_detail_backup AS SELECT material_ref,published_at,author_external_id FROM linggan_material_content_detail; ALTER TABLE linggan_material_content_detail DISABLE TRIGGER USER; UPDATE linggan_material_content_detail SET published_at=NULL; ALTER TABLE linggan_material_content_detail ENABLE TRIGGER USER;").execute(db.pool()).await.unwrap();
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    assert!(has(&p1(&db).await, "period_anchor_missing"));
    sqlx::raw_sql("ALTER TABLE linggan_material_content_detail DISABLE TRIGGER USER; UPDATE linggan_material_content_detail detail SET published_at=backup.published_at,author_external_id=NULL FROM synthetic_detail_backup backup WHERE detail.material_ref=backup.material_ref; ALTER TABLE linggan_material_content_detail ENABLE TRIGGER USER;").execute(db.pool()).await.unwrap();
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let missing_author = p1(&db).await;
    assert!(!has(&missing_author, "period_anchor_missing"));
    assert!(has(&missing_author, "author_unknown_share_high"));
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn quality_flags_track_period_sample_thresholds() {
    let (db, domain, digest) = prepare().await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let has =
        |value: &Value, flag: &str| value["flags"].as_array().unwrap().iter().any(|v| v == flag);
    let initial = p1(&db).await;
    assert!(has(&initial, "collection_below_target"));
    assert!(has(&initial, "collection_volume_shift"));
    assert!(
        initial["demand"]["groups"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| has(g, "insufficient_sample"))
    );
    let (minimum, target): (i64, i64) = sqlx::query_as("SELECT (d.params->>'min_n_period')::bigint,(d.params->>'collection_target_per_period')::bigint FROM linggan_opportunity_metric_definition_current c JOIN linggan_opportunity_metric_definition d USING(version) WHERE c.singleton")
        .fetch_one(db.pool()).await.unwrap();
    sqlx::raw_sql("ALTER TABLE linggan_material_content_detail DISABLE TRIGGER USER; UPDATE linggan_material_content_detail SET published_at='2026-11-09T00:00:00Z' WHERE published_at IS NOT NULL; ALTER TABLE linggan_material_content_detail ENABLE TRIGGER USER;").execute(db.pool()).await.unwrap();
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let current = p1(&db).await;
    let groups = current["demand"]["groups"].as_array().unwrap();
    assert!(
        groups
            .iter()
            .map(|g| g["current"]["n"].as_i64().unwrap())
            .sum::<i64>()
            >= target
    );
    assert!(!has(&current, "collection_below_target"));
    assert!(!has(&current, "collection_volume_shift"));
    assert!(
        groups
            .iter()
            .any(|g| g["current"]["n"].as_i64().unwrap() >= minimum
                && !has(g, "insufficient_sample"))
    );
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn period_filter_keeps_unchanged_cards_after_incremental_metrics() {
    use linggan_intelligence::opportunity::{
        OpportunityListQuery, OpportunityReadError, RebuildMode, read_opportunities,
        rebuild_problem_metrics,
    };
    let (db, domain, digest) = prepare().await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let problem: Uuid = sqlx::query_scalar("SELECT md5('metric-problem:1')::uuid")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let query = OpportunityListQuery {
        period: Some("2026-11-09".to_owned()),
        ..Default::default()
    };
    let contains = |value: &Value| {
        value["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|card| card["problem"]["id"] == problem.to_string())
    };
    assert!(contains(
        &read_opportunities(&db, domain, &query).await.unwrap()
    ));
    sqlx::raw_sql("CREATE OR REPLACE FUNCTION scope_001_now() RETURNS timestamptz LANGUAGE sql VOLATILE AS $$ SELECT timestamptz '2026-11-10T00:01:00Z' $$")
        .execute(db.pool()).await.unwrap();
    rebuild_problem_metrics(
        &db,
        domain,
        "2026-11-10T00:01:00Z",
        &digest,
        RebuildMode::Incremental,
    )
    .await
    .unwrap();
    assert!(contains(
        &read_opportunities(&db, domain, &query).await.unwrap()
    ));

    // A changed metric is not the older card's snapshot; retain its original period index.
    sqlx::query("UPDATE linggan_opportunity_problem_metric_period SET input_fingerprint=repeat('f',64) WHERE problem_ref=$1 AND period_start='2026-11-09' AND metric_def_version=1 AND protocol_version IS NULL")
        .bind(problem).execute(db.pool()).await.unwrap();
    assert!(contains(
        &read_opportunities(&db, domain, &query).await.unwrap()
    ));
    // An older writer can change a card without updating the new index during rollout.
    let (original_payload, original_fingerprint): (Value, String) = sqlx::query_as(
        "SELECT payload,input_fingerprint FROM linggan_opportunity_opportunity_card WHERE problem_ref=$1",
    ).bind(problem).fetch_one(db.pool()).await.unwrap();
    let mut legacy_payload = original_payload.clone();
    legacy_payload["problem"]["statement"] = serde_json::json!("synthetic old writer update");
    sqlx::query("UPDATE linggan_opportunity_opportunity_card SET payload=$2,input_fingerprint=repeat('e',64) WHERE problem_ref=$1")
        .bind(problem).bind(legacy_payload).execute(db.pool()).await.unwrap();
    assert!(matches!(
        read_opportunities(&db, domain, &query).await,
        Err(OpportunityReadError::PeriodSnapshotUnavailable)
    ));
    sqlx::query("UPDATE linggan_opportunity_opportunity_card SET payload=$2,input_fingerprint=$3 WHERE problem_ref=$1")
        .bind(problem).bind(original_payload).bind(original_fingerprint).execute(db.pool()).await.unwrap();
    sqlx::query("DELETE FROM linggan_opportunity_card_period_index WHERE problem_ref=$1")
        .bind(problem)
        .execute(db.pool())
        .await
        .unwrap();
    assert!(matches!(
        read_opportunities(&db, domain, &query).await,
        Err(OpportunityReadError::PeriodSnapshotUnavailable)
    ));
    assert!(contains(
        &read_opportunities(&db, domain, &OpportunityListQuery::default())
            .await
            .unwrap()
    ));
    sqlx::query("INSERT INTO linggan_opportunity_card_period_index(problem_ref,taxonomy_version,metric_def_version,card_fingerprint,period_index) SELECT problem_ref,taxonomy_version,metric_def_version,input_fingerprint,'[{\"periodStart\":\"2026-02-30\",\"protocolVersion\":null,\"evidenceTier\":\"candidate\"}]'::jsonb FROM linggan_opportunity_opportunity_card WHERE problem_ref=$1")
        .bind(problem).execute(db.pool()).await.unwrap();
    assert!(matches!(
        read_opportunities(&db, domain, &query).await,
        Err(OpportunityReadError::InvalidModel)
    ));
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn period_index_upgrade_preserves_cards_and_queues_rebuilds() {
    let url = std::env::var("OPPORTUNITY_PROOF_DATABASE_URL").expect("disposable proof URL");
    let migration =
        include_str!("../../../../database/migrations/0223_opportunity_card_period_index.sql");
    let baseline = super::full_schema_fixture::FULL_MIGRATIONS.replace(migration, "");
    let baseline = baseline
        .lines()
        .filter(|line| !line.contains("VALUES ('0223_opportunity_card_period_index'"))
        .collect::<Vec<_>>()
        .join("\n");
    let db = linggan_storage_postgres::testing::isolated_proof_schema(
        &url,
        "opportunity_t15_period_upgrade",
        &baseline,
    )
    .await
    .unwrap();
    let problem = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_opportunity_problem(problem_ref,source_ref,source_definition_ref,domain_ref,label) VALUES($1,$1,$2,'00000000-0000-4000-8000-000000000001','synthetic')")
        .bind(problem).bind(Uuid::new_v4()).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_opportunity_opportunity_card(problem_ref,payload,as_of,taxonomy_version,metric_def_version,input_fingerprint) VALUES($1,'{}'::jsonb,scope_001_now(),1,1,repeat('a',64))")
        .bind(problem).execute(db.pool()).await.unwrap();
    sqlx::query("DELETE FROM linggan_opportunity_card_change WHERE problem_ref=$1")
        .bind(problem)
        .execute(db.pool())
        .await
        .unwrap();
    sqlx::raw_sql(migration).execute(db.pool()).await.unwrap();
    let row: (Value, Option<Value>, bool) = sqlx::query_as("SELECT c.payload,i.period_index,EXISTS(SELECT 1 FROM linggan_opportunity_card_change WHERE problem_ref=$1) FROM linggan_opportunity_opportunity_card c LEFT JOIN linggan_opportunity_card_period_index i USING(problem_ref) WHERE c.problem_ref=$1")
        .bind(problem).fetch_one(db.pool()).await.unwrap();
    assert_eq!(row.0, serde_json::json!({}));
    assert!(row.1.is_none());
    assert!(row.2);
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn period_index_recovers_after_legacy_executor_consumes_change() {
    use linggan_intelligence::opportunity::{
        OpportunityListQuery, OpportunityReadError, read_opportunities,
    };
    let (db, domain, digest) = prepare().await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let problem: Uuid = sqlx::query_scalar("SELECT md5('metric-problem:1')::uuid")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let query = OpportunityListQuery {
        period: Some("2026-11-09".to_owned()),
        ..Default::default()
    };
    // Simulate the old executor writing only the card and consuming its queue row.
    sqlx::query("UPDATE linggan_opportunity_opportunity_card SET input_fingerprint=repeat('e',64) WHERE problem_ref=$1")
        .bind(problem).execute(db.pool()).await.unwrap();
    sqlx::query("DELETE FROM linggan_opportunity_card_change WHERE problem_ref=$1")
        .bind(problem)
        .execute(db.pool())
        .await
        .unwrap();
    assert!(matches!(
        read_opportunities(&db, domain, &query).await,
        Err(OpportunityReadError::PeriodSnapshotUnavailable)
    ));
    let first = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Due)
        .await
        .unwrap();
    assert!(first.changes_deferred >= 1);
    let queued: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM linggan_opportunity_card_change WHERE problem_ref=$1)",
    )
    .bind(problem)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert!(
        queued,
        "the new executor must rediscover a missing or stale index"
    );
    sqlx::query("UPDATE linggan_opportunity_card_change SET changed_at=clock_timestamp()-interval '301 seconds' WHERE problem_ref=$1")
        .bind(problem).execute(db.pool()).await.unwrap();
    let second = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Due)
        .await
        .unwrap();
    assert!(second.cards_built >= 1);
    let matching: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM linggan_opportunity_opportunity_card c JOIN linggan_opportunity_card_period_index i USING(problem_ref) WHERE c.problem_ref=$1 AND i.card_fingerprint=c.input_fingerprint)")
        .bind(problem).fetch_one(db.pool()).await.unwrap();
    assert!(matching);
    assert!(read_opportunities(&db, domain, &query).await.is_ok());
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn historical_period_filter_identifies_the_matched_protocol_and_tier() {
    use linggan_intelligence::opportunity::{OpportunityListQuery, read_opportunities};
    let (db, domain, digest) = prepare().await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let problem: Uuid = sqlx::query_scalar("SELECT md5('metric-problem:1')::uuid")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let query = OpportunityListQuery {
        period: Some("2026-11-02".to_owned()),
        tier: Some("significant".to_owned()),
        ..Default::default()
    };
    let list = read_opportunities(&db, domain, &query).await.unwrap();
    let card = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|card| card["problem"]["id"] == problem.to_string())
        .unwrap();
    assert_eq!(card["demand"]["groups"][0]["evidenceTier"], "established");
    let matched = list["periodMatches"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["problemId"] == problem.to_string())
        .unwrap();
    assert_eq!(matched["periodStart"], "2026-11-02");
    assert_eq!(matched["groups"][0]["protocolVersion"], Value::Null);
    assert_eq!(matched["groups"][0]["evidenceTier"], "significant");
    sqlx::query("UPDATE linggan_opportunity_problem_metric_period SET evidence_tier='established' WHERE problem_ref=$1 AND period_start='2026-11-02' AND metric_def_version=1 AND protocol_version IS NULL")
        .bind(problem).execute(db.pool()).await.unwrap();
    let after = read_opportunities(&db, domain, &query).await.unwrap();
    assert!(
        after["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|card| card["problem"]["id"] == problem.to_string())
    );
    assert_eq!(
        after["periodMatches"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["problemId"] == problem.to_string())
            .unwrap()["groups"][0]["evidenceTier"],
        "significant"
    );
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn period_matches_keep_unknown_and_known_protocols_separate() {
    use linggan_intelligence::opportunity::{OpportunityListQuery, read_opportunities};
    let db = database().await;
    opportunity_creator_dataset::build(&db).await.unwrap();
    let digest = CommenterDigest::from_key(vec![42; 32]).unwrap();
    sync_comment_mentions(&db, &digest).await.unwrap();
    sqlx::raw_sql("CREATE OR REPLACE FUNCTION scope_001_now() RETURNS timestamptz LANGUAGE sql VOLATILE AS $$ SELECT timestamptz '2026-11-10T00:00:00Z' $$")
        .execute(db.pool()).await.unwrap();
    let domain = Uuid::parse_str(opportunity_dataset::DOMAIN).unwrap();
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let problem: Uuid = sqlx::query_scalar("SELECT md5('metric-problem:1')::uuid")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let list = read_opportunities(
        &db,
        domain,
        &OpportunityListQuery {
            period: Some("2026-11-02".to_owned()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let matched = list["periodMatches"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["problemId"] == problem.to_string())
        .unwrap();
    let groups = matched["groups"].as_array().unwrap();
    assert!(
        groups
            .iter()
            .any(|group| group["protocolVersion"].is_null())
    );
    assert!(groups.iter().any(|group| group["protocolVersion"] == 1));
    assert_eq!(groups.len(), 2);
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn creator_evidence_is_not_blocked_by_unrelated_model_writes() {
    use linggan_intelligence::opportunity::{
        EvidenceKind, EvidenceQuery, OpportunityListQuery, OpportunityReadError, read_card,
        read_evidence, read_opportunities,
    };
    let (db, domain, digest) = prepare().await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let problem: Uuid = sqlx::query_scalar("SELECT md5('metric-problem:1')::uuid")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let mut blocker = db.pool().begin().await.unwrap();
    sqlx::query("LOCK TABLE linggan_model_invocation IN ROW EXCLUSIVE MODE")
        .execute(&mut *blocker)
        .await
        .unwrap();
    for kind in [EvidenceKind::Comments, EvidenceKind::Works] {
        let result = read_evidence(
            &db,
            problem,
            &EvidenceQuery {
                kind,
                cursor: None,
                limit: Some(1),
            },
        )
        .await;
        assert!(
            result.is_ok(),
            "unrelated model writes must not block evidence: {result:?}"
        );
    }
    sqlx::query("LOCK TABLE linggan_opportunity_problem_metric_period IN ROW EXCLUSIVE MODE")
        .execute(&mut *blocker)
        .await
        .unwrap();
    assert!(read_card(&db, problem).await.is_ok());
    assert!(
        read_opportunities(
            &db,
            domain,
            &OpportunityListQuery {
                period: Some("2026-11-02".to_owned()),
                ..Default::default()
            }
        )
        .await
        .is_ok()
    );
    let evidence = read_evidence(
        &db,
        problem,
        &EvidenceQuery {
            kind: EvidenceKind::Creators,
            cursor: None,
            limit: Some(1),
        },
    )
    .await;
    assert!(
        evidence.is_ok(),
        "unrelated model writes must not block creator evidence: {evidence:?}"
    );
    blocker.rollback().await.unwrap();
    let mut restriction_writer = db.pool().begin().await.unwrap();
    sqlx::query("LOCK TABLE linggan_material_comment_restriction IN ROW EXCLUSIVE MODE")
        .execute(&mut *restriction_writer)
        .await
        .unwrap();
    for kind in [
        EvidenceKind::Comments,
        EvidenceKind::Works,
        EvidenceKind::Creators,
    ] {
        let result = read_evidence(
            &db,
            problem,
            &EvidenceQuery {
                kind,
                cursor: None,
                limit: Some(1),
            },
        )
        .await;
        assert!(matches!(
            result,
            Err(OpportunityReadError::Snapshot(CardError::SourcesBusy))
        ));
    }
    restriction_writer.rollback().await.unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn creator_evidence_does_not_lock_the_card_change_queue() {
    use linggan_intelligence::opportunity::{
        EvidenceKind, EvidenceQuery, OpportunityListQuery, OpportunityReadError, read_card,
        read_evidence, read_opportunities,
    };
    let (db, domain, digest) = prepare().await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let problem: Uuid = sqlx::query_scalar("SELECT md5('metric-problem:1')::uuid")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let mut writer = db.pool().begin().await.unwrap();
    sqlx::query("LOCK TABLE linggan_opportunity_card_change IN ROW EXCLUSIVE MODE")
        .execute(&mut *writer)
        .await
        .unwrap();
    let result = read_evidence(
        &db,
        problem,
        &EvidenceQuery {
            kind: EvidenceKind::Creators,
            cursor: None,
            limit: Some(1),
        },
    )
    .await;
    assert!(
        result.is_ok(),
        "unrelated queue writes must not block creator evidence: {result:?}"
    );
    assert!(matches!(
        read_card(&db, problem).await,
        Err(OpportunityReadError::Snapshot(CardError::SourcesBusy))
    ));
    assert!(matches!(
        read_opportunities(&db, domain, &OpportunityListQuery::default()).await,
        Err(OpportunityReadError::Snapshot(CardError::SourcesBusy))
    ));
    writer.rollback().await.unwrap();
    assert!(read_card(&db, problem).await.is_ok());
    assert!(
        read_opportunities(&db, domain, &OpportunityListQuery::default())
            .await
            .is_ok()
    );
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn evidence_page_reads_source_context_only_for_the_requested_page() {
    use linggan_intelligence::comment_study_source::{StudySourceRole, selected_source_in};
    use linggan_intelligence::opportunity::{EvidenceKind, EvidenceQuery, read_evidence};
    let (db, domain, digest) = prepare().await;
    sqlx::raw_sql(r#"
      ALTER TABLE linggan_material_comment DISABLE TRIGGER USER;
      UPDATE linggan_material_comment SET body_text='SYNTHETIC 后一作品有效评论',body_state='KNOWN'
      WHERE comment_external_id='c-work-1-1';
      ALTER TABLE linggan_material_comment ENABLE TRIGGER USER;
      INSERT INTO linggan_comment_clean_cache(source_ref,cleaner_version,raw_sha256,research_text,clean_state,clean_reasons,created_at)
      SELECT material_ref,'comment-clean.v2',repeat('a',64),body_text,'direct','[]'::jsonb,'2026-11-09T00:00:00Z'
      FROM linggan_material_comment WHERE comment_external_id='c-work-1-1';
    "#).execute(db.pool()).await.unwrap();
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let problem: Uuid = sqlx::query_scalar("SELECT md5('metric-problem:1')::uuid")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let source: Uuid = sqlx::query_scalar(
        "SELECT material_ref FROM linggan_material_comment WHERE comment_external_id='c-work-1-1'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let work = Uuid::parse_str("00000000-0000-4000-8000-000000000101").unwrap();
    sqlx::raw_sql(r#"
      ALTER FUNCTION linggan_material_content_author_at(uuid,timestamptz) RENAME TO synthetic_original_author_at;
      CREATE FUNCTION linggan_material_content_author_at(p_content uuid,p_as_of timestamptz)
      RETURNS TABLE(author_external_id text,attribution_source text,observed_at timestamptz)
      LANGUAGE plpgsql STABLE AS $$
      BEGIN
        IF p_content='00000000-0000-4000-8000-000000000101'::uuid AND
           position('SELECT c.material_ref,c.content_public_ref,c.comment_external_id,c.parent_comment_external_id' IN current_query())>0 THEN
          RAISE EXCEPTION 'synthetic off-page source was read';
        END IF;
        RETURN QUERY SELECT * FROM synthetic_original_author_at(p_content,p_as_of);
      END $$;
    "#).execute(db.pool()).await.unwrap();
    let page = read_evidence(
        &db,
        problem,
        &EvidenceQuery {
            kind: EvidenceKind::Comments,
            cursor: None,
            limit: Some(1),
        },
    )
    .await
    .unwrap();
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["page"]["hasMore"], true);
    let mut tx = db.pool().begin().await.unwrap();
    let probe = selected_source_in(
        &mut tx,
        domain,
        work,
        source,
        StudySourceRole::Primary,
        "2026-11-10T00:00:00Z",
    )
    .await;
    assert!(
        probe
            .err()
            .unwrap()
            .to_string()
            .contains("synthetic off-page source was read")
    );
    tx.rollback().await.unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn read_endpoints_share_card_sources_and_fail_closed_after_change() {
    use linggan_intelligence::opportunity::{
        EvidenceKind, EvidenceQuery, OpportunityReadError, read_card, read_evidence,
    };
    let (db, domain, digest) = prepare().await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let problem: Uuid = sqlx::query_scalar("SELECT md5('metric-problem:1')::uuid")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let card = read_card(&db, problem).await.unwrap();
    let mut persisted = p1(&db).await;
    persisted["evidenceSummary"]
        .as_object_mut()
        .unwrap()
        .remove("sourceRefs");
    assert_eq!(card, persisted);

    let mut query = EvidenceQuery {
        kind: EvidenceKind::Comments,
        cursor: None,
        limit: Some(2),
    };
    let first = read_evidence(&db, problem, &query).await.unwrap();
    assert_eq!(first["items"].as_array().unwrap().len(), 2);
    assert_eq!(first["page"]["hasMore"], true);
    let encoded = first.to_string();
    assert!(!encoded.contains("commenterHash"));
    assert!(!encoded.contains("authorExternalId"));
    query.cursor = first["page"]["nextCursor"].as_str().map(str::to_owned);
    let second = read_evidence(&db, problem, &query).await.unwrap();
    assert!(!second["items"].as_array().unwrap().is_empty());
    assert_eq!(first["page"]["asOf"], second["page"]["asOf"]);
    let later_ref = &second["items"].as_array().unwrap().last().unwrap()["commentRef"];
    let changed_work = Uuid::parse_str(later_ref["contentRef"].as_str().unwrap()).unwrap();
    let changed_comment = later_ref["commentExternalId"].as_str().unwrap();
    let task = Uuid::new_v4();
    let attempt = Uuid::new_v4();
    let package = Uuid::new_v4();
    let producer = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_runtime_task(task_id,task_spec_hash,task_spec,source,platform,page_type,created_at) \
        VALUES($1,md5($1::text)||md5($1::text||'task'),'{}'::jsonb,'manual','xhs','seed','2026-11-09T23:58:00Z')")
        .bind(task).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_runtime_attempt(attempt_id,task_id,producer_instance_id,started_at) VALUES($1,$2,$3,'2026-11-09T23:58:00Z')")
        .bind(attempt).bind(task).bind(producer).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_runtime_capture_package(package_ref,attempt_id,task_id,producer_instance_id,package_kind,platform,package_hash,observed_at,captured_at,coverage,payload,accepted_at) \
        VALUES($1,$2,$3,$4,'comments','xhs',md5($1::text)||md5($1::text||'package'),'2026-11-09T23:59:00Z','2026-11-09T23:59:00Z','{}','{}','2026-11-09T23:59:00Z')")
        .bind(package).bind(attempt).bind(task).bind(producer).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_runtime_record_disposition(package_ref,record_ordinal,disposition,reason,created_at) \
        VALUES($1,0,'accepted_for_library_content','synthetic later observation','2026-11-09T23:59:00Z')")
        .bind(package).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_material_comment(material_ref,content_public_ref,package_ref,record_ordinal, \
        comment_external_id,root_comment_external_id,parent_comment_external_id,parent_identity_source_field,is_reply, \
        body_text,body_state,author_external_id,observed_at,created_at) \
        SELECT $3,content_public_ref,$4,0,comment_external_id,root_comment_external_id, \
        parent_comment_external_id,parent_identity_source_field,is_reply,body_text||' SYNTHETIC change','KNOWN', \
        author_external_id,'2026-11-09T23:59:00Z','2026-11-09T23:59:00Z' \
        FROM linggan_material_comment WHERE content_public_ref=$1 AND comment_external_id=$2 LIMIT 1")
        .bind(changed_work).bind(changed_comment).bind(Uuid::new_v4()).bind(package).execute(db.pool()).await.unwrap();
    assert!(matches!(
        read_evidence(&db, problem, &query).await,
        Err(OpportunityReadError::PageChanged)
    ));

    assert_legacy_linked_evidence(&db, problem).await;
    assert_list_lineage_and_withdrawal(&db, domain, problem, &card).await;
}

async fn assert_legacy_linked_evidence(db: &linggan_storage_postgres::Database, problem: Uuid) {
    use linggan_intelligence::opportunity::{EvidenceKind, EvidenceQuery, read_evidence};
    let works = read_evidence(
        db,
        problem,
        &EvidenceQuery {
            kind: EvidenceKind::Works,
            cursor: None,
            limit: None,
        },
    )
    .await
    .unwrap();
    assert!(!works["items"].as_array().unwrap().is_empty());
    assert!(
        works["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|work| work["basis"] == "comment_mention")
    );
    let creators = read_evidence(
        db,
        problem,
        &EvidenceQuery {
            kind: EvidenceKind::Creators,
            cursor: None,
            limit: None,
        },
    )
    .await
    .unwrap();
    assert!(!creators["items"].as_array().unwrap().is_empty());
    assert!(
        creators["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|creator| creator.get("protocolVersion").is_some())
    );
}

async fn assert_list_lineage_and_withdrawal(
    db: &linggan_storage_postgres::Database,
    domain: Uuid,
    problem: Uuid,
    card: &Value,
) {
    use linggan_intelligence::opportunity::{
        OpportunityListQuery, OpportunityReadError, read_card, read_opportunities,
    };
    let group = &card["demand"]["groups"][0];
    let filtered = read_opportunities(
        db,
        domain,
        &OpportunityListQuery {
            period: group["current"]["periodStart"].as_str().map(str::to_owned),
            tier: group["evidenceTier"].as_str().map(str::to_owned),
            supply_state: Some("not_evaluated".to_owned()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(
        filtered["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["problem"]["id"] == problem.to_string())
    );

    let mut list_query = OpportunityListQuery {
        limit: Some(1),
        ..Default::default()
    };
    let list = read_opportunities(db, domain, &list_query).await.unwrap();
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert_eq!(list["page"]["hasMore"], true);
    list_query.cursor = list["page"]["nextCursor"].as_str().map(str::to_owned);
    sqlx::query("UPDATE linggan_opportunity_opportunity_card SET input_fingerprint=repeat('f',64) WHERE problem_ref=$1")
        .bind(problem).execute(db.pool()).await.unwrap();
    assert!(matches!(
        read_opportunities(db, domain, &list_query).await,
        Err(OpportunityReadError::PageChanged)
    ));

    let old = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_opportunity_problem(problem_ref,source_ref,source_definition_ref,domain_ref,label,created_at,updated_at) \
        SELECT $1,$1,source_definition_ref,domain_ref,'synthetic old problem',created_at,updated_at \
        FROM linggan_opportunity_problem WHERE problem_ref=$2")
        .bind(old).bind(problem).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_opportunity_problem_lineage(operation_ref,from_problem_ref,to_problem_ref,relation) VALUES($1,$2,$3,'merge')")
        .bind(Uuid::new_v4()).bind(old).bind(problem).execute(db.pool()).await.unwrap();
    let redirected = read_card(db, old).await.unwrap();
    assert_eq!(redirected["problem"]["id"], problem.to_string());
    assert_eq!(redirected["problem"]["redirectedFrom"], old.to_string());

    let voice = &card["demand"]["sampleVoices"][0]["commentRef"];
    sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason) VALUES($1,$2,'synthetic withdrawal')")
        .bind(Uuid::parse_str(voice["contentRef"].as_str().unwrap()).unwrap())
        .bind(voice["commentExternalId"].as_str().unwrap())
        .execute(db.pool()).await.unwrap();
    assert!(matches!(
        read_card(db, old).await,
        Err(OpportunityReadError::NotFound)
    ));
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn card_reads_a_work_with_a_selected_image_reading() {
    let (db, domain, digest) = prepare().await;
    sqlx::raw_sql(r#"
      INSERT INTO linggan_media_slot(slot_key,platform,content_external_id,role,ordinal,first_package_ref)
      SELECT 'synthetic-image-slot','xhs',content_external_id,'image',1,first_package_ref
      FROM linggan_material_content WHERE public_ref=md5('creator-work:c1-a')::uuid;
      INSERT INTO linggan_material_unit(unit_ref,content_public_ref,unit_key,kind,slot_key,source_version,source_state,current_reading_ref)
      VALUES('00000000-0000-4000-8000-000000001101',md5('creator-work:c1-a')::uuid,
             'image:synthetic-image-slot','image','synthetic-image-slot','00000000-0000-4000-8000-000000001102','present',
             '00000000-0000-4000-8000-000000001103');
      INSERT INTO linggan_material_reading(reading_ref,unit_ref,content_public_ref,source_version,source_state,
             producer_kind,rule_version,blocks,issues,source_location,publication)
      VALUES('00000000-0000-4000-8000-000000001103','00000000-0000-4000-8000-000000001101',
             md5('creator-work:c1-a')::uuid,'00000000-0000-4000-8000-000000001102','present',
             'ordinary_ocr','synthetic-v1','[]','[]','{}','automatic');
      INSERT INTO linggan_material_reading_selection(selection_ref,unit_ref,revision,event,source_version,source_state,
             reading_ref,adoption,verification)
      VALUES('00000000-0000-4000-8000-000000001104','00000000-0000-4000-8000-000000001101',0,'automatic',
             '00000000-0000-4000-8000-000000001102','present','00000000-0000-4000-8000-000000001103','automatic','unchecked');
    "#).execute(db.pool()).await.unwrap();
    let report = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    assert!(report.cards_built > 0);
    let card = p1(&db).await;
    assert!(
        card["demand"]["sampleVoices"]
            .as_array()
            .unwrap()
            .iter()
            .any(|voice| voice["commentRef"]["commentExternalId"] == "c-work-0-1")
    );
}

fn creator_observed(card: &Value, creator_id: &str) -> Value {
    card["channel"]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|group| {
            group["ranked"]
                .as_array()
                .unwrap()
                .iter()
                .chain(group["insufficient"].as_array().unwrap())
        })
        .find(|creator| creator["creatorId"] == creator_id)
        .unwrap_or_else(|| panic!("missing creator {creator_id}"))["observed"]
        .clone()
}

async fn use_current_clock_for_creator_fixture(db: &linggan_storage_postgres::Database) {
    sqlx::raw_sql("CREATE OR REPLACE FUNCTION scope_001_now() RETURNS timestamptz LANGUAGE sql VOLATILE AS $$ SELECT clock_timestamp() $$; ALTER TABLE linggan_material_content_detail DISABLE TRIGGER USER; UPDATE linggan_material_content_detail SET published_at=clock_timestamp()-interval '7 days' WHERE author_external_id IN ('creator-C1','creator-C2'); ALTER TABLE linggan_material_content_detail ENABLE TRIGGER USER")
        .execute(db.pool()).await.unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn creator_observation_is_unknown_without_historical_evidence() {
    let (db, domain, digest) = prepare().await;
    let target = Uuid::new_v4();
    sqlx::query("INSERT INTO collection_observation_target(target_ref,platform,target_kind,identity_key,source,first_stored_at,lifecycle_changed_at) VALUES($1,'xhs','creator','creator-C1','manual','2026-11-01T00:00:00Z','2026-11-01T00:00:00Z')")
        .bind(target).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO observation_domain_target(domain_ref,target_ref,role,created_at,updated_at) VALUES($1,$2,'primary','2026-11-01T00:00:00Z','2026-11-01T00:00:00Z')")
        .bind(domain).bind(target).execute(db.pool()).await.unwrap();
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let first = p1(&db).await;
    assert!(creator_observed(&first, "creator-C1").is_null());
    sqlx::query(
        "UPDATE collection_observation_target SET lifecycle_state='dismissed' WHERE target_ref=$1",
    )
    .bind(target)
    .execute(db.pool())
    .await
    .unwrap();
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let second = p1(&db).await;
    assert!(creator_observed(&second, "creator-C1").is_null());
    assert_eq!(first["demand"], second["demand"]);
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn creator_observation_is_known_for_a_current_card() {
    let (db, domain, digest) = prepare().await;
    use_current_clock_for_creator_fixture(&db).await;
    let target = Uuid::new_v4();
    sqlx::query("INSERT INTO collection_observation_target(target_ref,platform,target_kind,identity_key,source) VALUES($1,'xhs','creator','creator-C1','manual')")
        .bind(target).execute(db.pool()).await.unwrap();
    sqlx::query(
        "INSERT INTO observation_domain_target(domain_ref,target_ref,role) VALUES($1,$2,'primary')",
    )
    .bind(domain)
    .bind(target)
    .execute(db.pool())
    .await
    .unwrap();
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let initial = p1(&db).await;
    assert_eq!(creator_observed(&initial, "creator-C1"), Value::Bool(true));
    assert_eq!(creator_observed(&initial, "creator-C2"), Value::Bool(false));
    sqlx::query(
        "UPDATE collection_observation_target SET lifecycle_state='dismissed' WHERE target_ref=$1",
    )
    .bind(target)
    .execute(db.pool())
    .await
    .unwrap();
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    assert_eq!(
        creator_observed(&p1(&db).await, "creator-C1"),
        Value::Bool(false)
    );
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn current_card_keeps_author_state_from_its_capture() {
    let (db, domain, digest) = prepare().await;
    use_current_clock_for_creator_fixture(&db).await;
    let target = Uuid::new_v4();
    sqlx::query("INSERT INTO collection_observation_target(target_ref,platform,target_kind,identity_key,source) VALUES($1,'xhs','creator','creator-C1','manual')")
        .bind(target).execute(db.pool()).await.unwrap();
    sqlx::query(
        "INSERT INTO observation_domain_target(domain_ref,target_ref,role) VALUES($1,$2,'primary')",
    )
    .bind(domain)
    .bind(target)
    .execute(db.pool())
    .await
    .unwrap();
    insert_offline_membership(&db).await;
    sqlx::raw_sql("CREATE FUNCTION synthetic_author_snapshot_barrier() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.comment_external_id='c-work-0-30' THEN PERFORM pg_advisory_xact_lock(hashtextextended('synthetic-author-snapshot',0)); END IF; RETURN NEW; END $$; CREATE TRIGGER synthetic_author_snapshot_barrier BEFORE INSERT ON linggan_opportunity_comment_mention FOR EACH ROW EXECUTE FUNCTION synthetic_author_snapshot_barrier()")
        .execute(db.pool()).await.unwrap();
    let mut barrier = db.pool().begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('synthetic-author-snapshot',0))")
        .execute(&mut *barrier)
        .await
        .unwrap();
    let building = spawn_full_rebuild_until_lock(
        &db,
        domain,
        "%INSERT INTO linggan_opportunity_comment_mention%",
    )
    .await;
    sqlx::query(
        "UPDATE collection_observation_target SET lifecycle_state='dismissed' WHERE target_ref=$1",
    )
    .bind(target)
    .execute(db.pool())
    .await
    .unwrap();
    let committed_after_capture: String = sqlx::query_scalar("SELECT clock_timestamp()::text")
        .fetch_one(db.pool())
        .await
        .unwrap();
    barrier.rollback().await.unwrap();
    let first = tokio::time::timeout(std::time::Duration::from_secs(30), building)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        creator_observed(&p1(&db).await, "creator-C1"),
        Value::Bool(true)
    );
    let second = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    assert_eq!(
        creator_observed(&p1(&db).await, "creator-C1"),
        Value::Bool(false)
    );
    let times_match: bool = sqlx::query_scalar(
        "SELECT $1::timestamptz < $2::timestamptz AND $3::timestamptz >= $2::timestamptz",
    )
    .bind(first.as_of)
    .bind(committed_after_capture)
    .bind(second.as_of)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert!(
        times_match,
        "the target update must commit between the two card captures"
    );
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn current_card_defers_while_a_source_is_being_written() {
    let (db, domain, digest) = prepare().await;
    let mut writer = db.pool().begin().await.unwrap();
    sqlx::query("LOCK TABLE linggan_comment_problem_membership IN ROW EXCLUSIVE MODE")
        .execute(&mut *writer)
        .await
        .unwrap();
    let error = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap_err();
    assert!(matches!(error, CardError::SourcesBusy), "{error:?}");
    writer.rollback().await.unwrap();
    let report = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    assert!(report.cards_built > 0);
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn current_card_rejects_an_uncovered_source() {
    let (db, domain, digest) = prepare().await;
    sqlx::raw_sql("CREATE TABLE synthetic_card_uncovered(id integer); INSERT INTO synthetic_card_uncovered VALUES (1); CREATE FUNCTION synthetic_card_uncovered_read() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM id FROM synthetic_card_uncovered; RETURN NEW; END $$; CREATE TRIGGER synthetic_card_uncovered_read BEFORE INSERT OR UPDATE ON linggan_opportunity_opportunity_card FOR EACH ROW EXECUTE FUNCTION synthetic_card_uncovered_read()")
        .execute(db.pool()).await.unwrap();
    let error = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap_err();
    assert!(
        matches!(error, CardError::SourceCoverage(ref missing) if missing.iter().any(|source| source.ends_with(".synthetic_card_uncovered"))),
        "{error:?}"
    );
    let persisted: i64 =
        sqlx::query_scalar("SELECT count(*) FROM linggan_opportunity_opportunity_card")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(persisted, 0);
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn current_card_releases_source_locks_before_build_finishes() {
    use std::time::Duration;

    let (db, domain, digest) = prepare().await;
    sqlx::raw_sql("CREATE FUNCTION synthetic_card_capture_barrier() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_advisory_xact_lock(hashtextextended('synthetic-card-capture',0)); RETURN NEW; END $$; CREATE TRIGGER synthetic_card_capture_barrier BEFORE INSERT OR UPDATE ON linggan_opportunity_opportunity_card FOR EACH ROW EXECUTE FUNCTION synthetic_card_capture_barrier()")
        .execute(db.pool()).await.unwrap();
    let mut barrier = db.pool().begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('synthetic-card-capture',0))")
        .execute(&mut *barrier)
        .await
        .unwrap();
    let blocker: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *barrier)
        .await
        .unwrap();
    let work_db = db.clone();
    let task = tokio::spawn(async move {
        rebuild_opportunity_cards(&work_db, domain, &digest, CardRebuildMode::Full).await
    });
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let waiting: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE datname=current_database() AND wait_event_type='Lock' AND $1=ANY(pg_blocking_pids(pid)))")
                .bind(blocker).fetch_one(db.pool()).await.unwrap();
            if waiting { break; }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }).await.expect("card build did not reach its test barrier");
    let mut writer = db.pool().begin().await.unwrap();
    sqlx::query("LOCK TABLE linggan_comment_problem_membership IN ROW EXCLUSIVE MODE NOWAIT")
        .execute(&mut *writer)
        .await
        .expect("source locks must be released before card processing");
    writer.rollback().await.unwrap();
    barrier.rollback().await.unwrap();
    let report = tokio::time::timeout(Duration::from_secs(30), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(report.cards_built > 0);
}

const MALFORMED_CARD_OBSERVATIONS: &str = r#"
      ALTER TABLE linggan_material_comment DISABLE TRIGGER USER;
      UPDATE linggan_material_comment SET observed_at='not-a-time' WHERE comment_external_id='c-work-0-2';
      ALTER TABLE linggan_material_comment ENABLE TRIGGER USER;
      INSERT INTO linggan_runtime_record_disposition(package_ref,record_ordinal,disposition,reason,created_at)
      SELECT package_ref,ordinal,'accepted_for_library_content','synthetic bad observation','2026-11-09T00:00:00Z'
      FROM opportunity_seed_package CROSS JOIN (VALUES (2001),(3001),(3002),(3003),(3004)) ord(ordinal)
      WHERE work_key='work-0' AND kind='comments';
      INSERT INTO linggan_runtime_record_disposition(package_ref,record_ordinal,disposition,reason,created_at)
      SELECT package_ref,2001,'accepted_for_library_content','synthetic bad revision','2026-11-09T00:00:00Z'
      FROM opportunity_seed_package WHERE work_key='work-1' AND kind='comments';
      INSERT INTO linggan_material_comment(material_ref,content_public_ref,package_ref,record_ordinal,
        comment_external_id,root_comment_external_id,is_reply,body_text,body_state,author_external_id,observed_at,created_at)
      SELECT md5('card-bad-only')::uuid,work.work_ref,package.package_ref,2001,
        'card-bad-only','card-bad-only',false,'SYNTHETIC bad only','KNOWN','reader-bad','not-a-time','2026-11-09T00:00:00Z'
      FROM opportunity_seed_work work JOIN opportunity_seed_package package USING(work_key)
      WHERE work.work_key='work-0' AND package.kind='comments';
      ALTER TABLE linggan_material_comment_first_admission DISABLE TRIGGER USER;
      DELETE FROM linggan_material_comment_first_admission WHERE comment_external_id='card-bad-only';
      ALTER TABLE linggan_material_comment_first_admission ENABLE TRIGGER USER;
      INSERT INTO linggan_material_comment(material_ref,content_public_ref,package_ref,record_ordinal,
        comment_external_id,root_comment_external_id,is_reply,body_text,body_state,author_external_id,observed_at,created_at)
      SELECT md5('card-bad-revision')::uuid,original.content_public_ref,package.package_ref,2001,
        original.comment_external_id,original.root_comment_external_id,false,'SYNTHETIC invalid revision','KNOWN',
        original.author_external_id,'not-a-time','2026-11-09T00:00:00Z'
      FROM linggan_material_comment original CROSS JOIN opportunity_seed_package package
      WHERE original.comment_external_id='c-work-0-1' AND package.work_key='work-1' AND package.kind='comments';
      INSERT INTO linggan_material_comment_engagement(material_ref,like_count,like_count_state,parser_version,created_at)
      VALUES(md5('card-bad-revision')::uuid,9999,'KNOWN','comment-like.v1','2026-11-09T00:00:00Z');
      INSERT INTO linggan_material_author_profile(material_ref,platform,author_external_id,package_ref,record_ordinal,
        observed_at,display_name,display_name_state,biography,biography_state,follower_count,follower_count_state,created_at)
      SELECT md5('card-profile:'||profile.ordinal)::uuid,'xhs',profile.creator,package.package_ref,profile.ordinal,
        profile.observed,profile.name,'KNOWN',NULL,'UNKNOWN',profile.followers,'KNOWN','2026-11-09T00:00:00Z'
      FROM opportunity_seed_package package CROSS JOIN (VALUES
        (3001,'creator-C1','2026-11-06T00:00:00Z','SYNTHETIC valid creator',123::bigint),
        (3002,'creator-C1','not-a-time','SYNTHETIC invalid creator',999::bigint),
        (3003,'creator-C2','not-a-time','SYNTHETIC invalid only',888::bigint)
      ) profile(ordinal,creator,observed,name,followers)
      WHERE package.work_key='work-0' AND package.kind='comments';
      INSERT INTO linggan_material_content_detail(material_ref,content_public_ref,package_ref,record_ordinal,
        observed_at,title,title_state,body_text,body_state,creator_display_name,creator_display_name_state,
        published_at_source_text,published_at_source_text_state,searchable_text,author_external_id,
        published_at,published_at_source_field,published_at_source_kind,published_at_precision,
        published_at_parser_version,created_at)
      SELECT md5('card-bad-detail')::uuid,detail.content_public_ref,package.package_ref,3004,
        'not-a-time','SYNTHETIC invalid detail','KNOWN',NULL,'UNKNOWN',NULL,'UNKNOWN',NULL,'UNKNOWN',
        'seed','synthetic-invalid-author',detail.published_at,detail.published_at_source_field,
        detail.published_at_source_kind,detail.published_at_precision,detail.published_at_parser_version,'2026-11-09T00:00:00Z'
      FROM linggan_material_content_detail detail CROSS JOIN opportunity_seed_package package
      WHERE detail.content_public_ref='00000000-0000-4000-8000-000000000100' AND detail.record_ordinal=0
        AND package.work_key='work-0' AND package.kind='comments';
    "#;

/// Q-50: work-detail author names on works outside the domain, so attribution and metrics stay
/// unchanged. C2 has no valid profile name; C1 has one, which must win.
const DETAIL_NAME_FALLBACK: &str = r#"
      INSERT INTO linggan_runtime_record_disposition(package_ref,record_ordinal,disposition,reason,created_at)
      SELECT package_ref,ordinal,'accepted_for_library_content','synthetic name detail','2026-11-09T00:00:00Z'
      FROM opportunity_seed_package CROSS JOIN (VALUES (3005),(3006),(3007),(3008),(3009)) ord(ordinal)
      WHERE work_key='work-0' AND kind='comments';
      INSERT INTO linggan_material_content(platform,content_external_id,public_ref,first_package_ref,created_at)
      SELECT 'xhs','synthetic-name-'||ordinal,md5('synthetic-name-work:'||ordinal)::uuid,package_ref,'2026-11-09T00:00:00Z'
      FROM opportunity_seed_package CROSS JOIN (VALUES (3005),(3006),(3007),(3008),(3009)) ord(ordinal)
      WHERE work_key='work-0' AND kind='comments';
      INSERT INTO linggan_material_content_detail(material_ref,content_public_ref,package_ref,record_ordinal,
        observed_at,title,title_state,body_text,body_state,creator_display_name,creator_display_name_state,
        published_at_source_text,published_at_source_text_state,searchable_text,author_external_id,created_at)
      SELECT md5('synthetic-name-detail:'||detail.ordinal)::uuid,md5('synthetic-name-work:'||detail.ordinal)::uuid,
        package.package_ref,detail.ordinal,detail.observed,NULL,'UNKNOWN',NULL,'UNKNOWN',detail.name,
        CASE WHEN detail.name IS NULL THEN 'UNKNOWN' ELSE 'KNOWN' END,NULL,'UNKNOWN','seed',detail.creator,
        detail.recorded::timestamptz
      FROM opportunity_seed_package package CROSS JOIN (VALUES
        (3005,'creator-C2','2026-11-06T00:00:00Z','SYNTHETIC detail name','2026-11-09T00:00:00Z'),
        (3006,'creator-C2','2026-11-08T00:00:00Z',NULL,'2026-11-09T00:00:00Z'),
        (3007,'creator-C2','not-a-time','SYNTHETIC unparseable detail name','2026-11-09T00:00:00Z'),
        (3008,'creator-C2','2026-11-09T12:00:00Z','SYNTHETIC future detail name','2099-01-01T00:00:00Z'),
        (3009,'creator-C1','2026-11-09T00:00:00Z','SYNTHETIC C1 detail name','2026-11-09T00:00:00Z')
      ) detail(ordinal,creator,observed,name,recorded)
      WHERE package.work_key='work-0' AND package.kind='comments';
    "#;

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn malformed_observations_do_not_block_card_or_override_valid_sources() {
    let (db, domain, digest) = prepare().await;
    let baseline = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let baseline_unavailable = baseline
        .voice_exclusion_reasons
        .get("bodyUnavailable")
        .copied()
        .unwrap_or(0);
    sqlx::raw_sql(MALFORMED_CARD_OBSERVATIONS)
        .execute(db.pool())
        .await
        .unwrap();
    sqlx::raw_sql(DETAIL_NAME_FALLBACK)
        .execute(db.pool())
        .await
        .unwrap();
    let report = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .expect("one malformed observation must not abort the entire card build");
    assert!(report.cards_built > 0);
    let invalid = report.unparseable_observations.as_ref().unwrap();
    assert_eq!(invalid.comments, 3);
    assert_eq!(invalid.creator_profiles, 2);
    assert_eq!(invalid.work_details, 1);
    assert_eq!(invalid.work_discoveries, 0);
    assert_eq!(invalid.work_lanes, 0);
    assert_eq!(
        report.voice_exclusion_reasons.get("bodyUnavailable"),
        Some(&(baseline_unavailable + 1))
    );
    let card = p1(&db).await;
    let excluded = card["exclusions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["reason"] == "observed_at_unparseable")
        .unwrap();
    assert_eq!(excluded["comments"], 1);
    let voices = card["demand"]["sampleVoices"].as_array().unwrap();
    assert_eq!(voices[0]["commentRef"]["commentExternalId"], "c-work-0-1");
    assert_eq!(voices[0]["likes"], 40);
    assert_eq!(voices[0]["text"], "SYNTHETIC 原声 c-work-0-1");
    assert!(
        voices
            .iter()
            .all(|voice| voice["commentRef"]["commentExternalId"] != "c-work-0-2")
    );
    let admitted_is_eligible: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM \
        linggan_opportunity_eligible_comments($1,'2026-11-10T00:00:00Z','Asia/Shanghai','work_published_cohort') \
        WHERE comment_external_id='c-work-0-2')")
        .bind(domain).fetch_one(db.pool()).await.unwrap();
    assert!(
        admitted_is_eligible,
        "a known first admission remains a valid first time"
    );
    let groups = card["channel"]["groups"].as_array().unwrap();
    let creators: Vec<_> = groups
        .iter()
        .flat_map(|group| {
            group["ranked"]
                .as_array()
                .unwrap()
                .iter()
                .chain(group["insufficient"].as_array().unwrap())
        })
        .collect();
    let c1 = creators
        .iter()
        .find(|creator| creator["creatorId"] == "creator-C1")
        .unwrap();
    assert_eq!(
        c1["name"], "SYNTHETIC valid creator",
        "a known profile name wins over a work-detail name"
    );
    assert_eq!(c1["followers"], 123);
    let c2 = creators
        .iter()
        .find(|creator| creator["creatorId"] == "creator-C2")
        .unwrap();
    // Q-50: the latest known work-detail name visible at as_of; a later unknown name, an
    // unparseable observation time and a row recorded after as_of do not replace it.
    assert_eq!(c2["name"], "SYNTHETIC detail name");
    assert!(c2["followers"].is_null());
}

async fn payload_contains_comment(db: &linggan_storage_postgres::Database, content: Uuid) -> bool {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM linggan_opportunity_opportunity_card card \
         CROSS JOIN LATERAL jsonb_array_elements(card.payload#>'{demand,sampleVoices}') voice \
         WHERE (voice#>>'{commentRef,contentRef}')::uuid=$1 AND voice#>>'{commentRef,commentExternalId}'='c-work-0-1')")
        .bind(content)
        .fetch_one(db.pool())
        .await
        .unwrap()
}

async fn enable_source_events(db: &linggan_storage_postgres::Database) -> sqlx::PgConnection {
    let mut connection = db.pool().acquire().await.unwrap().detach();
    tokio::time::timeout(
        std::time::Duration::from_secs(5),
        sqlx::query("SELECT pg_advisory_lock(linggan_opportunity_card_event_gate_key())")
            .execute(&mut connection),
    )
    .await
    .expect("the isolated test must acquire its event gate")
    .unwrap();
    connection
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn source_events_are_offline_without_a_live_enabled_executor() {
    use sqlx::Connection;
    let (db, domain, _digest) = prepare().await;
    let before: i64 =
        sqlx::query_scalar("SELECT count(*) FROM linggan_opportunity_card_source_event")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(
        before, 0,
        "disabled feature must not accumulate events during ingestion"
    );
    let mut offline_writer = db.pool().begin().await.unwrap();
    sqlx::query("SELECT linggan_opportunity_card_source_changed('domain',$1)")
        .bind(domain.to_string())
        .execute(&mut *offline_writer)
        .await
        .unwrap();
    let mut gate = db.pool().acquire().await.unwrap().detach();
    let acquired: bool = sqlx::query_scalar(
        "SELECT pg_try_advisory_lock(linggan_opportunity_card_event_gate_key())",
    )
    .fetch_one(&mut gate)
    .await
    .unwrap();
    assert!(
        !acquired,
        "startup must not race an uncommitted offline source write"
    );
    offline_writer.commit().await.unwrap();
    let acquired: bool = sqlx::query_scalar(
        "SELECT pg_try_advisory_lock(linggan_opportunity_card_event_gate_key())",
    )
    .fetch_one(&mut gate)
    .await
    .unwrap();
    assert!(acquired);
    let gate_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut gate)
        .await
        .unwrap();
    sqlx::query("SELECT linggan_opportunity_card_source_changed('domain',$1)")
        .bind(domain.to_string())
        .execute(db.pool())
        .await
        .unwrap();
    let online: i64 =
        sqlx::query_scalar("SELECT count(*) FROM linggan_opportunity_card_source_event")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(online, 1);
    gate.close().await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let closed: bool = sqlx::query_scalar(
                "SELECT NOT EXISTS(SELECT 1 FROM pg_stat_activity WHERE pid=$1)",
            )
            .bind(gate_pid)
            .fetch_one(db.pool())
            .await
            .unwrap();
            if closed {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("PostgreSQL must observe the owner disconnect");
    sqlx::query("SELECT linggan_opportunity_card_source_changed('domain',$1)")
        .bind(domain.to_string())
        .execute(db.pool())
        .await
        .unwrap();
    let after: i64 =
        sqlx::query_scalar("SELECT count(*) FROM linggan_opportunity_card_source_event")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(
        after, 1,
        "closing the owner connection must stop event accumulation"
    );
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn advisory_keys_use_the_object_schema_when_the_search_path_changes() {
    let (db, domain, _digest) = prepare().await;
    let _events_gate = enable_source_events(&db).await;
    let mut tx = db.pool().begin().await.unwrap();
    let before: i64 = sqlx::query_scalar("SELECT linggan_opportunity_card_event_gate_key()")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    sqlx::query("CREATE TEMP TABLE opportunity_lock_schema_test(id integer)")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("SELECT set_config('search_path',format('pg_temp,%I',current_schema()),true)")
        .execute(&mut *tx)
        .await
        .unwrap();
    let (current, owner, event_key): (String, String, i64) = sqlx::query_as(
        "SELECT current_schema()::text,linggan_opportunity_card_namespace(), \
         linggan_opportunity_card_event_gate_key()",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_ne!(current, owner, "the temporary schema must be first");
    assert_eq!(event_key, before);
    sqlx::query("SELECT linggan_opportunity_card_source_changed('domain',$1)")
        .bind(domain.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let events: i64 =
        sqlx::query_scalar("SELECT count(*) FROM linggan_opportunity_card_source_event")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(
        events, 1,
        "the enabled gate must work with the alternate path"
    );
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn source_events_are_drained_in_bounded_transactions_before_due_rebuilds() {
    let (db, domain, digest) = prepare().await;
    let _events_gate = enable_source_events(&db).await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO linggan_opportunity_card_source_event(event_kind,event_key) \
        SELECT 'domain',$1 FROM generate_series(1,1025)",
    )
    .bind(domain.to_string())
    .execute(db.pool())
    .await
    .unwrap();
    let first = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Due)
        .await
        .unwrap();
    assert_eq!(first.cards_built, 0);
    assert!(first.changes_deferred >= 3);
    let remaining: i64 =
        sqlx::query_scalar("SELECT count(*) FROM linggan_opportunity_card_source_event")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(remaining, 1);
    let second = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Due)
        .await
        .unwrap();
    assert_eq!(second.cards_built, 0);
    assert!(second.changes_deferred >= 3);
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof and worker binary"]
async fn full_cli_syncs_membership_created_while_worker_was_offline() {
    use std::os::unix::fs::PermissionsExt;

    struct SyntheticSupport(std::path::PathBuf);
    impl Drop for SyntheticSupport {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(self.0.join("opportunity/commenter-digest.key"));
            let _ = std::fs::remove_dir(self.0.join("opportunity"));
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let (db, domain, digest) = prepare().await;
    let root = std::env::temp_dir().join(format!("opportunity-cli-proof-{}", Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).unwrap();
    let support = SyntheticSupport(root);
    std::fs::create_dir(support.0.join("opportunity")).unwrap();
    std::fs::set_permissions(
        support.0.join("opportunity"),
        std::fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    let key = support.0.join("opportunity/commenter-digest.key");
    std::fs::write(&key, [42_u8; 32]).unwrap();
    std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o600)).unwrap();
    // Establish the existing 0177 baseline before adding the offline membership.
    sync_comment_mentions_for_domain(&db, &digest, domain)
        .await
        .unwrap();
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let prior_card = p1(&db).await;
    let prior_k = prior_card["demand"]["groups"][0]["series"]
        .as_array()
        .unwrap()
        .iter()
        .find(|period| period["periodStart"] == "2026-11-02")
        .unwrap()["k"]
        .as_i64()
        .unwrap();
    insert_offline_membership(&db).await;
    let before: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_opportunity_comment_mention \
        WHERE problem_ref=md5('metric-problem:1')::uuid AND comment_external_id='c-work-0-30'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(before, 0);
    let schema: String = sqlx::query_scalar("SELECT current_schema()")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let binary = std::env::var_os("OPPORTUNITY_TEST_WORKER_BIN").expect("synthetic worker binary");
    let output = tokio::process::Command::new(binary)
        .env_clear()
        .env(
            "LINGGAN_LOCAL_DATABASE_URL",
            std::env::var_os("OPPORTUNITY_PROOF_DATABASE_URL").unwrap(),
        )
        .env("LINGGAN_SUPPORT_DIR", &support.0)
        .env("LINGGAN_OPPORTUNITY_CARD", "enabled")
        .arg("rebuild-cards")
        .arg("--domain")
        .arg(domain.to_string())
        .arg("--full")
        .arg("--schema")
        .arg(schema)
        .output()
        .await
        .unwrap();
    assert!(
        output.status.success(),
        "full CLI failed with {}",
        output.status
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["cardsBuilt"], 3);
    let after: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_opportunity_comment_mention \
        WHERE problem_ref=md5('metric-problem:1')::uuid AND comment_external_id='c-work-0-30'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        after, 1,
        "full CLI must first project the offline membership"
    );
    let card = p1(&db).await;
    let series = card["demand"]["groups"][0]["series"].as_array().unwrap();
    assert_eq!(
        series
            .iter()
            .find(|period| period["periodStart"] == "2026-11-02")
            .unwrap()["k"],
        prior_k + 1
    );
}

async fn insert_offline_membership(db: &linggan_storage_postgres::Database) {
    sqlx::raw_sql(r#"
        ALTER TABLE linggan_comment_research_request DISABLE TRIGGER ALL;
        INSERT INTO linggan_comment_research_request(request_ref,command_ref,domain_ref,work_ref,source_ref,
          observation_role,knowledge_cutoff,input_hash,input_fingerprint,task_config_ref,batch_ref,method_version,created_at)
        SELECT md5('offline-cli-request')::uuid,md5('offline-cli-command')::uuid,
          '00000000-0000-4000-8000-000000000001',comment.content_public_ref,comment.material_ref,
          'primary','2026-11-05T00:00:00Z',repeat('b',64),repeat('c',64),setting.current_config_ref,
          md5('offline-cli-batch')::uuid,'comment-understanding.v1','2026-11-05T00:00:00Z'
        FROM linggan_material_comment comment CROSS JOIN linggan_ai_task_setting setting
        WHERE comment.comment_external_id='c-work-0-30' AND setting.task_key='comment_understanding';
        ALTER TABLE linggan_comment_research_request ENABLE TRIGGER ALL;
        INSERT INTO linggan_comment_research_result(request_ref,invocation_ref,result,created_at)
        SELECT request_ref,'00000000-0000-4000-8000-000000004003','{}',created_at
        FROM linggan_comment_research_request
        ON CONFLICT (request_ref) DO NOTHING;
        INSERT INTO linggan_comment_problem_membership(request_ref,signal_ordinal,definition_ref,origin_invocation_ref,created_at)
        VALUES(md5('offline-cli-request')::uuid,0,md5('metric-definition:1')::uuid,
          '00000000-0000-4000-8000-000000004003','2026-11-05T00:00:00Z');
    "#).execute(db.pool()).await.unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn card_snapshot_includes_membership_committed_after_prior_sync() {
    let (db, domain, digest) = prepare().await;
    sync_comment_mentions_for_domain(&db, &digest, domain)
        .await
        .unwrap();
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let previous: i64 = p1(&db).await["demand"]["groups"][0]["series"]
        .as_array()
        .unwrap()
        .iter()
        .find(|period| period["periodStart"] == "2026-11-02")
        .unwrap()["k"]
        .as_i64()
        .unwrap();
    insert_offline_membership(&db).await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let current: i64 = p1(&db).await["demand"]["groups"][0]["series"]
        .as_array()
        .unwrap()
        .iter()
        .find(|period| period["periodStart"] == "2026-11-02")
        .unwrap()["k"]
        .as_i64()
        .unwrap();
    assert_eq!(
        current,
        previous + 1,
        "the card must include a membership already committed before its snapshot"
    );
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn card_and_memberships_share_the_same_concurrent_snapshot() {
    let (db, domain, digest) = prepare().await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let previous: i64 = p1(&db).await["demand"]["groups"][0]["series"]
        .as_array()
        .unwrap()
        .iter()
        .find(|period| period["periodStart"] == "2026-11-02")
        .unwrap()["k"]
        .as_i64()
        .unwrap();
    insert_offline_membership(&db).await;
    sqlx::raw_sql(r#"
        ALTER TABLE linggan_comment_research_request DISABLE TRIGGER ALL;
        INSERT INTO linggan_comment_research_request(request_ref,command_ref,domain_ref,work_ref,source_ref,
          observation_role,knowledge_cutoff,input_hash,input_fingerprint,task_config_ref,batch_ref,method_version,created_at)
        SELECT md5('snapshot-late-request')::uuid,md5('snapshot-late-command')::uuid,
          '00000000-0000-4000-8000-000000000001',comment.content_public_ref,comment.material_ref,
          'primary','2026-11-05T00:00:00Z',repeat('b',64),repeat('c',64),setting.current_config_ref,
          md5('snapshot-late-batch')::uuid,'comment-understanding.v1','2026-11-05T00:00:00Z'
        FROM linggan_material_comment comment CROSS JOIN linggan_ai_task_setting setting
        WHERE comment.comment_external_id='c-work-0-31' AND setting.task_key='comment_understanding';
        ALTER TABLE linggan_comment_research_request ENABLE TRIGGER ALL;
        INSERT INTO linggan_comment_research_result(request_ref,invocation_ref,result,created_at)
        SELECT request_ref,'00000000-0000-4000-8000-000000004003','{}',created_at
        FROM linggan_comment_research_request
        ON CONFLICT (request_ref) DO NOTHING;
        CREATE FUNCTION synthetic_mention_snapshot_barrier() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
          IF NEW.comment_external_id='c-work-0-30' THEN
            PERFORM pg_advisory_xact_lock(hashtextextended('synthetic-mention-snapshot-barrier',0));
          END IF;
          RETURN NEW;
        END $$;
        CREATE TRIGGER synthetic_mention_snapshot_barrier BEFORE INSERT ON linggan_opportunity_comment_mention
        FOR EACH ROW EXECUTE FUNCTION synthetic_mention_snapshot_barrier();
    "#).execute(db.pool()).await.unwrap();
    let mut barrier = db.pool().begin().await.unwrap();
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('synthetic-mention-snapshot-barrier',0))",
    )
    .execute(&mut *barrier)
    .await
    .unwrap();
    let pending = spawn_full_rebuild_until_lock(
        &db,
        domain,
        "%INSERT INTO linggan_opportunity_comment_mention%",
    )
    .await;
    sqlx::query("INSERT INTO linggan_comment_problem_membership(request_ref,signal_ordinal,definition_ref,origin_invocation_ref,created_at) \
         VALUES(md5('snapshot-late-request')::uuid,0,md5('metric-definition:1')::uuid, \
           '00000000-0000-4000-8000-000000004003','2026-11-05T00:00:00Z')")
        .execute(db.pool()).await.unwrap();
    barrier.rollback().await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(30), pending)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let first = p1(&db).await;
    let first_k = first["demand"]["groups"][0]["series"]
        .as_array()
        .unwrap()
        .iter()
        .find(|period| period["periodStart"] == "2026-11-02")
        .unwrap()["k"]
        .as_i64()
        .unwrap();
    assert_eq!(
        first_k,
        previous + 1,
        "a later commit must not enter the earlier snapshot"
    );
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let second = p1(&db).await;
    let second_k = second["demand"]["groups"][0]["series"]
        .as_array()
        .unwrap()
        .iter()
        .find(|period| period["periodStart"] == "2026-11-02")
        .unwrap()["k"]
        .as_i64()
        .unwrap();
    assert_eq!(
        second_k,
        previous + 2,
        "the next snapshot must include the later commit"
    );
}

type RebuildTask = tokio::task::JoinHandle<
    Result<linggan_intelligence::opportunity::CardRebuildReport, CardError>,
>;

/// Start a full rebuild and return once it waits on `pattern`. A capture that loses the
/// NOWAIT race to an unrelated lock holder (for example autovacuum) is retried, and any
/// other early exit fails with the rebuild's own result instead of a bare lock timeout.
async fn spawn_full_rebuild_until_lock(
    db: &linggan_storage_postgres::Database,
    domain: Uuid,
    pattern: &str,
) -> RebuildTask {
    for _ in 0..5 {
        let rebuild_db = db.clone();
        let task: RebuildTask = tokio::spawn(async move {
            let digest = CommenterDigest::from_key(vec![42; 32]).unwrap();
            rebuild_opportunity_cards(&rebuild_db, domain, &digest, CardRebuildMode::Full).await
        });
        if wait_for_lock_or_exit(db, pattern, &task).await {
            return task;
        }
        match task.await.unwrap() {
            Err(CardError::SourcesBusy) => {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
            other => panic!("the rebuild finished before waiting on {pattern}: {other:?}"),
        }
    }
    panic!("card sources stayed busy before waiting on {pattern}");
}

/// True once a query matching `pattern` waits on a lock; false if `task` ended first.
async fn wait_for_lock_or_exit<T>(
    db: &linggan_storage_postgres::Database,
    pattern: &str,
    task: &tokio::task::JoinHandle<T>,
) -> bool {
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            let waiting: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_stat_activity \
                WHERE datname=current_database() AND wait_event_type='Lock' AND query LIKE $1)",
            )
            .bind(pattern)
            .fetch_one(db.pool())
            .await
            .unwrap();
            if waiting {
                return true;
            }
            if task.is_finished() {
                return false;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no lock wait on {pattern} within 30s"))
}

/// A withdrawal that should queue behind an in-flight card write.
async fn assert_withdrawal_waits<T>(
    db: &linggan_storage_postgres::Database,
    task: &tokio::task::JoinHandle<T>,
) {
    assert!(
        wait_for_lock_or_exit(
            db,
            "%INSERT INTO linggan_material_comment_restriction%",
            task
        )
        .await,
        "the withdrawal must wait for the card write"
    );
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn card_uses_canonical_metrics_debounces_and_removes_withdrawn_voices() {
    let (db, domain, digest) = prepare().await;
    let _events_gate = enable_source_events(&db).await;
    let waiting = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Due)
        .await
        .unwrap();
    assert_eq!(waiting.cards_built, 0);
    assert!(waiting.changes_deferred >= 3);
    sqlx::query("UPDATE linggan_opportunity_card_change SET changed_at=clock_timestamp()-interval '301 seconds'")
        .execute(db.pool()).await.unwrap();
    let first = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Due)
        .await
        .unwrap();
    assert_eq!(first.cards_built, 3);
    let value = p1(&db).await;
    let group = &value["demand"]["groups"][0];
    assert!(group["protocolVersion"].is_null());
    assert_eq!(group["current"]["periodStart"], "2026-11-09");
    assert_eq!(
        (
            group["current"]["k"].as_i64(),
            group["current"]["n"].as_i64()
        ),
        (Some(0), Some(0))
    );
    assert!(group["current"]["ratePer1k"].is_null());
    assert!(group["current"]["ciPer1k"].is_null());
    assert!(
        group["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|flag| flag == "insufficient_sample")
    );
    assert_eq!(
        (
            group["baseline"]["k"].as_i64(),
            group["baseline"]["n"].as_i64()
        ),
        (Some(13), Some(4600))
    );
    assert_eq!(group["mentionersTotal"], 14);
    assert_eq!(group["evidenceTier"], "established");
    let previous = group["series"]
        .as_array()
        .unwrap()
        .iter()
        .find(|period| period["periodStart"] == "2026-11-02")
        .unwrap();
    assert_eq!(
        (previous["k"].as_i64(), previous["n"].as_i64()),
        (Some(10), Some(1000))
    );
    assert_eq!(value["supply"]["state"], "not_evaluated");
    assert!(value["supply"]["counts"].is_null());
    assert_eq!(value["demand"]["userMethods"]["status"], "unavailable");
    let voices = value["demand"]["sampleVoices"].as_array().unwrap();
    assert_eq!(voices.len(), 3);
    assert_eq!(voices[0]["likes"], 40);
    assert_eq!(voices[1]["likes"], 30);
    assert_eq!(voices[2]["likes"], 20);
    let next = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Due)
        .await
        .unwrap();
    assert_eq!(
        next.cards_built, 0,
        "an unchanged input must not generate another card"
    );
    if std::env::var_os("OPPORTUNITY_PRINT_SYNTHETIC_SNAPSHOT").is_some() {
        println!(
            "SYNTHETIC_P1_SNAPSHOT\n{}",
            serde_json::to_string_pretty(&value).unwrap()
        );
    }
    let expected: Value = serde_json::from_str(include_str!("p1-card.snapshot.json")).unwrap();
    assert_eq!(
        value, expected,
        "P1's synthetic card must match its reviewed snapshot"
    );

    assert_card_event_debounce(&db, domain, &digest, &value).await;
    assert_engagement_reference_cutoff(&db, domain, &digest).await;
    assert_projection_and_withdrawal(&db, domain, &digest, &value).await;
    let live = assert_withdrawal_precedes_rebuild(&db, domain, &digest).await;
    assert_rebuild_precedes_withdrawal(&db, domain, &digest, &live).await;
}

async fn assert_card_event_debounce(
    db: &linggan_storage_postgres::Database,
    domain: Uuid,
    digest: &CommenterDigest,
    value: &Value,
) {
    // An upstream event is durably transferred and debounced, without needing another worker.
    sqlx::query("SELECT linggan_opportunity_card_source_changed('domain',$1)")
        .bind(domain.to_string())
        .execute(db.pool())
        .await
        .unwrap();
    let deferred = rebuild_opportunity_cards(db, domain, digest, CardRebuildMode::Due)
        .await
        .unwrap();
    assert_eq!(deferred.cards_built, 0);
    assert!(deferred.changes_deferred >= 3);
    let events: i64 =
        sqlx::query_scalar("SELECT count(*) FROM linggan_opportunity_card_source_event")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(
        events, 0,
        "source events must be consumed only after problem changes are queued"
    );
    // Another event arrives after the first pending window elapsed. It must not restart the timer.
    sqlx::query("SELECT linggan_opportunity_card_source_changed('domain',$1)")
        .bind(domain.to_string())
        .execute(db.pool())
        .await
        .unwrap();
    sqlx::query("UPDATE linggan_opportunity_card_change SET queued_at=clock_timestamp()-interval '301 seconds'")
        .execute(db.pool()).await.unwrap();
    let delivered = rebuild_opportunity_cards(db, domain, digest, CardRebuildMode::Due)
        .await
        .unwrap();
    assert_eq!(delivered.cards_built, 3);
    assert_eq!(p1(db).await, *value);
}

async fn assert_engagement_reference_cutoff(
    db: &linggan_storage_postgres::Database,
    domain: Uuid,
    digest: &CommenterDigest,
) {
    // A known like in the existing discovery lane counts as a work engagement reference,
    // but only after its observation exists at the card's as_of.
    sqlx::raw_sql(r#"
        INSERT INTO linggan_runtime_task(task_id,task_spec_hash,task_spec,source,platform,page_type,created_at)
        VALUES(md5('card-like-task')::uuid,repeat('a',64),'{}','manual','xhs','seed','2026-01-01T00:00:00Z');
        INSERT INTO linggan_runtime_attempt(attempt_id,task_id,producer_instance_id,started_at)
        VALUES(md5('card-like-attempt')::uuid,md5('card-like-task')::uuid,md5('card-like-producer')::uuid,'2026-01-01T00:00:00Z');
        INSERT INTO linggan_runtime_capture_package(package_ref,attempt_id,task_id,producer_instance_id,
          package_kind,platform,package_hash,observed_at,captured_at,coverage,payload,accepted_at)
        VALUES(md5('card-like-package')::uuid,md5('card-like-attempt')::uuid,md5('card-like-task')::uuid,
          md5('card-like-producer')::uuid,'discovery_search','xhs',repeat('b',64),'2026-11-05T00:00:00Z',
          '2026-11-05T00:00:00Z','{}','{}','2026-11-05T00:00:00Z');
        INSERT INTO linggan_runtime_record_disposition(package_ref,record_ordinal,disposition,reason,created_at)
        VALUES(md5('card-like-package')::uuid,0,'accepted_for_library_content','synthetic','2026-11-05T00:00:00Z');
        INSERT INTO linggan_material_discovery_finding(material_ref,content_public_ref,package_ref,record_ordinal,
          discovery_kind,result_position,observed_at,title_state,creator_state,published_at_source_text_state,
          like_count,like_count_state,created_at)
        VALUES(md5('card-like-finding')::uuid,md5('creator-work:c1-a')::uuid,md5('card-like-package')::uuid,0,
          'discovery_search',1,'2026-11-05T00:00:00Z','UNKNOWN','UNKNOWN','UNKNOWN',600,'KNOWN','2026-11-11T00:00:00Z');
    "#).execute(db.pool()).await.unwrap();
    rebuild_opportunity_cards(db, domain, digest, CardRebuildMode::Full)
        .await
        .unwrap();
    assert!(
        p1(db).await["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|flag| flag == "engagement_reference_missing")
    );
    sqlx::raw_sql(
        "ALTER TABLE linggan_material_discovery_finding DISABLE TRIGGER USER; \
        UPDATE linggan_material_discovery_finding SET created_at='2026-11-09T00:00:00Z' \
        WHERE material_ref=md5('card-like-finding')::uuid; \
        ALTER TABLE linggan_material_discovery_finding ENABLE TRIGGER USER",
    )
    .execute(db.pool())
    .await
    .unwrap();
    rebuild_opportunity_cards(db, domain, digest, CardRebuildMode::Full)
        .await
        .unwrap();
    assert!(
        !p1(db).await["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|flag| flag == "engagement_reference_missing")
    );
}

async fn assert_projection_and_withdrawal(
    db: &linggan_storage_postgres::Database,
    domain: Uuid,
    digest: &CommenterDigest,
    value: &Value,
) {
    let voices = value["demand"]["sampleVoices"].as_array().unwrap();
    let content = voices[0]["commentRef"]["contentRef"].as_str().unwrap();
    let comment = voices[0]["commentRef"]["commentExternalId"]
        .as_str()
        .unwrap();
    // A projection arriving after the card's as_of cannot influence the card's order.
    sqlx::raw_sql("ALTER TABLE linggan_material_comment_engagement DISABLE TRIGGER USER; \
        UPDATE linggan_material_comment_engagement SET created_at='2026-11-11T00:00:00Z' \
        WHERE material_ref IN (SELECT material_ref FROM linggan_material_comment WHERE comment_external_id='c-work-0-1'); \
        ALTER TABLE linggan_material_comment_engagement ENABLE TRIGGER USER")
        .execute(db.pool()).await.unwrap();
    rebuild_opportunity_cards(db, domain, digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let before_projection = p1(db).await;
    let before_voices = before_projection["demand"]["sampleVoices"]
        .as_array()
        .unwrap();
    assert_eq!(
        before_voices
            .iter()
            .map(|voice| voice["likes"].as_i64())
            .collect::<Vec<_>>(),
        vec![Some(30), Some(20), Some(10)]
    );
    sqlx::raw_sql("ALTER TABLE linggan_material_comment_engagement DISABLE TRIGGER USER; \
        UPDATE linggan_material_comment_engagement SET created_at='2026-11-09T00:00:00Z' \
        WHERE material_ref IN (SELECT material_ref FROM linggan_material_comment WHERE comment_external_id='c-work-0-1'); \
        ALTER TABLE linggan_material_comment_engagement ENABLE TRIGGER USER")
        .execute(db.pool()).await.unwrap();
    rebuild_opportunity_cards(db, domain, digest, CardRebuildMode::Full)
        .await
        .unwrap();
    assert_eq!(p1(db).await["demand"]["sampleVoices"][0]["likes"], 40);

    sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,restricted_at,reason) VALUES($1::uuid,$2,'2026-11-09T00:00:00Z','synthetic withdrawal')")
        .bind(content).bind(comment).execute(db.pool()).await.unwrap();
    let retained: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_opportunity_opportunity_card WHERE problem_ref=md5('metric-problem:1')::uuid")
        .fetch_one(db.pool()).await.unwrap();
    assert_eq!(
        retained, 0,
        "withdrawal must remove stale text before debounce expires"
    );
    let rebuilt = rebuild_opportunity_cards(db, domain, digest, CardRebuildMode::Full)
        .await
        .unwrap();
    assert_eq!(rebuilt.cards_built, 3);
    let after = p1(db).await;
    let voices = after["demand"]["sampleVoices"].as_array().unwrap();
    assert_eq!(voices.len(), 3);
    assert!(
        voices
            .iter()
            .all(|voice| voice["commentRef"]["commentExternalId"] != comment)
    );
    assert_eq!(
        voices[2]["likes"], 10,
        "the next eligible voice fills the vacated slot"
    );
    let invariants = check_invariants(db).await.unwrap();
    let i9 = invariants
        .checks
        .iter()
        .find(|check| check.id == "I9")
        .unwrap();
    assert!(i9.available);
    assert_eq!(i9.violations, 0);
    rebuild_opportunity_cards(db, domain, digest, CardRebuildMode::Due)
        .await
        .unwrap();
}

async fn assert_withdrawal_precedes_rebuild(
    db: &linggan_storage_postgres::Database,
    domain: Uuid,
    digest: &CommenterDigest,
) -> Value {
    // A withdrawal which starts first makes a stale card transaction retry safely.
    let live = p1(db).await;
    let content = live["demand"]["sampleVoices"][0]["commentRef"]["contentRef"]
        .as_str()
        .unwrap()
        .to_owned();
    let comment = live["demand"]["sampleVoices"][0]["commentRef"]["commentExternalId"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut withdrawing = db.pool().begin().await.unwrap();
    sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,restricted_at,reason) \
        VALUES($1::uuid,$2,'2026-11-09T00:00:00Z','synthetic concurrent withdrawal')")
        .bind(&content).bind(&comment).execute(&mut *withdrawing).await.unwrap();
    let error = rebuild_opportunity_cards(db, domain, digest, CardRebuildMode::Full)
        .await
        .unwrap_err();
    assert!(matches!(error, CardError::SourcesBusy), "{error:?}");
    withdrawing.commit().await.unwrap();
    rebuild_opportunity_cards(db, domain, digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let live = p1(db).await;
    assert!(
        live["demand"]["sampleVoices"]
            .as_array()
            .unwrap()
            .iter()
            .all(|voice| voice["commentRef"]["commentExternalId"] != comment)
    );

    live
}

async fn assert_rebuild_precedes_withdrawal(
    db: &linggan_storage_postgres::Database,
    domain: Uuid,
    digest: &CommenterDigest,
    live: &Value,
) {
    // When the rebuild starts first, the writer waits and then removes the saved card atomically.
    rebuild_opportunity_cards(db, domain, digest, CardRebuildMode::Due)
        .await
        .unwrap();
    sqlx::raw_sql(r#"
        INSERT INTO observation_domain(domain_ref,name) VALUES(md5('unrelated-domain')::uuid,'synthetic unrelated domain');
        INSERT INTO linggan_material_content(platform,content_external_id,public_ref,first_package_ref,created_at)
        SELECT 'xhs','synthetic-unrelated',md5('unrelated-work')::uuid,first_package_ref,'2026-01-01T00:00:00Z'
        FROM linggan_material_content WHERE public_ref='00000000-0000-4000-8000-000000000100';
        INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,use_kind,basis_kind,package_ref,created_at)
        SELECT md5('unrelated-usage')::uuid,public_ref,md5('unrelated-domain')::uuid,'primary','domain_research',
          'legacy_domain_migration',first_package_ref,'2026-01-01T00:00:00Z'
        FROM linggan_material_content WHERE public_ref=md5('unrelated-work')::uuid;
    "#).execute(db.pool()).await.unwrap();
    let content = live["demand"]["sampleVoices"][0]["commentRef"]["contentRef"]
        .as_str()
        .unwrap()
        .to_owned();
    let comment = live["demand"]["sampleVoices"][0]["commentRef"]["commentExternalId"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut barrier = db.pool().begin().await.unwrap();
    sqlx::query("SELECT problem_ref FROM linggan_opportunity_opportunity_card WHERE problem_ref=md5('metric-problem:1')::uuid FOR UPDATE")
        .fetch_one(&mut *barrier).await.unwrap();
    let pending_rebuild = spawn_full_rebuild_until_lock(
        db,
        domain,
        "%INSERT INTO linggan_opportunity_opportunity_card%",
    )
    .await;
    tokio::time::timeout(std::time::Duration::from_secs(3), sqlx::query(
        "INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason) \
         VALUES(md5('unrelated-work')::uuid,'unrelated-comment','synthetic unrelated withdrawal')")
        .execute(db.pool())).await.expect("an unrelated domain must not wait for the rebuild").unwrap();
    let pool = db.pool().clone();
    let withdrawal_comment = comment.clone();
    let pending_withdrawal = tokio::spawn(async move {
        sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,restricted_at,reason) \
            VALUES($1::uuid,$2,'2026-11-09T00:00:00Z','synthetic concurrent withdrawal')")
            .bind(content).bind(withdrawal_comment).execute(&pool).await
    });
    assert_withdrawal_waits(db, &pending_withdrawal).await;
    barrier.rollback().await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(30), pending_rebuild)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(30), pending_withdrawal)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let retained: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_opportunity_opportunity_card \
        WHERE problem_ref=md5('metric-problem:1')::uuid",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        retained, 0,
        "the later withdrawal cannot leave a stale card"
    );
    rebuild_opportunity_cards(db, domain, digest, CardRebuildMode::Full)
        .await
        .unwrap();
    assert!(
        p1(db).await["demand"]["sampleVoices"]
            .as_array()
            .unwrap()
            .iter()
            .all(|voice| voice["commentRef"]["commentExternalId"] != comment)
    );
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn withdrawal_does_not_deadlock_when_a_voice_moves_between_cards() {
    let (db, domain, digest) = prepare().await;
    sqlx::raw_sql(r#"
        ALTER TABLE linggan_material_comment DISABLE TRIGGER USER;
        UPDATE linggan_material_comment SET body_text='SYNTHETIC additional voice '||comment_external_id,body_state='KNOWN'
        WHERE comment_external_id IN ('c-work-0-20','c-work-0-21','c-work-0-22');
        ALTER TABLE linggan_material_comment ENABLE TRIGGER USER;
        INSERT INTO linggan_comment_clean_cache(source_ref,cleaner_version,raw_sha256,research_text,clean_state,clean_reasons,created_at)
        SELECT material_ref,'comment-clean.v2',repeat('a',64),body_text,'direct','[]','2026-11-09T00:00:00Z'
        FROM linggan_material_comment WHERE comment_external_id IN ('c-work-0-20','c-work-0-21','c-work-0-22');
        INSERT INTO linggan_material_comment_engagement(material_ref,like_count,like_count_state,parser_version,created_at)
        SELECT material_ref,CASE comment_external_id WHEN 'c-work-0-20' THEN 30 WHEN 'c-work-0-21' THEN 20 ELSE 10 END,
          'KNOWN','comment-like.v1','2026-11-09T00:00:00Z'
        FROM linggan_material_comment WHERE comment_external_id IN ('c-work-0-20','c-work-0-21','c-work-0-22');
        DELETE FROM linggan_comment_clean_cache WHERE source_ref IN
         (SELECT material_ref FROM linggan_material_comment WHERE comment_external_id='c-work-0-4');
        INSERT INTO linggan_comment_problem_membership(request_ref,signal_ordinal,definition_ref,origin_invocation_ref,created_at)
        VALUES(md5('metric-request:c-work-0-1')::uuid,1,md5('metric-definition:2')::uuid,
          '00000000-0000-4000-8000-000000004003','2026-11-05T00:00:00Z');
    "#).execute(db.pool()).await.unwrap();
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let content: Uuid = sqlx::query_scalar(
        "SELECT content_public_ref FROM linggan_material_comment WHERE comment_external_id='c-work-0-1'",
    ).fetch_one(db.pool()).await.unwrap();
    let original_cards: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_opportunity_card_voice_ref \
         WHERE content_ref=$1 AND comment_external_id='c-work-0-1' \
           AND problem_ref IN (md5('metric-problem:1')::uuid,md5('metric-problem:2')::uuid)",
    )
    .bind(content)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        original_cards, 2,
        "both original cards must contain the shared voice"
    );
    sqlx::raw_sql(r#"
        ALTER TABLE linggan_material_comment_engagement DISABLE TRIGGER USER;
        UPDATE linggan_material_comment_engagement SET like_count=0
        WHERE material_ref IN (SELECT material_ref FROM linggan_material_comment WHERE comment_external_id='c-work-0-1');
        ALTER TABLE linggan_material_comment_engagement ENABLE TRIGGER USER;
        CREATE FUNCTION synthetic_cross_card_barrier() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
          IF NEW.problem_ref=md5('metric-problem:2')::uuid THEN
            IF EXISTS (SELECT 1 FROM jsonb_array_elements(NEW.payload#>'{demand,sampleVoices}') voice
              WHERE voice#>>'{commentRef,commentExternalId}'='c-work-0-1') THEN
              RAISE EXCEPTION 'synthetic_first_card_must_drop_shared_voice';
            END IF;
            PERFORM pg_advisory_xact_lock(hashtextextended('synthetic-cross-card-barrier',0));
          END IF;
          RETURN NEW;
        END $$;
        CREATE TRIGGER synthetic_cross_card_barrier AFTER UPDATE OF payload ON linggan_opportunity_opportunity_card
        FOR EACH ROW EXECUTE FUNCTION synthetic_cross_card_barrier();
    "#).execute(db.pool()).await.unwrap();
    let mut barrier = db.pool().begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('synthetic-cross-card-barrier',0))")
        .execute(&mut *barrier)
        .await
        .unwrap();
    let pending = spawn_full_rebuild_until_lock(
        &db,
        domain,
        "%INSERT INTO linggan_opportunity_opportunity_card%",
    )
    .await;
    let pool = db.pool().clone();
    let withdrawing = tokio::spawn(async move {
        sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason) \
             VALUES($1,'c-work-0-1','synthetic cross-card withdrawal')")
            .bind(content).execute(&pool).await
    });
    assert_withdrawal_waits(&db, &withdrawing).await;
    barrier.rollback().await.unwrap();
    let rebuild = tokio::time::timeout(std::time::Duration::from_secs(30), pending)
        .await
        .unwrap()
        .unwrap();
    let withdrawal = tokio::time::timeout(std::time::Duration::from_secs(30), withdrawing)
        .await
        .unwrap()
        .unwrap();
    assert!(
        rebuild.is_ok(),
        "card rebuild must not deadlock: {rebuild:?}"
    );
    assert!(
        withdrawal.is_ok(),
        "withdrawal must not deadlock: {withdrawal:?}"
    );
    assert!(!payload_contains_comment(&db, content).await);
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn legacy_empty_restriction_identity_remains_accepted_when_disabled() {
    let (db, _domain, _digest) = prepare().await;
    let content: Uuid = sqlx::query_scalar(
        "SELECT content_public_ref FROM linggan_material_comment WHERE comment_external_id='c-work-0-1'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason) \
         VALUES($1,'','synthetic legacy empty identity')")
        .bind(content)
        .execute(db.pool())
        .await
        .unwrap();
    let persisted: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM linggan_material_comment_restriction \
         WHERE content_public_ref=$1 AND comment_external_id='')",
    )
    .bind(content)
    .fetch_one(db.pool())
    .await
    .unwrap();
    let events: i64 =
        sqlx::query_scalar("SELECT count(*) FROM linggan_opportunity_card_source_event")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert!(
        persisted,
        "the new trigger must preserve the existing table contract"
    );
    assert_eq!(
        events, 0,
        "the disabled feature must not queue source events"
    );
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn disabled_card_does_not_require_new_permissions_for_restriction_writes() {
    let (db, domain, digest) = prepare().await;
    let content: Uuid = sqlx::query_scalar(
        "SELECT content_public_ref FROM linggan_material_comment WHERE comment_external_id='c-work-0-1'",
    ).fetch_one(db.pool()).await.unwrap();
    // A card may remain after the feature is switched off; withdrawal still removes it.
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    assert!(payload_contains_comment(&db, content).await);
    let schema: String = sqlx::query_scalar("SELECT current_schema()")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert!(
        schema
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    );
    let role = format!("restriction_writer_{}", Uuid::new_v4().simple());
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE ROLE {role} NOLOGIN; GRANT USAGE ON SCHEMA {schema} TO {role}; GRANT INSERT ON {schema}.linggan_material_comment_restriction TO {role}")))
        .execute(db.pool()).await.unwrap();
    let has_card_privilege: bool = sqlx::query_scalar("SELECT has_table_privilege($1,'linggan_opportunity_card_source_guard','INSERT') OR has_table_privilege($1,'linggan_opportunity_opportunity_card','DELETE')")
        .bind(&role).fetch_one(db.pool()).await.unwrap();
    assert!(!has_card_privilege);
    let can_call_trigger: bool = sqlx::query_scalar("SELECT has_function_privilege($1,'linggan_opportunity_card_restriction_gate()','EXECUTE') OR has_function_privilege($1,'linggan_opportunity_card_restriction_changed()','EXECUTE')")
        .bind(&role).fetch_one(db.pool()).await.unwrap();
    assert!(!can_call_trigger);
    let mut tx = db.pool().begin().await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!("SET LOCAL ROLE {role}")))
        .execute(&mut *tx)
        .await
        .unwrap();
    let search_path_before: String = sqlx::query_scalar("SELECT current_setting('search_path')")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason) VALUES($1,'c-work-0-1','synthetic restricted writer')")
        .bind(content).execute(&mut *tx).await.expect("disabled card must not require privileges on new card tables");
    let search_path_after: String = sqlx::query_scalar("SELECT current_setting('search_path')")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(search_path_before, search_path_after);
    tx.commit().await.unwrap();
    let persisted: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM linggan_material_comment_restriction WHERE content_public_ref=$1 AND comment_external_id='c-work-0-1')")
        .bind(content).fetch_one(db.pool()).await.unwrap();
    assert!(persisted);
    assert!(!payload_contains_comment(&db, content).await);
    let events: i64 =
        sqlx::query_scalar("SELECT count(*) FROM linggan_opportunity_card_source_event")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(events, 0);
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn enabled_restriction_writer_can_insert_update_and_delete_without_card_privileges() {
    let (db, domain, digest) = prepare().await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let first_content: Uuid = sqlx::query_scalar("SELECT content_public_ref FROM linggan_material_comment WHERE comment_external_id='c-work-0-1'")
        .fetch_one(db.pool()).await.unwrap();
    let second_content: Uuid = sqlx::query_scalar("SELECT content_public_ref FROM linggan_material_comment WHERE comment_external_id='c-work-0-2'")
        .fetch_one(db.pool()).await.unwrap();
    let _gate = enable_source_events(&db).await;
    let schema: String = sqlx::query_scalar("SELECT current_schema()")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert!(
        schema
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    );
    let role = format!("restriction_writer_{}", Uuid::new_v4().simple());
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE ROLE {role} NOLOGIN; GRANT USAGE ON SCHEMA {schema} TO {role}; GRANT SELECT,INSERT,UPDATE,DELETE ON {schema}.linggan_material_comment_restriction TO {role}")))
        .execute(db.pool()).await.unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!("SET LOCAL ROLE {role}")))
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason) VALUES($1,'c-work-0-1','synthetic enabled writer')")
        .bind(first_content).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    assert!(!payload_contains_comment(&db, first_content).await);
    let queued: i64 =
        sqlx::query_scalar("SELECT count(*) FROM linggan_opportunity_card_source_event")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert!(queued > 0);
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let contains_second: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM linggan_opportunity_card_voice_ref WHERE content_ref=$1 AND comment_external_id='c-work-0-2')")
        .bind(second_content).fetch_one(db.pool()).await.unwrap();
    assert!(contains_second);
    let mut tx = db.pool().begin().await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!("SET LOCAL ROLE {role}")))
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE linggan_material_comment_restriction SET content_public_ref=$2,comment_external_id='c-work-0-2' WHERE content_public_ref=$1 AND comment_external_id='c-work-0-1'")
        .bind(first_content).bind(second_content).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    let contains_second: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM linggan_opportunity_card_voice_ref WHERE content_ref=$1 AND comment_external_id='c-work-0-2')")
        .bind(second_content).fetch_one(db.pool()).await.unwrap();
    assert!(!contains_second);
    let mut tx = db.pool().begin().await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!("SET LOCAL ROLE {role}")))
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM linggan_material_comment_restriction WHERE content_public_ref=$1 AND comment_external_id='c-work-0-2'")
        .bind(second_content).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    let still_restricted: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM linggan_material_comment_restriction WHERE content_public_ref=$1 AND comment_external_id='c-work-0-2')")
        .bind(second_content).fetch_one(db.pool()).await.unwrap();
    assert!(!still_restricted);
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn restriction_trigger_upgrade_rejects_an_owner_missing_helper_permission() {
    let migration = include_str!(
        "../../../../database/migrations/0221_opportunity_restriction_trigger_owner.sql"
    );
    assert_eq!(
        super::full_schema_fixture::FULL_MIGRATIONS
            .matches(migration)
            .count(),
        1
    );
    let before = super::full_schema_fixture::FULL_MIGRATIONS
        .replace(migration, "")
        .lines()
        .filter(|line| !line.contains("VALUES ('0221_opportunity_restriction_trigger_owner'"))
        .collect::<Vec<_>>()
        .join("\n");
    let url = std::env::var("OPPORTUNITY_PROOF_DATABASE_URL").expect("disposable proof URL");
    let db = linggan_storage_postgres::testing::isolated_proof_schema(
        &url,
        "opportunity_card_trigger_upgrade",
        &before,
    )
    .await
    .unwrap();
    let schema: String = sqlx::query_scalar("SELECT current_schema()")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert!(
        schema
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    );
    let role = format!("card_trigger_owner_{}", Uuid::new_v4().simple());
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE ROLE {role} NOLOGIN; GRANT USAGE,CREATE ON SCHEMA {schema} TO {role}; GRANT SELECT,INSERT,UPDATE ON {schema}.linggan_opportunity_card_source_guard TO {role}; ALTER FUNCTION {schema}.linggan_opportunity_card_restriction_gate() OWNER TO {role}; REVOKE CREATE ON SCHEMA {schema} FROM {role}; REVOKE ALL ON FUNCTION {schema}.linggan_opportunity_card_touch_source(uuid,text) FROM PUBLIC")))
        .execute(db.pool()).await.unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    let error = sqlx::raw_sql(migration)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        error
            .as_database_error()
            .and_then(|db| db.code())
            .as_deref(),
        Some("55000")
    );
    assert!(
        error
            .to_string()
            .contains("opportunity_restriction_trigger_owner_permissions_incomplete")
    );
    tx.rollback().await.unwrap();
    let security_definer: bool = sqlx::query_scalar("SELECT prosecdef FROM pg_proc WHERE oid='linggan_opportunity_card_restriction_gate()'::regprocedure")
        .fetch_one(db.pool()).await.unwrap();
    assert!(
        !security_definer,
        "a rejected migration must leave the old trigger unchanged"
    );
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("ALTER FUNCTION {schema}.linggan_opportunity_card_restriction_gate() OWNER TO CURRENT_USER; GRANT EXECUTE ON FUNCTION {schema}.linggan_opportunity_card_touch_source(uuid,text) TO PUBLIC; GRANT EXECUTE ON FUNCTION {schema}.linggan_opportunity_card_restriction_gate() TO {role}")))
        .execute(db.pool()).await.unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    let error = sqlx::raw_sql(migration)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        error
            .as_database_error()
            .and_then(|db| db.code())
            .as_deref(),
        Some("55000")
    );
    assert!(
        error
            .to_string()
            .contains("opportunity_restriction_default_grants_require_review")
    );
    tx.rollback().await.unwrap();
    let security_definer: bool = sqlx::query_scalar("SELECT prosecdef FROM pg_proc WHERE oid='linggan_opportunity_card_restriction_gate()'::regprocedure")
        .fetch_one(db.pool()).await.unwrap();
    assert!(!security_definer);
    println!(
        "Restriction trigger upgrade rejects missing helper privileges and extra ACLs atomically"
    );
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn withdrawal_rolls_back_when_trigger_owner_cannot_see_voice_index() {
    let (db, domain, digest) = prepare().await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let content: Uuid = sqlx::query_scalar("SELECT content_public_ref FROM linggan_material_comment WHERE comment_external_id='c-work-0-1'")
        .fetch_one(db.pool()).await.unwrap();
    assert!(payload_contains_comment(&db, content).await);
    let schema: String = sqlx::query_scalar("SELECT current_schema()")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert!(
        schema
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    );
    let role = format!("card_restriction_owner_{}", Uuid::new_v4().simple());
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE ROLE {role} NOLOGIN NOBYPASSRLS; GRANT USAGE,CREATE ON SCHEMA {schema} TO {role}; GRANT SELECT,DELETE ON {schema}.linggan_opportunity_opportunity_card TO {role}; GRANT SELECT ON {schema}.linggan_opportunity_card_voice_ref TO {role}; GRANT INSERT ON {schema}.linggan_opportunity_card_source_event TO {role}; ALTER FUNCTION {schema}.linggan_opportunity_card_restriction_changed() OWNER TO {role}; REVOKE CREATE ON SCHEMA {schema} FROM {role}; ALTER TABLE {schema}.linggan_opportunity_card_voice_ref ENABLE ROW LEVEL SECURITY; ALTER TABLE {schema}.linggan_opportunity_card_voice_ref FORCE ROW LEVEL SECURITY; CREATE POLICY synthetic_hide_voice ON {schema}.linggan_opportunity_card_voice_ref USING (false)")))
        .execute(db.pool()).await.unwrap();
    let error = sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason) VALUES($1,'c-work-0-1','synthetic hidden index')")
        .bind(content).execute(db.pool()).await.unwrap_err();
    assert_eq!(
        error
            .as_database_error()
            .and_then(|db| db.code())
            .as_deref(),
        Some("42501")
    );
    let restricted: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM linggan_material_comment_restriction WHERE content_public_ref=$1 AND comment_external_id='c-work-0-1')")
        .bind(content).fetch_one(db.pool()).await.unwrap();
    assert!(
        !restricted,
        "restriction must roll back when card invalidation cannot see its index"
    );
    assert!(payload_contains_comment(&db, content).await);
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn due_card_progresses_while_unrelated_source_events_remain() {
    let (db, domain, digest) = prepare().await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    sqlx::raw_sql(
        r#"
        INSERT INTO linggan_opportunity_card_change(problem_ref,changed_at)
        VALUES(md5('metric-problem:1')::uuid,clock_timestamp()-interval '301 seconds')
        ON CONFLICT(problem_ref) DO UPDATE SET changed_at=EXCLUDED.changed_at;
        INSERT INTO linggan_opportunity_card_source_event(event_kind,event_key)
        SELECT 'target',md5('unrelated-queue-target')::uuid::text FROM generate_series(1,1025);
    "#,
    )
    .execute(db.pool())
    .await
    .unwrap();
    let report = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Due)
        .await
        .expect("an unrelated backlog must not starve an already-due card");
    let remaining: i64 =
        sqlx::query_scalar("SELECT count(*) FROM linggan_opportunity_card_source_event")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(report.cards_built, 1);
    assert_eq!(remaining, 1, "the event transaction must stay bounded");
}

const FIXED_SNAPSHOT_BARRIER: &str = r#"
        DELETE FROM linggan_opportunity_card_change WHERE problem_ref<>md5('metric-problem:1')::uuid;
        UPDATE linggan_opportunity_card_change SET changed_at=clock_timestamp()-interval '301 seconds';
        CREATE FUNCTION synthetic_card_write_barrier() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
          IF NEW.problem_ref=md5('metric-problem:1')::uuid THEN
            IF NOT EXISTS (SELECT 1 FROM jsonb_array_elements(NEW.payload#>'{demand,sampleVoices}') voice
              WHERE voice#>>'{commentRef,commentExternalId}'='c-work-0-1'
                AND voice#>>'{commentRef,contentRef}'=md5('creator-work:c1-a')::uuid::text) THEN
              RAISE EXCEPTION 'synthetic_first_card_missing_expected_voice';
            END IF;
            PERFORM pg_advisory_xact_lock(hashtextextended('synthetic-card-write-barrier',0));
          END IF;
          RETURN NEW;
        END $$;
        CREATE TRIGGER synthetic_card_write_barrier BEFORE INSERT ON linggan_opportunity_opportunity_card
        FOR EACH ROW EXECUTE FUNCTION synthetic_card_write_barrier();
    "#;

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn withdrawal_with_a_fixed_snapshot_cannot_leave_a_new_card_exposed() {
    let (db, domain, _digest) = prepare().await;
    sqlx::raw_sql(FIXED_SNAPSHOT_BARRIER)
        .execute(db.pool())
        .await
        .unwrap();
    let mut barrier = db.pool().begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('synthetic-card-write-barrier',0))")
        .execute(&mut *barrier)
        .await
        .unwrap();
    let pending_rebuild = spawn_full_rebuild_until_lock(
        &db,
        domain,
        "%INSERT INTO linggan_opportunity_opportunity_card%",
    )
    .await;
    let content: Uuid = sqlx::query_scalar(
        "SELECT content_public_ref FROM linggan_material_comment WHERE comment_external_id='c-work-0-1'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let pool = db.pool().clone();
    let (ready, snapshot_ready) = tokio::sync::oneshot::channel();
    let withdrawal = tokio::spawn(async move {
        let mut tx = pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
            .execute(&mut *tx)
            .await?;
        let existing: i64 =
            sqlx::query_scalar("SELECT count(*) FROM linggan_opportunity_opportunity_card WHERE problem_ref=md5('metric-problem:1')::uuid")
                .fetch_one(&mut *tx)
                .await?;
        assert_eq!(
            existing, 0,
            "the fixed snapshot must precede the first card"
        );
        ready.send(()).unwrap();
        sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason) \
             VALUES($1,'c-work-0-1','synthetic fixed-snapshot withdrawal')")
            .bind(content)
            .execute(&mut *tx)
            .await?;
        tx.commit().await
    });
    snapshot_ready.await.unwrap();
    assert_withdrawal_waits(&db, &withdrawal).await;
    barrier.rollback().await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(30), pending_rebuild)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let result = tokio::time::timeout(std::time::Duration::from_secs(30), withdrawal)
        .await
        .unwrap()
        .unwrap();
    println!("fixed-snapshot withdrawal committed: {}", result.is_ok());
    if let Err(error) = result {
        assert_eq!(
            error
                .as_database_error()
                .and_then(|error| error.code())
                .as_deref(),
            Some("40001"),
            "a conflicting old snapshot may only fail with serialization retry"
        );
        sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason) \
             VALUES($1,'c-work-0-1','synthetic retry after serialization')")
            .bind(content)
            .execute(db.pool())
            .await
            .unwrap();
    }
    assert_fixed_snapshot_withdrawal_hidden(&db, content).await;
}

async fn assert_fixed_snapshot_withdrawal_hidden(
    db: &linggan_storage_postgres::Database,
    content: Uuid,
) {
    let exposed: bool = sqlx::query_scalar("SELECT EXISTS(\
         SELECT 1 FROM linggan_opportunity_card_voice_ref WHERE content_ref=$1 AND comment_external_id='c-work-0-1')")
        .bind(content)
        .fetch_one(db.pool())
        .await
        .unwrap();
    let remaining_cards: i64 =
        sqlx::query_scalar("SELECT count(*) FROM linggan_opportunity_opportunity_card")
            .fetch_one(db.pool())
            .await
            .unwrap();
    let restricted: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM linggan_material_comment_restriction \
         WHERE content_public_ref=$1 AND comment_external_id='c-work-0-1')",
    )
    .bind(content)
    .fetch_one(db.pool())
    .await
    .unwrap();
    let payload_exposed = payload_contains_comment(db, content).await;
    println!(
        "fixed-snapshot outcome: cards={remaining_cards}, restricted={restricted}, payload_exposed={payload_exposed}"
    );
    assert!(restricted);
    assert!(
        !exposed && !payload_exposed,
        "a committed withdrawal must not leave the new card exposed"
    );
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn withdrawal_protects_a_preexisting_mention_during_a_new_usage() {
    let (db, domain, digest) = prepare().await;
    let content: Uuid = sqlx::query_scalar(
        "SELECT content_public_ref FROM linggan_material_comment WHERE comment_external_id='c-work-0-1'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    // Model an imported association whose mention predates the domain usage; no source is collected.
    sqlx::query("ALTER TABLE linggan_material_domain_usage DISABLE TRIGGER USER")
        .execute(db.pool())
        .await
        .unwrap();
    sqlx::query("DELETE FROM linggan_material_domain_usage WHERE content_public_ref=$1")
        .bind(content)
        .execute(db.pool())
        .await
        .unwrap();
    sqlx::query("ALTER TABLE linggan_material_domain_usage ENABLE TRIGGER USER")
        .execute(db.pool())
        .await
        .unwrap();
    let mut usage = db.pool().begin().await.unwrap();
    sqlx::query("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,use_kind,basis_kind,package_ref,created_at) \
         SELECT md5('synthetic-new-usage')::uuid,public_ref,$2,'primary','domain_research', \
           'legacy_domain_migration',first_package_ref,'2026-11-03T00:00:00Z' \
         FROM linggan_material_content WHERE public_ref=$1")
        .bind(content)
        .bind(domain)
        .execute(&mut *usage)
        .await
        .unwrap();
    let mut withdrawing = db.pool().begin().await.unwrap();
    sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason) \
         VALUES($1,'c-work-0-1','synthetic withdrawal while usage is uncommitted')")
        .bind(content)
        .execute(&mut *withdrawing)
        .await
        .unwrap();
    usage.commit().await.unwrap();
    let error = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap_err();
    assert!(matches!(error, CardError::SourcesBusy), "{error:?}");
    withdrawing.commit().await.unwrap();
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let exposed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM linggan_opportunity_card_voice_ref \
         WHERE content_ref=$1 AND comment_external_id='c-work-0-1')",
    )
    .bind(content)
    .fetch_one(db.pool())
    .await
    .unwrap();
    let payload_exposed = payload_contains_comment(&db, content).await;
    assert!(
        !exposed && !payload_exposed,
        "a committed withdrawal must cover an existing mention"
    );
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn withdrawal_does_not_wait_on_a_card_change_marker() {
    let (db, domain, digest) = prepare().await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let content: Uuid = sqlx::query_scalar(
        "SELECT content_public_ref FROM linggan_material_comment WHERE comment_external_id='c-work-0-1'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    sqlx::raw_sql(r#"
        CREATE FUNCTION synthetic_guard_barrier() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
          IF NEW.comment_external_id='c-work-0-1' AND
             current_query() LIKE 'SELECT linggan_opportunity_card_touch_source%' THEN
            PERFORM pg_advisory_xact_lock(hashtextextended('synthetic-guard-barrier',0));
          END IF;
          RETURN NEW;
        END $$;
        CREATE TRIGGER synthetic_guard_barrier BEFORE INSERT ON linggan_opportunity_card_source_guard
        FOR EACH ROW EXECUTE FUNCTION synthetic_guard_barrier();
    "#).execute(db.pool()).await.unwrap();
    let mut barrier = db.pool().begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('synthetic-guard-barrier',0))")
        .execute(&mut *barrier)
        .await
        .unwrap();
    let pending =
        spawn_full_rebuild_until_lock(&db, domain, "%linggan_opportunity_card_touch_source%").await;
    let withdrawal = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason) \
             VALUES($1,'c-work-0-1','synthetic marker contention')")
            .bind(content)
            .execute(db.pool()),
    )
    .await;
    barrier.rollback().await.unwrap();
    withdrawal
        .expect("withdrawal must not wait for the card change marker")
        .unwrap();
    let result = tokio::time::timeout(std::time::Duration::from_secs(30), pending)
        .await
        .unwrap()
        .unwrap();
    match result {
        Err(linggan_intelligence::opportunity::CardError::Database(error)) => assert_eq!(
            error
                .as_database_error()
                .and_then(|error| error.code())
                .as_deref(),
            Some("40001")
        ),
        Ok(_) => assert!(!payload_contains_comment(&db, content).await),
        Err(error) => panic!("unexpected card rebuild failure: {error}"),
    }
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    assert!(!payload_contains_comment(&db, content).await);
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn volume_shift_compares_previous_week_with_a_one_period_series() {
    let (db, domain, digest) = prepare().await;
    sqlx::query(
        "UPDATE linggan_opportunity_metric_definition SET \
         params=jsonb_set(params,'{series_periods}','1'::jsonb) WHERE version=1",
    )
    .execute(db.pool())
    .await
    .unwrap();
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let card = p1(&db).await;
    assert_eq!(
        card["demand"]["groups"][0]["series"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(card["demand"]["groups"][0]["current"]["n"], 0);
    assert!(
        card["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|flag| flag == "collection_volume_shift"),
        "the empty current week must still be compared with the previous week"
    );
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn withdrawal_uses_source_index_and_preserves_unrelated_cards() {
    let (db, domain, digest) = prepare().await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let value = p1(&db).await;
    let source = &value["demand"]["sampleVoices"][0]["commentRef"];
    let content = Uuid::parse_str(source["contentRef"].as_str().unwrap()).unwrap();
    let comment = source["commentExternalId"].as_str().unwrap();
    sqlx::raw_sql(r#"
        INSERT INTO linggan_opportunity_problem(problem_ref,source_ref,source_definition_ref,domain_ref,label)
        SELECT md5('index-proof-problem:'||n)::uuid,md5('index-proof-source:'||n)::uuid,
          md5('index-proof-definition:'||n)::uuid,'00000000-0000-4000-8000-000000000001','synthetic unrelated'
        FROM generate_series(1,1000) n;
        INSERT INTO linggan_opportunity_opportunity_card(problem_ref,payload,as_of,taxonomy_version,metric_def_version,input_fingerprint)
        SELECT md5('index-proof-problem:'||n)::uuid,
          jsonb_build_object('demand',jsonb_build_object('sampleVoices',jsonb_build_array(
            jsonb_build_object('commentRef',jsonb_build_object('contentRef',md5('index-proof-work:'||n)::uuid,
              'commentExternalId','synthetic-unrelated'))))),
          '2026-11-10T00:00:00Z',1,1,repeat('a',64)
        FROM generate_series(1,1000) n;
        ANALYZE linggan_opportunity_card_voice_ref;
    "#).execute(db.pool()).await.unwrap();
    let plan: Vec<String> = sqlx::query_scalar(
        "EXPLAIN SELECT problem_ref FROM linggan_opportunity_card_voice_ref \
         WHERE content_ref=$1 AND comment_external_id=$2",
    )
    .bind(content)
    .bind(comment)
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert!(
        plan.iter()
            .any(|line| line.contains("linggan_opportunity_card_voice_ref_source")),
        "the source lookup must use its index: {plan:?}"
    );
    sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason) \
         VALUES($1,$2,'synthetic indexed withdrawal')")
        .bind(content)
        .bind(comment)
        .execute(db.pool())
        .await
        .unwrap();
    let target: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_opportunity_opportunity_card WHERE problem_ref=md5('metric-problem:1')::uuid",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let others: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_opportunity_opportunity_card \
         WHERE payload#>>'{demand,sampleVoices,0,commentRef,commentExternalId}'='synthetic-unrelated'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(target, 0);
    assert_eq!(others, 1000);
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn card_refills_when_clean_cache_arrives_and_reports_skip_reasons() {
    let (db, domain, digest) = prepare().await;
    let _events_gate = enable_source_events(&db).await;
    sqlx::query(
        "DELETE FROM linggan_comment_clean_cache WHERE source_ref IN \
        (SELECT material_ref FROM linggan_material_comment WHERE comment_external_id='c-work-0-1')",
    )
    .execute(db.pool())
    .await
    .unwrap();
    let first = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    assert_eq!(first.voice_exclusion_reasons.get("indexPending"), Some(&1));
    assert_eq!(p1(&db).await["demand"]["sampleVoices"][0]["likes"], 30);
    sqlx::query("INSERT INTO linggan_comment_clean_cache(source_ref,cleaner_version,raw_sha256,research_text,clean_state,clean_reasons,created_at) \
        SELECT material_ref,'comment-clean.v2',repeat('a',64),body_text,'direct','[]'::jsonb,'2026-11-09T00:00:00Z' \
        FROM linggan_material_comment WHERE comment_external_id='c-work-0-1'")
        .execute(db.pool()).await.unwrap();
    let events: i64 =
        sqlx::query_scalar("SELECT count(*) FROM linggan_opportunity_card_source_event")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert!(events > 0, "the cache arrival must publish an event");
    let waiting = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Due)
        .await
        .unwrap();
    assert_eq!(waiting.cards_built, 0);
    sqlx::query("UPDATE linggan_opportunity_card_change SET changed_at=clock_timestamp()-interval '301 seconds'")
        .execute(db.pool()).await.unwrap();
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Due)
        .await
        .unwrap();
    assert_eq!(p1(&db).await["demand"]["sampleVoices"][0]["likes"], 40);

    // A newer, readable observation with changed text cannot inherit the old association.
    sqlx::raw_sql(r#"
        INSERT INTO linggan_runtime_task(task_id,task_spec_hash,task_spec,source,platform,page_type,created_at)
        VALUES(md5('card-revision-task')::uuid,repeat('d',64),'{}','manual','xhs','seed','2026-11-06T00:00:00Z');
        INSERT INTO linggan_runtime_attempt(attempt_id,task_id,producer_instance_id,started_at)
        VALUES(md5('card-revision-attempt')::uuid,md5('card-revision-task')::uuid,
          md5('card-revision-producer')::uuid,'2026-11-06T00:00:00Z');
        INSERT INTO linggan_runtime_capture_package(package_ref,attempt_id,task_id,producer_instance_id,
          package_kind,platform,package_hash,observed_at,captured_at,coverage,payload,accepted_at)
        VALUES(md5('card-revision-package')::uuid,md5('card-revision-attempt')::uuid,
          md5('card-revision-task')::uuid,md5('card-revision-producer')::uuid,'comments','xhs',repeat('e',64),
          '2026-11-06T00:00:00Z','2026-11-06T00:00:00Z','{}','{}','2026-11-06T00:00:00Z');
        INSERT INTO linggan_runtime_record_disposition(package_ref,record_ordinal,disposition,reason,created_at)
        VALUES(md5('card-revision-package')::uuid,9999,'accepted_for_library_content',
          'synthetic body revision','2026-11-06T00:00:00Z');
        INSERT INTO linggan_material_comment(material_ref,content_public_ref,package_ref,record_ordinal,
          comment_external_id,root_comment_external_id,is_reply,body_text,body_state,author_external_id,observed_at,created_at)
        SELECT md5('card-changed-body')::uuid,content_public_ref,md5('card-revision-package')::uuid,9999,comment_external_id,
          root_comment_external_id,false,'SYNTHETIC changed body','KNOWN',author_external_id,
          '2026-11-06T00:00:00Z','2026-11-06T00:00:00Z'
        FROM linggan_material_comment WHERE comment_external_id='c-work-0-1';
        INSERT INTO linggan_comment_clean_cache(source_ref,cleaner_version,raw_sha256,research_text,clean_state,clean_reasons,created_at)
        VALUES(md5('card-changed-body')::uuid,'comment-clean.v2',repeat('b',64),'SYNTHETIC changed body','direct','[]','2026-11-06T00:00:00Z');
    "#).execute(db.pool()).await.unwrap();
    let changed = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    assert_eq!(
        changed.voice_exclusion_reasons.get("sourceBodyChanged"),
        Some(&1)
    );
    assert_eq!(p1(&db).await["demand"]["sampleVoices"][0]["likes"], 30);
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn card_keeps_unknown_and_known_protocols_in_separate_groups() {
    let db = database().await;
    let digest = CommenterDigest::from_key(vec![42; 32]).unwrap();
    let domain = Uuid::parse_str(opportunity_dataset::DOMAIN).unwrap();
    opportunity_creator_dataset::build(&db).await.unwrap();
    sync_comment_mentions(&db, &digest).await.unwrap();
    sqlx::query(
        "UPDATE linggan_opportunity_comment_mention SET excluded_reason='marketing' \
        WHERE comment_external_id='creator-comment-c1-a-58'",
    )
    .execute(db.pool())
    .await
    .unwrap();
    preserve_synthetic_marketing(&db).await;
    sqlx::raw_sql(
        "CREATE OR REPLACE FUNCTION scope_001_now() RETURNS timestamptz LANGUAGE sql VOLATILE \
        AS $$ SELECT timestamptz '2026-11-10T00:00:00Z' $$",
    )
    .execute(db.pool())
    .await
    .unwrap();
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let value = p1(&db).await;
    let demand = value["demand"]["groups"].as_array().unwrap();
    assert_eq!(demand.len(), 2);
    let unknown_demand = demand
        .iter()
        .find(|g| g["protocolVersion"].is_null())
        .unwrap();
    let known_demand = demand.iter().find(|g| g["protocolVersion"] == 1).unwrap();
    assert!(
        unknown_demand["baseline"]["n"].as_i64().unwrap()
            > known_demand["baseline"]["n"].as_i64().unwrap()
    );
    assert!(
        known_demand["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|flag| flag == "no_baseline")
    );
    assert!(
        !value["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|flag| flag == "collection_protocol_changed"),
        "unknown and one known version cannot establish an actual protocol change"
    );
    assert!(
        value["limitations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item.as_str().unwrap().contains("未知协议"))
    );
    let groups = value["channel"]["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 2);
    for (protocol, expected_k, expected_n) in [(Value::Null, 4, 60), (Value::from(1), 1, 55)] {
        let group = groups
            .iter()
            .find(|g| g["protocolVersion"] == protocol)
            .unwrap();
        let c1 = group["ranked"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["creatorId"] == "creator-C1")
            .unwrap();
        assert_eq!(
            (c1["k"].as_i64(), c1["n"].as_i64()),
            (Some(expected_k), Some(expected_n))
        );
        assert!(c1["name"].is_null());
        assert!(
            group["insufficient"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["creatorId"] == "creator-C2")
        );
    }
    assert_known_protocol_change_window(&db, domain, &digest).await;
}

async fn assert_known_protocol_change_window(
    db: &linggan_storage_postgres::Database,
    domain: Uuid,
    digest: &CommenterDigest,
) {
    // Synthetic fixture only: give one first-admission package a second known version.
    sqlx::raw_sql("ALTER TABLE linggan_runtime_capture_package DISABLE TRIGGER USER; \
        UPDATE linggan_runtime_capture_package SET payload=jsonb_set(payload,'{collectionProtocol,version}','2'::jsonb) \
        WHERE package_ref=md5('creator-package:c2-v1:comments')::uuid; \
        ALTER TABLE linggan_runtime_capture_package ENABLE TRIGGER USER")
        .execute(db.pool()).await.unwrap();
    rebuild_opportunity_cards(db, domain, digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let known_change = p1(db).await;
    assert!(
        known_change["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|flag| flag == "collection_protocol_changed")
    );
    let versions = known_change["demand"]["groups"].as_array().unwrap();
    assert!(versions.iter().any(|group| group["protocolVersion"] == 1));
    assert!(versions.iter().any(|group| group["protocolVersion"] == 2));
    // Historical protocols remain separately stored, but an observation outside the
    // configured twelve-period window must not imply a current protocol change.
    sqlx::raw_sql("ALTER TABLE linggan_material_content_detail DISABLE TRIGGER USER; \
        UPDATE linggan_material_content_detail SET published_at='2026-08-03T00:00:00Z' \
        WHERE content_public_ref IN (md5('creator-work:c1-v1')::uuid,md5('creator-work:c2-v1')::uuid); \
        ALTER TABLE linggan_material_content_detail ENABLE TRIGGER USER")
        .execute(db.pool()).await.unwrap();
    rebuild_opportunity_cards(db, domain, digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let outside_window = p1(db).await;
    assert!(
        !outside_window["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|flag| flag == "collection_protocol_changed")
    );
    assert!(
        !outside_window["limitations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item.as_str().unwrap().contains("采集协议 1"))
    );
    assert!(
        !outside_window["limitations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item.as_str().unwrap().contains("采集协议 2"))
    );
}
