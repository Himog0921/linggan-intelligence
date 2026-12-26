use super::{Reply, Request, packet::Stage, tick, tick_with_transport};
use crate::insights::{
    advance,
    research::{
        schedule,
        write::{PolicyCommand, WriteOutcome, record_policy},
    },
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::ai_foundation::comment_understanding::comment_fixture as support;

const WHEN: &str = "2026-10-01T00:00:00Z";
const FIRST: &str = "我先口述但第一行没写出来";
const MISSING: &str = "这一条第一次缺回包";
const WAITING: &str = "这里的那个步骤我仍然不清楚";
const INVALID: &str = "请只引用这条发言本身";
const CUT: &str = "模拟截断";
const UNKNOWN: &str = "模拟未收到派发回执";

#[tokio::test]
#[ignore = "requires isolated PostgreSQL with PGVector"]
async fn channel_b_plans_and_replays_each_current_reader_without_core() {
    let (db, invocations) = prepare_replay().await;
    let mut calls = Vec::new();
    tick_with_transport(&db, Some(support::D), |request| {
        emit(request, true, &mut calls)
    })
    .await
    .unwrap();
    let mut sizes: Vec<_> = calls
        .iter()
        .filter(|(stage, _)| *stage == Stage::Comment)
        .map(|(_, texts)| texts.len())
        .collect();
    sizes.sort_unstable();
    assert_eq!(sizes, [1, 4, 13, 20]);
    assert!(
        calls
            .iter()
            .any(|(stage, texts)| *stage == Stage::Discovery && texts == &[FIRST])
    );
    assert_eq!(
        target_states(&db, &["a00", "a01", "a02", "a03", "c00"]).await,
        [
            ("a00".into(), "accepted".into()),
            ("a01".into(), "failed".into()),
            ("a02".into(), "needs_context".into()),
            ("a03".into(), "failed".into()),
            ("c00".into(), "dispatch_unknown".into()),
        ]
    );
    assert_eq!(count(&db, "SELECT count(*) FROM insights_comment_b_unit WHERE stage='comment' AND origin='synthetic' AND state='partial'").await, 1);

    calls.clear();
    tick_with_transport(&db, Some(support::D), |request| {
        emit(request, false, &mut calls)
    })
    .await
    .unwrap();
    let mut sizes: Vec<_> = calls.iter().map(|(_, texts)| texts.len()).collect();
    sizes.sort_unstable();
    assert_eq!(sizes, [2, 3, 10]);
    assert!(calls.iter().all(|(_, texts)| {
        !texts
            .iter()
            .any(|text| [FIRST, WAITING, UNKNOWN].contains(&text.as_str()))
    }));
    assert_eq!(count(&db, "SELECT count(*) FROM insights_comment_b_unit_target WHERE state='accepted' AND result->>'outcome'='no_signal'").await, 35);
    assert_eq!(
        count(&db, "SELECT count(*) FROM linggan_model_invocation").await,
        invocations
    );
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM insights_comment_b_unit_target WHERE invocation_ref IS NOT NULL"
        )
        .await,
        0
    );
    assert_eq!(
        tick_with_transport(&db, Some(support::D), |_| panic!(
            "settled, unknown and waiting targets are never sent again"
        ))
        .await
        .unwrap(),
        0
    );
}

async fn opt_in(db: &Database) {
    let actor: Uuid = sqlx::query_scalar(
        "INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
         VALUES(gen_random_uuid(),'p12-channel-b@example.invalid','合成管理员','admin','active','fixture',scope_001_now())
         RETURNING member_ref",
    ).fetch_one(db.pool()).await.unwrap();
    assert!(matches!(
        record_policy(
            db,
            &PolicyCommand {
                event_key: "p12-channel-b-replay".into(),
                domain_ref: support::D,
                actor_ref: actor,
                previous_policy_ref: None,
                purpose: "operating".into(),
                read_enabled: true,
                dispatch_enabled: false,
                reason: "隔离模拟回包".into(),
            }
        )
        .await
        .unwrap(),
        WriteOutcome::Accepted(_)
    ));
    sqlx::query("INSERT INTO insights_research_enabled_scope(domain_ref,policy_revision,enabled) VALUES($1,1,true)")
        .bind(support::D).execute(db.pool()).await.unwrap();
}

async fn comment(db: &Database, note: &str, key: &str, text: &str, speaker: Option<&str>) {
    support::comments::comment_with_author(db, note, key, text, speaker, WHEN).await;
}

async fn count(db: &Database, query: &'static str) -> i64 {
    sqlx::query_scalar(query)
        .fetch_one(db.pool())
        .await
        .unwrap()
}

async fn pending_sizes(db: &Database, note: &str) -> Vec<i64> {
    sqlx::query_scalar(
        "SELECT count(*) AS size
         FROM insights_comment_b_unit u JOIN insights_comment_b_unit_target t USING(unit_ref)
         JOIN linggan_material_content w ON w.public_ref=u.work_ref
         WHERE u.origin='pending' AND u.stage='comment' AND u.state='planned' AND w.content_external_id=$1
         GROUP BY u.unit_ref ORDER BY size",
    ).bind(note).fetch_all(db.pool()).await.unwrap()
}

async fn target_states(db: &Database, keys: &[&str]) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT n.target_key,t.state FROM insights_comment_b_unit_target t
         JOIN insights_comment_b_unit u USING(unit_ref) JOIN insights_research_need n USING(need_ref)
         WHERE u.origin='synthetic' AND u.stage='comment' AND n.target_key=ANY($1)
         ORDER BY n.target_key",
    ).bind(keys).fetch_all(db.pool()).await.unwrap()
}

fn emit(request: &Request, first: bool, calls: &mut Vec<(Stage, Vec<String>)>) -> Reply {
    assert!(request.system.contains("只用本次实际提供的许可材料"));
    let payload = &request.payload;
    let output = match request.stage {
        Stage::Comment => {
            assert!(
                request
                    .instruction
                    .contains("当前 target 的 researchText 是唯一证据")
            );
            assert_eq!(payload["workContext"], Value::Null);
            assert_eq!(payload["catalog"], json!([]));
            let targets = payload["targets"].as_array().unwrap();
            let texts: Vec<_> = targets
                .iter()
                .map(|t| t["researchText"].as_str().unwrap().to_string())
                .collect();
            calls.push((request.stage, texts.clone()));
            if first && texts.iter().any(|text| text.starts_with(CUT)) {
                assert!(texts.iter().all(|text| text.starts_with(CUT)));
                return Reply::Truncated;
            }
            if texts.iter().any(|text| text == UNKNOWN) {
                assert_eq!(texts, [UNKNOWN]);
                return Reply::DispatchUnknown;
            }
            let rows: Vec<_> = targets.iter().filter_map(|target| {
                let key = &target["targetKey"];
                let text = target["researchText"].as_str().unwrap();
                if first && text == MISSING {
                    return None;
                }
                let (outcome, reason, signals) = match text {
                    WAITING => ("needs_context", Some("还需知道那个步骤说的是什么"), json!([])),
                    FIRST => ("signals", None, json!([{
                        "kind":"experience", "proposition":"这位读者先口述，仍没有写出第一行",
                        "evidence":text, "problem":null
                    }])),
                    INVALID if first => ("signals", None, json!([{
                        "kind":"experience", "proposition":"这位读者先口述还没有写出第一行",
                        "evidence":FIRST, "problem":null
                    }])),
                    _ => ("no_signal", Some("隔离样例不含可核信号"), json!([])),
                };
                Some(json!({"targetKey":key,"outcome":outcome,"reason":reason,"reasonCode":null,"signals":signals}))
            }).collect();
            json!({"contract":"comment-understanding.v1","newProblems":[],"targets":rows})
        }
        Stage::Discovery => {
            assert!(request.instruction.contains("当前步骤不归旧题"));
            assert_eq!(payload.as_object().unwrap().len(), 1);
            let rows = payload["materials"].as_array().unwrap();
            let texts: Vec<_> = rows
                .iter()
                .map(|t| t["originalText"].as_str().unwrap().to_string())
                .collect();
            calls.push((request.stage, texts.clone()));
            assert_eq!(texts, [FIRST]);
            json!({"observations":[{
                "materialKey":rows[0]["materialKey"],"quote":FIRST,
                "task":{"actor":"正在辅导作业的人","situation":"已经口述了思路但写不出第一行",
                    "decision":"先比对口述与第一行要写的内容","nextAction":"记录每句口述对应的第一处书写动作",
                    "answerBoundary":"只观察到没有写出第一行"},
                "editorialUse":"把口述和第一行分栏记录","limits":["没有后续尝试的结果"]
            }]})
        }
    };
    Reply::Output(output.to_string())
}

async fn prepare_replay() -> (Database, i64) {
    let (db, _) = support::setup("p12_channel_b_replay").await;
    advance(&db, None).await.unwrap();
    for note in ["p12-many", "p12-cut", "p12-unknown"] {
        support::work_at(
            &db,
            note,
            "原作题目不会成为独立发现的锚",
            "原作正文",
            1,
            WHEN,
        )
        .await;
    }
    advance(&db, None).await.unwrap();
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM insights_note_semantic_profile WHERE visible"
        )
        .await,
        3
    );
    opt_in(&db).await;

    for (idx, text) in [FIRST, MISSING, WAITING, INVALID].into_iter().enumerate() {
        comment(&db, "p12-many", &format!("a{idx:02}"), text, Some("reader")).await;
    }
    for idx in 4..24 {
        comment(
            &db,
            "p12-many",
            &format!("a{idx:02}"),
            &format!("第{idx}条独立发言"),
            None,
        )
        .await;
    }
    comment(
        &db,
        "p12-many",
        "creator",
        "这是原作作者的补充",
        Some("synthetic-creator"),
    )
    .await;
    comment(&db, "p12-many", "root-waiting", "我也是", Some("reader")).await;
    for idx in 0..13 {
        comment(
            &db,
            "p12-cut",
            &format!("b{idx:02}"),
            &format!("{CUT}第{idx}条"),
            Some("reader"),
        )
        .await;
    }
    comment(&db, "p12-unknown", "c00", UNKNOWN, Some("reader")).await;
    let invocations = count(&db, "SELECT count(*) FROM linggan_model_invocation").await;
    // An empty P16 allowlist never falls back to all due domain work.
    assert_eq!(
        schedule::tick_profiles(&db, support::D, &[]).await.unwrap(),
        0
    );
    assert_eq!(
        count(&db, "SELECT count(*) FROM insights_research_need").await,
        0
    );
    for _ in 0..4 {
        schedule::tick(&db, Some(support::D)).await.unwrap();
    }
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM linggan_content_understanding_saved_core"
        )
        .await,
        0
    );
    verify_bounded_planning(&db).await;
    assert_eq!(tick(&db, Some(support::D)).await.unwrap(), 0);
    assert_eq!(pending_sizes(&db, "p12-many").await, [4, 20]);
    assert_eq!(pending_sizes(&db, "p12-cut").await, [13]);
    assert_eq!(pending_sizes(&db, "p12-unknown").await, [1]);
    assert_eq!(tick(&db, Some(support::D)).await.unwrap(), 0);
    assert_eq!(pending_sizes(&db, "p12-many").await, [4, 20]);
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM insights_comment_b_unit_target WHERE result IS NOT NULL"
        )
        .await,
        0
    );

    (db, invocations)
}

async fn verify_bounded_planning(db: &Database) {
    let profile: Uuid = sqlx::query_scalar(
        "SELECT profile_ref FROM insights_research_need WHERE target_key='c00' AND lane='B'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    super::tick_profiles(db, support::D, &[profile])
        .await
        .unwrap();
    assert_eq!(pending_sizes(db, "p12-unknown").await, [1]);
    assert!(pending_sizes(db, "p12-many").await.is_empty());
    assert!(pending_sizes(db, "p12-cut").await.is_empty());
}
