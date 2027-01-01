use super::{dossier, saved};
use linggan_intelligence::{
    content_understanding::{Generation, accept},
    insights::{
        advance,
        research::{
            schedule,
            write::{
                EvidenceCommand, PolicyCommand, SourceSpec, WriteOutcome, observation_version,
                record_policy, register_evidence,
            },
        },
    },
    research_text::content_hash,
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use uuid::Uuid;

pub const TITLE: &str = "先核对今天的任务";
pub const NEW_TITLE: &str = "先核对教师刚发的新通知";
pub const BODY: &str = "🙂开头先看老师的通知。中间按科目列出待办。末尾核对交付时间。";
pub const NEW_BODY: &str = "🙂开头先看老师的新通知。随后把第一项写进本子。最后勾掉已交的项目。";

pub struct Proof {
    pub db: Database,
    pub actor: Uuid,
}

pub struct Note {
    pub external: &'static str,
    pub work: Uuid,
    pub profile: Uuid,
    pub material: Uuid,
}

#[derive(Debug, PartialEq)]
pub struct Head {
    pub revision_ref: Uuid,
    pub object_ref: Uuid,
    pub previous_revision_ref: Option<Uuid>,
    pub state: String,
    pub payload: Value,
}

impl Proof {
    pub async fn new() -> Self {
        let schema = format!("direct_append_{}", Uuid::new_v4().simple());
        let db = dossier::fixture::proof_database(&schema).await;
        let actor = member(&db, "direct-append-admin@example.invalid", "admin").await;
        let outcome = record_policy(
            &db,
            &PolicyCommand {
                event_key: "direct-append-proof-policy".into(),
                domain_ref: dossier::DOMAIN,
                actor_ref: actor,
                previous_policy_ref: None,
                purpose: "operating".into(),
                read_enabled: true,
                dispatch_enabled: false,
                reason: "隔离合成测试".into(),
            },
        )
        .await
        .unwrap();
        assert!(matches!(outcome, WriteOutcome::Accepted(_)));
        sqlx::query(
            "INSERT INTO insights_research_enabled_scope(domain_ref,policy_revision,enabled)
             VALUES($1,1,true)",
        )
        .bind(dossier::DOMAIN)
        .execute(db.pool())
        .await
        .unwrap();
        advance(&db, None).await.unwrap();
        Self { db, actor }
    }

    pub async fn original(&self, external: &'static str) -> Note {
        self.original_by(external, &format!("synthetic-{external}"))
            .await
    }

    pub async fn original_by(&self, external: &'static str, author_id: &str) -> Note {
        let package =
            submit_by(&self.db, external, author_id, TITLE, BODY, "2026-08-28T10:00:00Z").await;
        let work = sqlx::query_scalar(
            "SELECT public_ref FROM linggan_material_content WHERE content_external_id=$1",
        )
        .bind(external)
        .fetch_one(self.db.pool())
        .await
        .unwrap();
        dossier::register_research_use(&self.db, work, package).await;
        advance(&self.db, None).await.unwrap();
        self.consume().await;
        let profile = sqlx::query_scalar(
            "SELECT p.profile_ref FROM insights_note_semantic_profile p
             JOIN insights_semantic_evaluation e USING(evaluation_ref)
             WHERE p.domain_ref=$1 AND p.subject_ref=$2 AND p.visible
               AND e.facts->'channel_a_auto'='true'::jsonb",
        )
        .bind(dossier::DOMAIN)
        .bind(work)
        .fetch_one(self.db.pool())
        .await
        .unwrap_or_else(|error| {
            panic!("synthetic original {external} has no visible automatic A profile: {error}")
        });
        let note = Note {
            external,
            work,
            profile,
            material: material(&self.db, package).await,
        };
        let demand = sqlx::query_scalar::<_, i64>(
            "SELECT count(DISTINCT n.question_key) FROM insights_research_need n
             JOIN insights_research_demand d USING (need_ref)
             WHERE n.profile_ref=$1 AND n.lane='A' AND n.question_key IN ('conclusion','construction')
               AND n.state NOT IN ('cancelled','superseded')
               AND d.state='active' AND d.source_kind='auto'",
        )
        .bind(profile)
        .fetch_one(self.db.pool())
        .await
        .unwrap();
        assert_eq!(demand, 2);
        note
    }

    pub async fn replace_body(&self, note: &Note) -> Uuid {
        self.observe(note, TITLE, NEW_BODY).await
    }

    pub async fn observe(&self, note: &Note, title: &str, body: &str) -> Uuid {
        let package = submit(&self.db, note.external, title, body, "2026-08-28T11:00:00Z").await;
        material(&self.db, package).await
    }

    pub async fn register_body(&self, note: &Note, quote: &str, event: &str) -> WriteOutcome {
        let exact = citation("body", note.material, BODY, quote);
        register_evidence(
            &self.db,
            &EvidenceCommand {
                event_key: format!("proof-body:{}:{event}", note.external),
                actor_ref: self.actor,
                source: SourceSpec {
                    source_domain_ref: dossier::DOMAIN,
                    content_public_ref: note.work,
                    kind: "body".into(),
                    stable_key: "body".into(),
                    source_ref: note.material,
                    source_version: exact["material_version"].as_str().unwrap().into(),
                    raw_digest: exact["digest"].as_str().unwrap().into(),
                    locator: json!({
                        "source_table": "content_detail",
                        "start": exact["start"],
                        "end": exact["end"],
                        "quote_digest": content_hash(quote),
                    }),
                },
                semantic_digest: None,
                occurred_at: None,
            },
        )
        .await
        .unwrap()
    }

    pub async fn request_construction(&self, note: &Note) -> Uuid {
        let reader = member(&self.db, "direct-append-reader@example.invalid", "admin").await;
        let request: Uuid = sqlx::query_scalar(
            "INSERT INTO insights_research_request(member_ref,profile_ref,evaluation_ref,requested_component)
             SELECT $1,p.profile_ref,p.evaluation_ref,'construction' FROM insights_note_semantic_profile p
             WHERE p.profile_ref=$2 RETURNING request_ref",
        )
        .bind(reader)
        .bind(note.profile)
        .fetch_one(self.db.pool())
        .await
        .unwrap();
        self.consume().await;
        let demand: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM insights_research_demand
             WHERE request_ref=$1 AND component_key='construction' AND state='active' AND required)",
        )
        .bind(request)
        .fetch_one(self.db.pool())
        .await
        .unwrap();
        assert!(demand);
        request
    }

    pub async fn reconcile(&self, note: &Note, need: Uuid) {
        let change: Uuid = sqlx::query_scalar(
            "INSERT INTO insights_research_change(source_kind,source_key,event_version,domain_ref,work_ref,profile_ref)
             VALUES('reconcile',$2::uuid::text,'synthetic-supply-reentry',$1,$2,$3) RETURNING change_ref",
        )
        .bind(dossier::DOMAIN)
        .bind(note.work)
        .bind(note.profile)
        .fetch_one(self.db.pool())
        .await
        .unwrap();
        assert_eq!(
            schedule::tick_changes(&self.db, dossier::DOMAIN, &[change])
                .await
                .unwrap(),
            1
        );
        let last_change: Uuid =
            sqlx::query_scalar("SELECT last_change FROM insights_research_need WHERE need_ref=$1")
                .bind(need)
                .fetch_one(self.db.pool())
                .await
                .unwrap();
        assert_eq!(last_change, change);
    }

    pub async fn consume(&self) {
        schedule::tick(&self.db, Some(dossier::DOMAIN))
            .await
            .unwrap();
    }

    pub async fn head(&self, note: &Note, slot: &str) -> Option<Head> {
        sqlx::query_as(
            "SELECT r.revision_ref,r.object_ref,r.previous_revision_ref,r.state,r.payload
             FROM insights_research_brief_item b JOIN insights_research_revision r USING(revision_ref,object_ref)
             WHERE b.profile_ref=$1 AND b.slot=$2",
        )
        .bind(note.profile)
        .bind(slot)
        .fetch_optional(self.db.pool())
        .await
        .unwrap()
        .map(|(revision_ref, object_ref, previous_revision_ref, state, payload)| Head {
            revision_ref,
            object_ref,
            previous_revision_ref,
            state,
            payload,
        })
    }

    pub async fn watermarks(&self) -> Value {
        sqlx::query_scalar(
            "SELECT jsonb_build_object(
             'model',(SELECT count(*) FROM linggan_model_invocation),
             'egress',(SELECT count(*) FROM linggan_model_egress_event),
             'ai_command',(SELECT count(*) FROM linggan_ai_command),
             'ai_batch',(SELECT count(*) FROM linggan_ai_batch),
             'ai_item',(SELECT count(*) FROM linggan_ai_batch_item),
             'ai_return',(SELECT count(*) FROM linggan_ai_returned_response),
             'collection',(SELECT count(*) FROM collection_work_order),
             'capture',(SELECT count(*) FROM linggan_runtime_capture_package),
             'approval',(SELECT count(*) FROM insights_research_dispatch_approval),
             'dispatch',(SELECT count(*) FROM insights_research_dispatch_job),
             'work_job',(SELECT count(*) FROM insights_research_work_task_job),
             'reservation',(SELECT count(*) FROM insights_research_dispatch_reservation),
             'receipt',(SELECT count(*) FROM insights_research_dispatch_receipt),
             'cost',(SELECT count(*) FROM insights_research_dispatch_cost),
             'need',(SELECT count(*) FROM insights_research_need),
             'demand',(SELECT count(*) FROM insights_research_demand),
             'fulfillment',(SELECT count(*) FROM insights_research_fulfillment)
            )",
        )
        .fetch_one(self.db.pool())
        .await
        .unwrap()
    }

    pub async fn research_rows(&self) -> (i64, i64, i64, i64, i64) {
        sqlx::query_as(
            "SELECT (SELECT count(*) FROM insights_research_revision),
                    (SELECT count(*) FROM insights_research_dependency),
                    (SELECT count(*) FROM insights_research_provenance),
                    (SELECT count(*) FROM insights_research_source_version),
                    (SELECT count(*) FROM insights_research_event)",
        )
        .fetch_one(self.db.pool())
        .await
        .unwrap()
    }

    pub async fn preserved_provenance(&self, head: &Head, key: &str) -> Vec<Value> {
        sqlx::query_scalar(
            "SELECT to_jsonb(p)-'revision_ref'-'verified_at' FROM insights_research_provenance p
             WHERE p.revision_ref=$1 AND p.fragment_key=$2 ORDER BY p.binding_ref,p.result_ref",
        )
        .bind(head.revision_ref)
        .bind(key)
        .fetch_all(self.db.pool())
        .await
        .unwrap()
    }

    pub async fn preserved_dependencies(&self, head: &Head, key: &str) -> Vec<Value> {
        sqlx::query_scalar(
            "SELECT to_jsonb(d)-'revision_ref'-'edge_ref' FROM insights_research_dependency d
             WHERE d.revision_ref=$1 AND d.fragment_key=$2 ORDER BY d.group_key,d.evidence_ref",
        )
        .bind(head.revision_ref)
        .bind(key)
        .fetch_all(self.db.pool())
        .await
        .unwrap()
    }
}

pub async fn member(db: &Database, email: &str, role: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
         VALUES(gen_random_uuid(),$1,'合成成员',$2,'active','fixture',scope_001_now()) RETURNING member_ref",
    )
    .bind(email)
    .bind(role)
    .fetch_one(db.pool())
    .await
    .unwrap()
}

async fn submit(db: &Database, external: &str, title: &str, body: &str, time: &str) -> Uuid {
    submit_by(db, external, &format!("synthetic-{external}"), title, body, time).await
}

async fn submit_by(
    db: &Database,
    external: &str,
    author_id: &str,
    title: &str,
    body: &str,
    time: &str,
) -> Uuid {
    dossier::fixture::submit_package_at(
        db,
        "content_detail",
        json!({"contentExternalId":external}),
        json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":external},
            "payload":{"title":title,"bodyText":body,"authorId":author_id,
            "likeCount":305,"collectCount":10,"commentCount":17}}),
        time,
    )
    .await
}

async fn material(db: &Database, package: Uuid) -> Uuid {
    sqlx::query_scalar(
        "SELECT material_ref FROM linggan_material_content_detail WHERE package_ref=$1",
    )
    .bind(package)
    .fetch_one(db.pool())
    .await
    .unwrap()
}

pub fn citation(kind: &str, material: Uuid, raw: &str, quote: &str) -> Value {
    let start = raw[..raw.find(quote).unwrap()].chars().count();
    let digest = content_hash(raw);
    json!({"id":kind,"source_ref":material,"source_table":"content_detail",
           "material_version":observation_version(kind,material,&digest),"digest":digest,
           "start":start,"end":start+quote.chars().count(),"quote":quote})
}

pub fn fragment(key: &str, text: &str, citations: &[Value]) -> Value {
    json!({"key":key,"text":text,"citations":citations})
}

pub fn subject(note: &Note) -> Value {
    fragment(
        "core_subject",
        "标题提出核对当日任务，正文起句回到学校发出的通知。",
        &[
            citation("title", note.material, TITLE, TITLE),
            citation("body", note.material, BODY, "先看老师的通知"),
        ],
    )
}

pub fn delivery(note: &Note) -> Value {
    fragment(
        "core_delivery",
        "正文列出把作业按科目写出并在结尾核查的做法。",
        &[citation("body", note.material, BODY, "按科目列出待办")],
    )
}

pub fn construction(note: &Note) -> Value {
    fragment(
        "core_construction",
        "正文从教师通知写到最后核对交付时间。",
        &[
            citation("body", note.material, BODY, "先看老师的通知"),
            citation("body", note.material, BODY, "末尾核对交付时间"),
        ],
    )
}

pub fn slot(note: &Note, name: &str, expected: Option<Uuid>, fragments: &[Value]) -> Value {
    json!({"work_ref":note.work,"profile_ref":note.profile,"slot":name,
           "expected_revision_ref":expected,"fragments":fragments})
}

/// Build a genuine partial P13 head through the existing publisher using a saved synthetic receipt.
pub async fn old_subject(proof: &Proof, note: &Note) -> Uuid {
    let (snapshot, packet) = saved::text_packet(&proof.db, dossier::DOMAIN, note.work).await;
    let model = saved::model(&proof.db).await;
    let batch = saved::seed_core(&proof.db, dossier::DOMAIN, model, &snapshot, &packet).await;
    let title = snapshot
        .texts
        .iter()
        .find(|part| part.kind == "title")
        .unwrap();
    // A legacy provision cites only the title. Its saved draft is admissible but the P13
    // projection only treats a provision with body evidence as a core delivery.
    let draft = json!({
      "core":{
        "summary":{"text":"旧摘要提出合成作业题。","unitIds":["topic","provision"]},
        "contentType":"practical_guide","mainTopicUnitId":"topic",
        "knowledgeUnits":[
          {"id":"topic","unitType":"discussion","statement":"旧摘要讨论怎样核对今天的任务。",
           "assertionKind":"observation","speakerRole":"author","evidenceRefs":["title"]},
          {"id":"provision","unitType":"provision","statement":"旧例仅展示核对任务的标题。",
           "assertionKind":"observation","speakerRole":"author","evidenceRefs":["title"]}
        ],"candidateLabels":[]
      },
      "imageContributions":[],
      "evidenceCandidates":{"text":[{"id":"title","inputCitationId":title.citation_id,"quote":title.text}],"vision":[]}
    });
    let result = accept(
        draft,
        &snapshot,
        &Generation {
            analysis_ref: batch.reference,
            skill_version_ref: "none".into(),
            prompt_version_ref: "synthetic-direct-append-existing".into(),
            model_config_ref: batch.task_config.to_string(),
            provider_returned_model: "synthetic-saved-supply".into(),
            created_at: snapshot.material_as_of.clone(),
        },
    )
    .unwrap();
    let mut tx = proof.db.pool().begin().await.unwrap();
    let invocation = batch.settle(&mut tx, dossier::DOMAIN).await;
    sqlx::query(
        "INSERT INTO linggan_content_understanding_result(request_ref,work_ref,
           material_snapshot_identity,method_version,invocation_ref,result)
         VALUES($1,$2,$3,'content-understanding.l1.v1',$4,$5)",
    )
    .bind(batch.reference)
    .bind(note.work)
    .bind(&snapshot.material_snapshot_identity)
    .bind(invocation)
    .bind(result)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    proof.consume().await;
    invocation
}
