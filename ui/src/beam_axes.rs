use bevy::prelude::*;
use fem_core::{AnalysisSetup, ElementType, FemEntityId, FemEntityRef, FemModel, UiPointerState};
use selection::SelectionState;

use crate::{assembly::axis_color, layout::SidebarPage};

#[derive(Default, Reflect, GizmoConfigGroup)]
struct BeamAxesGizmos;

pub(crate) fn register(app: &mut App) {
    app.init_gizmo_group::<BeamAxesGizmos>();
    {
        let mut configs = app.world_mut().resource_mut::<GizmoConfigStore>();
        let (config, _) = configs.config_mut::<BeamAxesGizmos>();
        config.line.width = 3.0;
        // The axes start inside the beam's rendered section.
        config.depth_bias = -1.0;
    }
    app.add_systems(PostUpdate, draw_beam_axes);
}

struct BeamAxes {
    center: Vec3,
    directions: [Vec3; 3],
    length: f32,
}

#[derive(Default)]
struct BeamAxesCache {
    target: Option<FemEntityRef>,
    axes: Option<BeamAxes>,
}

fn draw_beam_axes(
    page: Res<SidebarPage>,
    pointer: Res<UiPointerState>,
    model: Option<Res<FemModel>>,
    setup: Res<AnalysisSetup>,
    selection: Res<SelectionState>,
    mut cache: Local<BeamAxesCache>,
    mut gizmos: Gizmos<BeamAxesGizmos>,
) {
    let [target] = selection.targets.as_slice() else {
        *cache = BeamAxesCache::default();
        return;
    };
    let Some(model) = model.filter(|_| *page == SidebarPage::Model && !pointer.mesh_preview) else {
        *cache = BeamAxesCache::default();
        return;
    };

    if cache.target != Some(*target) || model.is_changed() || setup.is_changed() {
        cache.target = Some(*target);
        cache.axes = beam_axes(&model, &setup, *target);
    }

    if let Some(axes) = &cache.axes {
        for (direction, local_axis) in axes.directions.into_iter().zip([Vec3::X, Vec3::Y, Vec3::Z])
        {
            gizmos.arrow(
                axes.center,
                axes.center + direction * axes.length,
                axis_color(local_axis),
            );
        }
    }
}

fn beam_axes(model: &FemModel, setup: &AnalysisSetup, target: FemEntityRef) -> Option<BeamAxes> {
    let FemEntityId::Element(element_id) = target.entity else {
        return None;
    };
    let mesh = model.meshes.get(target.mesh_index)?;
    let element = mesh
        .elements
        .iter()
        .find(|element| element.id == element_id)?;
    if !matches!(
        element.element_type,
        ElementType::Beam611 | ElementType::Beam641
    ) {
        return None;
    }

    let [a, b, ..] = element.nodes.as_slice() else {
        return None;
    };
    let start = mesh.node_position(*a)?;
    let end = mesh.node_position(*b)?;
    let span = end - start;
    let x = span.try_normalize()?;
    let reference = setup
        .section_for_element(target.mesh_index, mesh, element_id)?
        .kind
        .beam_reference_direction(model.mesh_rotation(target.mesh_index))?;

    // FrontISTR constructs local Y from reference × X, then local Z from X × Y.
    let transverse = reference.cross(x);
    let span_length = span.length();
    if transverse.length() <= span_length * 1.0e-8 {
        return None;
    }
    let y = transverse.try_normalize()?;
    let z = x.cross(y);
    let (min, max) = mesh.bounds()?;
    let diagonal = min.distance(max);
    if !diagonal.is_finite() {
        return None;
    }
    let length = (span_length * 0.75).clamp(diagonal * 0.035, diagonal * 0.12);
    Some(BeamAxes {
        center: start + span * 0.5,
        directions: [x, y, z],
        length,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fem_core::{
        ElementId, FemElement, FemElementSet, FemMesh, FemNode, NodeId, Section, SectionKind,
    };

    #[test]
    fn selected_mixed_beam_uses_its_section_and_rotates_local_axes() {
        let mut mesh = FemMesh::new(
            vec![
                FemNode::new(NodeId(1), Vec3::ZERO),
                FemNode::new(NodeId(2), Vec3::X),
                FemNode::new(NodeId(3), Vec3::Y),
                FemNode::new(NodeId(4), Vec3::Z),
            ],
            vec![FemElement::new(
                ElementId(1),
                ElementType::Beam641,
                (1..=4).map(NodeId).collect(),
            )],
        );
        mesh.element_sets.push(FemElementSet {
            name: "FRAME".into(),
            elements: vec![ElementId(1)],
        });
        let mut model = FemModel::single_mesh("Beam", mesh);
        let mut setup = AnalysisSetup {
            sections: vec![
                Section {
                    name: "FRAME".into(),
                    mesh_index: 0,
                    material_name: "STEEL".into(),
                    element_set_name: Some("FRAME".into()),
                    kind: SectionKind::BeamWithProperties {
                        axis: [1.0, 0.0, 1.0],
                        area: 2.0,
                        iyy: 3.0,
                        izz: 4.0,
                        torsion: 5.0,
                    },
                },
                Section {
                    name: "ALL".into(),
                    mesh_index: 0,
                    material_name: "STEEL".into(),
                    element_set_name: None,
                    kind: SectionKind::Beam { area: 2.0 },
                },
            ],
            ..Default::default()
        };
        let target = FemEntityRef::element(0, ElementId(1));

        let before = beam_axes(&model, &setup, target).unwrap();
        assert_eq!(before.center, Vec3::X * 0.5);
        assert_eq!(before.directions, [Vec3::X, Vec3::Y, Vec3::Z]);

        let rotation = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        assert!(model.rotate_part_about_centroid(0, rotation));
        let after = beam_axes(&model, &setup, target).unwrap();
        assert_eq!(after.directions[0], Vec3::X);
        assert!(after.directions[1].distance(Vec3::Z) < 1.0e-6);
        assert!(after.directions[2].distance(Vec3::NEG_Y) < 1.0e-6);

        assert!(model.reset_part_pose(0));
        assert_eq!(
            beam_axes(&model, &setup, target).unwrap().directions,
            before.directions
        );

        setup.sections[0].kind = SectionKind::BeamWithProperties {
            axis: [1.0, 0.0, 0.0],
            area: 2.0,
            iyy: 3.0,
            izz: 4.0,
            torsion: 5.0,
        };
        assert!(beam_axes(&model, &setup, target).is_none());
    }
}
