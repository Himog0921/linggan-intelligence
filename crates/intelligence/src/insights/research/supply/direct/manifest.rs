use super::fail;
use crate::{
    insights::research::{
        source::{self, SourceSpec},
        work_lane::Basis,
    },
    research_text::{content_hash, valid_text},
};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeSet;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Batch {
    pub(super) slots: Vec<Slot>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Slot {
    pub(super) work_ref: Uuid,
    pub(super) profile_ref: Uuid,
    pub(super) slot: String,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub(super) expected_revision_ref: Option<Uuid>,
    pub(super) fragments: Vec<Fragment>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Fragment {
    pub(super) key: String,
    pub(super) text: String,
    pub(super) citations: Vec<Citation>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Citation {
    id: String,
    source_ref: Uuid,
    source_table: String,
    digest: String,
    material_version: String,
    start: usize,
    end: usize,
    quote: String,
}

impl Batch {
    pub(super) fn parse(input: &str) -> sqlx::Result<Self> {
        let batch: Self = serde_json::from_str(input)
            .map_err(|e| sqlx::Error::Protocol(format!("invalid direct research manifest: {e}")))?;
        let mut identities = BTreeSet::new();
        if batch.slots.is_empty() {
            return Err(fail("empty_direct_research_manifest"));
        }
        for slot in &batch.slots {
            if !identities.insert((slot.profile_ref, &slot.slot))
                || !matches!(slot.slot.as_str(), "conclusion" | "construction")
                || slot.fragments.is_empty()
            {
                return Err(fail("invalid_or_duplicate_direct_slot"));
            }
            let mut keys = BTreeSet::new();
            for fragment in &slot.fragments {
                if !keys.insert(fragment.key.as_str()) || !fragment.valid(&slot.slot) {
                    return Err(fail("invalid_or_duplicate_direct_fragment"));
                }
            }
        }
        Ok(batch)
    }
}

impl Fragment {
    fn valid(&self, slot: &str) -> bool {
        let mut locators = BTreeSet::new();
        if !safe_text(&self.text)
            || !self
                .citations
                .iter()
                .all(|c| c.valid() && locators.insert((&c.id, c.source_ref, c.start, c.end)))
        {
            return false;
        }
        let body = self.citations.iter().filter(|c| c.id == "body");
        match (slot, self.key.as_str()) {
            ("conclusion", "core_subject") => {
                body.count() > 0 && self.citations.iter().any(|c| c.id == "title")
            }
            ("conclusion", "core_delivery") => body.count() > 0,
            ("construction", "core_construction") => {
                self.citations.len() >= 2
                    && body.count() == self.citations.len()
                    && self
                        .citations
                        .windows(2)
                        .all(|pair| pair[0].end <= pair[1].start)
            }
            _ => false,
        }
    }

    pub(super) fn claim_kind(&self) -> &'static str {
        if self.key == "core_construction" {
            "observed_fact"
        } else {
            "research_interpretation"
        }
    }
}

impl Citation {
    fn valid(&self) -> bool {
        matches!(
            (self.id.as_str(), self.source_table.as_str()),
            ("body", "content_detail") | ("title", "content_detail" | "discovery_finding")
        ) && safe_text(&self.quote)
            && self.quote.trim() == self.quote
            && self.quote.chars().count() >= 4
            && self.end.checked_sub(self.start) == Some(self.quote.chars().count())
    }

    pub(super) fn source(&self, slot: &Slot, domain: Uuid, basis: &[Basis]) -> Option<SourceSpec> {
        if !basis.iter().any(|b| {
            b.kind == self.id
                && b.source_ref == self.source_ref
                && b.source_table == self.source_table
                && b.digest == self.digest
        }) || self.material_version
            != source::observation_version(&self.id, self.source_ref, &self.digest)
        {
            return None;
        }
        Some(SourceSpec {
            source_domain_ref: domain,
            content_public_ref: slot.work_ref,
            kind: self.id.clone(),
            stable_key: self.id.clone(),
            source_ref: self.source_ref,
            source_version: self.material_version.clone(),
            raw_digest: self.digest.clone(),
            locator: json!({
                "start": self.start,
                "end": self.end,
                "quote_digest": content_hash(&self.quote),
                "source_table": self.source_table,
            }),
        })
    }
}

fn safe_text(text: &str) -> bool {
    valid_text(text, 500) && !text.contains(['\0', '█', '�'])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn citation(kind: &str, start: usize) -> Value {
        let reference = Uuid::new_v4();
        let digest = content_hash("示例研究正文📓另一段");
        json!({
            "id":kind,"source_ref":reference,"source_table":"content_detail",
            "digest":digest,"material_version":source::observation_version(kind, reference, &digest),
            "start":start,"end":start+4,"quote":"研究📓文",
        })
    }

    fn slot(slot: &str, fragment: &str, citations: Vec<Value>) -> Value {
        json!({"slots":[{
            "work_ref":Uuid::new_v4(),"profile_ref":Uuid::new_v4(),"slot":slot,
            "expected_revision_ref":null,"fragments":[{"key":fragment,"text":"直接研究草案","citations":citations}],
        }]})
    }

    use serde_json::Value;

    #[test]
    fn subject_requires_current_title_and_body_and_an_explicit_base() {
        let mut doc = slot("conclusion", "core_subject", vec![citation("body", 0)]);
        assert!(Batch::parse(&doc.to_string()).is_err());
        doc["slots"][0]["fragments"][0]["citations"]
            .as_array_mut()
            .unwrap()
            .push(citation("title", 0));
        assert!(Batch::parse(&doc.to_string()).is_ok());
        doc["slots"][0]
            .as_object_mut()
            .unwrap()
            .remove("expected_revision_ref");
        assert!(Batch::parse(&doc.to_string()).is_err());
    }

    #[test]
    fn construction_checks_order_and_unicode_lengths() {
        let mut doc = slot(
            "construction",
            "core_construction",
            vec![citation("body", 0), citation("body", 4)],
        );
        assert!(Batch::parse(&doc.to_string()).is_ok());
        let citations = doc["slots"][0]["fragments"][0]["citations"]
            .as_array_mut()
            .unwrap();
        citations[1]["start"] = json!(3);
        citations[1]["end"] = json!(7);
        assert!(Batch::parse(&doc.to_string()).is_err());
        let doc = slot("conclusion", "core_delivery", vec![citation("body", 0)]);
        let mut wrong_length = doc.clone();
        wrong_length["slots"][0]["fragments"][0]["citations"][0]["end"] = json!("研究📓文".len());
        assert!(Batch::parse(&doc.to_string()).is_ok());
        assert!(Batch::parse(&wrong_length.to_string()).is_err());
    }

    #[test]
    fn citation_ref_and_observation_version_must_match_current_basis() {
        let doc = slot("conclusion", "core_delivery", vec![citation("body", 0)]);
        let mut batch = Batch::parse(&doc.to_string()).unwrap();
        let slot = &batch.slots[0];
        let item = &slot.fragments[0].citations[0];
        let domain = Uuid::new_v4();
        let mut basis = Basis {
            kind: item.id.clone(),
            source_ref: Uuid::new_v4(),
            source_table: item.source_table.clone(),
            digest: item.digest.clone(),
        };
        assert!(item.source(slot, domain, &[basis.clone()]).is_none());
        basis.source_ref = item.source_ref;
        assert!(item.source(slot, domain, &[basis.clone()]).is_some());
        batch.slots[0].fragments[0].citations[0].material_version = content_hash("other version");
        let slot = &batch.slots[0];
        assert!(
            slot.fragments[0].citations[0]
                .source(slot, domain, &[basis])
                .is_none()
        );
    }
}
