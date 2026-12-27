use super::{
    Resolved,
    pins::{Bindings, ExpressionPin},
};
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
                self.materials.iter().zip(sources).any(|(card, source)| {
                    card.id == id
                        && (card.usage == Usage::ReferenceOnly || !source.can_link_paragraph())
                })
            }) {
                paragraph.text.clear();
            }
        }
    }

    // Preserve hidden edits on safe saves of the same links. A redacted response
    // contains empty text and notes, which must never overwrite the saved originals.
    pub(super) fn check_links(
        &mut self,
        previous: Option<(Bindings<'_>, &[Resolved])>,
        sources: &[Resolved],
        pins: &[ExpressionPin],
    ) -> Result<(), ReadError> {
        for (index, (card, resolved)) in self.materials.iter_mut().zip(sources).enumerate() {
            let pin = pins.iter().find(|pin| pin.material_id == card.id);
            let prior = previous.and_then(|(old, checks)| {
                let index = old
                    .document
                    .materials
                    .iter()
                    .position(|item| item.id == card.id)?;
                Some((
                    &old.document.materials[index],
                    &checks[index],
                    old.retains(card, pin),
                ))
            });
            if resolved.unavailable() {
                let (old, _, _) = prior
                    .filter(|(_, _, retained)| *retained)
                    .ok_or(ReadError::NotVisible)?;
                if card.note.is_some() && card.note != old.note {
                    return Err(ReadError::InvalidMaterialBinding {
                        material_id: card.id,
                        index,
                        field: "note",
                    });
                }
                card.note.clone_from(&old.note);
            } else if prior.is_some_and(|(old, state, retained)| {
                !retained && state.unavailable() && old.note.is_some() && card.note.is_some()
            }) {
                return Err(ReadError::InvalidMaterialBinding {
                    material_id: card.id,
                    index,
                    field: "note",
                });
            }
            if resolved.expression_only {
                card.usage = Usage::ReferenceOnly;
            }
        }
        for paragraph in &mut self.paragraphs {
            let current = paragraph.material_id.and_then(|id| {
                self.materials
                    .iter()
                    .enumerate()
                    .find(|(_, card)| card.id == id)
            });
            let prior = previous.and_then(|(old, checks)| {
                let part = old
                    .document
                    .paragraphs
                    .iter()
                    .find(|part| part.id == paragraph.id)?;
                let (index, card) = old
                    .document
                    .materials
                    .iter()
                    .enumerate()
                    .find(|(_, card)| Some(card.id) == part.material_id)?;
                let hidden =
                    card.usage == Usage::ReferenceOnly || !checks[index].can_link_paragraph();
                Some((old, part, index, card, hidden))
            });
            let same_link = prior.is_some_and(|(old, _, _, old_card, _)| {
                current.is_some_and(|(_, card)| {
                    card.id == old_card.id
                        && old.retains(card, pins.iter().find(|pin| pin.material_id == card.id))
                })
            });
            if let Some((_, old_part, index, card, true)) = prior {
                if same_link && (paragraph.text.is_empty() || paragraph.text == old_part.text) {
                    paragraph.text.clone_from(&old_part.text);
                    continue;
                }
                if !paragraph.text.is_empty() {
                    return Err(ReadError::InvalidMaterialBinding {
                        material_id: card.id,
                        index,
                        field: "paragraphs",
                    });
                }
            }
            let Some((index, card)) = current else {
                continue;
            };
            let hidden = card.usage == Usage::ReferenceOnly || !sources[index].can_link_paragraph();
            let silently_reassigned = !same_link
                && !paragraph.text.is_empty()
                && prior.is_some_and(|(_, old_part, _, old_card, _)| {
                    card.id == old_card.id && paragraph.text == old_part.text
                });
            if hidden || silently_reassigned {
                return Err(ReadError::InvalidMaterialBinding {
                    material_id: card.id,
                    index,
                    field: "paragraphs",
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn material(id: u128) -> Material {
        Material {
            id: Uuid::from_u128(id),
            source: Source::Work {
                profile_ref: Uuid::from_u128(1000),
                evaluation_ref: Uuid::from_u128(2000),
            },
            usage: Usage::Candidate,
            slot: None,
            note: Some("注".repeat(2000)),
        }
    }

    #[test]
    fn document_validates_character_and_count_boundaries() {
        let title = "题".repeat(200);
        let mut document = Document {
            materials: (1..=64).map(material).collect(),
            paragraphs: (1..=256)
                .map(|index| Paragraph {
                    id: Uuid::from_u128(index),
                    text: String::new(),
                    material_id: None,
                })
                .collect(),
            layout: BTreeMap::new(),
        };
        document.paragraphs[0].text = "🙂".repeat(20_000);
        document
            .layout
            .insert(document.materials[0].id, Position { x: -4.25, y: 150.0 });
        assert!(document.valid(&title));
        assert!(!document.valid(&(title.clone() + "长")));
        document.paragraphs[0].text.push('碎');
        assert!(!document.valid(&title));
        document.paragraphs[0].text.pop();
        document.materials[0].note.as_mut().unwrap().push('注');
        assert!(!document.valid(&title));
        document.materials[0].note.as_mut().unwrap().pop();
        document.materials.push(material(65));
        assert!(!document.valid(&title));
        document.materials.pop();
        document.paragraphs.push(Paragraph {
            id: Uuid::from_u128(257),
            text: String::new(),
            material_id: None,
        });
        assert!(!document.valid(&title));
        document.paragraphs.pop();
        document.layout.values_mut().next().unwrap().x = f64::INFINITY;
        assert!(!document.valid(&title));
    }
}
