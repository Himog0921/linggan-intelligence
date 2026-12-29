use super::*;
use crate::{
    ai_foundation::{comment_understanding as old, content_understanding::shared_supply},
    comment_study_source::StudySourceRole,
    insights::research::schedule::{self, HistoricalCommentApproval, HistoricalCommentKey},
};
use sqlx::{Postgres, Transaction};

const ORIGIN: &str = "codex_offline_research.v1";

#[tokio::test]
#[ignore = "requires isolated PostgreSQL with PGVector; no provider"]
async fn offline_history_projects_only_approved_targets_and_preserves_prior_reviews() {
    let sample = Sample::prepare().await;
    let Sample {
        db, work, profile, ..
    } = &sample;
    let current = session::export(db, fixture::D, &[*profile]).await.unwrap();
    let existing = current
        .iter()
        .find(|target| target.target_key == "revoked")
        .unwrap();
    let session_answer = json!({"targets":[{
        "need_ref":existing.need_ref, "source_ref":existing.source_ref,
        "outcome":"no_signal", "reason":"原会话判定无需求信号", "reason_code":null, "signals":[],
    }]})
    .to_string();
    session::import(
        db,
        fixture::D,
        &[*profile],
        "fixture",
        &session_answer,
        true,
    )
    .await
    .unwrap();

    let lead = current
        .iter()
        .find(|target| target.target_key == "lead")
        .unwrap();
    let other = current
        .iter()
        .find(|target| target.target_key == "retry")
        .unwrap();
    let inputs = [lead, other, existing];
    let (request, invocation) = seed_archived_results(db, *work, inputs).await;
    let keys: Vec<_> = inputs
        .iter()
        .map(|input| HistoricalCommentKey {
            work_ref: *work,
            target_key: input.target_key.clone(),
        })
        .collect();
    assert_projects_manifest(&sample, &keys).await;
    assert_same_offline_receipt(db, request, invocation).await;
    assert_identity_and_withdrawal(db, *work, &keys).await;
}

async fn seed_archived_results(
    db: &Database,
    work: Uuid,
    inputs: [&session::SessionTarget; 3],
) -> (Uuid, Uuid) {
    let mut tx = db.pool().begin().await.unwrap();
    let snapshot = shared_supply::packet(&mut tx, fixture::D, work)
        .await
        .unwrap()
        .unwrap()
        .snapshot;
    let cutoff: String = sqlx::query_scalar("SELECT scope_001_now()::text")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let mut frozen = Vec::new();
    for input in inputs {
        let target = old::read_target_in(
            &mut tx,
            fixture::D,
            work,
            input.source_ref,
            StudySourceRole::Primary,
            &cutoff,
        )
        .await
        .unwrap()
        .unwrap();
        let (start, end, _) = target
            .cleaned
            .resolve(&target.cleaned.text, &target.raw_text)
            .unwrap();
        frozen.push((
            json!({"contract":old::RESULT_CONTRACT,"outcome":"signals","signals":[{
                "sourceRef":input.source_ref,"kind":"experience","proposition":"先观察再核对",
                "evidenceSpan":{"start":start,"end":end}
            }]}),
            target,
        ));
    }
    // Reconstruct the production-only 2026-12-17 compatibility contract for
    // archived Codex receipts. Normal execution begins after this seed commits.
    sqlx::raw_sql(
        "ALTER TABLE linggan_model_invocation ALTER COLUMN connection_version_ref DROP NOT NULL;
         ALTER TABLE linggan_model_invocation
          ADD CONSTRAINT linggan_invocation_connection_or_codex_offline
          CHECK(connection_version_ref IS NOT NULL OR (
           task_key='legacy_unclassified' AND operation='analyze' AND state='succeeded'
           AND dispatch_state='not_dispatched' AND model_ref IS NULL AND config_ref IS NULL
           AND task_config_ref IS NULL AND batch_ref IS NULL AND egress_event_ref IS NULL
           AND reserved_tokens=0 AND input_tokens IS NULL AND output_tokens IS NULL
           AND result->>'origin' IS NOT DISTINCT FROM 'codex_offline_research.v1'));
         SET LOCAL session_replication_role=replica;",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    let core = seed_core(&mut tx, work, &snapshot).await;
    let mut ledgers = Vec::new();
    for (result, target) in frozen {
        ledgers.push(seed_offline(&mut tx, core, &cutoff, &target, result).await);
    }
    let (request, invocation) = ledgers[0];
    assert_invalid_offline_receipts_fail(&mut tx, request).await;
    tx.commit().await.unwrap();

    (request, invocation)
}

async fn assert_projects_manifest(sample: &Sample, keys: &[HistoricalCommentKey]) {
    let db = &sample.db;
    let rows = schedule::preview_historical_comments(db, fixture::D, keys)
        .await
        .unwrap();
    assert_eq!(rows[0].reason, "legacy_offline_result_verified");
    assert_eq!(rows[1].reason, "legacy_offline_result_verified");
    assert_eq!(
        rows[2].coverage, "equivalent",
        "a prior session review remains authoritative"
    );
    assert_eq!(rows[2].reason, "awaiting_p12");
    let approvals = [HistoricalCommentApproval {
        key: keys[0].clone(),
        version: rows[0].version.clone().unwrap(),
    }];
    let featured = rows[0].featured.unwrap();
    let batch = Uuid::new_v4();
    let actor = sample.viewer.member;
    assert!(
        schedule::project_historical_comments(db, fixture::D, batch, actor, featured, &approvals)
            .await
            .is_err(),
        "do not publish from an unregistered manifest"
    );
    let received =
        schedule::intake_historical_comments(db, fixture::D, batch, actor, featured, &approvals)
            .await
            .unwrap();
    assert!(received[0].newly_enqueued);
    assert_eq!(received[0].preview.coverage, "equivalent");
    assert_eq!(
        schedule::project_historical_comments(db, fixture::D, batch, actor, featured, &approvals)
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        schedule::project_historical_comments(db, fixture::D, batch, actor, featured, &approvals)
            .await
            .unwrap(),
        0
    );
}

async fn assert_same_offline_receipt(db: &Database, request: Uuid, invocation: Uuid) {
    let provenance: (Uuid, Uuid, String) = sqlx::query_as(
        "SELECT p.result_ref,p.invocation_ref,r.payload#>>'{offline_provenance,origin}'
         FROM insights_research_provenance p JOIN insights_research_revision r USING(revision_ref)
         WHERE p.result_ref=$1 AND r.state='ready' LIMIT 1",
    )
    .bind(request)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(provenance, (request, invocation, ORIGIN.into()));
    assert_eq!(
        number(
            db,
            "SELECT count(*) FROM insights_research_binding WHERE disposition='existing'"
        )
        .await,
        1
    );
    assert_eq!(
        number(
            db,
            "SELECT count(*) FROM insights_comment_b_unit WHERE origin='legacy'"
        )
        .await,
        1
    );
    assert_eq!(
        number(
            db,
            "SELECT count(*) FROM linggan_model_invocation WHERE dispatch_state<>'not_dispatched'"
        )
        .await,
        0
    );
    assert_eq!(jobs(db).await, 0);
    let mut tx = db.pool().begin().await.unwrap();
    let scope = super::super::Scope {
        domain: Some(fixture::D),
        profiles: None,
    };
    assert!(
        super::super::store::select_in(&mut tx, scope, "comment", "legacy", None, None, 40)
            .await
            .unwrap()
            .is_empty(),
        "the normal pass skips exactly projected receipts"
    );
    tx.rollback().await.unwrap();
}

async fn assert_identity_and_withdrawal(db: &Database, work: Uuid, keys: &[HistoricalCommentKey]) {
    comment(db, "lead", LEAD, "another-reader", LATER).await;
    advance(db, None).await.unwrap();
    let changed = schedule::preview_historical_comments(db, fixture::D, &keys[..1])
        .await
        .unwrap();
    assert_ne!(
        changed[0].reason, "legacy_offline_result_verified",
        "a different author cannot inherit the old result"
    );
    restrict(db, work, "retry").await;
    let revoked = schedule::preview_historical_comments(db, fixture::D, &keys[1..2])
        .await
        .unwrap();
    assert_eq!(revoked[0].reason, "comment_restricted");
    assert!(!revoked[0].eligible_for_intake);
}

async fn seed_core(
    tx: &mut Transaction<'_, Postgres>,
    work: Uuid,
    snapshot: &crate::content_understanding::Snapshot,
) -> Uuid {
    let request = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_content_understanding_request(
           request_ref,command_ref,domain_ref,work_ref,material_snapshot_identity,method_version,
           knowledge_cutoff,input_hash,input_manifest,task_config_ref,batch_ref,item_ref)
         VALUES($1,gen_random_uuid(),$2,$3,$4,'content-understanding.l1.v1',scope_001_now(),
           repeat('a',64),$5,gen_random_uuid(),gen_random_uuid(),gen_random_uuid())",
    )
    .bind(request)
    .bind(fixture::D)
    .bind(work)
    .bind(&snapshot.material_snapshot_identity)
    .bind(json!({"snapshot":snapshot}))
    .execute(&mut **tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_content_understanding_result(request_ref,work_ref,material_snapshot_identity,
           method_version,invocation_ref,result)
         VALUES($1,$2,$3,'content-understanding.l1.v1',gen_random_uuid(),$4)",
    ).bind(request).bind(work).bind(&snapshot.material_snapshot_identity)
     .bind({
        let body = snapshot.texts.iter().find(|text| text.kind == "body").unwrap();
        json!({"card":{"analysisRef":request,
            "core":{"summary":{"text":"家庭作业时间","unitIds":["u1"]},
                "knowledgeUnits":[{"id":"u1","unitType":"discussion","evidenceRefs":["e1"]}]},
            "evidence":[{"id":"e1","inputCitationId":body.citation_id,
                "sourceRef":body.source_ref,"sourceVersion":body.source_version,"quote":body.text}]
        }})
    }).execute(&mut **tx).await.unwrap();
    request
}

async fn seed_offline(
    tx: &mut Transaction<'_, Postgres>,
    core: Uuid,
    cutoff: &str,
    target: &old::Target,
    result: Value,
) -> (Uuid, Uuid) {
    let request = Uuid::new_v4();
    let batch = Uuid::new_v4();
    let invocation = Uuid::new_v4();
    sqlx::query(
        "WITH cmd AS (
           INSERT INTO linggan_ai_command(command_ref,operation,payload,receipt)
           VALUES(gen_random_uuid(),'codex_offline_comment_import',
             jsonb_build_object('origin',$1::text,'domainRef',$2::uuid,'workRef',$3::uuid,'sourceRef',$4::uuid),
             jsonb_build_object('usedProvider',false,'batchRef',$5::uuid,'resultRef',$6::uuid))
           RETURNING command_ref
         ), batch AS (
           INSERT INTO linggan_ai_batch(batch_ref,task_key,task_config_ref,kind,inputs_sha256,item_count,command_ref)
           SELECT $5,'comment_study',gen_random_uuid(),'interactive',$7,1,command_ref FROM cmd
           RETURNING batch_ref,command_ref
         ), item AS (
           INSERT INTO linggan_ai_batch_item(item_ref,batch_ref,position,item_key,input_ref)
           SELECT gen_random_uuid(),batch_ref,0,'offline',
             jsonb_build_object('kind','codex_offline_result','sourceResultRef',$6) FROM batch
           RETURNING item_ref
         ), control AS (
           INSERT INTO linggan_ai_batch_item_control(item_ref,state,usable,finished_at)
           SELECT item_ref,'skipped',false,scope_001_now() FROM item
         ), req AS (
           INSERT INTO linggan_comment_research_request(
              request_ref,command_ref,domain_ref,work_ref,source_ref,observation_role,knowledge_cutoff,
              input_hash,input_fingerprint,task_config_ref,batch_ref,method_version)
           SELECT $6,command_ref,$2,$3,$4,'primary',$8::timestamptz,$7,$9,gen_random_uuid(),
             batch_ref,'comment-understanding.v1' FROM batch
           RETURNING request_ref
         ), unit AS (
           INSERT INTO linggan_comment_research_unit(unit_ref,item_ref,domain_ref,work_ref,l1_request_ref)
           SELECT gen_random_uuid(),item_ref,$2,$3,$10 FROM item
           RETURNING unit_ref
         ), member AS (
           INSERT INTO linggan_comment_research_unit_target(request_ref,unit_ref,position)
           SELECT req.request_ref,unit.unit_ref,1 FROM req CROSS JOIN unit
         ), receipt AS (
           INSERT INTO linggan_model_invocation(invocation_ref,operation,request_hash,state,reserved_tokens,
             charged_tokens,finished_at,dispatch_state,budget_day,usage_state,result)
           VALUES($11,'analyze',$7,'succeeded',0,0,scope_001_now(),'not_dispatched',current_date,'not_dispatched',
             jsonb_build_object('origin',$1,'resultRef',$6,'callStarted',false,'phase','codex_offline_comment_import'))
           RETURNING invocation_ref
         )
         INSERT INTO linggan_comment_research_result(request_ref,invocation_ref,result)
         SELECT req.request_ref,receipt.invocation_ref,$12 FROM req CROSS JOIN receipt",
    ).bind(ORIGIN).bind(fixture::D).bind(target.work_ref).bind(target.source_ref).bind(batch).bind(request).bind(target.input_hash())
     .bind(cutoff).bind(target.fingerprint(core)).bind(core).bind(invocation).bind(result)
     .execute(&mut **tx).await.unwrap();
    (request, invocation)
}

async fn assert_invalid_offline_receipts_fail(tx: &mut Transaction<'_, Postgres>, request: Uuid) {
    use sqlx::Acquire;
    let sql = concat!(
        "SELECT count(*) FROM (",
        include_str!("../../schedule/comment_offline_receipt.sql"),
        ") proof WHERE request_ref=$1"
    );
    let count: i64 = sqlx::query_scalar(sql)
        .bind(request)
        .fetch_one(&mut **tx)
        .await
        .unwrap();
    assert_eq!(count, 1);
    for update in [
        "UPDATE linggan_ai_command c SET payload=payload || jsonb_build_object('sourceRef',gen_random_uuid())
         FROM linggan_comment_research_request q WHERE q.request_ref=$1 AND c.command_ref=q.command_ref",
        "UPDATE linggan_ai_command c SET receipt=receipt-'usedProvider'
         FROM linggan_comment_research_request q WHERE q.request_ref=$1 AND c.command_ref=q.command_ref",
        "UPDATE linggan_model_invocation i SET result=i.result || '{\"callStarted\":true}'
         FROM linggan_comment_research_result r WHERE r.request_ref=$1 AND i.invocation_ref=r.invocation_ref",
    ] {
        let mut malformed=tx.begin().await.unwrap();
        sqlx::query(sqlx::AssertSqlSafe(update)).bind(request).execute(&mut *malformed).await.unwrap();
        let count:i64=sqlx::query_scalar(sql).bind(request).fetch_one(&mut *malformed).await.unwrap();
        assert_eq!(count,0);
        malformed.rollback().await.unwrap();
    }
}
