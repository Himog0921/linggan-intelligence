//! Run the complete assignment-unit path against isolated PostgreSQL and a synthetic child.
use super::*;

#[tokio::test]
#[ignore = "owned isolated PostgreSQL and a synthetic subprocess, no external provider"]
async fn thirteen_comment_windows_share_three_dispatches() {
    exercise_assignment_units("complete").await;
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL and a synthetic subprocess, no external provider"]
async fn only_missing_windows_fail_and_retry_individually() {
    exercise_assignment_units("missing").await;
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL and a synthetic subprocess, no external provider"]
async fn invalid_envelopes_count_one_failure_per_invocation() {
    exercise_assignment_units("invalid").await;
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL; compare author admission with multiple comment windows"]
async fn pending_comment_windows_do_not_block_author_capacity() {
    exercise_assignment_units("capacity").await;
}

async fn exercise_assignment_units(mode: &str) {
    let (db, model) = support::setup(&format!("comment_units_{}", Uuid::new_v4().simple())).await;
    let work_names = ["sample-a", "sample-b", "sample-c"];
    let mut works = Vec::new();
    for name in work_names {
        works.push(support::work(&db, name, "SYNTHETIC 作品语境。").await);
    }
    enable_topic_fixture(&db, model).await;
    automation::change(
        &db,
        &automation::Change {
            command_ref: Uuid::new_v4(),
            domain_ref: support::D,
            expected_revision: 0,
            enabled: true,
        },
    )
    .await
    .unwrap();
    let mut fixture =
        crate::ai_foundation::executor::ExecutorSession::acquire(&db, "fixture-seeding", 4)
            .await
            .unwrap();
    for index in 0..13 {
        let work_index = if index == 12 { 2 } else { index % 2 };
        let raw = format!("孩子每天开始作业前需要提醒。我喜欢蓝色笔盒。编号 {index}");
        let source = support::comments::comment_with_author(
            &db,
            work_names[work_index],
            &format!("synthetic-unit-{index}"),
            &raw,
            Some("reader"),
            "2026-10-14T00:00:00Z",
        )
        .await;
        let semantic = seed_semantic(&db, model, works[work_index], source, &raw, false).await;
        let item: Uuid = sqlx::query_scalar(
            "SELECT item_ref FROM linggan_ai_batch_item i
            JOIN linggan_comment_research_request r USING(batch_ref) WHERE r.request_ref=$1",
        )
        .bind(semantic)
        .fetch_one(db.pool())
        .await
        .unwrap();
        settle_item(&db, item, model, &fixture).await;
    }
    fixture.request_drain().await.unwrap();
    fixture.complete_drain().await.unwrap();
    drop(fixture);
    let queued = automation::tick(&db, &mut None).await.unwrap();
    assert_eq!(queued, 3);
    let sizes: Vec<i64> = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_topic_assignment_unit_window
        GROUP BY unit_ref ORDER BY count(*)",
    )
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert_eq!(sizes, [1, 6, 6]);
    let separated: i64 = sqlx::query_scalar(
        "WITH ordered AS (
          SELECT u.unit_ref,u.position,w.work_ref,
                 row_number() OVER(PARTITION BY u.unit_ref,w.work_ref ORDER BY u.position) AS work_row
          FROM linggan_topic_assignment_unit_window u
          JOIN linggan_topic_research_window w USING(window_ref)
         )
         SELECT count(*) FROM (
          SELECT unit_ref,work_ref FROM ordered GROUP BY unit_ref,work_ref
          HAVING count(DISTINCT position-work_row)>1
         ) separated",
    )
    .fetch_one(db.pool()).await.unwrap();
    assert_eq!(separated, 0);

    if mode == "capacity" {
        let work = support::work(&db, "sample-author", "SYNTHETIC 作者研究。").await;
        crate::ai_foundation::content_understanding::topic_tests::seed_core(
            &db, work, model, false,
        )
        .await;
        assert_eq!(automation::tick(&db, &mut None).await.unwrap(), 1);
        let author_items: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM linggan_topic_research_window w
             JOIN linggan_topic_research_stage s USING(window_ref)
             JOIN linggan_ai_batch_item_control c USING(item_ref)
             WHERE w.work_ref=$1 AND c.state='pending'",
        )
        .bind(work)
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert_eq!(author_items, 1);
        return;
    }

    let script =
        std::env::temp_dir().join(format!("linggan-topic-unit-fixture-{}.mjs", Uuid::new_v4()));
    std::fs::write(&script,r#"
import fs from 'node:fs';
const request=JSON.parse(fs.readFileSync(0,'utf8'));
const packet=JSON.parse(request.prompt).packet;
if (packet.contract!=='topic-map.assignment-unit.v1' || !Array.isArray(packet.input.definitions)) process.exit(8);
const sourceList=packet.input.sources;
if (sourceList.some(source=>source.units.some(unit=>unit.evidence.some(citation=>
    !/^f[0-9]+$/.test(citation.fragmentId) || !/^m[0-9]+$/.test(citation.sourceRef))))) process.exit(9);
const mode='FIXTURE_MODE';
const sources=sourceList.slice(0,mode==='missing' && sourceList.length===6?5:sourceList.length).map(source=>({
  sourceKey:source.sourceKey,
  decisions:source.units.map((unit,discussionIndex)=>({discussionIndex,status:'out_of_scope',
    matches:[],reason:'SYNTHETIC 独立验收',candidateLabel:null}))
}));
process.stderr.write('LGI_DISPATCH_STARTED\n');
process.stdout.write(JSON.stringify({version:request.version,ok:true,text:mode==='invalid'?'invalid envelope':JSON.stringify({contract:packet.contract,sources}),
  failureCode:null,modelIds:null,modelListOrigin:null,elapsedMs:1,
  usage:{inputTokens:100,outputTokens:20,cachedInputTokens:0,cachedWriteTokens:0,reasoningTokens:0,costUsd:null},
  diagnostic:{schemaVersion:1,stage:'terminal',requestSent:true,httpStatus:200,responseStarted:true,
    terminalReceived:true,receivedBytes:100,limitKind:null,finishReason:'stop',elapsedMs:1,usageKnown:true,
    sdkErrorType:null,retryClass:'never'}}));
"#.replace("FIXTURE_MODE", mode)).unwrap();
    let adapter = crate::pi_adapter::PiAdapter::configured_with_test_command(
        std::env::var_os("AI_FOUNDATION_PROOF_NODE").unwrap().into(),
        script.clone(),
    );
    let drain = crate::model_worker_drain::ModelWorkerDrain::new();
    let mut running = tokio::spawn(crate::ai_foundation::executor::service::run(
        db.clone(),
        "synthetic-unit-proof",
        4,
        std::sync::Arc::new(crate::model_secrets::SyntheticModelSecrets),
        adapter,
        drain.clone(),
    ));
    tokio::select! {
        () = wait_for_unit_calls(&db,3) => {}
        result = &mut running => panic!("topic unit executor exited: {result:?}"),
    }
    let (ok, missing, invoked):(i64,i64,i64)=sqlx::query_as("SELECT count(*) FILTER(WHERE state='succeeded'),
        count(*) FILTER(WHERE failure_code='topic_assignment_source_missing'),count(DISTINCT invocation_ref)
        FROM linggan_topic_research_window_outcome").fetch_one(db.pool()).await.unwrap();
    if mode == "missing" {
        assert_eq!((ok, missing, invoked), (11, 2, 3));
        let window: Uuid = sqlx::query_scalar(
            "SELECT window_ref FROM linggan_topic_research_window_outcome
        WHERE failure_code='topic_assignment_source_missing' LIMIT 1",
        )
        .fetch_one(db.pool())
        .await
        .unwrap();
        let retry = automation::retry_comment_assignment(
            &db,
            &automation::RetryCommentAssignment {
                command_ref: Uuid::new_v4(),
                domain_ref: support::D,
                window_ref: window,
            },
        )
        .await
        .unwrap();
        assert_eq!((retry.window_count, retry.stage_count), (1, 1));
        tokio::select! {
            () = wait_for_unit_calls(&db,4) => {}
            result = &mut running => panic!("topic unit executor exited: {result:?}"),
        }
        let n: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM linggan_topic_research_result r
        JOIN linggan_topic_research_window w USING(window_ref) WHERE w.run_ref=$1",
        )
        .bind(retry.run_ref)
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert_eq!(n, 1);
    } else if mode == "invalid" {
        assert_eq!((ok, missing, invoked), (0, 0, 3));
        let failed: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM linggan_topic_research_window_outcome
             WHERE state='failed' AND failure_code='topic_assignment_unit_invalid'",
        )
        .fetch_one(db.pool())
        .await
        .unwrap();
        let counted: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM linggan_ai_batch_item_control ctl
             JOIN linggan_topic_assignment_unit u USING(item_ref) WHERE ctl.counts_as_failure",
        )
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert_eq!((failed, counted), (13, 3));
    } else {
        assert_eq!((ok, missing, invoked), (13, 0, 3));
        let saved: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_topic_research_result")
            .fetch_one(db.pool())
            .await
            .unwrap();
        assert_eq!(saved, 13);
    }
    drain.request();
    running.await.unwrap().unwrap();
    std::fs::remove_file(script).unwrap();
}

async fn wait_for_unit_calls(db: &Database, total: i64) {
    let waited = tokio::time::timeout(std::time::Duration::from_secs(20),async {
        loop {
            let n:i64=sqlx::query_scalar("SELECT count(*) FROM linggan_model_invocation
                WHERE task_key='topic_research' AND state IN('succeeded','failed') AND dispatch_state='started'")
                .fetch_one(db.pool()).await.unwrap();
            if n==total { break; }
            tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        }
    }).await;
    if waited.is_err() {
        let states: Vec<(String, Option<String>, Option<String>, Option<String>, i32)> =
            sqlx::query_as("SELECT c.state,c.wait_reason,c.failure_code,v.dispatch_state,c.attempt_count
                FROM linggan_ai_batch_item_control c JOIN linggan_topic_assignment_unit u USING(item_ref)
                LEFT JOIN linggan_model_invocation v ON v.invocation_ref=c.invocation_ref")
                .fetch_all(db.pool()).await.unwrap();
        panic!("expected {total} settled calls, observed {states:?}");
    }
}
