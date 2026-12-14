//! Discover temporal files without confusing a VTK/MPI rank with a step.
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Debug, PartialEq)]
enum Pattern {
    Native { base: String },
    Vtk { base: String, extension: String },
}

fn pattern(name: &str) -> Option<(Pattern, u32)> {
    let (stem, extension) = name.rsplit_once('.')?;
    if extension.eq_ignore_ascii_case("pvtu") || extension.eq_ignore_ascii_case("vtu") {
        let (base, step) = stem.rsplit_once('.')?;
        return Some((
            Pattern::Vtk {
                base: base.into(),
                extension: extension.to_ascii_lowercase(),
            },
            step.parse().ok()?,
        ));
    }
    let (_, rank) = stem.rsplit_once(".res.")?;
    rank.parse::<u32>().ok()?;
    Some((
        Pattern::Native { base: stem.into() },
        extension.parse().ok()?,
    ))
}

fn frontistr_piece_folder(path: &Path) -> Option<(&Path, &str)> {
    let dir = path.parent()?;
    let folder = dir.file_name()?.to_str()?;
    let name = path.file_name()?.to_str()?;
    name.strip_prefix(&format!("{folder}."))
        .and_then(|tail| tail.strip_suffix(".vtu"))?
        .parse::<u32>()
        .ok()?;
    Some((dir, folder))
}

fn referenced_piece_wrapper(path: &Path, directory: &Path, folder: &str) -> Option<PathBuf> {
    let wrapper = directory.with_file_name(format!("{folder}.pvtu"));
    let source = std::fs::read_to_string(&wrapper).ok()?;
    let selected = path.canonicalize().ok()?;
    let parent = wrapper.parent().unwrap_or(Path::new("."));
    let references_selected = source
        .split("Source=\"")
        .skip(1)
        .filter_map(|tail| tail.split('"').next())
        .any(|source| parent.join(source).canonicalize().is_ok_and(|piece| piece == selected));
    references_selected.then_some(wrapper)
}

/// The requested output number, not its ordinal in the sparse timeline.
pub fn selected_step_number(path: &Path) -> Option<u32> {
    if let Some((_, folder)) = frontistr_piece_folder(path) {
        return folder.rsplit('.').next()?.parse().ok();
    }
    pattern(path.file_name()?.to_str()?).map(|(_, step)| step)
}

/// Select the whole frame when opening any piece referenced by its wrapper.
pub(crate) fn selected_vtk_frame(path: &Path) -> (u32, PathBuf) {
    let file = frontistr_piece_folder(path)
        .and_then(|(directory, folder)| referenced_piece_wrapper(path, directory, folder))
        .unwrap_or_else(|| path.into());
    (selected_step_number(path).unwrap_or(0), file)
}

/// Sparse output numbers are sorted numerically, never assumed contiguous.
/// FrontISTR piece VTUs prefer their PVTU wrapper when it references this
/// exact piece. Rank files must never be mistaken for time steps.
pub fn detect_result_series(path: &Path) -> Vec<(u32, PathBuf)> {
    if let Some((directory, folder)) = frontistr_piece_folder(path) {
        if let Some(wrapper) = referenced_piece_wrapper(path, directory, folder) {
            return detect_result_series(&wrapper);
        }
        return vec![(selected_step_number(path).unwrap_or(0), path.into())];
    }
    let Some((expected, selected_step)) =
        path.file_name().and_then(|s| s.to_str()).and_then(pattern)
    else {
        return vec![(0, path.into())];
    };
    let parent = path.parent().unwrap_or(Path::new("."));
    let mut candidates = Vec::new();
    let mut directories = vec![parent.to_owned()];
    if matches!(expected, Pattern::Native { .. })
        && parent.file_name().and_then(|s| s.to_str())
            == Some(format!("STEP{selected_step}").as_str())
    {
        if let Some(root) = parent.parent() {
            if let Ok(entries) = root.read_dir() {
                directories = entries
                    .flatten()
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                    .filter(|e| {
                        e.file_name()
                            .to_str()
                            .and_then(|s| s.strip_prefix("STEP"))
                            .is_some_and(|s| s.parse::<u32>().is_ok())
                    })
                    .map(|e| e.path())
                    .collect();
            }
        }
    }
    for dir in directories {
        if let Ok(entries) = dir.read_dir() {
            for entry in entries
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            {
                if let Some((found, step)) = entry.file_name().to_str().and_then(pattern) {
                    if found == expected {
                        candidates.push((step, entry.path()));
                    }
                }
            }
        }
    }
    candidates.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    if candidates.is_empty() {
        vec![(selected_step, path.into())]
    } else {
        candidates
    }
}

/// Do not install a partially loaded series after a failure.
pub fn load_mesh_result_series(
    path: &Path,
    mesh: &fem_core::FemMesh,
) -> Result<Vec<fem_core::StepResult>, String> {
    load_mesh_result_frames(path, mesh, FrameSelection::All, |_, _| {})
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FrameSelection {
    All,
    Selected,
}

/// Counts validated frames, including all MPI ranks or VTK pieces in each.
/// Parallel readers report the first outstanding step in timeline order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameProgress {
    pub completed: usize,
    pub total: usize,
    pub reading_step: Option<u32>,
}

impl FrameProgress {
    pub(crate) fn at<T>(frames: &[(u32, T)], completed: usize) -> Self {
        Self {
            completed,
            total: frames.len(),
            reading_step: frames.get(completed).map(|frame| frame.0),
        }
    }
}

/// Decode a few frames concurrently and commit them in timeline order.
pub(crate) fn read_ordered_frames<F: Sync, T: Send>(
    frames: &[F],
    load: impl Fn(&F) -> Result<T, String> + Sync,
    mut accept: impl FnMut(usize, T) -> Result<(), String>,
) -> Result<(), String> {
    let workers = std::thread::available_parallelism()
        .map_or(1, |count| count.get().saturating_sub(1).clamp(1, 4));
    let mut index = 0;
    for batch in frames.chunks(workers) {
        if let [frame] = batch {
            accept(index, load(frame)?)?;
            index += 1;
            continue;
        }
        // Joining in source order makes progress and error selection deterministic.
        std::thread::scope(|scope| -> Result<(), String> {
            let load = &load;
            let jobs: Vec<_> = batch
                .iter()
                .map(|input| {
                    std::thread::Builder::new()
                        .spawn_scoped(scope, move || load(input))
                        .ok()
                })
                .collect();
            for (job, input) in jobs.into_iter().zip(batch) {
                let loaded = match job {
                    Some(job) => job
                        .join()
                        .map_err(|_| "Result frame reader stopped unexpectedly")?,
                    None => load(input),
                };
                accept(index, loaded?)?;
                index += 1;
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// Read the whole timeline or just the selected output step. An MPI step
/// always includes every rank. Progress counts complete, validated steps.
pub fn load_mesh_result_frames(
    path: &Path,
    mesh: &fem_core::FemMesh,
    selection: FrameSelection,
    mut progress: impl FnMut(usize, usize),
) -> Result<Vec<fem_core::StepResult>, String> {
    try_load_mesh_result_frames(path, mesh, selection, |frame| {
        progress(frame.completed, frame.total);
        Ok(())
    })
}

/// One actual input path per frame, in timeline order. For MPI the path
/// identifies the selected rank, while each frame combines all ranks.
#[derive(Debug)]
pub struct FrameFiles {
    pub paths: Vec<PathBuf>,
    pub ranks: usize,
}

impl FrameFiles {
    pub(crate) fn single_rank(files: Vec<(u32, PathBuf)>) -> Self {
        Self {
            paths: files.into_iter().map(|(_, path)| path).collect(),
            ranks: 1,
        }
    }
}

/// As in [load_mesh_result_frames], but a progress error stops further batches
/// and discards the partial series. Already started reads may finish.
pub fn try_load_mesh_result_frames(
    path: &Path,
    mesh: &fem_core::FemMesh,
    selection: FrameSelection,
    progress: impl FnMut(FrameProgress) -> Result<(), String>,
) -> Result<Vec<fem_core::StepResult>, String> {
    try_load_mesh_result_frames_with_files(path, mesh, selection, progress).map(|(steps, _)| steps)
}

/// Keep the exact filenames discovered by the reader, including sparse or padded steps.
pub fn try_load_mesh_result_frames_with_files(
    path: &Path,
    mesh: &fem_core::FemMesh,
    selection: FrameSelection,
    mut progress: impl FnMut(FrameProgress) -> Result<(), String>,
) -> Result<(Vec<fem_core::StepResult>, FrameFiles), String> {
    if let Some(steps) = load_distributed_series(path, mesh, selection, &mut progress)? {
        return Ok(steps);
    }
    let files = match selection {
        FrameSelection::All => detect_result_series(path),
        FrameSelection::Selected => vec![(selected_step_number(path).unwrap_or(0), path.into())],
    };
    if files.windows(2).any(|p| p[0].0 == p[1].0) {
        return Err("Ambiguous duplicate result steps".into());
    }
    progress(FrameProgress::at(&files, 0))?;
    let mut steps = Vec::with_capacity(files.len());
    read_ordered_frames(
        &files,
        |(number, file)| {
            let result = if file
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("vtu") || s.eq_ignore_ascii_case("pvtu"))
            {
                crate::vtu::load_vtu_for_mesh(file, mesh)
                    .map(|mut step| {
                        step.step = *number;
                        step
                    })
                    .map_err(|e| e.to_string())
            } else {
                std::fs::read_to_string(file)
                    .map_err(|e| e.to_string())
                    .and_then(|source| {
                        if source.trim_start().starts_with("*fstrresult") {
                            crate::native_result::NativeResult::parse(source.trim_start())?
                                .step_for_mesh(mesh, *number)
                        } else {
                            let nodes: Vec<_> = mesh.nodes.iter().map(|n| n.id).collect();
                            crate::load_result_file(file, &nodes).map_err(|e| e.to_string())
                        }
                    })
            };
            result.map_err(|e| format!("{}: {e}", file.display()))
        },
        |index, step| {
            steps.push(step);
            progress(FrameProgress::at(&files, index + 1))
        },
    )?;
    Ok((steps, FrameFiles::single_rank(files)))
}

/// A rank result has no geometry. When the control file identifies this
/// result stem as distributed, recover all rank files using that exact mesh
/// prefix, never by guessing from other partitions in the directory.
fn load_distributed_series(
    path: &Path,
    mesh: &fem_core::FemMesh,
    selection: FrameSelection,
    progress: &mut impl FnMut(FrameProgress) -> Result<(), String>,
) -> Result<Option<(Vec<fem_core::StepResult>, FrameFiles)>, String> {
    let Some((Pattern::Native { base }, step)) = path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(pattern)
    else {
        return Ok(None);
    };
    let Some((stem, selected_rank)) = base.rsplit_once(".res.") else {
        return Ok(None);
    };
    let result_name = format!("{stem}.res");
    let Some((dir, prefix)) = path
        .parent()
        .into_iter()
        .flat_map(|parent| parent.ancestors().take(4))
        .find_map(|dir| {
            let ctrl = crate::load_hecmw_ctrl(dir.join("hecmw_ctrl.dat")).ok()?;
            let result = Path::new(ctrl.result_path.as_deref()?)
                .file_name()?
                .to_str()?;
            (result == result_name).then_some(())?;
            Some((dir, dir.join(ctrl.distributed_mesh_path?)))
        })
    else {
        return Ok(None);
    };
    let partition_dir = prefix.parent().ok_or("No MPI partition directory")?;
    let name = prefix
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("Invalid MPI mesh prefix")?;
    let mut ranks = BTreeMap::new();
    let rank_prefix = format!("{name}.");
    for entry in partition_dir
        .read_dir()
        .map_err(|e| format!("{}: {e}", partition_dir.display()))?
    {
        let entry = entry.map_err(|e| e.to_string())?;
        if let Some(rank) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.strip_prefix(&rank_prefix))
            .and_then(|s| s.parse::<u16>().ok())
            && entry.path().is_file()
            && ranks.insert(rank, entry.path()).is_some()
        {
            return Err(format!("Ambiguous MPI mesh files for rank {rank}"));
        }
    }
    let declared = std::fs::read_to_string(dir.join("hecmw_part_ctrl.dat"))
        .ok()
        .and_then(|text| {
            text.lines().find_map(|line| {
                let mut fields = line.split('#').next()?.split(',');
                if !fields.next()?.trim().eq_ignore_ascii_case("!PARTITION") {
                    return None;
                }
                fields.find_map(|field| {
                    let (key, value) = field.split_once('=')?;
                    key.trim().eq_ignore_ascii_case("DOMAIN").then_some(())?;
                    value.trim().parse::<usize>().ok()
                })
            })
        });
    if ranks.is_empty()
        || declared.is_some_and(|count| ranks.len() != count)
        || !ranks.keys().copied().map(usize::from).eq(0..ranks.len())
    {
        return Err(format!(
            "Incomplete MPI mesh files for {}; keep all rank meshes with the results.",
            prefix.display()
        ));
    }

    let selected_rank = selected_rank
        .parse::<u16>()
        .ok()
        .filter(|rank| ranks.contains_key(rank))
        .ok_or("Selected result rank does not belong to the MPI mesh set.")?;
    let mut frames = BTreeMap::<u32, Vec<PathBuf>>::new();
    for &rank in ranks.keys() {
        let rank_result = path.with_file_name(format!("{result_name}.{rank}.{step}"));
        let candidates = match selection {
            FrameSelection::All => detect_result_series(&rank_result),
            FrameSelection::Selected => vec![(step, rank_result)],
        };
        for (number, file) in candidates {
            if !file.is_file() {
                continue;
            }
            let files = frames.entry(number).or_default();
            if files.len() != usize::from(rank) {
                return Err(format!(
                    "Step {number}: missing or duplicate MPI rank result."
                ));
            }
            files.push(file);
        }
    }
    if !frames.contains_key(&step) {
        return Err(format!("No MPI result set for selected step {step}"));
    }
    let count = ranks.len();
    let frames: Vec<_> = frames.into_iter().collect();
    progress(FrameProgress::at(&frames, 0))?;
    let owners =
        crate::distributed_nodes::read_partition_owners(&ranks.into_values().collect::<Vec<_>>())?;
    let mut steps = Vec::with_capacity(frames.len());
    read_ordered_frames(
        &frames,
        |(number, paths)| {
            if paths.len() != count {
                return Err(format!(
                    "Step {number}: expected {count} MPI rank results, found {}.",
                    paths.len()
                ));
            }
            let files: Vec<_> = paths.iter().map(PathBuf::as_path).collect();
            crate::distributed_nodes::read_partitioned_step(&files, Some(&owners))?
                .step_for_mesh(mesh, *number)
                .map_err(|e| format!("Step {number}: {e}"))
        },
        |index, step| {
            steps.push(step);
            progress(FrameProgress::at(&frames, index + 1))
        },
    )?;
    // Contiguous ranks and complete frames were checked above.
    let paths = frames
        .into_iter()
        .map(|(_, mut files)| files.swap_remove(usize::from(selected_rank)))
        .collect();
    Ok(Some((steps, FrameFiles { paths, ranks: count })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::prelude::Vec3;
    use fem_core::{FemMesh, FemNode, NodeId, ResultField};

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "bevyistr-series-{}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            std::fs::create_dir(&dir).unwrap();
            Self(dir)
        }
        fn file(&self, name: &str, content: &str) -> PathBuf {
            let path = self.0.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, content).unwrap();
            path
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn reports_the_first_invalid_frame_and_accepts_only_earlier_frames() {
        let mut accepted = Vec::new();
        let error = read_ordered_frames(
            &[0, 100, 300, 500, 700],
            |&step| {
                if step == 300 || step == 500 {
                    Err(format!("invalid frame {step}"))
                } else {
                    Ok(step)
                }
            },
            |index, step| {
                accepted.push((index, step));
                Ok(())
            },
        )
        .unwrap_err();

        assert_eq!(accepted, [(0, 0), (1, 100)]);
        assert_eq!(error, "invalid frame 300");
    }

    #[test]
    fn opens_complete_distributed_res_from_any_rank_with_exact_owners() {
        let fixture = Fixture::new();
        let ctrl = "!MESH,NAME=part_in,TYPE=HECMW-ENTIRE\nmodel.msh\n\
                    !MESH,NAME=fstrMSH,TYPE=HECMW-DIST\nmesh\n\
                    !RESULT,NAME=fstrRES,IO=OUT\njob.res\n";
        fixture.file("hecmw_ctrl.dat", ctrl);
        fixture.file("hecmw_part_ctrl.dat", "!PARTITION,DOMAIN=2\n");
        for rank in [0, 1] {
            fixture.file(
                &format!("mesh.{rank}"),
                &format!(
                    "!HECMW-DMD-ASCII version=5\n0\n0\n1\n1\n5\n0\nmesh\n0\n0\n0.0\n\
                 2 2 2 1\n1 0\n2 1\n10 20\n0 0 0 1 0 0\n3 1\n0 3\n3\n0 0 0\n"
                ),
            );
        }
        let mut mesh = FemMesh::default();
        mesh.nodes = [10, 20, 30]
            .map(|id| FemNode::from_xyz(NodeId(id), id as f32, 0.0, 0.0))
            .into();
        for step in [2, 10] {
            fixture.file(
                &format!("job.res.0.{step}"),
                &format!("*fstrresult\n2 0\n1 0\n1\nTEMP\n10 {step}\n20 -1\n"),
            );
            fixture.file(
                &format!("job.res.1.{step}"),
                &format!("*fstrresult\n2 0\n1 0\n1\nTEMP\n10 -1\n20 {}\n", step + 3),
            );
        }
        let selected = fixture.0.join("job.res.1.10");
        let mut progress = Vec::new();
        let (steps, files) = try_load_mesh_result_frames_with_files(
            &selected, &mesh, FrameSelection::All, |frame| {
                progress.push((frame.completed, frame.total));
                Ok(())
            },
        ).unwrap();
        assert_eq!(files.ranks, 2);
        assert_eq!(files.paths, [fixture.0.join("job.res.1.2"), selected.clone()]);
        assert_eq!(progress, [(0, 2), (1, 2), (2, 2)]);
        assert_eq!(
            steps.iter().map(|step| step.step).collect::<Vec<_>>(),
            [2, 10]
        );
        let Some(ResultField::NodeScalar { values, .. }) = steps[1].field_by_name("TEMP") else {
            panic!("missing temperature")
        };
        assert_eq!(&values[..2], &[10.0, 13.0]);
        assert!(values[2].is_nan());
        std::fs::remove_file(fixture.0.join("job.res.0.2")).unwrap();
        assert!(
            load_mesh_result_series(&selected, &mesh)
                .unwrap_err()
                .contains("missing")
        );
        let mut progress = Vec::new();
        let one = load_mesh_result_frames(&selected, &mesh, FrameSelection::Selected, |done, total| {
            progress.push((done, total));
        })
        .unwrap();
        assert_eq!(progress, [(0, 1), (1, 1)]);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].step, 10);
        let Some(ResultField::NodeScalar { values, .. }) = one[0].field_by_name("TEMP") else {
            panic!("missing temperature");
        };
        assert_eq!(&values[..2], &[10.0, 13.0]);
        assert!(values[2].is_nan());
        std::fs::remove_file(fixture.0.join("job.res.0.10")).unwrap();
        assert!(
            load_mesh_result_frames(&selected, &mesh, FrameSelection::Selected, |_, _| {})
                .unwrap_err()
                .contains("missing")
        );
        std::fs::remove_file(fixture.0.join("mesh.1")).unwrap();
        assert!(
            load_mesh_result_series(&selected, &mesh)
                .unwrap_err()
                .contains("Incomplete MPI mesh")
        );
    }

    #[test]
    fn discovery_sorts_sparse_steps_and_keeps_ranks_separate() {
        let f = Fixture::new();
        let path = f.file("job.res.0.10", "");
        f.file("job.res.0.2", "");
        f.file("job.res.1.1", "");
        f.file("other.res.0.0", "");
        assert_eq!(
            detect_result_series(&path)
                .iter()
                .map(|(n, _)| *n)
                .collect::<Vec<_>>(),
            vec![2, 10]
        );
        let piece = f.file("job_psf.0010/job_psf.0010.0.vtu", "");
        f.file("job_psf.0010/job_psf.0010.1.vtu", "");
        assert_eq!(detect_result_series(&piece), vec![(10, piece.clone())]);
        f.file(
            "job_psf.0010.pvtu",
            "<Piece Source=\"./job_psf.0010/job_psf.0010.0.vtu\"/>",
        );
        f.file("job_psf.0002.pvtu", "");
        assert_eq!(
            detect_result_series(&piece)
                .iter()
                .map(|(n, _)| *n)
                .collect::<Vec<_>>(),
            vec![2, 10]
        );
        let path = f.file("res/STEP10/job.res.0.10", "");
        f.file("res/STEP0/job.res.0.0", "");
        assert_eq!(
            detect_result_series(&path)
                .iter()
                .map(|(n, _)| *n)
                .collect::<Vec<_>>(),
            vec![0, 10]
        );
    }

    #[test]
    fn native_ids_are_not_file_order_and_only_unused_nodes_may_be_missing() {
        let mut mesh = FemMesh::demo_hex8();
        mesh.nodes.insert(1, FemNode::new(NodeId(999), Vec3::ZERO));
        let records = (0..8)
            .rev()
            .map(|i| format!("{i} {}", i + 5))
            .collect::<Vec<_>>()
            .join("\n");
        let source = format!("*fstrresult\n8 1\n1 0\n1\nTEMP\n{records}\n");
        let native = crate::native_result::NativeResult::parse(&source).unwrap();
        let step = native.step_for_mesh(&mesh, 10).unwrap();
        let ResultField::NodeScalar {
            values, min, max, ..
        } = &step.fields[0]
        else {
            panic!()
        };
        assert_eq!((*min, *max), (5., 12.));
        assert_eq!(values[0], 5.);
        assert!(values[1].is_nan());
        assert_eq!(values[2], 6.);
        mesh.elements[0].nodes.push(NodeId(999));
        assert!(native.step_for_mesh(&mesh, 10).is_err());
    }

    #[test]
    #[ignore = "Requires BEVYISTR_TUTORIAL_DIR; read-only actual outputs"]
    fn tutorial_result_series_native_matches_vtk() {
        let root = PathBuf::from(std::env::var_os("BEVYISTR_TUTORIAL_DIR").unwrap());
        for (dir, stem, native, vtk) in [
            (
                "01_elastic_hinge",
                "hinge",
                "hinge.res.0.1",
                "hinge_vis_psf.0001.pvtu",
            ),
            (
                "19_conrod",
                "conrod",
                "fstrRES/STEP1/conrod.res.0.1",
                "vis_out/conrod_psf.0001.pvtu",
            ),
        ] {
            let mesh = crate::load_mesh_file(root.join(dir).join(format!("{stem}.msh"))).unwrap();
            let a = load_mesh_result_series(&root.join(dir).join(native), &mesh).unwrap();
            let b = load_mesh_result_series(&root.join(dir).join(vtk), &mesh).unwrap();
            assert_eq!(a.len(), 2);
            assert_eq!(b.len(), 2);
            for (a, b) in a.iter().zip(&b) {
                assert_eq!(a.step, b.step);
                assert!((a.time - b.time).abs() < 1e-6);
                for field in &a.fields {
                    if let ResultField::NodeScalar { name, values, .. } = field {
                        let Some(ResultField::NodeScalar { values: other, .. }) =
                            b.field_by_name(name)
                        else {
                            panic!("Missing {name}")
                        };
                        assert_eq!(values.len(), other.len());
                        for (i, (a, b)) in values.iter().zip(other).enumerate() {
                            assert!(
                                (a.is_nan() && b.is_nan())
                                    || (a - b).abs() <= 2e-5 * a.abs().max(1.),
                                "{dir} {name} node index {i}: {a}/{b}"
                            );
                        }
                    }
                }
            }
        }
        let paths = detect_result_series(&root.join("12_dynamic_beam/beam.res.0.5000"));
        assert!(paths.len() > 2);
        assert!(paths.windows(2).all(|p| p[0].0 < p[1].0));
        let mesh = crate::load_mesh_file(root.join("12_dynamic_beam/beam.msh")).unwrap();
        let series = load_mesh_result_series(&paths[0].1, &mesh).unwrap();
        assert_eq!(series.len(), paths.len());
        assert!(series.windows(2).all(|p| p[0].time < p[1].time));
    }
}
