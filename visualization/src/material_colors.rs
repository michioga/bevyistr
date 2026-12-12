//! Material identity is independent of part number and render entity order.
use bevy::prelude::*;
use fem_core::{AnalysisSetup, ElementId, FemMesh};
use std::collections::BTreeMap;

#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialColorMode {
    Part,
    #[default]
    Material,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum MaterialIdentity<Name = String> {
    Unassigned,
    Invalid,
    Assigned(Name),
}
pub const UNASSIGNED_MATERIAL_COLOR: Color = Color::srgb(0.48, 0.51, 0.55);
pub const INVALID_MATERIAL_COLOR: Color = Color::srgb(0.95, 0.16, 0.65);

pub fn material_identity_color(name: &str) -> Color {
    // Stable FNV-1a, not RandomState (which changes between runs). A full hue
    // range avoids a tiny modulo palette; names remain visible in the legend.
    let hash = name.bytes().fold(2166136261u32, |hash, byte| {
        (hash ^ byte as u32).wrapping_mul(16777619)
    });
    Color::hsl((hash as f64 / u32::MAX as f64 * 360.0) as f32, 0.48, 0.58)
}
impl MaterialIdentity {
    pub(crate) fn color(&self) -> Color {
        match self {
            Self::Unassigned => UNASSIGNED_MATERIAL_COLOR,
            Self::Invalid => INVALID_MATERIAL_COLOR,
            Self::Assigned(name) => material_identity_color(name),
        }
    }
}

pub(crate) fn resolve_materials(
    setup: &AnalysisSetup,
    mesh_index: usize,
    mesh: &FemMesh,
) -> BTreeMap<ElementId, MaterialIdentity> {
    material_identities(setup, mesh_index, mesh)
        .map(|(id, identity)| {
            let identity = match identity {
                MaterialIdentity::Unassigned => MaterialIdentity::Unassigned,
                MaterialIdentity::Invalid => MaterialIdentity::Invalid,
                MaterialIdentity::Assigned(name) => MaterialIdentity::Assigned(name.to_owned()),
            };
            (id, identity)
        })
        .collect()
}

/// Number of elements without a section or with an unresolved material assignment.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct MaterialAssignmentIssues {
    pub unassigned: usize,
    pub invalid: usize,
}

pub fn count_material_assignment_issues(
    setup: &AnalysisSetup,
    mesh_index: usize,
    mesh: &FemMesh,
) -> MaterialAssignmentIssues {
    if setup.sections_for_mesh(mesh_index).next().is_none() {
        return MaterialAssignmentIssues {
            unassigned: mesh.elements.len(),
            invalid: 0,
        };
    }
    let mut issues = MaterialAssignmentIssues::default();
    for (_, identity) in material_identities(setup, mesh_index, mesh) {
        match identity {
            MaterialIdentity::Unassigned => issues.unassigned += 1,
            MaterialIdentity::Invalid => issues.invalid += 1,
            MaterialIdentity::Assigned(_) => {}
        }
    }
    issues
}

fn material_identities<'a>(
    setup: &'a AnalysisSetup,
    mesh_index: usize,
    mesh: &'a FemMesh,
) -> impl Iterator<Item = (ElementId, MaterialIdentity<&'a str>)> + 'a {
    let sections = setup.build_element_section_map(mesh_index, mesh);
    let mut names = BTreeMap::<&str, usize>::new();
    for material in &setup.materials {
        if !material.name.trim().is_empty() {
            *names.entry(&material.name).or_default() += 1;
        }
    }
    // Specific groups override whole-mesh defaults. Track competing materials
    // using None for an element that has more than one group material.
    let mut owners = BTreeMap::<ElementId, Option<&str>>::new();
    for section in setup.sections_for_mesh(mesh_index) {
        if let Some(group) = section
            .element_set_name
            .as_ref()
            .and_then(|name| mesh.element_sets.iter().find(|group| &group.name == name))
        {
            let name = section.material_name.as_str();
            for &id in &group.elements {
                let owner = owners.entry(id).or_insert(Some(name));
                if *owner != Some(name) {
                    *owner = None;
                }
            }
        }
    }
    mesh.elements.iter().map(move |element| {
        let identity = match sections.get(&element.id) {
            None => MaterialIdentity::Unassigned,
            Some(section)
                if names.get(section.material_name.as_str()) == Some(&1)
                    && owners.get(&element.id) != Some(&None) =>
            {
                MaterialIdentity::Assigned(section.material_name.as_str())
            }
            _ => MaterialIdentity::Invalid,
        };
        (element.id, identity)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fem_core::{FemElementSet, SectionKind};
    #[test]
    fn identity_is_stable_and_not_based_on_part_number() {
        assert_eq!(
            material_identity_color("STEEL"),
            material_identity_color("STEEL")
        );
        assert_ne!(
            material_identity_color("STEEL"),
            material_identity_color("AL6082")
        );
        let mesh = FemMesh::demo_hex8();
        let mut setup = AnalysisSetup::default();
        setup.add_material("STEEL", Some(210e9), Some(0.3), Some(7850.0));
        for index in [0, 1] {
            setup.add_section(index, "STEEL", None, SectionKind::Solid);
        }
        assert_eq!(
            resolve_materials(&setup, 0, &mesh),
            resolve_materials(&setup, 1, &mesh)
        );
        assert!(
            resolve_materials(&setup, 2, &mesh)
                .values()
                .all(|color| *color == MaterialIdentity::Unassigned)
        );
    }
    #[test]
    fn group_precedence_missing_materials_and_conflicts_are_explicit() {
        let mut mesh = FemMesh::demo_hex8();
        let mut setup = AnalysisSetup::default();
        mesh.element_sets.push(FemElementSet {
            name: "PATCH".into(),
            elements: vec![ElementId(0)],
        });
        for name in ["A", "B"] {
            setup.add_material(name, Some(1.0), Some(0.3), None);
        }
        setup.add_section(0, "A", None, SectionKind::Solid);
        setup.add_section(0, "B", Some("PATCH".into()), SectionKind::Solid);
        assert_eq!(
            resolve_materials(&setup, 0, &mesh)[&ElementId(0)],
            MaterialIdentity::Assigned("B".into())
        );
        setup.add_section(0, "A", Some("PATCH".into()), SectionKind::Solid);
        assert_eq!(
            resolve_materials(&setup, 0, &mesh)[&ElementId(0)],
            MaterialIdentity::Invalid
        );
        setup.sections.truncate(1);
        setup.materials.clear();
        assert_eq!(
            resolve_materials(&setup, 0, &mesh)[&ElementId(0)],
            MaterialIdentity::Invalid
        );
    }
}
