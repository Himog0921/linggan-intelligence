//! P10/P15: authorized HTTP projection on a real isolated schema. No worker or provider.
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
use linggan_intelligence::insights;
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
        'receipts',(SELECT count(*) FROM linggan_ai_late_usage_receipt),'plans',(SELECT count(*) FROM insights_comment_plan),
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
        accepted(
            write::record_policy(
                &self.db,
                &PolicyCommand {
                    actor_ref: self.admin,
                    domain_ref: self.domain,
                    previous_policy_ref: previous,
                    purpose: if previous.is_some() {
                        "disabled"
                    } else {
                        "operating"
                    }
                    .into(),
                    read_enabled: previous.is_none(),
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

/// Browser synchronizes with this private test process, never a public fixture endpoint.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "built Web and isolated PostgreSQL, synthetic observations only"]
async fn browser_research_walkthrough() {
    use std::{path::Path, process::Stdio};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    assert_eq!(std::env::var("WEB_APP_BROWSER_PROOF").as_deref(), Ok("1"));
    let t = Proof::new().await;
    let seed = t.seed(true).await;
    let app = t.app.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let before = t.ledger().await;
    let mut child = tokio::process::Command::new(std::env::var("WEB_APP_PROOF_NODE").unwrap())
        .arg(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../web/test/e2e/insights-research-real-chain.mjs"),
        )
        .env("INSIGHTS_TEST_URL", origin)
        .env("INSIGHTS_PROFILE", t.profile.to_string())
        .env("INSIGHTS_DOMAIN", t.domain.to_string())
        .env("INSIGHTS_READER", &t.reader)
        .env("INSIGHTS_LIMITED", &t.restricted)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut input = child.stdin.take().unwrap();
    for action in ["image_missing", "supplement", "withdraw", "disable"] {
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
            "withdraw" => t.restrict().await,
            _ => {
                t.policy(Some(seed.policy)).await;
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
    assert_eq!(after["registrations"], 1);
    let status: String =
        sqlx::query_scalar("SELECT status FROM insights_research_request WHERE profile_ref=$1")
            .bind(t.profile)
            .fetch_one(t.db.pool())
            .await
            .unwrap();
    assert_eq!(status, "cancelled");
}

#[test]
fn member_research_resources_are_read_only_and_exact() {
    use super::insights_api::member_path;
    use axum::http::Method;
    let root = format!("/api/insights/discovery/notes/{}/research", Uuid::new_v4());
    for path in [root.clone(), format!("{root}/evidence/{}", Uuid::new_v4())] {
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
