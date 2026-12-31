#![allow(dead_code, unused_imports)]
//! Canonical preparation and live saved-source readers against an owned PostgreSQL.
//! Accepted decisions below are explicit SYNTHETIC fixtures, never provider output.
//! No retired scheduler, model secret, adapter process, or real model is invoked.
#[path = "../../../../evidence/tests/support/research_dossier_fixture.rs"]
pub(crate) mod dossier_fixture;
use crate::topic_map_research as research;
use crate::{
    topic_map::{self, TopicMapCommand},
    topic_map_research_analysis as analysis,
};
pub(crate) use dossier_fixture::fixture;
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;
pub(crate) const D: Uuid = dossier_fixture::DOMAIN;

pub(crate) async fn setup(name: &str) -> (Database, Uuid) {
    let db = fixture::proof_database(name).await;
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
    sqlx::query("INSERT INTO linggan_model_connection_version(version_ref,connection_ref,revision,name,api,base_url,local_endpoint,secret_ref) VALUES($1,$2,1,'SYNTHETIC reader fixture','openai-completions','http://127.0.0.1:1',true,$3)")
        .bind(version).bind(connection).bind(Uuid::new_v4()).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_model_entry(model_ref,connection_version_ref,model_id,origin) VALUES($1,$2,'synthetic-saved-source','manual')")
        .bind(model).bind(version).execute(db.pool()).await.unwrap();
    let capability = seed_capacity(&db, model).await;
    sqlx::query("INSERT INTO linggan_model_config(config_ref,model_ref,capability_ref,input_token_limit,output_token_limit,timeout_seconds,max_attempts) VALUES($1,$2,$3,65536,1000,30,1)")
        .bind(config).bind(model).bind(capability).execute(db.pool()).await.unwrap();
    (db, config)
}
pub(super) async fn seed_capacity(db: &Database, model: Uuid) -> Uuid {
    let capability = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_model_capability(capability_ref,identity_ref,endpoint_ref,source_kind,source_version,context_tokens,max_output_tokens,max_timeout_seconds,thinking_levels,compat,thinking_level_map,output_mode) SELECT $1,identity.identity_ref,endpoint.endpoint_ref,'manual','SYNTHETIC saved-reader fixture, not provider qualification',131072,8192,60,'[\"off\",\"high\"]','{}','{}','prompt_only' FROM linggan_model_entry model JOIN linggan_model_connection_version connection ON connection.version_ref=model.connection_version_ref JOIN linggan_ai_model_identity identity ON identity.connection_ref=connection.connection_ref AND identity.model_id=model.model_id JOIN linggan_ai_connection_endpoint endpoint ON endpoint.version_ref=connection.version_ref WHERE model.model_ref=$2")
        .bind(capability).bind(model).execute(db.pool()).await.unwrap();
    capability
}
pub(super) async fn synthetic_citation_config(
    db: &Database,
    original: Uuid,
    selector: &str,
) -> Uuid {
    let (model, config) = (Uuid::new_v4(), Uuid::new_v4());
    sqlx::query("INSERT INTO linggan_model_entry(model_ref,connection_version_ref,model_id,origin) SELECT $1,m.connection_version_ref,$3,'manual' FROM linggan_model_entry m JOIN linggan_model_config c USING(model_ref) WHERE c.config_ref=$2")
        .bind(model).bind(original).bind(selector).execute(db.pool()).await.unwrap();
    let capability = seed_capacity(db, model).await;
    sqlx::query("INSERT INTO linggan_model_config(config_ref,model_ref,capability_ref,input_token_limit,output_token_limit,timeout_seconds,max_attempts) SELECT $1,$2,$4,input_token_limit,output_token_limit,timeout_seconds,max_attempts FROM linggan_model_config WHERE config_ref=$3")
        .bind(config).bind(model).bind(original).bind(capability).execute(db.pool()).await.unwrap();
    config
}
pub(super) async fn tail_fixture_config(db: &Database, original: Uuid) -> Uuid {
    synthetic_citation_config(db, original, "synthetic-topic-map-cite-tail").await
}
pub(super) async fn work(db: &Database, id: &str, body: &str) -> Uuid {
    work_at(db, id, "", body, 10, "2026-08-28T10:00:00Z").await
}
pub(crate) async fn work_at(
    db: &Database,
    id: &str,
    title: &str,
    body: &str,
    likes: i64,
    observed: &str,
) -> Uuid {
    let package=fixture::submit_package_at(db,"content_detail",json!({"contentExternalId":id}),json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":id},"payload":{"title":title,"bodyText":body,"authorId":"synthetic-creator","likes":likes}}),observed).await;
    let work: Uuid = sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE content_external_id=$1",
    )
    .bind(id)
    .fetch_one(db.pool())
    .await
    .unwrap();
    sqlx::query("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref) VALUES($1,$2,$3,'primary','legacy_domain_migration',$4) ON CONFLICT DO NOTHING")
        .bind(Uuid::new_v4()).bind(work).bind(D).bind(package).execute(db.pool()).await.unwrap();
    work
}

pub(super) async fn projected_research(db: &Database, work: Uuid) -> Value {
    let snapshot = topic_map::read_topic_map(
        db,
        &topic_map::TopicMapQuery {
            domain_ref: Some(D),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    snapshot
        .works
        .into_iter()
        .find(|candidate| candidate.work_ref == work)
        .expect("work remains in the current domain")
        .research
        .expect("qualified frozen research remains projected")
}
pub(crate) mod comments {
    use super::*;
    async fn insert(
        db: &Database,
        note: &str,
        id: &str,
        parent: Option<&str>,
        body: &str,
        author: Option<&str>,
        observed: &str,
    ) -> Uuid {
        let kind = if parent.is_some() { "reply" } else { "comment" };
        let capability = if parent.is_some() {
            "replies"
        } else {
            "comments"
        };
        let mut payload = json!({"commentId":id,"noteId":note,"text":body});
        if let Some(parent) = parent {
            payload["rootCommentId"] = json!(parent);
            payload["parentCommentId"] = json!(parent);
        }
        if let Some(author) = author {
            payload["authorId"] = json!(author);
        }
        let package=fixture::submit_package_at(db,capability,json!({"contentExternalId":note}),json!({"kind":kind,"sourceObject":{"platform":"xhs","type":"content","externalId":note},"payload":payload}),observed).await;
        sqlx::query_scalar("SELECT material_ref FROM linggan_material_comment WHERE package_ref=$1")
            .bind(package)
            .fetch_one(db.pool())
            .await
            .unwrap()
    }
    pub(crate) async fn comment_with_author(
        db: &Database,
        note: &str,
        id: &str,
        body: &str,
        author: Option<&str>,
        observed: &str,
    ) -> Uuid {
        insert(db, note, id, None, body, author, observed).await
    }
    pub(crate) async fn reply_with_author(
        db: &Database,
        note: &str,
        id: &str,
        parent: &str,
        body: &str,
        author: Option<&str>,
        observed: &str,
    ) -> Uuid {
        insert(db, note, id, Some(parent), body, author, observed).await
    }
}

pub(super) async fn seed_research_inputs(db: &Database, config: Uuid, works: &[Uuid]) {
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_model_invocation")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let inputs = research::load_inputs_for_works(db, D, config, works)
        .await
        .unwrap();
    assert_eq!(inputs.len(), works.len());
    let run = Uuid::new_v4();
    let command = Uuid::new_v4();
    let cutoff = research::manifest_as_of(&research::reference_manifest(&inputs[0]))
        .unwrap()
        .to_owned();
    let mut tx = db.pool().begin().await.unwrap();
    sqlx::query("INSERT INTO linggan_ai_command(command_ref,operation,payload,receipt) VALUES($1,'SYNTHETIC_ACCEPTED_SOURCE','{}','{}')").bind(command).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO linggan_topic_research_run(run_ref,command_ref,domain_ref,work_refs,knowledge_cutoff,configurations) VALUES($1,$2,$3,$4,$5::timestamptz,$6)").bind(run).bind(command).bind(D).bind(works).bind(cutoff).bind(json!([config,config,config,config])).execute(&mut *tx).await.unwrap();
    for input in inputs {
        for window in research::research_windows(&input) {
            let manifest = research::reference_manifest(&window);
            assert_eq!(manifest["inputContract"], research::INPUT_CONTRACT);
            for fragment in manifest["fragments"].as_array().unwrap() {
                assert!(fragment.get("text").is_none());
                assert!(fragment["asOf"].as_str().is_some());
                assert!(fragment["blockRef"].as_str().is_some());
            }
            sqlx::query("INSERT INTO linggan_topic_research_window(window_ref,run_ref,work_ref,input_hash,input_refs) VALUES($1,$2,$3,$4,$5)").bind(Uuid::new_v4()).bind(run).bind(input.work.work_ref).bind(&window.hash).bind(manifest).execute(&mut *tx).await.unwrap();
        }
    }
    tx.commit().await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM linggan_model_invocation")
            .fetch_one(db.pool())
            .await
            .unwrap(),
        before
    );
}

pub(super) async fn seed_all_accepted(db: &Database) {
    let tasks:Vec<Uuid>=sqlx::query_scalar("SELECT w.window_ref FROM linggan_topic_research_window w WHERE NOT EXISTS(SELECT 1 FROM linggan_topic_research_result r WHERE r.window_ref=w.window_ref) ORDER BY w.created_at,w.window_ref")
        .fetch_all(db.pool()).await.unwrap();
    for task in tasks {
        seed_accepted_source_task(db, task).await;
    }
}

/// Test-only construction of an already accepted decision. Production scheduling
/// remains retired; this fixture proves input identity, persistence, and readers.
pub(super) async fn seed_accepted_source_task(db: &Database, task: Uuid) {
    let row=sqlx::query("SELECT task.work_ref AS work_public_ref,task.input_refs,run.run_ref,(run.configurations->>0)::uuid AS config_ref,config.config_ref AS model_config_ref,model.model_id FROM linggan_topic_research_window task JOIN linggan_topic_research_run run USING(run_ref) LEFT JOIN linggan_ai_task_config ai_config ON ai_config.task_config_ref=(run.configurations->>0)::uuid JOIN linggan_model_config config ON config.config_ref=COALESCE(ai_config.model_config_ref,(run.configurations->>0)::uuid) JOIN linggan_model_entry model ON model.model_ref=config.model_ref WHERE task.window_ref=$1")
        .bind(task).fetch_one(db.pool()).await.unwrap();
    let work: Uuid = row.get("work_public_ref");
    let config: Uuid = row.get("config_ref");
    let mode: String = row.get("model_id");
    let manifest: Value = row.get("input_refs");
    let inputs = research::load_inputs_for_works_at(
        db,
        D,
        config,
        &[work],
        research::manifest_as_of(&manifest).unwrap(),
    )
    .await
    .unwrap();
    let input = research::restore_scoped_window(&inputs, work, &manifest)
        .expect("current canonical preparation must restore exact frozen fixture");
    let primary = if mode == "synthetic-topic-map-cite-linked-reply" {
        let child = input
            .comment_study
            .as_array()
            .unwrap()
            .iter()
            .find(|c| {
                c["parentFragmentIds"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty())
            })
            .unwrap();
        input
            .fragments
            .iter()
            .find(|f| Some(f.fragment_id.as_str()) == child["fragmentId"].as_str())
            .unwrap()
    } else if mode == "synthetic-topic-map-cite-tail" {
        input
            .fragments
            .iter()
            .filter(|f| research::is_research_evidence(f))
            .max_by_key(|f| f.end)
            .unwrap()
    } else {
        input
            .fragments
            .iter()
            .find(|f| research::is_research_evidence(f))
            .unwrap()
    };
    let end = primary.end;
    let start = if mode == "synthetic-topic-map-cite-tail" {
        end.saturating_sub(1000).max(primary.start)
    } else {
        primary.start
    };
    let citation = analysis::Citation {
        fragment_id: primary.fragment_id.clone(),
        start,
        end,
    };
    let sustain = primary.text.contains("SUSTAIN_ONLY");
    let definition = if sustain {
        "练习已经开始以后维持注意与持续执行的困难及支持"
    } else {
        "安排并开始一次具体练习或实践的行动、困难与支持方式"
    };
    let label = if sustain {
        "合成持续练习"
    } else {
        "合成实践启动"
    };
    let mut output:analysis::ResearchOutput=serde_json::from_value(json!({
        "contract":analysis::EXTRACT_CONTRACT,"outcome":"analyzed",
        "discussions":[{"label":label,"topicRef":null,"evidence":[citation],"statement":"SYNTHETIC：此单元仅验证已冻结引文的保存和重开", "definition":definition,"inclusionCriteria":["合成材料明确包含本单元实践问题"],"exclusionCriteria":["没有对应实践问题的其他材料"],"speakerRole":analysis::fragment_role(primary),"evidenceRole":"support","rationale":"SYNTHETIC / NOT EVIDENCE"}],
        "scenes":[],"journey":{"mainStage":"unclear","involvedStages":[],"overlays":[],"path":"unknown","rationale":"SYNTHETIC / NOT EVIDENCE","evidence":[]},"responseMatches":[],
        "angles":[{"label":"合成保存来源","title":"合成完整来源角度","answerTask":"验证冻结来源可重开","evidence":[citation]}],"productOpportunities":[],"limitations":["SYNTHETIC accepted-record fixture, not production model execution"]
    })).unwrap();
    if input.coverage["core"]["knowledgeUnits"].as_array().is_some_and(|u| u.len()==5) {
        let mut second = output.discussions[0].clone();
        second.statement = "旧 v1 抽取产生的另一条讨论".into();
        output.discussions.push(second);
    }
    analysis::validate_output(&output, &input.fragments, &[]).unwrap();
    analysis::validate_context_links(&output, &input.fragments, &input.comment_study).unwrap();
    let units = crate::topic_map_core::units(&input, &output);
    let unavailable = crate::topic_map_core::unavailable_definitions(db, Some(D))
        .await
        .unwrap();
    let mut candidates:Vec<Value>=sqlx::query("SELECT topic_ref,definition_ref,display_name,definition_text FROM linggan_topic_definition definition JOIN linggan_topic_map_concept_rule rule USING(definition_ref) WHERE rule.domain_ref=$1 ORDER BY definition.created_at,definition.definition_ref")
        .bind(D).fetch_all(db.pool()).await.unwrap().into_iter()
        .filter(|row|!unavailable.contains(&row.get::<Uuid,_>("definition_ref")))
        .map(|row|json!({"topicRef":row.get::<Uuid,_>("topic_ref"),"definitionRef":row.get::<Uuid,_>("definition_ref"),"label":row.get::<String,_>("display_name"),"definition":row.get::<String,_>("definition_text")})).collect();
    let invocation = Uuid::new_v4();
    let request_hash =
        linggan_evidence::creator_discovery::hash(&format!("synthetic:{invocation}"));
    let mut tx = db.pool().begin().await.unwrap();
    sqlx::query("INSERT INTO linggan_model_invocation(invocation_ref,connection_version_ref,model_ref,config_ref,operation,request_hash,state,reserved_tokens,charged_tokens,result,finished_at) SELECT $1,model.connection_version_ref,model.model_ref,$2,'analyze',$3,'succeeded',0,0,$4,scope_001_now() FROM linggan_model_config config JOIN linggan_model_entry model USING(model_ref) WHERE config.config_ref=$2")
        .bind(invocation).bind(row.get::<Uuid,_>("model_config_ref")).bind(&request_hash).bind(json!({"synthetic":true,"fixture":"SYNTHETIC / NOT EVIDENCE; no provider call"})).execute(&mut *tx).await.unwrap();
    // This fixture reconstructs a previously stored v1 research-created definition for
    // historical source-withdrawal tests. New production assignments only select definitions.
    let mut created_definition = None;
    let selected = if let Some(row) = candidates.iter().find(|c| c["definition"] == definition) {
        row.clone()
    } else {
        let (topic, def, receipt) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        sqlx::query("INSERT INTO linggan_topic_workspace(topic_ref,domain_key,canonical_key) VALUES($1,$2,$3)").bind(topic).bind(format!("domain-{}",D.simple())).bind(topic.to_string()).execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO linggan_topic_definition(definition_ref,topic_ref,version,display_name,definition_text,lifecycle_state) VALUES($1,$2,1,$3,$4,'candidate')").bind(def).bind(topic).bind(label).bind(definition).execute(&mut *tx).await.unwrap();

        sqlx::query("INSERT INTO linggan_topic_map_receipt(receipt_ref,idempotency_key,request_sha256,action) VALUES($1,$2,$3,'synthetic')").bind(receipt).bind(receipt.to_string()).bind(&request_hash).execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO linggan_topic_map_binding(binding_ref,topic_ref,domain_ref,version,receipt_ref) VALUES(gen_random_uuid(),$1,$2,1,$3)").bind(topic).bind(D).bind(receipt).execute(&mut *tx).await.unwrap();
        created_definition = Some(def);
        let row = json!({"topicRef":topic,"definitionRef":def,"definition":definition,"label":label});
        candidates.push(row.clone());
        row
    };
    let candidates = json!(candidates);
    let resolution: analysis::ResolutionOutput = serde_json::from_value(json!({"contract":analysis::RESOLVE_CONTRACT,"decisions":units.iter().map(|(id,_)|json!({
        "unitId":id,"status":"matched","matches":[{"topicRef":selected["topicRef"],"definitionRef":selected["definitionRef"],"reason":"SYNTHETIC exact fixture boundary"}],
        "proposedTopic":null,"relations":[],"reason":"SYNTHETIC accepted-record fixture"})).collect::<Vec<_>>()})).unwrap();
    analysis::validate_resolution(&resolution, &units, &candidates).unwrap();
    let accepted = crate::topic_map_core::accept_in(
        &mut tx,
        crate::topic_map_core::Acceptance {
            input: &input,
            task,
            invocation,
            units: &units,
            resolution: &resolution,
            candidates: &candidates,
            recall: &json!({"synthetic":true}),
        },
    )
    .await
    .unwrap();
    if let Some(def) = created_definition {
        let discussion = &units[0].1;
        let identity = crate::topic_map_core::concept_identity(definition, &discussion.inclusion_criteria, &discussion.exclusion_criteria);
        sqlx::query("INSERT INTO linggan_topic_map_concept_rule(definition_ref,domain_ref,identity_hash,inclusion_criteria,exclusion_criteria,method_version,invocation_ref) VALUES($1,$2,$3,$4,$5,$6,$7)").bind(def).bind(D).bind(identity).bind(&discussion.inclusion_criteria).bind(&discussion.exclusion_criteria).bind(crate::topic_map_core::METHOD_VERSION).bind(invocation).execute(&mut *tx).await.unwrap();
    }
    sqlx::query("INSERT INTO linggan_topic_research_result(result_ref,window_ref,output_json,method_version,invocation_ref,core_json) VALUES($1,$2,$3,$4,$5,$6)")
        .bind(Uuid::new_v4()).bind(task).bind(json!(output)).bind(analysis::METHOD_VERSION).bind(invocation).bind(json!({"methodVersion":crate::topic_map_core::METHOD_VERSION,"coverage":input.coverage,"units":accepted})).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
}

pub(super) async fn source_task(
    db: &Database,
    work: Uuid,
    config: Uuid,
    field: &str,
    source: Option<Uuid>,
    start: usize,
) -> Uuid {
    sqlx::query_scalar("SELECT t.window_ref FROM linggan_topic_research_window t JOIN linggan_topic_research_run run USING(run_ref) WHERE t.work_ref=$1 AND (run.configurations->>0)::uuid=$2 AND EXISTS(SELECT 1 FROM jsonb_array_elements(t.input_refs->'fragments') f WHERE f->>'field'=$3 AND ($4::uuid IS NULL OR f->>'sourceRef'=$4::text) AND (f->>'start')::bigint<=$5 AND (f->>'end')::bigint>$5) ORDER BY t.created_at,t.window_ref LIMIT 1")
        .bind(work).bind(config).bind(field).bind(source).bind(start as i64).fetch_one(db.pool()).await.unwrap()
}

pub(super) async fn task_angle_command(
    db: &Database,
    task: Uuid,
    work: Uuid,
    key: &str,
) -> TopicMapCommand {
    let row = sqlx::query("SELECT result.result_ref,result.method_version,result.core_json FROM linggan_topic_research_result result WHERE result.window_ref=$1 ORDER BY result.created_at DESC LIMIT 1")
        .bind(task).fetch_one(db.pool()).await.unwrap();
    let core: Value = row.get("core_json");
    let assignment = &core["units"][0]["assignments"][0];
    TopicMapCommand::SaveAlternative {
        idempotency_key: key.into(),
        domain_ref: D,
        topic_ref: Some(assignment["topicRef"].as_str().unwrap().parse().unwrap()),
        definition_ref: Some(
            assignment["definitionRef"]
                .as_str()
                .unwrap()
                .parse()
                .unwrap(),
        ),
        title: "合成完整来源角度".into(),
        angle: "引用已有合格原文的合成测试".into(),
        rationale: "SYNTHETIC / NOT EVIDENCE".into(),
        evidence_work_refs: vec![work],
        method_version: row.get("method_version"),
        research_result_ref: Some(row.get("result_ref")),
        research_points_ref: None,
        research_angle_index: Some(0),
        research_opportunity_index: None,
    }
}

pub(super) async fn save_task_angle(db: &Database, task: Uuid, work: Uuid, key: &str) -> Uuid {
    topic_map::save_topic_map_command(db, &task_angle_command(db, task, work, key).await)
        .await
        .unwrap()
        .subject_ref
        .unwrap()
}

pub(super) async fn assert_tail_angle_citation(
    db: &Database,
    task: Uuid,
    field: &str,
    source: &str,
    emoji: &str,
) {
    let row = sqlx::query("SELECT result.output_json,task.input_refs FROM linggan_topic_research_result result JOIN linggan_topic_research_window task USING(window_ref) WHERE task.window_ref=$1 ORDER BY result.created_at DESC LIMIT 1")
        .bind(task).fetch_one(db.pool()).await.unwrap();
    let output: Value = row.get("output_json");
    let manifest: Value = row.get("input_refs");
    let input = &manifest;
    assert_eq!(input["inputContract"], research::INPUT_CONTRACT);
    let tail = input["fragments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|fragment| {
            fragment["field"] == field
                && fragment["start"].as_u64().unwrap() <= 12000
                && fragment["end"].as_u64().unwrap() > 12000
        })
        .expect("requested tail fragment must be frozen in the accepted input");
    let end = source.chars().count();
    assert_eq!(tail["end"], json!(end));
    let citations = output["angles"][0]["evidence"].as_array().unwrap();
    assert_eq!(citations.len(), 1, "fixture must explicitly cite its tail");
    assert_eq!(citations[0]["fragmentId"], tail["fragmentId"]);
    let window_start = end
        .saturating_sub(1000)
        .max(tail["start"].as_u64().unwrap() as usize);
    assert_eq!(citations[0]["start"], json!(window_start));
    assert_eq!(citations[0]["end"], json!(end));
    let emoji_byte = source.find(emoji).expect("fixture tail contains its emoji");
    let emoji_start = source[..emoji_byte].chars().count();
    let emoji_end = emoji_start + emoji.chars().count();
    assert!(window_start <= emoji_start && emoji_end <= end);
    let quoted: String = source
        .chars()
        .skip(window_start)
        .take(end - window_start)
        .collect();
    assert!(
        quoted.contains(emoji),
        "actual cited scalar range covers the emoji"
    );
}

pub(super) async fn reference_only_work(db: &Database, id: &str) -> Uuid {
    let package = fixture::submit_package(db,"content_detail",json!({"contentExternalId":id}),
        json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":id},
            "payload":{"title":"","bodyText":"","authorId":"synthetic-creator"}})).await;
    let work: Uuid = sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE content_external_id=$1",
    )
    .bind(id)
    .fetch_one(db.pool())
    .await
    .unwrap();
    sqlx::query("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref) VALUES($1,$2,$3,'reference','legacy_domain_migration',$4)")
        .bind(Uuid::new_v4()).bind(work).bind(D).bind(package).execute(db.pool()).await.unwrap();
    work
}
