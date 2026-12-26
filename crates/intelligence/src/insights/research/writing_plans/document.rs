use super::Resolved;
use crate::insights::research::{composition::Pin, read::ReadError};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Source {
    Work {
        profile_ref: Uuid,
        evaluation_ref: Uuid,
    },
    ReaderQuote {
        material_ref: Uuid,
        revision_ref: Uuid,
        evidence_ref: Uuid,
    },
    SelectionFragment {
        topic_ref: Uuid,
        plan_ref: Uuid,
        revision_ref: Uuid,
        fragment_key: String,
        slot_key: String,
    },
}

impl Source {
    pub(super) fn pin(&self) -> Option<(Uuid, Pin)> {
        let Self::SelectionFragment {
            topic_ref,
            plan_ref,
            revision_ref,
            fragment_key,
            slot_key,
        } = self
        else {
            return None;
        };
        Some((
            *topic_ref,
            Pin {
                plan_ref: *plan_ref,
                revision_ref: *revision_ref,
                fragment_key: fragment_key.clone(),
                slot_key: slot_key.clone(),
                note: None,
            },
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Usage {
    Candidate,
    Adopted,
    ReferenceOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Slot {
    Opening,
    Body,
    Contrast,
    Visual,
    Title,
    Ending,
    Reference,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Paragraph {
    id: Uuid,
    text: String,
    material_id: Option<Uuid>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Material {
    pub(super) id: Uuid,
    pub(super) source: Source,
    usage: Usage,
    slot: Option<Slot>,
    note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Position {
    x: f64,
    y: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    paragraphs: Vec<Paragraph>,
    pub(super) materials: Vec<Material>,
    layout: BTreeMap<Uuid, Position>,
}

impl Document {
    pub(super) fn valid(&self, title: &str) -> bool {
        let cards: BTreeSet<_> = self.materials.iter().map(|material| material.id).collect();
        let paragraphs: BTreeSet<_> = self
            .paragraphs
            .iter()
            .map(|paragraph| paragraph.id)
            .collect();
        title.chars().count() <= 200
            && !title.contains('\0')
            && self.materials.len() <= 64
            && self.paragraphs.len() <= 256
            && cards.len() == self.materials.len()
            && paragraphs.len() == self.paragraphs.len()
            && self.paragraphs.iter().all(|paragraph| {
                !paragraph.text.contains('\0')
                    && paragraph.text.chars().count() <= 20_000
                    && paragraph.material_id.is_none_or(|id| cards.contains(&id))
            })
            && self.materials.iter().all(|material| {
                material
                    .note
                    .as_ref()
                    .is_none_or(|note| !note.contains('\0') && note.chars().count() <= 2000)
                    && material.source.pin().is_none_or(|(_, pin)| pin.valid())
            })
            && self
                .layout
                .iter()
                .all(|(id, point)| cards.contains(id) && point.x.is_finite() && point.y.is_finite())
    }

    pub(super) fn redact(&mut self, sources: &[Resolved]) {
        for (card, resolved) in self.materials.iter_mut().zip(sources) {
            if resolved.unavailable() {
                card.note = None;
            }
            if resolved.expression_only {
                card.usage = Usage::ReferenceOnly;
            }
        }
        for paragraph in &mut self.paragraphs {
            if paragraph.material_id.is_some_and(|id| {
                sources
                    .iter()
                    .any(|source| source.material_id == id && !source.can_link_paragraph())
            }) {
                paragraph.text.clear();
            }
        }
    }

    // Preserve hidden edits on safe saves of the same links. A redacted response
    // contains empty text and notes, which must never overwrite the saved originals.
    pub(super) fn check_links(
        &mut self,
        previous: Option<(&Self, &[Resolved])>,
        sources: &[Resolved],
    ) -> Result<(), ReadError> {
        for (card, resolved) in self.materials.iter_mut().zip(sources) {
            let prior = previous.and_then(|(doc, _)| {
                doc.materials
                    .iter()
                    .find(|old| old.id == card.id && old.source == card.source)
            });
            if resolved.unavailable() {
                let old = prior.ok_or(ReadError::NotVisible)?;
                if card.note.is_some() && card.note != old.note {
                    return Err(ReadError::VersionChanged);
                }
                card.note.clone_from(&old.note);
            }
            if resolved.expression_only {
                card.usage = Usage::ReferenceOnly;
            }
        }
        for paragraph in &mut self.paragraphs {
            let current = paragraph
                .material_id
                .and_then(|id| sources.iter().find(|source| source.material_id == id));
            let old = previous.and_then(|(doc, checks)| {
                let old = doc.paragraphs.iter().find(|old| old.id == paragraph.id)?;
                let old_card = doc
                    .materials
                    .iter()
                    .find(|card| Some(card.id) == old.material_id)?;
                let state = checks
                    .iter()
                    .find(|state| state.material_id == old_card.id)?;
                Some((old, old_card, state))
            });
            let old_hidden = old.filter(|(_, _, state)| !state.can_link_paragraph());
            let new_hidden = current.is_some_and(|state| !state.can_link_paragraph());
            if old_hidden.is_some() || new_hidden {
                let retained = old_hidden.filter(|(_, old_card, _)| {
                    self.materials.iter().any(|card| {
                        Some(card.id) == paragraph.material_id
                            && card.id == old_card.id
                            && card.source == old_card.source
                    })
                });
                if !paragraph.text.is_empty()
                    && !retained.is_some_and(|(old, _, _)| paragraph.text == old.text)
                {
                    return Err(ReadError::VersionChanged);
                }
                if let Some((old, _, _)) = retained {
                    paragraph.text.clone_from(&old.text);
                }
            }
        }
        Ok(())
    }
}
