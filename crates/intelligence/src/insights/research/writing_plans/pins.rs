use super::{
    Resolved, Result,
    document::{Document, Material, Source},
};
use crate::insights::research::read::ReadError;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeSet;
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct ExpressionPin {
    pub material_id: Uuid,
    pub revision_ref: Uuid,
    pub fragment_key: String,
}

pub(super) fn deserialize<'de, D>(
    input: D,
) -> std::result::Result<Option<Vec<ExpressionPin>>, D::Error>
where
    D: Deserializer<'de>,
{
    Vec::deserialize(input).map(Some)
}

#[derive(Clone, Copy)]
pub(super) struct Bindings<'a> {
    pub document: &'a Document,
    pub pins: &'a [ExpressionPin],
}

impl Bindings<'_> {
    pub(super) fn find(&self, material: Uuid) -> Option<&ExpressionPin> {
        self.pins.iter().find(|pin| pin.material_id == material)
    }

    pub(super) fn same_source(&self, material: &Material) -> bool {
        self.document
            .materials
            .iter()
            .any(|prior| prior.id == material.id && prior.source == material.source)
    }

    pub(super) fn retains(&self, material: &Material, pin: Option<&ExpressionPin>) -> bool {
        self.same_source(material) && self.find(material.id) == pin
    }
}

pub(super) fn prepare(
    document: &Document,
    requested: Option<Vec<ExpressionPin>>,
    prior: Option<Bindings<'_>>,
) -> Result<Vec<ExpressionPin>> {
    let Some(mut pins) = requested else {
        return Ok(document
            .materials
            .iter()
            .filter_map(|material| {
                prior
                    .as_ref()
                    .filter(|prior| prior.same_source(material))
                    .and_then(|prior| prior.find(material.id))
            })
            .cloned()
            .collect());
    };
    let mut ids = BTreeSet::new();
    for (index, pin) in pins.iter().enumerate() {
        let material_index = document
            .materials
            .iter()
            .position(|material| material.id == pin.material_id);
        if pin.material_id.is_nil()
            || pin.revision_ref.is_nil()
            || pin.fragment_key.trim().is_empty()
            || pin.fragment_key.len() > 512
            || pin.fragment_key.contains('\0')
            || !ids.insert(pin.material_id)
            || material_index
                .is_none_or(|i| !matches!(document.materials[i].source, Source::Work { .. }))
        {
            return Err(ReadError::InvalidMaterialBinding {
                material_id: pin.material_id,
                index: material_index.unwrap_or(index),
                field: "expression_pins",
            });
        }
    }
    // Stable storage order also makes an unchanged set a no-op save.
    pins.sort_by_key(|pin| {
        document
            .materials
            .iter()
            .position(|material| material.id == pin.material_id)
    });
    Ok(pins)
}

pub(super) fn check(
    bindings: Bindings<'_>,
    prior: Option<Bindings<'_>>,
    resolved: &[Resolved],
) -> Result<()> {
    for (index, (material, source)) in bindings.document.materials.iter().zip(resolved).enumerate()
    {
        let Some(pin) = bindings.find(material.id) else {
            continue;
        };
        if source.unavailable() && prior.is_none_or(|prior| !prior.retains(material, Some(pin))) {
            return Err(ReadError::InvalidMaterialBinding {
                material_id: material.id,
                index,
                field: "expression_pins",
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn legacy_input_retains_only_unchanged_material_and_exact_source() {
        let id = Uuid::from_u128(1);
        let profile = Uuid::from_u128(2);
        let evaluation = Uuid::from_u128(3);
        let document = |evaluation| {
            serde_json::from_value(json!({
                "materials": [{"id": id, "usage": "candidate", "source": {
                    "kind": "work", "profile_ref": profile, "evaluation_ref": evaluation
                }}],
                "paragraphs": [], "layout": {}
            }))
            .unwrap()
        };
        let current = document(evaluation);
        let pins = vec![ExpressionPin {
            material_id: id,
            revision_ref: Uuid::from_u128(4),
            fragment_key: "title".into(),
        }];
        let prior = Some(Bindings {
            document: &current,
            pins: &pins,
        });
        assert_eq!(prepare(&current, None, prior).unwrap(), pins);
        assert!(
            prepare(&document(Uuid::from_u128(5)), None, prior)
                .unwrap()
                .is_empty()
        );
        assert!(prepare(&current, Some(vec![]), prior).unwrap().is_empty());
        assert!(matches!(
            prepare(&current, Some(vec![pins[0].clone(), pins[0].clone()]), prior),
            Err(ReadError::InvalidMaterialBinding { material_id, index: 0, field: "expression_pins" })
                if material_id == id
        ));
        let mut missing = pins.clone();
        missing[0].material_id = Uuid::from_u128(6);
        assert!(matches!(
            prepare(&current, Some(missing), prior),
            Err(ReadError::InvalidMaterialBinding {
                index: 0,
                field: "expression_pins",
                ..
            })
        ));
    }
}
