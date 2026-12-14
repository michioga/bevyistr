//! Standalone VTK result geometry, never installed into the pre-model.
use crate::result_series::{
    FrameFiles, FrameProgress, FrameSelection, detect_result_series, read_ordered_frames,
    selected_vtk_frame,
};
use crate::vtk_partitions::PieceGeometry;
use crate::vtu::{VtuPiece, attr_value, parse_vtu_piece, section};
use fem_core::{
    ElementId, ElementType, FemElement, FemModel, FemNode, NodeId, ResultField, StepResult,
};
use std::path::Path;

pub struct ResultScene {
    pub model: FemModel,
    pub steps: Vec<Vec<StepResult>>,
}

fn parse_piece_data(piece: &VtuPiece) -> Result<(PieceGeometry, StepResult), String> {
    let source = piece.source;
    for tag in ["PointData", "CellData"] {
        if let Some(block) = section(source, tag).map_err(|e| e.to_string())? {
            for tail in block.split("<DataArray").skip(1) {
                let header = tail.split('>').next().ok_or("Invalid DataArray header")?;
                if attr_value(header, "Name") == Some("vtkGhostType")
                    && attr_value(header, "NumberOfComponents").unwrap_or("1") != "1"
                {
                    return Err("vtkGhostType must have one component".into());
                }
            }
        }
    }
    let header = source
        .split("<Piece ")
        .nth(1)
        .and_then(|s| s.split('>').next())
        .ok_or("Missing Piece")?;
    let point_count = attr_value(header, "NumberOfPoints")
        .ok_or("Missing NumberOfPoints")?
        .parse::<usize>()
        .map_err(|_| "Invalid NumberOfPoints")?;
    let cell_count = attr_value(header, "NumberOfCells")
        .ok_or("Missing NumberOfCells")?
        .parse::<usize>()
        .map_err(|_| "Invalid NumberOfCells")?;
    if point_count > u32::MAX as usize || cell_count > u32::MAX as usize {
        return Err("VTK local IDs exceed 32-bit range".into());
    }
    let point_block = section(source, "Points")
        .map_err(|e| e.to_string())?
        .ok_or("Missing Points")?;
    let coords = piece
        .arrays(point_block, Some("Coordinates"))
        .map_err(|e| e.to_string())?;
    let [coords] = coords.as_slice() else {
        return Err("Expected one coordinate array".into());
    };
    if coords.n_comp != 3 || coords.values.len() % 3 != 0 {
        return Err("Invalid coordinates".into());
    }
    if coords.values.len() / 3 != point_count {
        return Err("NumberOfPoints disagrees with coordinates".into());
    }
    let nodes: Vec<_> = coords
        .values
        .chunks_exact(3)
        .enumerate()
        .map(|(i, p)| FemNode::from_xyz(NodeId(i as u32), p[0], p[1], p[2]))
        .collect();
    let cells = section(source, "Cells")
        .map_err(|e| e.to_string())?
        .ok_or("Missing Cells")?;
    let connectivity = piece
        .integers(cells, "connectivity")
        .map_err(|e| e.to_string())?;
    let offsets = piece
        .integers(cells, "offsets")
        .map_err(|e| e.to_string())?;
    let types = piece.integers(cells, "types").map_err(|e| e.to_string())?;
    if offsets.len() != types.len()
        || types.len() != cell_count
        || offsets.last().copied().unwrap_or(0) != connectivity.len()
    {
        return Err("Invalid VTK cell offsets/count".into());
    }
    let mut elements = Vec::new();
    let mut start = 0;
    for (i, (&end, &kind)) in offsets.iter().zip(&types).enumerate() {
        let ty = match kind {
            3 => ElementType::Rod2,
            5 => ElementType::Tri3,
            9 => ElementType::Quad4,
            10 => ElementType::Tet4,
            12 => ElementType::Hex8,
            13 => ElementType::Prism6,
            21 => ElementType::Rod3,
            22 => ElementType::Tri6,
            23 => ElementType::Quad8,
            24 => ElementType::Tet10,
            25 => ElementType::Hex20,
            26 => ElementType::Prism15,
            28 => ElementType::ShellQuad9,
            _ => {
                return Err(format!(
                    "Unsupported VTK cell type {kind}; no partial model was loaded"
                ));
            }
        };
        let cell = connectivity
            .get(start..end)
            .ok_or("Invalid connectivity offsets")?;
        if Some(cell.len()) != ty.node_count() || cell.iter().any(|&id| id >= nodes.len()) {
            return Err("Invalid VTK cell connectivity".into());
        }
        let mut ids: Vec<_> = cell.iter().map(|&id| NodeId(id as u32)).collect();
        if kind == 24 {
            // Invert FrontISTR's table342 permutation.
            ids[4] = NodeId(cell[5] as u32);
            ids[5] = NodeId(cell[6] as u32);
            ids[6] = NodeId(cell[4] as u32);
        }
        elements.push(FemElement {
            id: ElementId(i as u32),
            element_type: ty,
            nodes: ids,
        });
        start = end;
    }
    let ids = nodes.iter().map(|n| n.id).collect::<Vec<_>>();
    let mut step = parse_vtu_piece(piece, &ids).map_err(|e| e.to_string())?;
    if let Some(block) = section(source, "CellData").map_err(|e| e.to_string())? {
        for raw in piece.arrays(block, None).map_err(|e| e.to_string())? {
            if raw.values.len() != elements.len() * raw.n_comp {
                return Err(format!("Invalid cell field {}", raw.name));
            }
            for c in 0..raw.n_comp {
                let values: Vec<_> = raw.values.chunks_exact(raw.n_comp).map(|v| v[c]).collect();
                let name = if raw.n_comp == 1 {
                    format!("{} (element)", raw.name)
                } else {
                    format!("{}[{}] (element)", raw.name, c + 1)
                };
                let min = values.iter().copied().fold(f32::INFINITY, f32::min);
                let max = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                step.fields.push(ResultField::ElementScalar {
                    name,
                    values,
                    min,
                    max,
                });
            }
        }
    }
    crate::vtk_partitions::filter_ghosts(PieceGeometry { nodes, elements }, step)
}

#[cfg(test)]
fn parse_scene_piece(source: &str) -> Result<(fem_core::FemMesh, StepResult), String> {
    let piece = VtuPiece::decode(source.as_bytes()).map_err(|e| e.to_string())?;
    let (geometry, step) = parse_piece_data(&piece)?;
    Ok((geometry.into_mesh(), step))
}

fn read_parts(path: &Path) -> Result<Vec<(PieceGeometry, StepResult)>, String> {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pvtu"))
    {
        let source = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let pieces: Vec<_> = source
            .split("<Piece ")
            .skip(1)
            .map(|s| {
                s.split('>')
                    .next()
                    .and_then(|s| attr_value(s, "Source"))
                    .filter(|s| !s.is_empty())
                    .ok_or("PVTU piece is missing Source")
            })
            .collect::<Result<_, _>>()?;
        if pieces.is_empty() {
            return Err("PVTU has no pieces".into());
        }
        let mut seen = std::collections::HashSet::new();
        let wrapper_time = vtk_time(&source)?;
        let wrapper_eigen = crate::vtu::eigenvalue(&source).map_err(|e| e.to_string())?;
        pieces
            .iter()
            .map(|s| {
                let file = path.parent().unwrap_or(Path::new(".")).join(s);
                let resolved = file
                    .canonicalize()
                    .map_err(|e| format!("{}: {e}", file.display()))?;
                if !seen.insert(resolved) {
                    return Err(format!("Duplicate PVTU piece reference: {s}"));
                }
                let bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
                let piece = VtuPiece::decode(&bytes).map_err(|e| format!("{s}: {e}"))?;
                let (mesh, mut step) = parse_piece_data(&piece).map_err(|e| format!("{s}: {e}"))?;
                crate::vtu::apply_wrapper_eigenvalue(wrapper_eigen, &mut step).map_err(|e| format!("{s}: {e}"))?;
                if let Some(time) = wrapper_time {
                    if vtk_time(piece.source)?
                        .is_some_and(|t| (t - time).abs() > 1e-6 * time.abs().max(1.0))
                    {
                        return Err(format!("{s}: TimeValue disagrees with PVTU"));
                    }
                    step.time = time;
                }
                Ok((mesh, step))
            })
            .collect()
    } else {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let piece = VtuPiece::decode(&bytes).map_err(|e| e.to_string())?;
        Ok(vec![parse_piece_data(&piece)?])
    }
}

fn vtk_time(source: &str) -> Result<Option<f32>, String> {
    crate::vtu::metadata_time(source).map_err(|e| e.to_string())
}

pub fn load_scene(path: &Path) -> Result<ResultScene, String> {
    load_scene_frames(path, FrameSelection::All, |_, _| {})
}

/// Load the chosen VTK frame or the complete series. Count a frame after all
/// its pieces and their geometry have been validated.
pub fn load_scene_frames(
    path: &Path,
    selection: FrameSelection,
    mut progress: impl FnMut(usize, usize),
) -> Result<ResultScene, String> {
    try_load_scene_frames(path, selection, |frame| {
        progress(frame.completed, frame.total);
        Ok(())
    })
}

/// As in [load_scene_frames], but a progress error stops further batches
/// without returning a partial scene.
pub fn try_load_scene_frames(
    path: &Path,
    selection: FrameSelection,
    progress: impl FnMut(FrameProgress) -> Result<(), String>,
) -> Result<ResultScene, String> {
    try_load_scene_frames_with_files(path, selection, progress).map(|(scene, _)| scene)
}

/// Return the actual frame files, including PVTU wrappers resolved from VTU pieces.
pub fn try_load_scene_frames_with_files(
    path: &Path,
    selection: FrameSelection,
    mut progress: impl FnMut(FrameProgress) -> Result<(), String>,
) -> Result<(ResultScene, FrameFiles), String> {
    let files = match selection {
        FrameSelection::All => detect_result_series(path),
        FrameSelection::Selected => vec![selected_vtk_frame(path)],
    };
    progress(FrameProgress::at(&files, 0))?;
    let mut scene: Option<ResultScene> = None;
    read_ordered_frames(
        &files,
        |(number, file)| {
            let mut parts = read_parts(file).map_err(|e| format!("{}: {e}", file.display()))?;
            crate::vtk_partitions::validate_and_share_ranges(&mut parts)
                .map_err(|e| format!("{}: {e}", file.display()))?;
            if parts.iter().all(|(m, _)| m.elements.is_empty()) {
                return Err("No visible VTK cells after ghost filtering".into());
            }
            Ok((*number, parts))
        },
        |index, (number, parts)| {
            if let Some(scene) = &mut scene {
                if scene.model.meshes.len() != parts.len() {
                    return Err("VTK piece count changes across steps".into());
                }
                for (i, (mesh, mut step)) in parts.into_iter().enumerate() {
                    let original = &scene.model.meshes[i];
                    if original.nodes != mesh.nodes || original.elements != mesh.elements {
                        return Err(
                            "VTK geometry/topology changes across steps; load a fixed-mesh series"
                                .into(),
                        );
                    }
                    step.step = number;
                    scene.steps[i].push(step);
                }
            } else {
                let mut model = FemModel::default();
                let mut steps = Vec::with_capacity(parts.len());
                for (i, (mesh, mut step)) in parts.into_iter().enumerate() {
                    // Only the first frame builds topology after ghost filtering.
                    let mesh = mesh.into_mesh();
                    model.parts.push(fem_core::Part::from_mesh(
                        format!("VTK piece {} (local IDs)", i + 1),
                        i,
                        &mesh,
                    ));
                    model.meshes.push(mesh);
                    step.step = number;
                    steps.push(vec![step]);
                }
                scene = Some(ResultScene { model, steps });
            }
            progress(FrameProgress::at(&files, index + 1))
        },
    )?;
    Ok((scene.ok_or("No result steps")?, FrameFiles::single_rank(files)))
}

#[cfg(test)]
#[path = "vtk_partitions_tests.rs"]
mod partition_tests;

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> String {
        "<VTKFile><UnstructuredGrid><Piece NumberOfPoints=\"4\" NumberOfCells=\"1\"><Points><DataArray NumberOfComponents=\"3\">0 0 0 1 0 0 0 1 0 0 0 1</DataArray></Points><Cells><DataArray Name=\"connectivity\">0 1 2 3</DataArray><DataArray Name=\"offsets\">4</DataArray><DataArray Name=\"types\">10</DataArray></Cells><PointData><DataArray Name=\"TEMP\">10 20 30 40</DataArray></PointData><CellData><DataArray Name=\"Damage\">0.2</DataArray></CellData></Piece></UnstructuredGrid></VTKFile>".into()
    }
    #[test]
    fn standalone_geometry_and_point_cell_fields() {
        let (mesh, step) = parse_scene_piece(&fixture()).unwrap();
        assert_eq!(mesh.nodes.len(), 4);
        assert_eq!(mesh.elements.len(), 1);
        assert_eq!(mesh.cached_boundary_faces().len(), 4);
        assert!(step.field_by_name("TEMP").is_some());
        assert!(step.field_by_name("Damage (element)").is_some());
        assert!(
            parse_scene_piece(&fixture().replace("0 1 2 3</DataArray>", "0 1 2 99</DataArray>"))
                .is_err()
        );
        assert!(
            parse_scene_piece(&fixture().replace(">10</DataArray>", ">42</DataArray>")).is_err()
        );
    }
    #[test]
    fn standalone_raw_vtu_and_multiple_binary_pvtu_pieces_load() {
        let dir = tempfile::tempdir().unwrap();
        let xml = fixture()
            .replace(
                "<VTKFile>",
                "<VTKFile byte_order=\"LittleEndian\" header_type=\"UInt32\">",
            )
            .replace(
                "<DataArray Name=\"TEMP\">10 20 30 40</DataArray>",
                "<DataArray Name=\"TEMP\" type=\"Float32\" format=\"appended\" offset=\"0\"/>",
            )
            .replace("</VTKFile>", "<AppendedData encoding=\"raw\">\n _");
        for (filename, temperature) in [("first.vtu", 10.0_f32), ("second.vtu", 30.0_f32)] {
            let mut piece = xml.clone().into_bytes();
            piece.extend(16_u32.to_le_bytes());
            for _ in 0..4 {
                piece.extend(temperature.to_le_bytes());
            }
            piece.extend(b"</AppendedData>\n</VTKFile>\n");
            let file = dir.path().join(filename);
            std::fs::write(&file, piece).unwrap();
            let scene = load_scene(&file).unwrap();
            assert_eq!(scene.model.meshes[0].elements.len(), 1);
        }
        let wrapper = dir.path().join("both.pvtu");
        std::fs::write(
            &wrapper,
            concat!(
                "<VTKFile><PUnstructuredGrid>",
                "<Piece Source=\"first.vtu\"/><Piece Source=\"second.vtu\"/>",
                "</PUnstructuredGrid></VTKFile>",
            ),
        )
        .unwrap();
        let scene = load_scene(&wrapper).unwrap();
        assert_eq!(scene.model.meshes.len(), 2);
        for (steps, expected) in scene.steps.iter().zip([10.0, 30.0]) {
            let Some(ResultField::NodeScalar {
                values, min, max, ..
            }) = steps[0].field_by_name("TEMP")
            else {
                panic!("missing temperature");
            };
            assert_eq!(values, &[expected; 4]);
            assert_eq!((*min, *max), (10.0, 30.0));
        }
    }

    #[test]
    #[ignore = "Requires BEVYISTR_TUTORIAL_DIR; standalone opening without pre-model"]
    fn tutorial_standalone_vtk_scene() {
        let root = std::path::PathBuf::from(std::env::var_os("BEVYISTR_TUTORIAL_DIR").unwrap());
        for (file, nodes, elements) in [
            ("01_elastic_hinge/hinge_vis_psf.0001.pvtu", 84056, 49871),
            ("19_conrod/vis_out/conrod_psf.0001.pvtu", 94047, 56115),
            ("16_heat_block/block_vis_psf.0001.pvtu", 37386, 32160),
        ] {
            let scene = load_scene(&root.join(file)).unwrap();
            assert_eq!(scene.model.meshes.len(), 1);
            assert_eq!(scene.model.meshes[0].nodes.len(), nodes);
            assert_eq!(scene.model.meshes[0].elements.len(), elements);
            assert!(!scene.model.meshes[0].cached_boundary_faces().is_empty());
            assert!(!scene.steps[0].is_empty());
            if !file.contains("heat") {
                assert_eq!(scene.steps[0].len(), 2);
            }
        }
    }
}
