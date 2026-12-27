use super::*;
use crate::{
    insights::{
        advance,
        research::{
            channel_b::{Reply, tick_with_transport},
            schedule,
            source::context_version,
            write::{
                Dependency, EvidenceCommand, PolicyCommand, RevisionCommand, SourceChange,
                SourceChangeKind, SourceSpec, WriteOutcome, accept_revision, observation_version,
                recheck_source, record_policy, register_evidence,
            },
        },
    },
    research_text::content_hash,
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::ai_foundation::comment_understanding::comment_fixture as support;

const WHEN: &str = "2026-10-01T00:00:00Z";
const WORK: &str = "p12-reader-materials";
const DIFFERENT_SUBJECTS: &str = "我家孩子数学作业快，语文写不完";
const WRITING: &str = "我家孩子有思路，第一行总写不出";
const RESTRAINT: &str = "我那天忍住了说教，真的很难";

#[test]
fn discovery_admits_individual_decisions_and_locates_original_scalars() {
    let material = [
        DiscoveryTarget {
            key: "a",
            raw: DIFFERENT_SUBJECTS,
            clean_state: "direct",
        },
        DiscoveryTarget {
            key: "b",
            raw: WRITING,
            clean_state: "direct",
        },
        DiscoveryTarget {
            key: "c",
            raw: "等到下一次还是这样",
            clean_state: "needs_context",
        },
        DiscoveryTarget {
            key: "d",
            raw: "哈哈哈",
            clean_state: "direct",
        },
    ];
    let result = accept_discovery(
        &json!({"observations":[{
            "materialKey":"a","quote":WRITING,"task":null,"editorialUse":null,"limits":["跨人引用"]
        }, discovery("a", DIFFERENT_SUBJECTS), discovery("b", WRITING), {
            "materialKey":"c","quote":"等到下一次还是这样",
            "task":null,"editorialUse":null,"limits":["不清楚延续哪一步"]
        }, {
            "materialKey":"d","quote":"哈哈","task":null,"editorialUse":null,"limits":["原串重复"]
        }]}),
        &material,
    )
    .unwrap();
    assert_eq!(
        result.accepted["a"]["observations"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_ne!(
        result.accepted["a"]["observations"][0]["task"]["decision"],
        result.accepted["b"]["observations"][0]["task"]["decision"],
    );
    assert!(result.accepted["c"]["observations"][0]["task"].is_null());
    assert_eq!(result.rejected["d"], "discovery_observation_invalid");
    assert_eq!(
        super::discovery::unique_span("🙂原句", "原句"),
        Some((1, 3))
    );
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL with PGVector"]
async fn reader_assets_publish_two_independent_tasks_and_an_experience_with_unknown_result() {
    let (db, _, _, _) = setup().await;
    for (key, raw) in [
        ("w13-a", DIFFERENT_SUBJECTS),
        ("w13-b", WRITING),
        ("w29", RESTRAINT),
    ] {
        support::comments::comment_with_author(&db, WORK, key, raw, None, WHEN).await;
    }
    for _ in 0..4 {
        schedule::tick(&db, Some(support::D)).await.unwrap();
    }
    tick_with_transport(&db, Some(support::D), |request| {
        let value = if request.stage.key() == "comment" {
            let targets: Vec<_> = request.payload["targets"]
                .as_array()
                .unwrap()
                .iter()
                .map(|target| {
                    json!({
                        "targetKey":target["targetKey"],"outcome":"signals","reason":null,
                        "reasonCode":null,"signals":[{
                            "kind":"experience","proposition":target["researchText"],
                            "evidence":target["researchText"],"problem":null,
                        }],
                    })
                })
                .collect();
            json!({"contract":"comment-understanding.v1","newProblems":[],"targets":targets})
        } else {
            let entries: Vec<_> = request.payload["materials"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|row| row["originalText"] != RESTRAINT)
                .map(|row| {
                    discovery(
                        row["materialKey"].as_str().unwrap(),
                        row["originalText"].as_str().unwrap(),
                    )
                })
                .collect();
            json!({"observations":entries})
        };
        Reply::Output(value.to_string())
    })
    .await
    .unwrap();
    let tasks: Vec<(Value,)> = sqlx::query_as(
        "SELECT payload FROM insights_research_revision WHERE schema_version=$1 ORDER BY payload->>'target_key'",
    ).bind(TASK_SCHEMA).fetch_all(db.pool()).await.unwrap();
    assert_eq!(tasks.len(), 2);
    assert_ne!(tasks[0].0["material_ref"], tasks[1].0["material_ref"]);
    assert_ne!(tasks[0].0["decision"], tasks[1].0["decision"]);
    assert!(
        tasks
            .iter()
            .all(|(task,)| task["comparison"]["state"] == "distinct")
    );
    let materials: Vec<Value> = sqlx::query_scalar(
        "SELECT payload FROM insights_research_revision WHERE schema_version=$1 ORDER BY payload->>'target_key'",
    ).bind(MATERIAL_SCHEMA).fetch_all(db.pool()).await.unwrap();
    assert_eq!(materials.len(), 3);
    assert!(
        materials
            .iter()
            .all(|material| material["speaker_key"].is_null())
    );
    assert_eq!(
        materials[2]["statement"],
        crate::comment_cleaning::clean(RESTRAINT).text
    );
    assert_eq!(materials[2]["fragments"][0]["text"], RESTRAINT);
    assert!(materials[2]["outcome"].is_null());
    assert!(materials[2]["occurred_at"].is_null());
    assert_eq!(materials[2]["segments"].as_array().unwrap().len(), 1);

    let historical: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_model_invocation")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(historical, 0);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM insights_research_brief_item WHERE slot='task'"
        )
        .fetch_one(db.pool())
        .await
        .unwrap(),
        0
    );
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL with PGVector"]
async fn reader_assets_reviewed_turns_require_direct_same_speaker_event_and_retain_a_counterexample()
 {
    let (db, actor, work, profile) = setup().await;
    let root_text = "上周三那次口述，我家先记下第一步";
    let child_text = "补充上周三那一次，最后只写了第一行";
    let counter_text = "我们没有先口述，直接写也能开始";
    let [root, child, anonymous, weak, counter] =
        experience_sources(&db, actor, work, root_text, child_text, counter_text).await;
    let speaker = content_hash(&json!([work, "reader"]).to_string());
    let make = |child, include_child_event| {
        let mut dependencies = vec![
            edge("quote", root, "support"),
            edge("follow_up", child, "support"),
            edge("event", root, "support"),
            edge("counter", counter, "support"),
            edge("counter", counter, "counter"),
        ];
        if include_child_event {
            dependencies.push(edge("event", child, "support"));
        }
        let key = Uuid::new_v4();
        RevisionCommand {
            event_key: format!("review-experience:{key}"),
            actor_ref: actor,
            profile_ref: profile,
            object_ref: key,
            kind: "material".into(),
            business_key: format!("reader:{key}"),
            previous_revision_ref: None,
            method_version: "reader-review.v1".into(),
            schema_version: MATERIAL_SCHEMA.into(),
            state: "ready".into(),
            reason_code: None,
            payload: json!({
                "target_key":"review-root","material_kind":"experience",
                "source_refs":[root,child,counter],"statement":"读者补充上周三同一次尝试",
                "speaker_key":speaker,"event_key":"reviewed-wednesday","relation_state":"verified",
                "event_fragment_key":"event","segments":[{
                    "sequence":1,"fragment_key":"quote","evidence_ref":root,"action":"先记下第一步"
                },{
                    "sequence":2,"fragment_key":"follow_up","evidence_ref":child,"outcome":"只写了第一行"
                }],
                "fragments":[fragment("quote",root_text),fragment("follow_up",child_text),
                    fragment("event","两次发言均指向上周三那一次尝试"),fragment("counter",counter_text)],
            }),
            origin: "reviewed".into(),
            projection: None,
            dependencies,
        }
    };
    assert_eq!(
        accept_revision(&db, &make(anonymous, true)).await.unwrap(),
        WriteOutcome::Rejected("speaker_unverified")
    );
    assert_eq!(
        accept_revision(&db, &make(child, false)).await.unwrap(),
        WriteOutcome::Rejected("event_evidence_unverified")
    );
    assert_eq!(
        accept_revision(&db, &make(weak, true)).await.unwrap(),
        WriteOutcome::Rejected("event_sequence_unverified")
    );
    let command = make(child, true);
    let WriteOutcome::Accepted(revision) = accept_revision(&db, &command).await.unwrap() else {
        panic!("verified direct experience should be published");
    };
    let state = recheck_source(
        &db,
        &SourceChange {
            event_key: "review-experience-withdraw".into(),
            actor_ref: actor,
            domain_ref: support::D,
            content_public_ref: work,
            stable_key: None,
            evidence_ref: Some(child),
            source_version: None,
            kind: SourceChangeKind::Withdraw,
        },
    )
    .await
    .unwrap();
    assert_eq!(state.superseded, [revision]);
    let retained: Value = sqlx::query_scalar(
        "SELECT payload FROM insights_research_revision WHERE object_ref=$1 ORDER BY revision DESC LIMIT 1",
    ).bind(command.object_ref).fetch_one(db.pool()).await.unwrap();
    assert_eq!(retained["target_key"], "review-root");
    assert_eq!(retained["segments"][0]["action"], "先记下第一步");
    assert_eq!(retained["segments"].as_array().unwrap().len(), 1);
    assert_eq!(retained["relation_state"], "separate");
    let refs = retained["source_refs"].as_array().unwrap();
    assert_eq!(refs.len(), 2);
    assert!(refs.contains(&json!(root)) && refs.contains(&json!(counter)));
    assert!(!retained.to_string().contains(child_text));
}

fn discovery(key: &str, raw: &str) -> Value {
    let (situation, decision, step) = if raw == DIFFERENT_SUBJECTS {
        (
            "不同科目的卡点不同",
            "先比较哪两份近期作业",
            "分别标出第一次卡住的位置",
        )
    } else {
        (
            "已能口述但难以落笔",
            "先对照同一道题的口述和书写",
            "记录第一处写不下来的动作",
        )
    };
    json!({
        "materialKey":key,"quote":raw,
        "task":{"actor":"家长","situation":situation,"decision":decision,
            "nextAction":step,"answerBoundary":"只说明这一户当时的作业情况"},
        "editorialUse":step,"limits":["没有长期成绩追踪"],
    })
}

async fn setup() -> (Database, Uuid, Uuid, Uuid) {
    let (db, _) = support::setup(&format!("p12_assets_{}", Uuid::new_v4().simple())).await;
    advance(&db, None).await.unwrap();
    let work = support::work_at(&db, WORK, "长期成绩的原题", "独立来源验收", 1, WHEN).await;
    advance(&db, None).await.unwrap();
    let actor: Uuid = sqlx::query_scalar(
        "INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
         VALUES(gen_random_uuid(),'reader-assets@example.invalid','隔离管理员','admin','active','fixture',scope_001_now())
         RETURNING member_ref",
    ).fetch_one(db.pool()).await.unwrap();
    let WriteOutcome::Accepted(_) = record_policy(
        &db,
        &PolicyCommand {
            event_key: "reader-assets-proof".into(),
            domain_ref: support::D,
            actor_ref: actor,
            previous_policy_ref: None,
            purpose: "operating".into(),
            read_enabled: true,
            dispatch_enabled: false,
            reason: "隔离样例".into(),
        },
    )
    .await
    .unwrap() else {
        panic!("proof policy should be accepted");
    };
    sqlx::query("INSERT INTO insights_research_enabled_scope(domain_ref,policy_revision,enabled) VALUES($1,1,true)")
        .bind(support::D).execute(db.pool()).await.unwrap();
    let profile = sqlx::query_scalar("SELECT profile_ref FROM insights_note_semantic_profile WHERE domain_ref=$1 AND subject_ref=$2")
        .bind(support::D).bind(work).fetch_one(db.pool()).await.unwrap();
    (db, actor, work, profile)
}

async fn reply(
    db: &Database,
    key: &str,
    text: &str,
    author: Option<&str>,
    confirmed: bool,
) -> Uuid {
    let mut payload = json!({
        "commentId":key,"noteId":WORK,"text":text,
        "rootCommentId":"review-root","replyToCommentId":"review-root",
    });
    if confirmed {
        payload["replyTargetSource"] = json!("platform_comment_id");
    }
    if let Some(author) = author {
        payload["authorId"] = json!(author);
    }
    let package = support::fixture::submit_package_at(db,"replies",json!({"contentExternalId":WORK}),json!({
        "kind":"reply","sourceObject":{"platform":"xhs","type":"content","externalId":WORK},"payload":payload,
    }),WHEN).await;
    sqlx::query_scalar("SELECT material_ref FROM linggan_material_comment WHERE package_ref=$1")
        .bind(package)
        .fetch_one(db.pool())
        .await
        .unwrap()
}

async fn evidence(
    db: &Database,
    actor: Uuid,
    work: Uuid,
    (key, source, raw): (&str, Uuid, &str),
    context: Option<&str>,
) -> Uuid {
    let digest = content_hash(raw);
    let WriteOutcome::Accepted(id) = register_evidence(db, &EvidenceCommand {
        event_key:format!("reader-evidence:{key}"),actor_ref:actor,occurred_at:None,semantic_digest:None,
        source:SourceSpec {
            source_domain_ref:support::D,content_public_ref:work,kind:"comment".into(),
            stable_key:key.into(),source_ref:source,source_version:observation_version("comment",source,&digest),
            raw_digest:digest.clone(),locator:json!({
                "start":0,"end":raw.chars().count(),"quote_digest":digest,"context_version":context,
            }),
        },
    }).await.unwrap() else { panic!("source should verify: {key}"); };
    id
}

fn fragment(key: &str, text: &str) -> Value {
    json!({"fragment_key":key,"text":text,"claim_kind":"reader_report"})
}

fn edge(key: &str, evidence: Uuid, role: &str) -> Dependency {
    Dependency {
        fragment_key: key.into(),
        group_key: "joint".into(),
        evidence_ref: Some(evidence),
        upstream_revision_ref: None,
        role: role.into(),
        use_kind: "quote".into(),
    }
}

async fn experience_sources(
    db: &Database,
    actor: Uuid,
    work: Uuid,
    root_text: &str,
    child_text: &str,
    counter_text: &str,
) -> [Uuid; 5] {
    let root = support::comments::comment_with_author(
        db,
        WORK,
        "review-root",
        root_text,
        Some("reader"),
        WHEN,
    )
    .await;
    let child = reply(db, "review-child", child_text, Some("reader"), true).await;
    let anonymous = reply(db, "anonymous", child_text, None, true).await;
    let weak = reply(db, "weak-link", "我家另外练习过乘法", Some("reader"), false).await;
    let counter = support::comments::comment_with_author(
        db,
        WORK,
        "counter",
        counter_text,
        Some("other-household"),
        WHEN,
    )
    .await;
    let parent = context_version("review-root", root_text, "reader");
    let root = evidence(db, actor, work, ("review-root", root, root_text), None).await;
    let child = evidence(
        db,
        actor,
        work,
        ("review-child", child, child_text),
        Some(&parent),
    )
    .await;
    let anonymous = evidence(
        db,
        actor,
        work,
        ("anonymous", anonymous, child_text),
        Some(&parent),
    )
    .await;
    let counter = evidence(db, actor, work, ("counter", counter, counter_text), None).await;
    let weak = evidence(
        db,
        actor,
        work,
        ("weak-link", weak, "我家另外练习过乘法"),
        None,
    )
    .await;

    [root, child, anonymous, weak, counter]
}
