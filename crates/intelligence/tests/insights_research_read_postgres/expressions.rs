use super::*;
use linggan_intelligence::insights::work_summary::SubjectBatch;

async fn previews(proof: &Proof) -> Value {
    let batch: SubjectBatch = serde_json::from_value(json!({
        "domain_ref":proof.domain,"subjects":[
          {"key":"work","source_kind":"discovery","subject_ref":proof.profile},
          {"key":"original","source_kind":"corpus","subject_ref":proof.work}
        ]
    }))
    .unwrap();
    let records = proof.viewer.work_summaries(&batch).await.unwrap();
    assert_eq!(records["work"], records["original"]);
    records["work"]["study_preview"].clone()
}

async fn count(proof: &Proof, filter: Value) -> Value {
    let mut filters = json!({"domain_ref":proof.domain});
    filters
        .as_object_mut()
        .unwrap()
        .extend(filter.as_object().unwrap().clone());
    let now = proof.viewer.now().await.unwrap();
    proof.viewer.summary(&filters, &now).await.unwrap()["total"].clone()
}

fn fragment(id: &str, operation: &str) -> Value {
    json!({
        "fragment_key":id,"claim_kind":"editorial_suggestion","text":operation,
        "expression_asset":{
            "origin_kind":"reuse_deep","asset_kind":"wording","observation":"同一句话出现两次",
            "operation":operation,"steps":["在文中标明发生位置"],"preserve":"原有的前后次序",
            "when_to_use":"两次都有原话","replace":"更换场景","avoid_when":"仅见一次",
            "method_ref":format!("expression:{id}"),"slot_candidates":["body"],
            "use_scope":"expression","producer_ref":Uuid::new_v4(),"basis_ref":Uuid::new_v4(),
            "finding_ref":"t1","basis_findings":["f1"],"limitations":[],"extractor_version":"test.v1"
        }
    })
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL"]
async fn search_and_batch_resolve_only_current_authorized_expression_instances() {
    let p = Proof::new().await;
    let title=accepted(p.evidence(p.source("title","title",BODY,json!({
        "start":3,"end":5,"quote_digest":content_hash("先停"),"source_table":"discovery_finding"
    })).await).await);
    let body = accepted(
        p.evidence(
            p.source("body", "body", BODY, locator(11, 13, "先停"))
                .await,
        )
        .await,
    );
    let entries = [("transfer", body), ("alternate", title)];
    let cmd = RevisionCommand {
        event_key: "two-unrelated-operations".into(),
        actor_ref: p.viewer.member,
        profile_ref: p.profile,
        object_ref: Uuid::new_v4(),
        kind: "block".into(),
        business_key: format!("{}:expression", p.profile),
        previous_revision_ref: None,
        method_version: "test.v1".into(),
        schema_version: "insights.research.v1".into(),
        state: "ready".into(),
        reason_code: None,
        payload: json!({"slot":"expression","fragments":[fragment("transfer","选第二次停下的场景"),fragment("alternate","找到第一处原话")]}),
        origin: "imported".into(),
        projection: Some(Projection {
            slot: "expression".into(),
            ordinal: 0,
        }),
        dependencies: entries
            .iter()
            .map(|(key, id)| Dependency {
                fragment_key: (*key).into(),
                group_key: "direct".into(),
                evidence_ref: Some(*id),
                upstream_revision_ref: None,
                role: "expression".into(),
                use_kind: "expression".into(),
            })
            .collect(),
    };
    let revision = accepted(write::accept_revision(&p.db, &cmd).await.unwrap());
    let preview = previews(&p).await;
    assert_eq!(preview["short_action"], "选第二次停下的场景");
    assert_eq!(preview["fragment_ref"], "transfer");
    assert_eq!(preview["revision_ref"], revision.to_string());
    assert_eq!(preview["method_ref"], "expression:transfer");
    assert_eq!(
        count(&p, json!({"method_ref":"expression:alternate"})).await,
        "1"
    );
    assert_eq!(count(&p, json!({"q":"第二次停下"})).await, "1");
    let brief = p.brief().await;
    let block = brief["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["slot"] == "expression")
        .unwrap();
    assert_eq!(block["fragments"].as_array().unwrap().len(), 2);
    let asset = &block["fragments"][0]["expression_asset"];
    assert_eq!(asset["preserve"], "原有的前后次序");
    assert!(asset.get("producer_ref").is_none());
    detail(&p.db, "新正文不再提及停下", "2026-08-28T13:00:00Z").await;
    assert_eq!(count(&p, json!({"q":"第二次停下"})).await, "0");
    assert_eq!(
        count(&p, json!({"method_ref":"expression:transfer"})).await,
        "0"
    );
    assert_eq!(previews(&p).await["short_action"], "找到第一处原话");
    let previous = sqlx::query_scalar("SELECT policy_ref FROM insights_research_policy_revision WHERE domain_ref=$1 ORDER BY revision DESC LIMIT 1")
        .bind(p.domain).fetch_one(p.db.pool()).await.unwrap();
    accepted(
        write::record_policy(
            &p.db,
            &PolicyCommand {
                event_key: "disable-expression-reading".into(),
                domain_ref: p.domain,
                actor_ref: p.viewer.member,
                previous_policy_ref: Some(previous),
                purpose: "operating".into(),
                read_enabled: false,
                dispatch_enabled: false,
                reason: "撤销研究可见性".into(),
            },
        )
        .await
        .unwrap(),
    );
    assert!(previews(&p).await["short_action"].is_null());
    assert_eq!(count(&p, json!({"q":"第一处原话"})).await, "0");
}
