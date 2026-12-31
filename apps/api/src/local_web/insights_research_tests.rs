//! P10/P15: authorized HTTP projection on a real isolated schema. No worker or provider.
mod editorial;
mod writing_plans;
use super::evidence_fixture::{admit_bytes, fixture, png_bytes};
use super::{
    app_with_database,
    ops_auth_tests::{active_member, stored_session},
};
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use linggan_intelligence::{ai_foundation::executor::ExecutorSession, insights};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

const NOTE: &str = "synthetic-w13";
const TITLE: &str = "孩子写作业总卡住，长大就会好吗？";
const FIRST: &str = "理科能跟上，语文补课后还是落后。";
const SECOND: &str = "我家能说出来，写答案却卡住了。";
const EXTRA: &str = "昨晚第一题就空着，第二题写完了。";
struct Proof {
    db: Database,
    app: Router,
    work: Uuid,
    profile: Uuid,
    domain: Uuid,
    admin: Uuid,
    reader: String,
    reader_member: Uuid,
    restricted: String,
    outsider: String,
    owner: String,
}
async fn session(db: &Database, member: Uuid) -> String {
    stored_session(
        db.pool(),
        member,
        &Uuid::new_v4().simple().to_string(),
        "0 seconds",
        "1 hour",
    )
    .await
}
async fn comment(db: &Database, id: &str, text: &str, speaker: &str) {
    fixture::submit_package_at(db,"comments",json!({"contentExternalId":NOTE}),
      json!({"kind":"comment","sourceObject":{"platform":"xhs","type":"content","externalId":NOTE},
         "payload":{"commentId":id,"noteId":NOTE,"text":text,"authorId":speaker}}),
         "2026-10-22T12:40:00Z").await;
}
impl Proof {
    async fn new() -> Self {
        let db = fixture::proof_database(&format!("research_{}", Uuid::new_v4().simple())).await;
        let pool = db.pool();
        let admin = active_member(pool, "editor@example.invalid", "admin").await;
        let reader = active_member(pool, "operator@example.invalid", "operator").await;
        let limited = active_member(pool, "limited@example.invalid", "operator").await;
        let outsider = active_member(pool, "outside@example.invalid", "operator").await;
        insights::advance(&db, None).await.unwrap();
        let domain: Uuid = sqlx::query_scalar(
            "INSERT INTO observation_domain(domain_ref,name,status)
            VALUES(gen_random_uuid(),'家校沟通（合成演练）','active') RETURNING domain_ref",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO linggan_cli_research(grant_ref,member_ref,domain_ref,granted_by)
            VALUES(gen_random_uuid(),$1,$2,$3)",
        )
        .bind(reader)
        .bind(domain)
        .bind(admin)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO linggan_ops_account(account_ref,source_system,source_record_id,domain_ref,ledger_state,platform,account_name,
           profile_link_state,native_record_state,current_responsible_member_ref,native_version,native_created_by_member_ref,native_updated_by_member_ref,status)
           VALUES($1,'linggan_native',$1::uuid::text,$2,'native_active','xhs','作品可见','missing','active',$3,1,$3,$3,'active')")
           .bind(Uuid::new_v4()).bind(domain).bind(limited).execute(pool).await.unwrap();
        fixture::submit_package_at(&db,"content_detail",json!({"contentExternalId":NOTE}),
           json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":NOTE},
            "payload":{"title":TITLE,"bodyText":"一位家长问孩子以后会不会好起来。缺少同一任务前后的作业材料。","likes":504,
              "collects":37,"comments":3,"authorId":"synthetic-author","authorName":"合成样本"}}),
           "2026-10-22T12:00:00Z").await;
        let work:Uuid=sqlx::query_scalar("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,use_kind,basis_kind,package_ref)
          SELECT gen_random_uuid(),public_ref,$1,'primary','domain_research','legacy_domain_migration',first_package_ref
          FROM linggan_material_content WHERE content_external_id=$2 RETURNING content_public_ref")
          .bind(domain).bind(NOTE).fetch_one(pool).await.unwrap();
        comment(&db, "first", FIRST, "a").await;
        comment(&db, "second", SECOND, "b").await;
        insights::advance(&db, None).await.unwrap();
        let profile=sqlx::query_scalar("SELECT profile_ref FROM insights_note_semantic_profile WHERE domain_ref=$1 AND subject_ref=$2 AND visible")
          .bind(domain).bind(work).fetch_one(pool).await.unwrap();
        Self {
            app: app_with_database(db.clone()),
            admin,
            domain,
            profile,
            work,
            reader: session(&db, reader).await,
            reader_member: reader,
            restricted: session(&db, limited).await,
            owner: session(&db, admin).await,
            outsider: session(&db, outsider).await,
            db,
        }
    }
    async fn get(&self, cookie: &str, suffix: &str, status: u16) -> Value {
        let req = Request::builder()
            .uri(format!(
                "/api/insights/discovery/notes/{}{suffix}",
                self.profile
            ))
            .header(header::HOST, "127.0.0.1:3000")
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap();
        let response = self.app.clone().oneshot(req).await.unwrap();
        let actual = response.status();
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        let value: Value =
            serde_json::from_slice(&bytes).unwrap_or_else(|_| panic!("unexpected {actual}"));
        assert_eq!(
            actual,
            StatusCode::from_u16(status).unwrap(),
            "{suffix}: {value}"
        );
        value
    }
    async fn restrict(&self) {
        sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason) VALUES($1,'first','withdraw synthetic comment')")
            .bind(self.work).execute(self.db.pool()).await.unwrap();
    }
    async fn ledger(&self) -> Value {
        sqlx::query_scalar("SELECT jsonb_build_object('model',(SELECT count(*) FROM linggan_model_invocation),
        'batches',(SELECT count(*) FROM linggan_ai_batch),'receipts',(SELECT count(*) FROM linggan_ai_late_usage_receipt),'plans',(SELECT count(*) FROM insights_comment_plan),
        'attempts',(SELECT count(*) FROM insights_comment_plan_attempt),'registrations',(SELECT count(*) FROM insights_research_request),
        'versions',(SELECT count(*) FROM insights_research_revision),'events',(SELECT count(*) FROM insights_research_event),
        'fulfillment',(SELECT count(*) FROM insights_research_fulfillment))").fetch_one(self.db.pool()).await.unwrap()
    }
}

#[tokio::test]
#[ignore = "isolated PostgreSQL with synthetic external work and member sessions"]
async fn research_contract_origin() {
    let t = Proof::new().await;
    assert_eq!(t.get(&t.reader, "", 200).await["title"], TITLE);
    t.get(&t.restricted, "", 200).await;
    t.get(&t.outsider, "", 404).await;
}

use insights::research::write::{
    self, Dependency, EvidenceCommand, PolicyCommand, Projection, RevisionCommand, SourceSpec,
    WriteOutcome,
};
use linggan_intelligence::research_text::content_hash;

fn accepted(outcome: WriteOutcome) -> Uuid {
    let WriteOutcome::Accepted(id) = outcome else {
        panic!("fixture rejected: {outcome:?}")
    };
    id
}

const MATH: &str = "沟通前，语文和理科各带哪份作业？";
const ORAL: &str = "同一道题，口述和落笔差在哪里？";
struct Seed {
    policy: Uuid,
    first: Uuid,
    second: Uuid,
    task: Uuid,
    revision: Uuid,
}
impl Proof {
    async fn policy(&self, previous: Option<Uuid>) -> Uuid {
        self.policy_as(
            previous,
            if previous.is_some() {
                "disabled"
            } else {
                "operating"
            },
        )
        .await
    }

    async fn policy_as(&self, previous: Option<Uuid>, purpose: &str) -> Uuid {
        accepted(
            write::record_policy(
                &self.db,
                &PolicyCommand {
                    actor_ref: self.admin,
                    domain_ref: self.domain,
                    previous_policy_ref: previous,
                    purpose: purpose.into(),
                    read_enabled: purpose != "disabled",
                    dispatch_enabled: false,
                    event_key: format!("policy:{previous:?}"),
                    reason: "隔离联调".into(),
                },
            )
            .await
            .unwrap(),
        )
    }
    async fn evidence(&self, key: &str, text: &str) -> Uuid {
        let (kind, source_ref) = if key == "title" {
            ("title",sqlx::query_scalar::<_,Uuid>("SELECT material_ref FROM linggan_material_content_detail WHERE content_public_ref=$1")
             .bind(self.work).fetch_one(self.db.pool()).await.unwrap())
        } else {
            ("comment",sqlx::query_scalar::<_,Uuid>("SELECT material_ref FROM linggan_material_comment WHERE content_public_ref=$1 AND comment_external_id=$2")
             .bind(self.work).bind(key).fetch_one(self.db.pool()).await.unwrap())
        };
        let raw_digest = content_hash(text);
        let source = SourceSpec {
            source_domain_ref: self.domain,
            content_public_ref: self.work,
            kind: kind.into(),
            source_ref,
            stable_key: key.into(),
            source_version: write::observation_version(kind, source_ref, &raw_digest),
            locator: json!({"start":0,"end":text.chars().count(),"quote_digest":raw_digest}),
            raw_digest,
        };
        accepted(
            write::register_evidence(
                &self.db,
                &EvidenceCommand {
                    source,
                    actor_ref: self.admin,
                    event_key: format!("evidence:{key}"),
                    semantic_digest: None,
                    occurred_at: None,
                },
            )
            .await
            .unwrap(),
        )
    }
    fn task(
        &self,
        index: i32,
        object: Uuid,
        previous: Option<Uuid>,
        evidence: &[Uuid],
    ) -> RevisionCommand {
        let (decision, reason) = match index {
            0 => (TITLE, "缺少同一项作业前后的对照，无法预测成绩。"),
            1 if previous.is_some() => (MATH, "两科各选最近的作业，标出第一处未动笔的位置。"),
            1 => (MATH, "两科各选一份近期作业，对照卡住的步骤。"),
            _ => (ORAL, "先听口述，再保留同一题的书面作答。"),
        };
        let origin = if index == 0 {
            "original"
        } else {
            "independent"
        };
        let disposition = if index == 0 { "hold" } else { "propose" };
        RevisionCommand {
            event_key: format!("task:{index}:{previous:?}"),
            actor_ref: self.admin,
            profile_ref: self.profile,
            object_ref: object,
            kind: "task".into(),
            business_key: format!("w13:{index}"),
            previous_revision_ref: previous,
            method_version: "r2.1".into(),
            schema_version: "insights.research.v1".into(),
            state: "ready".into(),
            reason_code: None,
            payload: json!({"origin":origin,"reader":"家长","scene":"准备和老师沟通","decision":decision,
                "answer_scope":"只讨论眼前这次作业","reason":reason,"disposition":disposition,
                "next_check":if index==0{Some("补齐同一任务前后的原件")}else{None},
                "gaps":if index==0{vec!["missing_evidence"]}else{vec![]},"fragments":[]}),
            origin: "imported".into(),
            projection: Some(Projection {
                slot: "task".into(),
                ordinal: index,
            }),
            dependencies: evidence
                .iter()
                .map(|id| Dependency {
                    fragment_key: "task".into(),
                    group_key: "required".into(),
                    evidence_ref: Some(*id),
                    upstream_revision_ref: None,
                    role: "support".into(),
                    use_kind: "quote".into(),
                })
                .collect(),
        }
    }
    // Use the same authorized media path as the original. A later observation
    // for this slot has no admitted bytes, so it cannot inherit the previous image.
    async fn media_observation(&self, tag: &str) -> Uuid {
        let id = Uuid::new_v4();
        let url = format!("https://media.example/{tag}.png");
        fixture::submit_custom_package(&self.db, "xhs", &["media_slots"],
            json!({"contentExternalId":NOTE}),"media_slots","xhs",
            json!({"target":{"contentExternalId":NOTE,"imageInventory":{"state":"complete","source":"platform_image_list","expectedPages":1}},
               "layers":[fixture::coverage_layer("media_slots",1)]}),
            vec![json!({"kind":"media_slot","slotKey":format!("xhs:{NOTE}:image:1"),"observationRef":id,
             "slot":{"role":"image","ordinal":1,"displayOrdinal":1,"displayOrderBasis":"platform_explicit"},
             "observation":{"externalUri":url,"candidateUris":[url],"observedAt":"2026-10-22T13:00:00Z"},
             "sourceObject":{"platform":"xhs","type":"content","externalId":NOTE}})]).await;
        id
    }
    async fn image_proof(&self) -> Uuid {
        let obs = self.media_observation("original").await;
        let image = admit_bytes(
            &self.db,
            obs,
            &png_bytes(300, 400, [55, 72, 146]),
            "image/png",
        )
        .await;
        let source = SourceSpec {
            source_domain_ref: self.domain,
            content_public_ref: self.work,
            kind: "image".into(),
            source_ref: image.materialization_ref,
            stable_key: format!("xhs:{NOTE}:image:1"),
            source_version: write::observation_version(
                "image",
                image.materialization_ref,
                &image.blob_sha256,
            ),
            locator: json!({}),
            raw_digest: image.blob_sha256,
        };
        accepted(
            write::register_evidence(
                &self.db,
                &EvidenceCommand {
                    actor_ref: self.admin,
                    event_key: "image:original".into(),
                    source,
                    semantic_digest: None,
                    occurred_at: None,
                },
            )
            .await
            .unwrap(),
        )
    }
    async fn blocks(&self, title: Uuid, first: Uuid, second: Uuid, image: Option<Uuid>) {
        for (slot, lines) in [
            (
                "conclusion",
                vec![(title, "现有材料不足以预测孩子长大后的变化。")],
            ),
            (
                "construction",
                vec![(title, "标题先说眼下的困难，再问长期变化。")],
            ),
            (
                "readers",
                vec![
                    (first, "一位家长关心不同科目的表现差异。"),
                    (second, "另一位家长说，孩子口头会答，写下来却有困难。"),
                ],
            ),
            (
                "expression",
                image
                    .into_iter()
                    .map(|reference| (reference, "竖版原图从左上到右下逐渐变亮。"))
                    .collect(),
            ),
        ] {
            let waiting = lines.is_empty();
            let fragments:Vec<_>=lines.iter().enumerate().map(|(i,(_,text))|
                json!({"fragment_key":i.to_string(),"text":text,
                    "claim_kind":if slot=="readers"{"reader_report"}else{"research_interpretation"}})).collect();
            let mut payload = json!({"slot":slot,"fragments":fragments});
            if slot == "readers" {
                payload["coverage"] = json!({"platform_total":"3","collected":"2","admitted":"2","reviewed":"2",
                   "effective":null,"distinct_readers":"2","scope":"reviewed_sample","as_of":"2026-10-22T13:00:00Z"});
            }
            let command = RevisionCommand {
                event_key: format!("block:{slot}"),
                actor_ref: self.admin,
                profile_ref: self.profile,
                object_ref: Uuid::new_v4(),
                kind: "block".into(),
                business_key: format!("{}:{slot}", self.profile),
                previous_revision_ref: None,
                method_version: "r2.1".into(),
                schema_version: "insights.research.v1".into(),
                state: if waiting { "waiting" } else { "ready" }.into(),
                reason_code: waiting.then(|| "missing_image".into()),
                payload,
                origin: "imported".into(),
                projection: Some(Projection {
                    slot: slot.into(),
                    ordinal: 0,
                }),
                dependencies: lines
                    .iter()
                    .enumerate()
                    .map(|(i, (id, _))| Dependency {
                        fragment_key: i.to_string(),
                        group_key: "source".into(),
                        evidence_ref: Some(*id),
                        upstream_revision_ref: None,
                        role: "support".into(),
                        use_kind: "fact".into(),
                    })
                    .collect(),
            };
            accepted(write::accept_revision(&self.db, &command).await.unwrap());
        }
    }
    async fn seed(&self, with_image: bool) -> Seed {
        let policy = self.policy(None).await;
        let title = self.evidence("title", TITLE).await;
        let first = self.evidence("first", FIRST).await;
        let second = self.evidence("second", SECOND).await;
        let image = if with_image {
            Some(self.image_proof().await)
        } else {
            None
        };
        self.blocks(title, first, second, image).await;
        let task = Uuid::new_v4();
        accepted(
            write::accept_revision(&self.db, &self.task(0, Uuid::new_v4(), None, &[title]))
                .await
                .unwrap(),
        );
        let revision = accepted(
            write::accept_revision(&self.db, &self.task(1, task, None, &[first]))
                .await
                .unwrap(),
        );
        accepted(
            write::accept_revision(&self.db, &self.task(2, Uuid::new_v4(), None, &[second]))
                .await
                .unwrap(),
        );
        Seed {
            policy,
            first,
            second,
            task,
            revision,
        }
    }
    async fn update(&self, seed: &Seed) {
        comment(&self.db, "extra", EXTRA, "a").await;
        let extra = self.evidence("extra", EXTRA).await;
        let update = self.task(1, seed.task, Some(seed.revision), &[seed.first, extra]);
        let new_ref = accepted(write::accept_revision(&self.db, &update).await.unwrap());
        assert_eq!(
            write::accept_revision(&self.db, &update).await.unwrap(),
            WriteOutcome::Duplicate(Some(new_ref))
        );
    }
}

#[tokio::test]
#[ignore = "isolated PostgreSQL with synthetic external work and member sessions"]
async fn research_contract_read_and_revoke() {
    let t = Proof::new().await;
    let path = "/research";
    assert_eq!(
        t.get(&t.reader, path, 200).await["availability"],
        "disabled"
    );
    let seed = t.seed(false).await;
    let before = t.ledger().await;
    let first = t.get(&t.reader, path, 200).await;
    assert_eq!(
        t.get(&t.owner, path, 200).await["original_task"]["disposition"],
        "hold"
    );
    t.get(&t.restricted, path, 403).await;
    t.get(&t.outsider, path, 404).await;
    t.get("", path, 401).await;
    let expired = stored_session(
        t.db.pool(),
        t.admin,
        &Uuid::new_v4().simple().to_string(),
        "-2 hours",
        "-1 hour",
    )
    .await;
    t.get(&expired, path, 401).await;
    t.get(&t.reader, "/research?source_ref=forged", 422).await;
    t.get(
        &t.reader,
        &format!("/research?evaluation_ref={}", Uuid::new_v4()),
        409,
    )
    .await;
    assert_eq!(first["blocks"].as_array().unwrap().len(), 4);
    assert_eq!(
        first["independent_tasks"].as_array().unwrap().len(),
        2,
        "{first}"
    );
    assert!(first["original_task"]["proposal"].is_null());
    assert!(!first.to_string().contains(FIRST));
    let source = |id: Uuid, brief: &Value| {
        format!(
            "/research/evidence/{id}?brief_revision={}",
            brief["brief_revision"].as_str().unwrap()
        )
    };
    let quote = source(seed.first, &first);
    t.get(
        &t.reader,
        &format!("/research/evidence/{}", seed.first),
        422,
    )
    .await;
    t.get(&t.reader, &source(Uuid::new_v4(), &first), 404).await;
    assert_eq!(
        t.get(&t.reader, &quote, 200).await["text_location"]["quote"],
        FIRST
    );
    t.get(&t.restricted, &quote, 404).await;
    t.get(&t.outsider, &quote, 404).await;
    t.get(&t.reader, &format!("{quote}&source_ref=forged"), 422)
        .await;
    assert_eq!(before, t.ledger().await);
    eprintln!("read-only checks before and after: {before}");
    t.update(&seed).await;
    let second = t.get(&t.reader, path, 200).await;
    assert_eq!(first["evaluation_ref"], second["evaluation_ref"]);
    assert_ne!(first["brief_revision"], second["brief_revision"]);
    assert!(second.to_string().contains("未动笔"));
    t.get(&t.reader, &quote, 409).await;
    t.restrict().await;
    t.get(&t.reader, &quote, 404).await;
    t.get(&t.reader, &source(seed.second, &second), 409).await;
    let last = t.get(&t.reader, path, 200).await;
    assert!(!last.to_string().contains("未动笔"));
    assert!(!last.to_string().contains(MATH));
    assert!(last["coverage"].is_null());
    assert!(!last.to_string().contains(&seed.first.to_string()));
    assert_eq!(last["independent_tasks"].as_array().unwrap().len(), 1);
    assert_eq!(
        t.get(&t.reader, &source(seed.second, &last), 200).await["text_location"]["quote"],
        SECOND
    );
    t.policy(Some(seed.policy)).await;
    assert_eq!(
        t.get(&t.reader, path, 200).await["availability"],
        "disabled"
    );
    assert_eq!(t.get(&t.reader, "", 200).await["title"], TITLE);
}

impl Proof {
    async fn progress_needs(&self) {
        let pool = self.db.pool();
        sqlx::query("INSERT INTO insights_research_enabled_scope(domain_ref,policy_revision,enabled,enabled_at)
            SELECT domain_ref,revision,true,(SELECT min(created_at) FROM insights_research_request WHERE profile_ref=$2)
            FROM insights_research_policy_revision WHERE domain_ref=$1")
            .bind(self.domain).bind(self.profile).execute(pool).await.unwrap();
        sqlx::query("WITH needs AS (
            INSERT INTO insights_research_need(domain_ref,profile_ref,work_ref,lane,target_key,question_key,input_basis,policy_revision,state,reason)
            SELECT $1,$2,$3,'A',$3::uuid::text,slot,'synthetic-browser',1,state,reason
            FROM (VALUES ('conclusion','reused',NULL),('construction','waiting','missing_image')) AS n(slot,state,reason)
            RETURNING need_ref,question_key)
          INSERT INTO insights_research_demand(need_ref,source_kind,source_ref,request_ref,component_key)
          SELECT need_ref,'member',r.request_ref,r.request_ref,question_key FROM needs
          CROSS JOIN insights_research_request r WHERE r.profile_ref=$2 AND r.status='pending'")
            .bind(self.domain).bind(self.profile).bind(self.work).execute(pool).await.unwrap();
    }

    async fn progress_joined(&self) {
        sqlx::query("UPDATE insights_research_need SET state='joined',reason=NULL,updated_at=scope_001_now()
            WHERE profile_ref=$1 AND question_key='construction'")
            .bind(self.profile).execute(self.db.pool()).await.unwrap();
    }

    // Synthetic queue controls only. No worker, task startup, model invocation or egress.
    async fn progress_queue(&self) -> Uuid {
        let mut tx = self.db.pool().begin().await.unwrap();
        let command = Uuid::new_v4();
        let batch = Uuid::new_v4();
        let item = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO linggan_ai_command(command_ref,operation,payload,receipt)
            VALUES($1,'synthetic_browser_progress','{}','{}')",
        )
        .bind(command)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query("INSERT INTO linggan_ai_batch(batch_ref,task_key,task_config_ref,kind,inputs_sha256,item_count,command_ref)
            SELECT $1,task_key,current_config_ref,'interactive',repeat('0',64),1,$2 FROM linggan_ai_task_setting
            WHERE task_key='content_understanding_deep'")
            .bind(batch).bind(command).execute(&mut *tx).await.unwrap();
        sqlx::query(
            "INSERT INTO linggan_ai_batch_item(item_ref,batch_ref,position,item_key,input_ref)
            VALUES($1,$2,0,'synthetic-browser-progress','{}')",
        )
        .bind(item)
        .bind(batch)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query("INSERT INTO insights_research_binding(need_ref,producer_kind,method,input_fingerprint,disposition,command_ref,batch_ref,item_ref)
            SELECT need_ref,'deep','synthetic-browser','synthetic-browser','shared',$2,$3,$4
            FROM insights_research_need WHERE profile_ref=$1 AND question_key='construction'")
            .bind(self.profile).bind(command).bind(batch).bind(item).execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        item
    }

    async fn progress_advance_queue(&self, owner: &mut ExecutorSession, item: Uuid, running: bool) {
        owner.heartbeat().await.unwrap();
        let fence = owner.fence();
        let mut tx = fence.begin(&self.db, running).await.unwrap();
        if running {
            sqlx::query("UPDATE linggan_ai_batch_item_control SET state='running',lease_generation=1,lease_token=gen_random_uuid(),
                lease_instance_ref=$2,lease_instance_generation=$3,lease_expires_at=clock_timestamp()+interval '1 minute',
                started_at=scope_001_now() WHERE item_ref=$1")
                .bind(item).bind(fence.instance_ref()).bind(fence.generation()).execute(&mut *tx).await.unwrap();
        } else {
            sqlx::query("UPDATE linggan_ai_batch_item_control SET state='failed',lease_token=NULL,lease_expires_at=NULL,
                lease_instance_ref=NULL,lease_instance_generation=NULL,finished_at=scope_001_now(),usable=false,
                failure_code='synthetic_failure_private_detail' WHERE item_ref=$1")
                .bind(item).execute(&mut *tx).await.unwrap();
        }
        tx.commit().await.unwrap();
    }

    async fn progress_complete(&self) {
        let result = sqlx::query(
            "UPDATE insights_research_request SET status='fulfilled',ended_at=scope_001_now()
            WHERE profile_ref=$1 AND member_ref=$2 AND status='pending'",
        )
        .bind(self.profile)
        .bind(self.admin)
        .execute(self.db.pool())
        .await
        .unwrap();
        assert_eq!(result.rows_affected(), 1);
    }
}

fn start_browser(
    t: &Proof,
    seed: &Seed,
    origin: String,
    legacy_frontend: bool,
) -> tokio::process::Child {
    use std::{path::Path, process::Stdio};
    let script = if legacy_frontend {
        "../web/test/e2e/insights-research-compat.mjs"
    } else {
        "../web/test/e2e/insights-research-real-chain.mjs"
    };
    tokio::process::Command::new(std::env::var("WEB_APP_PROOF_NODE").unwrap())
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join(script))
        .env("INSIGHTS_TEST_URL", origin)
        .env("INSIGHTS_PROFILE", t.profile.to_string())
        .env("INSIGHTS_DOMAIN", t.domain.to_string())
        .env("INSIGHTS_READER", &t.reader)
        .env("INSIGHTS_LIMITED", &t.restricted)
        .env("INSIGHTS_OWNER", &t.owner)
        .env("INSIGHTS_EVIDENCE_FIRST", seed.first.to_string())
        .env("INSIGHTS_EVIDENCE_SECOND", seed.second.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap()
}

fn walkthrough_stages(legacy_frontend: bool) -> &'static [&'static str] {
    if legacy_frontend {
        &["image_missing", "supplement", "withdraw", "disable"]
    } else {
        &[
            "image_missing",
            "supplement",
            "progress_needs",
            "progress_joined",
            "progress_queued",
            "progress_running",
            "progress_failed",
            "progress_complete",
            "withdraw",
            "expression",
            "disable",
        ]
    }
}

/// Browser synchronizes with this private test process, never a public fixture endpoint.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "built Web and isolated PostgreSQL, synthetic observations only"]
async fn browser_research_walkthrough() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    assert_eq!(std::env::var("WEB_APP_BROWSER_PROOF").as_deref(), Ok("1"));
    let t = Proof::new().await;
    let seed = t.seed(true).await;
    materials::seed_with(&t, "first", FIRST, MATH, true, seed.first).await;
    let app = t.app.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let before = t.ledger().await;
    let legacy_frontend = std::env::var("INSIGHTS_COMPAT_CLIENT").as_deref() == Ok("legacy");
    let mut child = start_browser(&t, &seed, origin, legacy_frontend);
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut input = child.stdin.take().unwrap();
    let mut item = None;
    let mut executor = None;
    let mut progress_ledger = None;
    let mut policy = seed.policy;
    for &action in walkthrough_stages(legacy_frontend) {
        assert_eq!(output.next_line().await.unwrap().as_deref(), Some(action));
        match action {
            "image_missing" => {
                assert_eq!(before, t.ledger().await);
                t.media_observation("replacement").await;
            }
            "supplement" => {
                assert_eq!(before, t.ledger().await);
                t.update(&seed).await;
            }
            "progress_needs" => {
                t.progress_needs().await;
                progress_ledger = Some(t.ledger().await);
            }
            "progress_joined" => {
                assert_eq!(progress_ledger.as_ref(), Some(&t.ledger().await));
                t.progress_joined().await;
            }
            "progress_queued" => {
                assert_eq!(progress_ledger.as_ref(), Some(&t.ledger().await));
                item = Some(t.progress_queue().await);
                progress_ledger = Some(t.ledger().await);
            }
            "progress_running" => {
                assert_eq!(progress_ledger.as_ref(), Some(&t.ledger().await));
                let mut owner = ExecutorSession::acquire(&t.db, "synthetic-browser-progress", 4)
                    .await
                    .unwrap();
                t.progress_advance_queue(&mut owner, item.unwrap(), true)
                    .await;
                executor = Some(owner);
            }
            "progress_failed" => {
                assert_eq!(progress_ledger.as_ref(), Some(&t.ledger().await));
                t.progress_advance_queue(&mut executor.take().unwrap(), item.unwrap(), false)
                    .await;
            }
            "progress_complete" => {
                assert_eq!(progress_ledger.as_ref(), Some(&t.ledger().await));
                t.progress_complete().await;
            }
            "withdraw" => t.restrict().await,
            "expression" => policy = t.policy_as(Some(policy), "expression").await,
            _ => {
                t.policy(Some(policy)).await;
            }
        }
        input.write_all(b"ready\n").await.unwrap();
    }
    assert!(child.wait().await.unwrap().success());
    server.abort();
    let after = t.ledger().await;
    eprintln!("before: {before}; after: {after}");
    for field in ["model", "receipts", "plans", "attempts", "fulfillment"] {
        assert_eq!(before[field], after[field]);
    }
    assert_eq!(after["registrations"], if legacy_frontend { 1 } else { 3 });
    assert_eq!(
        after["batches"].as_u64().unwrap(),
        before["batches"].as_u64().unwrap() + u64::from(!legacy_frontend)
    );
    let statuses: Vec<String> = sqlx::query_scalar(
        "SELECT status FROM insights_research_request WHERE profile_ref=$1 AND member_ref=$2 ORDER BY created_at",
    )
    .bind(t.profile)
    .bind(t.reader_member)
    .fetch_all(t.db.pool())
    .await
    .unwrap();
    assert_eq!(
        statuses,
        vec!["cancelled"; if legacy_frontend { 1 } else { 2 }]
    );
}

#[test]
fn member_research_resources_are_read_only_and_exact() {
    use super::insights_api::member_path;
    use axum::http::Method;
    let root = format!("/api/insights/discovery/notes/{}/research", Uuid::new_v4());
    for path in [
        root.clone(),
        format!("{root}/evidence/{}", Uuid::new_v4()),
        "/api/insights/discovery/title-examples".to_string(),
        format!("/api/insights/discovery/notes/{}/cover", Uuid::new_v4()),
    ] {
        assert!(member_path(&Method::GET, &path));
        assert!(!member_path(&Method::GET, &format!("{path}/extra")));
        for method in [Method::PUT, Method::PATCH, Method::DELETE, Method::POST] {
            assert!(!member_path(&method, &path));
        }
    }
    assert!(!member_path(
        &Method::GET,
        &format!("{root}/evidence/forged")
    ));
}
mod materials;

#[tokio::test]
#[ignore = "isolated PostgreSQL with synthetic external work and member sessions"]
async fn g1_16_g1_18_work_summaries_require_member_scope_and_remain_read_only() {
    let t = Proof::new().await;
    let request = |cookie: &str, subjects: Value| {
        Request::builder()
            .method("POST")
            .uri("/api/insights/work-summaries")
            .header(header::HOST, "127.0.0.1:3000")
            .header(header::COOKIE, cookie)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({"domain_ref":t.domain,"subjects":subjects}).to_string(),
            ))
            .unwrap()
    };
    let subjects = json!([
        {"key":"a","source_kind":"corpus","subject_ref":t.work},
        {"key":"b","source_kind":"discovery","subject_ref":t.profile},
        {"key":"missing","source_kind":"corpus","subject_ref":Uuid::new_v4()},
    ]);
    let before = t.ledger().await;
    let ok = t
        .app
        .clone()
        .oneshot(request(&t.reader, subjects.clone()))
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    assert_eq!(ok.headers()[header::CACHE_CONTROL], "no-store");
    let items: Value =
        serde_json::from_slice(&to_bytes(ok.into_body(), 1024 * 1024).await.unwrap()).unwrap();
    assert_eq!(items["domain_ref"], json!(t.domain));
    assert_eq!(items["items"]["a"], items["items"]["b"]);
    assert!(items["items"].get("missing").is_none());
    assert_eq!(
        items["items"]["a"],
        t.get(&t.reader, "", 200).await["work_summary"]
    );

    let forbidden = t
        .app
        .clone()
        .oneshot(request(&t.outsider, subjects))
        .await
        .unwrap();
    assert_eq!(forbidden.status(), StatusCode::NOT_FOUND);
    let unmatched = t
        .app
        .clone()
        .oneshot(request(
            &t.reader,
            json!([
                {"key":"bad","source_kind":"corpus","subject_ref":t.work,"identity_state":"own"},
            ]),
        ))
        .await
        .unwrap();
    assert_eq!(unmatched.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(t.ledger().await, before);
}

#[tokio::test]
#[ignore = "isolated PostgreSQL with synthetic external work and member sessions"]
async fn research_contract_title_examples() {
    let t = Proof::new().await;
    let request = async |cookie: &str, query: &str, status: StatusCode| {
        let req = Request::builder()
            .uri(format!(
                "/api/insights/discovery/title-examples?domain_ref={}&{query}",
                t.domain
            ))
            .header(header::HOST, "127.0.0.1:3000")
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap();
        let response = t.app.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status(), status);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        serde_json::from_slice::<Value>(&body).unwrap()
    };
    let before = t.ledger().await;
    // Two overlapping words and an explicit attachment must still yield one original.
    let params = format!(
        "q=%E4%BD%9C%E4%B8%9A,%E5%8D%A1%E4%BD%8F&profiles={}",
        t.profile
    );
    let result = request(&t.reader, &params, StatusCode::OK).await;
    assert_eq!(result["domain_ref"], json!(t.domain));
    assert_eq!(result["items"].as_array().unwrap().len(), 1);
    let note = &result["items"][0];
    assert_eq!(note["profile_ref"], json!(t.profile));
    assert_eq!(note["title"], TITLE);
    assert_eq!(note["allowed_use"], "content");
    assert_eq!(note["like_count"], "504");
    assert_eq!(note["collect_count"], "37");
    assert_eq!(note["bookmarked"], false);
    assert!(note.get("body").is_none() && note.get("work_summary").is_none());
    request(&t.outsider, &params, StatusCode::NOT_FOUND).await;
    request(&t.reader, "profiles=bad", StatusCode::UNPROCESSABLE_ENTITY).await;
    request(
        &t.reader,
        "q=a,b,c,d,e,f,g,h,i,j,k,l,m,n,o,p,q",
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    assert_eq!(before, t.ledger().await);
    t.get(&t.reader, "/cover", 404).await;
    let bytes = png_bytes(300, 400, [55, 72, 146]);
    let obs = t.media_observation("example").await;
    let original = admit_bytes(&t.db, obs, &bytes, "image/png").await;
    for url in [
        note["cover"].as_str().unwrap().to_owned(),
        format!(
            "/api/insights/discovery/notes/{}/images/{}",
            t.profile, original.materialization_ref
        ),
    ] {
        let req = Request::builder()
            .uri(url)
            .header(header::HOST, "127.0.0.1:3000")
            .header(header::COOKIE, &t.reader)
            .body(Body::empty())
            .unwrap();
        let response = t.app.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            to_bytes(response.into_body(), 1024 * 1024).await.unwrap(),
            bytes
        );
    }
    t.get(&t.outsider, "/cover", 404).await;
    sqlx::query("UPDATE insights_note_semantic_profile SET visible=false WHERE profile_ref=$1")
        .bind(t.profile)
        .execute(t.db.pool())
        .await
        .unwrap();
    t.get(&t.reader, "/cover", 404).await;
    assert_eq!(
        request(&t.reader, &params, StatusCode::OK).await["items"],
        json!([])
    );
}
