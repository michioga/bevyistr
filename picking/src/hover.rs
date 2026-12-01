use bevy::camera::primitives::Aabb;
use bevy::ecs::system::SystemParam;
use bevy::mesh::{Indices, Mesh3d, PrimitiveTopology};
use bevy::picking::mesh_picking::ray_cast::{
    Backfaces, ray_aabb_intersection_3d, ray_mesh_intersection,
};
use bevy::prelude::*;
use bevy::shape::{Aabb3d, Ray3d};
use fem_core::{
    ElementId, FaceId, FemEntityId, FemEntityRef, FemMesh, FemModel, MainViewportCamera,
    SelectionFilter, SelectionHit, SelectionLevel, UiPointerState, ViewportTool,
};

use interaction::HoverResult;

use selection::{Hovered, RenderedLineElement, Selectable};

#[derive(SystemParam)]
pub struct RenderedLinePicker<'w, 's> {
    assets: Option<Res<'w, Assets<Mesh>>>,
    segments: Query<
        'w,
        's,
        (
            Entity,
            &'static RenderedLineElement,
            &'static Selectable,
            &'static Visibility,
            &'static GlobalTransform,
            &'static Mesh3d,
            Option<&'static Aabb>,
        ),
    >,
}

impl RenderedLinePicker<'_, '_> {
    fn pick(&self, ray: Ray3d, depth_limit: f32) -> Option<(Option<Entity>, SelectionHit)> {
        let assets = self.assets.as_ref()?;
        let mut best = None;
        let mut limit = depth_limit;
        for (entity, line, selectable, visibility, transform, handle, bounds) in &self.segments {
            if *visibility == Visibility::Hidden {
                continue;
            }
            let transform = transform.affine();
            if let Some(bounds) = bounds
                && ray_aabb_intersection_3d(
                    ray,
                    &Aabb3d::new(bounds.center, bounds.half_extents),
                    &transform,
                )
                .is_none_or(|depth| depth > limit)
            {
                continue;
            }
            let Some(mesh) = assets.get(&handle.0) else {
                continue;
            };
            let Some(hit) = rendered_line_hit(ray, &transform, mesh) else {
                continue;
            };
            if hit.distance <= limit {
                limit = hit.distance;
                let entity = (selectable.target == line.0).then_some(entity);
                best = Some((entity, SelectionHit::new(line.0, hit.point, hit.distance)));
            }
        }
        best
    }
}

fn rendered_line_hit(
    ray: Ray3d,
    transform: &bevy::math::Affine3A,
    mesh: &Mesh,
) -> Option<bevy::picking::mesh_picking::ray_cast::RayMeshHit> {
    if mesh.primitive_topology() != PrimitiveTopology::TriangleList {
        return None;
    }
    let positions = mesh
        .try_attribute(Mesh::ATTRIBUTE_POSITION)
        .ok()?
        .as_float3()?;
    match mesh.try_indices().ok() {
        Some(Indices::U16(indices)) => ray_mesh_intersection(
            ray,
            transform,
            positions,
            None,
            Some(indices),
            None,
            Backfaces::Include,
        ),
        Some(Indices::U32(indices)) => ray_mesh_intersection(
            ray,
            transform,
            positions,
            None,
            Some(indices),
            None,
            Backfaces::Include,
        ),
        None => ray_mesh_intersection::<u32>(
            ray,
            transform,
            positions,
            None,
            None,
            None,
            Backfaces::Include,
        ),
    }
}

pub fn hover_system(
    mut commands: Commands,
    windows: Query<&Window>,
    camera_query: Query<(&Camera, &GlobalTransform), With<MainViewportCamera>>,
    selectable_query: Query<(Entity, &GlobalTransform, &Selectable)>,
    rendered_lines: RenderedLinePicker,
    hovered_query: Query<Entity, With<Hovered>>,
    filter: Res<SelectionFilter>,
    ui_pointer: Res<UiPointerState>,
    model: Option<Res<FemModel>>,
    mut hover_result: ResMut<HoverResult>,
    viewport_tool: Res<ViewportTool>,
    result_geometry: Option<Res<fem_core::ResultGeometry>>,
) {
    if *viewport_tool != ViewportTool::Selection
        || result_geometry
            .as_ref()
            .is_some_and(|g| g.visible && g.model.is_some())
    {
        clear_hovered(&mut commands, &hovered_query);
        hover_result.clear();
        return;
    }

    if ui_pointer.blocks_viewport_tools() {
        clear_hovered(&mut commands, &hovered_query);
        hover_result.clear();

        return;
    }

    let Ok(window) = windows.single() else {
        return;
    };

    let Some(cursor_pos) = window.cursor_position() else {
        clear_hovered(&mut commands, &hovered_query);
        hover_result.clear();

        return;
    };

    let Ok((camera, camera_transform)) = camera_query.single() else {
        clear_hovered(&mut commands, &hovered_query);
        hover_result.clear();

        return;
    };

    let Ok(ray) = camera.viewport_to_world(camera_transform, cursor_pos) else {
        clear_hovered(&mut commands, &hovered_query);
        hover_result.clear();

        return;
    };

    clear_hovered(&mut commands, &hovered_query);

    if filter.level == SelectionLevel::Element {
        match model.and_then(|model| pick_element(&model, ray, Some(&rendered_lines))) {
            Some((Some(entity), hit)) => {
                commands.entity(entity).insert(Hovered);
                hover_result.set_entity(entity, hit);
            }
            Some((None, hit)) => hover_result.set_hit(hit),
            None => hover_result.clear(),
        }
        return;
    }

    let mut best_entity = None;
    let mut best_hit = None;
    let mut best_distance = f32::MAX;

    for (entity, transform, selectable) in selectable_query.iter() {
        let level = selectable.level();

        if !filter.accepts(level) {
            continue;
        }

        // A face needs the exact boundary hit for planar expansion.
        if level == SelectionLevel::Face {
            continue;
        }

        let pos = transform.translation();

        let to_center = pos - ray.origin;

        let projected = to_center.dot(*ray.direction);

        if projected < 0.0 {
            continue;
        }

        let closest = ray.origin + *ray.direction * projected;

        let dist = pos.distance(closest);

        if dist < 1.0 && projected < best_distance {
            best_distance = projected;
            best_entity = Some(entity);
            best_hit = Some(SelectionHit::new(selectable.target, pos, projected));
        }
    }

    if let (Some(entity), Some(hit)) = (best_entity, best_hit) {
        commands.entity(entity).insert(Hovered);
        hover_result.set_entity(entity, hit);
    } else if let Some(hit) =
        model.and_then(|model| pick_model(&model, ray.origin, *ray.direction, filter.level))
    {
        hover_result.set_hit(hit);
    } else {
        hover_result.clear();
    }
}

fn clear_hovered(commands: &mut Commands, hovered_query: &Query<Entity, With<Hovered>>) {
    for entity in hovered_query.iter() {
        commands.entity(entity).remove::<Hovered>();
    }
}

fn pick_model(
    model: &FemModel,
    origin: Vec3,
    direction: Vec3,
    level: SelectionLevel,
) -> Option<SelectionHit> {
    let threshold = model.bounds().map(selection_threshold).unwrap_or(0.05);
    let mut best = None;

    for (mesh_index, mesh) in model.meshes.iter().enumerate() {
        let candidate = match level {
            SelectionLevel::Node => {
                pick_node(mesh, origin, direction, threshold).map(|(target, point, distance)| {
                    SelectionHit::new(FemEntityRef::new(mesh_index, target), point, distance)
                })
            }
            SelectionLevel::Edge => {
                pick_edge(mesh, origin, direction, threshold).map(|(target, point, distance)| {
                    SelectionHit::new(FemEntityRef::new(mesh_index, target), point, distance)
                })
            }
            SelectionLevel::Face => pick_boundary_face(mesh, origin, direction, false).map(
                |(target, face, element, point, distance)| {
                    SelectionHit::new(FemEntityRef::new(mesh_index, target), point, distance)
                        .with_surface(face, element)
                },
            ),
            SelectionLevel::Element => pick_boundary_face(mesh, origin, direction, true).map(
                |(target, face, element, point, distance)| {
                    SelectionHit::new(FemEntityRef::new(mesh_index, target), point, distance)
                        .with_surface(face, element)
                },
            ),
        };

        let Some(candidate) = candidate else {
            continue;
        };

        if best
            .as_ref()
            .is_none_or(|best: &SelectionHit| candidate.depth < best.depth)
        {
            best = Some(candidate);
        }
    }

    if level == SelectionLevel::Element {
        let surface_depth = best.as_ref().map_or(f32::INFINITY, |hit| hit.depth);
        return pick_line_elements(model, origin, direction, threshold, surface_depth).or(best);
    }

    best
}

fn pick_element(
    model: &FemModel,
    ray: Ray3d,
    rendered_lines: Option<&RenderedLinePicker>,
) -> Option<(Option<Entity>, SelectionHit)> {
    let topology = pick_model(model, ray.origin, *ray.direction, SelectionLevel::Element);
    let limit = topology.as_ref().map_or(f32::INFINITY, |hit| hit.depth);
    rendered_lines
        .and_then(|lines| lines.pick(ray, limit))
        .or_else(|| topology.map(|hit| (None, hit)))
}

/// Picks a part independently of the active topology filter, using FEM geometry.
pub fn pick_part(model: &FemModel, origin: Vec3, direction: Vec3) -> Option<SelectionHit> {
    pick_model(model, origin, direction, SelectionLevel::Element)
        .or_else(|| pick_part_edges_and_nodes(model, origin, direction))
}

/// Also includes the visible cross sections of rendered line elements.
pub fn pick_rendered_part(
    model: &FemModel,
    ray: Ray3d,
    rendered_lines: &RenderedLinePicker,
) -> Option<SelectionHit> {
    pick_element(model, ray, Some(rendered_lines))
        .map(|(_, hit)| hit)
        .or_else(|| pick_part_edges_and_nodes(model, ray.origin, *ray.direction))
}

fn pick_part_edges_and_nodes(
    model: &FemModel,
    origin: Vec3,
    direction: Vec3,
) -> Option<SelectionHit> {
    pick_model(model, origin, direction, SelectionLevel::Edge)
        .or_else(|| pick_model(model, origin, direction, SelectionLevel::Node))
}

fn pick_line_elements(
    model: &FemModel,
    origin: Vec3,
    direction: Vec3,
    threshold: f32,
    surface_depth: f32,
) -> Option<SelectionHit> {
    let mut best: Option<(SelectionHit, f32)> = None;

    for (mesh_index, mesh) in model.meshes.iter().enumerate() {
        for (element_id, [start, end]) in mesh.line_elements_along_ray(origin, direction, threshold)
        {
            let Some((distance_to_ray, depth, point)) =
                ray_segment_distance(origin, direction, start, end)
            else {
                continue;
            };
            if distance_to_ray > threshold || depth > surface_depth {
                continue;
            }

            let hit =
                SelectionHit::new(FemEntityRef::element(mesh_index, element_id), point, depth);
            if best.as_ref().is_none_or(|(best_hit, best_distance)| {
                distance_to_ray < *best_distance
                    || (distance_to_ray == *best_distance && depth < best_hit.depth)
            }) {
                best = Some((hit, distance_to_ray));
            }
        }
    }

    best.map(|(hit, _)| hit)
}

/// Picks the mesh node closest to the ray's origin among nodes within
/// `threshold` of the ray.
///
/// [`FemMesh::node_indices_along_ray`] narrows the candidates via the node
/// BVH (expanded by `threshold` into a cylinder around the ray) before the
/// exact per-node distance check below.
fn pick_node(
    mesh: &FemMesh,
    origin: Vec3,
    direction: Vec3,
    threshold: f32,
) -> Option<(FemEntityId, Vec3, f32)> {
    let mut best = None;

    for node_index in mesh.node_indices_along_ray(origin, direction, threshold) {
        let Some(node) = mesh.nodes.get(node_index) else {
            continue;
        };

        let to_node = node.position - origin;
        let projected = to_node.dot(direction);

        if projected < 0.0 {
            continue;
        }

        let closest = origin + direction * projected;
        let distance_to_ray = node.position.distance(closest);

        if distance_to_ray <= threshold
            && best
                .as_ref()
                .is_none_or(|(_, _, distance)| projected < *distance)
        {
            best = Some((FemEntityId::Node(node.id), node.position, projected));
        }
    }

    best
}

/// Picks the boundary edge closest to the ray's origin among edges within
/// `threshold` of the ray.
///
/// [`FemMesh::boundary_edge_indices_along_ray`] narrows the candidates via
/// the boundary edge BVH (expanded by `threshold`) before the exact
/// [`ray_segment_distance`] check below.
fn pick_edge(
    mesh: &FemMesh,
    origin: Vec3,
    direction: Vec3,
    threshold: f32,
) -> Option<(FemEntityId, Vec3, f32)> {
    let mut best_feature = None;
    let mut best_regular = None;
    let edges = mesh.cached_boundary_edges();

    for edge_index in mesh.boundary_edge_indices_along_ray(origin, direction, threshold) {
        let edge = &edges[edge_index];

        let Some(start) = mesh.node_position(edge.nodes[0]) else {
            continue;
        };
        let Some(end) = mesh.node_position(edge.nodes[1]) else {
            continue;
        };
        let Some((distance_to_ray, projected, point)) =
            ray_segment_distance(origin, direction, start, end)
        else {
            continue;
        };

        if distance_to_ray > threshold {
            continue;
        }

        let candidate = (
            FemEntityId::Edge(edge.id),
            point,
            projected,
            distance_to_ray,
        );
        let best = if mesh
            .cached_feature_edge_ids()
            .binary_search(&edge.id)
            .is_ok()
        {
            &mut best_feature
        } else {
            &mut best_regular
        };
        if best
            .as_ref()
            .is_none_or(|(_, _, best_depth, best_distance)| {
                distance_to_ray < *best_distance
                    || (distance_to_ray == *best_distance && projected < *best_depth)
            })
        {
            *best = Some(candidate);
        }
    }

    best_feature
        .or(best_regular)
        .map(|(target, point, projected, _)| (target, point, projected))
}

/// Picks the boundary face (or its owning element, if `select_element`)
/// closest to the camera along the given ray.
///
/// [`FemMesh::boundary_face_indices_along_ray`] uses the mesh's cached BVH
/// to narrow the search to faces whose AABB the ray actually crosses,
/// before the exact per-triangle [`ray_triangle_intersection`] test below —
/// this is the difference between a linear scan over every boundary face
/// and a roughly O(log n + k) query on large meshes.
/// Selects the nearest exterior face of a single mesh without modifying the model.
pub fn pick_mesh_boundary_face(mesh: &FemMesh, origin: Vec3, direction: Vec3) -> Option<FaceId> {
    pick_boundary_face(mesh, origin, direction, false).map(|(_, face, _, _, _)| face)
}

fn pick_boundary_face(
    mesh: &FemMesh,
    origin: Vec3,
    direction: Vec3,
    select_element: bool,
) -> Option<(FemEntityId, FaceId, Option<ElementId>, Vec3, f32)> {
    let mut best = None;
    let faces = mesh.cached_boundary_faces();

    for face_index in mesh.boundary_face_indices_along_ray(origin, direction) {
        let face = &faces[face_index];
        if mesh.boundary_face_is_covered(face.id) {
            continue;
        }

        let Some(points) = mesh.node_positions(&face.nodes) else {
            continue;
        };

        if points.len() < 3 {
            continue;
        }

        let target = if select_element {
            let Some(element) = face.element else {
                continue;
            };

            FemEntityId::Element(element)
        } else {
            FemEntityId::Face(face.id)
        };

        for triangle_index in 1..(points.len() - 1) {
            let triangle = [
                points[0],
                points[triangle_index],
                points[triangle_index + 1],
            ];
            let Some(distance) = ray_triangle_intersection(origin, direction, triangle) else {
                continue;
            };

            if best
                .as_ref()
                .is_none_or(|(_, _, _, _, best_distance)| distance < *best_distance)
            {
                best = Some((
                    target,
                    face.id,
                    face.element,
                    origin + direction * distance,
                    distance,
                ));
            }
        }
    }

    best
}

fn ray_triangle_intersection(origin: Vec3, direction: Vec3, triangle: [Vec3; 3]) -> Option<f32> {
    let edge_a = triangle[1] - triangle[0];
    let edge_b = triangle[2] - triangle[0];
    let p = direction.cross(edge_b);
    let determinant = edge_a.dot(p);

    if determinant.abs() <= f32::EPSILON {
        return None;
    }

    let inverse_determinant = determinant.recip();
    let t = origin - triangle[0];
    let u = t.dot(p) * inverse_determinant;

    if !(0.0..=1.0).contains(&u) {
        return None;
    }

    let q = t.cross(edge_a);
    let v = direction.dot(q) * inverse_determinant;

    if v < 0.0 || u + v > 1.0 {
        return None;
    }

    let distance = edge_b.dot(q) * inverse_determinant;

    (distance > 0.0).then_some(distance)
}

fn ray_segment_distance(
    origin: Vec3,
    direction: Vec3,
    start: Vec3,
    end: Vec3,
) -> Option<(f32, f32, Vec3)> {
    let segment = end - start;
    let segment_length_sq = segment.length_squared();

    if segment_length_sq <= f32::EPSILON {
        return None;
    }

    let w0 = origin - start;
    let ray_dot_segment = direction.dot(segment);
    let ray_dot_w0 = direction.dot(w0);
    let segment_dot_w0 = segment.dot(w0);
    let denominator = segment_length_sq - ray_dot_segment * ray_dot_segment;

    let (mut ray_t, mut segment_t) = if denominator <= f32::EPSILON * segment_length_sq {
        let start_depth = -ray_dot_w0;
        let end_depth = start_depth + ray_dot_segment;
        let depth = start_depth.min(end_depth).max(0.0);
        let along_segment = (segment_dot_w0 + depth * ray_dot_segment) / segment_length_sq;
        (depth, along_segment.clamp(0.0, 1.0))
    } else {
        (
            (ray_dot_segment * segment_dot_w0 - segment_length_sq * ray_dot_w0) / denominator,
            (segment_dot_w0 - ray_dot_segment * ray_dot_w0) / denominator,
        )
    };

    if ray_t < 0.0 {
        ray_t = 0.0;
        segment_t = (segment_dot_w0 / segment_length_sq).clamp(0.0, 1.0);
    } else if segment_t < 0.0 {
        segment_t = 0.0;
        ray_t = (-ray_dot_w0).max(0.0);
    } else if segment_t > 1.0 {
        segment_t = 1.0;
        ray_t = (ray_dot_segment - ray_dot_w0).max(0.0);
    }

    let ray_point = origin + direction * ray_t;
    let segment_point = start + segment * segment_t;

    Some((ray_point.distance(segment_point), ray_t, segment_point))
}

fn selection_threshold((min, max): (Vec3, Vec3)) -> f32 {
    (max - min).length().max(1.0) * 0.003
}

#[cfg(test)]
mod tests {
    use super::*;
    use fem_core::{ElementId, ElementType, FemElement, FemNode, NodeId};

    #[test]
    fn element_pick_retains_the_boundary_face_hit_by_the_ray() {
        let mesh = FemMesh::demo_hex8();

        let (target, face_id, element, _, _) =
            pick_boundary_face(&mesh, Vec3::new(0.0, 0.0, 5.0), Vec3::NEG_Z, true)
                .expect("ray should hit the demo hex");

        assert_eq!(target, FemEntityId::Element(ElementId(0)));
        assert_eq!(element, Some(ElementId(0)));

        let face = mesh
            .cached_boundary_faces()
            .iter()
            .find(|face| face.id == face_id)
            .expect("picked face must remain resolvable");
        assert!(face.nodes.iter().all(|node_id| {
            mesh.node_position(*node_id)
                .is_some_and(|position| (position.z - 0.5).abs() < 1.0e-6)
        }));
    }

    #[test]
    fn element_pick_prefers_shell_on_a_shared_solid_face() {
        let mut mesh = FemMesh::demo_hex8();
        mesh.elements.push(FemElement::new(
            ElementId(1),
            ElementType::ShellQuad4,
            (4..8).map(NodeId).collect(),
        ));
        mesh.rebuild_topology_cache();

        let (target, face_id, element, _, _) =
            pick_boundary_face(&mesh, Vec3::new(0.0, 0.0, 5.0), Vec3::NEG_Z, true)
                .expect("ray should hit the shell");

        assert_eq!(target, FemEntityId::Element(ElementId(1)));
        assert_eq!(element, Some(ElementId(1)));
        assert_eq!(
            mesh.cached_boundary_faces()[face_id.0 as usize].element,
            Some(ElementId(1))
        );
    }

    #[test]
    fn element_pick_resolves_both_triangles_covering_a_solid_face() {
        let mut mesh = FemMesh::demo_hex8();
        for (id, nodes) in [(1, [4, 5, 6]), (2, [4, 6, 7])] {
            mesh.elements.push(FemElement::new(
                ElementId(id),
                ElementType::ShellTri3,
                nodes.map(NodeId).to_vec(),
            ));
        }
        mesh.rebuild_topology_cache();
        let model = FemModel::single_mesh("Shell and solid", mesh);

        for (x, id) in [(0.5, 1), (-0.5, 2)] {
            let hit = pick_model(
                &model,
                Vec3::new(x, 0.0, 5.0),
                Vec3::NEG_Z,
                SelectionLevel::Element,
            )
            .expect("ray should hit the covering shell");
            assert_eq!(hit.target, FemEntityRef::element(0, ElementId(id)));
            assert!(hit.surface_face.is_some());
        }
    }

    #[test]
    fn element_pick_keeps_visible_beam_and_rejects_occluded_beam() {
        let model = FemModel::demo_hex8();
        for (x, z, expected_part) in [(0.0, -1.0, 0), (0.0, 1.0, 1), (1.2, -1.0, 1)] {
            let beam = FemMesh::new(
                vec![
                    FemNode::from_xyz(NodeId(0), x, -0.25, z),
                    FemNode::from_xyz(NodeId(1), x, 0.25, z),
                ],
                vec![FemElement::new(
                    ElementId(0),
                    ElementType::Beam611,
                    vec![NodeId(0), NodeId(1)],
                )],
            );
            let mut scene = model.clone();
            scene.add_mesh("Beam", beam);
            let hit = pick_model(
                &scene,
                Vec3::new(x, 0.0, 5.0),
                Vec3::NEG_Z,
                SelectionLevel::Element,
            )
            .expect("ray should hit the visible element");
            assert_eq!(
                hit.target,
                FemEntityRef::element(expected_part, ElementId(0))
            );
            assert_eq!(hit.surface_face.is_some(), expected_part == 0);
        }
    }

    #[test]
    fn model_pick_scopes_colliding_element_ids_to_the_hit_mesh() {
        let mut model = FemModel::single_mesh("Part A", FemMesh::demo_hex8());
        let mut second = FemMesh::demo_hex8();
        for node in &mut second.nodes {
            node.position.x += 10.0;
        }
        model.add_mesh("Part B", second);

        let hit = pick_model(
            &model,
            Vec3::new(10.0, 0.0, 5.0),
            Vec3::NEG_Z,
            SelectionLevel::Element,
        )
        .expect("ray should hit the translated second part");

        assert_eq!(hit.target, FemEntityRef::element(1, ElementId(0)));
        assert!(hit.surface_face.is_some());
        assert_eq!(hit.element, Some(ElementId(0)));
    }

    #[test]
    fn edge_filter_returns_an_edge_without_falling_back_to_a_face() {
        let model = FemModel::demo_hex8();

        let hit = pick_model(
            &model,
            Vec3::new(0.0, 0.5, 5.0),
            Vec3::NEG_Z,
            SelectionLevel::Edge,
        )
        .expect("ray should hit the top edge of the demo hex");

        assert!(matches!(hit.target.entity, FemEntityId::Edge(_)));
        assert!(hit.surface_face.is_none());
        assert!(hit.element.is_none());
    }

    #[test]
    fn rendered_beam_surface_and_edge_are_pickable_away_from_centerline() {
        use bevy::ecs::system::SystemState;
        use bevy::shape::{Cuboid, Cylinder};

        let mesh = FemMesh::new(
            vec![
                FemNode::new(NodeId(1), Vec3::NEG_X * 0.5),
                FemNode::new(NodeId(2), Vec3::X * 0.5),
            ],
            vec![FemElement::new(
                ElementId(1),
                ElementType::Beam611,
                vec![NodeId(1), NodeId(2)],
            )],
        );
        let model = FemModel::single_mesh("Beam", mesh);
        let target = FemEntityRef::element(0, ElementId(1));
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let shaft = meshes.add(Cylinder {
            radius: (1.0 / std::f32::consts::PI).sqrt(),
            half_height: 0.5,
        });
        let edge = meshes.add(Cuboid::new(1.0, 0.04, 0.04));
        world.insert_resource(meshes);
        let shaft = world
            .spawn((
                Mesh3d(shaft),
                Visibility::Visible,
                GlobalTransform::from_rotation(Quat::from_rotation_arc(Vec3::Y, Vec3::X)),
                Selectable::element(0, ElementId(1)),
                RenderedLineElement(target),
            ))
            .id();
        let edge = world
            .spawn((
                Mesh3d(edge),
                Visibility::Hidden,
                GlobalTransform::IDENTITY,
                Selectable::edge(0, fem_core::EdgeId(0)),
                RenderedLineElement(target),
            ))
            .id();
        let mut state = SystemState::<RenderedLinePicker>::new(&mut world);

        for ray in [
            Ray3d::new(Vec3::new(0.0, 0.3, 5.0), Dir3::NEG_Z),
            Ray3d::new(Vec3::new(5.0, 0.3, 0.0), Dir3::NEG_X),
        ] {
            assert!(
                pick_model(&model, ray.origin, *ray.direction, SelectionLevel::Element).is_none()
            );
            let picker = state.get(&world).unwrap();
            let (entity, hit) = pick_element(&model, ray, Some(&picker)).unwrap();
            assert_eq!(entity, Some(shaft));
            assert_eq!(hit.target, target);
            assert_eq!(
                pick_rendered_part(&model, ray, &picker).unwrap().target,
                target
            );
        }

        *world.get_mut::<Visibility>(shaft).unwrap() = Visibility::Hidden;
        *world.get_mut::<Visibility>(edge).unwrap() = Visibility::Visible;
        let picker = state.get(&world).unwrap();
        let edge_ray = Ray3d::new(Vec3::new(0.0, 0.015, 5.0), Dir3::NEG_Z);
        let (entity, hit) = pick_element(&model, edge_ray, Some(&picker)).unwrap();
        assert_eq!(entity, None);
        assert_eq!(hit.target, target);

        let outside = Ray3d::new(Vec3::new(0.0, 0.3, 5.0), Dir3::NEG_Z);
        assert!(pick_element(&model, outside, Some(&picker)).is_none());
    }

    #[test]
    fn element_pick_hits_a_beam_viewed_end_on() {
        let model = FemModel::single_mesh(
            "Beam",
            FemMesh::new(
                vec![
                    FemNode::from_xyz(NodeId(0), 0.0, 0.0, 0.0),
                    FemNode::from_xyz(NodeId(1), 0.0, 0.0, 1.0),
                ],
                vec![FemElement::new(
                    ElementId(0),
                    ElementType::Beam611,
                    vec![NodeId(0), NodeId(1)],
                )],
            ),
        );
        let hit = pick_model(
            &model,
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::NEG_Z,
            SelectionLevel::Element,
        )
        .expect("the near endpoint lies on the ray");
        assert_eq!(hit.target, FemEntityRef::element(0, ElementId(0)));
        assert_eq!(hit.world_position, Vec3::Z);
        assert_eq!(hit.depth, 4.0);
    }

    #[test]
    fn assembly_part_pick_falls_back_to_a_line_element() {
        let mesh = FemMesh::new(
            vec![
                FemNode::new(NodeId(0), Vec3::new(-1.0, 0.0, 0.0)),
                FemNode::new(NodeId(1), Vec3::new(1.0, 0.0, 0.0)),
            ],
            vec![FemElement::new(
                ElementId(0),
                ElementType::Beam611,
                vec![NodeId(0), NodeId(1)],
            )],
        );
        let model = FemModel::single_mesh("Beam", mesh);

        let hit = pick_part(&model, Vec3::new(0.0, 0.0, 5.0), Vec3::NEG_Z)
            .expect("line-only part should remain selectable");

        assert_eq!(hit.target.mesh_index, 0);
        assert_eq!(hit.target.entity, FemEntityId::Element(ElementId(0)));
    }
}
