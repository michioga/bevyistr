//! Planar sections through the result model in its reference geometry.
use bevy::{asset::RenderAssetUsages, math::DVec3, mesh::PrimitiveTopology, prelude::*};
use fem_core::{
    ElementType, FemElement, FemMesh, FemModel, FemModelVersion, FemResultSet, NodeId, ResultField,
    ResultGeometry, rainbow_color,
};
use std::collections::{HashMap, HashSet};

use crate::{ContourRangeMode, VisualizationSettings, contour_range};

#[derive(Resource, Clone, Copy, PartialEq)]
pub struct ResultSectionSettings {
    pub enabled: bool,
    pub normal: Vec3,
    /// Position from the minimum to maximum projection onto the plane normal.
    pub fraction: f32,
    pub exterior: bool,
}

impl Default for ResultSectionSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            normal: Vec3::Z,
            fraction: 0.5,
            exterior: false,
        }
    }
}

#[derive(Resource, Default, Clone, Copy, PartialEq)]
pub struct ResultSectionDisplay {
    pub status: SectionStatus,
    pub exterior: bool,
    pub range: Option<(f32, f32)>,
}

impl ResultSectionDisplay {
    pub fn is_cut(self) -> bool {
        matches!(self.status, SectionStatus::Visible | SectionStatus::Empty)
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum SectionStatus {
    #[default]
    Inactive,
    NeedsSupportedMesh,
    Empty,
    Visible,
}

#[derive(Clone, Copy)]
struct Vertex {
    point: Vec3,
    from: usize,
    to: usize,
    weight: f32,
}

const EMPTY_VERTEX: Vertex = Vertex {
    point: Vec3::ZERO,
    from: 0,
    to: 0,
    weight: 0.0,
};

impl Vertex {
    fn at_node(point: Vec3, index: usize) -> Self {
        Self {
            point,
            from: index,
            to: index,
            weight: 0.0,
        }
    }
}

struct Primitive<const N: usize> {
    vertices: [Vertex; N],
    element: usize,
}

impl<const N: usize> Primitive<N> {
    fn sample(&self, field: &ResultField) -> Option<[f32; N]> {
        if let ResultField::ElementScalar { values, .. } = field {
            let value = *values.get(self.element)?;
            return value.is_finite().then_some([value; N]);
        }
        let mut values = [0.0; N];
        for (value, vertex) in values.iter_mut().zip(self.vertices) {
            *value = vertex.sample(field)?;
        }
        Some(values)
    }
}

#[derive(Default)]
struct CutPiece {
    triangles: Vec<Primitive<3>>,
    segments: Vec<Primitive<2>>,
    points: Vec<Primitive<1>>,
}

struct Cut {
    normal: Vec3,
    tangent: Vec3,
    bitangent: Vec3,
    marker_width: f32,
    pieces: Vec<CutPiece>,
}

impl Cut {
    fn new(model: &FemModel, normal: Vec3, fraction: f32) -> Option<Self> {
        let normal = normal.try_normalize()?;
        let axis = normal.as_dvec3();
        let project = |point: Vec3| axis.dot(point.as_dvec3());
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        for mesh in &model.meshes {
            if mesh
                .elements
                .iter()
                .any(|element| element.element_type.node_count().is_some())
            {
                for node in &mesh.nodes {
                    let distance = project(node.position);
                    if distance.is_finite() {
                        min = min.min(distance);
                        max = max.max(distance);
                    }
                }
            }
        }
        if !min.is_finite() || !max.is_finite() {
            return None;
        }
        let coordinate = min + (max - min) * f64::from(fraction.clamp(0.0, 1.0));
        let tangent = axis.any_orthonormal_vector();
        let bitangent = axis.cross(tangent);
        let epsilon = (max - min) * 1e-9;
        let pieces = model
            .meshes
            .iter()
            .map(|mesh| {
                let indices = mesh
                    .nodes
                    .iter()
                    .enumerate()
                    .map(|(i, node)| (node.id, i))
                    .collect();
                let distances = mesh
                    .nodes
                    .iter()
                    .map(|node| {
                        let distance = project(node.position) - coordinate;
                        if distance.abs() <= epsilon {
                            0.0
                        } else {
                            distance
                        }
                    })
                    .collect();
                let section = MeshCut {
                    mesh,
                    indices,
                    distances,
                    tangent,
                    bitangent,
                };
                let mut piece = CutPiece::default();
                for (index, element) in mesh.elements.iter().enumerate() {
                    section.cut_element(element, index, &mut piece);
                }
                piece
            })
            .collect();
        let (min, max) = model.bounds()?;
        let marker_width = ((max - min).length() * 0.003).max(1.0e-8);
        Some(Self {
            normal,
            tangent: tangent.as_vec3(),
            bitangent: bitangent.as_vec3(),
            marker_width,
            pieces,
        })
    }
}

const TET_EDGES: [(usize, usize); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];

fn point_key(point: Vec3) -> [u32; 3] {
    point
        .to_array()
        .map(|value| if value == 0.0 { 0 } else { value.to_bits() })
}

struct MeshCut<'a> {
    mesh: &'a FemMesh,
    indices: HashMap<NodeId, usize>,
    distances: Vec<f64>,
    tangent: DVec3,
    bitangent: DVec3,
}

impl MeshCut<'_> {
    fn vertex(&self, node: usize) -> Vertex {
        Vertex::at_node(self.mesh.nodes[node].position, node)
    }

    fn crossing(&self, mut a: usize, mut b: usize) -> Option<Vertex> {
        let [da, db] = [self.distances[a], self.distances[b]];
        if !((da < 0.0 && db > 0.0) || (da > 0.0 && db < 0.0)) || !da.is_finite() || !db.is_finite()
        {
            return None;
        }
        // Orient shared edges by position, including between independent VTK pieces.
        if point_key(self.mesh.nodes[a].position) > point_key(self.mesh.nodes[b].position) {
            std::mem::swap(&mut a, &mut b);
        }
        let weight = self.distances[a] / (self.distances[a] - self.distances[b]);
        let point = self.mesh.nodes[a]
            .position
            .as_dvec3()
            .lerp(self.mesh.nodes[b].position.as_dvec3(), weight)
            .as_vec3();
        Some(Vertex {
            point,
            from: a,
            to: b,
            weight: weight as f32,
        })
    }

    fn cut_element(&self, element: &FemElement, index: usize, piece: &mut CutPiece) {
        use ElementType::*;

        match element.element_type {
            Tet4 | FluidTet4 | Tet10 => {
                let [Some(a), Some(b), Some(c), Some(d)] = [0, 1, 2, 3].map(|i| {
                    element
                        .nodes
                        .get(i)
                        .and_then(|id| self.indices.get(id))
                        .copied()
                }) else {
                    return;
                };
                let nodes = [a, b, c, d];
                self.cut_volume(
                    &nodes,
                    TET_EDGES.into_iter().map(|(a, b)| (nodes[a], nodes[b])),
                    index,
                    piece,
                );
            }
            Hex8 | Hex20 | Prism6 | Prism15 => {
                let corner_count = if matches!(element.element_type, Hex8 | Hex20) {
                    8
                } else {
                    6
                };
                let Some(ids) = element.nodes.get(..corner_count) else {
                    return;
                };
                let mut nodes = [0; 8];
                for (slot, id) in nodes.iter_mut().zip(ids) {
                    let Some(&node) = self.indices.get(id) else {
                        return;
                    };
                    *slot = node;
                }
                let nodes = &nodes[..corner_count];
                let edges = std::iter::once_with(|| element.edge_node_ids())
                    .flatten()
                    .filter_map(|[a, b]| Some((*self.indices.get(&a)?, *self.indices.get(&b)?)));
                self.cut_volume(nodes, edges, index, piece);
            }
            _ if element.element_type.is_shell() || element.element_type.is_interface() => {
                for face in element.face_node_ids() {
                    let Some(first) = face.first().and_then(|id| self.indices.get(id)).copied()
                    else {
                        continue;
                    };
                    for edge in face[1..].windows(2) {
                        if let (Some(&a), Some(&b)) =
                            (self.indices.get(&edge[0]), self.indices.get(&edge[1]))
                        {
                            self.cut_surface([first, a, b], index, piece);
                        }
                    }
                }
            }
            _ if element.element_type.is_beam() => {
                for [a, b] in element.edge_node_ids() {
                    if let (Some(&a), Some(&b)) = (self.indices.get(&a), self.indices.get(&b)) {
                        self.cut_line(a, b, index, piece);
                    }
                }
            }
            _ => {}
        }
    }

    fn volume_intersects(&self, nodes: &[usize]) -> bool {
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        for &node in nodes {
            let value = self.distances[node];
            if !value.is_finite() {
                return false;
            }
            min = min.min(value);
            max = max.max(value);
        }
        min <= 0.0 && max >= 0.0 && min < max
    }

    fn cut_volume(
        &self,
        nodes: &[usize],
        edges: impl Iterator<Item = (usize, usize)>,
        element: usize,
        piece: &mut CutPiece,
    ) {
        if !self.volume_intersects(nodes) {
            return;
        }
        // At most 8 corners and 12 edges for any supported volume.
        let mut polygon = [EMPTY_VERTEX; 20];
        let mut count = 0;
        for vertex in nodes
            .iter()
            .copied()
            .filter(|i| self.distances[*i] == 0.0)
            .map(|i| self.vertex(i))
            .chain(edges.filter_map(|(a, b)| self.crossing(a, b)))
        {
            polygon[count] = vertex;
            count += 1;
        }
        if count < 3 {
            return;
        }
        let polygon = &mut polygon[..count];
        let center = polygon.iter().map(|v| v.point.as_dvec3()).sum::<DVec3>() / count as f64;
        let angle = |v: &Vertex| {
            let offset = v.point.as_dvec3() - center;
            self.bitangent.dot(offset).atan2(self.tangent.dot(offset))
        };
        polygon.sort_unstable_by(|a, b| angle(a).total_cmp(&angle(b)));
        let first = (0..count)
            .min_by_key(|&i| point_key(polygon[i].point))
            .unwrap();
        polygon.rotate_left(first);
        for i in 1..(count - 1) {
            add_triangle([polygon[0], polygon[i], polygon[i + 1]], element, piece);
        }
    }

    fn cut_surface(&self, nodes: [usize; 3], element: usize, piece: &mut CutPiece) {
        let distances = nodes.map(|i| self.distances[i]);
        if distances.iter().any(|distance| !distance.is_finite()) {
            return;
        }
        if distances == [0.0; 3] {
            add_triangle(nodes.map(|node| self.vertex(node)), element, piece);
            return;
        }
        let [a, b, c] = nodes;
        let mut points = [EMPTY_VERTEX; 3];
        let mut count = 0;
        for vertex in nodes
            .into_iter()
            .filter(|i| self.distances[*i] == 0.0)
            .map(|i| self.vertex(i))
            .chain(
                [(a, b), (b, c), (c, a)]
                    .into_iter()
                    .filter_map(|(a, b)| self.crossing(a, b)),
            )
        {
            points[count] = vertex;
            count += 1;
        }
        match &points[..count] {
            [a, b] => add_segment([*a, *b], element, piece),
            [point] => piece.points.push(Primitive {
                vertices: [*point],
                element,
            }),
            _ => {}
        }
    }

    fn cut_line(&self, a: usize, b: usize, element: usize, piece: &mut CutPiece) {
        match [self.distances[a] == 0.0, self.distances[b] == 0.0] {
            [true, true] => add_segment([self.vertex(a), self.vertex(b)], element, piece),
            on_plane => {
                let vertex = if on_plane[0] {
                    Some(self.vertex(a))
                } else if on_plane[1] {
                    Some(self.vertex(b))
                } else {
                    self.crossing(a, b)
                };
                if let Some(vertex) = vertex {
                    piece.points.push(Primitive {
                        vertices: [vertex],
                        element,
                    });
                }
            }
        }
    }
}

fn add_triangle(vertices: [Vertex; 3], element: usize, piece: &mut CutPiece) {
    let [a, b, c] = vertices.map(|v| v.point.as_dvec3());
    if (b - a).cross(c - a).length_squared() > 0.0 {
        piece.triangles.push(Primitive { vertices, element });
    }
}

fn add_segment(vertices: [Vertex; 2], element: usize, piece: &mut CutPiece) {
    if vertices[0].point == vertices[1].point {
        piece.points.push(Primitive {
            vertices: [vertices[0]],
            element,
        });
    } else {
        piece.segments.push(Primitive { vertices, element });
    }
}

impl Vertex {
    fn sample(self, field: &ResultField) -> Option<f32> {
        let value = match field {
            ResultField::NodeScalar { values, .. } => {
                let (a, b) = (*values.get(self.from)?, *values.get(self.to)?);
                (f64::from(a) * f64::from(1.0 - self.weight)
                    + f64::from(b) * f64::from(self.weight)) as f32
            }
            ResultField::NodeVector { values, .. } => values
                .get(self.from)?
                .as_dvec3()
                .lerp(values.get(self.to)?.as_dvec3(), f64::from(self.weight))
                .length() as f32,
            ResultField::ElementScalar { .. } => return None,
        };
        value.is_finite().then_some(value)
    }
}

fn build_surface(
    cut: &Cut,
    results: &FemResultSet,
    mode: ContourRangeMode,
) -> Option<(Mesh, (f32, f32))> {
    let active = results.active.as_ref()?;
    let selected = results.active_field()?;
    let mut seen_triangles = HashSet::new();
    let mut seen_segments = HashSet::new();
    let mut seen_points = HashSet::new();
    let mut positions = Vec::new();
    let mut values = Vec::new();
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    let mut append = |points: [Vec3; 3], samples: [f32; 3]| {
        positions.extend(points.map(|point| point.to_array()));
        values.extend(samples);
        for value in samples {
            lo = lo.min(value);
            hi = hi.max(value);
        }
    };
    for (piece, steps) in cut.pieces.iter().zip(&results.by_mesh) {
        let Some(field) = steps
            .get(active.step_index)
            .and_then(|step| step.field_by_name(&active.field_name))
            .filter(|field| contour_range::same_kind(field, selected))
        else {
            continue;
        };
        for triangle in &piece.triangles {
            let Some(samples) = triangle.sample(field) else {
                continue;
            };
            let points = triangle.vertices.map(|vertex| vertex.point);
            let mut key = points.map(point_key);
            key.sort_unstable();
            if seen_triangles.insert(key) {
                append(points, samples);
            }
        }
        for segment in &piece.segments {
            let Some([value_a, value_b]) = segment.sample(field) else {
                continue;
            };
            let [a, b] = segment.vertices.map(|vertex| vertex.point);
            let mut key = [point_key(a), point_key(b)];
            key.sort_unstable();
            if let Some(offset) = cut.normal.cross(b - a).try_normalize()
                && seen_segments.insert(key)
            {
                let offset = offset * cut.marker_width;
                append(
                    [a - offset, b - offset, b + offset],
                    [value_a, value_b, value_b],
                );
                append(
                    [a - offset, b + offset, a + offset],
                    [value_a, value_b, value_a],
                );
            }
        }
        for point in &piece.points {
            let Some([value]) = point.sample(field) else {
                continue;
            };
            let center = point.vertices[0].point;
            if seen_points.insert(point_key(center)) {
                let u = cut.tangent * (2.0 * cut.marker_width);
                let v = cut.bitangent * (2.0 * cut.marker_width);
                append([center - u, center - v, center + u], [value; 3]);
                append([center - u, center + u, center + v], [value; 3]);
            }
        }
    }
    if positions.is_empty() {
        return None;
    }
    let range = if mode == ContourRangeMode::AllFrames {
        contour_range::resolve(results, mode)
            .map(|(min, max)| {
                // Interpolated vectors can cancel even if nodal magnitudes never reach zero.
                (
                    if matches!(selected, ResultField::NodeVector { .. }) {
                        0.0
                    } else {
                        min
                    },
                    max,
                )
            })
            .unwrap_or((lo, hi))
    } else {
        (lo, hi)
    };
    let colors: Vec<_> = values
        .into_iter()
        .map(|value| {
            let color = rainbow_color(contour_range::normalize(value, range));
            [color.red, color.green, color.blue, color.alpha]
        })
        .collect();
    let normals = vec![cut.normal.to_array(); positions.len()];
    Some((
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors),
        range,
    ))
}

#[derive(Default)]
pub(crate) struct SectionCache {
    plane: Option<(Vec3, f32)>,
    cut: Option<Cut>,
    entity: Option<(Entity, Handle<Mesh>)>,
}

pub(crate) fn update_result_section(
    mut commands: Commands,
    setup: Res<ResultSectionSettings>,
    mut display: ResMut<ResultSectionDisplay>,
    model: Option<Res<FemModel>>,
    geometry: Option<Res<ResultGeometry>>,
    version: Res<FemModelVersion>,
    results: Res<FemResultSet>,
    range_mode: Res<ContourRangeMode>,
    settings: Res<VisualizationSettings>,
    mut cache: Local<SectionCache>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let geometry_changed = version.is_changed()
        || geometry.as_ref().is_some_and(|g| g.is_changed())
        || model.as_ref().is_some_and(|model| model.is_changed());
    if !geometry_changed
        && !setup.is_changed()
        && !results.is_changed()
        && !range_mode.is_changed()
        && !settings.is_changed()
    {
        return;
    }
    if geometry_changed {
        cache.plane = None;
        cache.cut = None;
    }
    let mut next = ResultSectionDisplay::default();
    let model = geometry
        .as_deref()
        .and_then(|g| g.model.as_ref())
        .or(model.as_deref());
    let mut surface = None;
    if let (true, Some(model), Some(_)) = (
        setup.enabled && settings.contour.is_some() && geometry.as_ref().is_none_or(|g| g.visible),
        model,
        results.active_field(),
    ) {
        let plane = (setup.normal, setup.fraction);
        if cache.plane != Some(plane) {
            cache.cut = Cut::new(model, setup.normal, setup.fraction);
            cache.plane = Some(plane);
        }
        if let Some(cut) = &cache.cut {
            next.exterior = setup.exterior;
            surface = build_surface(cut, &results, *range_mode);
            next.status = if surface.is_some() {
                SectionStatus::Visible
            } else {
                SectionStatus::Empty
            };
        } else {
            next.status = SectionStatus::NeedsSupportedMesh;
        }
    }
    if let Some((mesh, range)) = surface {
        next.range = Some(range);
        if let Some((entity, handle)) = &mut cache.entity {
            if let Some(mut asset) = meshes.get_mut(&*handle) {
                *asset = mesh;
            } else {
                *handle = meshes.add(mesh);
                commands.entity(*entity).insert(Mesh3d(handle.clone()));
            }
        } else {
            let handle = meshes.add(mesh);
            let material = materials.add(StandardMaterial {
                unlit: true,
                cull_mode: None,
                double_sided: true,
                ..default()
            });
            let entity = commands
                .spawn((
                    Mesh3d(handle.clone()),
                    MeshMaterial3d(material),
                    Transform::default(),
                    Name::new("Result section"),
                ))
                .id();
            cache.entity = Some((entity, handle));
        }
    } else if let Some((entity, _)) = cache.entity.take() {
        commands.entity(entity).despawn();
    }
    display.set_if_neq(next);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;
    use fem_core::{ActiveResult, ElementId, FemElement, FemMesh, FemNode, NodeId, StepResult};

    fn tet(points: [Vec3; 4], connectivity: [u32; 4]) -> FemMesh {
        FemMesh::new(
            points
                .into_iter()
                .enumerate()
                .map(|(i, p)| FemNode::new(NodeId(i as u32 + 1), p))
                .collect(),
            vec![FemElement::new(
                ElementId(1),
                ElementType::FluidTet4,
                connectivity.map(NodeId).to_vec(),
            )],
        )
    }

    fn positions(mesh: &Mesh) -> &[[f32; 3]] {
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("Section has no positions");
        };
        positions
    }

    fn results(by_mesh: Vec<Vec<StepResult>>, name: &str) -> FemResultSet {
        FemResultSet {
            by_mesh,
            active: Some(ActiveResult {
                mesh_index: 0,
                step_index: 0,
                field_name: name.to_string(),
            }),
        }
    }

    #[test]
    fn oblique_cut_interpolates_linear_nodal_values_and_deduplicates_shared_faces() {
        let first = tet([Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z], [1, 2, 3, 4]);
        let neighbor = tet([Vec3::ZERO, Vec3::X, Vec3::Y, -Vec3::Z], [4, 3, 2, 1]);
        let duplicate = tet([Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z], [4, 3, 2, 1]);
        let mut model = FemModel::single_mesh("first", first);
        model.meshes.extend([neighbor, duplicate]);
        let values = |p: Vec3| 2.0 + p.dot(Vec3::new(1.0, 3.0, 4.0));
        let frames = model
            .meshes
            .iter()
            .map(|mesh| {
                vec![StepResult {
                    fields: vec![ResultField::NodeScalar {
                        name: "Pressure".into(),
                        min: -2.0,
                        max: 6.0,
                        values: mesh
                            .nodes
                            .iter()
                            .map(|node| values(node.position))
                            .collect(),
                    }],
                    ..default()
                }]
            })
            .collect();
        let results = results(frames, "Pressure");
        let normal = Vec3::new(1.0, 1.0, 0.0);
        let cut = Cut::new(&model, normal, 0.5).unwrap();
        for (piece, steps) in cut.pieces.iter().zip(&results.by_mesh) {
            assert!(!piece.triangles.is_empty());
            for vertex in piece
                .triangles
                .iter()
                .flat_map(|triangle| &triangle.vertices)
            {
                assert!((vertex.point.x + vertex.point.y - 0.5).abs() < 1e-6);
                assert!(
                    (vertex.sample(&steps[0].fields[0]).unwrap() - values(vertex.point)).abs()
                        < 1e-6
                );
            }
        }
        let (slice, _) = build_surface(&cut, &results, ContourRangeMode::CurrentFrame).unwrap();
        assert_eq!(
            positions(&slice).len(),
            3 * (cut.pieces[0].triangles.len() + cut.pieces[1].triangles.len())
        );

        let coplanar = Cut::new(&model, Vec3::Z, 0.5).unwrap();
        let (face, _) = build_surface(&coplanar, &results, ContourRangeMode::CurrentFrame).unwrap();
        assert_eq!(positions(&face).len(), 3);
    }

    #[test]
    fn solid_sections_use_corner_geometry_for_each_supported_volume() {
        let tet = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z];
        let prism = [
            Vec3::ZERO,
            Vec3::X,
            Vec3::Y,
            Vec3::Z,
            Vec3::X + Vec3::Z,
            Vec3::Y + Vec3::Z,
        ];
        let hex: Vec<_> = FemMesh::demo_hex8()
            .nodes
            .iter()
            .map(|node| node.position)
            .collect();
        for (kind, corners, expected_area) in [
            (ElementType::Tet4, tet.as_slice(), 0.125),
            (ElementType::FluidTet4, tet.as_slice(), 0.125),
            (ElementType::Tet10, tet.as_slice(), 0.125),
            (ElementType::Prism6, prism.as_slice(), 0.5),
            (ElementType::Prism15, prism.as_slice(), 0.5),
            (ElementType::Hex8, hex.as_slice(), 2.0),
            (ElementType::Hex20, hex.as_slice(), 2.0),
        ] {
            let count = kind.node_count().unwrap();
            let nodes = corners
                .iter()
                .copied()
                .chain(std::iter::repeat(Vec3::ZERO))
                .take(count)
                .enumerate()
                .map(|(i, point)| FemNode::new(NodeId(i as u32), point))
                .collect();
            let element = FemElement::new(
                ElementId(41),
                kind.clone(),
                (0..count as u32).map(NodeId).collect(),
            );
            let model = FemModel::single_mesh("Solid", FemMesh::new(nodes, vec![element]));
            let cut = Cut::new(&model, Vec3::Z, 0.5).unwrap();
            let triangles = &cut.pieces[0].triangles;
            let area: f32 = triangles
                .iter()
                .map(|triangle| {
                    let [a, b, c] = triangle.vertices.map(|vertex| vertex.point);
                    (b - a).cross(c - a).length() * 0.5
                })
                .sum();
            assert!((area - expected_area).abs() < 1e-6, "{kind:?}: {area}");
        }
    }

    #[test]
    fn mixed_section_draws_shell_and_interface_traces_and_samples_beam_points() {
        let nodes = [
            Vec3::ZERO,
            Vec3::X,
            Vec3::X + Vec3::Y,
            Vec3::Y,
            Vec3::Z,
            Vec3::X + Vec3::Z,
            Vec3::X + Vec3::Y + Vec3::Z,
            Vec3::Y + Vec3::Z,
        ]
        .into_iter()
        .enumerate()
        .map(|(i, p)| FemNode::new(NodeId(i as u32), p))
        .collect();
        let elements = [
            (ElementType::ShellQuad4Mixed, vec![0, 1, 2, 3, 0, 1, 2, 3]),
            (ElementType::Beam641, vec![4, 5, 4, 5]),
            (ElementType::InterfaceQuad4, vec![0, 1, 2, 3, 4, 5, 6, 7]),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (kind, ids))| {
            FemElement::new(
                ElementId(10 * i as u32 + 1),
                kind,
                ids.into_iter().map(NodeId).collect(),
            )
        })
        .collect();
        let model = FemModel::single_mesh("Mixed", FemMesh::new(nodes, elements));
        let cut = Cut::new(&model, Vec3::X, 0.5).unwrap();
        let piece = &cut.pieces[0];
        assert!(piece.triangles.is_empty());
        assert!(piece.segments.iter().any(|segment| segment.element == 0));
        assert!(piece.segments.iter().any(|segment| segment.element == 2));
        assert_eq!(piece.points.len(), 1);
        assert_eq!(piece.points[0].vertices[0].point, Vec3::new(0.5, 0.0, 1.0));
        let result = results(
            vec![vec![StepResult {
                fields: vec![ResultField::ElementScalar {
                    name: "Stress".into(),
                    values: vec![4.0, 8.0, 6.0],
                    min: 4.0,
                    max: 8.0,
                }],
                ..default()
            }]],
            "Stress",
        );
        let (drawn, range) = build_surface(&cut, &result, ContourRangeMode::CurrentFrame).unwrap();
        assert_eq!(range, (4.0, 8.0));
        assert!(positions(&drawn).iter().all(|position| position[0] == 0.5));

        let coplanar = Cut::new(&model, Vec3::Z, 0.0).unwrap();
        assert_eq!(
            coplanar.pieces[0]
                .triangles
                .iter()
                .filter(|triangle| triangle.element == 0)
                .count(),
            2
        );
        let beam_plane = Cut::new(&model, Vec3::Z, 1.0).unwrap();
        assert!(
            beam_plane.pieces[0]
                .segments
                .iter()
                .any(|segment| segment.element == 1)
        );
    }

    #[test]
    fn vector_magnitude_is_measured_after_interpolation_and_missing_values_stay_missing() {
        let mesh = tet([Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z], [1, 2, 3, 4]);
        let model = FemModel::single_mesh("unit tet", mesh);
        let cut = Cut::new(&model, Vec3::X, 0.5).unwrap();
        let field = ResultField::NodeVector {
            name: "Velocity".into(),
            values: vec![-Vec3::X, Vec3::X, -Vec3::X, -Vec3::X],
            min_mag: 1.0,
            max_mag: 1.0,
        };
        let mut results = results(
            vec![vec![StepResult {
                fields: vec![field],
                ..default()
            }]],
            "Velocity",
        );
        let (_, range) = build_surface(&cut, &results, ContourRangeMode::CurrentFrame).unwrap();
        assert_eq!(range, (0.0, 0.0));
        let (_, range) = build_surface(&cut, &results, ContourRangeMode::AllFrames).unwrap();
        assert_eq!(range, (0.0, 1.0));
        let ResultField::NodeVector { values, .. } = &mut results.by_mesh[0][0].fields[0] else {
            unreachable!()
        };
        values[1] = Vec3::splat(f32::NAN);
        assert!(build_surface(&cut, &results, ContourRangeMode::CurrentFrame).is_none());
    }

    #[test]
    fn section_keeps_its_geometry_across_frames_and_restores_the_exterior() {
        use crate::ContourSettings;
        use crate::contour::{ContourSurface, update_contour_surface};
        let mesh = tet([Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z], [1, 2, 3, 4]);
        let frames = [0.0, 7.0].map(|value| StepResult {
            fields: vec![ResultField::NodeScalar {
                name: "Pressure".into(),
                values: vec![value; 4],
                min: value,
                max: value,
            }],
            ..default()
        });
        let mut app = App::new();
        app.insert_resource(FemModel::single_mesh("unit tet", mesh))
            .insert_resource(results(vec![frames.into()], "Pressure"))
            .insert_resource(VisualizationSettings {
                contour: Some(ContourSettings {
                    mesh_index: 0,
                    step_index: 0,
                    field_name: "Pressure".into(),
                    show_deformation: false,
                    displacement_field: String::new(),
                    deformation_scale: 1.0,
                }),
                ..default()
            })
            .insert_resource(ResultSectionSettings {
                enabled: true,
                ..default()
            })
            .init_resource::<ResultSectionDisplay>()
            .init_resource::<ResultGeometry>()
            .init_resource::<FemModelVersion>()
            .init_resource::<ContourRangeMode>()
            .init_resource::<ContourSurface>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_systems(
                Update,
                (update_result_section, update_contour_surface).chain(),
            );
        let find = |app: &mut App, label: &str| {
            app.world_mut()
                .query::<(Entity, &Name, &Mesh3d)>()
                .iter(app.world())
                .find_map(|(entity, name, mesh)| {
                    (name.as_str() == label).then(|| (entity, mesh.0.clone()))
                })
        };
        app.update();
        let original = find(&mut app, "Result section").unwrap();
        let points = positions(
            app.world()
                .resource::<Assets<Mesh>>()
                .get(&original.1)
                .unwrap(),
        )
        .to_vec();
        assert_eq!(
            app.world().resource::<ResultSectionDisplay>().range,
            Some((0.0, 0.0))
        );
        assert!(find(&mut app, "Result contour surface").is_none());

        app.world_mut()
            .resource_mut::<FemResultSet>()
            .active
            .as_mut()
            .unwrap()
            .step_index = 1;
        app.world_mut()
            .resource_mut::<VisualizationSettings>()
            .contour
            .as_mut()
            .unwrap()
            .step_index = 1;
        app.update();
        assert_eq!(find(&mut app, "Result section").unwrap(), original);
        assert_eq!(
            positions(
                app.world()
                    .resource::<Assets<Mesh>>()
                    .get(&original.1)
                    .unwrap()
            ),
            points
        );
        assert_eq!(
            app.world().resource::<ResultSectionDisplay>().range,
            Some((7.0, 7.0))
        );

        app.world_mut()
            .resource_mut::<ResultSectionSettings>()
            .enabled = false;
        app.update();
        assert!(find(&mut app, "Result section").is_none());
        assert!(find(&mut app, "Result contour surface").is_some());
    }

    #[test]
    #[ignore = "Requires the FrontISTR 20_shell_solid_mix PVTU and RES outputs"]
    fn mixed_tutorial_sections_have_the_same_geometry_and_displacement_in_res_and_pvtu() {
        use hecmw::{result_series::FrameSelection, vtk_scene::load_scene_frames};

        let root = std::path::PathBuf::from(std::env::var_os("BEVYISTR_TUTORIAL_DIR").unwrap())
            .join("20_shell_solid_mix");
        for (variant, mesh_name) in [(761, "mix_model.msh"), (781, "mix_model_781.msh")] {
            let mesh = hecmw::load_mesh_file(root.join(mesh_name)).unwrap();
            let ids: Vec<_> = mesh.nodes.iter().map(|node| node.id).collect();
            let res =
                hecmw::load_result_file(root.join(format!("mix_model_{variant}.res.0.1")), &ids)
                    .unwrap();
            let pvtu = load_scene_frames(
                &root.join(format!("mix_model_{variant}_vis_psf.0001.pvtu")),
                FrameSelection::Selected,
                |_, _| {},
            )
            .unwrap();
            let field = "Displacement";
            let native = FemModel::single_mesh("Shell/solid", mesh);
            let cuts = [
                (&native, results(vec![vec![res]], field)),
                (&pvtu.model, results(pvtu.steps, field)),
            ]
            .map(|(model, results)| {
                let cut = Cut::new(model, Vec3::X, 0.5).unwrap();
                assert!(!cut.pieces[0].segments.is_empty(), "shell trace");
                let area: f32 = cut.pieces[0]
                    .triangles
                    .iter()
                    .map(|triangle| {
                        let [a, b, c] = triangle.vertices.map(|vertex| vertex.point);
                        (b - a).cross(c - a).length() * 0.5
                    })
                    .sum();
                assert!((area - 2.0).abs() < 1e-6, "solid section area {area}");
                build_surface(&cut, &results, ContourRangeMode::CurrentFrame)
                    .unwrap()
                    .1
            });
            for (a, b) in [(cuts[0].0, cuts[1].0), (cuts[0].1, cuts[1].1)] {
                assert!((a - b).abs() < 1e-7, "{variant}: {a} vs {b}");
            }
            println!(
                "{variant}: solid section area 2, shell trace present, displacement range {:?}",
                cuts[0]
            );
        }
    }

    #[test]
    #[ignore = "Requires the actual FrontISTR cavity-flow PVTU and MPI RES outputs"]
    fn cavity_pressure_sections_cover_the_same_area_in_pvtu_and_mpi_res() {
        use hecmw::{
            load_mesh_file,
            result_series::{FrameSelection, load_mesh_result_frames},
            vtk_scene::load_scene_frames,
        };
        let root = std::path::PathBuf::from(std::env::var_os("BEVYISTR_TUTORIAL_DIR").unwrap())
            .join("18_cavity_flow");
        let mesh = load_mesh_file(root.join("cavityflow.msh")).unwrap();
        let steps = load_mesh_result_frames(
            &root.join("cavityflow.res.0.10000"),
            &mesh,
            FrameSelection::Selected,
            |_, _| {},
        )
        .unwrap();
        let vtk = load_scene_frames(
            &root.join("cavityflow_vis_psf.10000.pvtu"),
            FrameSelection::Selected,
            |_, _| {},
        )
        .unwrap();
        let native = FemModel::single_mesh("Cavity", mesh);
        let (min, max) = native.bounds().unwrap();
        let native_results = results(vec![steps], "PRESSURE");
        let vtk_results = results(vtk.steps, "PRESSURE");
        for normal in [Vec3::Z, Vec3::new(1.0, 1.0, 0.25)] {
            let area = |model, results| {
                let cut = Cut::new(model, normal, 0.5).unwrap();
                let (mesh, range) =
                    build_surface(&cut, results, ContourRangeMode::CurrentFrame).unwrap();
                assert!(
                    range.0.is_finite() && range.1.is_finite() && range.0 < range.1,
                    "Pressure range: {range:?}"
                );
                positions(&mesh)
                    .chunks_exact(3)
                    .map(|triangle| {
                        let [a, b, c] = [triangle[0], triangle[1], triangle[2]]
                            .map(|p| Vec3::from_array(p).as_dvec3());
                        (b - a).cross(c - a).length() * 0.5
                    })
                    .sum::<f64>()
            };
            let native_area = area(&native, &native_results);
            let vtk_area = area(&vtk.model, &vtk_results);
            println!("{normal:?}: MPI RES area {native_area:.8}, PVTU area {vtk_area:.8}");
            assert!((native_area - vtk_area).abs() < native_area * 1e-4);
            if normal == Vec3::Z {
                let expected = f64::from((max.x - min.x) * (max.y - min.y));
                assert!((native_area - expected).abs() < expected * 1e-4);
            }
        }
    }
}
