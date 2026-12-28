//! Visualization of boundary conditions and loads: constraint symbols
//! (cones along each restrained translational axis) and load arrows
//! (cylinder shaft + cone head, scaled by relative magnitude).
//!
//! This is the visual half of CLAUDE.md's "human ↔ solver" bridge applied
//! to analysis setup — a `.cnt` file's `!BOUNDARY`/`!CLOAD` blocks are just
//! numbers until you can see where they land on the model.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Mesh3d, PrimitiveTopology};
use bevy::pbr::MeshMaterial3d;
use bevy::prelude::*;
use std::collections::HashSet;

use fem_core::{AnalysisSetup, FemModel};

use crate::demo_mesh::model_visual_scale;

/// Marker for every entity spawned by [`spawn_boundary_visuals`], so a
/// later reload can despawn exactly this set before respawning.
#[derive(Component)]
pub struct BoundaryVisual;

/// Type of provisional load currently being authored in the viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryLoadPreviewKind {
    Nodal,

    Pressure,

    Gravity,
}

/// One view-only arrow pointing toward its application point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoundaryLoadPreviewArrow {
    pub origin: Vec3,

    pub direction: Vec3,
}

/// One provisional moment shown as a right-hand-rule arc about `axis`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoundaryLoadPreviewMoment {
    pub origin: Vec3,

    pub axis: Vec3,
}

/// View-only load feedback assembled by the UI from the current selection.
/// It never becomes solver input until the user presses an Apply button.
#[derive(Resource, Debug, Clone, PartialEq, Default)]
pub struct BoundaryLoadPreview {
    pub kind: Option<BoundaryLoadPreviewKind>,

    pub arrows: Vec<BoundaryLoadPreviewArrow>,

    pub moments: Vec<BoundaryLoadPreviewMoment>,
}

#[derive(Component)]
pub struct BoundaryLoadPreviewVisual;

/// Toggle for whether boundary condition / load symbols are drawn at all.
#[derive(Resource, Debug, Clone, Copy)]
pub struct BoundaryVisualSettings {
    pub show_constraints: bool,
    pub show_result_bc: bool,
    pub show_loads: bool,
}

impl Default for BoundaryVisualSettings {
    fn default() -> Self {
        Self {
            show_constraints: true,
            show_result_bc: true,
            show_loads: true,
        }
    }
}

const CONSTRAINT_COLOR: Color = Color::srgb(0.95, 0.30, 0.20);
const ROTATION_CONSTRAINT_COLOR: Color = Color::srgb(0.96, 0.30, 0.66);
const LOAD_COLOR: Color = Color::srgb(0.95, 0.65, 0.10);
const PRESSURE_COLOR: Color = Color::srgb(0.35, 0.75, 0.95);
const GRAVITY_COLOR: Color = Color::srgb(0.70, 0.55, 0.95);
const MAX_PREVIEW_ARROWS: usize = 2_000;

/// Rebuilds one combined provisional-arrow mesh when the current selection
/// or load authoring settings change. Combining arrows keeps previewing a
/// large node group or pressure surface from creating thousands of entities.
pub fn spawn_boundary_load_preview(
    mut commands: Commands,
    model: Option<Res<FemModel>>,
    preview: Res<BoundaryLoadPreview>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    existing: Query<Entity, With<BoundaryLoadPreviewVisual>>,
) {
    let model_changed = model.as_ref().is_some_and(|model| model.is_changed());
    if !preview.is_changed() && !model_changed {
        return;
    }

    for entity in &existing {
        commands.entity(entity).despawn();
    }

    let Some(kind) = preview.kind else {
        return;
    };
    let Some(model) = model.as_deref() else {
        return;
    };
    let size = boundary_symbol_size(model);
    let Some(mesh) = build_load_preview_mesh(&preview.arrows, &preview.moments, size) else {
        return;
    };
    let color = match kind {
        BoundaryLoadPreviewKind::Nodal => LOAD_COLOR,
        BoundaryLoadPreviewKind::Pressure => PRESSURE_COLOR,
        BoundaryLoadPreviewKind::Gravity => GRAVITY_COLOR,
    };
    let material = materials.add(StandardMaterial {
        base_color: color.with_alpha(0.88),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        cull_mode: None,
        depth_bias: 4.0,
        ..default()
    });

    commands.spawn((
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(material),
        Transform::default(),
        BoundaryLoadPreviewVisual,
        Name::new("Boundary load preview"),
    ));
}

fn build_load_preview_mesh(
    arrows: &[BoundaryLoadPreviewArrow],
    moments: &[BoundaryLoadPreviewMoment],
    size: f32,
) -> Option<Mesh> {
    if arrows.is_empty() && moments.is_empty() {
        return None;
    }

    let stride = arrows.len().div_ceil(MAX_PREVIEW_ARROWS).max(1);
    let sampled = arrows.iter().step_by(stride).take(MAX_PREVIEW_ARROWS);
    let mut positions = Vec::new();
    let mut normals = Vec::new();

    for arrow in sampled {
        append_load_preview_arrow(
            &mut positions,
            &mut normals,
            arrow.origin,
            arrow.direction,
            size,
            6,
        );
    }

    let moment_stride = moments.len().div_ceil(MAX_PREVIEW_ARROWS).max(1);
    for moment in moments
        .iter()
        .step_by(moment_stride)
        .take(MAX_PREVIEW_ARROWS)
    {
        append_moment_arc(
            &mut positions,
            &mut normals,
            moment.origin,
            moment.axis,
            size * 1.15,
            size * 0.13,
            16,
            4,
        );
    }

    (!positions.is_empty()).then(|| {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    })
}

fn append_load_preview_arrow(
    positions: &mut Vec<[f32; 3]>,
    normals: &mut Vec<[f32; 3]>,
    target: Vec3,
    direction: Vec3,
    size: f32,
    sides: usize,
) {
    let length = size * 2.4;
    append_arrow(
        positions,
        normals,
        target - direction.normalize_or_zero() * length,
        direction,
        length,
        size * 0.12,
        size * 0.32,
        sides,
    );
}

fn append_arrow(
    positions: &mut Vec<[f32; 3]>,
    normals: &mut Vec<[f32; 3]>,
    shaft_start: Vec3,
    direction: Vec3,
    length: f32,
    shaft_radius: f32,
    head_radius: f32,
    sides: usize,
) {
    let Some(direction) = direction.try_normalize() else {
        return;
    };
    let helper = if direction.dot(Vec3::Y).abs() < 0.9 {
        Vec3::Y
    } else {
        Vec3::X
    };
    let tangent = direction.cross(helper).normalize();
    let bitangent = direction.cross(tangent).normalize();
    let target = shaft_start + direction * length;
    let head_base = target - direction * (length * 0.35);

    for side in 0..sides {
        let angle0 = std::f32::consts::TAU * side as f32 / sides as f32;
        let angle1 = std::f32::consts::TAU * (side + 1) as f32 / sides as f32;
        let radial0 = tangent * angle0.cos() + bitangent * angle0.sin();
        let radial1 = tangent * angle1.cos() + bitangent * angle1.sin();
        let shaft_a0 = shaft_start + radial0 * shaft_radius;
        let shaft_a1 = shaft_start + radial1 * shaft_radius;
        let shaft_b0 = head_base + radial0 * shaft_radius;
        let shaft_b1 = head_base + radial1 * shaft_radius;
        let head0 = head_base + radial0 * head_radius;
        let head1 = head_base + radial1 * head_radius;

        append_triangle(positions, normals, shaft_a0, shaft_b0, shaft_b1);
        append_triangle(positions, normals, shaft_a0, shaft_b1, shaft_a1);
        append_triangle(positions, normals, target, head0, head1);
    }
}

/// Appends a curved right-hand-rule arrow around `axis`. A low-poly tube is
/// used rather than Bevy entities per segment so thousands of selected nodes
/// still produce one preview mesh.
fn append_moment_arc(
    positions: &mut Vec<[f32; 3]>,
    normals: &mut Vec<[f32; 3]>,
    center: Vec3,
    axis: Vec3,
    radius: f32,
    tube_radius: f32,
    arc_segments: usize,
    tube_sides: usize,
) {
    let Some(axis) = axis.try_normalize() else {
        return;
    };
    let Some((u, v)) = perpendicular_basis(axis) else {
        return;
    };
    let arc_segments = arc_segments.max(3);
    let tube_sides = tube_sides.max(3);
    let start = -std::f32::consts::PI * 0.75;
    let sweep = std::f32::consts::PI * 1.50;

    for segment in 0..arc_segments {
        let theta0 = start + sweep * segment as f32 / arc_segments as f32;
        let theta1 = start + sweep * (segment + 1) as f32 / arc_segments as f32;
        let radial0 = u * theta0.cos() + v * theta0.sin();
        let radial1 = u * theta1.cos() + v * theta1.sin();
        let center0 = center + radial0 * radius;
        let center1 = center + radial1 * radius;

        for side in 0..tube_sides {
            let phi0 = std::f32::consts::TAU * side as f32 / tube_sides as f32;
            let phi1 = std::f32::consts::TAU * (side + 1) as f32 / tube_sides as f32;
            let ring00 = center0 + (radial0 * phi0.cos() + axis * phi0.sin()) * tube_radius;
            let ring01 = center0 + (radial0 * phi1.cos() + axis * phi1.sin()) * tube_radius;
            let ring10 = center1 + (radial1 * phi0.cos() + axis * phi0.sin()) * tube_radius;
            let ring11 = center1 + (radial1 * phi1.cos() + axis * phi1.sin()) * tube_radius;
            append_triangle(positions, normals, ring00, ring10, ring11);
            append_triangle(positions, normals, ring00, ring11, ring01);
        }
    }

    let end = start + sweep;
    let radial = u * end.cos() + v * end.sin();
    let tangent = (-u * end.sin() + v * end.cos()).normalize();
    let base_center = center + radial * radius;
    append_oriented_cone(
        positions,
        normals,
        base_center,
        base_center + tangent * radius * 0.42,
        tube_radius * 2.4,
        tube_sides.max(6),
    );
}

fn perpendicular_basis(axis: Vec3) -> Option<(Vec3, Vec3)> {
    let helper = if axis.dot(Vec3::Y).abs() < 0.9 {
        Vec3::Y
    } else {
        Vec3::X
    };
    let u = axis.cross(helper).try_normalize()?;
    let v = axis.cross(u).try_normalize()?;
    Some((u, v))
}

fn append_oriented_cone(
    positions: &mut Vec<[f32; 3]>,
    normals: &mut Vec<[f32; 3]>,
    base_center: Vec3,
    tip: Vec3,
    radius: f32,
    sides: usize,
) {
    let Some(direction) = (tip - base_center).try_normalize() else {
        return;
    };
    let Some((u, v)) = perpendicular_basis(direction) else {
        return;
    };
    for side in 0..sides {
        let angle0 = std::f32::consts::TAU * side as f32 / sides as f32;
        let angle1 = std::f32::consts::TAU * (side + 1) as f32 / sides as f32;
        let ring0 = base_center + (u * angle0.cos() + v * angle0.sin()) * radius;
        let ring1 = base_center + (u * angle1.cos() + v * angle1.sin()) * radius;
        append_triangle(positions, normals, tip, ring0, ring1);
        append_triangle(positions, normals, base_center, ring1, ring0);
    }
}

#[derive(Component)]
pub(crate) struct ConstraintSymbol;

#[derive(Default)]
pub(crate) struct SymbolCache {
    contour: Option<crate::ContourSettings>,
    size: Option<f32>,
}

#[derive(Clone, Copy)]
struct Deformation<'a> {
    results: &'a fem_core::FemResultSet,
    contour: &'a crate::ContourSettings,
}

fn anchor(
    mesh: &fem_core::FemMesh,
    part: usize,
    id: fem_core::NodeId,
    deformation: Option<Deformation<'_>>,
) -> Option<Vec3> {
    let position = mesh.node_position(id)?;
    let Some(Deformation { results, contour }) = deformation else {
        return Some(position);
    };
    if !contour.show_deformation {
        return Some(position);
    }
    let Some(&index) = mesh.topology.node_indices.get(&id) else {
        return Some(position);
    };
    let displacement = results.by_mesh.get(part)
        .and_then(|steps| steps.get(contour.step_index))
        .and_then(|step| step.field_by_name(&contour.displacement_field))
        .filter(|field| matches!(field, fem_core::ResultField::NodeVector {values,..} if values.len()==mesh.nodes.len()));
    Some(crate::result_probe::deformed_position(
        position,
        index,
        displacement,
        contour.deformation_scale,
    ))
}

/// (Re)spawns constraint cones and load arrows whenever [`AnalysisSetup`]
/// or [`BoundaryVisualSettings`] changes.
///
/// Despawns the previous set first — this mirrors
/// [`crate::demo_mesh::respawn_visuals_on_reload`]'s approach rather than
/// trying to diff individual BCs/loads, since `.cnt` files are typically
/// loaded once per session and the set count is small (tens to low
/// hundreds), so a full rebuild is cheap and far simpler than incremental
/// updates.
pub(crate) fn spawn_boundary_visuals(
    mut commands: Commands,
    model: Option<Res<FemModel>>,
    setup: Option<Res<AnalysisSetup>>,
    settings: Res<BoundaryVisualSettings>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    existing: Query<Entity, With<BoundaryVisual>>,
    view: Option<Res<crate::VisualizationSettings>>,
    results: Option<Res<fem_core::FemResultSet>>,
    geometry: Option<Res<fem_core::ResultGeometry>>,
    mut cache: Local<SymbolCache>,
) {
    let model_changed = model.as_ref().is_some_and(|m| m.is_changed());
    if model_changed {
        cache.size = None;
    }
    let rebuild =
        model_changed || setup.as_ref().is_some_and(|s| s.is_changed()) || settings.is_changed();
    let contour = view.as_ref().and_then(|v| v.contour.as_ref()).filter(|_| {
        geometry
            .as_ref()
            .is_none_or(|g| g.visible && g.model.is_none())
    });
    let visible = if contour.is_some() {
        settings.show_result_bc
    } else {
        settings.show_constraints
    };
    let loads_visible = if contour.is_some() {
        visible
    } else {
        settings.show_loads
    };
    let changed = cache.contour.as_ref() != contour;
    let switched = cache.contour.is_some() != contour.is_some();
    if changed {
        cache.contour = contour.cloned();
    }
    if !rebuild
        && !switched
        && !(visible
            && (changed
                || contour.is_some_and(|c| c.show_deformation)
                    && results.as_ref().is_some_and(|r| r.is_changed())))
    {
        return;
    }
    let deformation = contour
        .zip(results.as_deref())
        .map(|(contour, results)| Deformation { contour, results });
    for entity in &existing {
        commands.entity(entity).despawn();
    }

    let Some(model) = model.as_deref() else {
        return;
    };
    let Some(setup) = setup.as_deref() else {
        return;
    };

    if setup.is_empty() {
        return;
    }

    let symbol_size = *cache
        .size
        .get_or_insert_with(|| boundary_symbol_size(model));

    if visible && !setup.boundary_conditions.is_empty() {
        let constraint_material = materials.add(StandardMaterial {
            base_color: CONSTRAINT_COLOR,
            unlit: true,
            cull_mode: None,
            ..default()
        });
        let rotation_constraint_material = materials.add(StandardMaterial {
            base_color: ROTATION_CONSTRAINT_COLOR,
            unlit: true,
            cull_mode: None,
            ..default()
        });
        spawn_constraint_symbols(
            &mut commands,
            &mut meshes,
            model,
            setup,
            symbol_size,
            constraint_material,
            rotation_constraint_material,
            deformation,
        );
    }

    if loads_visible {
        let load_material = materials.add(StandardMaterial {
            base_color: LOAD_COLOR,
            unlit: true,
            cull_mode: None,
            ..default()
        });
        let pressure_material = materials.add(StandardMaterial {
            base_color: PRESSURE_COLOR,
            unlit: true,
            ..default()
        });
        let gravity_material = materials.add(StandardMaterial {
            base_color: GRAVITY_COLOR,
            unlit: true,
            ..default()
        });

        spawn_load_arrows(
            &mut commands,
            &mut meshes,
            model,
            setup,
            symbol_size,
            load_material,
            deformation,
        );
        spawn_dload_arrows(
            &mut commands,
            &mut meshes,
            model,
            setup,
            symbol_size,
            pressure_material,
            gravity_material,
            deformation,
        );
    }
}

/// Cones represent restrained translations; magenta rings represent
/// restrained rotations about their normal axis.
fn spawn_constraint_symbols(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    model: &FemModel,
    setup: &AnalysisSetup,
    size: f32,
    translation_material: Handle<StandardMaterial>,
    rotation_material: Handle<StandardMaterial>,
    deformation: Option<Deformation<'_>>,
) {
    if let Some(mesh) = build_constraint_mesh(model, setup, size, deformation) {
        commands.spawn((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(translation_material),
            Transform::default(),
            BoundaryVisual,
            ConstraintSymbol,
            Name::new("Translational constraint symbols"),
        ));
    }
    if let Some(mesh) = build_rotation_constraint_mesh(model, setup, size, deformation) {
        commands.spawn((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(rotation_material),
            Transform::default(),
            BoundaryVisual,
            ConstraintSymbol,
            Name::new("Rotational constraint symbols"),
        ));
    }
}

/// Builds every translational constraint marker into one low-poly mesh.
///
/// A large FrontISTR node group can contain several thousand nodes. Spawning
/// one Bevy entity per node and constrained axis made opening `conrod` create
/// more than 21,000 entities just for the red cones. One triangle mesh keeps
/// the same complete visual coverage while reducing that to a single entity.
fn build_constraint_mesh(
    model: &FemModel,
    setup: &AnalysisSetup,
    size: f32,
    deformation: Option<Deformation<'_>>,
) -> Option<Mesh> {
    const CONE_SIDES: usize = 6;

    let estimated_symbols: usize = setup
        .boundary_conditions
        .iter()
        .map(|bc| {
            let axis_count = (1u8..=3)
                .filter(|dof| *dof >= bc.dof_start && *dof <= bc.dof_end)
                .count();
            bc.nodes.len() * axis_count
        })
        .sum();

    let vertices_per_symbol = CONE_SIDES * 6;
    let mut positions = Vec::with_capacity(estimated_symbols * vertices_per_symbol);
    let mut normals = Vec::with_capacity(estimated_symbols * vertices_per_symbol);

    for bc in &setup.boundary_conditions {
        if !bc.constrains_translation() {
            continue;
        }

        let Some(mesh) = model.meshes.get(bc.mesh_index) else {
            continue;
        };

        for &node_id in &bc.nodes {
            let Some(position) = anchor(mesh, bc.mesh_index, node_id, deformation) else {
                continue;
            };

            for (dof, axis) in [(1u8, Vec3::X), (2, Vec3::Y), (3, Vec3::Z)] {
                if dof < bc.dof_start || dof > bc.dof_end {
                    continue;
                }

                append_constraint_cone(
                    &mut positions,
                    &mut normals,
                    position,
                    axis,
                    size,
                    CONE_SIDES,
                );
            }
        }
    }

    (!positions.is_empty()).then(|| {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    })
}

/// Builds rotational restraints as lightweight annular ribbons. The ring
/// plane identifies the restrained axis while a distinct magenta color keeps
/// it separate from translational restraint cones.
fn build_rotation_constraint_mesh(
    model: &FemModel,
    setup: &AnalysisSetup,
    size: f32,
    deformation: Option<Deformation<'_>>,
) -> Option<Mesh> {
    const RING_SEGMENTS: usize = 12;
    let estimated_symbols: usize = setup
        .boundary_conditions
        .iter()
        .map(|bc| {
            let axis_count = (4u8..=6)
                .filter(|dof| *dof >= bc.dof_start && *dof <= bc.dof_end)
                .count();
            bc.nodes.len() * axis_count
        })
        .sum();
    let mut positions = Vec::with_capacity(estimated_symbols * RING_SEGMENTS * 6);
    let mut normals = Vec::with_capacity(estimated_symbols * RING_SEGMENTS * 6);

    for bc in &setup.boundary_conditions {
        if !bc.constrains_rotation() {
            continue;
        }
        if let Some(center) = &bc.rotation_center {
            let Some(center_node) = center.node else {
                continue;
            };
            let Some(position) = model
                .meshes
                .get(center.mesh_index)
                .and_then(|mesh| anchor(mesh, center.mesh_index, center_node, deformation))
            else {
                continue;
            };
            for (dof, axis) in [(1u8, Vec3::X), (2, Vec3::Y), (3, Vec3::Z)] {
                if dof < bc.dof_start || dof > bc.dof_end {
                    continue;
                }
                append_rotation_constraint_ring(
                    &mut positions,
                    &mut normals,
                    position,
                    axis,
                    size * 0.82,
                    size * 0.10,
                    RING_SEGMENTS,
                );
            }
            continue;
        }
        let Some(mesh) = model.meshes.get(bc.mesh_index) else {
            continue;
        };
        for &node_id in &bc.nodes {
            let Some(position) = anchor(mesh, bc.mesh_index, node_id, deformation) else {
                continue;
            };
            for (dof, axis) in [(4u8, Vec3::X), (5, Vec3::Y), (6, Vec3::Z)] {
                if dof < bc.dof_start || dof > bc.dof_end {
                    continue;
                }
                append_rotation_constraint_ring(
                    &mut positions,
                    &mut normals,
                    position,
                    axis,
                    size * 0.82,
                    size * 0.10,
                    RING_SEGMENTS,
                );
            }
        }
    }

    (!positions.is_empty()).then(|| {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    })
}

fn append_rotation_constraint_ring(
    positions: &mut Vec<[f32; 3]>,
    normals: &mut Vec<[f32; 3]>,
    center: Vec3,
    axis: Vec3,
    radius: f32,
    half_width: f32,
    segments: usize,
) {
    let Some(axis) = axis.try_normalize() else {
        return;
    };
    let Some((u, v)) = perpendicular_basis(axis) else {
        return;
    };
    for segment in 0..segments {
        let angle0 = std::f32::consts::TAU * segment as f32 / segments as f32;
        let angle1 = std::f32::consts::TAU * (segment + 1) as f32 / segments as f32;
        let radial0 = u * angle0.cos() + v * angle0.sin();
        let radial1 = u * angle1.cos() + v * angle1.sin();
        let inner0 = center + radial0 * (radius - half_width);
        let outer0 = center + radial0 * (radius + half_width);
        let inner1 = center + radial1 * (radius - half_width);
        let outer1 = center + radial1 * (radius + half_width);
        append_triangle(positions, normals, inner0, outer0, outer1);
        append_triangle(positions, normals, inner0, outer1, inner1);
    }
}

fn append_constraint_cone(
    positions: &mut Vec<[f32; 3]>,
    normals: &mut Vec<[f32; 3]>,
    node_position: Vec3,
    axis: Vec3,
    size: f32,
    sides: usize,
) {
    let direction = axis.normalize();
    let helper = if direction.dot(Vec3::Y).abs() < 0.9 {
        Vec3::Y
    } else {
        Vec3::X
    };
    let tangent = direction.cross(helper).normalize();
    let bitangent = direction.cross(tangent).normalize();
    // Match Bevy's original midpoint-anchored Cone transform: the circular
    // base is anchored exactly at the constrained node and the tip extends
    // one symbol length in the negative constrained-axis direction.
    let base_center = node_position;
    let tip = node_position - direction * size;
    let radius = size * 0.5;

    for side in 0..sides {
        let angle0 = std::f32::consts::TAU * side as f32 / sides as f32;
        let angle1 = std::f32::consts::TAU * (side + 1) as f32 / sides as f32;
        let ring0 = base_center + radius * (tangent * angle0.cos() + bitangent * angle0.sin());
        let ring1 = base_center + radius * (tangent * angle1.cos() + bitangent * angle1.sin());

        append_triangle(positions, normals, tip, ring0, ring1);
        append_triangle(positions, normals, base_center, ring1, ring0);
    }
}

fn append_triangle(
    positions: &mut Vec<[f32; 3]>,
    normals: &mut Vec<[f32; 3]>,
    a: Vec3,
    b: Vec3,
    c: Vec3,
) {
    let normal = (b - a).cross(c - a).normalize_or_zero().to_array();

    positions.extend([a.to_array(), b.to_array(), c.to_array()]);
    normals.extend([normal; 3]);
}

/// Chooses a glyph size from the local mesh resolution instead of only the
/// model's overall diagonal. Long, finely meshed parts such as `conrod`
/// otherwise receive cones several edge lengths wide, which overlap into a
/// displaced-looking solid annulus.
fn boundary_symbol_size(model: &FemModel) -> f32 {
    let model_scale = model_visual_scale(model);
    let mut edge_lengths: Vec<f32> = model
        .meshes
        .iter()
        .flat_map(|mesh| {
            mesh.cached_boundary_edges().iter().filter_map(|edge| {
                let a = mesh.node_position(edge.nodes[0])?;
                let b = mesh.node_position(edge.nodes[1])?;
                let length = a.distance(b);
                (length.is_finite() && length > 1.0e-6).then_some(length)
            })
        })
        .collect();

    if edge_lengths.is_empty() {
        return (model_scale * 0.02).max(1.0e-3);
    }

    let middle = edge_lengths.len() / 2;
    let (_, median, _) = edge_lengths.select_nth_unstable_by(middle, f32::total_cmp);

    (*median * 0.45)
        .clamp(model_scale * 0.002, model_scale * 0.02)
        .max(1.0e-3)
}

// One mesh per load kind so playback does not create two entities and
// two mesh assets per loaded node on every frame.
#[derive(Default)]
struct Arrows {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
}

impl Arrows {
    fn push(&mut self, origin: Vec3, direction: Vec3, length: f32, radius: f32) {
        append_arrow(
            &mut self.positions,
            &mut self.normals,
            origin,
            direction,
            length,
            radius * 0.6,
            radius,
            6,
        );
    }

    fn spawn(
        self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        material: Handle<StandardMaterial>,
        name: &'static str,
    ) {
        if self.positions.is_empty() {
            return;
        }
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals);
        commands.spawn((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material),
            Transform::default(),
            BoundaryVisual,
            Name::new(name),
        ));
    }
}

/// One arrow (cylinder shaft + cone head) per nodal load, scaled by its
/// magnitude relative to the largest load in the set so the visualization
/// communicates *relative* load intensity at a glance.
fn spawn_load_arrows(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    model: &FemModel,
    setup: &AnalysisSetup,
    base_size: f32,
    material: Handle<StandardMaterial>,
    deformation: Option<Deformation<'_>>,
) {
    let max_magnitude = setup
        .nodal_loads
        .iter()
        .filter(|load| load.rotation_center.is_none() && (1..=3).contains(&load.dof))
        .map(|load| load.value.abs())
        .fold(0.0f32, f32::max)
        .max(1.0e-9);

    let mut arrows = Arrows::default();
    for load in &setup.nodal_loads {
        if load.rotation_center.is_some() {
            continue;
        }
        let Some(mesh) = model.meshes.get(load.mesh_index) else {
            continue;
        };
        let Some(position) = anchor(mesh, load.mesh_index, load.node, deformation) else {
            continue;
        };

        let axis = match load.dof {
            1 => Vec3::X,
            2 => Vec3::Y,
            3 => Vec3::Z,
            _ => continue,
        };

        let direction = axis * load.value.signum();
        // Arrow length scales between 1x and 3x the base symbol size by
        // relative magnitude, so a small load doesn't visually disappear
        // and a dominant load doesn't dwarf the model.
        let length = base_size * (1.0 + 2.0 * (load.value.abs() / max_magnitude));

        arrows.push(position, direction, length, base_size * 0.12);
    }

    arrows.spawn(commands, meshes, material.clone(), "Nodal forces");
    spawn_nodal_moment_arcs(
        commands,
        meshes,
        model,
        setup,
        base_size,
        material,
        deformation,
    );
}

/// Draws `Mx/My/Mz` as combined curved arrows. Force and moment magnitudes
/// are scaled independently because they have different physical units.
fn spawn_nodal_moment_arcs(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    model: &FemModel,
    setup: &AnalysisSetup,
    base_size: f32,
    material: Handle<StandardMaterial>,
    deformation: Option<Deformation<'_>>,
) {
    const MAX_MOMENT_GLYPHS: usize = 2_000;
    let moments: Vec<_> = setup
        .nodal_loads
        .iter()
        .filter(|load| {
            let direct = load.rotation_center.is_none() && (4..=6).contains(&load.dof);
            let about_center = load.rotation_center.is_some() && (1..=3).contains(&load.dof);
            (direct || about_center) && load.value.abs() > f32::EPSILON
        })
        .collect();
    if moments.is_empty() {
        return;
    }
    let max_magnitude = moments
        .iter()
        .map(|load| load.value.abs())
        .fold(0.0f32, f32::max)
        .max(1.0e-9);
    let stride = moments.len().div_ceil(MAX_MOMENT_GLYPHS).max(1);
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut seen_center_moments = HashSet::new();

    for load in moments.into_iter().step_by(stride).take(MAX_MOMENT_GLYPHS) {
        let (position, axis) = if let Some(center) = &load.rotation_center {
            let key = (load.name.as_str(), center.mesh_index, center.node, load.dof);
            if !seen_center_moments.insert(key) {
                continue;
            }
            let Some(center_node) = center.node else {
                continue;
            };
            let Some(position) = model
                .meshes
                .get(center.mesh_index)
                .and_then(|mesh| anchor(mesh, center.mesh_index, center_node, deformation))
            else {
                continue;
            };
            let axis = match load.dof {
                1 => Vec3::X,
                2 => Vec3::Y,
                3 => Vec3::Z,
                _ => continue,
            };
            (position, axis)
        } else {
            let Some(mesh) = model.meshes.get(load.mesh_index) else {
                continue;
            };
            let Some(position) = anchor(mesh, load.mesh_index, load.node, deformation) else {
                continue;
            };
            let axis = match load.dof {
                4 => Vec3::X,
                5 => Vec3::Y,
                6 => Vec3::Z,
                _ => continue,
            };
            (position, axis)
        };
        let axis = axis * load.value.signum();
        let relative = load.value.abs() / max_magnitude;
        append_moment_arc(
            &mut positions,
            &mut normals,
            position,
            axis,
            base_size * (1.05 + 0.80 * relative),
            base_size * 0.13,
            12,
            3,
        );
    }
    if positions.is_empty() {
        return;
    }
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    commands.spawn((
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(material),
        Transform::default(),
        BoundaryVisual,
        Name::new("Nodal moment arcs"),
    ));
}

/// One arrow per pressure [`fem_core::DistributedLoad`] face, drawn from
/// the face centroid along its outward normal (reversed for a negative
/// magnitude, matching the FrontISTR/Abaqus convention that positive
/// pressure acts *into* the surface) — the surface-load counterpart of
/// [`spawn_load_arrows`]'s nodal-load arrows.
///
/// Gravity loads get one schematic arrow from the centroid of their
/// targeted elements, oriented using the direction cosine stored with the
/// load.
fn spawn_dload_arrows(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    model: &FemModel,
    setup: &AnalysisSetup,
    base_size: f32,
    pressure_material: Handle<StandardMaterial>,
    gravity_material: Handle<StandardMaterial>,
    deformation: Option<Deformation<'_>>,
) {
    let max_magnitude = setup
        .distributed_loads
        .iter()
        .map(|dl| dl.value.abs())
        .fold(0.0f32, f32::max)
        .max(1.0e-9);

    // Element-face → geometry lookups, built lazily per mesh (most models
    // won't have distributed loads on every mesh in an assembly).
    let mut face_lookup: std::collections::HashMap<
        usize,
        std::collections::HashMap<fem_core::ElementFaceRef, &fem_core::FemFace>,
    > = std::collections::HashMap::new();

    let mut pressure = Arrows::default();
    let mut gravity = Arrows::default();
    for dl in &setup.distributed_loads {
        let Some(mesh) = model.meshes.get(dl.mesh_index) else {
            continue;
        };

        let length = base_size * (1.0 + 2.0 * (dl.value.abs() / max_magnitude));
        let radius = base_size * 0.10;

        match (dl.kind, &dl.target) {
            (
                fem_core::DistributedLoadKind::Pressure,
                fem_core::DistributedLoadTarget::Faces(faces)
                | fem_core::DistributedLoadTarget::SurfaceGroup { faces, .. },
            ) => {
                let lookup = face_lookup.entry(dl.mesh_index).or_insert_with(|| {
                    mesh.cached_boundary_faces()
                        .iter()
                        .filter_map(|face| {
                            let face_ref = face.element_face_ref()?;
                            Some((face_ref, face))
                        })
                        .collect()
                });

                for face_ref in faces {
                    let Some(face) = lookup.get(face_ref) else {
                        continue;
                    };
                    let Some(geom) = mesh.face_geometry(face) else {
                        continue;
                    };
                    // Move the application point only. A display exaggeration
                    // must not redefine the original load direction.
                    let centroid = face
                        .nodes
                        .iter()
                        .filter_map(|&id| anchor(mesh, dl.mesh_index, id, deformation))
                        .sum::<Vec3>()
                        / face.nodes.len() as f32;
                    pressure.push(centroid, -geom.normal * dl.value.signum(), length, radius);
                }
            }
            (fem_core::DistributedLoadKind::Gravity, target) => {
                let elements: std::collections::HashSet<fem_core::ElementId> =
                    target.element_ids().into_iter().collect();

                if elements.is_empty() {
                    continue;
                }

                let mut centroid = Vec3::ZERO;
                let mut count = 0u32;

                for element in &mesh.elements {
                    if !elements.contains(&element.id) {
                        continue;
                    }
                    for &id in &element.nodes {
                        if let Some(p) = anchor(mesh, dl.mesh_index, id, deformation) {
                            centroid += p;
                            count += 1;
                        }
                    }
                }

                if count == 0 {
                    continue;
                }
                centroid /= count as f32;

                let direction = dl
                    .direction
                    .filter(|direction| direction.length_squared() > f32::EPSILON)
                    .map(|direction| direction.normalize())
                    .unwrap_or(Vec3::NEG_Y)
                    * dl.value.signum();
                gravity.push(centroid, direction, length, radius);
            }
            // A pressure load stored with `DistributedLoadTarget::Elements`
            // (no face info — e.g. hand-built from a bare element group
            // rather than a picked surface) has nothing to anchor an arrow
            // to; skip it rather than guessing a face.
            (
                fem_core::DistributedLoadKind::Pressure,
                fem_core::DistributedLoadTarget::Elements(_),
            ) => {}
        }
    }
    pressure.spawn(commands, meshes, pressure_material, "Pressure loads");
    gravity.spawn(commands, meshes, gravity_material, "Gravity loads");
}

#[cfg(test)]
mod tests {
    use super::*;
    use fem_core::{BoundaryCondition, FemMesh, FemNode, NodeId, RotationCenter};

    #[test]
    #[ignore = "requires tutorial 01_elastic_hinge with hinge.res.0.1"]
    fn hinge_rendered_forces_follow_deform_scale() {
        let root = std::path::PathBuf::from(std::env::var_os("BEVYISTR_TUTORIAL_DIR").unwrap())
            .join("01_elastic_hinge");
        let mesh = hecmw::load_mesh_file(root.join("hinge.msh")).unwrap();
        let ids = mesh.nodes.iter().map(|n| n.id).collect::<Vec<_>>();
        let step = hecmw::load_result_file(root.join("hinge.res.0.1"), &ids).unwrap();
        let Some(fem_core::ResultField::NodeVector { values, .. }) =
            step.field_by_name("Displacement")
        else {
            panic!("Missing displacement")
        };
        let data = hecmw::load_cnt_file(root.join("hinge.cnt"), &mesh, 0).unwrap();
        assert_eq!(data.nodal_loads.len(), 408);
        assert!(
            data.nodal_loads
                .iter()
                .any(|load| values[mesh.topology.node_indices[&load.node]].length() > 0.001)
        );
        let mut setup = AnalysisSetup::default();
        data.merge_into(&mut setup);
        check_rendered_forces(mesh, setup, step);
    }

    #[test]
    fn rendered_force_moves_even_without_constraints() {
        let mesh = FemMesh::new(vec![FemNode::new(NodeId(42), Vec3::Y)], vec![]);
        let mut setup = AnalysisSetup::default();
        setup.add_load(0, &[NodeId(42)], 1, 1.0);
        let step = fem_core::StepResult {
            fields: vec![fem_core::ResultField::NodeVector {
                name: "Displacement".into(),
                values: vec![Vec3::Z],
                min_mag: 1.,
                max_mag: 1.,
            }],
            ..default()
        };
        check_rendered_forces(mesh, setup, step);
    }

    fn check_rendered_forces(mesh: FemMesh, setup: AnalysisSetup, step: fem_core::StepResult) {
        use bevy::mesh::VertexAttributeValues;
        let Some(fem_core::ResultField::NodeVector { values, .. }) =
            step.field_by_name("Displacement")
        else {
            panic!("Missing displacement")
        };
        let expected = setup
            .nodal_loads
            .iter()
            .map(|load| {
                let index = mesh.topology.node_indices[&load.node];
                (mesh.nodes[index].position, values[index])
            })
            .collect::<Vec<_>>();
        assert!(!expected.is_empty());
        let mut model = FemModel::default();
        model.meshes.push(mesh);
        let mut app = App::new();
        app.insert_resource(model)
            .insert_resource(setup)
            .insert_resource(fem_core::FemResultSet {
                by_mesh: vec![vec![step]],
                ..default()
            })
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<BoundaryVisualSettings>()
            .init_resource::<crate::VisualizationSettings>()
            .add_systems(Update, spawn_boundary_visuals);
        for scale in [0., 1., 20., 100., 1.] {
            app.world_mut()
                .resource_mut::<crate::VisualizationSettings>()
                .contour = Some(crate::ContourSettings {
                mesh_index: 0,
                step_index: 0,
                field_name: "Displacement".into(),
                show_deformation: true,
                displacement_field: "Displacement".into(),
                deformation_scale: scale,
            });
            app.update();
            let world = app.world_mut();
            let (_, handle) = world
                .query::<(&Name, &Mesh3d)>()
                .iter(world)
                .find(|(name, _)| name.as_str() == "Nodal forces")
                .unwrap();
            let arrows = world.resource::<Assets<Mesh>>().get(&handle.0).unwrap();
            let Some(VertexAttributeValues::Float32x3(vertices)) =
                arrows.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("No positions")
            };
            assert_eq!(vertices.len(), expected.len() * 54);
            let mut max_error = 0.0_f32;
            for (arrow, &(p, u)) in vertices.chunks_exact(54).zip(&expected) {
                // Opposite shaft vertices give the rendered base centre.
                let base = (Vec3::from(arrow[0]) + Vec3::from(arrow[27])) * 0.5;
                max_error = max_error.max(base.distance(p + u * scale));
            }
            println!(
                "scale={scale} arrows={} max_error={max_error}",
                expected.len()
            );
            assert!(max_error < 1e-5);
        }
        app.world_mut()
            .resource_mut::<BoundaryVisualSettings>()
            .show_result_bc = false;
        app.update();
        let world = app.world_mut();
        assert_eq!(world.query::<&BoundaryVisual>().iter(world).count(), 0);
    }

    #[test]
    fn anchors_follow_frame_and_scale_without_modifying_nodes() {
        let mesh = FemMesh::new(vec![FemNode::new(NodeId(42), Vec3::Y)], vec![]);
        let frame = |offset| fem_core::StepResult {
            fields: vec![fem_core::ResultField::NodeVector {
                name: "U".into(),
                values: vec![offset],
                min_mag: 1.,
                max_mag: 1.,
            }],
            ..default()
        };
        let results = fem_core::FemResultSet {
            by_mesh: vec![vec![], vec![frame(Vec3::X), frame(Vec3::Z)]],
            ..default()
        };
        let point = |step_index, deformation_scale, show_deformation| {
            let contour = crate::ContourSettings {
                mesh_index: 1,
                step_index,
                field_name: "stress".into(),
                show_deformation,
                displacement_field: "U".into(),
                deformation_scale,
            };
            anchor(
                &mesh,
                1,
                NodeId(42),
                Some(Deformation {
                    results: &results,
                    contour: &contour,
                }),
            )
            .unwrap()
        };
        assert_eq!(point(0, 2., true), Vec3::Y + 2. * Vec3::X);
        assert_eq!(point(1, 3., true), Vec3::Y + 3. * Vec3::Z);
        assert_eq!(point(1, 0., true), Vec3::Y);
        assert_eq!(point(1, 3., false), Vec3::Y);
        assert_eq!(point(2, 3., true), Vec3::Y);
        assert_eq!(mesh.nodes[0].position, Vec3::Y);
    }

    #[test]
    fn result_constraints_toggle_independently_and_restore_setup_visibility() {
        let mut app = App::new();
        let mut setup = AnalysisSetup::default();
        setup.boundary_conditions.push(BoundaryCondition {
            group_id: 1,
            name: "FIX".into(),
            mesh_index: 0,
            nodes: vec![NodeId(1)],
            ngrp_name: None,
            amplitude: None,
            rotation_center: None,
            dof_start: 1,
            dof_end: 3,
            value: 0.0,
        });
        app.insert_resource(FemModel::demo_hex8())
            .insert_resource(setup)
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<BoundaryVisualSettings>()
            .init_resource::<crate::VisualizationSettings>()
            .add_systems(Update, spawn_boundary_visuals);
        let count = |app: &mut App| {
            app.update();
            let world = app.world_mut();
            world.query::<&ConstraintSymbol>().iter(world).count()
        };
        app.world_mut()
            .resource_mut::<crate::VisualizationSettings>()
            .contour = Some(crate::ContourSettings {
            mesh_index: 0,
            step_index: 0,
            field_name: "S".into(),
            show_deformation: false,
            displacement_field: "U".into(),
            deformation_scale: 1.,
        });
        assert_eq!(count(&mut app), 1);
        app.world_mut()
            .resource_mut::<BoundaryVisualSettings>()
            .show_result_bc = false;
        assert_eq!(count(&mut app), 0);
        app.world_mut()
            .resource_mut::<crate::VisualizationSettings>()
            .contour = None;
        assert_eq!(count(&mut app), 1);
    }

    #[test]
    fn constraint_markers_are_combined_into_one_mesh() {
        let mesh = FemMesh::new(
            vec![
                FemNode::new(NodeId(1), Vec3::ZERO),
                FemNode::new(NodeId(2), Vec3::ONE),
            ],
            Vec::new(),
        );
        let model = FemModel::single_mesh("test", mesh);
        let mut setup = AnalysisSetup::default();
        setup.boundary_conditions.push(BoundaryCondition {
            group_id: 1,
            name: "FIX".to_string(),
            mesh_index: 0,
            nodes: vec![NodeId(1), NodeId(2)],
            ngrp_name: Some("FIX".to_string()),
            amplitude: None,
            rotation_center: None,
            dof_start: 1,
            dof_end: 3,
            value: 0.0,
        });

        let mesh = build_constraint_mesh(&model, &setup, 0.1, None).unwrap();

        // 2 nodes * 3 axes * 6 cone sides * (side + base) * 3 vertices.
        assert_eq!(mesh.count_vertices(), 2 * 3 * 6 * 2 * 3);
    }

    #[test]
    fn constraint_cone_base_is_anchored_at_the_node() {
        let mut positions = Vec::new();
        let mut normals = Vec::new();

        append_constraint_cone(&mut positions, &mut normals, Vec3::ZERO, Vec3::X, 2.0, 4);

        // The first side triangle is [tip, base ring 0, base ring 1].
        assert_eq!(positions[0][0], -2.0);
        assert_eq!(positions[1][0], 0.0);
        assert_eq!(positions[2][0], 0.0);
    }

    #[test]
    fn load_preview_combines_arrow_geometry_into_one_mesh() {
        let arrows = [BoundaryLoadPreviewArrow {
            origin: Vec3::ZERO,
            direction: Vec3::X,
        }];

        let mesh = build_load_preview_mesh(&arrows, &[], 1.0).unwrap();

        // Six sides: 12 shaft triangles + 6 head triangles.
        assert_eq!(mesh.count_vertices(), 18 * 3);
    }

    #[test]
    fn load_preview_skips_zero_length_directions() {
        let arrows = [BoundaryLoadPreviewArrow {
            origin: Vec3::ZERO,
            direction: Vec3::ZERO,
        }];

        assert!(build_load_preview_mesh(&arrows, &[], 1.0).is_none());
    }

    #[test]
    fn rotational_constraint_rings_are_combined_into_one_mesh() {
        let mesh = FemMesh::new(vec![FemNode::new(NodeId(1), Vec3::ZERO)], Vec::new());
        let model = FemModel::single_mesh("test", mesh);
        let mut setup = AnalysisSetup::default();
        setup.boundary_conditions.push(BoundaryCondition {
            group_id: 1,
            name: "FIX_ROT".to_string(),
            mesh_index: 0,
            nodes: vec![NodeId(1)],
            ngrp_name: None,
            amplitude: None,
            rotation_center: None,
            dof_start: 4,
            dof_end: 6,
            value: 0.0,
        });

        let mesh = build_rotation_constraint_mesh(&model, &setup, 1.0, None).unwrap();

        // 3 axes * 12 ring segments * 2 triangles * 3 vertices.
        assert_eq!(mesh.count_vertices(), 3 * 12 * 2 * 3);
    }

    #[test]
    fn rot_center_constraint_draws_one_ring_at_the_center_not_each_target() {
        let mesh = FemMesh::new(
            vec![
                FemNode::new(NodeId(1), Vec3::ZERO),
                FemNode::new(NodeId(2), Vec3::ONE),
                FemNode::new(NodeId(7), Vec3::X),
            ],
            Vec::new(),
        );
        let model = FemModel::single_mesh("test", mesh);
        let mut setup = AnalysisSetup::default();
        setup.boundary_conditions.push(BoundaryCondition {
            group_id: 1,
            name: "CENTER_ROT".to_string(),
            mesh_index: 0,
            nodes: vec![NodeId(1), NodeId(2)],
            ngrp_name: None,
            amplitude: None,
            rotation_center: Some(RotationCenter::from_node(0, NodeId(7))),
            dof_start: 1,
            dof_end: 1,
            value: 0.25,
        });

        let mesh = build_rotation_constraint_mesh(&model, &setup, 1.0, None).unwrap();

        assert_eq!(mesh.count_vertices(), 12 * 2 * 3);
        assert!(build_constraint_mesh(&model, &setup, 1.0, None).is_none());
    }

    #[test]
    fn moment_preview_generates_a_curved_arrow() {
        let moments = [BoundaryLoadPreviewMoment {
            origin: Vec3::ZERO,
            axis: Vec3::Z,
        }];

        let mesh = build_load_preview_mesh(&[], &moments, 1.0).unwrap();

        assert!(mesh.count_vertices() > 16 * 2 * 3);
    }
}
