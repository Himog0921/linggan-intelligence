use crate::research_text::content_hash;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::BTreeSet;
use uuid::Uuid;

use super::{METHOD, SourceSpec, observation_version};

/// Bound request size without claiming the unread part was examined.
const MAX_BODY_CHARS: usize = 12_000;

#[derive(Clone, Serialize, Deserialize)]
pub(in crate::insights::research) struct Basis {
    pub kind: String,
    pub source_ref: Uuid,
    pub source_table: String,
    pub digest: String,
}

pub(super) struct Material {
    basis: Basis,
    raw: String,
}

impl Material {
    fn visible_text(&self) -> &str {
        let end = self
            .raw
            .char_indices()
            .nth(MAX_BODY_CHARS)
            .map_or(self.raw.len(), |(index, _)| index);
        &self.raw[..end]
    }

    pub fn source(
        &self,
        basis: &Basis,
        quote: &str,
        domain: Uuid,
        work: Uuid,
    ) -> Option<SourceSpec> {
        if self.basis.kind != basis.kind
            || self.basis.digest != basis.digest
            || self.basis.source_table != basis.source_table
            || quote.trim() != quote
            || quote.chars().count() < 4
            || !self.visible_text().contains(quote)
        {
            return None;
        }
        let (byte, _) = self.raw.match_indices(quote).next()?;
        if self.raw[byte + quote.chars().next()?.len_utf8()..].contains(quote) {
            return None;
        }
        let start = self.raw[..byte].chars().count();
        Some(SourceSpec {
            source_domain_ref: domain,
            content_public_ref: work,
            kind: basis.kind.clone(),
            stable_key: basis.kind.clone(),
            source_ref: basis.source_ref,
            source_version: observation_version(&basis.kind, basis.source_ref, &basis.digest),
            raw_digest: basis.digest.clone(),
            locator: json!({
                "source_table":basis.source_table,
                "start":start,
                "end":start+quote.chars().count(),
                "quote_digest":content_hash(quote),
            }),
        })
    }
}

pub(super) struct Input(Vec<Material>);

impl Input {
    pub async fn current(conn: &mut PgConnection, domain: Uuid, work: Uuid) -> sqlx::Result<Self> {
        let mut materials = Vec::new();
        for row in sqlx::query(include_str!("input.sql"))
            .bind(work)
            .bind(domain)
            .fetch_all(conn)
            .await?
        {
            let raw: String = row.try_get("raw")?;
            if raw.trim().is_empty() || raw.contains(['\0', '█', '�']) {
                continue;
            }
            materials.push(Material {
                basis: Basis {
                    kind: row.try_get("kind")?,
                    source_ref: row.try_get("material_ref")?,
                    source_table: row.try_get("source_table")?,
                    digest: content_hash(&raw),
                },
                raw,
            });
        }
        Ok(Self(materials))
    }

    pub fn needs_contact_review(&self) -> bool {
        self.0
            .iter()
            .any(|material| super::dispatch::requires_contact_review(material.visible_text()))
    }

    pub fn has_body(&self) -> bool {
        self.0.iter().any(|text| text.basis.kind == "body")
    }

    pub fn fingerprint(&self) -> String {
        let revisions = self
            .0
            .iter()
            .map(|text| json!([text.basis.kind, text.basis.source_table, text.basis.digest]))
            .collect::<Vec<_>>();
        content_hash(&json!([METHOD, revisions]).to_string())
    }

    pub fn basis(&self) -> Vec<Basis> {
        self.0.iter().map(|text| text.basis.clone()).collect()
    }

    pub fn prompt_materials(&self) -> Vec<Value> {
        self.0
            .iter()
            .map(|text| {
                json!({
                    "id":text.basis.kind,
                    "text":text.visible_text(),
                    "truncated":text.visible_text().len()<text.raw.len()
                })
            })
            .collect()
    }

    pub fn search_terms(&self) -> Vec<String> {
        let mut observed = BTreeSet::new();
        self.0
            .iter()
            .flat_map(|material| {
                let text = material.visible_text().chars().collect::<Vec<_>>();
                text.windows(3)
                    .filter(|token| token.iter().all(|ch| ch.is_alphanumeric()))
                    .map(|token| token.iter().collect::<String>())
                    .collect::<Vec<_>>()
            })
            .filter(|term| observed.insert(term.clone()))
            .take(96)
            .collect()
    }

    pub fn material(&self, kind: &str) -> Option<&Material> {
        self.0.iter().find(|material| material.basis.kind == kind)
    }
}
