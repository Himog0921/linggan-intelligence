//! Pin the directory to exact Topic and Definition versions and canonical encoding text.
use super::{
    ENCODING_VERSION, ShadowError,
    ranking::{Candidate, valid_vector},
};
use crate::{
    ai_foundation::{comment_understanding::vector::vector_literal, topic_comment_source},
    pi_adapter::WEMM_REVISION,
    research_text::content_hash,
};
use serde::Deserialize;
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use std::collections::{BTreeSet, HashMap};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DefinitionText {
    #[serde(flatten)]
    candidate: Candidate,
    label: String,
    definition: String,
    inclusion_criteria: Vec<String>,
}

struct Definition {
    candidate: Candidate,
    text: String,
    hash: String,
}

pub(super) struct Catalog {
    pub raw: Value,
    pub versions: Value,
    pub hash: String,
    definitions: Vec<Definition>,
}

impl Catalog {
    pub async fn read(
        tx: &mut Transaction<'_, Postgres>,
        domain: Uuid,
    ) -> Result<Self, ShadowError> {
        let (raw, _) = crate::topic_map_core::qualified_catalog_in(tx, domain).await?;
        Self::from_catalog(raw)
    }

    fn from_catalog(raw: Value) -> Result<Self, ShadowError> {
        let rows = serde_json::from_value::<Vec<DefinitionText>>(raw.clone())
            .map_err(|_| ShadowError::InvalidCatalog)?;
        let mut topics = BTreeSet::new();
        let mut definitions = Vec::with_capacity(rows.len());
        for row in rows {
            if !topics.insert(row.candidate.topic_ref)
                || row.label.trim().is_empty()
                || row.definition.trim().is_empty()
            {
                return Err(ShadowError::InvalidCatalog);
            }
            let text = [row.label, row.definition]
                .into_iter()
                .chain(row.inclusion_criteria)
                .collect::<Vec<_>>()
                .join("\n");
            definitions.push(Definition {
                candidate: row.candidate,
                hash: content_hash(&text),
                text,
            });
        }
        let versions = topic_comment_source::catalog_versions(&raw);
        let hash = content_hash(&versions.to_string());
        Ok(Self {
            raw,
            versions,
            hash,
            definitions,
        })
    }

    pub fn len(&self) -> usize {
        self.definitions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.definitions.is_empty()
    }

    pub async fn index(&self, tx: &mut Transaction<'_, Postgres>) -> Result<Index, ShadowError> {
        let refs: Vec<_> = self
            .definitions
            .iter()
            .map(|d| d.candidate.definition_ref)
            .collect();
        let rows: Vec<(Uuid, String, Vec<f32>)> = sqlx::query_as(
            "SELECT definition_ref,text_sha256,embedding::real[]
             FROM linggan_topic_g4_definition_vector
             WHERE model_revision=$1 AND encoding_version=$2 AND definition_ref=ANY($3)",
        )
        .bind(WEMM_REVISION)
        .bind(ENCODING_VERSION)
        .bind(&refs)
        .fetch_all(&mut **tx)
        .await?;
        let mut embeddings: HashMap<_, _> = rows
            .into_iter()
            .map(|(definition, hash, embedding)| ((definition, hash), embedding))
            .collect();
        let mut index = Index::default();
        for d in &self.definitions {
            let embedding = embeddings.remove(&(d.candidate.definition_ref, d.hash.clone()));
            match embedding {
                Some(embedding) if valid_vector(&embedding) => {
                    index.ranked.push((d.candidate, embedding))
                }
                Some(_) => return Err(ShadowError::InvalidIndex),
                None => index.missing.push(MissingVector {
                    definition_ref: d.candidate.definition_ref,
                    hash: d.hash.clone(),
                    text: d.text.clone(),
                }),
            }
        }
        Ok(index)
    }
}

pub(super) struct MissingVector {
    definition_ref: Uuid,
    hash: String,
    pub text: String,
}

#[derive(Default)]
pub(super) struct Index {
    pub ranked: Vec<(Candidate, Vec<f32>)>,
    pub missing: Vec<MissingVector>,
}

pub(super) async fn save(
    tx: &mut Transaction<'_, Postgres>,
    definitions: &[MissingVector],
    vectors: &[Vec<f32>],
) -> Result<usize, ShadowError> {
    if definitions.len() != vectors.len() || vectors.iter().any(|vector| !valid_vector(vector)) {
        return Err(ShadowError::InvalidIndex);
    }
    let mut written = 0;
    for (definition, vector) in definitions.iter().zip(vectors) {
        written += sqlx::query(
            "INSERT INTO linggan_topic_g4_definition_vector
             (definition_ref,model_revision,encoding_version,text_sha256,embedding)
             VALUES($1,$2,$3,$4,$5::text::public.vector) ON CONFLICT DO NOTHING",
        )
        .bind(definition.definition_ref)
        .bind(WEMM_REVISION)
        .bind(ENCODING_VERSION)
        .bind(&definition.hash)
        .bind(vector_literal(vector))
        .execute(&mut **tx)
        .await?
        .rows_affected() as usize;
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn encodes_only_the_label_definition_and_inclusions() {
        let row = json!({
            "topicRef":Uuid::from_u128(1),"definitionRef":Uuid::from_u128(2),"label":"学习任务",
            "definition":"根据精力调整学习投入", "inclusionCriteria":["调整学习量","调整休息"],
            "exclusionCriteria":["运动"], "supportExamples":[{"text":"原文不进入检索向量"}]
        });
        let directory = Catalog::from_catalog(json!([row])).unwrap();
        assert_eq!(
            directory.definitions[0].text,
            "学习任务\n根据精力调整学习投入\n调整学习量\n调整休息"
        );
        assert_eq!(directory.versions.as_array().unwrap().len(), 1);
    }
}
