use super::*;
use crate::{
    insights::{
        advance,
        discovery::Viewer,
        research::{
            channel_b::{Reply, Request, tick_with_transport},
            materials::{self, Search},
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
    let (db, actor, work, profile) = setup_with_original("", "").await;
    let no_original: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS(SELECT FROM linggan_material_content_detail WHERE content_public_ref=$1
            AND (nullif(btrim(title),'') IS NOT NULL OR nullif(btrim(body_text),'') IS NOT NULL))",
    )
    .bind(work)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert!(no_original);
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
    tick_with_transport(&db, Some(support::D), independent_material_reply)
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

    let viewer = Viewer::new(db.clone(), actor, None).await.unwrap();
    for (quote, decision) in [
        (DIFFERENT_SUBJECTS, "先比较哪两份近期作业"),
        (WRITING, "先对照同一道题的口述和书写"),
    ] {
        let result = self::materials::list(
            &viewer,
            &Search {
                profile_ref: Some(profile),
                q: Some(quote.into()),
                ..Search::default()
            },
        )
        .await
        .unwrap();
        let item = &result["items"][0];
        assert!(
            item["quotes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["quote"] == quote)
        );
        let usage = item["uses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["decision"] == decision)
            .unwrap();
        assert_eq!(usage["on_hold"], false);
        assert_eq!(
            usage["evidence"],
            json!([{"evidence_ref":item["quotes"][0]["evidence_ref"],"role":"support"}])
        );
    }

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

fn independent_material_reply(request: &Request) -> Reply {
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

#[tokio::test]
#[ignore = "requires isolated PostgreSQL with PGVector"]
async fn reviewed_three_turns_keep_the_interposed_question_as_context() {
    let (db, actor, work, profile) = setup().await;
    let [root, second, question, third, adult, orphan] = three_turn_sources(&db, actor, work).await;
    let key = Uuid::new_v4();
    let mut context = edge("event", question, "context");
    context.use_kind = "context".into();
    let mut command = RevisionCommand {
        event_key: "reviewed-three-turns".into(),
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
            "target_key":"review-root","material_kind":"experience","source_refs":[root,second,third],
            "statement":"这位家长补充了孩子上周三的作答过程","participants":["这位家长的孩子"],
            "speaker_key":content_hash(&json!([work,"reader"]).to_string()),"event_key":"reviewed-wednesday",
            "relation_state":"verified","event_fragment_key":"event",
            "segments":[
                {"sequence":1,"fragment_key":"quote","evidence_ref":root,"participants":"这位家长的孩子"},
                {"sequence":2,"fragment_key":"step","evidence_ref":second,"participants":"这位家长的孩子"},
                {"sequence":3,"fragment_key":"end","evidence_ref":third,"participants":"这位家长的孩子"}
            ],
            "fragments":[fragment("quote",TURN_ROOT),fragment("step",TURN_SECOND),
                         fragment("end",TURN_THIRD),fragment("event","上周三同一份作业按顺序展开")],
        }),
        origin: "reviewed".into(),
        projection: None,
        dependencies: vec![
            edge("quote", root, "support"),
            edge("step", second, "support"),
            edge("end", third, "support"),
            edge("event", root, "support"),
            edge("event", second, "support"),
            edge("event", third, "support"),
        ],
    };
    assert_eq!(
        accept_revision(&db, &command).await.unwrap(),
        WriteOutcome::Rejected("event_sequence_unverified")
    );
    command.dependencies.push(context);

    let replace_last = |command: &mut RevisionCommand, old, new, quote| {
        command.payload["source_refs"][2] = json!(new);
        command.payload["segments"][2]["evidence_ref"] = json!(new);
        command.payload["fragments"][2]["text"] = json!(quote);
        for edge in &mut command.dependencies {
            if edge.evidence_ref == Some(old) {
                edge.evidence_ref = Some(new);
            }
        }
    };
    command.event_key = "reviewed-missing-parent".into();
    replace_last(&mut command, third, orphan, TURN_ORPHAN);
    assert_eq!(
        accept_revision(&db, &command).await.unwrap(),
        WriteOutcome::Rejected("event_sequence_unverified")
    );

    // The reviewer has identified the reported actor independently of speaker
    // identity. A parent's account of their own actions cannot join the child's.
    command.event_key = "reviewed-mixed-adult-and-child".into();
    replace_last(&mut command, orphan, adult, TURN_ADULT);
    command.payload["segments"][2]["participants"] = json!("这位家长本人");
    assert_eq!(
        accept_revision(&db, &command).await.unwrap(),
        WriteOutcome::Rejected("event_participants_unverified")
    );
    command.event_key = "reviewed-missing-participant".into();
    replace_last(&mut command, adult, third, TURN_THIRD);
    command.payload["segments"][2]["participants"] = Value::Null;
    assert_eq!(
        accept_revision(&db, &command).await.unwrap(),
        WriteOutcome::Rejected("event_participants_unverified")
    );

    command.event_key = "reviewed-three-turns-with-question".into();
    command.payload["segments"][2]["participants"] = json!("这位家长的孩子");
    let WriteOutcome::Accepted(revision) = accept_revision(&db, &command).await.unwrap() else {
        panic!("三条同人同一事件引用应通过核对");
    };
    assert_three_turn_projection(&db, &mut command, revision, [root, second, question, third])
        .await;
}

const TURN_ROOT: &str = "上周三做语文作业，我家孩子先口述题意";
const TURN_SECOND: &str = "他那次随后标出了题目里的人名";
const TURN_QUESTION: &str = "我想核对当时的顺序，他写完第一句了吗？";
const TURN_THIRD: &str = "那天孩子最后只写了第一句，然后停了";
const TURN_ADULT: &str = "我当晚批文件时只写了第一句话，然后停了";
const TURN_ORPHAN: &str = "我家孩子晚上做作业先读了三遍题目";

async fn three_turn_sources(db: &Database, actor: Uuid, work: Uuid) -> [Uuid; 6] {
    let root = support::comments::comment_with_author(
        db,
        WORK,
        "review-root",
        TURN_ROOT,
        Some("reader"),
        WHEN,
    )
    .await;
    let second = reply_to(
        db,
        "second",
        TURN_SECOND,
        Some("reader"),
        "review-root",
        true,
    )
    .await;
    let question = reply_to(
        db,
        "question",
        TURN_QUESTION,
        Some("curious-reader"),
        "second",
        true,
    )
    .await;
    let third = reply_to(db, "third", TURN_THIRD, Some("reader"), "question", true).await;
    let adult = reply_to(db, "adult", TURN_ADULT, Some("reader"), "question", true).await;
    let orphan = reply_to(
        db,
        "orphan",
        TURN_ORPHAN,
        Some("reader"),
        "missing-parent",
        true,
    )
    .await;
    let root = evidence(db, actor, work, ("review-root", root, TURN_ROOT), None).await;
    let second = evidence(
        db,
        actor,
        work,
        ("second", second, TURN_SECOND),
        Some(&context_version("review-root", TURN_ROOT, "reader")),
    )
    .await;
    let question = evidence(
        db,
        actor,
        work,
        ("question", question, TURN_QUESTION),
        Some(&context_version("second", TURN_SECOND, "reader")),
    )
    .await;
    let third = evidence(
        db,
        actor,
        work,
        ("third", third, TURN_THIRD),
        Some(&context_version(
            "question",
            TURN_QUESTION,
            "curious-reader",
        )),
    )
    .await;
    let adult = evidence(
        db,
        actor,
        work,
        ("adult", adult, TURN_ADULT),
        Some(&context_version(
            "question",
            TURN_QUESTION,
            "curious-reader",
        )),
    )
    .await;
    // The missing parent leaves the independently understandable comment readable.
    let orphan = evidence(db, actor, work, ("orphan", orphan, TURN_ORPHAN), None).await;
    [root, second, question, third, adult, orphan]
}

async fn assert_three_turn_projection(
    db: &Database,
    command: &mut RevisionCommand,
    revision: Uuid,
    [root, second, question, third]: [Uuid; 4],
) {
    let viewer = Viewer::new(db.clone(), command.actor_ref, None)
        .await
        .unwrap();
    let item = materials::material(&viewer, command.object_ref, revision, None)
        .await
        .unwrap();
    let quotes = item["quotes"].as_array().unwrap();
    assert_eq!(
        quotes
            .iter()
            .map(|quote| quote["quote"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [TURN_ROOT, TURN_SECOND, TURN_THIRD]
    );
    assert!(
        quotes[2]["context"]
            .as_str()
            .unwrap()
            .contains(TURN_QUESTION)
    );
    assert!(
        quotes
            .iter()
            .all(|quote| quote["evidence_ref"] != json!(question))
    );

    command.event_key = "reviewed-show-question-as-context".into();
    command.previous_revision_ref = Some(revision);
    command.payload["source_refs"] = json!([root, second, question, third]);
    let WriteOutcome::Accepted(revision) = accept_revision(db, command).await.unwrap() else {
        panic!("已核的提问可以作为语境原话展示");
    };
    let item = materials::material(&viewer, command.object_ref, revision, None)
        .await
        .unwrap();
    let context_quote = &item["quotes"][2];
    assert_eq!(context_quote["quote"], TURN_QUESTION);
    assert_eq!(context_quote["evidence"]["role"], "context");
    assert!(
        context_quote["context"]
            .as_str()
            .unwrap()
            .contains("补充语境")
    );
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
    setup_with_original("长期成绩的原题", "独立来源验收").await
}

async fn setup_with_original(title: &str, body: &str) -> (Database, Uuid, Uuid, Uuid) {
    let (db, _) = support::setup(&format!("p12_assets_{}", Uuid::new_v4().simple())).await;
    advance(&db, None).await.unwrap();
    let work = support::work_at(&db, WORK, title, body, 1, WHEN).await;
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
    reply_to(db, key, text, author, "review-root", confirmed).await
}

async fn reply_to(
    db: &Database,
    key: &str,
    text: &str,
    author: Option<&str>,
    parent: &str,
    confirmed: bool,
) -> Uuid {
    let mut payload = json!({
        "commentId":key,"noteId":WORK,"text":text,
        "rootCommentId":"review-root","replyToCommentId":parent,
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
