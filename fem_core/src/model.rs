use bevy::math::{DQuat, DVec3};
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, OnceLock};

use crate::SelectionLevel;
use crate::spatial::{Aabb, Bvh};

#[derive(Resource, Default, Debug, Clone)]
pub struct FemModel {
    pub parts: Vec<Part>,

    pub meshes: Vec<FemMesh>,

    pub contacts: Vec<ContactPair>,
}

#[derive(Debug, Clone)]
pub struct Part {
    pub name: String,

    pub mesh_index: usize,

    /// Node positions as imported from the source mesh. The live positions
    /// in [`FemModel::meshes`] are authoritative for rendering, picking,
    /// contact search, and export; this snapshot only provides a reliable
    /// "Reset pose" operation for assembly editing.
    pub original_node_positions: Vec<Vec3>,

    original_precise_node_positions: Arc<HashMap<NodeId, DVec3>>,
    rotation: DQuat,
}

impl Part {
    /// Records the starting pose for an existing mesh.
    pub fn from_mesh(name: impl Into<String>, mesh_index: usize, mesh: &FemMesh) -> Self {
        Self {
            name: name.into(),
            mesh_index,
            original_node_positions: mesh.nodes.iter().map(|node| node.position).collect(),
            original_precise_node_positions: Arc::clone(&mesh.precise_node_positions),
            rotation: DQuat::IDENTITY,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContactPair {
    pub name: String,

    pub master: SurfaceSetRef,

    pub slave: ContactSlaveRef,

    pub contact_type: ContactType,

    /// Explicit CNT contact group. Newly created pairs receive a group on export.
    pub group_id: Option<u32>,

    /// Coulomb friction coefficient from the second line of `!CONTACT`.
    /// Tied contacts do not use this value.
    pub friction_coefficient: f32,

    /// Optional friction penalty factor from the second line of `!CONTACT`.
    pub penalty_factor: Option<f32>,
}

impl ContactPair {
    pub fn new(
        name: impl Into<String>,
        master: SurfaceSetRef,
        slave: SurfaceSetRef,
        contact_type: ContactType,
    ) -> Self {
        Self {
            name: name.into(),
            master,
            slave: ContactSlaveRef::Surface(slave),
            contact_type,
            group_id: None,
            friction_coefficient: 0.0,
            penalty_factor: None,
        }
    }

    pub fn new_node_surface(
        name: impl Into<String>,
        master: SurfaceSetRef,
        slave: NodeSetRef,
        contact_type: ContactType,
    ) -> Self {
        Self {
            name: name.into(),
            master,
            slave: ContactSlaveRef::Nodes(slave),
            contact_type,
            group_id: None,
            friction_coefficient: 0.0,
            penalty_factor: None,
        }
    }

    pub fn with_contact_parameters(
        mut self,
        friction_coefficient: f32,
        penalty_factor: Option<f32>,
    ) -> Self {
        self.friction_coefficient = friction_coefficient;
        self.penalty_factor = penalty_factor;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SurfaceSetRef {
    pub mesh_index: usize,

    pub surface_set_index: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeSetRef {
    pub mesh_index: usize,

    pub node_set_index: usize,
}

impl NodeSetRef {
    pub const fn new(mesh_index: usize, node_set_index: usize) -> Self {
        Self {
            mesh_index,
            node_set_index,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ContactSlaveRef {
    Nodes(NodeSetRef),

    Surface(SurfaceSetRef),
}

impl ContactSlaveRef {
    pub const fn mesh_index(self) -> usize {
        match self {
            Self::Nodes(reference) => reference.mesh_index,
            Self::Surface(reference) => reference.mesh_index,
        }
    }

    pub const fn is_node_surface(self) -> bool {
        matches!(self, Self::Nodes(_))
    }
}

impl SurfaceSetRef {
    pub const fn new(mesh_index: usize, surface_set_index: usize) -> Self {
        Self {
            mesh_index,
            surface_set_index,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ContactType {
    #[default]
    Tied,

    /// Infinitesimal-slip contact (`INTERACTION=SSLID`).
    SmallSliding,

    /// Finite-slip contact (`INTERACTION=FSLID`).
    FiniteSliding,
}

impl ContactType {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Tied => "Tied",
            Self::SmallSliding => "Small sliding",
            Self::FiniteSliding => "Finite sliding",
        }
    }

    pub const fn frontistr_interaction(self) -> &'static str {
        match self {
            Self::Tied => "TIED",
            Self::SmallSliding => "SSLID",
            Self::FiniteSliding => "FSLID",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct FemMesh {
    /// Explicit HEC-MW !ZERO. None leaves the reference to FrontISTR.
    pub absolute_zero: Option<f64>,
    pub nodes: Vec<FemNode>,

    // Native mesh coordinates for export and pose edits. The viewport uses Vec3.
    precise_node_positions: Arc<HashMap<NodeId, DVec3>>,

    pub elements: Vec<FemElement>,

    pub node_sets: Vec<FemNodeSet>,

    pub element_sets: Vec<FemElementSet>,

    pub surface_sets: Vec<FemSurfaceSet>,

    pub topology: TopologyCache,
}

impl FemMesh {
    pub fn demo_hex8() -> Self {
        let nodes = vec![
            FemNode::new(NodeId(0), Vec3::new(-1.0, -0.5, -0.5)),
            FemNode::new(NodeId(1), Vec3::new(1.0, -0.5, -0.5)),
            FemNode::new(NodeId(2), Vec3::new(1.0, 0.5, -0.5)),
            FemNode::new(NodeId(3), Vec3::new(-1.0, 0.5, -0.5)),
            FemNode::new(NodeId(4), Vec3::new(-1.0, -0.5, 0.5)),
            FemNode::new(NodeId(5), Vec3::new(1.0, -0.5, 0.5)),
            FemNode::new(NodeId(6), Vec3::new(1.0, 0.5, 0.5)),
            FemNode::new(NodeId(7), Vec3::new(-1.0, 0.5, 0.5)),
        ];

        let elements = vec![FemElement::new_hex8(
            ElementId(0),
            [
                NodeId(0),
                NodeId(1),
                NodeId(2),
                NodeId(3),
                NodeId(4),
                NodeId(5),
                NodeId(6),
                NodeId(7),
            ],
        )];

        Self::new(nodes, elements)
    }

    pub fn new(nodes: Vec<FemNode>, elements: Vec<FemElement>) -> Self {
        let mut mesh = Self {
            nodes,
            elements,
            ..Self::default()
        };

        mesh.rebuild_topology_cache();

        mesh
    }

    /// Call after editing node positions or element connectivity.
    pub fn rebuild_topology_cache(&mut self) {
        self.topology = TopologyCache::build(&self.nodes, &self.elements);
    }

    pub fn cached_edges(&self) -> &[FemEdge] {
        &self.topology.edges
    }

    pub fn cached_faces(&self) -> &[FemFace] {
        &self.topology.faces
    }

    pub fn cached_boundary_faces(&self) -> &[FemFace] {
        &self.topology.boundary_faces
    }

    /// Returns all nodes on a boundary face, including higher-order nodes
    /// omitted by the corner-only geometry used for rendering and picking.
    pub fn boundary_face_node_ids(&self, id: FaceId) -> impl Iterator<Item = NodeId> + '_ {
        let index = id.0 as usize;
        self.cached_boundary_faces()
            .get(index)
            .into_iter()
            .flat_map(move |face| {
                let additional = self
                    .topology
                    .boundary_face_owners
                    .get(index)
                    .and_then(|&owner| self.elements.get(owner))
                    .and_then(|element| {
                        let indices = element.additional_face_node_indices(face.local_face?);
                        Some(
                            indices
                                .iter()
                                .filter_map(move |&index| element.nodes.get(index)),
                        )
                    })
                    .into_iter()
                    .flatten();
                face.nodes.iter().chain(additional).copied()
            })
    }

    /// Returns whether a coincident sheet covers this boundary face in the viewport.
    pub fn boundary_face_is_covered(&self, face_id: FaceId) -> bool {
        self.topology
            .covered_boundary_faces
            .get(face_id.0 as usize)
            .copied()
            .unwrap_or(false)
    }

    /// Surface faces visible in the viewport, with shells covering coincident solid faces.
    pub fn display_boundary_faces(&self) -> impl Iterator<Item = &FemFace> + Clone {
        self.cached_boundary_faces()
            .iter()
            .filter(|face| !self.boundary_face_is_covered(face.id))
    }

    /// Geometric segments of line elements near the picking ray, with their element IDs.
    pub fn line_elements_along_ray(
        &self,
        origin: Vec3,
        direction: Vec3,
        radius: f32,
    ) -> impl Iterator<Item = (ElementId, [Vec3; 2])> + '_ {
        self.topology
            .line_element_bvh
            .query_ray_with_radius(origin, direction, radius)
            .into_iter()
            .map(|index| self.topology.line_element_segments[index as usize])
    }

    pub fn cached_boundary_edges(&self) -> &[FemEdge] {
        &self.topology.boundary_edges
    }

    pub fn cached_feature_edge_ids(&self) -> &[EdgeId] {
        &self.topology.feature_edge_ids
    }

    /// World-space AABB of each boundary face, parallel to
    /// [`FemMesh::cached_boundary_faces`].
    pub fn cached_boundary_face_bounds(&self) -> &[Aabb] {
        &self.topology.boundary_face_bounds
    }

    /// Indices into [`FemMesh::cached_boundary_faces`] whose AABB
    /// intersects the given ray.
    ///
    /// This is a broad-phase filter via [`Bvh::query_ray`]: callers
    /// performing an exact ray-triangle test should still do so on each
    /// returned candidate.
    pub fn boundary_face_indices_along_ray(&self, origin: Vec3, direction: Vec3) -> Vec<usize> {
        self.topology
            .boundary_face_bvh
            .query_ray(origin, direction)
            .into_iter()
            .map(|index| index as usize)
            .collect()
    }

    /// Indices into [`FemMesh::cached_boundary_faces`] whose AABB overlaps
    /// `aabb`. Intended for box-select and clipping-region queries.
    pub fn boundary_face_indices_in_aabb(&self, aabb: Aabb) -> Vec<usize> {
        self.topology
            .boundary_face_bvh
            .query_aabb(aabb)
            .into_iter()
            .map(|index| index as usize)
            .collect()
    }

    /// Indices into [`FemMesh::cached_boundary_faces`] whose AABB is within
    /// `radius` of `point`. Used by [`crate::FemModel::find_contact_candidates`]
    /// to narrow the proximity search.
    pub fn boundary_face_indices_near(&self, point: Vec3, radius: f32) -> Vec<usize> {
        self.topology
            .boundary_face_bvh
            .query_radius(point, radius)
            .into_iter()
            .map(|index| index as usize)
            .collect()
    }

    /// Indices into [`FemMesh::nodes`] within `radius` of the given ray.
    ///
    /// Node AABBs are degenerate points, so this uses
    /// [`Bvh::query_ray_with_radius`] (a cylinder test) rather than
    /// [`Bvh::query_ray`], which would essentially never hit a point.
    pub fn node_indices_along_ray(&self, origin: Vec3, direction: Vec3, radius: f32) -> Vec<usize> {
        self.topology
            .node_bvh
            .query_ray_with_radius(origin, direction, radius)
            .into_iter()
            .map(|index| index as usize)
            .collect()
    }

    /// Indices into [`FemMesh::cached_boundary_edges`] within `radius` of
    /// the given ray, via [`Bvh::query_ray_with_radius`].
    pub fn boundary_edge_indices_along_ray(
        &self,
        origin: Vec3,
        direction: Vec3,
        radius: f32,
    ) -> Vec<usize> {
        self.topology
            .boundary_edge_bvh
            .query_ray_with_radius(origin, direction, radius)
            .into_iter()
            .map(|index| index as usize)
            .collect()
    }

    /// Indices into [`FemMesh::nodes`] whose (degenerate) AABB overlaps
    /// `aabb`. Intended for box-select.
    pub fn node_indices_in_aabb(&self, aabb: Aabb) -> Vec<usize> {
        self.topology
            .node_bvh
            .query_aabb(aabb)
            .into_iter()
            .map(|index| index as usize)
            .collect()
    }

    /// Indices into [`FemMesh::nodes`] within `radius` of `point`.
    /// Used by automatic MPC/spider discovery and other node-neighbourhood
    /// tools that need the same BVH acceleration as viewport picking.
    pub fn node_indices_near(&self, point: Vec3, radius: f32) -> Vec<usize> {
        self.topology
            .node_bvh
            .query_radius(point, radius.max(0.0))
            .into_iter()
            .map(|index| index as usize)
            .collect()
    }

    /// Indices into [`FemMesh::cached_boundary_edges`] whose AABB overlaps
    /// `aabb`. Intended for box-select.
    pub fn boundary_edge_indices_in_aabb(&self, aabb: Aabb) -> Vec<usize> {
        self.topology
            .boundary_edge_bvh
            .query_aabb(aabb)
            .into_iter()
            .map(|index| index as usize)
            .collect()
    }

    pub fn node_position(&self, id: NodeId) -> Option<Vec3> {
        if let Some(index) = self.topology.node_indices.get(&id) {
            return self.nodes.get(*index).map(|node| node.position);
        }

        self.nodes
            .iter()
            .find(|node| node.id == id)
            .map(|node| node.position)
    }

    pub fn node_positions(&self, ids: &[NodeId]) -> Option<Vec<Vec3>> {
        ids.iter()
            .map(|id| self.node_position(*id))
            .collect::<Option<Vec<_>>>()
    }

    /// Adds an imported node without rounding its coordinates for export.
    /// Returns false if the position cannot also be represented in the viewport.
    /// Rebuild the topology cache after adding nodes.
    pub fn push_precise_node(&mut self, id: NodeId, position: DVec3) -> bool {
        let display = position.as_vec3();
        if !display.is_finite() {
            return false;
        }
        self.nodes.push(FemNode::new(id, display));
        Arc::make_mut(&mut self.precise_node_positions).insert(id, position);
        true
    }

    /// Returns the position for export for a node belonging to this mesh.
    pub fn precise_node_position(&self, node: &FemNode) -> DVec3 {
        Self::effective_node_position(node, &self.precise_node_positions)
    }

    fn effective_node_position(node: &FemNode, positions: &HashMap<NodeId, DVec3>) -> DVec3 {
        let display = node.position.as_dvec3();
        match positions.get(&node.id) {
            // A direct edit to the public position supersedes the saved coordinate
            // on each changed axis.
            Some(&source) => DVec3::select(node.position.cmpeq(source.as_vec3()), source, display),
            None => display,
        }
    }

    fn centroid(&self, position: impl Fn(&FemNode) -> DVec3) -> Option<DVec3> {
        (!self.nodes.is_empty()).then(|| {
            self.nodes.iter().map(position).sum::<DVec3>() / self.nodes.len() as f64
        })
    }

    fn transform_node_positions(&mut self, transform: impl Fn(DVec3) -> DVec3) {
        let positions = Arc::make_mut(&mut self.precise_node_positions);
        let preserve_precision = !positions.is_empty();
        for node in &mut self.nodes {
            let position = transform(Self::effective_node_position(node, positions));
            node.position = position.as_vec3();
            if preserve_precision {
                positions.insert(node.id, position);
            }
        }
        self.rebuild_topology_cache();
    }

    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let mut iter = self.nodes.iter();
        let first = iter.next()?.position;
        let mut min = first;
        let mut max = first;

        for node in iter {
            min = min.min(node.position);
            max = max.max(node.position);
        }

        Some((min, max))
    }

    pub fn derived_edges(&self) -> Vec<FemEdge> {
        derive_edges(&self.elements)
    }

    pub fn derived_faces(&self) -> Vec<FemFace> {
        derive_faces(&self.elements)
    }

    pub fn boundary_faces(&self) -> Vec<FemFace> {
        derive_boundary_faces(&self.elements, |_| None).faces
    }

    pub fn boundary_edges(&self) -> Vec<FemEdge> {
        derive_boundary_edges(&self.elements)
    }

    pub fn surface_refs_from_targets(&self, targets: &[FemEntityId]) -> Vec<ElementFaceRef> {
        let mut refs = BTreeSet::new();

        for target in targets {
            match *target {
                FemEntityId::Face(id) => {
                    let faces = self.cached_boundary_faces();
                    if let Some(surface) = faces
                        .get(id.0 as usize)
                        .filter(|face| face.id == id)
                        .or_else(|| faces.iter().find(|face| face.id == id))
                        .and_then(FemFace::element_face_ref)
                    {
                        refs.insert(surface);
                    }
                }
                FemEntityId::Element(id) => {
                    for surface in self
                        .cached_boundary_faces()
                        .iter()
                        .filter(|face| face.element == Some(id))
                        .filter_map(FemFace::element_face_ref)
                    {
                        refs.insert(surface);
                    }
                }
                FemEntityId::Node(_) | FemEntityId::Edge(_) => {}
            }
        }

        refs.into_iter().collect()
    }

    /// Converts a [`FemNodeSet`] into the corresponding [`FemEntityId`]s,
    /// for highlighting/selecting the set in the UI.
    pub fn node_set_targets(&self, set: &FemNodeSet) -> Vec<FemEntityId> {
        set.nodes.iter().map(|&id| FemEntityId::Node(id)).collect()
    }

    /// Converts a [`FemElementSet`] into the corresponding [`FemEntityId`]s.
    pub fn element_set_targets(&self, set: &FemElementSet) -> Vec<FemEntityId> {
        set.elements
            .iter()
            .map(|&id| FemEntityId::Element(id))
            .collect()
    }

    /// Converts a [`FemSurfaceSet`] into the corresponding boundary
    /// [`FemEntityId::Face`]s.
    ///
    /// A surface set stores `ElementFaceRef`s (element id + local face
    /// index), which is the canonical, solver-portable representation, but
    /// the UI/selection layer works in terms of boundary [`FaceId`]s. This
    /// resolves each `ElementFaceRef` back to the matching cached boundary
    /// face. Surfaces with no matching boundary face (e.g. an internal face
    /// accidentally added to the set) are silently skipped.
    pub fn surface_set_targets(&self, set: &FemSurfaceSet) -> Vec<FemEntityId> {
        self.surface_targets(&set.surfaces)
    }

    /// Resolves canonical element faces to the current mesh's boundary face IDs.
    pub fn surface_targets(&self, surfaces: &[ElementFaceRef]) -> Vec<FemEntityId> {
        let surfaces: std::collections::HashSet<_> = surfaces.iter().copied().collect();

        self.cached_boundary_faces()
            .iter()
            .filter_map(|face| {
                let face_ref = face.element_face_ref()?;
                surfaces
                    .contains(&face_ref)
                    .then_some(FemEntityId::Face(face.id))
            })
            .collect()
    }

    pub fn push_surface_set_from_targets(
        &mut self,
        name: impl Into<String>,
        targets: &[FemEntityId],
    ) -> usize {
        let surfaces = self.surface_refs_from_targets(targets);
        let count = surfaces.len();

        if count > 0 {
            self.surface_sets.push(FemSurfaceSet {
                name: name.into(),
                surfaces,
            });
        }

        count
    }
}

#[derive(Debug, Clone, Default)]
pub struct TopologyCache {
    pub node_indices: BTreeMap<NodeId, usize>,

    pub edges: Vec<FemEdge>,

    pub faces: Vec<FemFace>,

    pub boundary_faces: Vec<FemFace>,

    boundary_face_owners: Vec<usize>,

    covered_boundary_faces: Vec<bool>,

    pub boundary_edges: Vec<FemEdge>,

    /// Boundary edges classified as free boundaries or geometric creases.
    pub feature_edge_ids: Vec<EdgeId>,

    /// World-space AABB of each entry in `boundary_faces`, in the same
    /// order.
    pub boundary_face_bounds: Vec<Aabb>,

    /// BVH over `boundary_face_bounds`, accelerating ray (picking), box
    /// (box-select/clipping), and radius (contact candidate search) queries
    /// against the boundary surface.
    pub boundary_face_bvh: Bvh,

    /// Built on first Coplanar or Smooth query and discarded on topology rebuild.
    pub(crate) surface_growth: OnceLock<Arc<crate::planar::SurfaceGrowthTopology>>,

    /// Degenerate (point) AABB of each mesh node, in the same order as the
    /// `nodes` slice passed to [`TopologyCache::build`].
    pub node_bounds: Vec<Aabb>,

    /// BVH over `node_bounds`, accelerating node picking via
    /// [`Bvh::query_ray_with_radius`].
    pub node_bvh: Bvh,

    /// World-space AABB of each entry in `boundary_edges`, in the same
    /// order.
    pub boundary_edge_bounds: Vec<Aabb>,

    /// BVH over `boundary_edge_bounds`, accelerating edge picking via
    /// [`Bvh::query_ray_with_radius`].
    pub boundary_edge_bvh: Bvh,

    line_element_segments: Vec<(ElementId, [Vec3; 2])>,
    line_element_bvh: Bvh,
}

/// World-space positions of the nodes referenced by `ids`, looked up via
/// `node_indices`. Nodes that can't be resolved are silently skipped, so the
/// result may be shorter than `ids`.
fn resolve_node_positions(
    node_indices: &BTreeMap<NodeId, usize>,
    nodes: &[FemNode],
    ids: &[NodeId],
) -> Vec<Vec3> {
    ids.iter()
        .filter_map(|id| node_indices.get(id))
        .filter_map(|&index| nodes.get(index))
        .map(|node| node.position)
        .collect()
}

impl TopologyCache {
    pub fn build(nodes: &[FemNode], elements: &[FemElement]) -> Self {
        Self::build_cancellable(nodes, elements, &|| false).unwrap()
    }

    /// Discard incomplete indices when the input is superseded.
    pub fn build_cancellable(
        nodes: &[FemNode],
        elements: &[FemElement],
        cancelled: &dyn Fn() -> bool,
    ) -> Option<Self> {
        let node_indices: BTreeMap<NodeId, usize> = nodes
            .iter()
            .enumerate()
            .map(|(index, node)| (node.id, index))
            .collect();

        let node_position = |id| node_indices.get(&id).map(|&index| nodes[index].position);
        if cancelled() {
            return None;
        }
        let edges = derive_edges(elements);
        if cancelled() {
            return None;
        }
        let BoundaryFaces {
            faces: boundary_faces,
            owners: boundary_face_owners,
            covered: covered_boundary_faces,
        } = derive_boundary_faces(elements, node_position);
        if cancelled() {
            return None;
        }
        let boundary_edges = derive_boundary_edges_from_faces(&edges, &boundary_faces);
        let display_faces = boundary_faces
            .iter()
            .zip(&covered_boundary_faces)
            .filter_map(|(face, &covered)| (!covered).then_some(face));
        let feature_edge_ids = crate::connected::derive_feature_edge_ids(
            nodes,
            &node_indices,
            display_faces,
            &boundary_edges,
            crate::connected::DEFAULT_FEATURE_EDGE_ANGLE_DEG,
        );

        let boundary_face_bounds: Vec<Aabb> = boundary_faces
            .iter()
            .map(|face| {
                let points = resolve_node_positions(&node_indices, nodes, &face.nodes);

                Aabb::from_points(&points).unwrap_or_else(|| Aabb::from_point(Vec3::ZERO))
            })
            .collect();

        if cancelled() {
            return None;
        }
        let boundary_face_bvh = Bvh::build(&boundary_face_bounds);

        let node_bounds: Vec<Aabb> = nodes
            .iter()
            .map(|node| Aabb::from_point(node.position))
            .collect();

        if cancelled() {
            return None;
        }
        let node_bvh = Bvh::build(&node_bounds);

        let boundary_edge_bounds: Vec<Aabb> = boundary_edges
            .iter()
            .map(|edge| {
                let points = resolve_node_positions(&node_indices, nodes, &edge.nodes);

                Aabb::from_points(&points).unwrap_or_else(|| Aabb::from_point(Vec3::ZERO))
            })
            .collect();

        if cancelled() {
            return None;
        }
        let boundary_edge_bvh = Bvh::build(&boundary_edge_bounds);
        let mut line_element_segments = Vec::new();
        let mut line_element_bounds = Vec::new();
        for element in elements
            .iter()
            .filter(|element| element.element_type.is_beam())
        {
            for [a, b] in element.edge_node_ids() {
                let (Some(start), Some(end)) = (node_position(a), node_position(b)) else {
                    continue;
                };
                let points = [start, end];
                if let Some(bounds) = Aabb::from_points(&points) {
                    line_element_segments.push((element.id, points));
                    line_element_bounds.push(bounds);
                }
            }
        }
        let line_element_bvh = Bvh::build(&line_element_bounds);

        if cancelled() {
            return None;
        }
        Some(Self {
            node_indices,
            edges,
            faces: derive_faces(elements),
            boundary_faces,
            boundary_face_owners,
            covered_boundary_faces,
            boundary_edges,
            feature_edge_ids,
            boundary_face_bounds,
            boundary_face_bvh,
            surface_growth: OnceLock::new(),
            node_bounds,
            node_bvh,
            boundary_edge_bounds,
            boundary_edge_bvh,
            line_element_segments,
            line_element_bvh,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FemNode {
    pub id: NodeId,

    pub position: Vec3,
}

impl FemNode {
    pub const fn new(id: NodeId, position: Vec3) -> Self {
        Self { id, position }
    }

    pub fn from_xyz(id: NodeId, x: f32, y: f32, z: f32) -> Self {
        Self {
            id,
            position: Vec3::new(x, y, z),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FemEdge {
    pub id: EdgeId,

    pub nodes: [NodeId; 2],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FemFace {
    pub id: FaceId,

    pub nodes: Vec<NodeId>,

    pub element: Option<ElementId>,

    pub local_face: Option<LocalFaceId>,
}

impl FemFace {
    pub fn element_face_ref(&self) -> Option<ElementFaceRef> {
        let Some(element) = self.element else {
            return None;
        };
        let Some(local_face) = self.local_face else {
            return None;
        };

        Some(ElementFaceRef::new(element, local_face))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FemElement {
    pub id: ElementId,

    pub element_type: ElementType,

    pub nodes: Vec<NodeId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FemNodeSet {
    pub name: String,

    pub nodes: Vec<NodeId>,
}

impl FemNodeSet {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            nodes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FemElementSet {
    pub name: String,

    pub elements: Vec<ElementId>,
}

impl FemElementSet {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            elements: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FemSurfaceSet {
    pub name: String,

    pub surfaces: Vec<ElementFaceRef>,
}

impl FemSurfaceSet {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            surfaces: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ElementFaceRef {
    pub element: ElementId,

    pub local_face: LocalFaceId,
}

impl ElementFaceRef {
    pub const fn new(element: ElementId, local_face: LocalFaceId) -> Self {
        Self {
            element,
            local_face,
        }
    }
}

impl FemElement {
    pub fn new(id: ElementId, element_type: ElementType, nodes: Vec<NodeId>) -> Self {
        Self {
            id,
            element_type,
            nodes,
        }
    }

    pub fn new_hex8(id: ElementId, nodes: [NodeId; 8]) -> Self {
        Self {
            id,
            element_type: ElementType::Hex8,
            nodes: nodes.to_vec(),
        }
    }

    pub fn edge_node_ids(&self) -> Vec<[NodeId; 2]> {
        match &self.element_type {
            ElementType::Rod2
            | ElementType::Truss2
            | ElementType::Connector2
            | ElementType::Beam611
            | ElementType::Beam641 => self.corner_edges(&[(0, 1)]),
            ElementType::Rod3 => self.corner_edges(&[(0, 2), (2, 1)]),
            ElementType::Tri3
            | ElementType::Tri6
            | ElementType::ShellTri3
            | ElementType::ShellTri6
            | ElementType::ShellTri3Mixed => self.corner_edges(&[(0, 1), (1, 2), (2, 0)]),
            ElementType::Quad4
            | ElementType::Quad8
            | ElementType::ShellQuad4
            | ElementType::ShellQuad9
            | ElementType::ShellQuad4Mixed => self.corner_edges(&[(0, 1), (1, 2), (2, 3), (3, 0)]),
            ElementType::Tet4 | ElementType::FluidTet4 | ElementType::Tet10 => {
                self.corner_edges(&[(0, 1), (1, 2), (2, 0), (0, 3), (1, 3), (2, 3)])
            }
            ElementType::Prism6 | ElementType::Prism15 => self.corner_edges(&[
                (0, 1),
                (1, 2),
                (2, 0),
                (3, 4),
                (4, 5),
                (5, 3),
                (0, 3),
                (1, 4),
                (2, 5),
            ]),
            ElementType::Hex8 | ElementType::Hex20 => {
                if self.nodes.len() < 8 {
                    return Vec::new();
                }

                const EDGES: [(usize, usize); 12] = [
                    (0, 1),
                    (1, 2),
                    (2, 3),
                    (3, 0),
                    (4, 5),
                    (5, 6),
                    (6, 7),
                    (7, 4),
                    (0, 4),
                    (1, 5),
                    (2, 6),
                    (3, 7),
                ];

                EDGES
                    .iter()
                    .map(|(a, b)| [self.nodes[*a], self.nodes[*b]])
                    .collect()
            }
            ElementType::InterfaceQuad4 => self.corner_edges(&[
                (0, 1),
                (1, 2),
                (2, 3),
                (3, 0),
                (4, 5),
                (5, 6),
                (6, 7),
                (7, 4),
                (0, 4),
                (1, 5),
                (2, 6),
                (3, 7),
            ]),
            ElementType::InterfaceQuad8 => self.corner_edges(&[
                (0, 1),
                (1, 2),
                (2, 3),
                (3, 0),
                (8, 9),
                (9, 10),
                (10, 11),
                (11, 8),
                (0, 8),
                (1, 9),
                (2, 10),
                (3, 11),
            ]),
            ElementType::Unsupported(_) => Vec::new(),
        }
    }

    pub fn face_node_ids(&self) -> Vec<Vec<NodeId>> {
        match &self.element_type {
            ElementType::Rod2
            | ElementType::Rod3
            | ElementType::Truss2
            | ElementType::Connector2
            | ElementType::Beam611
            | ElementType::Beam641 => Vec::new(),
            ElementType::Tri3
            | ElementType::Tri6
            | ElementType::ShellTri3
            | ElementType::ShellTri6
            | ElementType::ShellTri3Mixed => self.corner_faces(&[&[0, 1, 2]]),
            ElementType::Quad4
            | ElementType::Quad8
            | ElementType::ShellQuad4
            | ElementType::ShellQuad9
            | ElementType::ShellQuad4Mixed => self.corner_faces(&[&[0, 1, 2, 3]]),
            ElementType::Tet4 | ElementType::FluidTet4 | ElementType::Tet10 => {
                self.corner_faces(&[&[0, 2, 1], &[0, 1, 3], &[1, 2, 3], &[2, 0, 3]])
            }
            ElementType::Prism6 | ElementType::Prism15 => self.corner_faces(&[
                &[0, 2, 1],
                &[3, 4, 5],
                &[0, 1, 4, 3],
                &[1, 2, 5, 4],
                &[2, 0, 3, 5],
            ]),
            ElementType::Hex8 | ElementType::Hex20 => {
                if self.nodes.len() < 8 {
                    return Vec::new();
                }

                const FACES: [[usize; 4]; 6] = [
                    [0, 3, 2, 1],
                    [4, 5, 6, 7],
                    [0, 1, 5, 4],
                    [1, 2, 6, 5],
                    [2, 3, 7, 6],
                    [3, 0, 4, 7],
                ];

                FACES
                    .iter()
                    .map(|face| face.iter().map(|index| self.nodes[*index]).collect())
                    .collect()
            }
            ElementType::InterfaceQuad4 => self.corner_faces(&[
                &[0, 3, 2, 1],
                &[4, 5, 6, 7],
                &[0, 1, 5, 4],
                &[1, 2, 6, 5],
                &[2, 3, 7, 6],
                &[3, 0, 4, 7],
            ]),
            ElementType::InterfaceQuad8 => self.corner_faces(&[
                &[0, 3, 2, 1],
                &[8, 9, 10, 11],
                &[0, 1, 9, 8],
                &[1, 2, 10, 9],
                &[2, 3, 11, 10],
                &[3, 0, 8, 11],
            ]),
            ElementType::Unsupported(_) => Vec::new(),
        }
    }

    // HECMW local-face ordering, with zero-based connectivity indices.
    fn additional_face_node_indices(&self, face: LocalFaceId) -> &'static [usize] {
        let nodes: &[&[usize]] = match &self.element_type {
            ElementType::Tri6 | ElementType::ShellTri6 => &[&[3, 4, 5]],
            ElementType::Quad8 => &[&[4, 5, 6, 7]],
            ElementType::ShellQuad9 => &[&[4, 5, 6, 7, 8]],
            ElementType::Tet10 => &[&[4, 5, 6], &[8, 7, 6], &[9, 8, 4], &[7, 9, 5]],
            ElementType::Prism15 => &[
                &[6, 7, 8],
                &[9, 10, 11],
                &[8, 13, 11, 12],
                &[6, 14, 9, 13],
                &[7, 12, 10, 14],
            ],
            ElementType::Hex20 => &[
                &[8, 9, 10, 11],
                &[12, 13, 14, 15],
                &[8, 17, 12, 16],
                &[9, 18, 13, 17],
                &[10, 19, 14, 18],
                &[11, 16, 15, 19],
            ],
            ElementType::InterfaceQuad8 => &[
                &[4, 5, 6, 7],
                &[12, 13, 14, 15],
                &[4, 12],
                &[5, 13],
                &[6, 14],
                &[7, 15],
            ],
            _ => return &[],
        };
        face.0
            .checked_sub(1)
            .and_then(|index| nodes.get(index as usize))
            .copied()
            .unwrap_or_default()
    }

    fn corner_edges(&self, edge_indices: &[(usize, usize)]) -> Vec<[NodeId; 2]> {
        edge_indices
            .iter()
            .filter_map(|(a, b)| Some([*self.nodes.get(*a)?, *self.nodes.get(*b)?]))
            .collect()
    }

    fn corner_faces(&self, face_indices: &[&[usize]]) -> Vec<Vec<NodeId>> {
        face_indices
            .iter()
            .filter_map(|indices| {
                indices
                    .iter()
                    .map(|index| self.nodes.get(*index).copied())
                    .collect::<Option<Vec<_>>>()
            })
            .collect()
    }
}

impl FemModel {
    pub fn single_mesh(name: impl Into<String>, mesh: FemMesh) -> Self {
        let mut mesh = mesh;
        mesh.rebuild_topology_cache();
        let part = Part::from_mesh(name, 0, &mesh);

        Self {
            parts: vec![part],
            meshes: vec![mesh],
            contacts: Vec::new(),
        }
    }

    /// Adds `mesh` as a new [`Part`] alongside the model's existing meshes,
    /// rather than replacing them.
    ///
    /// This is the "assembly" counterpart to [`FemModel::single_mesh`]: it
    /// supports building up a mixed-dimensional assembly (e.g. a shell body
    /// plus a separately meshed bracket) by importing files one at a time,
    /// per CLAUDE.md's "solid-shell-beam hybrid assembly" goal. Returns the
    /// new mesh's index into [`FemModel::meshes`].
    pub fn add_mesh(&mut self, name: impl Into<String>, mesh: FemMesh) -> usize {
        let mut mesh = mesh;
        mesh.rebuild_topology_cache();
        let mesh_index = self.meshes.len();

        self.parts.push(Part::from_mesh(name, mesh_index, &mesh));
        self.meshes.push(mesh);

        mesh_index
    }

    /// Returns the current arithmetic centre of a part's nodes.
    pub fn part_centroid(&self, part_index: usize) -> Option<Vec3> {
        let mesh_index = self.parts.get(part_index)?.mesh_index;
        self.meshes
            .get(mesh_index)?
            .centroid(|node| node.position.as_dvec3())
            .map(DVec3::as_vec3)
    }

    /// Returns the current axis-aligned bounds of one assembly part.
    pub fn part_bounds(&self, part_index: usize) -> Option<(Vec3, Vec3)> {
        let mesh_index = self.parts.get(part_index)?.mesh_index;
        self.meshes.get(mesh_index)?.bounds()
    }

    /// Rotation from the mesh's imported pose into its current assembly pose.
    pub fn mesh_rotation(&self, mesh_index: usize) -> DQuat {
        self.parts
            .iter()
            .find(|part| part.mesh_index == mesh_index)
            .map_or(DQuat::IDENTITY, |part| part.rotation)
    }

    /// Translates one part by mutating its live node coordinates.
    ///
    /// Keeping transformed coordinates in the mesh itself ensures every
    /// downstream consumer (visualization, picking, contact detection, and
    /// HECMW export) observes exactly the same assembly pose.
    pub fn translate_part(&mut self, part_index: usize, delta: Vec3) -> bool {
        if !delta.is_finite() {
            return false;
        }

        let Some(mesh_index) = self.parts.get(part_index).map(|part| part.mesh_index) else {
            return false;
        };
        let Some(mesh) = self.meshes.get_mut(mesh_index) else {
            return false;
        };

        let delta = delta.as_dvec3();
        mesh.transform_node_positions(|position| position + delta);
        true
    }

    /// Rotates one part around its current node centroid.
    pub fn rotate_part_about_centroid(&mut self, part_index: usize, rotation: Quat) -> bool {
        if !rotation.is_finite() || rotation.length_squared() <= f32::EPSILON {
            return false;
        }

        let Some(part) = self.parts.get_mut(part_index) else {
            return false;
        };
        let Some(mesh) = self.meshes.get_mut(part.mesh_index) else {
            return false;
        };
        let Some(centroid) = mesh.centroid(|node| mesh.precise_node_position(node)) else {
            return false;
        };
        let rotation = rotation.as_dquat().normalize();
        mesh.transform_node_positions(|position| centroid + rotation * (position - centroid));
        part.rotation = (rotation * part.rotation).normalize();
        true
    }

    /// Restores one part to the coordinates it had when imported.
    pub fn reset_part_pose(&mut self, part_index: usize) -> bool {
        let Some(part) = self.parts.get_mut(part_index) else {
            return false;
        };
        let Some(mesh) = self.meshes.get_mut(part.mesh_index) else {
            return false;
        };
        if mesh.nodes.len() != part.original_node_positions.len() {
            return false;
        }

        for (node, original) in mesh
            .nodes
            .iter_mut()
            .zip(part.original_node_positions.iter().copied())
        {
            node.position = original;
        }
        mesh.precise_node_positions = Arc::clone(&part.original_precise_node_positions);
        part.rotation = DQuat::IDENTITY;
        mesh.rebuild_topology_cache();
        true
    }

    pub fn demo_hex8() -> Self {
        Self::single_mesh("Demo Hex8", FemMesh::demo_hex8())
    }

    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let mut bounds = self.meshes.iter().filter_map(FemMesh::bounds);
        let (mut min, mut max) = bounds.next()?;

        for (mesh_min, mesh_max) in bounds {
            min = min.min(mesh_min);
            max = max.max(mesh_max);
        }

        Some((min, max))
    }

    pub fn create_surface_set_from_targets(
        &mut self,
        name: impl Into<String>,
        targets: &[FemEntityRef],
    ) -> usize {
        let name = name.into();

        self.meshes
            .iter_mut()
            .enumerate()
            .map(|(mesh_index, mesh)| {
                let local_targets: Vec<FemEntityId> = targets
                    .iter()
                    .filter(|target| target.mesh_index == mesh_index)
                    .map(|target| target.entity)
                    .collect();

                mesh.push_surface_set_from_targets(name.clone(), &local_targets)
            })
            .sum()
    }

    pub fn surface_set_refs(&self) -> Vec<SurfaceSetRef> {
        self.meshes
            .iter()
            .enumerate()
            .flat_map(|(mesh_index, mesh)| {
                (0..mesh.surface_sets.len())
                    .map(move |surface_set_index| SurfaceSetRef::new(mesh_index, surface_set_index))
            })
            .collect()
    }

    pub fn surface_set_name(&self, surface_set_ref: SurfaceSetRef) -> Option<&str> {
        self.meshes
            .get(surface_set_ref.mesh_index)?
            .surface_sets
            .get(surface_set_ref.surface_set_index)
            .map(|surface_set| surface_set.name.as_str())
    }

    pub fn node_set_name(&self, node_set_ref: NodeSetRef) -> Option<&str> {
        self.meshes
            .get(node_set_ref.mesh_index)?
            .node_sets
            .get(node_set_ref.node_set_index)
            .map(|node_set| node_set.name.as_str())
    }

    pub fn contact_slave_name(&self, slave: ContactSlaveRef) -> Option<&str> {
        match slave {
            ContactSlaveRef::Nodes(reference) => self.node_set_name(reference),
            ContactSlaveRef::Surface(reference) => self.surface_set_name(reference),
        }
    }

    pub fn create_contact_pair_from_recent_surface_sets(
        &mut self,
        name: impl Into<String>,
        contact_type: ContactType,
    ) -> Option<usize> {
        let surface_sets = self.surface_set_refs();

        if surface_sets.len() < 2 {
            return None;
        }

        let master = surface_sets[surface_sets.len() - 2];
        let slave = surface_sets[surface_sets.len() - 1];
        self.contacts
            .push(ContactPair::new(name, master, slave, contact_type));

        Some(self.contacts.len() - 1)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ElementType {
    /// HECMW 111: two-node thermal line element.
    Rod2,

    /// HECMW 112: three-node line element (retained for visualization even
    /// though current FrontISTR analysis does not support it).
    Rod3,

    /// HECMW 231: three-node plane continuum element.
    Tri3,
    /// HECMW 232: six-node plane continuum element.
    Tri6,
    /// HECMW 241: four-node plane continuum element.
    Quad4,
    /// HECMW 242: eight-node plane continuum element.
    Quad8,

    /// HECMW 301: two-node structural truss element.
    Truss2,

    Tet4,
    /// HECMW 3414: four-node tetrahedron for incompressible flow.
    FluidTet4,
    Tet10,
    Prism6,
    Prism15,
    Hex8,
    Hex20,

    /// HECMW 511: two-node spring/damper connector.
    Connector2,

    /// HECMW 541: two four-node faces forming a thermal interface.
    InterfaceQuad4,

    /// HECMW 542: two eight-node faces. Retained for visualization even
    /// though current FrontISTR analysis does not support it.
    InterfaceQuad8,

    /// HECMW 611: two-node, six-DOF Bernoulli-Euler beam.
    Beam611,

    /// HECMW 641: two translational plus two rotational nodes for use in a
    /// three-DOF mixed solid/beam model.
    Beam641,

    /// HECMW 731: three-node MITC3 shell.
    ShellTri3,

    /// HECMW 732: six-node triangular shell retained for visualization.
    ShellTri6,

    /// HECMW 741: four-node MITC4 shell.
    ShellQuad4,

    /// HECMW 743: nine-node MITC9 shell.
    ShellQuad9,

    /// HECMW 761: three translational plus three rotational nodes.
    ShellTri3Mixed,

    /// HECMW 781: four translational plus four rotational nodes.
    ShellQuad4Mixed,

    Unsupported(String),
}

impl ElementType {
    /// Number of connectivity entries required by the HECMW element type.
    pub const fn node_count(&self) -> Option<usize> {
        match self {
            Self::Rod2 | Self::Truss2 | Self::Connector2 | Self::Beam611 => Some(2),
            Self::Rod3 | Self::Tri3 | Self::ShellTri3 => Some(3),
            Self::Quad4 | Self::Tet4 | Self::FluidTet4 | Self::Beam641 | Self::ShellQuad4 => Some(4),
            Self::Tri6 | Self::Prism6 | Self::ShellTri6 | Self::ShellTri3Mixed => Some(6),
            Self::Quad8 | Self::Hex8 | Self::InterfaceQuad4 | Self::ShellQuad4Mixed => Some(8),
            Self::ShellQuad9 => Some(9),
            Self::Tet10 => Some(10),
            Self::Prism15 => Some(15),
            Self::InterfaceQuad8 => Some(16),
            Self::Hex20 => Some(20),
            Self::Unsupported(_) => None,
        }
    }

    /// Number of geometric corner nodes used to display a surface element.
    pub const fn surface_corner_count(&self) -> Option<usize> {
        match self {
            Self::Tri3 | Self::Tri6 | Self::ShellTri3 | Self::ShellTri6 | Self::ShellTri3Mixed => {
                Some(3)
            }
            Self::Quad4
            | Self::Quad8
            | Self::ShellQuad4
            | Self::ShellQuad9
            | Self::ShellQuad4Mixed => Some(4),
            _ => None,
        }
    }

    /// `true` for line, truss, connector, and beam elements rendered along
    /// their geometric axis.
    pub const fn is_beam(&self) -> bool {
        matches!(
            self,
            Self::Rod2
                | Self::Rod3
                | Self::Truss2
                | Self::Connector2
                | Self::Beam611
                | Self::Beam641
        )
    }

    /// `true` for plane-continuum and shell elements rendered as surfaces.
    pub const fn is_shell(&self) -> bool {
        matches!(
            self,
            Self::Tri3
                | Self::Tri6
                | Self::Quad4
                | Self::Quad8
                | Self::ShellTri3
                | Self::ShellTri6
                | Self::ShellQuad4
                | Self::ShellQuad9
                | Self::ShellTri3Mixed
                | Self::ShellQuad4Mixed
        )
    }

    /// `true` for 3-D solid elements (tets, hexes, prisms/wedges).
    pub const fn is_solid(&self) -> bool {
        matches!(
            self,
            Self::Tet4
                | Self::FluidTet4
                | Self::Tet10
                | Self::Prism6
                | Self::Prism15
                | Self::Hex8
                | Self::Hex20
        )
    }

    pub const fn is_interface(&self) -> bool {
        matches!(self, Self::InterfaceQuad4 | Self::InterfaceQuad8)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
#[derive(bytemuck::TransparentWrapper)]
pub struct NodeId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EdgeId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FaceId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ElementId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalFaceId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FemEntityId {
    Node(NodeId),

    Edge(EdgeId),

    Face(FaceId),

    Element(ElementId),
}

impl FemEntityId {
    pub const fn level(self) -> SelectionLevel {
        match self {
            Self::Node(_) => SelectionLevel::Node,
            Self::Edge(_) => SelectionLevel::Edge,
            Self::Face(_) => SelectionLevel::Face,
            Self::Element(_) => SelectionLevel::Element,
        }
    }
}

/// A topology entity scoped to one mesh in a multi-part [`FemModel`].
///
/// Node, edge, face, and element IDs are only unique inside their owning
/// mesh. Selection and hover state must therefore carry `mesh_index` with
/// the local ID; otherwise importing two meshes whose IDs both start at 1
/// makes a click on one part highlight or edit the other part as well.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FemEntityRef {
    pub mesh_index: usize,

    pub entity: FemEntityId,
}

impl FemEntityRef {
    pub const fn new(mesh_index: usize, entity: FemEntityId) -> Self {
        Self { mesh_index, entity }
    }

    pub const fn node(mesh_index: usize, id: NodeId) -> Self {
        Self::new(mesh_index, FemEntityId::Node(id))
    }

    pub const fn edge(mesh_index: usize, id: EdgeId) -> Self {
        Self::new(mesh_index, FemEntityId::Edge(id))
    }

    pub const fn face(mesh_index: usize, id: FaceId) -> Self {
        Self::new(mesh_index, FemEntityId::Face(id))
    }

    pub const fn element(mesh_index: usize, id: ElementId) -> Self {
        Self::new(mesh_index, FemEntityId::Element(id))
    }

    pub const fn level(self) -> SelectionLevel {
        self.entity.level()
    }
}

/// Complete result of resolving one pointer position against FEM topology.
///
/// `target` is the entity selected at the active filter level. For a ray hit
/// on a boundary surface, `surface_face` and `element` preserve the complete
/// hit context even when `target` is an Element. This allows later gestures
/// (surface grow, double-click, selection cycling) to reinterpret the same
/// hit without repeating the pick or guessing an arbitrary element face.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectionHit {
    pub target: FemEntityRef,

    pub surface_face: Option<FaceId>,

    pub element: Option<ElementId>,

    pub world_position: Vec3,

    /// Distance from the picking ray origin, used to order stacked hits.
    pub depth: f32,
}

impl SelectionHit {
    pub const fn new(target: FemEntityRef, world_position: Vec3, depth: f32) -> Self {
        Self {
            target,
            surface_face: None,
            element: None,
            world_position,
            depth,
        }
    }

    pub const fn with_surface(mut self, face: FaceId, element: Option<ElementId>) -> Self {
        self.surface_face = Some(face);
        self.element = element;
        self
    }

    pub const fn level(self) -> SelectionLevel {
        self.target.level()
    }
}

fn ordered_pair(a: NodeId, b: NodeId) -> (NodeId, NodeId) {
    if a <= b { (a, b) } else { (b, a) }
}

fn derive_edges(elements: &[FemElement]) -> Vec<FemEdge> {
    let mut seen = BTreeSet::new();
    let mut edges = Vec::new();

    for element in elements {
        for nodes in element.edge_node_ids() {
            let key = ordered_pair(nodes[0], nodes[1]);

            if seen.insert(key) {
                edges.push(FemEdge {
                    id: EdgeId(edges.len() as u32),
                    nodes,
                });
            }
        }
    }

    edges
}

fn derive_faces(elements: &[FemElement]) -> Vec<FemFace> {
    let mut seen = BTreeSet::new();
    let mut faces = Vec::new();

    for element in elements {
        for (local_index, nodes) in element.face_node_ids().into_iter().enumerate() {
            let mut key = nodes.clone();
            key.sort();

            if seen.insert(key) {
                faces.push(FemFace {
                    id: FaceId(faces.len() as u32),
                    nodes,
                    element: Some(element.id),
                    local_face: Some(LocalFaceId((local_index + 1) as u32)),
                });
            }
        }
    }

    faces
}

struct BoundaryFaces {
    faces: Vec<FemFace>,
    owners: Vec<usize>,
    covered: Vec<bool>,
}

fn derive_boundary_faces(
    elements: &[FemElement],
    node_position: impl Fn(NodeId) -> Option<Vec3>,
) -> BoundaryFaces {
    let mut face_counts = BTreeMap::new();

    for (index, element) in elements.iter().enumerate() {
        let is_sheet = element.element_type.is_shell();
        for (local_index, nodes) in element.face_node_ids().into_iter().enumerate() {
            let mut key = nodes.clone();
            key.sort_unstable();

            let (_, count, _) = face_counts.entry((key, is_sheet)).or_insert((
                FemFace {
                    id: FaceId(0),
                    nodes,
                    element: Some(element.id),
                    local_face: Some(LocalFaceId((local_index + 1) as u32)),
                },
                0,
                index,
            ));
            *count += 1;
        }
    }

    let sheet_triangles: BTreeSet<[NodeId; 3]> = face_counts
        .iter()
        .filter_map(|((key, is_sheet), (_, count, _))| {
            if !is_sheet || *count != 1 {
                return None;
            }
            key.as_slice().try_into().ok()
        })
        .collect();

    let mut faces = Vec::new();
    let mut owners = Vec::new();
    let mut covered = Vec::new();
    let mut occurrences = face_counts.into_iter().peekable();
    while let Some(((key, is_sheet), (mut face, count, owner))) = occurrences.next() {
        if count != 1 {
            continue;
        }

        // For the same node set, the sheet bucket immediately follows the body bucket.
        let covered_by_sheet = !is_sheet
            && (occurrences
                .peek()
                .is_some_and(|((next_key, next_is_sheet), (_, next_count, _))| {
                    *next_is_sheet && *next_count == 1 && *next_key == key
                })
                || (!sheet_triangles.is_empty()
                    && quad_covered_by_sheet_triangles(
                        &face.nodes,
                        &sheet_triangles,
                        &node_position,
                    )));
        face.id = FaceId(faces.len() as u32);
        faces.push(face);
        owners.push(owner);
        covered.push(covered_by_sheet);
    }

    BoundaryFaces {
        faces,
        owners,
        covered,
    }
}

fn quad_covered_by_sheet_triangles(
    nodes: &[NodeId],
    sheet_triangles: &BTreeSet<[NodeId; 3]>,
    node_position: impl Fn(NodeId) -> Option<Vec3>,
) -> bool {
    let &[a, b, c, d] = nodes else {
        return false;
    };
    let has_triangle = |mut triangle: [NodeId; 3]| {
        triangle.sort_unstable();
        sheet_triangles.contains(&triangle)
    };

    // The renderer triangulates the quadrilateral as a fan starting at a.
    if has_triangle([a, b, c]) && has_triangle([a, c, d]) {
        return true;
    }

    if !(has_triangle([a, b, d]) && has_triangle([b, c, d])) {
        return false;
    }

    // The other diagonal covers the same surface only on a planar, convex quad.
    let [Some(a), Some(b), Some(c), Some(d)] = [a, b, c, d].map(node_position) else {
        return false;
    };
    let edges = [b - a, c - b, d - c, a - d];
    let Some(normal) = edges[0].cross(edges[1]).try_normalize() else {
        return false;
    };
    let size = edges.iter().map(|edge| edge.length()).fold(0.0, f32::max);
    (d - a).dot(normal).abs() <= size * 1.0e-5
        && (0..4).all(|index| edges[index].cross(edges[(index + 1) % 4]).dot(normal) > 0.0)
}

fn derive_boundary_edges(elements: &[FemElement]) -> Vec<FemEdge> {
    let edges = derive_edges(elements);
    let boundary_faces = derive_boundary_faces(elements, |_| None);

    derive_boundary_edges_from_faces(&edges, &boundary_faces.faces)
}

fn derive_boundary_edges_from_faces(edges: &[FemEdge], faces: &[FemFace]) -> Vec<FemEdge> {
    let mut boundary_node_pairs = BTreeSet::new();

    for face in faces {
        if face.nodes.len() < 2 {
            continue;
        }

        for index in 0..face.nodes.len() {
            let a = face.nodes[index];
            let b = face.nodes[(index + 1) % face.nodes.len()];
            boundary_node_pairs.insert(ordered_pair(a, b));
        }
    }

    edges
        .iter()
        .filter(|edge| boundary_node_pairs.contains(&ordered_pair(edge.nodes[0], edge.nodes[1])))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quadratic_boundary_faces_include_their_complete_connectivity() {
        let cases: &[(ElementType, u32, &[u32])] = &[
            (ElementType::Tet10, 2, &[0, 1, 3, 6, 7, 8]),
            (ElementType::Prism15, 3, &[0, 1, 3, 4, 8, 11, 12, 13]),
            (ElementType::Hex20, 3, &[0, 1, 4, 5, 8, 12, 16, 17]),
            (ElementType::ShellQuad9, 1, &[0, 1, 2, 3, 4, 5, 6, 7, 8]),
            (ElementType::InterfaceQuad8, 3, &[0, 1, 4, 8, 9, 12]),
        ];

        for (kind, side, expected) in cases {
            let ids = (0..kind.node_count().unwrap() as u32)
                .map(NodeId)
                .collect::<Vec<_>>();
            let nodes = ids
                .iter()
                .map(|&id| FemNode::from_xyz(id, id.0 as f32, (id.0 % 3) as f32, 0.0))
                .collect();
            let mesh = FemMesh::new(
                nodes,
                vec![FemElement::new(ElementId(27), kind.clone(), ids)],
            );
            let face = mesh
                .cached_boundary_faces()
                .iter()
                .find(|face| face.local_face == Some(LocalFaceId(*side)))
                .unwrap();
            assert!(face.nodes.len() < expected.len());
            assert_eq!(
                mesh.boundary_face_node_ids(face.id)
                    .collect::<BTreeSet<_>>(),
                expected.iter().copied().map(NodeId).collect(),
                "{kind:?} face {side}",
            );
        }
    }

    #[test]
    fn boundary_edges_preserve_complete_topology_ids() {
        let mesh = FemMesh::demo_hex8();

        for boundary_edge in mesh.cached_boundary_edges() {
            let complete_edge = mesh
                .cached_edges()
                .iter()
                .find(|edge| edge.id == boundary_edge.id)
                .expect("a boundary edge must retain its complete-topology ID");

            assert_eq!(
                ordered_pair(boundary_edge.nodes[0], boundary_edge.nodes[1]),
                ordered_pair(complete_edge.nodes[0], complete_edge.nodes[1])
            );
        }
    }

    #[test]
    fn coincident_shell_and_solid_faces_keep_both_owners() {
        let mut mesh = FemMesh::demo_hex8();
        for index in 4..8 {
            let position = mesh.nodes[index].position;
            mesh.nodes
                .push(FemNode::new(NodeId(index as u32 + 4), position));
        }
        mesh.elements.push(FemElement::new(
            ElementId(1),
            ElementType::ShellQuad4Mixed,
            (4..12).map(NodeId).collect(),
        ));
        mesh.rebuild_topology_cache();

        let boundary = mesh.cached_boundary_faces();
        assert_eq!(boundary.len(), 7);
        assert_eq!(mesh.boundary_faces(), boundary);
        let solid_top = boundary
            .iter()
            .find(|face| {
                face.element == Some(ElementId(0)) && face.local_face == Some(LocalFaceId(2))
            })
            .expect("the solid top remains addressable as an element face");
        let shell = boundary
            .iter()
            .find(|face| face.element == Some(ElementId(1)))
            .expect("the mixed shell keeps its geometric face");
        assert_eq!(shell.nodes, solid_top.nodes);
        assert_eq!(shell.local_face, Some(LocalFaceId(1)));
        assert!(mesh.boundary_face_is_covered(solid_top.id));
        assert!(!mesh.boundary_face_is_covered(shell.id));
        assert_eq!(mesh.display_boundary_faces().count(), 6);
        let surfaces = mesh.surface_refs_from_targets(&[
            FemEntityId::Face(shell.id),
            FemEntityId::Face(solid_top.id),
        ]);
        assert_eq!(
            surfaces,
            [
                ElementFaceRef::new(ElementId(0), LocalFaceId(2)),
                ElementFaceRef::new(ElementId(1), LocalFaceId(1)),
            ]
        );
    }

    #[test]
    fn two_sheet_triangles_cover_only_a_complete_matching_quad() {
        for (triangles, warped, expected_covered) in [
            (vec![[4, 5, 6], [4, 6, 7]], false, true),
            (vec![[4, 5, 7], [5, 6, 7]], false, true),
            (vec![[4, 5, 6]], false, false),
            (vec![[4, 5, 7], [5, 6, 7]], true, false),
        ] {
            let mut mesh = FemMesh::demo_hex8();
            if warped {
                mesh.nodes[7].position.z += 0.25;
            }
            for (index, triangle) in triangles.iter().enumerate() {
                mesh.elements.push(FemElement::new(
                    ElementId(index as u32 + 1),
                    ElementType::ShellTri3,
                    triangle.iter().copied().map(NodeId).collect(),
                ));
            }
            mesh.rebuild_topology_cache();

            let solid_top = mesh
                .cached_boundary_faces()
                .iter()
                .find(|face| {
                    face.element_face_ref()
                        == Some(ElementFaceRef::new(ElementId(0), LocalFaceId(2)))
                })
                .expect("the original solid face remains addressable");
            assert_eq!(
                mesh.boundary_face_is_covered(solid_top.id),
                expected_covered
            );
            assert_eq!(mesh.cached_boundary_faces().len(), 6 + triangles.len());
            assert_eq!(
                mesh.display_boundary_faces().count(),
                6 + triangles.len() - usize::from(expected_covered)
            );
        }
    }

    #[test]
    fn mesh_scoped_entity_refs_do_not_collide() {
        assert_ne!(
            FemEntityRef::element(0, ElementId(1)),
            FemEntityRef::element(1, ElementId(1))
        );
    }

    #[test]
    fn surface_creation_only_updates_the_target_mesh() {
        let mut model = FemModel::single_mesh("Part A", FemMesh::demo_hex8());
        model.add_mesh("Part B", FemMesh::demo_hex8());
        let face_id = model.meshes[1].cached_boundary_faces()[0].id;

        let count = model
            .create_surface_set_from_targets("PART_B_SURFACE", &[FemEntityRef::face(1, face_id)]);

        assert_eq!(count, 1);
        assert!(model.meshes[0].surface_sets.is_empty());
        assert_eq!(model.meshes[1].surface_sets.len(), 1);
    }

    #[test]
    fn translating_a_part_only_moves_its_mesh() {
        let mut model = FemModel::single_mesh("Part A", FemMesh::demo_hex8());
        model.add_mesh("Part B", FemMesh::demo_hex8());
        let first_before = model.meshes[0].nodes[0].position;
        let second_before = model.meshes[1].nodes[0].position;

        assert!(model.translate_part(1, Vec3::new(3.0, -2.0, 5.0)));

        assert_eq!(model.meshes[0].nodes[0].position, first_before);
        assert_eq!(
            model.meshes[1].nodes[0].position,
            second_before + Vec3::new(3.0, -2.0, 5.0)
        );
        assert_eq!(
            model.meshes[1].topology.node_bounds[0].min.x,
            second_before.x + 3.0
        );
    }

    #[test]
    fn rotating_a_part_keeps_its_centroid_fixed() {
        let mut model = FemModel::single_mesh("Part", FemMesh::demo_hex8());
        let centroid_before = model.part_centroid(0).unwrap();
        let first_before = model.meshes[0].nodes[0].position;
        let rotation = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);

        assert!(model.rotate_part_about_centroid(0, rotation));

        let centroid_after = model.part_centroid(0).unwrap();
        assert!(centroid_after.distance(centroid_before) < 1.0e-6);
        assert!(
            model.meshes[0].nodes[0]
                .position
                .distance(centroid_before + rotation * (first_before - centroid_before))
                < 1.0e-6
        );
    }

    #[test]
    fn reset_pose_restores_imported_coordinates_without_changing_ids_or_sets() {
        let mut mesh = FemMesh::demo_hex8();
        mesh.node_sets.push(FemNodeSet {
            name: "FIX".to_string(),
            nodes: vec![NodeId(0), NodeId(1)],
        });
        let mut model = FemModel::single_mesh("Part", mesh);
        let positions_before: Vec<_> = model.meshes[0]
            .nodes
            .iter()
            .map(|node| node.position)
            .collect();
        let node_ids: Vec<_> = model.meshes[0].nodes.iter().map(|node| node.id).collect();

        model.translate_part(0, Vec3::splat(7.0));
        model.rotate_part_about_centroid(0, Quat::from_rotation_x(0.37));
        assert!(model.reset_part_pose(0));

        assert_eq!(
            model.meshes[0]
                .nodes
                .iter()
                .map(|node| node.position)
                .collect::<Vec<_>>(),
            positions_before
        );
        assert_eq!(
            model.meshes[0]
                .nodes
                .iter()
                .map(|node| node.id)
                .collect::<Vec<_>>(),
            node_ids
        );
        assert_eq!(
            model.meshes[0].node_sets[0].nodes,
            vec![NodeId(0), NodeId(1)]
        );
    }
}
