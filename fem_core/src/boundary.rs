//! Boundary conditions, loads, materials, and section properties.
//!
//! This is the data side of CLAUDE.md's "人間とsolverの間" (between human
//! and solver) mission applied to analysis setup: a prepost tool isn't
//! useful for real models until it can show what constraints and loads are
//! already defined on a mesh (loaded from a FrontISTR `.cnt` file or
//! similar), even before it can author them from scratch.
//!
//! These types intentionally mirror the FrontISTR/Abaqus `.cnt`/`.inp`
//! keyword vocabulary (`!BOUNDARY`, `!CLOAD`, `!MATERIAL`, `!SECTION`)
//! closely enough that a parser can build them with minimal translation,
//! while staying solver-neutral in the same spirit as the rest of
//! `fem_core`.

use bevy::math::DQuat;
use bevy::prelude::*;

use crate::{ElementFaceRef, ElementId, NodeId};

/// One term of a FrontISTR `!EQUATION` multi-point constraint.
#[derive(Debug, Clone, PartialEq)]
pub struct MpcTerm {
    /// Mesh/part owning `node`; node IDs are scoped to a part until export.
    pub mesh_index: usize,

    pub node: NodeId,

    /// Structural degree of freedom (`1..=6`).
    pub dof: u8,

    pub coefficient: f32,
}

impl MpcTerm {
    pub fn new(mesh_index: usize, node: NodeId, dof: u8, coefficient: f32) -> Self {
        Self {
            mesh_index,
            node,
            dof,
            coefficient,
        }
    }
}

/// A linear multi-point constraint exported through the official HEC-MW
/// mesh keyword `!EQUATION`.
#[derive(Debug, Clone, PartialEq)]
pub struct MpcEquation {
    /// Human-readable identifier retained by bevyistr. HEC-MW equations do
    /// not have names, so this is emitted only as a comment when possible.
    pub name: String,

    pub constant: f32,

    pub terms: Vec<MpcTerm>,

    /// Optional operation-level group. One reviewed rigid spider or one
    /// compact source equation can expand into many explicit HEC-MW
    /// equations; retaining that relationship lets the UI manage the whole
    /// constraint without accidentally deleting only one DOF.
    pub group: Option<String>,
}

impl MpcEquation {
    pub fn new(name: impl Into<String>, constant: f32, terms: Vec<MpcTerm>) -> Self {
        Self {
            name: name.into(),
            constant,
            terms,
            group: None,
        }
    }

    pub fn with_group(mut self, group: impl Into<String>) -> Self {
        self.group = Some(group.into());
        self
    }

    pub fn is_valid(&self) -> bool {
        self.terms.len() >= 2
            && self
                .terms
                .iter()
                .all(|term| (1..=6).contains(&term.dof) && term.coefficient.is_finite())
            && self.constant.is_finite()
    }
}

/// FrontISTR `ROT_CENTER` reference used by `!BOUNDARY` and `!CLOAD`.
///
/// The center is independent from the constrained/loaded target nodes.  A
/// source file may name either one node directly or a node group; keeping the
/// optional group name preserves compact round-trip output, while `node`
/// provides a resolved point for viewport feedback when one is available.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RotationCenter {
    pub mesh_index: usize,
    pub node: Option<NodeId>,
    pub ngrp_name: Option<String>,
}

impl RotationCenter {
    pub fn from_node(mesh_index: usize, node: NodeId) -> Self {
        Self {
            mesh_index,
            node: Some(node),
            ngrp_name: None,
        }
    }

    pub fn from_group(
        mesh_index: usize,
        name: impl Into<String>,
        resolved_node: Option<NodeId>,
    ) -> Self {
        Self {
            mesh_index,
            node: resolved_node,
            ngrp_name: Some(name.into()),
        }
    }
}

// ─── boundary conditions (displacement / rotation constraints) ──────────────

/// A displacement (or rotation) constraint applied to a degree-of-freedom
/// range on a set of nodes — the data behind FrontISTR's `!BOUNDARY` /
/// Abaqus's `*BOUNDARY` keyword.
///
/// `dof_start`/`dof_end` use the standard FEM numbering: `1=Ux, 2=Uy,
/// 3=Uz, 4=Rx, 5=Ry, 6=Rz`. A single-DOF constraint has `dof_start ==
/// dof_end`.
#[derive(Debug, Clone)]
pub struct BoundaryCondition {
    /// FrontISTR GRPID, independent of the target mesh group name.
    pub group_id: u32,
    pub name: String,

    /// Index into [`crate::FemModel::meshes`] the constrained nodes belong to.
    pub mesh_index: usize,

    pub nodes: Vec<NodeId>,

    /// When the source `.cnt` file referenced a node-group name (NGRP) rather
    /// than individual node IDs, this preserves the original name so that
    /// round-trip export can write `GRPNAME, dof_start, dof_end, value`
    /// instead of enumerating every node ID individually.  `None` when the
    /// boundary condition was created directly from a node selection in the UI.
    pub ngrp_name: Option<String>,

    /// Center used by FrontISTR's `ROT_CENTER` rotational-displacement form.
    /// In that form data-line DOFs 1..3 are rotations about global X/Y/Z;
    /// this is distinct from direct shell/beam rotational DOFs 4..6.
    pub rotation_center: Option<RotationCenter>,
    /// Reference to a named amplitude, independent of GRPID.
    pub amplitude: Option<String>,

    pub dof_start: u8,

    pub dof_end: u8,

    /// Prescribed value (commonly `0.0` for a fixed constraint).
    pub value: f32,
}

impl PartialEq for BoundaryCondition {
    fn eq(&self, other: &Self) -> bool {
        use bytemuck::TransparentWrapper;
        let Self {
            group_id, name, mesh_index, nodes, ngrp_name, rotation_center,
            amplitude, dof_start, dof_end, value,
        } = self;
        *group_id == other.group_id
            && name == &other.name
            && *mesh_index == other.mesh_index
            && ngrp_name == &other.ngrp_name
            && rotation_center == &other.rotation_center
            && amplitude == &other.amplitude
            && *dof_start == other.dof_start
            && *dof_end == other.dof_end
            && *value == other.value
            // Compare the ordered IDs as a primitive slice, including in debug
            // builds. No temporary allocation, hashing or pointer identity.
            && NodeId::peel_slice(nodes) == NodeId::peel_slice(&other.nodes)
    }
}

impl BoundaryCondition {
    /// `true` if this constrains a translational DOF (1, 2, or 3) within
    /// its `[dof_start, dof_end]` range.
    pub fn constrains_translation(&self) -> bool {
        self.rotation_center.is_none() && self.dof_start <= 3 && self.dof_end >= 1
    }

    /// `true` if this constrains a rotational DOF (4, 5, or 6) within its
    /// `[dof_start, dof_end]` range — only meaningful for shell/beam nodes.
    pub fn constrains_rotation(&self) -> bool {
        self.rotation_center.is_some() || (self.dof_start <= 6 && self.dof_end >= 4)
    }

    /// Short human-readable summary of the constrained DOF range, e.g.
    /// `"Ux-Uz"`, `"Uy"`, `"Rx-Rz"`.
    pub fn dof_label(&self) -> String {
        const DIRECT_NAMES: [&str; 6] = ["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"];
        const CENTER_NAMES: [&str; 3] = ["Rx", "Ry", "Rz"];
        let names: &[&str] = if self.rotation_center.is_some() {
            &CENTER_NAMES
        } else {
            &DIRECT_NAMES
        };

        let start_label = names
            .get(self.dof_start.saturating_sub(1) as usize)
            .copied()
            .unwrap_or("?");

        if self.dof_start == self.dof_end {
            start_label.to_string()
        } else {
            let end_label = names
                .get(self.dof_end.saturating_sub(1) as usize)
                .copied()
                .unwrap_or("?");

            format!("{start_label}-{end_label}")
        }
    }
}

// ─── loads ───────────────────────────────────────────────────────────────────

/// A concentrated nodal load — FrontISTR's `!CLOAD` / Abaqus's `*CLOAD`.
#[derive(Debug, Clone, PartialEq)]
pub struct NodalLoad {
    /// FrontISTR GRPID, independent of the target mesh group name.
    pub group_id: u32,
    pub name: String,

    pub mesh_index: usize,

    pub node: NodeId,

    /// When the source `.cnt` used a NGRP name for the load application
    /// point, this preserves it for round-trip export (same rationale as
    /// [`BoundaryCondition::ngrp_name`]).
    pub ngrp_name: Option<String>,

    /// Center used by FrontISTR's `ROT_CENTER` torque form. When present,
    /// data-line DOFs 1..3 describe torque components about global X/Y/Z;
    /// without it DOFs 1..3 are ordinary concentrated forces.
    pub rotation_center: Option<RotationCenter>,
    /// Reference to a named amplitude, independent of GRPID.
    pub amplitude: Option<String>,

    /// DOF the load acts on: `1=Fx, 2=Fy, 3=Fz` (4-6 for moments).
    pub dof: u8,

    pub value: f32,
}

impl NodalLoad {
    pub fn dof_label(&self) -> &'static str {
        if self.rotation_center.is_some() {
            match self.dof {
                1 => "Mx",
                2 => "My",
                3 => "Mz",
                _ => "?",
            }
        } else {
            match self.dof {
                1 => "Fx",
                2 => "Fy",
                3 => "Fz",
                4 => "Mx",
                5 => "My",
                6 => "Mz",
                _ => "?",
            }
        }
    }
}

/// A distributed load on element faces — FrontISTR's `!DLOAD` / Abaqus's
/// `*DLOAD`, most commonly surface pressure.
#[derive(Debug, Clone, PartialEq)]
pub struct DistributedLoad {
    /// FrontISTR GRPID, independent of the target mesh group name.
    pub group_id: u32,
    pub name: String,

    pub mesh_index: usize,

    /// What the load acts on. Pressure loads need a specific element face
    /// (FrontISTR's `P1`.._`P6`_ local-face codes — different elements in a
    /// picked surface can have the picked face at a different local index,
    /// e.g. face 3 on one hex and face 5 on its neighbour); gravity/body
    /// force loads act on whole elements and have no face to speak of. See
    /// [`DistributedLoadTarget`].
    pub target: DistributedLoadTarget,

    pub kind: DistributedLoadKind,

    /// Pressure magnitude (positive = acting inward along the face normal,
    /// matching the FrontISTR/Abaqus `P` convention) or traction
    /// magnitude, depending on `kind`.
    pub value: f32,

    /// Direction of a gravity load as a direction cosine. `None` for
    /// pressure loads. Older inputs that omit the four required `GRAV`
    /// parameters are interpreted as acting in the global -Y direction.
    pub direction: Option<Vec3>,
}

/// What a [`DistributedLoad`] is applied to.
///
/// FrontISTR's `!DLOAD` keyword uses two different reference styles
/// depending on the load type: a surface pressure (`P1`..`P6`) names one
/// specific local face per element, while a body force (`GRAV`, `BX`/`BY`/
/// `BZ`, `CENT`) just names the element (or element group) it acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DistributedLoadTarget {
    /// Whole elements — used for body-force loads ([`DistributedLoadKind::Gravity`]).
    Elements(Vec<ElementId>),

    /// Specific element faces — used for surface pressure
    /// ([`DistributedLoadKind::Pressure`]), so the exported `.cnt` can emit
    /// the correct `P<n>` code per element rather than guessing.
    Faces(Vec<ElementFaceRef>),

    /// Named MSH SGROUP used by DLOAD S. Keep resolved faces for preview and
    /// verify the group still matches before writing a project.
    SurfaceGroup {
        name: String,
        faces: Vec<ElementFaceRef>,
    },
}

impl DistributedLoadTarget {
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Elements(v) => v.is_empty(),
            Self::Faces(v) | Self::SurfaceGroup { faces: v, .. } => v.is_empty(),
        }
    }

    /// Number of elements (for `Elements`) or faces (for `Faces`) targeted.
    /// Used for UI summaries where "how many things does this load touch"
    /// matters more than which variant it is.
    pub fn len(&self) -> usize {
        match self {
            Self::Elements(v) => v.len(),
            Self::Faces(v) | Self::SurfaceGroup { faces: v, .. } => v.len(),
        }
    }

    /// The distinct elements referenced, regardless of variant — every
    /// face in `Faces` belongs to some element, so this always has a
    /// sensible answer. Used for remapping IDs into assembly-wide numbering
    /// and for element-set based rendering.
    pub fn element_ids(&self) -> Vec<ElementId> {
        match self {
            Self::Elements(v) => v.clone(),
            Self::Faces(v) | Self::SurfaceGroup { faces: v, .. } => {
                v.iter().map(|f| f.element).collect()
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DistributedLoadKind {
    /// Uniform pressure normal to the face.
    Pressure,

    /// Gravity / body force along a fixed direction (`value` is
    /// acceleration magnitude and [`DistributedLoad::direction`] stores
    /// the direction cosine).
    Gravity,
}

// ─── materials ───────────────────────────────────────────────────────────────

/// MSH ITEM=1..3 in HEAT order. Each point is (value, temperature).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThermalProperties {
    pub tables: [Vec<(f64, f64)>; 3],
}

impl ThermalProperties {
    pub const NAMES: [&'static str; 3] = ["Density", "Specific heat", "Conductivity"];
    pub fn valid(&self) -> bool {
        self.tables.iter().all(|t| {
            !t.is_empty()
                && t.iter()
                    .all(|&(v, temp)| v.is_finite() && v > 0. && temp.is_finite())
                && t.windows(2).all(|w| w[0].1 < w[1].1)
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FixedTemperature {
    pub node_group: String,
    pub temperature: f64,
    pub amplitude: Option<String>,
    /// Preserve adjacent !FIXTEMP cards even when they use the same AMP.
    pub starts_card: bool,
}

/// Material properties from the FrontISTR material cards.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FemMaterial {
    pub cauchy: bool,
    pub thermal: Option<ThermalProperties>,
    /// Constant isotropic thermal expansion per unit temperature.
    pub expansion: Option<f64>,
    pub expansion_in_mesh: bool,
    pub name: String,

    pub young_modulus: Option<f32>,

    pub poisson_ratio: Option<f32>,

    /// Mass density (solver units, typically t/mm³ or kg/m³ depending on
    /// the model's unit system — `fem_core` does not assume a system).
    pub density: Option<f32>,
    /// Compressible isotropic CNT law. Replaces Young's modulus and Poisson ratio.
    pub hyperelastic: Option<Hyperelastic>,
    /// MSH elastic items overridden by a CNT hyperelastic model.
    pub mesh_elastic: Option<(f32, f32, Option<f32>)>,
    /// Plastic constitutive law from the CNT `!PLASTIC` card.
    pub plasticity: Option<Plasticity>,
    /// Additional properties defined after the isotropic ELASTIC card.
    pub time_dependent: Option<TimeDependentLaw>,
    /// Dynamic viscosity for `!FLUID, TYPE=INCOMP_NEWTONIAN` in model units.
    pub dynamic_viscosity: Option<f32>,

    /// The MSH declares three zero-valued items for a fluid section. The
    /// physical density and viscosity, when present, come from the CNT.
    pub mesh_fluid_placeholder: bool,
}

/// Isothermal material parameters, in the model's own unit system.
#[derive(Debug, Clone, PartialEq)]
pub enum TimeDependentLaw {
    Viscoelastic(Vec<RelaxationTerm>),
    Norton { a: f64, n: f64, m: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RelaxationTerm {
    pub fraction: f64,
    pub relaxation_time: f64,
}

impl TimeDependentLaw {
    pub fn validate(&self) -> Result<(), &'static str> {
        match self {
            Self::Viscoelastic(terms) => {
                if terms.is_empty() {
                    return Err("enter at least one relaxation term");
                }
                if terms.iter().any(|t| {
                    !t.fraction.is_finite()
                        || t.fraction < 0.0
                        || !t.relaxation_time.is_finite()
                        || t.relaxation_time <= 0.0
                }) {
                    return Err("each mu must be nonnegative and each relaxation time positive");
                }
                // FrontISTR uses 1 - sum(mu) for the equilibrium shear fraction.
                if terms.iter().map(|t| t.fraction).sum::<f64>() > 1.0 + 1e-14 {
                    return Err("sum of shear fractions must not exceed 1");
                }
            }
            Self::Norton { a, n, m } => {
                if !a.is_finite() || *a <= 0.0 || !n.is_finite() || *n <= 0.0 {
                    return Err("Norton A and n must be finite and positive");
                }
                // Integration starts at t=0 and uses t^(m+1)/(m+1).
                if !m.is_finite() || *m <= -1.0 {
                    return Err("Norton m must be finite and greater than -1");
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hyperelastic {
    NeoHooke { c10: f64, d: f64 },
    MooneyRivlin { c10: f64, c01: f64, d: f64 },
    ArrudaBoyce { mu: f64, lambda_m: f64, d: f64 },
}

impl Hyperelastic {
    pub fn keyword(self) -> &'static str {
        match self {
            Self::NeoHooke { .. } => "NEOHOOKE",
            Self::MooneyRivlin { .. } => "MOONEY-RIVLIN",
            Self::ArrudaBoyce { .. } => "ARRUDA-BOYCE",
        }
    }

    /// FrontISTR data line order, in the model's own unit system.
    pub fn coefficients(self) -> Vec<f64> {
        match self {
            Self::NeoHooke { c10, d } => vec![c10, d],
            Self::MooneyRivlin { c10, c01, d } => vec![c10, c01, d],
            Self::ArrudaBoyce { mu, lambda_m, d } => vec![mu, lambda_m, d],
        }
    }

    pub fn validate(self) -> Result<(), &'static str> {
        let d = match self {
            Self::NeoHooke { d, .. }
            | Self::MooneyRivlin { d, .. }
            | Self::ArrudaBoyce { d, .. } => d,
        };
        if self.coefficients().iter().any(|v| !v.is_finite()) {
            return Err("hyperelastic coefficients must be finite");
        }
        if d <= 0.0 {
            return Err("D must be positive");
        }
        match self {
            Self::NeoHooke { c10, .. } => {
                if c10 <= 0.0 || !(2.0 * c10).is_finite() {
                    return Err("Neo-Hookean C10 must give a finite positive shear modulus");
                }
            }
            Self::MooneyRivlin { c10, c01, .. } => {
                // The initial shear modulus is 2 * (C10 + C01).
                if c10 + c01 <= 0.0 || !(2.0 * (c10 + c01)).is_finite() {
                    return Err("C10 + C01 must give a finite positive shear modulus");
                }
            }
            Self::ArrudaBoyce { mu, lambda_m, .. } => {
                if mu <= 0.0 || lambda_m <= 0.0 {
                    return Err("mu and lambda_m must be positive");
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Plasticity {
    Bilinear {
        initial_yield_stress: f64,
        hardening_modulus: f64,
    },
    Multilinear(Vec<PlasticHardeningPoint>),
    /// Bilinear Drucker-Prager. Omitted H defaults to zero, omitted psi to phi.
    DruckerPrager {
        cohesion: f64,
        friction_deg: f64,
        hardening_modulus: Option<f64>,
        dilation_deg: Option<f64>,
    },
}

/// Backwards-compatible name for code using the original von Mises variants.
pub use Plasticity as MisesPlasticity;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlasticHardeningPoint {
    pub yield_stress: f64,
    pub plastic_strain: f64,
}

impl Plasticity {
    pub fn validate(&self) -> Result<(), &'static str> {
        let positive = |value: f64| value.is_finite() && value > 0.0;
        match self {
            Self::Bilinear {
                initial_yield_stress,
                hardening_modulus,
            } => {
                if !positive(*initial_yield_stress) {
                    return Err("initial yield stress must be finite and positive");
                }
                if !hardening_modulus.is_finite() || *hardening_modulus < 0.0 {
                    return Err("hardening modulus must be finite and nonnegative");
                }
            }
            Self::DruckerPrager {
                cohesion,
                friction_deg,
                hardening_modulus,
                dilation_deg,
            } => {
                if !cohesion.is_finite() || *cohesion < 0.0 {
                    return Err("cohesion must be finite and nonnegative");
                }
                if !(0.0..90.0).contains(friction_deg)
                    || dilation_deg.is_some_and(|angle| !(0.0..90.0).contains(&angle))
                {
                    return Err("angles must be in degrees from 0 to below 90");
                }
                if hardening_modulus.is_some_and(|h| !h.is_finite()) {
                    return Err("hardening modulus must be finite");
                }
            }
            Self::Multilinear(points) => {
                if points.len() < 2 || points[0].plastic_strain != 0.0 {
                    return Err(
                        "multilinear hardening needs at least two points starting at zero plastic strain",
                    );
                }
                if points
                    .iter()
                    .any(|point| !positive(point.yield_stress) || !point.plastic_strain.is_finite())
                    || points
                        .windows(2)
                        .any(|pair| pair[0].plastic_strain >= pair[1].plastic_strain)
                {
                    return Err(
                        "multilinear hardening needs positive yield stresses and strictly increasing finite plastic strains",
                    );
                }
            }
        }
        Ok(())
    }
}

impl FemMaterial {
    pub fn is_fluid(&self) -> bool {
        self.mesh_fluid_placeholder || self.dynamic_viscosity.is_some()
    }

    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Default::default()
        }
    }
}

// ─── sections (element properties: shell thickness, beam profile, etc.) ─────

/// Section/property assignment — FrontISTR's `!SECTION` keyword, which
/// binds a [`FemMaterial`] (and, for shells/beams, a thickness or profile) to
/// an element set.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub name: String,

    pub mesh_index: usize,

    pub material_name: String,

    /// Name of the [`crate::FemElementSet`] this section applies to, if
    /// the source file specified one (FrontISTR sections are usually
    /// scoped to an `EGRP`). `None` means "applies to the whole mesh".
    pub element_set_name: Option<String>,

    pub kind: SectionKind,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SectionKind {
    /// Solid elements — no extra geometric property beyond the mesh itself.
    Solid,

    /// Shell elements — uniform thickness.
    Shell { thickness: f32 },
    ShellWithIntegration { thickness: f32, integration_points: u32 },

    /// Beam elements — cross-sectional area (used for axial stiffness and,
    /// in [`visualization`](../../visualization), to scale the beam's
    /// rendered radius). Detailed section shape (I-beam, channel, etc.) is
    /// out of scope for now; `area` alone is enough for a representative
    /// circular-tube rendering.
    Beam { area: f32 },
    BeamWithProperties {
        axis: [f32; 3],
        area: f32,
        iyy: f32,
        izz: f32,
        torsion: f32,
    },
}

impl SectionKind {
    /// Beam section reference direction in the current assembly pose.
    pub fn beam_reference_direction(self, rotation: DQuat) -> Option<Vec3> {
        let direction = match self {
            Self::Beam { .. } => Vec3::Y,
            Self::BeamWithProperties { axis, .. } => Vec3::from_array(axis),
            _ => return None,
        };
        Some((rotation * direction.as_dvec3()).as_vec3())
    }
}

// ─── collected resource ──────────────────────────────────────────────────────

/// All analysis-setup data (boundary conditions, loads, materials,
/// sections) loaded for the current model, independent of mesh geometry.
///
/// Kept as a separate [`Resource`] rather than fields on
/// [`crate::FemModel`] for the same reason as [`crate::FemResultSet`]: a
/// mesh can be loaded (and re-loaded) without this data, and replacing it
/// shouldn't require rebuilding topology caches.

/// Group activated on a separate row of an explicit FrontISTR STEP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StepGroup {
    Boundary(u32),
    Load(u32),
    Contact(u32),
}

/// A fixed-increment nonlinear static step. Missing values use FrontISTR defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct NonlinearStep {
    /// TYPE=VISCO selects quasi-static loading, independently of the material law.
    pub visco: bool,
    pub time: Option<NonlinearStepTime>,
    pub substeps: Option<u32>,
    pub max_iterations: Option<u32>,
    pub convergence: Option<f64>,
    pub groups: Vec<StepGroup>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NonlinearStepTime {
    pub increment: f64,
    pub duration: f64,
}

/// One imported fixed-increment dynamic STEP with an explicit DTIME/ETIME row.
#[derive(Debug, Clone, PartialEq)]
pub struct DynamicStep {
    pub increment: f64,
    pub duration: f64,
    pub substeps: Option<u32>,
    pub max_iterations: Option<u32>,
    pub convergence: Option<f64>,
    pub groups: Vec<StepGroup>,
}

/// One translational !VELOCITY, TYPE=INITIAL row targeting an MSH node group.
#[derive(Debug, Clone, PartialEq)]
pub struct InitialVelocity {
    pub node_group: String,
    pub group_id: u32,
    pub dof: u8,
    pub value: f64,
}

impl InitialVelocity {
    pub fn valid(&self) -> bool {
        (1..=i32::MAX as u32).contains(&self.group_id)
            && (1..=3).contains(&self.dof)
            && self.value.is_finite()
            && !self.node_group.is_empty()
            && self.node_group.parse::<u32>().is_err()
            && self
                .node_group
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
    }
}

/// FrontISTR's contact algorithm, shared by all contact pairs in the analysis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ContactAlgorithm {
    #[default]
    AugmentedLagrange,
    LagrangeMultipliers,
}

impl ContactAlgorithm {
    pub const fn frontistr_value(self) -> &'static str {
        match self {
            Self::AugmentedLagrange => "ALAGRANGE",
            Self::LagrangeMultipliers => "SLAGRANGE",
        }
    }

    pub fn from_frontistr(value: &str) -> Option<Self> {
        [Self::AugmentedLagrange, Self::LagrangeMultipliers]
            .into_iter()
            .find(|algorithm| value.eq_ignore_ascii_case(algorithm.frontistr_value()))
    }
}

/// Solver settings that control how FrontISTR runs the analysis.
/// Corresponds to the `!SOLUTION`, `!STEP`, `!STATIC`, `!DYNAMIC`, and
/// `!SOLVER` / `!EIGEN` keywords in the `.cnt` file.
#[derive(Debug, Clone, PartialEq)]
pub struct SolverSettings {
    /// Section number, hexahedral element code and reduced/full integration.
    pub solid_integration: Vec<(u32, u16, bool)>,
    pub solver_nset: Option<i8>,
    /// Retain the optional GMRES pair even on PRECOND=1 where it is inactive.
    pub gmres_pair: Option<[f64; 2]>,
    pub restart: Option<RestartControl>,
    pub frequency: Option<FrequencyResponse>,
    pub heat: crate::HeatControl,
    pub heat_timepoints: Vec<crate::TimePoints>,
    pub reference_temperature: Option<f64>,
    pub temperature_result: Option<TemperatureResult>,
    pub applied_temperatures: Vec<crate::InitialTemperature>,
    pub initial_temperatures: Vec<crate::InitialTemperature>,
    pub heat_exchanges: Vec<crate::HeatExchange>,
    pub heat_fluxes: Vec<crate::HeatFlux>,
    pub fixed_temperatures: Vec<FixedTemperature>,
    /// Lanczos eigenvalue controls, independent of linear/nonlinear iterations.
    pub eigen: EigenSettings,
    /// Complete supported time-history `!DYNAMIC` card, when imported.
    pub dynamic: Option<DynamicSettings>,
    pub dynamic_step: Option<DynamicStep>,
    pub initial_velocity: Option<InitialVelocity>,
    /// Explicit nonlinear static steps in input order. Empty uses the editor's single-step setup.
    pub nonlinear_steps: Vec<NonlinearStep>,
    /// STEP type for the automatically grouped single step only.
    pub generated_step_visco: bool,
    pub contact_algorithm: ContactAlgorithm,
    /// FrontISTR AUGITER for ALAGRANGE. None leaves the FrontISTR default in effect.
    pub contact_augmentation_iterations: Option<u32>,
    /// Analysis type: static, dynamic, or eigenvalue.
    pub analysis_type: AnalysisType,
    /// Number of substeps (for nonlinear or time-dependent analyses).
    pub substeps: u32,
    /// Linear solver iteration limit (`!SOLVER` NITER). None uses the solver default.
    pub max_iterations: Option<u32>,
    /// FrontISTR PRECOND code, used by iterative methods.
    pub preconditioner: u8,
    pub ml_amg: SolverOptionRows,
    pub sa_amg: SolverOptionRows,
    pub multifrontal: SolverOptionRows,
    pub preconditioner_log_level: Option<u32>,
    pub residual_recompute_period: Option<i32>,
    pub condition_estimate_period: Option<u32>,
    pub fallback_method: Option<LinearSolverMethod>,
    pub contact_elimination: Option<bool>,
    pub preconditioner_iterations: Option<u32>,
    /// Optional NREST, NCOLOR_IN and RECYCLEPRE entries in the first solver row.
    pub gmres_subspaces: Option<u32>,
    pub ordering_colors: Option<u32>,
    pub preconditioner_reuse: Option<u32>,
    /// Linear solver relative residual tolerance (`!SOLVER` RESID). None uses the solver default.
    pub convergence_tol: Option<f64>,
    /// Optional SIGMA_DIAG and OMEGA entries in the second solver row.
    pub diagonal_scale: Option<f64>,
    pub ssor_relaxation: Option<f64>,
    /// Newton iteration limit per substep (`!STEP, MAXITER`).
    pub nonlinear_max_iterations: u32,
    /// Nonlinear residual convergence threshold (`!STEP, CONVERG`).
    pub nonlinear_convergence_tol: f32,
    /// Linear solver method.
    pub solver_method: LinearSolverMethod,
    /// FrontISTR SCALING for 3D iterative solves. None uses the solver default.
    pub matrix_scaling: Option<bool>,
    /// FrontISTR ITERLOG. None leaves the solver's default in effect.
    pub iteration_log: Option<bool>,
    /// FrontISTR TIMELOG. None leaves the solver's default in effect.
    pub time_log: Option<SolverTimeLog>,
    /// FrontISTR DUMPTYPE for the assembled matrix and right-hand side.
    pub matrix_dump_format: MatrixDumpFormat,
    /// FrontISTR DUMPEXIT, effective when matrix dumping is enabled.
    pub exit_after_matrix_dump: bool,
}

impl Default for SolverSettings {
    fn default() -> Self {
        Self {
            eigen: EigenSettings::default(),
            dynamic: None,
            dynamic_step: None,
            initial_velocity: None,
            frequency: None,
            heat: Default::default(),
            heat_timepoints: Vec::new(),
            reference_temperature: None,
            solid_integration: Vec::new(),
            solver_nset: None,
            gmres_pair: None,
            restart: None,
            temperature_result: None,
            applied_temperatures: Vec::new(),
            initial_temperatures: Vec::new(),
            heat_exchanges: Vec::new(),
            heat_fluxes: Vec::new(),
            fixed_temperatures: Vec::new(),
            nonlinear_steps: Vec::new(),
            generated_step_visco: false,
            contact_algorithm: ContactAlgorithm::default(),
            contact_augmentation_iterations: None,
            analysis_type: AnalysisType::Static,
            substeps: 1,
            max_iterations: Some(100),
            preconditioner: 1,
            ml_amg: SolverOptionRows::default(),
            sa_amg: SolverOptionRows::default(),
            multifrontal: SolverOptionRows::default(),
            preconditioner_log_level: None,
            residual_recompute_period: None,
            condition_estimate_period: None,
            fallback_method: None,
            contact_elimination: None,
            preconditioner_iterations: Some(1),
            gmres_subspaces: None,
            ordering_colors: None,
            preconditioner_reuse: None,
            convergence_tol: Some(1.0e-6),
            diagonal_scale: Some(1.0),
            ssor_relaxation: Some(0.0),
            nonlinear_max_iterations: 50,
            nonlinear_convergence_tol: 1.0e-3,
            solver_method: LinearSolverMethod::Cg,
            matrix_scaling: None,
            iteration_log: Some(true),
            time_log: Some(SolverTimeLog::Summary),
            matrix_dump_format: MatrixDumpFormat::None,
            exit_after_matrix_dump: false,
        }
    }
}

impl SolverSettings {
    pub fn nonlinear_newmark(&self) -> bool {
        self.analysis_type == AnalysisType::Dynamic
            && self
                .dynamic
                .as_ref()
                .is_some_and(|d| d.nonlinear && d.integration == TimeIntegration::Newmark)
    }

    pub fn has_visco_step(&self) -> bool {
        match self.nonlinear_steps.as_slice() {
            [] => self.generated_step_visco,
            steps => steps.iter().any(|step| step.visco),
        }
    }

    pub fn validate_contact_algorithm(&self) -> Result<(), &'static str> {
        if let Some(iterations) = self.contact_augmentation_iterations {
            if self.contact_algorithm != ContactAlgorithm::AugmentedLagrange {
                return Err("AUGITER applies only to ALAGRANGE");
            }
            if !(1..=i32::MAX as u32).contains(&iterations) {
                return Err("AUGITER must be in 1..=2147483647");
            }
        }
        Ok(())
    }

    pub fn active_option_kind(&self) -> Option<SolverOptionKind> {
        if self.solver_method == LinearSolverMethod::DirectMf {
            return Some(SolverOptionKind::DirectMf);
        }
        if !self.solver_method.is_iterative() {
            return None;
        }
        match self.preconditioner {
            5 => Some(SolverOptionKind::MlAmg),
            22 => Some(SolverOptionKind::SaAmg),
            _ => None,
        }
    }

    pub fn options(&self, kind: SolverOptionKind) -> &SolverOptionRows {
        match kind {
            SolverOptionKind::MlAmg => &self.ml_amg,
            SolverOptionKind::SaAmg => &self.sa_amg,
            SolverOptionKind::DirectMf => &self.multifrontal,
        }
    }

    pub fn options_mut(&mut self, kind: SolverOptionKind) -> &mut SolverOptionRows {
        match kind {
            SolverOptionKind::MlAmg => &mut self.ml_amg,
            SolverOptionKind::SaAmg => &mut self.sa_amg,
            SolverOptionKind::DirectMf => &mut self.multifrontal,
        }
    }

    pub fn validate_linear_options(&self) -> Result<(), &'static str> {
        let positive = 1..=i32::MAX as u32;
        if self.max_iterations.is_some_and(|n| !positive.contains(&n)) {
            return Err("NITER must be in 1..=2147483647");
        }
        if self.preconditioner_iterations.is_some_and(|n| !positive.contains(&n)) {
            return Err("iterPREmax must be in 1..=2147483647");
        }
        if self.convergence_tol.is_some_and(|value| !value.is_finite() || value <= 0.0) {
            return Err("RESID must be finite and positive");
        }
        if self.gmres_subspaces.is_some_and(|n| !positive.contains(&n)) {
            return Err("NREST must be in 1..=2147483647");
        }
        if self.ordering_colors.is_some_and(|n| !positive.contains(&n)) {
            return Err("NCOLOR_IN must be in 1..=2147483647");
        }
        if self.preconditioner_reuse.is_some_and(|n| n > i32::MAX as u32) {
            return Err("RECYCLEPRE must be in 0..=2147483647");
        }
        if self.diagonal_scale.is_some_and(|value| !value.is_finite()) {
            return Err("SIGMA_DIAG must be finite");
        }
        if self.ssor_relaxation.is_some_and(|value| !value.is_finite()) {
            return Err("OMEGA must be finite");
        }
        if self.solver_method.is_iterative() && !SOLVER_PRECONDITIONERS.contains(&self.preconditioner) {
            return Err("PRECOND must be 1, 2, 3, 5, 10, 11, 12 or 22");
        }
        if self.preconditioner_log_level.is_some_and(|n| n > i32::MAX as u32)
            || self.condition_estimate_period.is_some_and(|n| n > i32::MAX as u32)
        {
            return Err("LOGLEVEL and ESTCOND must be in 0..=2147483647");
        }
        if self.fallback_method.is_some_and(|method| !method.is_fallback_method()) {
            return Err("METHOD2 must be BiCGSTAB, GMRES or GPBiCG");
        }
        if let Some(kind) = self.active_option_kind() {
            self.options(kind).validate(kind)?;
        }
        Ok(())
    }
}

pub const SOLVER_PRECONDITIONERS: [u8; 8] = [1, 2, 3, 5, 10, 11, 12, 22];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolverOptionKind {
    MlAmg,
    SaAmg,
    DirectMf,
}

impl SolverOptionKind {
    pub const fn columns(self) -> (usize, usize) {
        match self {
            Self::MlAmg => (10, 0),
            Self::SaAmg | Self::DirectMf => (10, 8),
        }
    }
}

/// Positional option rows of SOLVER. None leaves that entry to FrontISTR.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SolverOptionRows {
    pub integers: [Option<i32>; 10],
    pub reals: [Option<f64>; 8],
}

impl SolverOptionRows {
    pub fn validate(&self, kind: SolverOptionKind) -> Result<(), &'static str> {
        let (integers, reals) = kind.columns();
        if self.integers[integers..].iter().any(Option::is_some)
            || self.reals[reals..].iter().any(Option::is_some)
        {
            return Err("Unexpected option columns for this solver or preconditioner");
        }
        if self.reals.iter().flatten().any(|value| !value.is_finite()) {
            return Err("Solver option values must be finite");
        }
        Ok(())
    }
}

/// Time-history integration methods supported by FrontISTR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeIntegration {
    Newmark,
    CentralDifference,
}

impl TimeIntegration {
    pub fn code(self) -> u8 {
        match self {
            Self::Newmark => 1,
            Self::CentralDifference => 11,
        }
    }
}

/// Six-row time-history card. STEP time data is kept separately.
#[derive(Debug, Clone, PartialEq)]
pub struct DynamicSettings {
    pub integration: TimeIntegration,
    pub nonlinear: bool,
    pub start_time: f64,
    pub end_time: f64,
    pub fallback_substeps: u32,
    pub fallback_increment: f64,
    pub gamma: f64,
    pub beta: f64,
    pub mass_matrix: u8,
    pub rayleigh_mass: f64,
    pub rayleigh_stiffness: f64,
    pub legacy_output_interval: u32,
    pub monitor_node_or_group: String,
    pub monitor_interval: u32,
    pub output_flags: [u8; 6],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolverTimeLog {
    Off,
    Summary,
    Verbose,
}

impl SolverTimeLog {
    pub const fn frontistr_value(self) -> &'static str {
        match self {
            Self::Off => "NO",
            Self::Summary => "YES",
            Self::Verbose => "VERBOSE",
        }
    }

    pub fn from_frontistr(value: &str) -> Option<Self> {
        [Self::Off, Self::Summary, Self::Verbose]
            .into_iter()
            .find(|setting| value.eq_ignore_ascii_case(setting.frontistr_value()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatrixDumpFormat {
    None,
    MatrixMarket,
    Csr,
    Bsr,
}

impl MatrixDumpFormat {
    pub const fn frontistr_value(self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::MatrixMarket => "MM",
            Self::Csr => "CSR",
            Self::Bsr => "BSR",
        }
    }

    pub fn from_frontistr(value: &str) -> Option<Self> {
        match value.to_ascii_uppercase().as_str() {
            "NONE" | "0" => Some(Self::None),
            "MM" | "1" => Some(Self::MatrixMarket),
            "CSR" | "2" => Some(Self::Csr),
            "BSR" | "3" => Some(Self::Bsr),
            _ => None,
        }
    }
}

/// FrontISTR `!EIGEN`: NGET, LCZTOL, LCZMAX, SIGMA.
#[derive(Debug, Clone, PartialEq)]
pub struct EigenSettings {
    pub mode_count: u32,
    pub tolerance: f64,
    pub max_iterations: u32,
    pub shift: f64,
}

impl Default for EigenSettings {
    fn default() -> Self {
        Self {
            mode_count: 3,
            tolerance: 1e-6,
            max_iterations: 60,
            shift: 0.01,
        }
    }
}

impl EigenSettings {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.mode_count == 0 || self.mode_count > i32::MAX as u32 {
            return Err("Eigen mode count must be in 1..=2147483647");
        }
        if self.max_iterations <= self.mode_count || self.max_iterations > i32::MAX as u32 {
            return Err("Eigen maximum iterations must exceed the mode count and be <= 2147483647");
        }
        if !self.tolerance.is_finite() || self.tolerance <= 0.0 {
            return Err("Eigen tolerance must be finite and positive");
        }
        if !self.shift.is_finite() {
            return Err("Eigen shift must be finite (zero and negative values are allowed)");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalysisType {
    Frequency,
    Heat,
    Static,
    NlStatic,
    Dynamic,
    Eigen,
}

impl AnalysisType {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Frequency => "Frequency response",
            Self::Heat => "Heat conduction",
            Self::Static => "Static",
            Self::NlStatic => "Nonlinear",
            Self::Dynamic => "Dynamic",
            Self::Eigen => "Eigenvalue",
        }
    }
    /// FrontISTR `!SOLUTION,TYPE=` keyword value.
    pub const fn frontistr_type(self) -> &'static str {
        match self {
            Self::Frequency => "DYNAMIC",
            Self::Heat => "HEAT",
            Self::Static => "STATIC",
            Self::NlStatic => "NLSTATIC",
            Self::Dynamic => "DYNAMIC",
            Self::Eigen => "EIGEN",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinearSolverMethod {
    Cg,
    BiCgStab,
    Mumps,
    DirectMkl,
    Direct,
    Gmres,
    GpBiCg,
    Cr,
    PipeCg,
    GroppCg,
    DirectMf,
}

impl LinearSolverMethod {
    pub const ALL: [Self; 11] = [
        Self::Mumps, Self::DirectMkl, Self::DirectMf, Self::Cg, Self::BiCgStab, Self::Gmres,
        Self::GpBiCg, Self::Cr, Self::PipeCg, Self::GroppCg, Self::Direct,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::DirectMkl => "MKL (DIRECTmkl)",
            Self::Direct => "Direct",
            _ => self.frontistr_method(),
        }
    }

    pub const fn frontistr_method(self) -> &'static str {
        match self {
            Self::Cg => "CG",
            Self::BiCgStab => "BiCGSTAB",
            Self::Mumps => "MUMPS",
            Self::DirectMkl => "DIRECTmkl",
            Self::Direct => "DIRECT",
            Self::Gmres => "GMRES",
            Self::GpBiCg => "GPBiCG",
            Self::Cr => "CR",
            Self::PipeCg => "PipeCG",
            Self::GroppCg => "GroppCG",
            Self::DirectMf => "DIRECTmf",
        }
    }

    pub fn from_frontistr(value: &str) -> Option<Self> {
        if value.eq_ignore_ascii_case("MKL") {
            return Some(Self::DirectMkl);
        }
        Self::ALL.into_iter().find(|method| value.eq_ignore_ascii_case(method.frontistr_method()))
    }

    pub const fn is_iterative(self) -> bool {
        !matches!(self, Self::Mumps | Self::DirectMkl | Self::Direct | Self::DirectMf)
    }

    pub const fn supports_fallback(self) -> bool {
        matches!(self, Self::Cg | Self::PipeCg | Self::GroppCg)
    }

    pub const fn is_fallback_method(self) -> bool {
        matches!(self, Self::BiCgStab | Self::Gmres | Self::GpBiCg)
    }

    pub const fn supports_residual_recompute(self) -> bool {
        matches!(self, Self::Cg | Self::BiCgStab | Self::GpBiCg | Self::PipeCg)
    }
}

/// An imported FrontISTR setting that cannot yet be regenerated without changing its meaning.
/// Keep this with the setup (including undo/assembly clones), not just in a log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupImportIssue {
    pub source: String,
    pub line: usize,
    pub keyword: String,
    pub message: String,
}

impl std::fmt::Display for SetupImportIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}:{} {}: {}",
            self.source, self.line, self.keyword, self.message
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemperatureReadType {
    Step,
    Time,
}

impl TemperatureReadType {
    pub fn keyword(self) -> &'static str {
        match self {
            Self::Step => "STEP",
            Self::Time => "TIME",
        }
    }
}

/// READRESULT is the last heat step, not the number of existing files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TemperatureResult {
    pub last: u32,
    pub start: Option<u32>,
    pub interval: Option<u32>,
    pub mode: Option<TemperatureReadType>,
    pub explicit_group: bool,
}

impl Default for TemperatureResult {
    fn default() -> Self {
        Self { last: 1, start: None, interval: None, mode: None, explicit_group: false }
    }
}

impl TemperatureResult {
    pub fn by_time(self) -> bool {
        self.mode == Some(TemperatureReadType::Time)
    }

    pub fn valid(self) -> bool {
        let first = self.start.unwrap_or(1);
        (1..i32::MAX as u32).contains(&self.last)
            && first <= self.last && (first > 0 || self.by_time())
            && (1..=i32::MAX as u32).contains(&self.interval.unwrap_or(1))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FrontistrControlSettings {
    /// Global DAT file bindings only. Restarting a solve also requires CNT directives.
    pub restart_files: Vec<RestartFile>,
    /// Source directory for a resume. Never serialized into the solver inputs.
    pub restart_directory: Option<std::path::PathBuf>,
    /// Full source frame path. Export stages it as a local fstrTEMP input.
    pub temperature_file: Option<std::path::PathBuf>,
    pub binary_result: Option<bool>,
    pub result_header: Option<String>,
    pub visual_header: Option<String>,
    pub binary_visual: Option<bool>,
    /// Standalone visualizer aliases for the same entire mesh and RES output.
    pub visualizer_mesh_input: bool,
    pub visualizer_result_input: bool,
    pub subdirectories: Option<FrontistrSubdirectories>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrontistrSubdirectories {
    pub enabled: bool,
    pub limit: Option<std::num::NonZeroU32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RestartControl {
    pub frequency: Option<i32>,
    pub version: Option<i32>,
}

impl RestartControl {
    pub fn valid(self) -> bool {
        self.frequency != Some(i32::MIN) && self.version.is_none_or(|v| v > 0)
    }

    pub fn resumes(self) -> bool {
        self.frequency.is_some_and(|v| v < 0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestartFile {
    pub name: String,
    pub io: RestartIo,
    pub header: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestartIo { In, Out, InOut }

impl RestartIo {
    pub fn keyword(self) -> &'static str {
        match self { Self::In => "IN", Self::Out => "OUT", Self::InOut => "INOUT" }
    }
}

impl FrontistrControlSettings {
    pub fn result_header<'a>(&'a self, stem: &str) -> std::borrow::Cow<'a, str> {
        match &self.result_header {
            Some(header) => std::borrow::Cow::Borrowed(header),
            None => std::borrow::Cow::Owned(format!("{stem}.res")),
        }
    }

    pub fn subdirectory_limit(&self) -> Option<u32> {
        self.subdirectories
            .filter(|subdirectories| subdirectories.enabled)
            .map(|subdirectories| subdirectories.limit.map_or(5000, |limit| limit.get()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontistrPartitionSettings {
    pub element_based: bool,
    pub method: FrontistrPartitionMethod,
    pub domains: std::num::NonZeroU16,
    pub depth: Option<std::num::NonZeroU32>,
    pub ucd: Option<String>,
    pub contact: Option<String>,
    pub contact_owner: Option<String>,
}

impl Default for FrontistrPartitionSettings {
    fn default() -> Self {
        Self {
            element_based: false,
            method: FrontistrPartitionMethod::Pmetis,
            domains: std::num::NonZeroU16::MIN,
            depth: None,
            ucd: None,
            contact: None,
            contact_owner: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrontistrPartitionMethod {
    Rcb(Vec<char>),
    Kmetis,
    Pmetis,
}

impl FrontistrPartitionMethod {
    pub fn keyword(&self) -> &'static str {
        match *self {
            Self::Rcb(_) => "RCB",
            Self::Kmetis => "KMETIS",
            Self::Pmetis => "PMETIS",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmplitudeSource {
    Msh,
    Cnt,
}

/// Tabular !AMPLITUDE. FrontISTR stores value first, time second.
#[derive(Debug, Clone, PartialEq)]
pub struct Amplitude {
    pub source: AmplitudeSource,
    pub absolute: bool,
    pub name: String,
    pub points: std::sync::Arc<[(f64, f64)]>,
}

impl Amplitude {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !self
            .name
            .starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            || self.name.len() > 63
            || self
                .name
                .get(..5)
                .is_some_and(|s| s.eq_ignore_ascii_case("HECMW"))
            || !self
                .name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        {
            return Err("Invalid amplitude name");
        }
        if self.points.is_empty()
            || self
                .points
                .iter()
                .any(|(v, t)| !v.is_finite() || !t.is_finite())
            || self.points.windows(2).any(|p| p[0].1 >= p[1].1)
        {
            return Err(
                "Amplitude requires finite value/time pairs in strictly increasing time order",
            );
        }
        Ok(())
    }
}

#[derive(Resource, Debug, Clone, PartialEq)]
pub struct AnalysisSetup {
    pub amplitudes: Vec<Amplitude>,
    pub boundary_conditions: Vec<BoundaryCondition>,

    pub nodal_loads: Vec<NodalLoad>,

    pub distributed_loads: Vec<DistributedLoad>,

    pub materials: Vec<FemMaterial>,

    pub sections: Vec<Section>,

    /// General multi-point constraints stored in mesh-local coordinates and
    /// exported as HEC-MW `!EQUATION` entries.
    pub mpc_equations: Vec<MpcEquation>,

    /// Solver settings for this analysis. Written as `!SOLUTION`, `!STEP`,
    /// `!SOLVER` etc. in the exported `.cnt` file.
    pub solver: SolverSettings,
    pub output: crate::OutputSettings,
    pub frontistr_control: FrontistrControlSettings,
    pub frontistr_partition: Option<FrontistrPartitionSettings>,
    /// Import blockers are not cleared by editing a solver dropdown. The
    /// omitted source settings must not silently disappear on export/run.
    pub import_issues: Vec<SetupImportIssue>,
}

impl Default for AnalysisSetup {
    fn default() -> Self {
        Self {
            amplitudes: Vec::new(),
            boundary_conditions: Vec::new(),
            nodal_loads: Vec::new(),
            distributed_loads: Vec::new(),
            materials: Vec::new(),
            sections: Vec::new(),
            mpc_equations: Vec::new(),
            solver: SolverSettings::default(),
            output: crate::OutputSettings::default(),
            frontistr_control: FrontistrControlSettings::default(),
            frontistr_partition: None,
            import_issues: Vec::new(),
        }
    }
}

impl AnalysisSetup {
    pub fn is_empty(&self) -> bool {
        self.amplitudes.is_empty()
            && self.boundary_conditions.is_empty()
            && self.nodal_loads.is_empty()
            && self.distributed_loads.is_empty()
            && self.materials.is_empty()
            && self.sections.is_empty()
            && self.mpc_equations.is_empty()
            && self.import_issues.is_empty()
    }

    pub fn clear(&mut self) {
        self.amplitudes.clear();
        self.boundary_conditions.clear();
        self.nodal_loads.clear();
        self.distributed_loads.clear();
        self.materials.clear();
        self.sections.clear();
        self.mpc_equations.clear();
        self.import_issues.clear();
    }

    pub fn material_by_name(&self, name: &str) -> Option<&FemMaterial> {
        self.materials.iter().find(|m| m.name == name)
    }

    /// Adds a new [`BoundaryCondition`] constraining `nodes` over
    /// `[dof_start, dof_end]` to `value`, auto-naming it `BC1`, `BC2`, …
    /// (skipping any name already in use, so re-loading a `.cnt` with its
    /// own `BC1` doesn't collide).
    ///
    /// This is the data-model half of the "select nodes, pick DOFs, click
    /// Apply" authoring workflow — see `ui`'s constraint-creation panel for
    /// the UI half. Returns the index of the new entry in
    /// [`AnalysisSetup::boundary_conditions`].
    pub fn add_constraint(
        &mut self,
        mesh_index: usize,
        nodes: Vec<NodeId>,
        dof_start: u8,
        dof_end: u8,
        value: f32,
    ) -> usize {
        let name = self.next_auto_name("BC");

        self.boundary_conditions.push(BoundaryCondition {
            group_id: 1,
            name,
            mesh_index,
            nodes,
            ngrp_name: None,
            amplitude: None,
            rotation_center: None,
            dof_start,
            dof_end,
            value,
        });

        self.boundary_conditions.len() - 1
    }

    /// Adds a new [`NodalLoad`] for each node in `nodes`, all sharing one
    /// auto-generated name (`LOAD1`, `LOAD2`, …) and acting on `dof` with
    /// magnitude `value`.
    ///
    /// FrontISTR's `!CLOAD` block is inherently one-load-per-node (unlike
    /// `!BOUNDARY`, which accepts a node group directly), so a multi-node
    /// selection becomes multiple [`NodalLoad`] entries here — they share a
    /// name so the UI can still treat "the load just created" as one unit
    /// (e.g. for undoing or summarizing it).
    pub fn add_load(&mut self, mesh_index: usize, nodes: &[NodeId], dof: u8, value: f32) -> usize {
        let name = self.next_auto_name("LOAD");
        let start_index = self.nodal_loads.len();

        for &node in nodes {
            self.nodal_loads.push(NodalLoad {
                group_id: 1,
                name: name.clone(),
                mesh_index,
                node,
                ngrp_name: None,
                amplitude: None,
                rotation_center: None,
                dof,
                value,
            });
        }

        start_index
    }

    /// Adds a new [`FemMaterial`], auto-naming it `MAT1`, `MAT2`, … if
    /// `name` is empty. Returns the index of the new entry.
    pub fn add_material(
        &mut self,
        name: impl Into<String>,
        young_modulus: Option<f32>,
        poisson_ratio: Option<f32>,
        density: Option<f32>,
    ) -> usize {
        let name = name.into();
        let name = if name.is_empty() {
            self.next_auto_name("MAT")
        } else {
            name
        };

        self.materials.push(FemMaterial {
            name,
            young_modulus,
            poisson_ratio,
            density,
            ..Default::default()
        });

        self.materials.len() - 1
    }

    /// Adds a new [`Section`], auto-naming it `SEC1`, `SEC2`, … . Returns
    /// the index of the new entry.
    pub fn add_section(
        &mut self,
        mesh_index: usize,
        material_name: impl Into<String>,
        element_set_name: Option<String>,
        kind: SectionKind,
    ) -> usize {
        let name = self.next_auto_name("SEC");

        self.sections.push(Section {
            name,
            mesh_index,
            material_name: material_name.into(),
            element_set_name,
            kind,
        });

        self.sections.len() - 1
    }

    /// Removes the boundary condition at `index`, if present. The UI uses
    /// this to let a person undo a constraint they created by mistake —
    /// `.cnt` import doesn't need it (a fresh load just calls
    /// [`AnalysisSetup::clear`] first).
    pub fn remove_boundary_condition(&mut self, index: usize) {
        if index < self.boundary_conditions.len() {
            self.boundary_conditions.remove(index);
        }
    }

    /// A group load expands into one entry per node. Only remove the
    /// entries with the same target, activation group and amplitude.
    pub fn remove_load_group(&mut self, index: usize) {
        let Some(load) = self.nodal_loads.get(index) else {
            return;
        };
        let (name, group_id, amplitude) =
            (load.name.clone(), load.group_id, load.amplitude.clone());

        self.nodal_loads.retain(|load| {
            load.name != name || load.group_id != group_id || load.amplitude != amplitude
        });
    }

    /// Removes the distributed load at `index`, if present.
    pub fn remove_distributed_load(&mut self, index: usize) {
        if index < self.distributed_loads.len() {
            self.distributed_loads.remove(index);
        }
    }

    pub fn remove_material(&mut self, index: usize) {
        if index < self.materials.len() {
            self.materials.remove(index);
        }
    }

    pub fn remove_section(&mut self, index: usize) {
        if index < self.sections.len() {
            self.sections.remove(index);
        }
    }

    /// Generates `"{prefix}{n}"` for the smallest `n >= 1` not already used
    /// as a name among boundary conditions, loads, or materials (whichever
    /// is relevant for `prefix`) — kept deliberately simple (a linear scan)
    /// since these lists are small (tens of entries, not thousands) even
    /// for a fairly involved hand-built analysis setup.
    pub fn next_auto_name_pub(&self, prefix: &str) -> String {
        self.next_auto_name(prefix)
    }

    fn next_auto_name(&self, prefix: &str) -> String {
        let mut n = 1u32;

        loop {
            let candidate = format!("{prefix}{n}");
            let in_use = self.boundary_conditions.iter().any(|b| b.name == candidate)
                || self.nodal_loads.iter().any(|l| l.name == candidate)
                || self.distributed_loads.iter().any(|d| d.name == candidate)
                || self.materials.iter().any(|m| m.name == candidate)
                || self.sections.iter().any(|s| s.name == candidate);

            if !in_use {
                return candidate;
            }

            n += 1;
        }
    }

    /// Sections that apply to `mesh_index`, in load order.
    pub fn sections_for_mesh(&self, mesh_index: usize) -> impl Iterator<Item = &Section> {
        self.sections
            .iter()
            .filter(move |s| s.mesh_index == mesh_index)
    }

    /// Resolves the section for one element using the same precedence as the bulk lookup.
    pub fn section_for_element(
        &self,
        mesh_index: usize,
        mesh: &crate::FemMesh,
        element: ElementId,
    ) -> Option<&Section> {
        self.sections_for_mesh(mesh_index)
            .filter(|section| {
                section.element_set_name.as_ref().is_none_or(|name| {
                    mesh.element_sets
                        .iter()
                        .find(|set| &set.name == name)
                        .is_some_and(|set| set.elements.contains(&element))
                })
            })
            .max_by_key(|section| section.element_set_name.is_some())
    }

    /// Resolves every [`Section`] for `mesh_index` against `mesh`'s
    /// `element_sets`, producing a per-element lookup.
    ///
    /// A section with `element_set_name: Some(name)` covers exactly the
    /// elements in that named [`crate::FemElementSet`]; a section with
    /// `element_set_name: None` is a "whole mesh" default that fills in
    /// any element not already covered by a more specific section. This
    /// mirrors how FrontISTR `!SECTION,EGRP=...` assignments behave: named
    /// groups take precedence, and at most one un-scoped section acts as
    /// the fallback.
    ///
    /// Built once per mesh (not once per element) since it's an O(sections
    /// + elements) pass — call it from a visualization-rebuild path, not
    /// per-element inside a render loop.
    pub fn build_element_section_map(
        &self,
        mesh_index: usize,
        mesh: &crate::FemMesh,
    ) -> std::collections::HashMap<ElementId, &Section> {
        let mut map = std::collections::HashMap::new();
        let mut whole_mesh_section: Option<&Section> = None;

        for section in self.sections_for_mesh(mesh_index) {
            match &section.element_set_name {
                Some(set_name) => {
                    if let Some(set) = mesh.element_sets.iter().find(|s| &s.name == set_name) {
                        for &element_id in &set.elements {
                            map.insert(element_id, section);
                        }
                    }
                }
                None => {
                    whole_mesh_section = Some(section);
                }
            }
        }

        if let Some(section) = whole_mesh_section {
            for element in &mesh.elements {
                map.entry(element.id).or_insert(section);
            }
        }

        map
    }
}

/// FrontISTR modal response, DYNAMIC (11,2), with a companion eigen solve.
#[derive(Debug, Clone, PartialEq)]
pub struct FrequencyResponse {
    pub start_hz: f64,
    pub end_hz: f64,
    pub samples: u32,
    pub excitation_hz: f64,
    pub start_time: f64,
    pub end_time: f64,
    pub alpha: f64,
    pub beta: f64,
    pub history_samples: u32,
    pub monitor: u32,
    pub first_mode: u32,
    pub last_mode: u32,
    pub loads: Vec<FrequencyLoad>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct FrequencyLoad {
    pub group: String,
    pub case: u8,
    pub dof: u8,
    pub amplitude: f64,
}
impl FrequencyResponse {
    pub fn valid(&self, modes: u32) -> bool {
        [
            self.start_hz,
            self.end_hz,
            self.excitation_hz,
            self.start_time,
            self.end_time,
            self.alpha,
            self.beta,
        ]
        .iter()
        .all(|v| v.is_finite())
            && self.start_hz >= 0.
            && self.end_hz > self.start_hz
            && self.excitation_hz > 0.
            && self.end_time > self.start_time
            && [
                self.samples,
                self.history_samples,
                self.monitor,
                self.first_mode,
                self.last_mode,
            ]
            .iter()
            .all(|v| (1..=i32::MAX as u32).contains(v))
            && self.first_mode <= self.last_mode
            && self.last_mode <= modes
            && !self.loads.is_empty()
            && self.loads.iter().all(|l| {
                (1..=2).contains(&l.case)
                    && (1..=3).contains(&l.dof)
                    && l.amplitude.is_finite()
                    && !l.group.is_empty()
                    && !l.group.contains([',', '#', '!', '\n', '\r'])
            })
    }
}
