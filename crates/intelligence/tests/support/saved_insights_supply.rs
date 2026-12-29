//! Synthetic historical supplier records for isolated PostgreSQL tests.
//! Inserts preserved input, queue and receipt records without a runnable producer.
#![allow(dead_code)] // Unit and integration tests consume different fixture subsets.

use linggan_intelligence::{
    ai_foundation::batch_store::InputRef,
    content_understanding::{Generation, Snapshot, TextSource, accept},
};
use linggan_storage_postgres::Database;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

const METHOD: &str = "content-understanding.l1.v1";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TextPacket {
    snapshot: Snapshot,
    inventory: Vec<Value>,
    coverage: Value,
}

pub(crate) fn digest(value: &str) -> String {
    linggan_evidence::creator_discovery::hash(value)
}

pub(crate) async fn model(db: &Database) -> Uuid {
    let (connection, version, model, config) = (
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
    );
    sqlx::query("INSERT INTO linggan_model_connection(connection_ref,revision) VALUES($1,1)")
        .bind(connection)
        .execute(db.pool())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO linggan_model_connection_version(version_ref,connection_ref,revision,
          name,api,base_url,local_endpoint,secret_ref)
        VALUES($1,$2,1,'SYNTHETIC saved supply','openai-completions','http://127.0.0.1:1',true,$3)",
    )
    .bind(version)
    .bind(connection)
    .bind(Uuid::new_v4())
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_model_entry(model_ref,connection_version_ref,model_id,origin)
        VALUES($1,$2,'synthetic-saved-supply','manual')",
    )
    .bind(model)
    .bind(version)
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_model_config(config_ref,model_ref,input_token_limit,
         output_token_limit,timeout_seconds,max_attempts) VALUES($1,$2,8192,1024,30,1)",
    )
    .bind(config)
    .bind(model)
    .execute(db.pool())
    .await
    .unwrap();
    config
}

pub(crate) async fn text_packet(db: &Database, domain: Uuid, work: Uuid) -> (Snapshot, Value) {
    let mut tx = db.pool().begin().await.unwrap();
    let allowed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM insights_research_usage
        WHERE domain_ref=$1 AND content_public_ref=$2)",
    )
    .bind(domain)
    .bind(work)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(allowed);
    let cutoff = linggan_evidence::research_dossier::cutoff_in(&mut tx, None)
        .await
        .unwrap();
    let dossier = linggan_evidence::research_dossier::read_in(&mut tx, &[work], &cutoff)
        .await
        .unwrap()
        .remove(&work)
        .unwrap();
    tx.commit().await.unwrap();
    assert!(dossier.media_inventory.is_empty());
    let texts: Vec<_> = dossier
        .fragments
        .iter()
        .filter(|row| {
            matches!(
                row.field.as_str(),
                "title" | "native_title" | "body" | "tags"
            ) && !row.text.trim().is_empty()
        })
        .map(|row| {
            let mut structure = row.structure.clone();
            if let Some(fields) = structure.as_object_mut() {
                fields.remove("text");
            }
            TextSource {
                citation_id: row.fragment_id.clone(),
                source_ref: row.source_ref,
                source_version: row.source_version.clone(),
                start: row.start,
                text: row.text.clone(),
                speaker: row.speaker.clone(),
                structure,
                issues: row.issues.clone(),
                kind: if row.field == "native_title" {
                    "title".into()
                } else {
                    row.field.clone()
                },
            }
        })
        .collect();
    let included_kinds: std::collections::BTreeSet<_> =
        texts.iter().map(|row| row.kind.clone()).collect();
    let mut coverage = dossier.coverage.clone();
    let coverage_mode = text_coverage_mode(&dossier);
    let identity = digest(
        &json!([
            "content-understanding.material.v1",
            work,
            texts,
            [],
            coverage["imageInventory"]["expectedPages"],
            coverage_mode,
        ])
        .to_string(),
    );
    coverage["materialReadiness"] = json!(
        linggan_evidence::research_dossier::l1_material_readiness(&dossier)
    );
    let packet = TextPacket {
        snapshot: Snapshot {
            work_ref: work,
            material_snapshot_identity: identity,
            material_as_of: cutoff,
            included_kinds: included_kinds.into_iter().collect(),
            coverage_mode: coverage_mode.into(),
            texts,
            images: vec![],
        },
        inventory: vec![],
        coverage,
    };
    (packet.snapshot.clone(), json!(packet))
}

fn text_coverage_mode(
    dossier: &linggan_evidence::research_dossier::ResearchDossier,
) -> &'static str {
    if dossier.coverage["imageInventory"]["expectedPages"].as_u64() == Some(0)
        && dossier
            .materials
            .iter()
            .filter(|material| material["kind"] != "image")
            .all(|material| {
                let source_state = material["sourceState"].as_str();
                if material["kind"] == "audio" {
                    matches!(source_state, Some("not_applicable" | "known_empty"))
                        || (source_state == Some("present")
                            && material["currentRevisionRef"].is_string())
                } else {
                    !matches!(
                        source_state,
                        Some("not_acquired" | "restricted" | "unavailable")
                    )
                }
            })
    {
        "complete"
    } else {
        "partial"
    }
}

pub(crate) struct Batch {
    pub reference: Uuid,
    pub batch: Uuid,
    pub item: Uuid,
    pub task_config: Uuid,
}

impl Batch {
    pub(crate) async fn seed(
        tx: &mut Transaction<'_, Postgres>,
        model: Uuid,
        task: &str,
        reference: Uuid,
        input: InputRef,
        hash: &str,
    ) -> Self {
        let batch = Uuid::new_v4();
        let item = Uuid::new_v4();
        let task_config = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO linggan_ai_task_config(task_config_ref,task_key,model_config_ref,
            execution_contract,material_columns,budget_mode,origin)
            SELECT $1,task_key,$2,handler_contract,'[]','unlimited','seed'
            FROM linggan_ai_task WHERE task_key=$3",
        )
        .bind(task_config)
        .bind(model)
        .bind(task)
        .execute(&mut **tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO linggan_ai_command(command_ref,operation,payload,receipt)
            VALUES($1,'synthetic_historical_fixture',$2,$3)",
        )
        .bind(reference)
        .bind(json!({"task":task}))
        .bind(json!({"batchRef":batch}))
        .execute(&mut **tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO linggan_ai_batch(batch_ref,task_key,task_config_ref,kind,
            inputs_sha256,item_count,command_ref) VALUES($1,$2,$3,'automatic',$4,1,$5)",
        )
        .bind(batch)
        .bind(task)
        .bind(task_config)
        .bind(hash)
        .bind(reference)
        .execute(&mut **tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO linggan_ai_batch_item(item_ref,batch_ref,position,item_key,input_ref)
            VALUES($1,$2,0,$3,$4)",
        )
        .bind(item)
        .bind(batch)
        .bind(reference.to_string())
        .bind(json!(input))
        .execute(&mut **tx)
        .await
        .unwrap();
        Self {
            reference,
            batch,
            item,
            task_config,
        }
    }

    pub(crate) async fn settle(&self, tx: &mut Transaction<'_, Postgres>, domain: Uuid) -> Uuid {
        self.settle_receipt(tx, domain, None).await
    }

    async fn settle_receipt(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        domain: Uuid,
        egress: Option<Uuid>,
    ) -> Uuid {
        let invocation = Uuid::new_v4();
        sqlx::query("INSERT INTO linggan_model_invocation(invocation_ref,connection_version_ref,
             model_ref,config_ref,operation,request_hash,state,reserved_tokens,charged_tokens,
             input_tokens,output_tokens,result,finished_at,task_key,task_config_ref,batch_ref,
             budget_domain_ref,dispatch_state,round_no,egress_event_ref)
            SELECT $1,m.connection_version_ref,m.model_ref,c.model_config_ref,'analyze',$2,
             'succeeded',512,160,128,32,'{\"syntheticHistoricalFixture\":true}',
             scope_001_now(),c.task_key,c.task_config_ref,$3,$5,'started',1,$6
            FROM linggan_ai_task_config c JOIN linggan_model_config cfg ON cfg.config_ref=c.model_config_ref
            JOIN linggan_model_entry m ON m.model_ref=cfg.model_ref WHERE c.task_config_ref=$4")
            .bind(invocation).bind(digest(&self.reference.to_string())).bind(self.batch)
            .bind(self.task_config).bind(domain).bind(egress).execute(&mut **tx).await.unwrap();
        // Load the historical terminal item directly. Only this update bypasses the live
        // lease transition, which would otherwise require a now-retired producer to run.
        sqlx::query("SET LOCAL session_replication_role='replica'")
            .execute(&mut **tx)
            .await
            .unwrap();
        sqlx::query(
            "UPDATE linggan_ai_batch_item_control i SET state='succeeded',
            finished_at=scope_001_now(),usable=true,attempt_count=1,invocation_ref=$2,
            executed_config_ref=c.task_config_ref,executed_skill_version_ref=c.skill_version_ref,
            execution_contract=c.execution_contract,output='{\"syntheticHistoricalFixture\":true}'
            FROM linggan_ai_task_config c WHERE i.item_ref=$1 AND c.task_config_ref=$3",
        )
        .bind(self.item)
        .bind(invocation)
        .bind(self.task_config)
        .execute(&mut **tx)
        .await
        .unwrap();
        sqlx::query("SET LOCAL session_replication_role='origin'")
            .execute(&mut **tx)
            .await
            .unwrap();
        let round: Option<Uuid> = sqlx::query_scalar("SELECT linggan_ai_evaluate_next_round($1)")
            .bind(self.batch)
            .fetch_one(&mut **tx)
            .await
            .unwrap();
        assert!(round.is_some());
        invocation
    }
}

pub(crate) async fn seed_core(
    db: &Database,
    domain: Uuid,
    model: Uuid,
    snapshot: &Snapshot,
    manifest: &Value,
) -> Batch {
    let mut tx = db.pool().begin().await.unwrap();
    let reference = Uuid::new_v4();
    let hash = digest(&manifest.to_string());
    let batch = Batch::seed(
        &mut tx,
        model,
        "content_understanding",
        reference,
        InputRef::ContentUnderstanding {
            collection_run_ref: None,
            request_ref: reference,
        },
        &hash,
    )
    .await;
    sqlx::query("INSERT INTO linggan_content_understanding_request(request_ref,command_ref,domain_ref,
        work_ref,material_snapshot_identity,method_version,knowledge_cutoff,input_hash,input_manifest,
        task_config_ref,batch_ref,item_ref) VALUES($1,$1,$2,$3,$4,$5,$6::text::timestamptz,$7,$8,$9,$10,$11)")
        .bind(reference).bind(domain).bind(snapshot.work_ref).bind(&snapshot.material_snapshot_identity)
        .bind(METHOD).bind(&snapshot.material_as_of).bind(hash).bind(manifest)
        .bind(batch.task_config).bind(batch.batch).bind(batch.item)
        .execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    batch
}

pub(crate) async fn publish_core(
    db: &Database,
    domain: Uuid,
    batch: &Batch,
    snapshot: &Snapshot,
) -> Uuid {
    publish_core_receipt(db, domain, batch, snapshot, false).await
}

pub(crate) async fn publish_core_with_egress(
    db: &Database,
    domain: Uuid,
    batch: &Batch,
    snapshot: &Snapshot,
) -> Uuid {
    publish_core_receipt(db, domain, batch, snapshot, true).await
}

async fn publish_core_receipt(
    db: &Database,
    domain: Uuid,
    batch: &Batch,
    snapshot: &Snapshot,
    with_egress: bool,
) -> Uuid {
    let body = snapshot
        .texts
        .iter()
        .find(|source| source.kind == "body")
        .unwrap();
    let title = snapshot
        .texts
        .iter()
        .find(|source| source.kind == "title")
        .unwrap();
    let draft = json!({
        "core":{
            "summary":{"text":"合成内容理解与核对步骤。","unitIds":["u2","u3"]},
            "contentType":"practical_guide","mainTopicUnitId":"u2",
            "knowledgeUnits":[
                {"id":"u2","unitType":"discussion","statement":"原作讨论合成核对流程。","assertionKind":"observation","speakerRole":"author","evidenceRefs":["ev_title"]},
                {"id":"u3","unitType":"provision","statement":"先摆出材料，再按步骤核对。","assertionKind":"observation","speakerRole":"author","evidenceRefs":["ev_body"]}
            ],"candidateLabels":[]
        },"imageContributions":[],
        "evidenceCandidates":{"text":[
            {"id":"ev_title","inputCitationId":title.citation_id,"quote":title.text},
            {"id":"ev_body","inputCitationId":body.citation_id,"quote":body.text}
        ],"vision":[]}
    });
    let mut tx = db.pool().begin().await.unwrap();
    let egress = if with_egress {
        Some(sqlx::query_scalar(
            "INSERT INTO linggan_model_egress_event(event_ref,endpoint_ref,task_key,material_class,allowed,actor_kind,reason)
             SELECT gen_random_uuid(),ep.endpoint_ref,tc.task_key,'note_material',true,'human','Synthetic historical test receipt'
             FROM linggan_ai_task_config tc JOIN linggan_model_config c ON c.config_ref=tc.model_config_ref
             JOIN linggan_model_entry m USING(model_ref)
             JOIN linggan_ai_connection_endpoint ep ON ep.version_ref=m.connection_version_ref
             WHERE tc.task_config_ref=$1 RETURNING event_ref",
        ).bind(batch.task_config).fetch_one(&mut *tx).await.unwrap())
    } else {
        None
    };
    let invocation = batch.settle_receipt(&mut tx, domain, egress).await;
    let result = accept(
        draft,
        snapshot,
        &Generation {
            analysis_ref: batch.reference,
            skill_version_ref: "none".into(),
            prompt_version_ref: "synthetic-historical".into(),
            model_config_ref: batch.task_config.to_string(),
            provider_returned_model: "synthetic-saved-supply".into(),
            created_at: snapshot.material_as_of.clone(),
        },
    )
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_content_understanding_result(request_ref,work_ref,
        material_snapshot_identity,method_version,invocation_ref,result) VALUES($1,$2,$3,$4,$5,$6)",
    )
    .bind(batch.reference)
    .bind(snapshot.work_ref)
    .bind(&snapshot.material_snapshot_identity)
    .bind(METHOD)
    .bind(invocation)
    .bind(result)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    invocation
}
