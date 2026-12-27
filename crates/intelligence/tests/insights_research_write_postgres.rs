//! Isolated P10 write proofs on synthetic accepted observations. No worker or model.
#[allow(dead_code)]
#[path = "../../evidence/tests/support/material_fixture.rs"]
mod fixture;

use linggan_intelligence::{
    insights::{
        advance,
        discovery::Viewer,
        research::{read, write::*},
    },
    research_text::content_hash,
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use uuid::Uuid;

const WORK: &str = "00000000000000000000f013";
const TITLE: &str = "两份作业要先看哪一份";
const BODY: &str = "两份作业内容不同，先明确需要比较的问题。";
const COMMENT_A: &str = "语文填空题卡住了，数学第二题写完了。";
const COMMENT_B: &str = "同一道题，孩子能口述答案，写步骤遇到困难。";
const COMMENT_C: &str = "昨晚第一题空着，只完成了第二题。";
const COMMENT_W29: &str = "这次我先忍住说教，只听孩子把话说完。";
const COMMENT_W49: &str = "从托管改成我在家陪着做，孩子写完了两道题。";
const COMMENT_W49_COUNTER: &str = "同一周老师也让孩子先口述答案，再写下来。";

struct Proof {
    db: Database,
    actor: Uuid,
    domain: Uuid,
    work: Uuid,
    profile: Uuid,
}

impl Proof {
    async fn new(schema: &str) -> Self {
        let db = fixture::proof_database(schema).await;
        advance(&db, None).await.unwrap();
        let actor = member(&db, "proof-admin@example.invalid", "admin").await;
        let domain = create_domain(&db, "隔离研究主域").await;
        detail(&db, "2026-10-22T11:00:00Z").await;
        let work = sqlx::query_scalar(
            "SELECT public_ref FROM linggan_material_content WHERE content_external_id=$1",
        )
        .bind(WORK)
        .fetch_one(db.pool())
        .await
        .unwrap();
        grant_usage(&db, work, domain, "primary").await;
        comment(&db, "a", COMMENT_A, "speaker-a").await;
        comment(&db, "b", COMMENT_B, "speaker-b").await;
        advance(&db, None).await.unwrap();
        let profile = profile(&db, domain, work).await;
        Self {
            db,
            actor,
            domain,
            work,
            profile,
        }
    }

    async fn policy(&self, domain: Uuid, purpose: &str, prior: Option<Uuid>) -> Uuid {
        accepted(
            record_policy(
                &self.db,
                &PolicyCommand {
                    event_key: format!("policy:{domain}:{purpose}"),
                    domain_ref: domain,
                    actor_ref: self.actor,
                    previous_policy_ref: prior,
                    purpose: purpose.into(),
                    read_enabled: purpose != "disabled",
                    dispatch_enabled: false,
                    reason: "隔离配置验证".into(),
                },
            )
            .await
            .unwrap(),
        )
    }

    async fn located(&self, domain: Uuid, kind: &str, key: &str, quote: &str) -> EvidenceCommand {
        let reference: Uuid = if kind == "comment" {
            sqlx::query_scalar("SELECT material_ref FROM linggan_material_comment WHERE content_public_ref=$1 AND comment_external_id=$2 ORDER BY observed_at DESC LIMIT 1")
                .bind(self.work).bind(key).fetch_one(self.db.pool()).await.unwrap()
        } else {
            sqlx::query_scalar("SELECT material_ref FROM linggan_material_content_detail WHERE content_public_ref=$1 ORDER BY observed_at DESC LIMIT 1")
                .bind(self.work).fetch_one(self.db.pool()).await.unwrap()
        };
        let digest = content_hash(quote);
        EvidenceCommand {
            event_key: format!("source:{domain}:{kind}:{reference}"),
            actor_ref: self.actor,
            source: SourceSpec {
                source_domain_ref: domain,
                content_public_ref: self.work,
                kind: kind.into(),
                stable_key: key.into(),
                source_ref: reference,
                source_version: observation_version(kind, reference, &digest),
                raw_digest: digest.clone(),
                locator: json!({"start":0,"end":quote.chars().count(),"quote_digest":digest}),
            },
            semantic_digest: None,
            occurred_at: None,
        }
    }

    async fn evidence(&self, kind: &str, key: &str, quote: &str) -> Uuid {
        accepted(
            register_evidence(&self.db, &self.located(self.domain, kind, key, quote).await)
                .await
                .unwrap(),
        )
    }

    fn command(
        &self,
        key: &str,
        kind: &str,
        payload: Value,
        edges: Vec<Dependency>,
    ) -> RevisionCommand {
        RevisionCommand {
            event_key: key.into(),
            actor_ref: self.actor,
            profile_ref: self.profile,
            object_ref: Uuid::new_v4(),
            kind: kind.into(),
            business_key: format!("proof:{key}"),
            previous_revision_ref: None,
            method_version: "r2.1".into(),
            schema_version: "v1".into(),
            state: "ready".into(),
            reason_code: None,
            payload,
            origin: "imported".into(),
            projection: None,
            dependencies: edges,
        }
    }

    fn block(
        &self,
        key: &str,
        slot: &str,
        fragments: Value,
        edges: Vec<Dependency>,
    ) -> RevisionCommand {
        let mut command = self.command(
            key,
            "block",
            json!({"slot":slot,"fragments":fragments}),
            edges,
        );
        command.business_key = format!("{}:{slot}", self.profile);
        command.projection = Some(Projection {
            slot: slot.into(),
            ordinal: 0,
        });
        command
    }

    fn task(
        &self,
        key: &str,
        ordinal: i32,
        origin: &str,
        choice: &str,
        evidence: Uuid,
    ) -> RevisionCommand {
        let mut command = self.command(key, "task", json!({
            "origin":origin,"reader":"家长","scene":"整理作业","decision":choice,
            "answer_scope":"每份作业只比较一个步骤","disposition":if origin=="original"{"hold"}else{"propose"},
            "reason":"没有足够条件预测变化","next_check":"补同一份作业的前后记录","fragments":[]
        }), vec![edge("task", "main", evidence)]);
        command.projection = Some(Projection {
            slot: "task".into(),
            ordinal,
        });
        command
    }

    async fn accept(&self, command: &RevisionCommand) -> Uuid {
        accepted(accept_revision(&self.db, command).await.unwrap())
    }

    async fn current(&self, object: Uuid) -> (Uuid, String, Value) {
        sqlx::query_as(
            "SELECT revision_ref,state,payload FROM insights_research_revision WHERE object_ref=$1 ORDER BY revision DESC LIMIT 1",
        ).bind(object).fetch_one(self.db.pool()).await.unwrap()
    }

    async fn summary(&self) -> Value {
        let viewer = Viewer::new(self.db.clone(), self.actor, None)
            .await
            .unwrap();
        read::brief(&viewer, self.profile, None).await.unwrap()
    }

    async fn withdraw(&self, event: &str, evidence: Uuid) -> SourceChangeOutcome {
        recheck_source(
            &self.db,
            &self.source_change(event, evidence, SourceChangeKind::Withdraw),
        )
        .await
        .unwrap()
    }

    fn source_change(
        &self,
        event_key: &str,
        evidence: Uuid,
        kind: SourceChangeKind,
    ) -> SourceChange {
        SourceChange {
            event_key: event_key.into(),
            actor_ref: self.actor,
            domain_ref: self.domain,
            content_public_ref: self.work,
            evidence_ref: Some(evidence),
            stable_key: None,
            source_version: None,
            kind,
        }
    }
}

fn accepted(outcome: WriteOutcome) -> Uuid {
    let WriteOutcome::Accepted(id) = outcome else {
        panic!("write outcome {outcome:?}")
    };
    id
}

fn fragment(key: &str, text: &str) -> Value {
    json!({"fragment_key":key,"claim_kind":"research_interpretation","text":text})
}

fn edge(fragment: &str, group: &str, evidence: Uuid) -> Dependency {
    Dependency {
        fragment_key: fragment.into(),
        group_key: group.into(),
        evidence_ref: Some(evidence),
        upstream_revision_ref: None,
        role: "support".into(),
        use_kind: "fact".into(),
    }
}

async fn member(db: &Database, email: &str, role: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
         VALUES(gen_random_uuid(),$1,'合成成员',$2,'active','fixture',scope_001_now()) RETURNING member_ref",
    ).bind(email).bind(role).fetch_one(db.pool()).await.unwrap()
}

async fn create_domain(db: &Database, name: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO observation_domain(domain_ref,name,status) VALUES(gen_random_uuid(),$1,'active') RETURNING domain_ref",
    ).bind(name).fetch_one(db.pool()).await.unwrap()
}

async fn profile(db: &Database, domain: Uuid, work: Uuid) -> Uuid {
    sqlx::query_scalar("SELECT profile_ref FROM insights_note_semantic_profile WHERE domain_ref=$1 AND subject_ref=$2 AND visible")
        .bind(domain).bind(work).fetch_one(db.pool()).await.unwrap()
}

async fn detail(db: &Database, time: &str) {
    detail_for(db, WORK, time).await;
}

async fn detail_for(db: &Database, native_id: &str, time: &str) {
    fixture::submit_package_at(db,"content_detail",json!({"contentExternalId":native_id}),
        json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":native_id},
            "payload":{"title":TITLE,"bodyText":BODY,"authorId":"work-author","likes":504,"collects":37,"comments":3}}),
        time).await;
}

async fn comment(db: &Database, id: &str, value: &str, speaker: &str) {
    fixture::submit_package_at(db,"comments",json!({"contentExternalId":WORK}),
        json!({"kind":"comment","sourceObject":{"platform":"xhs","type":"content","externalId":WORK},
            "payload":{"commentId":id,"noteId":WORK,"text":value,"authorId":speaker,"authorName":"同一个昵称"}}),
        "2026-10-22T12:00:00Z").await;
}

async fn grant_usage(db: &Database, work: Uuid, domain: Uuid, role: &str) {
    sqlx::query("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,use_kind,basis_kind,package_ref)
      SELECT gen_random_uuid(),public_ref,$2,$3,'domain_research','legacy_domain_migration',first_package_ref
      FROM linggan_material_content WHERE public_ref=$1")
      .bind(work).bind(domain).bind(role).execute(db.pool()).await.unwrap();
}

async fn assert_shared_fulfillment(t: &Proof, result: Uuid) {
    let mut requests = vec![];
    for email in ["a@example.invalid", "b@example.invalid"] {
        let user = member(&t.db, email, "operator").await;
        sqlx::query("INSERT INTO linggan_cli_research(grant_ref,member_ref,domain_ref,granted_by) VALUES(gen_random_uuid(),$1,$2,$3)")
            .bind(user).bind(t.domain).bind(t.actor).execute(t.db.pool()).await.unwrap();
        let request = sqlx::query_scalar("INSERT INTO insights_research_request(member_ref,profile_ref,evaluation_ref,note)
          SELECT $1,profile_ref,evaluation_ref,'合成登记' FROM insights_note_semantic_profile WHERE profile_ref=$2 RETURNING request_ref")
          .bind(user).bind(t.profile).fetch_one(t.db.pool()).await.unwrap();
        requests.push(request);
        let proof = FulfillmentCommand {
            actor_ref: t.actor,
            request_ref: request,
            component_key: "conclusion".into(),
            revision_ref: result,
            invocation_ref: None,
            basis: "shared".into(),
        };
        assert_eq!(
            link_fulfillment(&t.db, &proof).await.unwrap(),
            WriteOutcome::Accepted(result)
        );
        assert_eq!(
            link_fulfillment(&t.db, &proof).await.unwrap(),
            WriteOutcome::Duplicate(Some(result))
        );
    }
    sqlx::query("UPDATE insights_research_request SET status='cancelled' WHERE request_ref=$1")
        .bind(requests[0])
        .execute(t.db.pool())
        .await
        .unwrap();
    assert_eq!(
        link_fulfillment(
            &t.db,
            &FulfillmentCommand {
                actor_ref: t.actor,
                request_ref: requests[0],
                component_key: "conclusion".into(),
                revision_ref: result,
                invocation_ref: None,
                basis: "shared".into()
            }
        )
        .await
        .unwrap(),
        WriteOutcome::Rejected("request_unavailable")
    );
    let facts: (i64, i64, i64, bool) = sqlx::query_as("SELECT
        (SELECT count(*) FROM insights_research_fulfillment WHERE revision_ref=$1 AND invocation_ref IS NULL),
        (SELECT count(*) FROM insights_research_request WHERE status='pending'),
        (SELECT count(*) FROM linggan_model_invocation),
        NOT EXISTS(SELECT FROM insights_research_policy_revision WHERE dispatch_enabled)")
        .bind(result).fetch_one(t.db.pool()).await.unwrap();
    assert_eq!(facts, (2, 1, 0, true));
}

async fn assert_work_retirement(t: &Proof, reference: Uuid, viewer: &Viewer) {
    let retired_native_id = "00000000000000000000f014";
    detail_for(&t.db, retired_native_id, "2026-10-22T13:00:00Z").await;
    let retired_work = sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE content_external_id=$1",
    )
    .bind(retired_native_id)
    .fetch_one(t.db.pool())
    .await
    .unwrap();
    grant_usage(&t.db, retired_work, reference, "reference").await;
    advance(&t.db, None).await.unwrap();
    let retired = Proof {
        db: t.db.clone(),
        actor: t.actor,
        domain: reference,
        work: retired_work,
        profile: profile(&t.db, reference, retired_work).await,
    };
    let title = retired.evidence("title", "title", TITLE).await;
    let mut active = retired.block(
        "retirement-expression",
        "expression",
        json!([fragment("ref", "先区分两份作业")]),
        vec![edge("ref", "source", title)],
    );
    active.dependencies[0].role = "expression".into();
    active.dependencies[0].use_kind = "expression".into();
    retired.accept(&active).await;
    let before = retired.summary().await;
    let before_revision = before["brief_revision"].as_str().unwrap();
    read::evidence(viewer, retired.profile, title, before_revision)
        .await
        .unwrap();
    let target: Uuid = sqlx::query_scalar("INSERT INTO collection_observation_target(target_ref,platform,target_kind,identity_key,source)
         VALUES(gen_random_uuid(),'xhs','creator','work-author','manual') RETURNING target_ref")
        .fetch_one(t.db.pool()).await.unwrap();
    sqlx::query("INSERT INTO collection_material_retirement(retirement_ref,target_ref,content_public_ref,reason_code,decided_by)
         VALUES(gen_random_uuid(),$1,$2,'page_gone','person')")
        .bind(target).bind(retired_work).execute(t.db.pool()).await.unwrap();
    let body = retired.located(reference, "body", "body", BODY).await;
    assert_eq!(
        register_evidence(&t.db, &body).await.unwrap(),
        WriteOutcome::Rejected("source_unavailable")
    );
    assert!(matches!(
        read::brief(viewer, retired.profile, None).await,
        Err(read::ReadError::NotVisible)
    ));
    assert!(matches!(
        read::evidence(viewer, retired.profile, title, before_revision).await,
        Err(read::ReadError::NotVisible)
    ));
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL (T04,T05,T11,T12,T18)"]
async fn domain_purpose_and_member_fulfillment_are_independent() {
    let t = Proof::new("research_write_policy").await;
    assert_eq!(t.summary().await["availability"], "disabled");
    let mut body = t.located(t.domain, "body", "body", BODY).await;
    body.event_key = "source-before-policy".into();
    assert_eq!(
        register_evidence(&t.db, &body).await.unwrap(),
        WriteOutcome::Rejected("source_unavailable")
    );
    let operating = t.policy(t.domain, "operating", None).await;
    let forbidden_dispatch = PolicyCommand {
        event_key: "policy-dispatch-forbidden".into(),
        domain_ref: t.domain,
        actor_ref: t.actor,
        previous_policy_ref: Some(operating),
        purpose: "operating".into(),
        read_enabled: true,
        dispatch_enabled: true,
        reason: "隔离派发拒绝验证".into(),
    };
    assert_eq!(
        record_policy(&t.db, &forbidden_dispatch).await.unwrap(),
        WriteOutcome::Rejected("invalid_policy")
    );
    let body = t.evidence("body", "body", BODY).await;
    let reference = create_domain(&t.db, "参照表达域").await;
    grant_usage(&t.db, t.work, reference, "reference").await;
    t.policy(reference, "expression", None).await;
    advance(&t.db, None).await.unwrap();
    let ref_profile = profile(&t.db, reference, t.work).await;
    assert_ne!(t.profile, ref_profile);
    let external = accepted(
        register_evidence(&t.db, &t.located(reference, "body", "body", BODY).await)
            .await
            .unwrap(),
    );
    let mut expression = t.block(
        "source-expression",
        "expression",
        json!([fragment("x", "先交代比较对象")]),
        vec![edge("x", "express", external)],
    );
    expression.profile_ref = ref_profile;
    expression.business_key = format!("{ref_profile}:expression");
    expression.dependencies[0].role = "expression".into();
    expression.dependencies[0].use_kind = "expression".into();
    let expression_ref = t.accept(&expression).await;
    let wrong = t.block(
        "wrong-domain",
        "conclusion",
        json!([fragment("x", "错域经营需求")]),
        vec![edge("x", "same", external)],
    );
    assert_eq!(
        accept_revision(&t.db, &wrong).await.unwrap(),
        WriteOutcome::Rejected("dependency_unavailable")
    );
    let right = t.block(
        "right-domain",
        "conclusion",
        json!([fragment("x", "对照实际作业步骤")]),
        vec![edge("x", "same", body)],
    );
    let result = t.accept(&right).await;

    assert_shared_fulfillment(&t, result).await;

    let switched = t.policy(t.domain, "expression", Some(operating)).await;
    assert_eq!(t.current(expression.object_ref).await.0, expression_ref);
    let expression_only = t.summary().await;
    assert_eq!(expression_only["purpose"], "expression");
    assert_eq!(expression_only["blocks"][0]["state"], "not_run");
    assert!(!expression_only.to_string().contains("对照实际作业步骤"));
    t.policy(t.domain, "disabled", Some(switched)).await;
    assert_eq!(t.summary().await["availability"], "disabled");
    sqlx::query("INSERT INTO insights_ownership_history(platform,native_id,publication_ref) VALUES('xhs',$1,gen_random_uuid())")
        .bind(WORK).execute(t.db.pool()).await.unwrap();
    let source = t.located(reference, "title", "title", TITLE).await;
    assert_eq!(
        register_evidence(&t.db, &source).await.unwrap(),
        WriteOutcome::Rejected("source_unavailable")
    );

    let viewer = Viewer::new(t.db.clone(), t.actor, None).await.unwrap();
    assert!(matches!(
        read::brief(&viewer, ref_profile, None).await,
        Err(read::ReadError::NotVisible)
    ));

    assert_work_retirement(&t, reference, &viewer).await;
}

async fn assert_missing_task_evidence(t: &Proof, first: &mut RevisionCommand, first_ref: Uuid) {
    for (sample, key, unsupported) in [
        ("W07", "household", "额外家庭也遇到了同样的问题"),
        ("W19", "image", "照片里已经开始试玩"),
        ("W35", "order", "镜头先拍到第二题，再切到第一题"),
    ] {
        first.event_key = format!("{sample}-missing-source");
        first.payload["fragments"] = json!([fragment(key, unsupported)]);
        first.dependencies.push(edge(key, "extra", Uuid::new_v4()));
        assert_eq!(
            accept_revision(&t.db, first).await.unwrap(),
            WriteOutcome::Rejected("dependency_unavailable"),
            "{sample}"
        );
        first.dependencies.pop();
        assert_eq!(t.current(first.object_ref).await.0, first_ref, "{sample}");
    }
    first.payload["fragments"] = json!([]);
}

async fn assert_material_relationships_require_proof(t: &Proof, a: Uuid, b: Uuid) {
    comment(&t.db, "w29", COMMENT_W29, "speaker-w29").await;
    let w29 = t.evidence("comment", "w29", COMMENT_W29).await;
    let material_payload = json!({"material_kind":"scene","source_refs":[w29],"statement":"先停下说教，听孩子说完",
        "relation_state":"separate","fragments":[fragment("m","克制说教的细节")]});
    let material = t.command(
        "material-only",
        "material",
        material_payload,
        vec![edge("m", "separate", w29)],
    );
    t.accept(&material).await;
    let (_, _, material_payload) = t.current(material.object_ref).await;
    assert!(material_payload.get("outcome").is_none());
    assert!(material.projection.is_none());
    let linked = t.command("false-continuity","material",json!({
        "material_kind":"experience","source_refs":[a,b],"statement":"同一人先后描述同一件事",
        "relation_state":"verified","event_key":"asserted-event","fragments":[fragment("m","未核对的连续情节")]
    }),vec![edge("m","joint",a),edge("m","joint",b)]);
    assert_eq!(
        accept_revision(&t.db, &linked).await.unwrap(),
        WriteOutcome::Rejected("relation_unverified")
    );
}

async fn assert_same_speaker_still_requires_event_proof(t: &Proof, a: Uuid) -> Uuid {
    comment(&t.db, "c", COMMENT_C, "speaker-a").await;
    let extra = t.evidence("comment", "c", COMMENT_C).await;
    let separate = t.command("unverified-same-speaker-events","material",json!({
        "material_kind":"experience","source_refs":[a,extra],"statement":"两次作业发生在同一件事中",
        "speaker_key":content_hash(&json!([t.work,"speaker-a"]).to_string()),
        "relation_state":"verified","event_key":"asserted-same-event",
        "fragments":[fragment("m","尚未核对的跨场景拼接")]
    }),vec![edge("m","joint",a),edge("m","joint",extra)]);
    assert_eq!(
        accept_revision(&t.db, &separate).await.unwrap(),
        WriteOutcome::Rejected("relation_unverified")
    );
    extra
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL (T13,T14,T15,T16,T17,T21,T22)"]
async fn accepts_independent_tasks_and_rejects_unsupported_candidates() {
    let t = Proof::new("research_write_tasks").await;
    t.policy(t.domain, "operating", None).await;
    let title = t.evidence("title", "title", TITLE).await;
    let a = t.evidence("comment", "a", COMMENT_A).await;
    let b = t.evidence("comment", "b", COMMENT_B).await;
    let original = t.task("original", 0, "original", "长大以后会不会改善", title);
    t.accept(&original).await;
    let mut invalid_proposal = t.command(
        "original-proposal",
        "proposal",
        json!({
            "task_ref":original.object_ref,"angle":"预测改变","method_version":"r2.1",
            "fragments":[fragment("s","未经核对的预测")],"fragment_keys":["s"]
        }),
        vec![edge("s", "main", title)],
    );
    assert_eq!(
        accept_revision(&t.db, &invalid_proposal).await.unwrap(),
        WriteOutcome::Rejected("task_on_hold_or_unavailable")
    );

    let mut first = t.task("narrow-a", 1, "independent", "不同科目该选哪份作业", a);
    let second = t.task("narrow-b", 2, "independent", "口述与书写的差异", b);
    let first_ref = t.accept(&first).await;
    let second_ref = t.accept(&second).await;
    assert_ne!(first.object_ref, second.object_ref);
    let summary = t.summary().await;
    let shown = summary["independent_tasks"].as_array().unwrap();
    let viewer = Viewer::new(t.db.clone(), t.actor, None).await.unwrap();
    for (task, id, snippet) in [(&first, a, COMMENT_A), (&second, b, COMMENT_B)] {
        let item = shown
            .iter()
            .find(|item| item["task_ref"] == json!(task.object_ref))
            .unwrap();
        assert_eq!(item["evidence_refs"], json!([id]));
        let evidence = read::evidence(
            &viewer,
            t.profile,
            id,
            summary["brief_revision"].as_str().unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(evidence["text_location"]["quote"], snippet);
    }
    assert_eq!(
        accept_revision(&t.db, &first).await.unwrap(),
        WriteOutcome::Duplicate(Some(first_ref))
    );
    first.payload["decision"] = json!("使用重复事件键覆盖原结论");
    assert_eq!(
        accept_revision(&t.db, &first).await.unwrap(),
        WriteOutcome::Conflict
    );
    first.previous_revision_ref = Some(first_ref);
    assert_missing_task_evidence(&t, &mut first, first_ref).await;

    assert_material_relationships_require_proof(&t, a, b).await;

    invalid_proposal.event_key = "legacy-unbacked".into();
    invalid_proposal.dependencies.clear();
    assert_eq!(
        accept_revision(&t.db, &invalid_proposal).await.unwrap(),
        WriteOutcome::Rejected("missing_material")
    );
    let evaluation = t.summary().await["evaluation_ref"].clone();
    let before = t.summary().await["brief_revision"].clone();
    let extra = assert_same_speaker_still_requires_event_proof(&t, a).await;
    first.event_key = "narrow-after".into();
    first.payload["decision"] = json!("两份作业分别标出第一处动不了笔的位置");
    first.dependencies = vec![edge("task", "main", a), edge("task", "main", extra)];
    let after = t.accept(&first).await;
    assert_ne!(first_ref, after);
    assert_eq!(t.current(second.object_ref).await.0, second_ref);
    let summary = t.summary().await;
    assert_eq!(summary["evaluation_ref"], evaluation);
    assert_ne!(summary["brief_revision"], before);
    first.event_key = "old-base".into();
    assert_eq!(
        accept_revision(&t.db, &first).await.unwrap(),
        WriteOutcome::Conflict
    );
    first.event_key = "same-edit".into();
    first.previous_revision_ref = Some(after);
    assert_eq!(
        accept_revision(&t.db, &first).await.unwrap(),
        WriteOutcome::Unchanged(after)
    );

    detail(&t.db, "2026-10-22T14:00:00Z").await;
    let duplicated = t.located(t.domain, "title", "title", TITLE).await;
    assert_eq!(
        register_evidence(&t.db, &duplicated).await.unwrap(),
        WriteOutcome::Unchanged(title)
    );
}

async fn seed_readers_and_check_alternative(
    t: &Proof,
    title: Uuid,
    body: Uuid,
    a: Uuid,
    b: Uuid,
) -> (Uuid, Uuid) {
    let fragments: Vec<_> = (0..6)
        .map(|i| fragment(&i.to_string(), &format!("证据约束项{i}")))
        .collect();
    let mut f25 = t.block(
        "f25",
        "readers",
        json!(fragments),
        [
            [
                edge("0", "common", a),
                edge("0", "common", body),
                edge("0", "alternate", title),
            ]
            .as_slice(),
            [
                edge("1", "main", a),
                edge("2", "main", a),
                edge("3", "main", a),
                edge("4", "main", a),
                edge("5", "main", b),
            ]
            .as_slice(),
        ]
        .concat(),
    );
    f25.payload["coverage"] = json!({"scope":"sample","collected":"6"});
    f25.payload["task_coverage"] = json!("complete");
    f25.payload["gap_codes"] = json!(["missing_image"]);
    f25.payload["gaps"] = json!(["旧覆盖观察"]);
    let original = t.accept(&f25).await;
    assert_eq!(t.summary().await["coverage"]["collected"], "6");
    let switched_basis = t.withdraw("f25-alternate-basis", body).await;
    let (same_fragments, state, payload) = t.current(f25.object_ref).await;
    assert_eq!(switched_basis.kept, vec![same_fragments]);
    assert_eq!(state, "ready");
    assert_eq!(payload["fragments"].as_array().unwrap().len(), 6);
    assert!(payload.get("gaps").is_none());
    let summary = t.summary().await;
    assert!(summary["coverage"].is_null());
    assert_eq!(summary["task_coverage"], "unknown");
    assert!(!summary.to_string().contains("missing_image"));
    (f25.object_ref, original)
}

async fn assert_independent_conclusion_withdrawal(t: &Proof, title: Uuid, b: Uuid, readers: Uuid) {
    let f30 = t.block(
        "f30",
        "conclusion",
        json!(
            (0..7)
                .map(|i| fragment(&i.to_string(), &format!("判断条件{i}")))
                .collect::<Vec<_>>()
        ),
        (0..7)
            .map(|i| edge(&i.to_string(), "main", if i < 2 { title } else { b }))
            .collect(),
    );
    t.accept(&f30).await;
    t.withdraw("f10-withdrawal", title).await;
    assert_eq!(
        t.current(f30.object_ref).await.2["fragments"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    let keys = t.current(readers).await.2["fragments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["fragment_key"].clone())
        .collect::<Vec<_>>();
    assert_eq!(keys, vec![json!("5")]);
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL (T19,T20,T24)"]
async fn targeted_recheck_preserves_sufficient_alternatives_and_history() {
    let t = Proof::new("research_write_recheck").await;
    t.policy(t.domain, "operating", None).await;
    let title = t.evidence("title", "title", TITLE).await;
    let body = t.evidence("body", "body", BODY).await;
    let a = t.evidence("comment", "a", COMMENT_A).await;
    let b = t.evidence("comment", "b", COMMENT_B).await;
    let (readers, original) = seed_readers_and_check_alternative(&t, title, body, a, b).await;
    let independent = t.block(
        "independent",
        "construction",
        json!([fragment("separate", "结构说明独立保留")]),
        vec![edge("separate", "independent", b)],
    );
    let separate = t.accept(&independent).await;
    let task = t.task("proposal-task", 0, "independent", "如何比较作业", b);
    t.accept(&task).await;
    let proposal = t.command(
        "partial-proposal",
        "proposal",
        json!({
            "task_ref":task.object_ref,"angle":"对比作答过程","method_version":"r2.1",
            "title_fragment_key":"headline","fragment_keys":["withdrawn","point"],
            "fragments":[fragment("headline","先核对书写步骤"),
                fragment("withdrawn","补看第一份作业"),fragment("point","再核对口头作答")]
        }),
        vec![
            edge("headline", "main", title),
            edge("withdrawn", "main", a),
            edge("point", "main", b),
        ],
    );
    t.accept(&proposal).await;
    let before = t.summary().await;
    let withdrawn = t.withdraw("f29-withdrawal", a).await;
    let (partial, state, payload) = t.current(readers).await;
    let (partial_proposal, proposal_state, _) = t.current(proposal.object_ref).await;
    assert!(withdrawn.pending.contains(&partial));
    assert!(withdrawn.pending.contains(&partial_proposal));
    assert_eq!(withdrawn.pending.len(), 2);
    assert_ne!(partial, original);
    assert_eq!(state, "partial");
    assert_eq!(proposal_state, "partial");
    assert_eq!(payload["fragments"].as_array().unwrap().len(), 2);
    assert_eq!(t.current(independent.object_ref).await.0, separate);
    assert!(t.withdraw("f29-withdrawal", a).await.replay);
    let current = t.summary().await;
    assert_ne!(before["brief_revision"], current["brief_revision"]);
    let displayed = &current["independent_tasks"][0]["proposal"];
    assert_eq!(displayed["title"], "先核对书写步骤");
    assert_eq!(displayed["points"], json!(["再核对口头作答"]));
    assert!(!current.to_string().contains("补看第一份作业"));
    let viewer = Viewer::new(t.db.clone(), t.actor, None).await.unwrap();
    assert!(matches!(
        read::evidence(
            &viewer,
            t.profile,
            a,
            before["brief_revision"].as_str().unwrap()
        )
        .await,
        Err(read::ReadError::NotVisible)
    ));
    assert!(!current.to_string().contains(&a.to_string()));
    assert!(!current.to_string().contains("证据约束项1"));
    let old_count:i64=sqlx::query_scalar("SELECT jsonb_array_length(payload->'fragments')::bigint FROM insights_research_revision WHERE revision_ref=$1")
        .bind(original).fetch_one(t.db.pool()).await.unwrap();
    assert_eq!(old_count, 6);
    recheck_source(
        &t.db,
        &t.source_change("verify-restoration", a, SourceChangeKind::Restore),
    )
    .await
    .unwrap();
    assert_eq!(t.current(readers).await.0, partial);

    assert_independent_conclusion_withdrawal(&t, title, b, readers).await;
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL (T23)"]
async fn judgment_keeps_counterevidence_and_requires_review_for_restore() {
    let t = Proof::new("research_write_judgment").await;
    t.policy(t.domain, "operating", None).await;
    comment(&t.db, "w49", COMMENT_W49, "speaker-w49").await;
    comment(&t.db, "w49-counter", COMMENT_W49_COUNTER, "speaker-w49").await;
    let support = t.evidence("comment", "w49", COMMENT_W49).await;
    let counter = t
        .evidence("comment", "w49-counter", COMMENT_W49_COUNTER)
        .await;
    let mut judgment=t.command("judge-initial","judgment",json!({
        "question":"下一次观察什么","claim":"仅在当前作业材料中分开两个步骤","scope":{"conditions":["当次作业"],"sample_range":"合成样本"},
        "unit":"具体作业","as_of":"2026-10-22","alternative":"题目困难不同","next_check":"观察同一题的作答变化",
        "counter_refs":[],"affected_fragments":["claim"],"review_state":"confirmed","change_kind":"initial","reason":"初次核对",
        "fragments":[fragment("claim","按作业比较各步骤")]
    }),vec![edge("claim","proof",support)]);
    judgment.origin = "reviewed".into();
    judgment.projection = Some(Projection {
        slot: "judgment".into(),
        ordinal: 0,
    });
    let initial = t.accept(&judgment).await;
    judgment.event_key = "judge-narrow".into();
    judgment.previous_revision_ref = Some(initial);
    judgment.payload["previous_revision_ref"] = json!(initial);
    judgment.payload["change_kind"] = json!("narrow");
    judgment.payload["as_of"] = json!("2026-10-23");
    judgment.payload["counter_refs"] = json!([counter]);
    judgment.payload["claim"] = json!("托管改为家长在家辅导同时出现，只登记辅导人和地点变化");
    judgment.payload["scope"]["conditions"] = json!(["家长接手", "在家辅导"]);
    judgment.payload["alternative"] = json!("同周也调整了口述和书写的顺序");
    judgment.payload["fragments"] = json!([fragment(
        "claim",
        "记录谁接手与在哪里，作答变化的原因仍未确认"
    )]);
    let mut oppose = edge("claim", "proof", counter);
    oppose.role = "counter".into();
    judgment.dependencies.push(oppose);
    judgment.event_key = "no-automatic-promotion".into();
    judgment.payload["review_state"] = json!("pending");
    assert!(matches!(
        accept_revision(&t.db, &judgment).await.unwrap(),
        WriteOutcome::Rejected(_)
    ));
    assert_eq!(t.current(judgment.object_ref).await.0, initial);
    judgment.event_key = "judge-narrow".into();
    judgment.payload["review_state"] = json!("confirmed");
    let narrowed = t.accept(&judgment).await;
    let prior: Value =
        sqlx::query_scalar("SELECT payload FROM insights_research_revision WHERE revision_ref=$1")
            .bind(initial)
            .fetch_one(t.db.pool())
            .await
            .unwrap();
    assert_eq!(prior["as_of"], "2026-10-22");
    assert_eq!(prior["scope"]["sample_range"], "合成样本");
    assert_eq!(prior["claim"], "仅在当前作业材料中分开两个步骤");
    let (_, _, narrowed_payload) = t.current(judgment.object_ref).await;
    assert_eq!(
        narrowed_payload["scope"]["conditions"],
        json!(["家长接手", "在家辅导"])
    );
    assert_eq!(narrowed_payload["counter_refs"], json!([counter]));
    assert_eq!(narrowed_payload["as_of"], "2026-10-23");
    assert_eq!(
        narrowed_payload["previous_revision_ref"],
        initial.to_string()
    );
    judgment.event_key = "judge-narrow-duplicate".into();
    judgment.previous_revision_ref = Some(narrowed);
    judgment.payload["previous_revision_ref"] = json!(narrowed);
    assert_eq!(
        accept_revision(&t.db, &judgment).await.unwrap(),
        WriteOutcome::Unchanged(narrowed)
    );

    let mut withdrawn = judgment;
    withdrawn.event_key = "judge-withdrawn".into();
    withdrawn.state = "stale".into();
    withdrawn.reason_code = Some("withdrawn".into());
    withdrawn.payload["change_kind"] = json!("withdraw");
    withdrawn.payload["fragments"] = json!([]);
    withdrawn.payload["counter_refs"] = json!([]);
    withdrawn.dependencies.clear();
    let stale = t.accept(&withdrawn).await;
    assert_eq!(t.current(withdrawn.object_ref).await.1, "stale");
    let history:(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM insights_research_dependency WHERE revision_ref=$1 AND role='counter'),
        (SELECT count(*) FROM linggan_model_invocation)")
        .bind(narrowed).fetch_one(t.db.pool()).await.unwrap();
    assert_eq!(history, (1, 0));
    withdrawn.event_key = "judge-restored".into();
    withdrawn.state = "ready".into();
    withdrawn.reason_code = None;
    withdrawn.previous_revision_ref = Some(stale);
    withdrawn.payload["previous_revision_ref"] = json!(stale);
    withdrawn.payload["change_kind"] = json!("amend");
    withdrawn.payload["counter_refs"] = json!([counter]);
    withdrawn.payload["fragments"] = json!([fragment("claim", "只针对这份作业观察作答条件")]);
    withdrawn.dependencies = vec![edge("claim", "proof", support)];
    let mut oppose = edge("claim", "proof", counter);
    oppose.role = "counter".into();
    withdrawn.dependencies.push(oppose);
    assert_ne!(t.accept(&withdrawn).await, stale);
}

#[tokio::test]
#[ignore = "isolated PostgreSQL only; B46, materials independent of the original topic"]
async fn separate_households_keep_their_own_material_without_any_task() {
    let t = Proof::new("research_w13_materials").await;
    t.policy(t.domain, "operating", None).await;
    let a = t.evidence("comment", "a", COMMENT_A).await;
    let b = t.evidence("comment", "b", COMMENT_B).await;
    let mut saved = Vec::new();
    for (key, source, statement) in [("house-a", a, COMMENT_A), ("house-b", b, COMMENT_B)] {
        let material = t.command(
            key,
            "material",
            json!({
                "material_kind":"scene","source_refs":[source],"statement":statement,
                "relation_state":"separate","fragments":[fragment("scene",statement)]
            }),
            vec![edge("scene", "only", source)],
        );
        assert!(material.projection.is_none());
        saved.push((material.object_ref, t.accept(&material).await));
    }
    let blocked = t.withdraw("house-a-withdraw", a).await;
    assert_eq!(blocked.pending.len(), 1);
    let (revision, _, _) = t.current(saved[0].0).await;
    assert_ne!(revision, saved[0].1);
    assert!(blocked.pending.contains(&revision));
    let (revision, _, payload) = t.current(saved[1].0).await;
    assert_eq!(revision, saved[1].1);
    assert_eq!(payload["source_refs"], json!([b]));
    assert_eq!(payload["statement"], COMMENT_B);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM insights_research_object WHERE kind='task'"
        )
        .fetch_one(t.db.pool())
        .await
        .unwrap(),
        0
    );
}

#[path = "support/insights_cross_work.rs"]
mod cross_work;
