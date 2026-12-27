use super::{discovery::Viewer, research::read::verified_preview_sources};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum SourceKind {
    Discovery,
    Corpus,
    Publication,
    TopicSource,
    PlanMaterial,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Subject {
    key: String,
    source_kind: SourceKind,
    subject_ref: Uuid,
    plan_ref: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubjectBatch {
    pub domain_ref: Uuid,
    pub subjects: Vec<Subject>,
}

impl SubjectBatch {
    fn publication_only(&self) -> bool {
        !self.subjects.is_empty()
            && self
                .subjects
                .iter()
                .all(|subject| matches!(subject.source_kind, SourceKind::Publication))
    }

    pub fn valid(&self) -> bool {
        let mut keys = HashSet::new();
        !self.subjects.is_empty()
            && self.subjects.len() <= 100
            && self.subjects.iter().all(|s| {
                !s.key.trim().is_empty()
                    && s.key.len() <= 128
                    && !s.key.contains('\0')
                    && keys.insert(&s.key)
                    && (matches!(s.source_kind, SourceKind::PlanMaterial) == s.plan_ref.is_some())
            })
    }
}

impl Viewer {
    pub(super) async fn begin_summary_read(
        &self,
    ) -> sqlx::Result<sqlx::Transaction<'_, sqlx::Postgres>> {
        let mut tx = self.db.pool().begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .execute(&mut *tx)
            .await?;
        sqlx::query("SET LOCAL jit=off").execute(&mut *tx).await?;
        Ok(tx)
    }

    pub async fn work_summaries(
        &self,
        batch: &SubjectBatch,
    ) -> sqlx::Result<BTreeMap<String, Value>> {
        if !self.domains.contains(&batch.domain_ref) {
            return Ok(BTreeMap::new());
        }
        let mut tx = self.begin_summary_read().await?;
        // Publication subjects resolve only to review-only ledger entries. They
        // cannot use external previews, so do not read other works' evidence.
        let verified_sources = if batch.publication_only() {
            Vec::new()
        } else {
            let local_only = batch.subjects.iter().all(|subject| {
                matches!(
                    subject.source_kind,
                    SourceKind::Corpus | SourceKind::Publication
                )
            });
            let proof_domains = if local_only {
                std::slice::from_ref(&batch.domain_ref)
            } else {
                &self.domains
            };
            verified_preview_sources(&mut tx, self.member, proof_domains, None).await?
        };
        let rows: Vec<(String, Value)> = sqlx::query_as(concat!(
            include_str!("work_subjects.sql"),
            include_str!("research/study_previews.sql"),
            include_str!("work_subjects_result.sql"),
        ))
        .bind(self.member)
        .bind(&self.members)
        .bind(&self.domains)
        .bind(batch.domain_ref)
        .bind(json!(batch.subjects))
        .bind(verified_sources)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows
            .into_iter()
            .map(|(key, value)| {
                let mut current = work_summary(&value);
                if value["pinned_facts"].is_object() {
                    // Reuse the public metric allowlist. Never return the stored facts wholesale.
                    current["pinned_summary"] = work_summary(&value["pinned_facts"]);
                }
                (key, current)
            })
            .collect())
    }
}

fn count(value: &Value) -> Value {
    if let Some(n) = value.as_i64().filter(|n| *n >= 0) {
        json!(n.to_string())
    } else {
        Value::Null
    }
}

fn metric(source: &Value, basis_points: bool) -> Value {
    let state = source["state"].as_str().unwrap_or("NOT_OBSERVED");
    let value = if state != "KNOWN" {
        Value::Null
    } else if basis_points {
        source["value"].clone()
    } else {
        count(&source["value"])
    };
    json!({
        "value":value,"state":state,"observed_at":source["observed_at"],
        "source_ref":source["source_ref"],"channel":source["channel"],
    })
}

fn metrics(row: &Value, own: bool) -> Value {
    let mut result = serde_json::Map::new();
    for key in ["like_count", "collect_count", "comment_count"] {
        if own && row["metrics"][key].is_null() {
            // Historical evaluations already know the adopted value, but don't identify its version.
            let field_state = &row["field_states"][key];
            let state = if row[key].is_i64() {
                json!("KNOWN")
            } else {
                field_state.clone()
            };
            result.insert(
                key.into(),
                metric(&json!({"value":row[key],"state":state}), false),
            );
        } else {
            result.insert(key.into(), metric(&row["metrics"][key], false));
        }
    }
    if own {
        let state = if row["view_state"] == "value" {
            json!("KNOWN")
        } else {
            row["view_state"].clone()
        };
        result.insert("view_count".into(), metric(&json!({
            "value":row["view_count"],"state":state,"observed_at":row["views_as_of"],"source_ref":row["view_ref"],
            "channel":row["view_ref"].is_string().then_some("ledger_report"),
        }), false));
        let known = row["cover_ctr_bps"]
            .as_i64()
            .is_some_and(|v| (0..=10000).contains(&v));
        let state = if known {
            json!("KNOWN")
        } else {
            row["ctr_state"].clone()
        };
        result.insert("cover_ctr_bps".into(), metric(&json!({
            "value":row["cover_ctr_bps"],"state":state,"observed_at":row["ctr_as_of"],"source_ref":row["ctr_ref"],
            "channel": match row["ctr_state"].as_str() {
                Some("legacy_percent") => Some("ledger_import"),
                Some("KNOWN" | "cleared") => Some("ledger_report"),
                _ => None,
            },
        }), true));
    }
    Value::Object(result)
}

pub(super) fn work_summary(row: &Value) -> Value {
    let mapped = row["profile_ref"].is_string();
    let own = row["identity_state"] == "own";
    let evaluation = mapped.then(|| {
        let mut result = json!({
            "rule_revision_ref":row["rule_version"],"evaluated_at":row["computed_at"],
            "reason_codes":row["reason_codes"],"featured":row["featured"],
            "channel_a_eligible":row["channel_a_eligible"],"channel_b_eligible":row["channel_b_eligible"],
            "comment_plan_eligible":row["comment_plan_eligible"],
        });
        let keys: &[&str] = if own {
            &["own_perf_tier", "cover_ctr_tier", "diagnosis", "maturity_state", "early_qualified", "review_only"]
        } else {
            &["external_tier"]
        };
        for key in keys {
            result[*key] = row[*key].clone();
        }
        result
    });
    let comment_check = (mapped && !own).then(|| json!({
        "platform_count":count(&row["comment_count"]),"sampled_count":count(&row["sampled_comment_count"]),
        "excluded_count":count(&row["excluded_comments"]),"matched_count":count(&row["hook_matched_count"]),
        "ratio_bps":row["hook_ratio_bps"],"state":row["hook_check_state"],"sample_as_of":row["sample_as_of"],
        "verified_effective_count":null,"verified_effective_revision_ref":null,
    }));
    let mut preview = json!({
        "state":if !mapped || own { "restricted" } else { "missing" },
        "kind":null,"short_action":null,"fragment_ref":null,"revision_ref":null,"proof_count":null,"origin_kind":null,"method_ref":null,
    });
    if let Some(fields) = row["study_preview"].as_object().filter(|_| mapped && !own) {
        for (key, field) in preview.as_object_mut().unwrap() {
            if let Some(value) = fields.get(key) {
                *field = value.clone();
            }
        }
    }
    json!({
        "state":if mapped { "mapped" } else { "unmapped" },
        "work_ref":{
            "profile_ref":row["profile_ref"],"evaluation_ref":row["evaluation_ref"],
            "origin_domain_ref":row["domain_ref"],"identity_state":row["identity_state"],"allowed_use":row["allowed_use"],
        },
        "evaluation":evaluation,"metrics":mapped.then(|| metrics(row, own)),"comment_check":comment_check,
        "study_preview":preview,"my_state":mapped.then(|| json!({
            "bookmarked":row["bookmarked"],"current_plan_ref":null,"adopted_slots":null,
            "pinned_evaluation_ref":row["pinned_evaluation_ref"],
        })),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g1_08_platform_and_sample_never_become_effective_count() {
        let summary = work_summary(&json!({
            "profile_ref":Uuid::nil(),"evaluation_ref":Uuid::nil(),"identity_state":"external",
            "comment_count":140,"sampled_comment_count":30,"hook_matched_count":4,
            "hook_ratio_bps":1333,"hook_check_state":"CHECKED_CLEAN",
        }));
        let check = &summary["comment_check"];
        assert_eq!(check["platform_count"], "140");
        assert_eq!(check["sampled_count"], "30");
        assert_eq!(check["matched_count"], "4");
        assert!(check["verified_effective_count"].is_null());
    }

    #[test]
    fn batch_validates_the_read_limit_and_unique_input_keys() {
        let domain = Uuid::new_v4();
        let subjects: Vec<_> = (0..100)
            .map(|i| {
                json!({
                    "key":i.to_string(),"source_kind":"corpus","subject_ref":Uuid::new_v4(),
                })
            })
            .collect();
        let parse = |subjects| {
            serde_json::from_value::<SubjectBatch>(json!({"domain_ref":domain,"subjects":subjects}))
                .unwrap()
        };
        assert!(parse(subjects.clone()).valid());
        let mut excess = subjects.clone();
        excess
            .push(json!({"key":"extra","source_kind":"publication","subject_ref":Uuid::new_v4()}));
        assert!(!parse(excess).valid());
        assert!(!parse(vec![subjects[0].clone(), subjects[0].clone()]).valid());
    }

    #[test]
    fn g1_18_unmapped_work_does_not_invent_a_profile_or_personal_state() {
        let summary =
            work_summary(&json!({"identity_state":"unverified","allowed_use":"unavailable"}));
        assert_eq!(
            summary,
            json!({
                "state":"unmapped","work_ref":{
                    "profile_ref":null,"evaluation_ref":null,"origin_domain_ref":null,
                    "identity_state":"unverified","allowed_use":"unavailable",
                },
                "evaluation":null,"metrics":null,"comment_check":null,
                "study_preview":{"state":"restricted","kind":null,"short_action":null,"fragment_ref":null,
                    "revision_ref":null,"proof_count":null,"origin_kind":null,"method_ref":null},
                "my_state":null,
            })
        );
    }

    #[test]
    fn publication_only_requires_every_subject_to_be_a_publication() {
        let domain = Uuid::new_v4();
        let subject = |key: &str, source_kind: &str| {
            json!({
                "key":key,
                "source_kind":source_kind,
                "subject_ref":Uuid::new_v4(),
            })
        };
        let publication_only = |subjects| {
            let batch: SubjectBatch =
                serde_json::from_value(json!({"domain_ref":domain,"subjects":subjects})).unwrap();
            assert!(batch.valid());
            batch.publication_only()
        };

        assert!(publication_only(vec![
            subject("first", "publication"),
            subject("second", "publication"),
        ]));
        assert!(!publication_only(vec![
            subject("publication", "publication"),
            subject("corpus", "corpus"),
        ]));
        for kind in ["corpus", "discovery", "topic_source"] {
            assert!(!publication_only(vec![subject(kind, kind)]));
        }
        let mut plan_material = subject("plan_material", "plan_material");
        plan_material["plan_ref"] = json!(Uuid::new_v4());
        assert!(!publication_only(vec![plan_material]));
    }
}
