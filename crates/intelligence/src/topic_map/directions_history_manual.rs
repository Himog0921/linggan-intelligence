//! A human material-pack decision cites the whole work. A work annotation instead
//! cites named canonical fragments. Keep each authority and its own source boundary.
use super::{
    BTreeSet, Citation, Postgres, TopicMapError, Transaction, Uuid, Value, citation, json,
};
use crate::topic_map::TopicMapWork;
use linggan_evidence::creator_discovery::Fragment;
use serde::{Deserialize, Serialize};
use sqlx::Row;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(
    tag = "sourceKind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum Authority {
    HumanAdjudication {
        classification_run_ref: Uuid,
        evidence_role: String,
        cutover_material_revision: String,
    },
    LegacyMembership {
        membership_ref: Uuid,
        method_version: String,
        evidence_role: String,
        evidence: Vec<Citation>,
    },
    Annotation {
        annotation_ref: Uuid,
        method_version: String,
        evidence: Vec<Citation>,
    },
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct ManualWitness {
    topic_ref: Uuid,
    definition_ref: Uuid,
    pub(super) supports_direction_text: bool,
    #[serde(flatten)]
    authority: Authority,
}

impl ManualWitness {
    // Match operating_direction::source::support_pairs. A legacy membership on its
    // own was never a positive source for an AI-generated operating direction.
    pub(super) fn candidate_support_definition(&self) -> Option<Uuid> {
        match &self.authority {
            Authority::HumanAdjudication { evidence_role, .. } if evidence_role == "support" => {
                Some(self.definition_ref)
            }
            Authority::Annotation { .. } => Some(self.definition_ref),
            _ => None,
        }
    }
}

fn source_citations(
    rows: &Value,
    fragments: &[Fragment],
    annotation: bool,
) -> Option<Vec<Citation>> {
    let rows = rows.as_array()?;
    if rows.is_empty() {
        return None;
    }
    rows.iter()
        .map(|c| {
            let f = fragments.iter().find(|f| {
                c["fragmentId"] == f.fragment_id
                    && c["sourceRef"] == json!(f.source_ref)
                    && (!annotation || c["field"] == f.field)
            })?;
            citation(&json!(f), f.start as u64, f.end as u64)
        })
        .collect()
}

pub(super) async fn capture(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    work: &TopicMapWork,
    topic: Uuid,
    definition: Uuid,
    text_topic: bool,
) -> Result<Vec<ManualWitness>, TopicMapError> {
    let mut witnesses = Vec::new();
    if !work.readable {
        return Ok(witnesses);
    }
    let member: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT r.classification_run_ref,m.role FROM linggan_topic_classification_run r
         JOIN linggan_topic_material_member m USING(classification_run_ref)
         JOIN linggan_topic_definition d USING(definition_ref)
         WHERE r.run_kind='human_adjudicated' AND r.run_state='completed'
         AND d.topic_ref=$1 AND d.definition_ref=$2 AND m.work_public_ref=$3",
    )
    .bind(topic)
    .bind(definition)
    .bind(work.work_ref)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some((classification_run_ref, role)) = member {
        let cutoff = linggan_evidence::research_dossier::cutoff_in(tx, None).await?;
        if let Some(dossier) =
            linggan_evidence::research_dossier::read_in(tx, &[work.work_ref], &cutoff)
                .await?
                .remove(&work.work_ref)
        {
            witnesses.push(ManualWitness {
                topic_ref: topic,
                definition_ref: definition,
                supports_direction_text: text_topic && role == "support",
                authority: Authority::HumanAdjudication {
                    classification_run_ref,
                    evidence_role: role,
                    cutover_material_revision: dossier.material_revision,
                },
            });
        }
    }
    // Select the latest annotation before checking its binding. Otherwise a corrected
    // or superseding annotation could resurrect an older link for this same work.
    let annotation = sqlx::query(
        "SELECT annotation_ref,method_version,evidence_citations FROM (
           SELECT annotation_ref,method_version,evidence_citations,topic_ref,definition_ref
           FROM linggan_topic_map_work_annotation WHERE domain_ref=$1 AND work_public_ref=$2
           ORDER BY created_at DESC,annotation_ref DESC LIMIT 1) latest
         WHERE topic_ref=$3 AND definition_ref=$4",
    )
    .bind(domain)
    .bind(work.work_ref)
    .bind(topic)
    .bind(definition)
    .fetch_optional(&mut **tx)
    .await?;
    let membership=sqlx::query(
        "SELECT s.membership_ref,s.method_version,s.evidence_citations,m.role
         FROM linggan_topic_map_membership s
         LEFT JOIN linggan_topic_classification_run r ON r.definition_ref=s.definition_ref AND r.run_state='completed'
         LEFT JOIN linggan_topic_material_member m ON m.classification_run_ref=r.classification_run_ref
             AND m.work_public_ref=s.work_public_ref
         WHERE s.domain_ref=$1 AND s.work_public_ref=$2 AND s.topic_ref=$3 AND s.definition_ref=$4
             AND s.method_version<>'topic-map.research.v2'"
    ).bind(domain).bind(work.work_ref).bind(topic).bind(definition).fetch_optional(&mut **tx).await?;
    if annotation.is_none() && membership.is_none() {
        return Ok(witnesses);
    }
    let scope = serde_json::from_value(json!({"domain":domain}))
        .map_err(|e| TopicMapError::Source(e.to_string()))?;
    let canonical =
        linggan_evidence::creator_discovery::load_for_works_in(tx, &scope, &[work.work_ref])
            .await
            .map_err(|e| TopicMapError::Source(e.to_string()))?;
    let Some(source) = canonical.works.iter().find(|w| w.work_ref == work.work_ref) else {
        return Ok(witnesses);
    };
    if let Some(row) = annotation
        && let Some(evidence) =
            source_citations(&row.get("evidence_citations"), &source.fragments, true)
    {
        witnesses.push(ManualWitness {
            topic_ref: topic,
            definition_ref: definition,
            supports_direction_text: text_topic,
            authority: Authority::Annotation {
                annotation_ref: row.get("annotation_ref"),
                method_version: row.get("method_version"),
                evidence,
            },
        });
    }
    if let Some(row) = membership
        && let Some(evidence) =
            source_citations(&row.get("evidence_citations"), &source.fragments, false)
    {
        let role = row
            .get::<Option<String>, _>("role")
            .unwrap_or_else(|| "unassessed".into());
        witnesses.push(ManualWitness {
            topic_ref: topic,
            definition_ref: definition,
            supports_direction_text: text_topic && role == "support",
            authority: Authority::LegacyMembership {
                membership_ref: row.get("membership_ref"),
                method_version: row.get("method_version"),
                evidence_role: role,
                evidence,
            },
        });
    }
    Ok(witnesses)
}

pub(super) async fn qualified<'a>(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    work: &TopicMapWork,
    frozen: &'a [ManualWitness],
    unavailable: &std::collections::HashSet<Uuid>,
) -> Result<Vec<&'a ManualWitness>, TopicMapError> {
    let bindings: BTreeSet<_> = frozen
        .iter()
        .filter(|w| !unavailable.contains(&w.definition_ref))
        .map(|w| (w.topic_ref, w.definition_ref, w.supports_direction_text))
        .collect();
    let mut current = Vec::new();
    for (topic, definition, text_topic) in bindings {
        current.extend(capture(tx, domain, work, topic, definition, text_topic).await?);
    }
    Ok(frozen.iter().filter(|w| current.contains(w)).collect())
}

#[cfg(test)]
#[allow(dead_code)]
#[path = "../topic_map_research/tests/saved_source_fixture.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::topic_map::{self, TopicMapAnnotationRequest, TopicMapQuery, directions};

    #[tokio::test]
    #[ignore = "isolated PostgreSQL; human decisions and annotations without any research invocation"]
    async fn manual_work_placements_keep_their_own_authority_and_requalify_after_cutover() {
        let (db, config) = fixture::setup("direction_manual_cutover").await;
        let domain = fixture::D;
        let (topic, definition) = (Uuid::new_v4(), Uuid::new_v4());
        let file = |topic: Uuid, definition: Uuid| {
            json!([{"topicRef":topic,"definitionRef":definition,"label":"作业方法","definition":"作业安排","inclusionCriteria":["具体安排"],"exclusionCriteria":["其他材料"],"conceptRole":"topic","qualityState":"current"}]).to_string()
        };
        let old = file(topic, definition);
        crate::topic_catalog::publish_catalog(
            &db,
            domain,
            &old,
            &crate::research_text::content_hash(&old),
        )
        .await
        .unwrap();
        let run: Uuid=sqlx::query_scalar("SELECT classification_run_ref FROM linggan_topic_classification_run WHERE definition_ref=$1 AND run_kind='human_adjudicated'")
            .bind(definition).fetch_one(db.pool()).await.unwrap();
        let mut ids = Vec::new();
        for (index, role) in ["support", "challenge", "boundary"].iter().enumerate() {
            let id = fixture::work(&db, role, &format!("人工审读的原作品 {role}")).await;
            sqlx::query("INSERT INTO linggan_topic_material_member(classification_run_ref,work_public_ref,role,rationale,ordinal) VALUES($1,$2,$3,'裁定原文意见',$4)").bind(run).bind(id).bind(role).bind(index as i32+1).execute(db.pool()).await.unwrap();
            ids.push(id);
        }
        let annotated = fixture::work(&db, "annotated", "原文中有明确的作业安排。").await;
        let legacy = fixture::work(&db, "legacy", "旧成员表引用了这条原文。").await;
        let mut tx = db.pool().begin().await.unwrap();
        let scope = serde_json::from_value(json!({"domain":domain})).unwrap();
        let src = linggan_evidence::creator_discovery::load_for_works_in(
            &mut tx,
            &scope,
            &[annotated, legacy],
        )
        .await
        .unwrap();
        let fragment = src
            .works
            .iter()
            .find(|w| w.work_ref == annotated)
            .unwrap()
            .fragments
            .iter()
            .find(|f| f.field == "body")
            .unwrap();
        let annotation = TopicMapAnnotationRequest {
            idempotency_key: "direction-annotation-v1".into(),
            domain_ref: domain,
            work_public_ref: annotated,
            topic_ref: Some(topic),
            definition_ref: Some(definition),
            method_version: "topic-map.manual.v1".into(),
            main_stage: "unclear".into(),
            involved_stages: vec![],
            overlays: vec![],
            path: "unknown".into(),
            rationale: "已核对作者原文".into(),
            evidence_citations: vec![topic_map::TopicMapCitation {
                fragment_id: fragment.fragment_id.clone(),
                source_ref: fragment.source_ref,
                field: fragment.field.clone(),
            }],
        };
        let membership = Uuid::new_v4();
        let legacy_fragment = src
            .works
            .iter()
            .find(|w| w.work_ref == legacy)
            .unwrap()
            .fragments
            .iter()
            .find(|f| f.field == "body")
            .unwrap();
        sqlx::query("INSERT INTO linggan_topic_map_membership(membership_ref,domain_ref,topic_ref,definition_ref,work_public_ref,method_version,evidence_citations) VALUES($1,$2,$3,$4,$5,'topic-map.research.v1',$6)")
            .bind(membership).bind(domain).bind(topic).bind(definition).bind(legacy)
            .bind(json!([{"fragmentId":legacy_fragment.fragment_id,"sourceRef":legacy_fragment.source_ref}]))
            .execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        topic_map::append_work_annotation(&db, &annotation)
            .await
            .unwrap();
        // A separately published direction depends on a historical definition whose
        // sole source is a comment. Remove the comment before replacing the catalog.
        let source = fixture::work(&db, "retired-rule", "").await;
        let comment = fixture::comments::comment_with_author(
            &db,
            "retired-rule",
            "rule-source",
            "实践启动需要提前拆解第一步。",
            Some("reader"),
            "2026-09-16T08:00:00Z",
        )
        .await;
        fixture::seed_research_inputs(&db, config, &[source]).await;
        fixture::seed_all_accepted(&db).await;
        let (retired_topic, retired_definition):(Uuid,Uuid)=sqlx::query_as(
            "SELECT d.topic_ref,r.definition_ref FROM linggan_topic_map_concept_rule r
             JOIN linggan_topic_definition d USING(definition_ref) WHERE r.invocation_ref IS NOT NULL"
        ).fetch_one(db.pool()).await.unwrap();
        // This second work remains readable even after the definition's source is withdrawn.
        let retired_annotation = TopicMapAnnotationRequest {
            idempotency_key: "direction-withdrawn-definition".into(),
            topic_ref: Some(retired_topic),
            definition_ref: Some(retired_definition),
            work_public_ref: legacy,
            evidence_citations: vec![topic_map::TopicMapCitation {
                fragment_id: legacy_fragment.fragment_id.clone(),
                source_ref: legacy_fragment.source_ref,
                field: legacy_fragment.field.clone(),
            }],
            ..annotation.clone()
        };
        topic_map::append_work_annotation(&db, &retired_annotation)
            .await
            .unwrap();
        let query = TopicMapQuery {
            domain_ref: Some(domain),
            ..Default::default()
        };
        let snap = topic_map::read_topic_map(&db, &query).await.unwrap();
        let direction = Uuid::new_v4();
        let command = || directions::Save {
            domain_ref: domain,
            expected_revision: 0,
            command_ref: Uuid::new_v4(),
            preview_hash: None,
            publish: true,
            catalog: directions::Catalog {
                directions: vec![
                    directions::Direction {
                        direction_ref: direction,
                        label: "家庭作业".into(),
                        definition: "本方向的已确认材料".into(),
                        topic_refs: vec![topic],
                        text_sources: vec![(topic, definition)],
                        text_source: None,
                        evidence_work_refs: vec![ids[0], annotated],
                        candidate_source: None,
                    },
                    directions::Direction {
                        direction_ref: retired_topic,
                        label: "实践启动".into(),
                        definition: "已核对的练习记录".into(),
                        topic_refs: vec![retired_topic],
                        text_sources: vec![(retired_topic, retired_definition)],
                        text_source: None,
                        evidence_work_refs: vec![legacy],
                        candidate_source: None,
                    },
                ],
                benchmark_authors: BTreeSet::new(),
            },
        };
        let preview = directions::preview(&db, command(), &snap).await.unwrap();
        directions::save(
            &db,
            directions::Save {
                preview_hash: Some(preview["previewHash"].as_str().unwrap().into()),
                ..command()
            },
            &snap,
        )
        .await
        .unwrap();
        let published = directions::read(&db, domain, &snap).await.unwrap();
        let second = &published["published"]["directions"][1];
        assert_eq!(second["label"], "实践启动");
        assert!(second["currentWorkCount"].as_u64().unwrap() > 0);
        sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason) SELECT content_public_ref,comment_external_id,'synthetic source withdrawal before catalog cutover' FROM linggan_material_comment WHERE material_ref=$1")
            .bind(comment).execute(db.pool()).await.unwrap();
        let at_cutover = topic_map::read_topic_map(&db, &query).await.unwrap();
        let retired = at_cutover
            .topics
            .iter()
            .find(|t| t.topic_ref == retired_topic)
            .unwrap();
        assert_eq!(retired.core["sourceState"], "source_unavailable");
        assert!(!directions::available(retired, domain));
        let new = file(Uuid::new_v4(), Uuid::new_v4());
        crate::topic_catalog::publish_catalog(
            &db,
            domain,
            &new,
            &crate::research_text::content_hash(&new),
        )
        .await
        .unwrap();
        let snap = topic_map::read_topic_map(&db, &query).await.unwrap();
        let output = directions::read(&db, domain, &snap).await.unwrap();
        let d = &output["published"]["directions"][0];
        let second = &output["published"]["directions"][1];
        assert_eq!(second["id"], json!(retired_topic));
        assert_eq!(second["label"], "来源已变化的方向");
        assert_eq!(second["definition"], "重新选择当前依据并确认方向说明。");
        assert_eq!(second["currentWorkCount"], 0);
        assert_eq!(second["historicalWorkCount"], 0);
        assert_eq!(second["unavailableHistoricalWorkCount"], 1);
        assert!(second["works"].as_array().unwrap().is_empty());
        assert_eq!(d["currentWorkCount"], 0);
        assert_eq!(d["historicalWorkCount"], 5);
        assert_eq!(d["unavailableHistoricalWorkCount"], 0);
        assert_eq!(d["label"], "家庭作业");
        let works = d["works"].as_array().unwrap();
        for (index, role) in ["support", "challenge", "boundary"].iter().enumerate() {
            let w = works
                .iter()
                .find(|w| w["workRef"] == json!(ids[index]))
                .unwrap();
            let proof = &w["historicalSources"][0]["witnesses"][0];
            assert_eq!(proof["sourceKind"], "human_adjudication");
            assert_eq!(proof["classificationRunRef"], json!(run));
            assert_eq!(proof["evidenceRole"], *role);
            assert_eq!(proof["supportsDirectionText"], index == 0);
            assert!(proof.get("resultRef").is_none());
        }
        let w = works
            .iter()
            .find(|w| w["workRef"] == json!(annotated))
            .unwrap();
        let proof = &w["historicalSources"][0]["witnesses"][0];
        assert_eq!(proof["sourceKind"], "annotation");
        assert_eq!(proof["evidence"][0]["fragmentId"], fragment.fragment_id);
        let proof = &works
            .iter()
            .find(|w| w["workRef"] == json!(legacy))
            .unwrap()["historicalSources"][0]["witnesses"][0];
        assert_eq!(proof["sourceKind"], "legacy_membership");
        assert_eq!(proof["membershipRef"], json!(membership));
        assert_eq!(proof["evidenceRole"], "unassessed");
        assert_eq!(
            proof["evidence"][0]["fragmentId"],
            legacy_fragment.fragment_id
        );
        assert_eq!(proof["supportsDirectionText"], false);
        // Updated work text and a superseding annotation independently remove their evidence.
        fixture::work_at(
            &db,
            "support",
            "",
            "原材料文本已改变",
            12,
            "2026-11-10T10:00:00Z",
        )
        .await;
        topic_map::append_work_annotation(
            &db,
            &TopicMapAnnotationRequest {
                idempotency_key: "direction-annotation-v2".into(),
                topic_ref: None,
                definition_ref: None,
                ..annotation
            },
        )
        .await
        .unwrap();
        let snap = topic_map::read_topic_map(&db, &query).await.unwrap();
        let output = directions::read(&db, domain, &snap).await.unwrap();
        let d = &output["published"]["directions"][0];
        assert_eq!(d["historicalWorkCount"], 3);
        assert_eq!(d["unavailableHistoricalWorkCount"], 2);
        assert_eq!(d["label"], "来源已变化的方向");
        fixture::work_at(
            &db,
            "legacy",
            "",
            "旧成员引用的原文已经改变。",
            12,
            "2026-11-10T10:00:00Z",
        )
        .await;
        let snap = topic_map::read_topic_map(&db, &query).await.unwrap();
        let output = directions::read(&db, domain, &snap).await.unwrap();
        let d = &output["published"]["directions"][0];
        assert_eq!(d["historicalWorkCount"], 2);
        assert_eq!(d["unavailableHistoricalWorkCount"], 3);
        assert!(
            d["works"]
                .as_array()
                .unwrap()
                .iter()
                .all(|w| w["workRef"] != json!(legacy))
        );
    }
}
