//! HEC-MW ASCII result records (v1/v2), following hecmw_result_io_txt.c.
//! Counts, component widths/labels and IDs are explicit; missing values must
//! never turn into plausible zero results when joining MPI partitions.
use bevy::prelude::Vec3;
use fem_core::{ElementId, NodeId, ResultField, StepResult};
use std::{collections::HashMap, str::FromStr};

/// Ordinary numbers are parsed directly; Fortran D exponents need normalization.
pub(crate) fn parse_result_number<T: FromStr>(token: &str) -> Result<T, T::Err> {
    match token.parse() {
        Err(_) if token.contains(['D', 'd']) => token.replace(['D', 'd'], "E").parse(),
        parsed => parsed,
    }
}

#[cfg(test)]
#[path = "native_result_parse_tests.rs"]
mod parse_tests;

#[derive(Clone, Debug, Default)]
struct Block {
    layout: Vec<(String, usize)>,
    values: HashMap<u32, Vec<f32>>,
}

#[derive(Clone, Debug)]
pub struct NativeResult {
    time: Option<f32>,
    frequency_hz: Option<f64>,
    eigenvalue: Option<f64>,
    nodes: Block,
    elements: Block,
}

struct Tokens<'a>(std::str::SplitWhitespace<'a>);
impl<'a> Tokens<'a> {
    fn next(&mut self) -> Result<&'a str, String> {
        self.0
            .next()
            .ok_or_else(|| "Truncated HEC-MW result record".into())
    }
    fn count(&mut self) -> Result<usize, String> {
        let token = self.next()?;
        token
            .parse()
            .map_err(|_| format!("Expected a count/ID, got {token:?}"))
    }
    fn number(&mut self) -> Result<f32, String> {
        let token = self.next()?;
        parse_result_number::<f32>(token)
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| format!("Invalid/non-finite result value {token:?}"))
    }
    fn layout(&mut self, count: usize) -> Result<Vec<(String, usize)>, String> {
        let mut widths = Vec::new();
        for _ in 0..count {
            let width = self.count()?;
            if width == 0 || width > 1024 {
                return Err("Invalid result component width".into());
            }
            widths.push(width);
        }
        let mut layout = Vec::new();
        for width in widths {
            let name = self.next()?.to_string();
            if layout.iter().any(|(n, _)| n == &name) {
                return Err(format!("Duplicate result label {name}"));
            }
            layout.push((name, width));
        }
        Ok(layout)
    }
    fn block(&mut self, count: usize, components: usize) -> Result<Block, String> {
        let layout = self.layout(components)?;
        let width: usize = layout.iter().map(|(_, n)| n).sum();
        let mut block = Block {
            layout,
            ..Default::default()
        };
        if width == 0 {
            return Ok(block);
        }
        for _ in 0..count {
            let id = u32::try_from(self.count()?).map_err(|_| "Result ID exceeds u32")?;
            let mut values = Vec::new();
            for _ in 0..width {
                values.push(self.number()?);
            }
            if block.values.insert(id, values).is_some() {
                return Err(format!("Duplicate result ID {id}"));
            }
        }
        Ok(block)
    }
}

/// Byte boundaries of a whole marker line, including its line ending.
/// Borrow the data/global slices instead of copying the full result file.
fn marker_line(source: &str, marker: &str) -> Option<(usize, usize)> {
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        if line.trim() == marker {
            return Some((start, offset));
        }
    }
    None
}

/// FrontISTR readtemp.f90 uses the sequence of values, not a lookup by ID.
/// Validate the original records before the general RES parser loses their order.
pub(crate) fn validate_temperature_frame(source: &str, mesh: &fem_core::FemMesh) -> Result<(), String> {
    let (_, start) = marker_line(source, "*data").ok_or("Expected ASCII FrontISTR 2.0 RES")?;
    let mut tokens = Tokens(source[start..].split_whitespace());
    let count = tokens.count()?;
    let elements = tokens.count()?;
    if tokens.count()? != 1 || tokens.count()? != 0 || tokens.count()? != 1
        || !tokens.next()?.eq_ignore_ascii_case("TEMPERATURE")
    {
        return Err("Expected exactly one nodal TEMPERATURE scalar".into());
    }
    let used: std::collections::HashSet<_> = mesh.elements.iter()
        .flat_map(|e| e.nodes.iter().copied()).collect();
    if count != used.len() || elements != mesh.elements.len() {
        return Err("Heat RES node or element count differs from the structural mesh".into());
    }
    for node in mesh.nodes.iter().filter(|n| used.contains(&n.id)) {
        let actual = tokens.count()?;
        if actual != node.id.0 as usize {
            return Err(format!("Heat RES node order mismatch: expected {}, found {actual}", node.id.0));
        }
        tokens.number()?;
    }
    NativeResult::parse(source)?;
    Ok(())
}

impl NativeResult {
    pub fn parse(source: &str) -> Result<Self, String> {
        let (header, remainder) = source.split_once('\n').unwrap_or((source, ""));
        let header = header.trim();
        if !header.starts_with("*fstrresult") {
            return Err(
                "Expected FrontISTR ASCII *fstrresult header (binary results are not supported)"
                    .into(),
            );
        }
        let mut time = None;
        let mut frequency_hz = None;
        let mut eigenvalue = None;
        let data = if header.split_whitespace().nth(1).is_some() {
            if header.split_whitespace().nth(1) != Some("2.0") {
                return Err(format!("Unsupported HEC-MW result version: {header}"));
            }
            let (global, global_end) = marker_line(remainder, "*global")
                .ok_or("Missing *global section")?;
            let (data, data_end) = marker_line(remainder, "*data")
                .ok_or("Missing *data section")?;
            if global >= data {
                return Err("Invalid result section order".into());
            }
            let text = &remainder[global_end..data];
            let mut tokens = Tokens(text.split_whitespace());
            let count = tokens.count()?;
            let layout = tokens.layout(count)?;
            for (name, width) in layout {
                if name.eq_ignore_ascii_case("frequency") {
                    let hz: f64 =
                        parse_result_number(tokens.next()?).map_err(|_| "Invalid frequency")?;
                    if width != 1 || !hz.is_finite() || frequency_hz.replace(hz).is_some() {
                        return Err("Expected one finite frequency".into());
                    }
                    continue;
                }
                if name.eq_ignore_ascii_case("EIGENVALUE") {
                    if width != 1 || eigenvalue.is_some() {
                        return Err("EIGENVALUE must be a unique scalar".into());
                    }
                    let token = tokens.next()?;
                    let value: f64 = parse_result_number(token)
                        .map_err(|_| "Invalid EIGENVALUE")?;
                    if !value.is_finite() { return Err("Non-finite EIGENVALUE".into()); }
                    eigenvalue = Some(value);
                    continue;
                }
                for component in 0..width {
                    let value = tokens.number()?;
                    if name.eq_ignore_ascii_case("TOTALTIME") && component == 0 {
                        time = Some(value);
                    }
                }
            }
            if tokens.0.next().is_some() {
                return Err("Extra global result data".into());
            }
            &remainder[data_end..]
        } else {
            remainder
        };
        let mut tokens = Tokens(data.split_whitespace());
        let nodes = tokens.count()?;
        let elements = tokens.count()?;
        let node_components = tokens.count()?;
        let element_components = tokens.count()?;
        let nodes = tokens.block(nodes, node_components)?;
        let elements = tokens.block(elements, element_components)?;
        if tokens.0.next().is_some() {
            return Err("Extra data after HEC-MW result records".into());
        }
        if nodes.layout.is_empty() && elements.layout.is_empty() {
            return Err("No result fields to display".into());
        }
        Ok(Self {
            time,
            frequency_hz,
            eigenvalue,
            nodes,
            elements,
        })
    }

    pub fn merge(&mut self, other: Self) -> Result<(), String> {
        if self.frequency_hz != other.frequency_hz {
            return Err("MPI frequencies disagree".into());
        }
        let a = StepResult {
            eigenvalue: self.eigenvalue,
            ..Default::default()
        };
        let b = StepResult {
            eigenvalue: other.eigenvalue,
            ..Default::default()
        };
        if !a.same_eigenmode(&b) {
            return Err("MPI result eigenvalues disagree".into());
        }
        fn close(a: f32, b: f32) -> bool {
            (a - b).abs() <= 1e-7 + 1e-5 * a.abs().max(b.abs())
        }
        match (self.time, other.time) {
            (Some(a), Some(b)) if close(a, b) => {}
            (None, None) => {}
            _ => return Err("MPI result times disagree".into()),
        }
        for (kind, target, source) in [
            ("node", &mut self.nodes, other.nodes),
            ("element", &mut self.elements, other.elements),
        ] {
            if target.layout != source.layout {
                return Err("MPI result fields disagree".into());
            }
            for (id, values) in source.values {
                if let Some(previous) = target.values.get(&id) {
                    if let Some((i, (a, b))) = previous
                        .iter()
                        .zip(&values)
                        .enumerate()
                        .find(|(_, (a, b))| !close(**a, **b))
                    {
                        return Err(format!(
                            "Conflicting MPI {kind} values at ID {id}, column {i}: {a} / {b}; layout {:?}",
                            target.layout
                        ));
                    }
                } else {
                    target.values.insert(id, values);
                }
            }
        }
        Ok(())
    }

    pub fn retain_owned_elements(
        &mut self,
        ids: &std::collections::HashSet<ElementId>,
    ) -> Result<(), String> {
        if self.elements.layout.is_empty() {
            return Ok(());
        }
        for id in ids {
            if !self.elements.values.contains_key(&id.0) {
                return Err(format!("Missing owned element result {}", id.0));
            }
        }
        self.elements
            .values
            .retain(|id, _| ids.contains(&ElementId(*id)));
        Ok(())
    }

    /// Only unused mesh nodes may be absent. Keep strict ID checks for every
    /// element node; a single MPI rank must not masquerade as a whole result.
    pub fn step_for_mesh(&self, mesh: &fem_core::FemMesh, step: u32) -> Result<StepResult, String> {
        let used: std::collections::HashSet<_> = mesh
            .elements
            .iter()
            .flat_map(|e| e.nodes.iter().copied())
            .collect();
        let nodes: Vec<_> = mesh.nodes.iter().map(|n| n.id).collect();
        let elements: Vec<_> = mesh.elements.iter().map(|e| e.id).collect();
        self.step_with_mesh_ids(&nodes, &elements, &used, step)
    }

    /// Preserves mesh order and marks only omitted, unused nodes as unavailable.
    pub fn step_with_mesh_ids(
        &self,
        nodes: &[NodeId],
        elements: &[ElementId],
        used_nodes: &std::collections::HashSet<NodeId>,
        step: u32,
    ) -> Result<StepResult, String> {
        if self.nodes.layout.is_empty() {
            return self.step(nodes, elements, step);
        }
        let indices: Vec<_> = nodes.iter().enumerate()
            .filter(|(_, id)| used_nodes.contains(id) || self.nodes.values.contains_key(&id.0))
            .map(|(index, _)| index)
            .collect();
        if indices.len() == nodes.len() {
            return self.step(nodes, elements, step);
        }
        let present: Vec<_> = indices.iter().map(|&index| nodes[index]).collect();
        let mut result = self.step(&present, elements, step)?;
        for field in &mut result.fields {
            match field {
                ResultField::NodeScalar { values, .. } => {
                    let mut expanded = vec![f32::NAN; nodes.len()];
                    for (&index, &value) in indices.iter().zip(values.iter()) {
                        expanded[index] = value;
                    }
                    *values = expanded;
                }
                ResultField::NodeVector { values, .. } => {
                    let mut expanded = vec![Vec3::splat(f32::NAN); nodes.len()];
                    for (&index, &value) in indices.iter().zip(values.iter()) {
                        expanded[index] = value;
                    }
                    *values = expanded;
                }
                _ => {}
            }
        }
        Ok(result)
    }

    pub fn step(
        &self,
        nodes: &[NodeId],
        elements: &[ElementId],
        step: u32,
    ) -> Result<StepResult, String> {
        let mut result = self.nodal_step(nodes, step)?;
        if !self.elements.layout.is_empty() {
            for id in elements {
                if !self.elements.values.contains_key(&id.0) {
                    return Err(format!("Missing result for element {}", id.0));
                }
            }
        }
        let mut offset = 0;
        for (name, width) in self.elements.layout.iter().filter(|_| !elements.is_empty()) {
            for component in 0..*width {
                // Prefix prevents collisions with a nodal field of the same name.
                let label = if *width == 1 {
                    format!("{name} (element)")
                } else {
                    format!("{name}[{}] (element)", component + 1)
                };
                result.fields.push(ResultField::ElementScalar {
                    name: label,
                    values: elements
                        .iter()
                        .map(|id| self.elements.values[&id.0][offset + component])
                        .collect(),
                    min: self
                        .elements
                        .values
                        .values()
                        .map(|v| v[offset + component])
                        .fold(f32::INFINITY, f32::min),
                    max: self
                        .elements
                        .values
                        .values()
                        .map(|v| v[offset + component])
                        .fold(f32::NEG_INFINITY, f32::max),
                });
            }
            offset += width;
        }
        Ok(result)
    }

    /// Drop ghost copies, using the distributed mesh's owner rank (not file
    /// order or averaging). Each owned node must have a result record.
    pub fn retain_owned_nodes(
        &mut self,
        ids: &std::collections::HashSet<NodeId>,
    ) -> Result<(), String> {
        if self.nodes.layout.is_empty() {
            return Ok(());
        }
        for id in ids {
            if !self.nodes.values.contains_key(&id.0) {
                return Err(format!("Missing owned node result {}", id.0));
            }
        }
        self.nodes.values.retain(|id, _| ids.contains(&NodeId(*id)));
        Ok(())
    }

    /// Every requested node must be present. Range caches use the entire
    /// merged result so equal colors mean equal values across assembly parts.
    pub fn nodal_step(&self, node_ids: &[NodeId], step: u32) -> Result<StepResult, String> {
        for id in node_ids.iter().filter(|_| !self.nodes.layout.is_empty()) {
            if !self.nodes.values.contains_key(&id.0) {
                return Err(format!("Missing result for node {}", id.0));
            }
        }
        let mut fields = Vec::new();
        let mut offset = 0;
        for (name, width) in &self.nodes.layout {
            let displacement = name.eq_ignore_ascii_case("DISPLACEMENT");
            let vector_field = displacement
                || ["VELOCITY", "ACCELERATION", "REACTION_FORCE", "ROTATION"]
                    .iter()
                    .any(|label| name.eq_ignore_ascii_case(label));
            if vector_field && *width >= 2 {
                let vector = |v: &Vec<f32>| {
                    Vec3::new(
                        v[offset],
                        v[offset + 1],
                        if *width >= 3 { v[offset + 2] } else { 0.0 },
                    )
                };
                fields.push(ResultField::NodeVector {
                    name: if displacement {
                        "Displacement".into()
                    } else {
                        name.clone()
                    },
                    values: node_ids
                        .iter()
                        .map(|id| vector(&self.nodes.values[&id.0]))
                        .collect(),
                    min_mag: self
                        .nodes
                        .values
                        .values()
                        .map(|v| vector(v).length())
                        .fold(f32::INFINITY, f32::min),
                    max_mag: self
                        .nodes
                        .values
                        .values()
                        .map(|v| vector(v).length())
                        .fold(0.0, f32::max),
                });
            }
            // Components remain named; stress components are never guessed
            // to be displacements or eigenmodes based on column count.
            for component in 0..*width {
                let label = if *width == 1 {
                    name.clone()
                } else {
                    format!("{name}[{}]", component + 1)
                };
                fields.push(ResultField::NodeScalar {
                    name: label,
                    values: node_ids
                        .iter()
                        .map(|id| self.nodes.values[&id.0][offset + component])
                        .collect(),
                    min: self
                        .nodes
                        .values
                        .values()
                        .map(|v| v[offset + component])
                        .fold(f32::INFINITY, f32::min),
                    max: self
                        .nodes
                        .values
                        .values()
                        .map(|v| v[offset + component])
                        .fold(f32::NEG_INFINITY, f32::max),
                });
            }
            offset += width;
        }
        Ok(StepResult {
            step,
            time: self.time.unwrap_or(0.0),
            frequency_hz: self.frequency_hz,
            eigenvalue: self.eigenvalue,
            fields,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: &str = "*fstrresult 2.0\n*comment\nstatic\n*global\n1\n1\nTOTALTIME\n1.25D+0\n*data\n2 1\n2 1\n3 1\nDISPLACEMENT\nMISES\n10\n1 2 3 9\n20\n4 5 6 10\n1\nElementMISES\n50\n8\n";
    #[test]
    fn eigen_metadata_precision_and_mpi_consistency() {
        let source = A.replace("TOTALTIME\n1.25D+0", "EIGENVALUE\n7.8306921036862833D+006");
        let raw = NativeResult::parse(&source).unwrap();
        assert_eq!(raw.eigenvalue,Some(7.8306921036862833e6));
        raw.clone().merge(raw.clone()).unwrap();
        assert!(raw.clone().merge(NativeResult::parse(A).unwrap()).is_err());
        assert!(raw.clone().merge(NativeResult::parse(&source.replace("7.8306921036862833D+006", "42")).unwrap()).is_err());
        for value in ["NaN", "inf", "bad"] {
            assert!(NativeResult::parse(&source.replace("7.8306921036862833D+006",value)).is_err());
        }
        assert!(NativeResult::parse(&source.replace("1\n1\nEIGENVALUE", "1\n2\nEIGENVALUE")).is_err());
        assert!(NativeResult::parse(&source.replace("1\n1\nEIGENVALUE\n7.8306921036862833D+006", "2\n1 1\nEIGENVALUE EIGENVALUE\n1 1")).is_err());
    }
    #[test]
    fn element_fields_keep_ids_components_and_owner_values() {
        let raw = NativeResult::parse(A).unwrap();
        let step = raw
            .step(&[NodeId(20), NodeId(10)], &[ElementId(50)], 7)
            .unwrap();
        let ResultField::ElementScalar {
            values, min, max, ..
        } = step.field_by_name("ElementMISES (element)").unwrap()
        else {
            panic!()
        };
        assert_eq!(values, &[8.0]);
        assert_eq!((*min, *max), (8.0, 8.0));
        assert!(raw.step(&[], &[ElementId(99)], 7).is_err());
        let mut owner = NativeResult::parse(A).unwrap();
        let mut ghost = NativeResult::parse(&A.replace("50\n8", "50\n99")).unwrap();
        owner
            .retain_owned_elements(&[ElementId(50)].into())
            .unwrap();
        ghost
            .retain_owned_elements(&std::collections::HashSet::new())
            .unwrap();
        owner.merge(ghost).unwrap();
        let raw =
            NativeResult::parse("*fstrresult\n0 2\n0 1\n2\nCUSTOM\n50\n1 2\n60\n3 4\n").unwrap();
        let step = raw.step(&[], &[ElementId(60), ElementId(50)], 0).unwrap();
        let ResultField::ElementScalar { values, .. } =
            step.field_by_name("CUSTOM[2] (element)").unwrap()
        else {
            panic!()
        };
        assert_eq!(values, &[4.0, 2.0]);
    }
    #[test]
    fn native_counts_wrapped_values_labels_and_ids() {
        let raw = NativeResult::parse(A).unwrap();
        let step = raw.nodal_step(&[NodeId(20), NodeId(10)], 7).unwrap();
        assert_eq!(step.time, 1.25);
        let ResultField::NodeVector { values, .. } = &step.fields[0] else {
            panic!()
        };
        assert_eq!(values[0], Vec3::new(4.0, 5.0, 6.0));
        assert!(step.field_by_name("MISES").is_some());
        assert!(raw.nodal_step(&[NodeId(30)], 1).is_err());
        assert!(NativeResult::parse(&A.replace("4 5 6 10", "4 bad 6 10")).is_err());
        assert!(NativeResult::parse(A.trim_end_matches("8\n")).is_err());
    }
    #[test]
    fn partitions_merge_without_inventing_missing_values() {
        let mut a = NativeResult::parse(A).unwrap();
        a.merge(NativeResult::parse(A).unwrap()).unwrap();
        assert!(
            a.merge(NativeResult::parse(&A.replace("1 2 3 9", "9 2 3 9")).unwrap())
                .is_err()
        );
        let b = NativeResult::parse("*fstrresult\n1 0\n1 0\n1\nTEMPERATURE\n5\n300\n").unwrap();
        assert!(b.nodal_step(&[NodeId(5)], 1).is_ok());
    }

    #[test]
    fn owner_values_override_different_ghost_copies_without_averaging() {
        let mut a = NativeResult::parse(A).unwrap();
        let mut b = NativeResult::parse(
            &A.replace("1 2 3 9", "99 2 3 9")
                .replace("4 5 6 10", "8 5 6 10"),
        )
        .unwrap();
        assert!(a.retain_owned_nodes(&[NodeId(99)].into()).is_err());
        a.retain_owned_nodes(&[NodeId(10)].into()).unwrap();
        b.retain_owned_nodes(&[NodeId(20)].into()).unwrap();
        a.merge(b).unwrap();
        let step = a.nodal_step(&[NodeId(10), NodeId(20)], 1).unwrap();
        let ResultField::NodeVector { values, .. } = &step.fields[0] else {
            panic!()
        };
        assert_eq!(values[0].x, 1.0);
        assert_eq!(values[1].x, 8.0);
    }
}
