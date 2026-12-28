use super::*;
use sqlx::{Acquire, Row};

#[tokio::test]
#[ignore = "requires isolated PostgreSQL with PGVector; no provider, adapter or probe"]
async fn reuses_session_results_and_only_publishes_returned_discovery() {
    let sample = Sample::prepare().await;
    let Sample {
        db, profile, work, ..
    } = &sample;
    comment(db, "parent", PARENT, "reader-4", INITIAL).await;
    sync(db).await;
    let targets = session::export(db, fixture::D, &[*profile]).await.unwrap();
    let lead = targets
        .iter()
        .find(|target| target.target_key == "lead")
        .unwrap();
    let review_answers: Vec<_> = targets.iter().map(|target| {
        let mut row = json!({
            "need_ref":target.need_ref,"source_ref":target.source_ref,
            "outcome":"no_signal","reason":"这条合成样本没有明确线索",
            "reason_code":null,"signals":[],
        });
        match target.target_key.as_str() {
            "lead" => {
                row["outcome"] = json!("signals");
                row["reason"] = Value::Null;
                row["signals"] = json!([{"kind":"experience","proposition":LEAD,"evidence":target.research_text}]);
            }
            "needs_context" | "waiting" => {
                row["outcome"] = json!("needs_context");
                row["reason"] = json!("需要知道涉及哪一种题目");
            }
            _ => {}
        }
        row
    }).collect();
    let batch = json!({"targets":review_answers}).to_string();
    let report = session::import(db, fixture::D, &[*profile], "fixture", &batch, true)
        .await
        .unwrap();
    assert_eq!(
        (
            report.inserted,
            report.signals,
            report.no_signal,
            report.needs_context
        ),
        (6, 1, 3, 2)
    );
    assert_eq!(
        number(db, "SELECT count(*) FROM linggan_model_invocation").await,
        0
    );

    let supplemented = supplement_experience(&sample, lead.source_ref).await;
    assert_eq!(coverage(&sample).await["reviewed"], 6);
    comment(db, "lead", LEAD, "reader-1", LATER).await;
    assert_eq!(coverage(&sample).await["reviewed"], 6);
    sync(db).await;
    assert_eq!(coverage(&sample).await["reviewed"], 6);
    assert!(
        session::export(db, fixture::D, &[*profile])
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(number(db, "SELECT count(*) FROM insights_comment_b_unit_target t JOIN insights_comment_b_unit u USING(unit_ref) WHERE u.origin='pending' AND u.stage='discovery'").await, 1);
    assert_eq!(jobs(db).await, 0, "preflight cannot create a model job");

    let model = writing_fixture::declare(db, "http://127.0.0.1:1").await;
    configure_comment_lane(db, &model, Lane::CommentUnit).await;
    configure_comment_lane(db, &model, Lane::CommentDiscovery).await;
    let approval = approve(
        db,
        fixture::D,
        &[*work],
        0,
        100_000_000_000,
        &[
            (Lane::CommentUnit, Stage::Comment.method()),
            (Lane::CommentDiscovery, Stage::Discovery.method()),
        ],
    )
    .await;
    let scope = super::super::Scope {
        domain: Some(fixture::D),
        profiles: None,
    };
    let mut tx = db.pool().begin().await.unwrap();
    assert!(
        super::super::plan_in(&mut tx, scope, Stage::Comment, "production")
            .await
            .unwrap()
            .is_empty()
    );
    let unit = super::super::plan_in(&mut tx, scope, Stage::Discovery, "production")
        .await
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(unit.targets.len(), 1);
    let need = &unit.targets[0].need;
    assert_eq!(need.id, lead.need_ref);
    assert_ne!(
        need.source, lead.source_ref,
        "reuses an equivalent newer capture"
    );
    let review: Uuid = sqlx::query_scalar(
        "SELECT t.unit_ref FROM insights_comment_b_unit_target t JOIN insights_comment_b_unit u USING(unit_ref)
         WHERE t.need_ref=$1 AND u.origin='codex_session'",
    ).bind(need.id).fetch_one(&mut *tx).await.unwrap();
    let id = super::super::register_in(&mut tx, &unit, "production")
        .await
        .unwrap();
    let job = crate::insights::research::dispatch::Job {
        job_ref: id,
        lane: Lane::CommentDiscovery,
        domain: need.domain,
        work: need.work,
        policy_revision: i64::from(need.policy_revision),
        fingerprint: unit.fingerprint,
        method: Stage::Discovery.method().into(),
        system: String::new(),
        prompt: String::new(),
        schema: crate::ai_foundation::transport::ResponseSchema {
            name: "fixture".into(),
            schema: json!({}),
        },
        evidence: json!({}),
    };
    let item =
        crate::insights::research::dispatch::test_fixture::mock_unreturned(&mut tx, &job, approval)
            .await;
    let output = discovery_output(unit.request.payload["materials"].as_array().unwrap());
    let mut no_receipt = tx.begin().await.unwrap();
    super::super::store::finish_target_in(
        &mut no_receipt,
        id,
        need.id,
        &super::super::store::TargetResult {
            state: "accepted",
            reason: None,
            result: Some(output.clone()),
        },
        None,
    )
    .await
    .unwrap();
    super::super::store::finish_unit_in(&mut no_receipt, id, None)
        .await
        .unwrap();
    let omitted =
        super::super::reader_assets::publish_discovery_in(&mut no_receipt, need.id, review, id)
            .await
            .unwrap();
    assert_eq!((omitted.materials, omitted.tasks), (0, 0));
    no_receipt.rollback().await.unwrap();
    let invocation = crate::insights::research::dispatch::test_fixture::mock_returned(
        &mut tx, id, item, &model, output,
    )
    .await;
    tx.commit().await.unwrap();

    assert_eq!(
        super::super::production::settle(db, Some(fixture::D))
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        super::super::production::settle(db, Some(fixture::D))
            .await
            .unwrap(),
        0
    );
    let provenance: Vec<(String, Uuid)> = sqlx::query_as(
        "SELECT DISTINCT r.method_version,p.invocation_ref FROM insights_research_revision r
         JOIN insights_research_provenance p USING(revision_ref)
         WHERE r.schema_version='insights-reader-task.v1'",
    )
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert_eq!(provenance, [(Stage::Discovery.method().into(), invocation)]);
    let head: (Uuid, String) = sqlx::query_as(
        "SELECT r.revision_ref,r.payload->>'scene' FROM insights_research_revision r
         JOIN insights_research_revision annotation USING(object_ref)
         WHERE annotation.revision_ref=$1 ORDER BY r.revision DESC LIMIT 1",
    )
    .bind(supplemented)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(head, (supplemented, "没写出第一行".into()));

    assert_eq!(number(db, "SELECT count(*) FROM insights_research_revision WHERE schema_version='insights-reader-task.v1'").await, 1);
    assert_eq!(number(db, "SELECT count(*) FROM insights_research_provenance p JOIN insights_research_revision r USING(revision_ref) WHERE r.method_version='comment-understanding.v1'").await, 0);
    assert_eq!(number(db, "SELECT count(*) FROM linggan_model_invocation WHERE dispatch_state='started' OR egress_event_ref IS NOT NULL").await, 0);

    assert_reuse_drops_after_source_change(&sample, scope).await;
}

async fn coverage(sample: &Sample) -> Value {
    materials::list(
        &sample.viewer,
        &materials::Search {
            profile_ref: Some(sample.profile),
            ..Default::default()
        },
    )
    .await
    .unwrap()["coverage"]
        .clone()
}

async fn supplement_experience(sample: &Sample, source: Uuid) -> Uuid {
    let cleaned = crate::comment_cleaning::clean(LEAD);
    let quote = cleaned.resolve(&cleaned.text, LEAD).unwrap().2;
    let row = sqlx::query(include_str!(
        "../../../../../examples/insights_p16_experiences/material.sql"
    ))
    .bind(sample.profile)
    .bind(source)
    .bind(crate::research_text::content_hash(&quote))
    .bind(fixture::D)
    .fetch_one(sample.db.pool())
    .await
    .unwrap();
    let mut payload: Value = row.get("payload");
    payload["scene"] = json!("没写出第一行");
    let revision = crate::insights::research::write::accept_revision(
        &sample.db,
        &crate::insights::research::write::RevisionCommand {
            event_key: "independent-comment-experience-test-supplement".into(),
            actor_ref: sample.viewer.member,
            profile_ref: sample.profile,
            object_ref: row.get("object_ref"),
            kind: "material".into(),
            business_key: row.get("business_key"),
            previous_revision_ref: Some(row.get("revision_ref")),
            method_version: "codex-session-experience.v1".into(),
            schema_version: "insights-reader-material.v1".into(),
            state: "ready".into(),
            reason_code: None,
            origin: "computed".into(),
            projection: None,
            payload,
            dependencies: serde_json::from_value(row.get("dependencies")).unwrap(),
        },
    )
    .await
    .unwrap();
    let WriteOutcome::Accepted(revision) = revision else {
        panic!("experience annotation was rejected: {revision:?}")
    };
    revision
}

async fn assert_reuse_drops_after_source_change(sample: &Sample, scope: super::super::Scope<'_>) {
    let db = &sample.db;
    restrict(db, sample.work, "lead").await;
    assert_eq!(coverage(sample).await["reviewed"], 5);
    let mut tx = db.pool().begin().await.unwrap();
    let needs =
        super::super::store::select_in(&mut tx, scope, "comment", "production", None, None, 40)
            .await
            .unwrap();
    let restricted = needs.iter().find(|need| need.key == "lead").unwrap();
    assert!(
        super::super::current::observe_production_in(&mut tx, restricted)
            .await
            .unwrap()
            .is_none()
    );
    tx.rollback().await.unwrap();

    comment(
        db,
        "retry",
        "后来决定先画数量关系，和以前是两种做法。",
        "reader-2",
        LATER,
    )
    .await;
    comment(
        db,
        "parent",
        "现在说的是画线段图，不是读两遍题目。",
        "reader-4",
        LATER,
    )
    .await;
    advance(db, None).await.unwrap();
    for _ in 0..4 {
        crate::insights::research::schedule::tick(db, Some(fixture::D))
            .await
            .unwrap();
    }
    let mut tx = db.pool().begin().await.unwrap();
    let plans = super::super::plan_in(&mut tx, scope, Stage::Comment, "production")
        .await
        .unwrap();
    let keys: std::collections::BTreeSet<_> = plans
        .iter()
        .flat_map(|unit| &unit.targets)
        .map(|t| t.need.key.as_str())
        .collect();
    assert_eq!(keys, ["retry", "parent", "waiting"].into());

    tx.rollback().await.unwrap();
}
