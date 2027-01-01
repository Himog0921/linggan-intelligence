//! Synthetic transactions in the disposable PostgreSQL harness; never platform proof.
#[allow(dead_code)]
#[path = "support/material_fixture.rs"]
mod fixture;
use linggan_contracts::parse_producer_submission;
use linggan_evidence::collection_run::{
    CommentMode, CreateRun, RunCommand, RunQuery, RunSource, command_run, create_run, list_runs,
    read_run,
};
use linggan_evidence::{DispatchDecision, decide_dispatch, submit_producer_package};
use serde_json::json;
use uuid::Uuid;

#[allow(dead_code)]
#[path = "support/collection_station.rs"]
mod station_fixture;
pub use station_fixture::{deliver, next, station};

#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn actual_search_dispatch_receipt_freezes_37_in_rank_order_and_never_refills_50() {
    let db = fixture::proof_database("single_run_search_37").await;
    let d = domain(&db).await;
    let (install, credential) = station(&db).await;
    let created = create_run(
        &db,
        &CreateRun {
            idempotency_key: Uuid::new_v4(),
            domain_ref: d,
            source: RunSource::TemporaryKeyword {
                query: "合成查询原词".into(),
            },
            ranking: Some("comprehensive".into()),
            work_limit: 50,
            comment_mode: CommentMode::Sample30,
            comment_target: None,
        },
    )
    .await
    .unwrap();
    let run: Uuid = serde_json::from_value(created["runRef"].clone()).unwrap();
    let decision = decide_dispatch(&db, &install.to_string(), &credential)
        .await
        .unwrap();
    let DispatchDecision::Dispatch { task_spec, .. } = decision else {
        panic!("synthetic search must dispatch: {decision:?}")
    };
    assert_eq!(task_spec["target"]["query"], "合成查询原词");
    assert_eq!(task_spec["ranking"], "comprehensive");
    assert_eq!(task_spec["maximumQuota"], 50);
    let records=(1..=37).map(|n|json!({"kind":"discovery_card","resultPosition":n,"sourceObject":{"platform":"xhs","type":"content","externalId":format!("fixture{n}")},"payload":{"noteId":format!("fixture{n}"),"url":format!("https://www.xiaohongshu.com/explore/fixture{n}?xsec_token=SYNTHETIC_FIXTURE&xsec_source=pc_user"),"title":format!("合成作品 {n}"),"resultPosition":n}})).collect();
    deliver(
        &db,
        install,
        &task_spec,
        "discovery_search",
        records,
        json!({"basis":"maximum_quota","maximumQuota":50,"query":"合成查询原词"}),
    )
    .await;
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    let frozen:Vec<(i32,String)>=sqlx::query_as("SELECT w.ordinal,c.content_external_id FROM collection_run_work w JOIN linggan_material_content c ON c.public_ref=w.content_public_ref WHERE w.run_ref=$1 ORDER BY w.ordinal").bind(run).fetch_all(db.pool()).await.unwrap();
    assert_eq!(frozen.len(), 37);
    assert_eq!(
        frozen.iter().map(|v| v.1.clone()).collect::<Vec<_>>(),
        (1..=37).map(|n| format!("fixture{n}")).collect::<Vec<_>>()
    );
    let before = read_run(&db, run, d).await.unwrap();
    assert_eq!(before["work_limit"], 50);
    assert_eq!(before["selected_works"], 37);
    assert_eq!(before["ended"], false);
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    let total: i64 =
        sqlx::query_scalar("SELECT count(*) FROM collection_run_work WHERE run_ref=$1")
            .bind(run)
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(total, 37);
    let searches: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM collection_run_order WHERE run_ref=$1 AND stage='discovery'",
    )
    .bind(run)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(searches, 1);

    let outstanding = || {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM collection_run_order o JOIN collection_work_order w USING(work_order_ref) \
             WHERE o.run_ref=$1 AND o.stage='comments' AND w.queue_state IN('queued','leased')",
        )
        .bind(run)
        .fetch_one(db.pool())
    };
    assert_eq!(
        outstanding().await.unwrap(),
        3,
        "a second tick must not enqueue another batch while the first is waiting"
    );
    deliver_work_segment(&db, install, &credential, 0, 30, false, true).await;
    assert_eq!(outstanding().await.unwrap(), 2);

    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    assert_eq!(outstanding().await.unwrap(), 3);
    let after = read_run(&db, run, d).await.unwrap();
    assert_eq!(after["selected_works"], 37);
    assert_eq!(after["delivered_comments"], 30);
    assert_eq!(after["ended"], false);
}

async fn next_discussion(
    db: &linggan_storage_postgres::Database,
    install: Uuid,
    credential: &str,
) -> serde_json::Value {
    let spec = next(db, install, credential).await;
    if spec["capabilitiesRequested"][0] == "media_slots" {
        assert_eq!(spec["acquireMedia"], "slots");
        let media_scope:bool=sqlx::query_scalar("SELECT m.acquire_media AND m.allow_ocr AND m.allow_asr FROM collection_work_order_material_target m JOIN collection_work_order_lease l USING(work_order_ref) JOIN collection_work_order_lease_task t USING(lease_ref) WHERE t.task_id=$1").bind(spec["taskId"].as_str().unwrap().parse::<Uuid>().unwrap()).fetch_one(db.pool()).await.unwrap();
        assert!(media_scope);
        deliver(
            db,
            install,
            &spec,
            "media_slots",
            vec![],
            json!({"basis":"known_set","contentExternalId":spec["target"]["contentExternalId"]}),
        )
        .await;
        next(db, install, credential).await
    } else {
        spec
    }
}
fn discussion_record(n: usize, note: &str) -> serde_json::Value {
    let payload = if n < 28 {
        json!({"noteId":note,"commentId":format!("c{n}"),"text":format!("合成有效主评论 {n}")})
    } else {
        json!({"noteId":note,"commentId":format!("c{n}"),"rootCommentId":"c0","parentCommentId":"c0","text":format!("合成有效回复 {n}")})
    };
    json!({"kind":if n<28 {"comment"}else{"reply"},"sourceObject":{"platform":"xhs","type":"content","externalId":note},"payload":payload})
}
pub async fn deliver_work_segment(
    db: &linggan_storage_postgres::Database,
    install: Uuid,
    credential: &str,
    start: usize,
    end: usize,
    deep: bool,
    complete: bool,
) {
    let detail = next(db, install, credential).await;
    assert_eq!(detail["capabilitiesRequested"][0], "content_detail");
    let note = detail["target"]["contentExternalId"]
        .as_str()
        .unwrap()
        .to_owned();
    deliver(db,install,&detail,"content_detail",vec![json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":note},"payload":{"noteId":note,"title":"合成详情","bodyText":if start>0{"后来深采详情词"}else{"合成详情先交付，与慢评论独立。"},"authorId":"syntheticauthor","authorName":"合成作者"}})],json!({"basis":"known_set","contentExternalId":note})).await;
    // The detail lane can complete before the in-page comment traversal finishes.
    // Its held lease remains a valid control binding until all lanes are terminal.
    let detail_task = serde_json::from_value(detail["taskId"].clone()).unwrap();
    assert_eq!(
        linggan_evidence::probe_collection_run_control(
            db,
            &install.to_string(),
            credential,
            detail_task,
        )
        .await
        .unwrap()["mayAct"],
        true
    );
    let comments = next_discussion(db, install, credential).await;
    assert_eq!(comments["capabilitiesRequested"][0], "comments");
    if deep {
        assert_eq!(comments["commentMode"], "all_public");
        assert_eq!(
            comments["incrementalCommentBudget"]["knownCommentIds"]
                .as_array()
                .unwrap()
                .len(),
            start
        );
    }
    let mut receipt = json!({"version":1,"noteId":note,"scope":if deep{"all_public_comments"}else if comments.get("incrementalCommentBudget").is_some(){"incremental_new"}else{"detail_window"},"pageCommentCount":500,"expectedCount":if deep{500}else{comments["commentLimit"].as_u64().unwrap() as usize},"uniqueCollectedCount":end-start,"state":if complete{"complete"}else{"partial"},"analysisUsability":if end>start{"usable"}else{"empty"},"targetIdentity":"matched","stopReason":if complete{"comment_area_end"}else{"comment_cap_reached"}});
    if deep {
        receipt["traversal"] =
            json!({"mainExhausted":complete,"repliesExhausted":complete,"identityReliable":true});
    } else {
        receipt["requestedLimit"] = comments["commentLimit"].clone();
    }
    deliver(
        db,
        install,
        &comments,
        "comments",
        (start..end)
            .filter(|n| *n < 28)
            .map(|n| discussion_record(n, &note))
            .collect(),
        json!({"basis":"known_set","contentExternalId":note,"commentCollection":receipt}),
    )
    .await;
    let replies = next(db, install, credential).await;
    assert_eq!(replies["capabilitiesRequested"][0], "replies");
    if deep {
        assert_eq!(replies["commentMode"], "all_public");
        assert!(
            replies.get("replyExpandLimit").is_none(),
            "deep replies inherit no per-root sample cap"
        );
    }
    deliver(
        db,
        install,
        &replies,
        "replies",
        (start..end)
            .filter(|n| *n >= 28)
            .map(|n| discussion_record(n, &note))
            .collect(),
        json!({"basis":"known_set","contentExternalId":note}),
    )
    .await;
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn standard_30_deep_500_standard_30_keep_versions_and_scope_results() {
    let db = fixture::proof_database("single_run_30_500_30").await;
    let d = domain(&db).await;
    let (install, credential) = station(&db).await;
    let first = create_run(
        &db,
        &CreateRun {
            idempotency_key: Uuid::new_v4(),
            domain_ref: d,
            source: RunSource::TemporaryKeyword {
                query: "合成三轮范围".into(),
            },
            ranking: Some("comprehensive".into()),
            work_limit: 1,
            comment_mode: CommentMode::Sample30,
            comment_target: None,
        },
    )
    .await
    .unwrap();
    let first: Uuid = serde_json::from_value(first["runRef"].clone()).unwrap();
    let search = next(&db, install, &credential).await;
    deliver(&db,install,&search,"discovery_search",vec![json!({"kind":"discovery_card","resultPosition":1,"sourceObject":{"platform":"xhs","type":"content","externalId":"deepfixture"},"payload":{"noteId":"deepfixture","url":"https://www.xiaohongshu.com/explore/deepfixture?xsec_token=SYNTHETIC_FIXTURE&xsec_source=pc_user","title":"合成三轮作品"}})],json!({"basis":"maximum_quota","query":"合成三轮范围","maximumQuota":1})).await;
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    deliver_work_segment(&db, install, &credential, 0, 30, false, true).await;
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    assert_eq!(
        read_run(&db, first, d).await.unwrap()["delivered_comments"],
        30
    );
    let work: Uuid =
        sqlx::query_scalar("SELECT content_public_ref FROM collection_run_work WHERE run_ref=$1")
            .bind(first)
            .fetch_one(db.pool())
            .await
            .unwrap();
    let deep = create_run(
        &db,
        &CreateRun {
            idempotency_key: Uuid::new_v4(),
            domain_ref: d,
            source: RunSource::SelectedWorks {
                work_refs: vec![work],
            },
            ranking: None,
            work_limit: 1,
            comment_mode: CommentMode::AllPublic,
            comment_target: None,
        },
    )
    .await
    .unwrap();
    let deep: Uuid = serde_json::from_value(deep["runRef"].clone()).unwrap();
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    for start in (0..500).step_by(30) {
        let end = (start + 30).min(500);
        deliver_work_segment(&db, install, &credential, start, end, true, end == 500).await;
        linggan_evidence::collection_run_progress::advance_runs(&db)
            .await
            .unwrap();
    }
    let results = read_run(&db, deep, d).await.unwrap();
    assert_eq!(results["delivered_comments"], 500);
    assert_eq!(results["new_comments"], 470);
    assert_eq!(results["ended"], true);
    let last = create_run(
        &db,
        &CreateRun {
            idempotency_key: Uuid::new_v4(),
            domain_ref: d,
            source: RunSource::SelectedWorks {
                work_refs: vec![work],
            },
            ranking: None,
            work_limit: 1,
            comment_mode: CommentMode::Sample30,
            comment_target: None,
        },
    )
    .await
    .unwrap();
    let last: Uuid = serde_json::from_value(last["runRef"].clone()).unwrap();
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    deliver_work_segment(&db, install, &credential, 0, 30, false, true).await;
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    assert_eq!(read_run(&db, last, d).await.unwrap()["new_comments"], 0);
    assert_eq!(
        read_run(&db, first, d).await.unwrap()["delivered_comments"],
        30
    );
    let scoped_query:linggan_contracts::EvidenceQuery=serde_json::from_value(json!({"text":null,"scope":"all_accepted_material","window":"latest_accepted_discovery","sort":"latest_discovery","domainRef":d,"collectionRunRef":first})).unwrap();
    let scoped = linggan_evidence::read_work_resources(&db, &scoped_query)
        .await
        .unwrap();
    assert_eq!(scoped.items.len(), 1);
    assert_eq!(
        scoped.items[0]
            .lane_summaries
            .iter()
            .find(|l| l.lane == "comments")
            .unwrap()
            .retained,
        Some(30),
        "future 500 comments must not enter the original 30-result card"
    );
    let old_text:linggan_contracts::EvidenceQuery=serde_json::from_value(json!({"text":"后来深采详情词","scope":"all_accepted_material","window":"latest_accepted_discovery","sort":"latest_discovery","domainRef":d,"collectionRunRef":first})).unwrap();
    assert!(
        linggan_evidence::read_work_resources(&db, &old_text)
            .await
            .unwrap()
            .items
            .is_empty(),
        "future body text cannot match the old run"
    );
    let old_comment:linggan_contracts::EvidenceQuery=serde_json::from_value(json!({"text":"合成有效回复 499","scope":"all_accepted_material","window":"latest_accepted_discovery","sort":"latest_discovery","domainRef":d,"collectionRunRef":first})).unwrap();
    assert!(
        linggan_evidence::read_work_resources(&db, &old_comment)
            .await
            .unwrap()
            .items
            .is_empty(),
        "future comments cannot match the old run"
    );
    assert_eq!(
        scoped.items[0].display.creator_display_name.as_deref(),
        Some("合成作者")
    );
    let cumulative:i64=sqlx::query_scalar("SELECT count(DISTINCT comment_external_id) FROM linggan_material_comment WHERE content_public_ref=$1").bind(work).fetch_one(db.pool()).await.unwrap();
    assert_eq!(cumulative, 500);
    let page =
        linggan_evidence::collection_run_material_read::comments(&db, first, d, work, None, None)
            .await
            .unwrap();
    assert_eq!(page["total"], 30);
    assert_eq!(page["returned"], 20);
    assert!(page["nextCursor"].is_string());
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn fifty_fixed_works_deepen_in_shared_queue_without_thirty_or_two_reply_truncation() {
    let db = fixture::proof_database("single_run_fifty_deep").await;
    let d = domain(&db).await;
    let (install, credential) = station(&db).await;
    let run = create_run(
        &db,
        &CreateRun {
            idempotency_key: Uuid::new_v4(),
            domain_ref: d,
            source: RunSource::TemporaryKeyword {
                query: "合成50篇深采".into(),
            },
            ranking: Some("comprehensive".into()),
            work_limit: 50,
            comment_mode: CommentMode::AllPublic,
            comment_target: None,
        },
    )
    .await
    .unwrap();
    let run: Uuid = serde_json::from_value(run["runRef"].clone()).unwrap();
    let search = next(&db, install, &credential).await;
    let records=(0..50).map(|n|json!({"kind":"discovery_card","resultPosition":n+1,"sourceObject":{"platform":"xhs","type":"content","externalId":format!("allfixture{n}")},"payload":{"noteId":format!("allfixture{n}"),"url":format!("https://www.xiaohongshu.com/explore/allfixture{n}?xsec_token=SYNTHETIC_FIXTURE&xsec_source=pc_user"),"title":format!("合成深采作品 {n}")}})).collect();
    deliver(
        &db,
        install,
        &search,
        "discovery_search",
        records,
        json!({"basis":"maximum_quota","maximumQuota":50,"query":"合成50篇深采"}),
    )
    .await;
    for _ in 0..1000 {
        linggan_evidence::collection_run_progress::advance_runs(&db)
            .await
            .unwrap();
        if read_run(&db, run, d).await.unwrap()["ended"] == true {
            break;
        }
        let spec = next(&db, install, &credential).await;
        let kind = spec["capabilitiesRequested"][0].as_str().unwrap();
        let note = spec["target"]["contentExternalId"].as_str().unwrap();
        match kind {
            "content_detail" => {
                deliver(&db,install,&spec,kind,vec![json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":note},"payload":{"noteId":note,"title":format!("详情 {note}"),"bodyText":"合成正文，先交付，评论分段。"}})],json!({"basis":"known_set","contentExternalId":note})).await;
            }
            "media_slots" => {
                deliver(
                    &db,
                    install,
                    &spec,
                    kind,
                    vec![],
                    json!({"basis":"known_set","contentExternalId":note}),
                )
                .await;
            }
            "comments" | "replies" => {
                assert_eq!(spec["commentMode"], "all_public");
                let start = spec["incrementalCommentBudget"]["knownCommentIds"]
                    .as_array()
                    .unwrap()
                    .len();
                let total = if note == "allfixture0" { 500 } else { 31 };
                let end = (start + 30).min(total);
                let records = (start..end)
                    .filter(|n| {
                        if kind == "comments" {
                            *n < 28
                        } else {
                            *n >= 28
                        }
                    })
                    .map(|n| discussion_record(n, note))
                    .collect();
                let mut target = json!({"basis":"known_set","contentExternalId":note});
                if kind == "comments" {
                    target["commentCollection"] = json!({"version":1,"noteId":note,"scope":"all_public_comments","pageCommentCount":total,"expectedCount":total,"uniqueCollectedCount":end-start,"state":if end==total{"complete"}else{"partial"},"analysisUsability":"usable","targetIdentity":"matched","stopReason":if end==total{"comment_area_end"}else{"comment_cap_reached"},"traversal":{"mainExhausted":end==total,"repliesExhausted":end==total,"identityReliable":true}});
                } else {
                    assert!(spec.get("replyExpandLimit").is_none());
                }
                deliver(&db, install, &spec, kind, records, target).await;
            }
            _ => panic!("unexpected deep scope capability {kind}"),
        }
    }
    let result = read_run(&db, run, d).await.unwrap();
    assert_eq!(result["ended"], true);
    assert_eq!(result["selected_works"], 50);
    assert_eq!(result["available_details"], 50);
    assert_eq!(result["delivered_comments"], 2019);
    let page = linggan_evidence::collection_run::read_run_works(&db, run, d, 3)
        .await
        .unwrap();
    assert_eq!(page["total"], 50);
    assert_eq!(page["items"].as_array().unwrap().len(), 10);
    assert_eq!(page["items"][0]["ordinal"], 41);
    assert_eq!(page["items"][9]["ordinal"], 50);
}

async fn domain(db: &linggan_storage_postgres::Database) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO observation_domain(domain_ref,name,status) VALUES($1,$2,'active')")
        .bind(id)
        .bind(format!("fixture-{id}"))
        .execute(db.pool())
        .await
        .unwrap();
    id
}
#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn temporary_run_is_transactional_idempotent_and_not_a_long_term_target() {
    let db = fixture::proof_database("single_run_identity").await;
    let d = domain(&db).await;
    let before: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM collection_observation_target WHERE purpose_kind='long_term'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let input = CreateRun {
        idempotency_key: Uuid::new_v4(),
        domain_ref: d,
        source: RunSource::TemporaryKeyword {
            query: "合成关键词".into(),
        },
        ranking: Some("comprehensive".into()),
        work_limit: 50,
        comment_mode: CommentMode::AllPublic,
        comment_target: None,
    };
    let first = create_run(&db, &input).await.unwrap();
    let replay = create_run(&db, &input).await.unwrap();
    assert_eq!(first["runRef"], replay["runRef"]);
    assert_eq!(replay["replayed"], true);
    let after: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM collection_observation_target WHERE purpose_kind='long_term'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(before, after);
    let run: Uuid = serde_json::from_value(first["runRef"].clone()).unwrap();
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM collection_run_order WHERE run_ref=$1")
            .bind(run)
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(count, 1);
    let row = read_run(&db, run, d).await.unwrap();
    assert_eq!(row["comment_mode"], "all_public");
    assert_eq!(row["selected_works"], 0);
    assert_eq!(row["ended"], false);
    assert!(read_run(&db, run, Uuid::new_v4()).await.is_err());
    let mut changed = input;
    changed.work_limit = 37;
    assert!(create_run(&db, &changed).await.is_err());
    assert_eq!(
        linggan_evidence::count_targets(&db, None)
            .await
            .unwrap()
            .total,
        before
    );
    let targets = linggan_evidence::observation_domain::read_observation_domains(&db)
        .await
        .unwrap();
    assert_eq!(
        targets
            .iter()
            .find(|v| v.domain_ref == d)
            .unwrap()
            .target_count,
        0
    );
    let bad_rule = sqlx::query(
        "UPDATE collection_observation_target SET monitoring_enabled=true WHERE purpose_run_ref=$1",
    )
    .bind(run)
    .execute(db.pool())
    .await;
    assert!(bad_rule.is_err());
}
#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn stop_is_durable_versioned_and_cannot_be_reversed_by_replay() {
    let db = fixture::proof_database("single_run_controls").await;
    let d = domain(&db).await;
    let created = create_run(
        &db,
        &CreateRun {
            idempotency_key: Uuid::new_v4(),
            domain_ref: d,
            source: RunSource::TemporaryKeyword {
                query: "fixture".into(),
            },
            ranking: None,
            work_limit: 5,
            comment_mode: CommentMode::Sample30,
            comment_target: None,
        },
    )
    .await
    .unwrap();
    let run = serde_json::from_value(created["runRef"].clone()).unwrap();
    let pause = RunCommand {
        command_ref: Uuid::new_v4(),
        domain_ref: d,
        expected_revision: 1,
        action: "pause".into(),
    };
    assert_eq!(command_run(&db, run, &pause).await.unwrap()["revision"], 2);
    assert_eq!(command_run(&db, run, &pause).await.unwrap()["revision"], 2);
    let stop = RunCommand {
        command_ref: Uuid::new_v4(),
        domain_ref: d,
        expected_revision: 2,
        action: "stop".into(),
    };
    command_run(&db, run, &stop).await.unwrap();
    let resume = RunCommand {
        command_ref: Uuid::new_v4(),
        domain_ref: d,
        expected_revision: 3,
        action: "continue".into(),
    };
    assert!(command_run(&db, run, &resume).await.is_err());
    assert_eq!(
        read_run(&db, run, d).await.unwrap()["control_intent"],
        "stopped"
    );
    assert!(
        sqlx::query("UPDATE collection_run SET control_intent='running' WHERE run_ref=$1")
            .bind(run)
            .execute(db.pool())
            .await
            .is_err()
    );
    let all = list_runs(
        &db,
        &RunQuery {
            domain_ref: Some(d),
            filter: Some("ended".into()),
            q: None,
            page: Some(1),
        },
    )
    .await
    .unwrap();
    assert_eq!(all["total"], 1);
    let wrong = list_runs(
        &db,
        &RunQuery {
            domain_ref: Some(Uuid::new_v4()),
            filter: None,
            q: None,
            page: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(wrong["total"], 0);
    assert!(
        sqlx::query("UPDATE collection_run SET work_limit=200 WHERE run_ref=$1")
            .bind(run)
            .execute(db.pool())
            .await
            .is_err()
    );
    assert_eq!(json!(all["items"][0]["run_ref"]), created["runRef"]);
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn existing_keyword_uses_selected_domain_without_mutating_identity_or_rules() {
    let db = fixture::proof_database("single_run_existing_domains").await;
    let primary = domain(&db).await;
    let chosen = domain(&db).await;
    let target = Uuid::new_v4();
    sqlx::query("INSERT INTO collection_observation_target(target_ref,platform,target_kind,identity_key,display_name,source) VALUES($1,'xhs','keyword','合成原词::most_liked','合成原词','manual')").bind(target).execute(db.pool()).await.unwrap();
    for (d, role) in [(primary, "primary"), (chosen, "reference")] {
        sqlx::query(
            "INSERT INTO observation_domain_target(domain_ref,target_ref,role) VALUES($1,$2,$3)",
        )
        .bind(d)
        .bind(target)
        .bind(role)
        .execute(db.pool())
        .await
        .unwrap();
    }
    let before: serde_json::Value = sqlx::query_scalar(
        "SELECT to_jsonb(t) FROM collection_observation_target t WHERE target_ref=$1",
    )
    .bind(target)
    .fetch_one(db.pool())
    .await
    .unwrap();
    let request = CreateRun {
        idempotency_key: Uuid::new_v4(),
        domain_ref: chosen,
        source: RunSource::ObservationTarget { target_ref: target },
        ranking: Some("latest".into()),
        work_limit: 5,
        comment_mode: CommentMode::Sample30,
        comment_target: None,
    };
    let run = create_run(&db, &request).await.unwrap();
    let run: Uuid = serde_json::from_value(run["runRef"].clone()).unwrap();
    let (install, credential) = station(&db).await;
    let spec = next(&db, install, &credential).await;
    assert_eq!(spec["target"]["query"], "合成原词");
    assert_eq!(spec["ranking"], "latest");
    let after: serde_json::Value = sqlx::query_scalar(
        "SELECT to_jsonb(t) FROM collection_observation_target t WHERE target_ref=$1",
    )
    .bind(target)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(before, after);
    let rules: i64 =
        sqlx::query_scalar("SELECT count(*) FROM collection_monitor_rule WHERE target_ref=$1")
            .bind(target)
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(rules, 0);
    assert!(read_run(&db, run, primary).await.is_err());
    assert_eq!(
        read_run(&db, run, chosen).await.unwrap()["source_target_ref"],
        serde_json::json!(target)
    );
    sqlx::query("DELETE FROM observation_domain_target WHERE target_ref=$1")
        .bind(target)
        .execute(db.pool())
        .await
        .unwrap();
    sqlx::query("DELETE FROM collection_observation_target WHERE target_ref=$1")
        .bind(target)
        .execute(db.pool())
        .await
        .unwrap();
    assert_eq!(
        read_run(&db, run, chosen).await.unwrap()["control_intent"],
        "stopped"
    );
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn pause_resume_stop_late_and_duplicate_delivery_do_not_restart_or_refill() {
    let db = fixture::proof_database("single_run_late_delivery").await;
    let d = domain(&db).await;
    let (install, credential) = station(&db).await;
    let receipt = create_run(
        &db,
        &CreateRun {
            idempotency_key: Uuid::new_v4(),
            domain_ref: d,
            source: RunSource::TemporaryKeyword {
                query: "合成迟到交付".into(),
            },
            ranking: None,
            work_limit: 50,
            comment_mode: CommentMode::AllPublic,
            comment_target: None,
        },
    )
    .await
    .unwrap();
    let run: Uuid = serde_json::from_value(receipt["runRef"].clone()).unwrap();
    let spec = next(&db, install, &credential).await;
    let task: Uuid = serde_json::from_value(spec["taskId"].clone()).unwrap();
    let pause = RunCommand {
        command_ref: Uuid::new_v4(),
        domain_ref: d,
        expected_revision: 1,
        action: "pause".into(),
    };
    command_run(&db, run, &pause).await.unwrap();
    assert_eq!(
        linggan_evidence::probe_collection_run_control(
            &db,
            &install.to_string(),
            &credential,
            task
        )
        .await
        .unwrap()["mayAct"],
        false
    );
    let resume = RunCommand {
        command_ref: Uuid::new_v4(),
        domain_ref: d,
        expected_revision: 2,
        action: "continue".into(),
    };
    command_run(&db, run, &resume).await.unwrap();
    assert_eq!(
        linggan_evidence::probe_collection_run_control(
            &db,
            &install.to_string(),
            &credential,
            task
        )
        .await
        .unwrap()["mayAct"],
        true
    );
    let stop = RunCommand {
        command_ref: Uuid::new_v4(),
        domain_ref: d,
        expected_revision: 3,
        action: "stop".into(),
    };
    command_run(&db, run, &stop).await.unwrap();
    assert_eq!(
        linggan_evidence::probe_collection_run_control(
            &db,
            &install.to_string(),
            &credential,
            task
        )
        .await
        .unwrap()["mayAct"],
        false
    );
    let package=deliver(&db,install,&spec,"discovery_search",vec![json!({"kind":"discovery_card","resultPosition":1,"sourceObject":{"platform":"xhs","type":"content","externalId":"latefixture"},"payload":{"noteId":"latefixture","url":"https://www.xiaohongshu.com/explore/latefixture?xsec_token=SYNTHETIC_FIXTURE&xsec_source=pc_user","title":"合成迟到作品"}})],json!({"basis":"maximum_quota","maximumQuota":50,"query":"合成迟到交付"})).await;
    let package_ref: Uuid = serde_json::from_value(package["packageRef"].clone()).unwrap();
    let row: (Uuid,Uuid)=sqlx::query_as("SELECT submission_id,attempt_id FROM linggan_runtime_submission_receipt WHERE package_ref=$1").bind(package_ref).fetch_one(db.pool()).await.unwrap();
    let replay=parse_producer_submission(&json!({"contractVersion":"linggan.producer.capture-package.v1","taskId":spec["taskId"],"attemptId":row.1,"producerInstanceId":install,"submissionId":row.0,"capturePackage":package}).to_string()).unwrap();
    submit_producer_package(&db, &replay).await.unwrap();
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    let stopped = read_run(&db, run, d).await.unwrap();
    assert_eq!(stopped["control_intent"], "stopped");
    assert_eq!(
        stopped["selected_works"], 1,
        "already acquired late discovery is retained without dispatching detail"
    );
    let orders: i64 =
        sqlx::query_scalar("SELECT count(*) FROM collection_run_order WHERE run_ref=$1")
            .bind(run)
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(orders, 1);
    let packages: i64 =
        sqlx::query_scalar("SELECT count(*) FROM collection_run_package WHERE run_ref=$1")
            .bind(run)
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(packages, 1);
    let diagnostic = linggan_evidence::collection_run::executions(&db, Some(d), Some(run), 1)
        .await
        .unwrap();
    assert_eq!(diagnostic["total"], 1);
    assert_eq!(
        diagnostic["items"][0]["attempts"].as_array().unwrap().len(),
        1
    );
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn old_plugin_waits_instead_of_silently_sampling_all_public() {
    let db = fixture::proof_database("single_run_old_protocol").await;
    let d = domain(&db).await;
    let (install, credential) = station(&db).await;
    sqlx::query("UPDATE plugin_installation SET capabilities=capabilities-'collection.all_public.v1' WHERE installation_ref=$1").bind(install).execute(db.pool()).await.unwrap();
    let receipt = create_run(
        &db,
        &CreateRun {
            idempotency_key: Uuid::new_v4(),
            domain_ref: d,
            source: RunSource::TemporaryKeyword {
                query: "合成兼容等待".into(),
            },
            ranking: None,
            work_limit: 5,
            comment_mode: CommentMode::AllPublic,
            comment_target: None,
        },
    )
    .await
    .unwrap();
    let run: Uuid = serde_json::from_value(receipt["runRef"].clone()).unwrap();
    assert!(!matches!(
        decide_dispatch(&db, &install.to_string(), &credential)
            .await
            .unwrap(),
        DispatchDecision::Dispatch { .. }
    ));
    let state = read_run(&db, run, d).await.unwrap();
    assert_eq!(state["ended"], false);
    assert_eq!(state["needs_attention"], false);
    let leases: i64 = sqlx::query_scalar("SELECT count(*) FROM collection_work_order_lease")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(leases, 0);
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn stopped_and_running_runs_settle_expired_leases_differently() {
    let db = fixture::proof_database("single_run_expired_lease_recovery").await;
    let d = domain(&db).await;
    let (install, credential) = station(&db).await;
    for stopped in [true, false] {
        let created = create_run(
            &db,
            &CreateRun {
                idempotency_key: Uuid::new_v4(),
                domain_ref: d,
                source: RunSource::TemporaryKeyword {
                    query: format!("合成过期租约 {stopped}"),
                },
                ranking: None,
                work_limit: 8,
                comment_mode: CommentMode::None,
                comment_target: None,
            },
        )
        .await
        .unwrap();
        let run: Uuid = serde_json::from_value(created["runRef"].clone()).unwrap();
        assert!(matches!(
            decide_dispatch(&db, &install.to_string(), &credential)
                .await
                .unwrap(),
            DispatchDecision::Dispatch { .. }
        ));
        sqlx::query("UPDATE collection_work_order_lease SET issued_at=scope_001_now()-interval '2 seconds', expires_at=scope_001_now()-interval '1 second' WHERE work_order_ref IN (SELECT work_order_ref FROM collection_run_order WHERE run_ref=$1)")
            .bind(run).execute(db.pool()).await.unwrap();
        if stopped {
            let stop = RunCommand {
                command_ref: Uuid::new_v4(),
                domain_ref: d,
                expected_revision: 1,
                action: "stop".into(),
            };
            let (receipt, recovered) = tokio::join!(
                command_run(&db, run, &stop),
                linggan_evidence::reconcile_collection_work_orders(&db),
            );
            assert_eq!(receipt.unwrap()["controlIntent"], "stopped");
            assert_eq!(recovered.unwrap(), 1);
        } else {
            assert_eq!(
                linggan_evidence::reconcile_collection_work_orders(&db)
                    .await
                    .unwrap(),
                1
            );
        }
        let (order, reason, backoff): (String, String, bool) = sqlx::query_as(
            "SELECT w.queue_state,l.release_reason,w.retry_not_before_at>scope_001_now() FROM collection_run_order o JOIN collection_work_order w USING(work_order_ref) JOIN collection_work_order_lease l USING(work_order_ref) WHERE o.run_ref=$1"
        ).bind(run).fetch_one(db.pool()).await.unwrap();
        assert_eq!(order, if stopped { "cancelled" } else { "queued" });
        assert_eq!(reason, "expired");
        if !stopped {
            assert!(backoff);
        } else {
            // Upgrading can encounter a queued row left by the older stop path.
            sqlx::query("UPDATE collection_work_order SET queue_state='queued' WHERE work_order_ref IN (SELECT work_order_ref FROM collection_run_order WHERE run_ref=$1)")
                .bind(run).execute(db.pool()).await.unwrap();
            assert_eq!(
                linggan_evidence::reconcile_collection_work_orders(&db)
                    .await
                    .unwrap(),
                1
            );
            assert_eq!(sqlx::query_scalar::<_, String>("SELECT queue_state FROM collection_run_order JOIN collection_work_order USING(work_order_ref) WHERE run_ref=$1").bind(run).fetch_one(db.pool()).await.unwrap(), "cancelled");
        }
        assert_eq!(
            linggan_evidence::reconcile_collection_work_orders(&db)
                .await
                .unwrap(),
            0
        );
    }
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn stop_and_real_dispatch_compete_without_post_stop_execution() {
    let db = fixture::proof_database("single_run_stop_dispatch_race").await;
    let d = domain(&db).await;
    let (install, credential) = station(&db).await;
    let run = create_run(
        &db,
        &CreateRun {
            idempotency_key: Uuid::new_v4(),
            domain_ref: d,
            source: RunSource::TemporaryKeyword {
                query: "合成停止竞争".into(),
            },
            ranking: None,
            work_limit: 50,
            comment_mode: CommentMode::AllPublic,
            comment_target: None,
        },
    )
    .await
    .unwrap();
    let run: Uuid = serde_json::from_value(run["runRef"].clone()).unwrap();
    let stop = RunCommand {
        command_ref: Uuid::new_v4(),
        domain_ref: d,
        expected_revision: 1,
        action: "stop".into(),
    };
    let install_key = install.to_string();
    let (stopped, dispatched) = tokio::join!(
        command_run(&db, run, &stop),
        decide_dispatch(&db, &install_key, &credential)
    );
    stopped.unwrap();
    if let DispatchDecision::Dispatch { task_spec, .. } = dispatched.unwrap() {
        let task: Uuid = serde_json::from_value(task_spec["taskId"].clone()).unwrap();
        assert_eq!(
            linggan_evidence::probe_collection_run_control(
                &db,
                &install.to_string(),
                &credential,
                task
            )
            .await
            .unwrap()["mayAct"],
            false
        );
    }
    assert!(!matches!(
        decide_dispatch(&db, &install.to_string(), &credential)
            .await
            .unwrap(),
        DispatchDecision::Dispatch { .. }
    ));
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    assert_eq!(
        read_run(&db, run, d).await.unwrap()["control_intent"],
        "stopped"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM collection_run_order WHERE run_ref=$1")
            .bind(run)
            .fetch_one(db.pool())
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn unfinished_replies_and_one_risk_gap_do_not_complete_or_block_other_work() {
    let db = fixture::proof_database("single_run_reply_and_gap").await;
    let d = domain(&db).await;
    let (install, credential) = station(&db).await;
    let run = create_run(
        &db,
        &CreateRun {
            idempotency_key: Uuid::new_v4(),
            domain_ref: d,
            source: RunSource::TemporaryKeyword {
                query: "合成独立失败".into(),
            },
            ranking: None,
            work_limit: 2,
            comment_mode: CommentMode::AllPublic,
            comment_target: None,
        },
    )
    .await
    .unwrap();
    let run: Uuid = serde_json::from_value(run["runRef"].clone()).unwrap();
    let search = next(&db, install, &credential).await;
    deliver(&db,install,&search,"discovery_search",(0..2).map(|n|json!({"kind":"discovery_card","resultPosition":n+1,"sourceObject":{"platform":"xhs","type":"content","externalId":format!("gapfixture{n}")},"payload":{"noteId":format!("gapfixture{n}"),"url":format!("https://www.xiaohongshu.com/explore/gapfixture{n}?xsec_token=SYNTHETIC_FIXTURE&xsec_source=pc_user"),"title":format!("合成独立作品 {n}")}})).collect(),json!({"basis":"maximum_quota","maximumQuota":2,"query":"合成独立失败"})).await;
    let mut unfinished_checked = false;
    for _ in 0..30 {
        linggan_evidence::collection_run_progress::advance_runs(&db)
            .await
            .unwrap();
        if read_run(&db, run, d).await.unwrap()["ended"] == true {
            break;
        }
        let spec = next(&db, install, &credential).await;
        let kind = spec["capabilitiesRequested"][0].as_str().unwrap();
        let note = spec["target"]["contentExternalId"].as_str().unwrap();
        let start = spec["incrementalCommentBudget"]["knownCommentIds"]
            .as_array()
            .map_or(0, Vec::len);
        let end = if note == "gapfixture0" {
            2
        } else {
            (start + 30).min(34)
        };
        let records = if kind == "media_slots" {
            vec![]
        } else if kind == "content_detail" {
            vec![
                json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":note},"payload":{"noteId":note,"title":"合成详情","authorId":"syntheticauthor","authorName":"合成作者","bodyText":"合格详情仍可用"}}),
            ]
        } else {
            (start..end)
                .filter(|n| {
                    if kind == "comments" {
                        *n < 28
                    } else {
                        *n >= 28
                    }
                })
                .map(|n| discussion_record(n, note))
                .collect()
        };
        let mut target = json!({"basis":"known_set","contentExternalId":note});
        if kind == "comments" {
            target["commentCollection"] = json!({"version":1,"noteId":note,"scope":"all_public_comments","pageCommentCount":34,"expectedCount":34,"uniqueCollectedCount":end-start,"state":if note=="gapfixture0" || start==0{"partial"}else{"complete"},"analysisUsability":"usable","targetIdentity":"matched","stopReason":if note=="gapfixture0"{"risk_control"}else{"comment_area_end"},"traversal":{"mainExhausted":true,"repliesExhausted":start>0,"identityReliable":true}});
        }
        deliver(&db, install, &spec, kind, records, target).await;
        if note == "gapfixture1" && kind == "replies" && start == 0 {
            linggan_evidence::collection_run_progress::advance_runs(&db)
                .await
                .unwrap();
            assert_eq!(
                read_run(&db, run, d).await.unwrap()["ended"],
                false,
                "main exhaustion with missing replies is not completion"
            );
            unfinished_checked = true;
        }
    }
    let result = read_run(&db, run, d).await.unwrap();
    assert!(unfinished_checked);
    assert_eq!(result["ended"], true);
    assert_eq!(result["needs_attention"], true);
    assert_eq!(result["available_details"], 2);
    assert_eq!(result["delivered_comments"], 36);
    let works = linggan_evidence::collection_run::read_run_works(&db, run, d, 1)
        .await
        .unwrap();
    assert_eq!(works["items"][0]["gapReason"], "access_restricted");
    assert_eq!(works["items"][1]["checkpoint"]["commentsComplete"], true);
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn configured_periodic_rule_remains_byte_equal_after_one_off() {
    use linggan_evidence::{
        MonitorCommandActor, MonitorCommandKind, MonitorRuleCommand, MonitorRuleDraft,
        MonitorRuleMode, apply_monitor_rule_command,
    };
    let db = fixture::proof_database("single_run_configured_rule").await;
    let d = domain(&db).await;
    let target = Uuid::new_v4();
    sqlx::query("INSERT INTO collection_observation_target(target_ref,platform,target_kind,identity_key,display_name,source) VALUES($1,'xhs','creator','syntheticperiodic','合成周期创作者','manual')").bind(target).execute(db.pool()).await.unwrap();
    sqlx::query(
        "INSERT INTO observation_domain_target(domain_ref,target_ref,role) VALUES($1,$2,'primary')",
    )
    .bind(d)
    .bind(target)
    .execute(db.pool())
    .await
    .unwrap();
    let rule = apply_monitor_rule_command(
        &db,
        &MonitorRuleCommand {
            target_ref: target,
            expected_revision: 0,
            idempotency_key: Uuid::new_v4(),
            kind: MonitorCommandKind::SaveRule,
            actor: MonitorCommandActor::Person,
            source: "targets_ui",
            slot_key: None,
            draft: Some(MonitorRuleDraft {
                mode: MonitorRuleMode::Fixed,
                automatic_enabled: true,
                creator_follow_details: true,
                run_on_weekdays: true,
                run_on_weekends: true,
                all_day: true,
                window_start_minute: None,
                window_end_minute: None,
                fixed_interval_seconds: Some(86400),
                fallback_interval_seconds: 86400,
                surface_key: "creator_profile".into(),
                ranking_key: None,
                scroll_rounds: None,
                top_by_likes: None,
                published_within_days: None,
                task_contract_version: "linggan.producer.task-spec.v2".into(),
            }),
        },
    )
    .await
    .unwrap();
    assert!(
        rule.applied_rule_revision_ref.is_some(),
        "rule rejected: {:?}",
        rule
    );
    let before:serde_json::Value=sqlx::query_scalar("SELECT jsonb_build_object('target',to_jsonb(t),'rules',(SELECT jsonb_agg(to_jsonb(r) ORDER BY rule_ref) FROM collection_monitor_rule r WHERE target_ref=$1),'versions',(SELECT jsonb_agg(to_jsonb(v) ORDER BY revision) FROM collection_monitor_rule_revision v WHERE target_ref=$1)) FROM collection_observation_target t WHERE target_ref=$1").bind(target).fetch_one(db.pool()).await.unwrap();
    create_run(
        &db,
        &CreateRun {
            idempotency_key: Uuid::new_v4(),
            domain_ref: d,
            source: RunSource::ObservationTarget { target_ref: target },
            ranking: None,
            work_limit: 50,
            comment_mode: CommentMode::AllPublic,
            comment_target: None,
        },
    )
    .await
    .unwrap();
    let after:serde_json::Value=sqlx::query_scalar("SELECT jsonb_build_object('target',to_jsonb(t),'rules',(SELECT jsonb_agg(to_jsonb(r) ORDER BY rule_ref) FROM collection_monitor_rule r WHERE target_ref=$1),'versions',(SELECT jsonb_agg(to_jsonb(v) ORDER BY revision) FROM collection_monitor_rule_revision v WHERE target_ref=$1)) FROM collection_observation_target t WHERE target_ref=$1").bind(target).fetch_one(db.pool()).await.unwrap();
    assert_eq!(before, after);
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn partial_sample_pause_resume_preserves_30_total_and_prior_reply_caps() {
    let db = fixture::proof_database("single_run_sample_resume").await;
    let d = domain(&db).await;
    let (install, credential) = station(&db).await;
    let created = create_run(
        &db,
        &CreateRun {
            idempotency_key: Uuid::new_v4(),
            domain_ref: d,
            source: RunSource::TemporaryKeyword {
                query: "合成采样恢复".into(),
            },
            ranking: Some("comprehensive".into()),
            work_limit: 1,
            comment_mode: CommentMode::Sample30,
            comment_target: None,
        },
    )
    .await
    .unwrap();
    let run: Uuid = serde_json::from_value(created["runRef"].clone()).unwrap();
    let search = next(&db, install, &credential).await;
    deliver(&db,install,&search,"discovery_search",vec![json!({"kind":"discovery_card","resultPosition":1,"sourceObject":{"platform":"xhs","type":"content","externalId":"samplepartial"},"payload":{"noteId":"samplepartial","url":"https://www.xiaohongshu.com/explore/samplepartial?xsec_token=SYNTHETIC_FIXTURE&xsec_source=pc_user","title":"合成采样恢复"}})],json!({"basis":"maximum_quota","maximumQuota":1,"query":"合成采样恢复"})).await;
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    let detail = next(&db, install, &credential).await;
    deliver(&db,install,&detail,"content_detail",vec![json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":"samplepartial"},"payload":{"noteId":"samplepartial","title":"合成采样恢复","bodyText":"有意义的合成正文"}})],json!({"basis":"known_set","contentExternalId":"samplepartial"})).await;
    let comments = next_discussion(&db, install, &credential).await;
    deliver(&db,install,&comments,"comments",(0..8).map(|n|discussion_record(n,"samplepartial")).collect(),json!({"basis":"known_set","contentExternalId":"samplepartial","commentCollection":{"version":1,"noteId":"samplepartial","scope":"detail_window","pageCommentCount":100,"expectedCount":30,"requestedLimit":30,"uniqueCollectedCount":10,"state":"partial","analysisUsability":"usable","targetIdentity":"matched","stopReason":"manual_stop"}})).await;
    let replies = next(&db, install, &credential).await;
    deliver(
        &db,
        install,
        &replies,
        "replies",
        (28..30)
            .map(|n| discussion_record(n, "samplepartial"))
            .collect(),
        json!({"basis":"known_set","contentExternalId":"samplepartial"}),
    )
    .await;
    command_run(
        &db,
        run,
        &RunCommand {
            command_ref: Uuid::new_v4(),
            domain_ref: d,
            expected_revision: 1,
            action: "pause".into(),
        },
    )
    .await
    .unwrap();
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    assert_eq!(
        read_run(&db, run, d).await.unwrap()["delivered_comments"],
        10
    );
    command_run(
        &db,
        run,
        &RunCommand {
            command_ref: Uuid::new_v4(),
            domain_ref: d,
            expected_revision: 2,
            action: "continue".into(),
        },
    )
    .await
    .unwrap();
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    let detail = next(&db, install, &credential).await;
    deliver(
        &db,
        install,
        &detail,
        "content_detail",
        vec![],
        json!({"basis":"known_set","contentExternalId":"samplepartial"}),
    )
    .await;
    let comments = next_discussion(&db, install, &credential).await;
    assert_eq!(comments["commentMode"], "sample_30");
    assert_eq!(comments["commentLimit"], 20);
    assert_eq!(
        comments["incrementalCommentBudget"]["knownCommentIds"]
            .as_array()
            .unwrap()
            .len(),
        10
    );
    assert_eq!(
        comments["incrementalCommentBudget"]["knownReplyCounts"]["c0"],
        2
    );
    deliver(&db,install,&comments,"comments",(8..28).map(|n|discussion_record(n,"samplepartial")).collect(),json!({"basis":"known_set","contentExternalId":"samplepartial","commentCollection":{"version":1,"noteId":"samplepartial","scope":"incremental_new","pageCommentCount":100,"expectedCount":20,"requestedLimit":20,"uniqueCollectedCount":20,"state":"complete","analysisUsability":"usable","targetIdentity":"matched","stopReason":"comment_cap_reached"}})).await;
    let replies = next(&db, install, &credential).await;
    assert_eq!(replies["replyExpandLimit"], 2);
    deliver(
        &db,
        install,
        &replies,
        "replies",
        vec![],
        json!({"basis":"known_set","contentExternalId":"samplepartial"}),
    )
    .await;
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    let result = read_run(&db, run, d).await.unwrap();
    assert_eq!(result["received_comments"], 30);
    assert_eq!(result["delivered_comments"], 30);
    assert_eq!(result["ended"], true);
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn existing_work_occupies_its_rank_and_resume_cannot_replace_with_51() {
    let db = fixture::proof_database("single_run_existing_rank").await;
    let d = domain(&db).await;
    let (install, credential) = station(&db).await;
    let seed = create_run(
        &db,
        &CreateRun {
            idempotency_key: Uuid::new_v4(),
            domain_ref: d,
            source: RunSource::TemporaryKeyword {
                query: "合成已有作品".into(),
            },
            ranking: Some("comprehensive".into()),
            work_limit: 1,
            comment_mode: CommentMode::Sample30,
            comment_target: None,
        },
    )
    .await
    .unwrap();
    let seed: Uuid = serde_json::from_value(seed["runRef"].clone()).unwrap();
    let search = next(&db, install, &credential).await;
    let card = |n| json!({"kind":"discovery_card","resultPosition":n,"sourceObject":{"platform":"xhs","type":"content","externalId":format!("existingrank{n}")},"payload":{"noteId":format!("existingrank{n}"),"url":format!("https://www.xiaohongshu.com/explore/existingrank{n}?xsec_token=SYNTHETIC_FIXTURE&xsec_source=pc_user"),"title":format!("合成顺位 {n}")}});
    deliver(
        &db,
        install,
        &search,
        "discovery_search",
        vec![card(1)],
        json!({"basis":"maximum_quota","maximumQuota":1,"query":"合成已有作品"}),
    )
    .await;
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    deliver_work_segment(&db, install, &credential, 0, 30, false, true).await;
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    let old: Uuid =
        sqlx::query_scalar("SELECT content_public_ref FROM collection_run_work WHERE run_ref=$1")
            .bind(seed)
            .fetch_one(db.pool())
            .await
            .unwrap();
    let created = create_run(
        &db,
        &CreateRun {
            idempotency_key: Uuid::new_v4(),
            domain_ref: d,
            source: RunSource::TemporaryKeyword {
                query: "合成固定前50".into(),
            },
            ranking: Some("most_liked".into()),
            work_limit: 50,
            comment_mode: CommentMode::Sample30,
            comment_target: None,
        },
    )
    .await
    .unwrap();
    let run: Uuid = serde_json::from_value(created["runRef"].clone()).unwrap();
    let search = next(&db, install, &credential).await;
    deliver(
        &db,
        install,
        &search,
        "discovery_search",
        (1..=50).map(card).collect(),
        json!({"basis":"maximum_quota","maximumQuota":50,"query":"合成固定前50"}),
    )
    .await;
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    let initial:Vec<(i32,Uuid)>=sqlx::query_as("SELECT ordinal,content_public_ref FROM collection_run_work WHERE run_ref=$1 ORDER BY ordinal").bind(run).fetch_all(db.pool()).await.unwrap();
    assert_eq!(initial.len(), 50);
    assert_eq!(initial[0], (1, old));
    assert!(sqlx::query_scalar::<_,Option<Uuid>>("SELECT reused_detail_package_ref FROM collection_run_work WHERE run_ref=$1 AND ordinal=1").bind(run).fetch_one(db.pool()).await.unwrap().is_some());
    command_run(
        &db,
        run,
        &RunCommand {
            command_ref: Uuid::new_v4(),
            domain_ref: d,
            expected_revision: 1,
            action: "pause".into(),
        },
    )
    .await
    .unwrap();
    command_run(
        &db,
        run,
        &RunCommand {
            command_ref: Uuid::new_v4(),
            domain_ref: d,
            expected_revision: 2,
            action: "continue".into(),
        },
    )
    .await
    .unwrap();
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    let after:Vec<(i32,Uuid)>=sqlx::query_as("SELECT ordinal,content_public_ref FROM collection_run_work WHERE run_ref=$1 ORDER BY ordinal").bind(run).fetch_all(db.pool()).await.unwrap();
    assert_eq!(initial, after);
    let searches: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM collection_run_order WHERE run_ref=$1 AND stage='discovery'",
    )
    .bind(run)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(searches, 1);
    assert!(
        sqlx::query(
            "INSERT INTO collection_run_work(run_ref,content_public_ref,ordinal) VALUES($1,$2,51)"
        )
        .bind(run)
        .bind(old)
        .execute(db.pool())
        .await
        .is_err()
    );
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn legacy_grouping_keeps_archive_rounds_supplements_and_unknown_history_separate() {
    let db = fixture::proof_database("single_run_legacy_groups").await;
    let d = domain(&db).await;
    let other = domain(&db).await;
    let target = Uuid::new_v4();
    sqlx::query("INSERT INTO collection_observation_target(target_ref,platform,target_kind,identity_key,display_name,source) VALUES($1,'xhs','creator','syntheticlegacy','合成历史创作者','manual')").bind(target).execute(db.pool()).await.unwrap();
    sqlx::query(
        "INSERT INTO observation_domain_target(domain_ref,target_ref,role) VALUES($1,$2,'primary')",
    )
    .bind(d)
    .bind(target)
    .execute(db.pool())
    .await
    .unwrap();
    async fn order(
        db: &linggan_storage_postgres::Database,
        target: Uuid,
        d: Uuid,
        lane: &str,
        conditions: serde_json::Value,
    ) -> Uuid {
        let request = Uuid::new_v4();
        let decision = Uuid::new_v4();
        let order = Uuid::new_v4();
        sqlx::query("INSERT INTO collection_acquisition_request(request_ref,target_ref,domain_ref,observation_role,lane,purpose,requested_by) VALUES($1,$2,$3,'primary',$4,'合成历史关系','person')").bind(request).bind(target).bind(d).bind(lane).execute(db.pool()).await.unwrap();
        sqlx::query("INSERT INTO collection_admission_decision(decision_ref,request_ref,outcome,reason_code,target_ref) VALUES($1,$2,'defer','synthetic_history',$3)").bind(decision).bind(request).bind(target).execute(db.pool()).await.unwrap();
        sqlx::query("INSERT INTO collection_work_order(work_order_ref,decision_ref,target_ref,lane,max_works,stop_conditions,queue_state,scheduled_for,dedupe_key) VALUES($1,$2,$3,$4,50,$5,'queued',scope_001_now(),$1::text)").bind(order).bind(decision).bind(target).bind(lane).bind(conditions).execute(db.pool()).await.unwrap();
        sqlx::query("INSERT INTO collection_work_order_domain_usage(work_order_ref,request_ref,domain_ref,role,basis_kind) VALUES($1,$2,$3,'primary','admitted')").bind(order).bind(request).bind(d).execute(db.pool()).await.unwrap();
        order
    }
    let archive = order(&db, target, d, "deep_archive", json!({})).await;
    sqlx::query("UPDATE collection_work_order SET stop_conditions=jsonb_build_object('progressiveArchive',jsonb_build_object('rootWorkOrderRef',$1::text)) WHERE work_order_ref=$1").bind(archive).execute(db.pool()).await.unwrap();
    let child = order(
        &db,
        target,
        d,
        "deep_archive",
        json!({"progressiveArchive":{"rootWorkOrderRef":archive}}),
    )
    .await;
    let patrol = order(
        &db,
        target,
        d,
        "patrol",
        json!({"ruleVersion":"合成第一轮"}),
    )
    .await;
    let next_patrol = order(
        &db,
        target,
        d,
        "patrol",
        json!({"ruleVersion":"合成第二轮"}),
    )
    .await;
    let follow = order(
        &db,
        target,
        d,
        "deep_archive",
        json!({"collectionUserParentRef":patrol,"collectionUserOrigins":[{"workOrderRef":patrol}]}),
    )
    .await;
    let explicit = order(
        &db,
        target,
        d,
        "deep_archive",
        json!({"collectionUserOrigins":[{"workOrderRef":patrol}]}),
    )
    .await;
    let unknown = order(&db, target, d, "deep_archive", json!(["maximum_quota"])).await;
    let cross_domain = order(
        &db,
        target,
        other,
        "deep_archive",
        json!({"progressiveArchive":{"rootWorkOrderRef":archive}}),
    )
    .await;
    let mapped:Vec<(Uuid,Uuid)>=sqlx::query_as("SELECT work_order_ref,run_ref FROM collection_user_order WHERE domain_ref=$1 ORDER BY work_order_ref").bind(d).fetch_all(db.pool()).await.unwrap();
    let mapped: std::collections::HashMap<_, _> = mapped.into_iter().collect();
    assert_eq!(mapped[&archive], archive);
    assert_eq!(mapped[&child], archive);
    assert_eq!(mapped[&follow], patrol);
    assert_eq!(mapped[&next_patrol], next_patrol);
    assert_eq!(mapped[&explicit], explicit);
    assert_eq!(mapped[&unknown], unknown);
    let cross: Uuid =
        sqlx::query_scalar("SELECT run_ref FROM collection_user_order WHERE work_order_ref=$1")
            .bind(cross_domain)
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(cross, cross_domain);
    let list = list_runs(
        &db,
        &RunQuery {
            domain_ref: Some(d),
            filter: Some("all".into()),
            q: None,
            page: Some(1),
        },
    )
    .await
    .unwrap();
    assert_eq!(list["total"], 5);
    for row in list["items"].as_array().unwrap() {
        assert_eq!(row["legacy"], true);
        assert_eq!(row["comment_mode"], serde_json::Value::Null);
        assert_eq!(row["new_comments"], serde_json::Value::Null);
    }

    sqlx::query(
        "UPDATE collection_work_order SET queue_state='legacy' WHERE work_order_ref IN ($1,$2)",
    )
    .bind(archive)
    .bind(unknown)
    .execute(db.pool())
    .await
    .unwrap();
    assert_eq!(read_run(&db, unknown, d).await.unwrap()["ended"], true);
    // A historical root still has active work while its grouped child is queued.
    assert_eq!(read_run(&db, archive, d).await.unwrap()["ended"], false);
    let mut query = RunQuery {
        domain_ref: Some(d),
        filter: Some("active".into()),
        ..Default::default()
    };
    let active = list_runs(&db, &query).await.unwrap();
    assert_eq!(active["total"], 4);
    assert_eq!(active["items"].as_array().unwrap().len(), 4);

    // A second request merged into the same domain still owns just one order and lease.
    sqlx::query(
        "WITH merged AS (
            INSERT INTO collection_acquisition_request
                (request_ref,target_ref,domain_ref,observation_role,lane,purpose,requested_by)
            VALUES ($1,$2,$3,'primary','deep_archive','合成同域合并','person')
            RETURNING request_ref,domain_ref
         )
         INSERT INTO collection_work_order_domain_usage
             (work_order_ref,request_ref,domain_ref,role,basis_kind)
         SELECT $4,request_ref,domain_ref,'primary','merged' FROM merged",
    )
    .bind(Uuid::new_v4())
    .bind(target)
    .bind(d)
    .bind(child)
    .execute(db.pool())
    .await
    .unwrap();

    let station_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO execution_station(station_ref,display_name) VALUES($1,'合成历史工位')",
    )
    .bind(station_ref)
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query("UPDATE collection_work_order SET queue_state='leased' WHERE work_order_ref=$1")
        .bind(child)
        .execute(db.pool())
        .await
        .unwrap();
    sqlx::query("INSERT INTO collection_work_order_lease(lease_ref,work_order_ref,station_ref,capture_identity,expires_at) VALUES($1,$2,$3,'{}',scope_001_now()+interval '1 hour')")
        .bind(Uuid::new_v4())
        .bind(child)
        .bind(station_ref)
        .execute(db.pool())
        .await
        .unwrap();
    let child_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM collection_user_order
         WHERE run_ref=$1 AND domain_ref=$2 AND work_order_ref=$3 AND legacy",
    )
    .bind(archive)
    .bind(d)
    .bind(child)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(child_rows, 1);
    assert_eq!(read_run(&db, archive, d).await.unwrap()["live_leases"], 1);
    sqlx::query("UPDATE collection_work_order_lease SET released_at=scope_001_now(),release_reason='completed' WHERE work_order_ref=$1")
        .bind(child)
        .execute(db.pool())
        .await
        .unwrap();
    sqlx::query("UPDATE collection_work_order SET queue_state='completed' WHERE work_order_ref=$1")
        .bind(child)
        .execute(db.pool())
        .await
        .unwrap();

    let ended_archive = read_run(&db, archive, d).await.unwrap();
    assert_eq!(ended_archive["ended"], true);
    assert_eq!(ended_archive["live_leases"], 0);

    sqlx::query("UPDATE collection_work_order SET expires_at=scope_001_now()-interval '1 hour' WHERE work_order_ref=$1").bind(explicit).execute(db.pool()).await.unwrap();
    assert_eq!(read_run(&db, explicit, d).await.unwrap()["ended"], true);
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT queue_state FROM collection_work_order WHERE work_order_ref=$1"
        )
        .bind(explicit)
        .fetch_one(db.pool())
        .await
        .unwrap(),
        "queued",
        "the view does not cancel expired orders"
    );

    query.filter = Some("ended".into());
    let ended = list_runs(&db, &query).await.unwrap();
    assert_eq!(ended["total"], 3);
    assert_eq!(ended["items"].as_array().unwrap().len(), 3);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM linggan_runtime_task")
            .fetch_one(db.pool())
            .await
            .unwrap(),
        0,
        "reading or migration never dispatches a historical task"
    );
}

/// 指定条数（Mog 2026-10-23）：一篇作品、只要 `target` 条。返回每个评论段向插件要的条数与结束时的汇总。
async fn targeted_run(name: &str, target: i32, available: usize) -> (Vec<u64>, serde_json::Value) {
    let db = fixture::proof_database(name).await;
    let d = domain(&db).await;
    let (install, credential) = station(&db).await;
    let created = create_run(
        &db,
        &CreateRun {
            idempotency_key: Uuid::new_v4(),
            domain_ref: d,
            source: RunSource::TemporaryKeyword {
                query: "合成指定条数".into(),
            },
            ranking: Some("comprehensive".into()),
            work_limit: 1,
            comment_mode: CommentMode::UpTo,
            comment_target: Some(target),
        },
    )
    .await
    .unwrap();
    let run: Uuid = serde_json::from_value(created["runRef"].clone()).unwrap();
    let search = next(&db, install, &credential).await;
    deliver(&db, install, &search, "discovery_search", vec![json!({"kind":"discovery_card","resultPosition":1,"sourceObject":{"platform":"xhs","type":"content","externalId":"targetfixture"},"payload":{"noteId":"targetfixture","url":"https://www.xiaohongshu.com/explore/targetfixture?xsec_token=SYNTHETIC_FIXTURE&xsec_source=pc_user","title":"合成指定条数作品"}})], json!({"basis":"maximum_quota","maximumQuota":1,"query":"合成指定条数"})).await;
    let mut limits = Vec::new();
    for _ in 0..200 {
        linggan_evidence::collection_run_progress::advance_runs(&db)
            .await
            .unwrap();
        if read_run(&db, run, d).await.unwrap()["ended"] == true {
            break;
        }
        let spec = next(&db, install, &credential).await;
        let kind = spec["capabilitiesRequested"][0].as_str().unwrap();
        let note = spec["target"]["contentExternalId"].as_str().unwrap();
        match kind {
            "content_detail" => {
                deliver(&db,install,&spec,kind,vec![json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":note},"payload":{"noteId":note,"title":"合成指定条数详情","bodyText":"合成正文，评论按条数分段。"}})],json!({"basis":"known_set","contentExternalId":note})).await;
            }
            "media_slots" => {
                deliver(
                    &db,
                    install,
                    &spec,
                    kind,
                    vec![],
                    json!({"basis":"known_set","contentExternalId":note}),
                )
                .await;
            }
            "comments" | "replies" => {
                // 插件只认两种模式：指定条数按「尽量采全」的遍历执行，条数由每段的 newUniqueLimit 收住。
                assert_eq!(spec["commentMode"], "all_public");
                let budget = &spec["incrementalCommentBudget"];
                let limit = budget["newUniqueLimit"].as_u64().unwrap();
                assert_eq!(spec["commentLimit"].as_u64(), Some(limit));
                let start = budget["knownCommentIds"].as_array().unwrap().len();
                let end = (start + limit as usize).min(available);
                let records = (start..end)
                    .filter(|n| {
                        if kind == "comments" {
                            *n < 28
                        } else {
                            *n >= 28
                        }
                    })
                    .map(|n| discussion_record(n, note))
                    .collect();
                let mut target_json = json!({"basis":"known_set","contentExternalId":note});
                if kind == "comments" {
                    limits.push(limit);
                    let done = end == available;
                    target_json["commentCollection"] = json!({"version":1,"noteId":note,"scope":"all_public_comments","pageCommentCount":available,"expectedCount":available,"uniqueCollectedCount":end-start,"state":if done{"complete"}else{"partial"},"analysisUsability":"usable","targetIdentity":"matched","stopReason":if done{"comment_area_end"}else{"comment_cap_reached"},"traversal":{"mainExhausted":done,"repliesExhausted":done,"identityReliable":true}});
                } else {
                    assert!(
                        spec.get("replyExpandLimit").is_none(),
                        "targeted replies inherit no per-root cap"
                    );
                }
                deliver(&db, install, &spec, kind, records, target_json).await;
            }
            other => panic!("unexpected targeted scope capability {other}"),
        }
    }
    let result = read_run(&db, run, d).await.unwrap();
    let frozen: (String, Option<i32>) =
        sqlx::query_as("SELECT comment_mode,comment_target FROM collection_run WHERE run_ref=$1")
            .bind(run)
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(frozen, ("up_to".to_owned(), Some(target)));
    // 意图冻结：已建的采集不能改条数。
    let changed =
        sqlx::query("UPDATE collection_run SET comment_target=comment_target+1 WHERE run_ref=$1")
            .bind(run)
            .execute(db.pool())
            .await;
    assert!(
        changed.is_err(),
        "the targeted count is part of the frozen intent"
    );
    (limits, result)
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn a_targeted_count_asks_only_for_the_remainder_and_stops_once_reached() {
    let (limits, result) = targeted_run("single_run_up_to_40", 40, 500).await;
    assert_eq!(
        limits,
        vec![30, 10],
        "第二段只要还差的 10 条，够数后不再排第三段"
    );
    assert_eq!(result["ended"], true);
    assert_eq!(result["comment_mode"], "up_to");
    assert_eq!(result["comment_target"], 40);
    assert_eq!(result["delivered_comments"], 40);
    assert_eq!(result["completed_discussions"], 1);
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn a_targeted_count_also_ends_when_the_comment_area_runs_out_first() {
    let (limits, result) = targeted_run("single_run_up_to_short", 100, 31).await;
    assert_eq!(
        limits,
        vec![30, 30],
        "还差 70 条时仍按每段 30 去要，评论区先到底就结束"
    );
    assert_eq!(result["ended"], true);
    assert_eq!(result["delivered_comments"], 31);
    assert_eq!(result["completed_discussions"], 1);
    assert_eq!(result["gap_works"], 0);
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn waiting_runs_rotate_without_resetting_admission_retry_time() {
    let db = fixture::proof_database("single_run_rotation").await;
    let d = domain(&db).await;
    for n in 0..21 {
        create_run(
            &db,
            &CreateRun {
                idempotency_key: Uuid::new_v4(),
                domain_ref: d,
                source: RunSource::TemporaryKeyword {
                    query: format!("合成等待任务{n}"),
                },
                ranking: Some("comprehensive".into()),
                work_limit: 1,
                comment_mode: CommentMode::Sample30,
                comment_target: None,
            },
        )
        .await
        .unwrap();
    }
    // 没有工位/交付；旧代码每次只取同一批20个。检查时钟不能改变业务更新时间。
    let before: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT run_ref,updated_at::text FROM collection_run ORDER BY run_ref")
            .fetch_all(db.pool())
            .await
            .unwrap();
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    let first: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM collection_run WHERE last_advanced_at IS NOT NULL",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(first, 20);
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    let second: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM collection_run WHERE last_advanced_at IS NOT NULL",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        second, 21,
        "the newest run must get a turn despite twenty waiting runs"
    );
    let after: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT run_ref,updated_at::text FROM collection_run ORDER BY run_ref")
            .fetch_all(db.pool())
            .await
            .unwrap();
    assert_eq!(
        before, after,
        "round-robin checks must not reset admission backoff"
    );
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn control_probe_waits_for_serialization_and_rechecks_authority_after_waiting() {
    use linggan_evidence::{CollectionControlError, probe_collection_run_control};
    use std::time::Duration;

    for scenario in ["running", "paused", "expired", "revoked"] {
        let db = fixture::proof_database(&format!("run_control_wait_{scenario}")).await;
        let domain_ref = domain(&db).await;
        let (install, credential) = station(&db).await;
        let created = create_run(
            &db,
            &CreateRun {
                idempotency_key: Uuid::new_v4(),
                domain_ref,
                source: RunSource::TemporaryKeyword {
                    query: "合成探针并发".into(),
                },
                ranking: None,
                work_limit: 1,
                comment_mode: CommentMode::AllPublic,
                comment_target: None,
            },
        )
        .await
        .unwrap();
        let run: Uuid = serde_json::from_value(created["runRef"].clone()).unwrap();
        let spec = next(&db, install, &credential).await;
        let task: Uuid = serde_json::from_value(spec["taskId"].clone()).unwrap();
        let mut holder = db.pool().begin().await.unwrap();
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,400))")
            .bind(run.to_string())
            .execute(&mut *holder)
            .await
            .unwrap();
        let install_key = install.to_string();
        let probe = probe_collection_run_control(&db, &install_key, &credential, task);
        tokio::pin!(probe);
        assert!(
            tokio::time::timeout(Duration::from_millis(100), &mut probe)
                .await
                .is_err(),
            "normal serialization contention must wait, not manufacture a stop: {scenario}"
        );

        // Commit a concurrent authority change while the probe waits for the run lock.
        // It must use the post-wait authority, never the initially held lease or credential.
        match scenario {
            "paused" => {
                sqlx::query("UPDATE collection_run SET control_intent='paused',revision=revision+1 WHERE run_ref=$1")
                    .bind(run).execute(&mut *holder).await.unwrap();
            }
            "expired" => {
                sqlx::query("UPDATE collection_work_order_lease SET expires_at=issued_at+interval '1 microsecond' WHERE lease_ref=(SELECT lease_ref FROM collection_work_order_lease_task WHERE task_id=$1)")
                    .bind(task).execute(&mut *holder).await.unwrap();
            }
            "revoked" => {
                sqlx::query("UPDATE installation_credential SET revoked_at=scope_001_now(),revoke_reason_code='person_revoked' WHERE installation_ref=$1 AND revoked_at IS NULL")
                    .bind(install).execute(&mut *holder).await.unwrap();
            }
            _ => {}
        }
        holder.commit().await.unwrap();
        let outcome = tokio::time::timeout(Duration::from_secs(3), &mut probe)
            .await
            .unwrap();
        match scenario {
            "running" => {
                let result = outcome.unwrap();
                assert_eq!(result["mayAct"], true);
                assert!(result["reasonCode"].is_null());
                let row = read_run(&db, run, domain_ref).await.unwrap();
                assert_eq!(row["control_intent"], "running");
                assert_eq!(row["revision"], 1);
            }
            "paused" => {
                let result = outcome.unwrap();
                assert_eq!(result["mayAct"], false);
                assert_eq!(result["reasonCode"], "collection_run_paused");
            }
            "expired" => assert!(matches!(
                outcome,
                Err(CollectionControlError::ClaimedTaskNotHeld)
            )),
            "revoked" => assert!(matches!(
                outcome,
                Err(CollectionControlError::InvalidCredential)
            )),
            _ => unreachable!(),
        }
    }
}

/// The same disposable ledger is opened in fresh processes so no test mutates
/// process-global scope state while another task can read it.
#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn selected_collection_run_reobserves_exact_work_across_restart() {
    const SCHEMA: &str = "single_run_selected_scope";
    const NOTE: &str = "selected_fixture";
    const CONTROL: &str = "SELECTED_COLLECTION_PROOF_CHILD";
    if let Ok(phase) = std::env::var(CONTROL) {
        let db = linggan_storage_postgres::Database::connect_within_schema(
            &std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap(),
            SCHEMA,
        )
        .await
        .unwrap();
        let install: Uuid = std::env::var("SELECTED_COLLECTION_PROOF_INSTALL")
            .unwrap()
            .parse()
            .unwrap();
        let credential = std::env::var("SELECTED_COLLECTION_PROOF_CREDENTIAL").unwrap();
        let run: Uuid = std::env::var("SELECTED_COLLECTION_PROOF_RUN")
            .unwrap()
            .parse()
            .unwrap();
        let unrelated: Uuid = std::env::var("SELECTED_COLLECTION_PROOF_UNRELATED")
            .unwrap()
            .parse()
            .unwrap();
        if phase == "expired" {
            assert_eq!(
                linggan_evidence::collection_run_progress::advance_runs(&db)
                    .await
                    .unwrap(),
                0
            );
            assert!(
                matches!(decide_dispatch(&db, &install.to_string(), &credential).await.unwrap(),
                DispatchDecision::ControlBlocked { reason_code } if reason_code == "selected_collection_run_unavailable")
            );
            assert!(matches!(
                linggan_evidence::claim_media_acquisition(&db, &install.to_string(), &credential)
                    .await
                    .unwrap(),
                linggan_evidence::MediaAcquisitionDecision::NothingWaiting { .. }
            ));
            return;
        }
        assert_eq!(
            linggan_evidence::collection_run_progress::advance_runs(&db)
                .await
                .unwrap(),
            1
        );
        assert!(
            matches!(linggan_evidence::issue_work_order_lease(&db, unrelated, 30).await,
            Err(linggan_evidence::LeaseError::ControlBlocked { reason_code }) if reason_code == "outside_selected_collection_run")
        );
        let collection = decide_dispatch(&db, &install.to_string(), &credential)
            .await
            .unwrap();
        let DispatchDecision::Dispatch {
            task_id,
            task_spec,
            lease_ref,
            execution_source_url: Some(locator),
            page_session_plan: Some(plan),
        } = collection
        else {
            panic!("selected detail expected: {collection:?}")
        };
        assert_eq!(task_spec["target"]["contentExternalId"], NOTE);
        assert_eq!(plan["lanes"], json!(["content_detail", "media_slots"]));
        assert_eq!(plan["commentLimit"], 0);
        assert_eq!(plan["replyExpandLimit"], 0);
        let scope: (Uuid, bool, Option<Uuid>) = sqlx::query_as(
            "SELECT o.run_ref,m.allow_asr,member.reused_detail_package_ref
             FROM collection_work_order_lease l
             JOIN collection_run_order o USING(work_order_ref)
             JOIN collection_work_order_material_target m USING(work_order_ref)
             JOIN collection_run_work member ON member.run_ref=o.run_ref AND member.content_public_ref=o.content_public_ref
             WHERE l.lease_ref=$1"
        ).bind(lease_ref).fetch_one(db.pool()).await.unwrap();
        assert_eq!(scope, (run, true, None));
        // A deterministic request ID makes the grant the same on both process invocations.
        let grant = linggan_evidence::grant_detail_page_session_with_lane_deliveries(
            &db,
            &install.to_string(),
            &credential,
            task_id,
            task_id,
            &locator,
        )
        .await
        .unwrap();
        if phase == "claim" {
            assert!(matches!(
                grant,
                linggan_evidence::DetailPageSessionGrant::Authorized { .. }
            ));
            return;
        }
        assert!(matches!(
            grant,
            linggan_evidence::DetailPageSessionGrant::Replay { .. }
        ));
        deliver(&db, install, &task_spec, "content_detail", vec![json!({
            "kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":NOTE},
            "payload":{"noteId":NOTE,"title":"定向刷新回执","bodyText":"合成更新正文"}
        })], json!({"basis":"known_set","contentExternalId":NOTE})).await;
        let slots = next(&db, install, &credential).await;
        assert_eq!(slots["capabilitiesRequested"], json!(["media_slots"]));
        let observation = Uuid::new_v4();
        deliver(&db, install, &slots, "media_slots", vec![json!({
            "kind":"media_slot","slotKey":format!("xhs:{NOTE}:video:1"),"observationRef":observation,
            "slot":{"role":"video","ordinal":1},
            "observation":{"externalUri":"https://sns-video-bd.xhscdn.com/selected-refresh.mp4","candidateUris":["https://sns-video-bd.xhscdn.com/selected-refresh.mp4"]},
            "sourceObject":{"platform":"xhs","type":"content","externalId":NOTE}
        })], json!({"basis":"known_set","contentExternalId":NOTE})).await;
        linggan_evidence::collection_run_progress::advance_runs(&db)
            .await
            .unwrap();
        for _ in 0..2 {
            assert!(
                matches!(linggan_evidence::claim_media_acquisition(&db, &install.to_string(), &credential).await.unwrap(),
                linggan_evidence::MediaAcquisitionDecision::Acquired { observation_ref, .. } if observation_ref == observation)
            );
        }
        return;
    }

    let db = fixture::proof_database(SCHEMA).await;
    let domain_ref = domain(&db).await;
    let (install, credential) = station(&db).await;
    let keyword = |query: &str| CreateRun {
        idempotency_key: Uuid::new_v4(),
        domain_ref,
        source: RunSource::TemporaryKeyword {
            query: query.into(),
        },
        ranking: Some("comprehensive".into()),
        work_limit: 1,
        comment_mode: CommentMode::None,
        comment_target: None,
    };
    let seed = create_run(&db, &keyword("旧详情")).await.unwrap();
    let seed: Uuid = serde_json::from_value(seed["runRef"].clone()).unwrap();
    let search = next(&db, install, &credential).await;
    deliver(&db, install, &search, "discovery_search", vec![json!({
        "kind":"discovery_card","resultPosition":1,"sourceObject":{"platform":"xhs","type":"content","externalId":NOTE},
        "payload":{"noteId":NOTE,"url":format!("https://www.xiaohongshu.com/explore/{NOTE}?xsec_token=SYNTHETIC_FIXTURE&xsec_source=pc_user"),
        "title":"合成目录","coverUrl":"https://sns-webpic-qc.xhscdn.com/historical-cover.jpg"}
    })], json!({"basis":"maximum_quota","maximumQuota":1,"query":"旧详情"})).await;
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    let detail = next(&db, install, &credential).await;
    deliver(&db, install, &detail, "content_detail", vec![json!({
        "kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":NOTE},
        "payload":{"noteId":NOTE,"title":"旧详情","bodyText":"合成旧正文"}
    })], json!({"basis":"known_set","contentExternalId":NOTE})).await;
    linggan_evidence::collection_run_progress::advance_runs(&db)
        .await
        .unwrap();
    let work: Uuid =
        sqlx::query_scalar("SELECT content_public_ref FROM collection_run_work WHERE run_ref=$1")
            .bind(seed)
            .fetch_one(db.pool())
            .await
            .unwrap();
    let old_media: Uuid = sqlx::query_scalar(
        "SELECT observation_ref FROM linggan_media_acquisition_work JOIN linggan_material_media_origin USING(observation_ref)
         WHERE content_public_ref=$1 AND purpose='cover'"
    ).bind(work).fetch_one(db.pool()).await.unwrap();
    let old_run: Uuid = serde_json::from_value(
        create_run(&db, &keyword("历史队列")).await.unwrap()["runRef"].clone(),
    )
    .unwrap();
    let unrelated: Uuid =
        sqlx::query_scalar("SELECT work_order_ref FROM collection_run_order WHERE run_ref=$1")
            .bind(old_run)
            .fetch_one(db.pool())
            .await
            .unwrap();
    let run: Uuid = serde_json::from_value(
        create_run(
            &db,
            &CreateRun {
                idempotency_key: Uuid::new_v4(),
                domain_ref,
                source: RunSource::SelectedWorks {
                    work_refs: vec![work],
                },
                ranking: None,
                work_limit: 1,
                comment_mode: CommentMode::None,
                comment_target: None,
            },
        )
        .await
        .unwrap()["runRef"]
            .clone(),
    )
    .unwrap();

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    for (phase, expiry) in [
        ("claim", now + 600),
        ("restart", now + 600),
        ("expired", now - 1),
    ] {
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "selected_collection_run_reobserves_exact_work_across_restart",
                "--ignored",
                "--nocapture",
            ])
            .env(CONTROL, phase)
            .env("LINGGAN_SELECTED_COLLECTION_RUN", format!("{run}@{expiry}"))
            .env(
                "LINGGAN_COLLECTION_UPGRADE_PHASE",
                if phase == "expired" {
                    "governance"
                } else {
                    "recovery"
                },
            )
            .env("SELECTED_COLLECTION_PROOF_INSTALL", install.to_string())
            .env("SELECTED_COLLECTION_PROOF_CREDENTIAL", &credential)
            .env("SELECTED_COLLECTION_PROOF_RUN", run.to_string())
            .env("SELECTED_COLLECTION_PROOF_UNRELATED", unrelated.to_string())
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{phase}: {}\n{}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
    }
    let unchanged: (String, i64, String, i32) = sqlx::query_as(
        "SELECT w.queue_state,(SELECT count(*) FROM collection_work_order_lease WHERE work_order_ref=w.work_order_ref),m.state,m.attempt_count
         FROM collection_work_order w CROSS JOIN linggan_media_acquisition_work m
         WHERE w.work_order_ref=$1 AND m.observation_ref=$2"
    ).bind(unrelated).bind(old_media).fetch_one(db.pool()).await.unwrap();
    assert_eq!(unchanged, ("queued".into(), 0, "pending".into(), 0));
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn exact_share_uses_one_detail_and_media_without_discovery() {
    let db = fixture::proof_database("exact_share").await;
    let domain = domain(&db).await;
    let (install, credential) = station(&db).await;
    let (_, _, older) = deliver_note_image(
        &db,
        domain,
        install,
        &credential,
        "abcdef123456789012345678",
    )
    .await;
    let (run, work, current) = deliver_note_image(
        &db,
        domain,
        install,
        &credential,
        "abcdef123456789012345679",
    )
    .await;
    let member = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at) VALUES($1,'note@example.test','合成用户','admin','active','fixture',now())")
        .bind(member).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_note_job(job_ref,actor_ref,domain_ref,request_id,fingerprint,intent,run_ref,work_ref,command_ref,status,progress)
        VALUES($1,$2,$3,$1,'fixture','{}',$4,$5,$1,'waiting',jsonb_build_object('stage','materials'))")
        .bind(Uuid::new_v4()).bind(member).bind(domain).bind(run).bind(work).execute(db.pool()).await.unwrap();
    use linggan_evidence::{
        MediaAcquisitionDecision::Acquired, claim_media_acquisition,
        record_media_acquisition_failure,
    };
    let key = install.to_string();
    let Acquired {
        work_ref,
        observation_ref,
        claim_generation,
        ..
    } = claim_media_acquisition(&db, &key, &credential)
        .await
        .unwrap()
    else {
        panic!("expected a media lease")
    };
    assert_eq!(observation_ref, current);
    // Replay the live lease. Once a retry is scheduled, the older item must remain eligible.
    assert!(
        matches!(claim_media_acquisition(&db,&key,&credential).await.unwrap(),
        Acquired{observation_ref,claim_generation:again,..} if observation_ref==current && again==claim_generation)
    );
    let failed = record_media_acquisition_failure(
        &db,
        work_ref,
        current,
        &key,
        &credential,
        claim_generation,
        "network_error",
    )
    .await
    .unwrap();
    assert_eq!(failed.state, "retry_wait");
    assert!(
        matches!(claim_media_acquisition(&db,&key,&credential).await.unwrap(),
        Acquired{observation_ref,..} if observation_ref==older)
    );
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL harness"]
async fn media_retry_reaches_candidates_outside_the_initial_download_window() {
    use linggan_evidence::{
        MediaAcquisitionDecision::Acquired, claim_media_acquisition,
        record_media_acquisition_failure,
    };
    let db = fixture::proof_database("media_candidate_retry").await;
    let (install, credential) = station(&db).await;
    let domain = domain(&db).await;
    let (_, _, observation) = deliver_note_image(
        &db,
        domain,
        install,
        &credential,
        "abcdef123456789012345681",
    )
    .await;
    for ordinal in 2..=9 {
        sqlx::query(
            "INSERT INTO linggan_material_media_candidate \
             (candidate_ref,observation_ref,candidate_ordinal,external_uri,producer_primary,source_field_state,expires_at_state) \
             VALUES($1,$2,$3,$4,false,'UNKNOWN','UNKNOWN')",
        )
        .bind(Uuid::new_v4())
        .bind(observation)
        .bind(ordinal)
        .bind(format!("https://sns-bak-v6.xhscdn.com/source-{ordinal}.jpg"))
        .execute(db.pool())
        .await
        .unwrap();
    }
    let key = install.to_string();
    let Acquired {
        work_ref,
        claim_generation,
        candidate_uris,
        ..
    } = claim_media_acquisition(&db, &key, &credential)
        .await
        .unwrap()
    else {
        panic!("expected the first media lease");
    };
    assert_eq!(claim_generation, 1);
    assert_eq!(candidate_uris.len(), 6);
    assert!(candidate_uris[5].ends_with("/source-6.jpg"));
    let failed = record_media_acquisition_failure(
        &db,
        work_ref,
        observation,
        &key,
        &credential,
        claim_generation,
        "network_error",
    )
    .await
    .unwrap();
    assert_eq!(failed.state, "retry_wait");
    sqlx::query(
        "UPDATE linggan_media_acquisition_work SET next_attempt_at=now() WHERE work_ref=$1",
    )
    .bind(work_ref)
    .execute(db.pool())
    .await
    .unwrap();

    let Acquired {
        claim_generation,
        candidate_uris,
        ..
    } = claim_media_acquisition(&db, &key, &credential)
        .await
        .unwrap()
    else {
        panic!("expected a new media lease for the retry");
    };
    assert_eq!(claim_generation, 2);
    assert_eq!(candidate_uris.len(), 6);
    assert!(candidate_uris[5].ends_with("/source-9.jpg"));
}

async fn deliver_note_image(
    db: &linggan_storage_postgres::Database,
    domain: Uuid,
    install: Uuid,
    credential: &str,
    note: &str,
) -> (Uuid, Uuid, Uuid) {
    use linggan_evidence::collection_run::{collect_note, note_delivery};
    let url = format!("https://www.xiaohongshu.com/explore/{note}?xsec_token=synthetic");
    let key = Uuid::new_v4();
    let created = collect_note(db, key, domain, None, Some((note, &url)))
        .await
        .unwrap();
    let run = serde_json::from_value(created["runRef"].clone()).unwrap();
    assert_eq!(
        collect_note(db, key, domain, None, Some((note, &url)))
            .await
            .unwrap()["replayed"],
        true
    );
    assert_eq!(note_delivery(db, run).await.unwrap()["state"], "waiting");
    let decision = decide_dispatch(db, &install.to_string(), credential)
        .await
        .unwrap();
    let DispatchDecision::Dispatch {
        task_id,
        task_spec,
        execution_source_url: Some(locator),
        page_session_plan: Some(plan),
        ..
    } = decision
    else {
        panic!("{decision:?}")
    };
    assert_eq!(locator, url);
    assert_eq!(plan["lanes"], json!(["content_detail", "media_slots"]));
    assert_eq!(plan["commentLimit"], 0);
    assert!(plan.get("commentMode").is_none());
    let grant = linggan_evidence::grant_detail_page_session_with_lane_deliveries(
        db,
        &install.to_string(),
        credential,
        task_id,
        task_id,
        &locator,
    )
    .await
    .unwrap();
    assert!(matches!(
        grant,
        linggan_evidence::DetailPageSessionGrant::Authorized { .. }
    ));
    deliver(db,install,&task_spec,"content_detail",vec![json!({
 "kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":note},
 "payload":{"noteId":note,"title":"指定的合成笔记","bodyText":"这篇笔记用于验证单篇采集"}
 })],json!({"basis":"known_set","contentExternalId":note})).await;
    let slots = next(db, install, credential).await;
    assert_eq!(slots["capabilitiesRequested"], json!(["media_slots"]));
    let observation = Uuid::new_v4();
    deliver(
        db,
        install,
        &slots,
        "media_slots",
        vec![json!({
            "kind":"media_slot","slotKey":format!("xhs:{note}:image:1"),"observationRef":observation,
            "slot":{"role":"image","ordinal":1},
            "observation":{"externalUri":"https://sns-webpic-qc.xhscdn.com/synthetic.jpg","candidateUris":["https://sns-webpic-qc.xhscdn.com/synthetic.jpg"]},
            "sourceObject":{"platform":"xhs","type":"content","externalId":note}
        })],
        json!({"basis":"known_set","contentExternalId":note}),
    )
    .await;
    let result = note_delivery(db, run).await.unwrap();
    assert_eq!(result["state"], "succeeded", "{result}");
    let work: Uuid = serde_json::from_value(result["workRef"].clone()).unwrap();
    let dossier = linggan_evidence::research_dossier::read(db, work)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(dossier.note["displayTitle"], "指定的合成笔记");
    assert_eq!(note_delivery(db, run).await.unwrap(), result);
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM linggan_material_domain_usage WHERE domain_ref=$1 AND content_public_ref=$2").bind(domain).bind(work).fetch_one(db.pool()).await.unwrap(),1);
    (run, work, observation)
}
