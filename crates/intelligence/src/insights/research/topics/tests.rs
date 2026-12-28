use super::*;
use crate::{
    ai_foundation::comment_understanding::comment_fixture as fixture,
    insights::{
        advance,
        research::{
            channel_b::{Reply, tick_with_transport},
            schedule,
            write::{
                self, Dependency, EvidenceCommand, PolicyCommand, Projection, RevisionCommand,
                SourceChange, SourceChangeKind, SourceSpec, WriteOutcome, observation_version,
            },
        },
    },
};
use linggan_storage_postgres::Database;

const AT: &str = "2026-10-01T00:00:00Z";
const DISCUSSION: &str = "p14-discussion";
const METHOD: &str = "挑选同一道题对照口述和落笔";
const SCENE: &str = "孩子有思路但写不下第一行";
const DECISION: &str = "决定先比较哪一步";
const SCOPE: &str = "记录当下的书写情况";

struct Proof {
    viewer: Viewer,
}

struct Work {
    id: Uuid,
    profile: Uuid,
    name: &'static str,
    domain: Uuid,
}

fn accepted(result: WriteOutcome) -> Uuid {
    match result {
        WriteOutcome::Accepted(id) => id,
        other => panic!("expected accepted ledger write, received {other:?}"),
    }
}

impl Proof {
    fn db(&self) -> &Database {
        &self.viewer.db
    }

    async fn setup() -> Self {
        let (db, _) = fixture::setup(&format!("p14_topics_{}", Uuid::new_v4().simple())).await;
        advance(&db, None).await.unwrap();
        let member: Uuid = sqlx::query_scalar(
            "INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
             VALUES(gen_random_uuid(),'topics@example.invalid','隔离管理员','admin','active','fixture',scope_001_now())
             RETURNING member_ref",
        )
        .fetch_one(db.pool()).await.unwrap();
        let viewer = Viewer::new(db, member, None).await.unwrap();
        let proof = Self { viewer };
        proof.policy(fixture::D).await;
        proof
    }

    async fn policy(&self, domain: Uuid) {
        accepted(
            write::record_policy(
                self.db(),
                &PolicyCommand {
                    event_key: format!("topic-policy:{domain}"),
                    domain_ref: domain,
                    actor_ref: self.viewer.member,
                    previous_policy_ref: None,
                    purpose: "operating".into(),
                    read_enabled: true,
                    dispatch_enabled: false,
                    reason: "合成归题".into(),
                },
            )
            .await
            .unwrap(),
        );
        sqlx::query(
            "INSERT INTO insights_research_enabled_scope(domain_ref,policy_revision,enabled)
             VALUES($1,1,true)",
        )
        .bind(domain)
        .execute(self.db().pool())
        .await
        .unwrap();
    }

    async fn work(&self, name: &'static str, author: &str, total: usize, domain: Uuid) -> Work {
        fixture::fixture::submit_package_at(
            self.db(),
            "content_detail",
            json!({"contentExternalId":name}),
            json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":name},
                "payload":{"title":"合成验证作品","bodyText":"我家当时遇到另一种作业困难。","authorId":author,
                    "likes":504,"collects":37,"comments":total}}),
            AT,
        )
        .await;
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,use_kind,basis_kind,package_ref)
             SELECT gen_random_uuid(),public_ref,$1,'primary','domain_research','legacy_domain_migration',first_package_ref
             FROM linggan_material_content WHERE content_external_id=$2 RETURNING content_public_ref",
        )
        .bind(domain).bind(name).fetch_one(self.db().pool()).await.unwrap();
        advance(self.db(), None).await.unwrap();
        let profile = sqlx::query_scalar(
            "SELECT profile_ref FROM insights_note_semantic_profile WHERE domain_ref=$1 AND subject_ref=$2",
        )
        .bind(domain)
        .bind(id)
        .fetch_one(self.db().pool())
        .await
        .unwrap();
        Work {
            id,
            profile,
            name,
            domain,
        }
    }

    async fn utterance(&self, work: &Work, key: &str, text: &str, reader: Option<&str>) -> Uuid {
        let source =
            fixture::comments::comment_with_author(self.db(), work.name, key, text, reader, AT)
                .await;
        let digest = content_hash(text);
        accepted(
            write::register_evidence(
                self.db(),
                &EvidenceCommand {
                    event_key: format!("topic-source:{key}:{}", work.id),
                    actor_ref: self.viewer.member,
                    semantic_digest: None,
                    occurred_at: None,
                    source: SourceSpec {
                        source_domain_ref: work.domain,
                        content_public_ref: work.id,
                        kind: "comment".into(),
                        stable_key: key.into(),
                        source_ref: source,
                        source_version: observation_version("comment", source, &digest),
                        raw_digest: digest.clone(),
                        locator: json!({"start":0,"end":text.chars().count(),"quote_digest":digest}),
                    },
                },
            )
            .await
            .unwrap(),
        )
    }

    async fn task(&self, work: &Work, evidence: &[Uuid], mut payload: Value) -> WriteOutcome {
        let id = Uuid::new_v4();
        payload["fragment_key"] = json!("task");
        payload["fragments"] = json!([]);
        write::accept_revision(
            self.db(),
            &RevisionCommand {
                event_key: format!("topic-task:{id}"),
                actor_ref: self.viewer.member,
                profile_ref: work.profile,
                object_ref: id,
                kind: "task".into(),
                business_key: format!("reviewed:{id}"),
                previous_revision_ref: None,
                method_version: "insights-r2.1-review.v1".into(),
                schema_version: "insights-task.v1".into(),
                state: "ready".into(),
                reason_code: None,
                payload,
                origin: "reviewed".into(),
                projection: Some(Projection {
                    slot: "task".into(),
                    ordinal: 0,
                }),
                dependencies: evidence
                    .iter()
                    .map(|ref_id| Dependency {
                        fragment_key: "task".into(),
                        group_key: "necessary".into(),
                        evidence_ref: Some(*ref_id),
                        upstream_revision_ref: None,
                        role: "support".into(),
                        use_kind: "fact".into(),
                    })
                    .collect(),
            },
        )
        .await
        .unwrap()
    }

    async fn find(&self, work: &Work) -> (Uuid, Value) {
        let page = list(
            &self.viewer,
            &Search {
                profile_ref: Some(work.profile),
                ..Search::default()
            },
        )
        .await
        .unwrap();
        let item = page["items"][0].clone();
        let id = serde_json::from_value(item["topic_ref"].clone()).unwrap();
        (id, detail(&self.viewer, id).await.unwrap())
    }

    async fn withdraw(&self, work: &Work, evidence: Uuid) {
        let change = write::recheck_source(
            self.db(),
            &SourceChange {
                event_key: format!("topic-withdraw:{evidence}"),
                actor_ref: self.viewer.member,
                domain_ref: work.domain,
                content_public_ref: work.id,
                stable_key: None,
                evidence_ref: Some(evidence),
                source_version: None,
                kind: SourceChangeKind::Withdraw,
            },
        )
        .await
        .unwrap();
        assert!(change.error.is_none(), "{change:?}");
    }
}

fn task(action: &str) -> Value {
    json!({
        "reader":"家长","scene":SCENE,"decision":DECISION,"answer_scope":SCOPE,
        "origin":"independent","disposition":"propose","next_action":action,
    })
}

async fn review_captured(proof: &Proof) {
    advance(proof.db(), None).await.unwrap();
    for _ in 0..5 {
        schedule::tick(proof.db(), Some(fixture::D)).await.unwrap();
    }
    for _ in 0..6 {
        let reviewed = tick_with_transport(proof.db(), Some(fixture::D), |request| {
        let packet = &request.payload;
        let result = if request.stage.key() == "comment" {
            let targets = packet["targets"].as_array().unwrap().iter().map(|target| json!({
                "targetKey":target["targetKey"],"outcome":"signals","reason":null,"reasonCode":null,
                "signals":[{"kind":"experience","proposition":target["researchText"],"evidence":target["researchText"],"problem":null}]
            })).collect::<Vec<_>>();
            json!({"contract":"comment-understanding.v1","newProblems":[],"targets":targets})
        } else {
            let observations = packet["materials"].as_array().unwrap().iter().filter_map(|material| {
                let original = material["originalText"].as_str().unwrap();
                original.starts_with("我家这一道题").then(|| json!({
                    "materialKey":material["materialKey"],"quote":original,
                    "task":{"actor":"家长","situation":SCENE,"decision":DECISION,
                            "nextAction":METHOD,"answerBoundary":SCOPE},
                    "editorialUse":METHOD,"limits":["当时的书写情况"]
                }))
            }).collect::<Vec<_>>();
            json!({"observations":observations})
        };
        Reply::Output(result.to_string())
    }).await.unwrap();
        if reviewed == 0 {
            return;
        }
    }
    panic!("fixture comment replay did not reach the end of its queue");
}

async fn capture(proof: &Proof, range: std::ops::Range<usize>) {
    for i in range {
        let text = if i < 5 {
            format!("我家这一道题第{i}次有思路，可是落笔写不出第一行")
        } else {
            format!("我家第{i}次尝试完成周末作业，孩子写了几行")
        };
        fixture::comments::comment_with_author(
            proof.db(),
            DISCUSSION,
            &format!("review-{i}"),
            &text,
            Some(&format!("reader-{i}")),
            AT,
        )
        .await;
    }
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL with PGVector"]
async fn p12_tasks_promote_on_verified_100_and_demote_at_99_with_same_identity() {
    let proof = Proof::setup().await;
    let work = proof
        .work(DISCUSSION, "topic-author", 303, fixture::D)
        .await;
    capture(&proof, 0..18).await;
    review_captured(&proof).await;
    let (topic, early) = proof.find(&work).await;
    assert_eq!(early["status"], "candidate");
    assert_eq!(early["paths"][1]["verified_comments"], 18);
    assert_eq!(early["paths"][1]["statements"], 5);

    capture(&proof, 18..99).await;
    review_captured(&proof).await;
    let at_99 = detail(&proof.viewer, topic).await.unwrap();
    assert_eq!(at_99["paths"][1]["verified_comments"], 99);
    assert_eq!(at_99["status"], "candidate");
    capture(&proof, 99..100).await;
    review_captured(&proof).await;
    let at_100 = detail(&proof.viewer, topic).await.unwrap();
    assert_eq!(at_100["paths"][1]["verified_comments"], 100);
    assert_eq!(at_100["status"], "formal");
    sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason)
                 VALUES($1,'review-99','隔离撤证')")
        .bind(work.id).execute(proof.db().pool()).await.unwrap();
    let back = detail(&proof.viewer, topic).await.unwrap();
    assert_eq!(back["paths"][1]["verified_comments"], 99);
    assert_eq!(back["status"], "candidate");
    assert_eq!(at_100["topic_ref"], back["topic_ref"]);
    assert_ne!(at_100["revision"], back["revision"]);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM linggan_model_invocation")
            .fetch_one(proof.db().pool())
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL with PGVector"]
async fn exact_frames_compare_angles_and_count_only_same_domain_independent_support() {
    let mut proof = Proof::setup().await;
    let external: Uuid = sqlx::query_scalar(
        "INSERT INTO observation_domain(domain_ref,name,status) VALUES(gen_random_uuid(),'隔离的参考领域','active') RETURNING domain_ref",
    )
    .fetch_one(proof.db().pool())
    .await
    .unwrap();
    proof.policy(external).await;
    proof.viewer = Viewer::new(proof.db().clone(), proof.viewer.member, None)
        .await
        .unwrap();

    let first = proof.work("first-topic", "author-a", 50, fixture::D).await;
    let same = proof.work("same-topic", "author-a", 50, fixture::D).await;
    let distinct = proof
        .work("distinct-topic", "author-b", 50, fixture::D)
        .await;
    let outside = proof.work("outside-topic", "author-c", 50, external).await;
    let original = proof
        .utterance(&first, "a", "我家先口头说，然后记录第一行", Some("r-a"))
        .await;
    let repeated = proof
        .utterance(&same, "b", "我家先口头说，然后记录第一行", Some("r-a"))
        .await;
    let indirect = proof
        .utterance(&same, "c", "我家最后停留在抄题这一步", Some("r-b"))
        .await;
    let cross_domain = proof
        .utterance(&outside, "d", "我家到第二行后停下来了", Some("r-c"))
        .await;
    accepted(proof.task(&first, &[original], task(METHOD)).await);
    accepted(
        proof
            .task(&same, &[repeated, indirect], task("把抄题耗时另作记录"))
            .await,
    );
    accepted(proof.task(&outside, &[cross_domain], task(METHOD)).await);
    let (topic, multi) = proof.find(&first).await;
    assert_eq!(multi["status"], "candidate");
    assert_eq!(multi["paths"][0]["works"], 2);
    assert_eq!(multi["paths"][0]["authors"], 1);
    assert_eq!(multi["paths"][0]["statements"], 2);
    assert_eq!(multi["angles"][1]["disposition"], "add_angle");
    assert!(
        multi["evidence"]
            .as_array()
            .unwrap()
            .iter()
            .all(|evidence| evidence["evidence_ref"] != json!(cross_domain))
    );
    assert_ne!(topic, proof.find(&outside).await.0);
    assert_eq!(
        proof.task(&distinct, &[cross_domain], task(METHOD)).await,
        WriteOutcome::Rejected("dependency_unavailable")
    );

    let author_b = proof
        .utterance(&distinct, "e", "我家记录的是落笔前的时间", Some("r-d"))
        .await;
    accepted(proof.task(&distinct, &[author_b], task(METHOD)).await);
    let formal = detail(&proof.viewer, topic).await.unwrap();
    assert_eq!(formal["status"], "formal");
    assert_eq!(formal["paths"][0]["statements"], 3);
    assert_eq!(formal["angles"][2]["disposition"], "attach");
    assert_repeated_text_requires_review(&proof, &distinct, topic).await;
    assert_hold_keeps_other_tasks_available(&proof, &distinct).await;
    proof.withdraw(&distinct, author_b).await;
    let demoted = detail(&proof.viewer, topic).await.unwrap();
    assert_eq!(demoted["status"], "candidate");
    assert_eq!(demoted["paths"][0]["statements"], 2);
    assert!(
        demoted["evidence"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["evidence_ref"] != json!(author_b))
    );
    assert_archive_requires_new_evidence(&proof, &first, &distinct, topic, original).await;
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL with PGVector"]
async fn owner_confirms_a_current_p12_quote_once_and_its_withdrawal_removes_topic() {
    let proof = Proof::setup().await;
    let work = proof.work(DISCUSSION, "topic-author", 22, fixture::D).await;
    capture(&proof, 5..6).await;
    review_captured(&proof).await;
    let profile = super::super::materials::Search {
        profile_ref: Some(work.profile),
        ..Default::default()
    };
    let materials = super::super::materials::list(&proof.viewer, &profile)
        .await
        .unwrap();
    let material = &materials["items"][0];
    let id = serde_json::from_value(material["material_ref"].clone()).unwrap();
    let evidence = serde_json::from_value(material["quotes"][0]["evidence_ref"].clone()).unwrap();
    let revision = serde_json::from_value(material["revision_ref"].clone()).unwrap();
    let mut confirm_task = Confirm {
        revision_ref: revision,
        evidence_ref: evidence,
        reader: "周末陪孩子写作业的家长".into(),
        scene: "开始后只写了几行".into(),
        decision: "先记录这次实际写了多少".into(),
        answer_scope: "只保留当时记录，等待后续观察".into(),
        reason: "已有发言能核对作业进度。".into(),
    };
    let visible_before = list(&proof.viewer, &Search::default()).await.unwrap();
    assert_eq!(visible_before["items"], json!([]));

    let member: Uuid = sqlx::query_scalar(
        "INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
         VALUES(gen_random_uuid(),'topics-member@example.invalid','隔离普通成员','operator','active','fixture',scope_001_now())
         RETURNING member_ref",
    )
    .fetch_one(proof.db().pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_cli_research(grant_ref,member_ref,domain_ref,granted_by) VALUES(gen_random_uuid(),$1,$2,$3)")
        .bind(member)
        .bind(work.domain)
        .bind(proof.viewer.member)
        .execute(proof.db().pool())
        .await
        .unwrap();
    let member_view = Viewer::new(proof.db().clone(), member, None).await.unwrap();
    assert!(matches!(
        confirm(&member_view, id, &confirm_task).await,
        Err(ReadError::NotVisible)
    ));

    confirm_task.evidence_ref = Uuid::new_v4();
    assert!(matches!(
        confirm(&proof.viewer, id, &confirm_task).await,
        Err(ReadError::Invalid)
    ));
    confirm_task.evidence_ref = evidence;
    confirm_task.revision_ref = Uuid::new_v4();
    assert!(matches!(
        confirm(&proof.viewer, id, &confirm_task).await,
        Err(ReadError::VersionChanged)
    ));
    confirm_task.revision_ref = revision;
    let response = confirm(&proof.viewer, id, &confirm_task).await.unwrap();
    assert_eq!(
        confirm(&proof.viewer, id, &confirm_task).await.unwrap(),
        response
    );
    let topic: Uuid = serde_json::from_value(response["topic_ref"].clone()).unwrap();
    let state = detail(&proof.viewer, topic).await.unwrap();
    assert_eq!(state["angles"].as_array().unwrap().len(), 1);
    assert_eq!(state["paths"][0]["statements"], 1);
    assert_eq!(state["status"], "candidate");
    assert_eq!(state["evidence"][0]["evidence_ref"], json!(evidence));
    let (counter_material, counter_version) =
        create_counter_material(&proof, &work, evidence, &material["quotes"][0]["quote"]).await;
    confirm_task.revision_ref = counter_version;
    assert!(matches!(
        confirm(&proof.viewer, counter_material, &confirm_task).await,
        Err(ReadError::Invalid)
    ));
    confirm_task.revision_ref = revision;
    proof.withdraw(&work, evidence).await;
    assert!(matches!(
        detail(&proof.viewer, topic).await,
        Err(ReadError::NotVisible)
    ));
    assert!(matches!(
        confirm(&proof.viewer, id, &confirm_task).await,
        Err(ReadError::NotVisible)
    ));
}

async fn assert_repeated_text_requires_review(proof: &Proof, distinct: &Work, topic: Uuid) {
    let copied = proof
        .utterance(
            distinct,
            "duplicate",
            "我家先口头说，然后记录第一行",
            Some("r-other"),
        )
        .await;
    accepted(proof.task(distinct, &[copied], task(METHOD)).await);
    let disputed = detail(&proof.viewer, topic).await.unwrap();
    assert_eq!(disputed["status"], "candidate");
    assert_eq!(disputed["paths"][0]["statements"], 2);
    assert!(
        disputed["paths"][0]["gaps"]
            .as_array()
            .unwrap()
            .contains(&json!("duplicate_text_needs_review"))
    );
    proof.withdraw(distinct, copied).await;
    assert_eq!(
        detail(&proof.viewer, topic).await.unwrap()["status"],
        "formal"
    );
}

async fn assert_hold_keeps_other_tasks_available(proof: &Proof, distinct: &Work) {
    let hold_source = proof
        .utterance(distinct, "f", "我家有一次还遇到了另一个问题", None)
        .await;
    let mut held = task("寻找长时的同类记录");
    held["disposition"] = json!("hold");
    held["decision"] = json!("判断长期成绩会不会提高");
    held["reason"] = json!("只有当时的发言，缺少长时记录。");
    held["next_check"] = json!("找到跨学期作业后再看。");
    accepted(proof.task(distinct, &[hold_source], held).await);
    let items = list(
        &proof.viewer,
        &Search {
            profile_ref: Some(distinct.profile),
            ..Search::default()
        },
    )
    .await
    .unwrap();
    assert!(
        items["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["decision"] == "判断长期成绩会不会提高"
                && item["status"] == "candidate")
    );
}

async fn assert_archive_requires_new_evidence(
    proof: &Proof,
    first: &Work,
    distinct: &Work,
    topic: Uuid,
    original: Uuid,
) {
    let mut archived = task(METHOD);
    archived["lifecycle"] = json!("archived");
    archived["reason"] = json!("合成验收中归档等待更多资料。");
    accepted(proof.task(first, &[original], archived).await);
    assert_eq!(
        detail(&proof.viewer, topic).await.unwrap()["status"],
        "archived"
    );
    accepted(
        proof
            .task(first, &[original], task("重新看同一句旧依据"))
            .await,
    );
    assert_eq!(
        detail(&proof.viewer, topic).await.unwrap()["status"],
        "archived"
    );
    let selection = super::super::composition::get(&proof.viewer, topic)
        .await
        .unwrap();
    assert_eq!(selection["options"], json!([]));
    let restarted = proof
        .utterance(
            distinct,
            "revival",
            "我家后来记录了落笔卡住多久",
            Some("r-new"),
        )
        .await;
    accepted(proof.task(distinct, &[restarted], task(METHOD)).await);
    let revived = detail(&proof.viewer, topic).await.unwrap();
    assert_eq!(revived["topic_ref"], json!(topic));
    assert_eq!(revived["status"], "formal");
}

async fn create_counter_material(
    proof: &Proof,
    work: &Work,
    evidence: Uuid,
    quote: &Value,
) -> (Uuid, Uuid) {
    let counter_material = Uuid::new_v4();
    let counter_version = accepted(
        write::accept_revision(
            proof.db(),
            &RevisionCommand {
                event_key: "topic-counter-material".into(),
                actor_ref: proof.viewer.member,
                profile_ref: work.profile,
                object_ref: counter_material,
                kind: "material".into(),
                business_key: "reader:topic-counter-material".into(),
                previous_revision_ref: None,
                method_version: "insights-reader-review.v1".into(),
                schema_version: "insights-reader-material.v1".into(),
                state: "ready".into(),
                reason_code: None,
                payload: json!({
                    "target_key":"review-5","material_kind":"quote","source_refs":[evidence],
                    "statement":quote,"relation_state":"separate",
                    "segments":[{"fragment_key":"quote","evidence_ref":evidence,"sequence":1}],
                    "fragments":[{"fragment_key":"quote","text":quote,"claim_kind":"source_claim"}]
                }),
                origin: "reviewed".into(),
                projection: None,
                dependencies: ["support", "counter"]
                    .into_iter()
                    .map(|role| Dependency {
                        fragment_key: "quote".into(),
                        group_key: "source".into(),
                        evidence_ref: Some(evidence),
                        upstream_revision_ref: None,
                        role: role.into(),
                        use_kind: "quote".into(),
                    })
                    .collect(),
            },
        )
        .await
        .unwrap(),
    );
    (counter_material, counter_version)
}

#[path = "tests/session_reuse.rs"]
mod session_reuse;
