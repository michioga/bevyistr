//! Stage only a validated, self-contained fstrTEMP series. readtemp.f90
//! interpolates between adjacent STEP samples or searches existing TIME files.
use fem_core::{FemMesh, FrontistrControlSettings, TemperatureResult};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Error};
use std::path::{Path, PathBuf};

type Frames = BTreeMap<u32, BTreeMap<u16, PathBuf>>;

fn inventory(source: &Path) -> io::Result<(Frames, u32)> {
    let (header, selected) = source
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.rsplit_once('.'))
        .and_then(|(base, n)| Some((base.rsplit_once('.')?, n.parse::<u32>().ok()?)))
        .filter(|((_, r), _)| r.parse::<u16>().is_ok())
        .ok_or_else(|| Error::other("Select a heat RES ending in .<rank>.<step>"))?;
    Ok((scan(source.parent().unwrap(), header.0)?, selected))
}

fn scan(dir: &Path, header: &str) -> io::Result<Frames> {
    let mut frames = Frames::new();
    let prefix = format!("{header}.");
    let mut collect = |folder: &Path, expected: Option<u32>| -> io::Result<()> {
        for f in fs::read_dir(folder)? {
            let f = f?;
            let name = f.file_name();
            let Some(name) = name.to_str() else { continue };
            let Some(rest) = name.get(prefix.len()..) else {
                continue;
            };
            if !name.starts_with(&prefix)
                && !(cfg!(windows) && name[..prefix.len()].eq_ignore_ascii_case(&prefix))
            {
                continue;
            }
            let Some((r, s)) = rest.split_once('.') else {
                continue;
            };
            let (Ok(rank), Ok(step)) = (r.parse::<u16>(), s.parse::<u32>()) else {
                continue;
            };
            if expected.is_some_and(|n| n != step) || rest != format!("{rank}.{step}") {
                continue;
            }
            if frames
                .entry(step)
                .or_default()
                .insert(rank, f.path())
                .is_some()
            {
                return Err(Error::other(format!(
                    "Duplicate heat rank {rank}, step {step}"
                )));
            }
        }
        Ok(())
    };
    let numbered = |path: &Path, prefix: &str| {
        path.file_name()?
            .to_str()?
            .strip_prefix(prefix)?
            .parse::<u32>()
            .ok()
    };
    // Headers may themselves include a relative directory below STEP/TRUNK.
    if let Some(step_dir) = dir.ancestors().find(|path| {
        numbered(path, "STEP").is_some()
            && path
                .parent()
                .is_some_and(|p| p.ends_with("fstrTEMP") || p.ends_with("fstrRES"))
    }) {
        let root = step_dir.parent().unwrap();
        let mut relative = dir.strip_prefix(step_dir).unwrap();
        if let Some(first) = relative.iter().next()
            && numbered(Path::new(first), "TRUNK").is_some()
        {
            relative = relative.strip_prefix(first).unwrap();
        }
        if root.exists() {
            for entry in fs::read_dir(root)? {
                let path = entry?.path();
                if let Some(n) = numbered(&path, "STEP")
                    && path.is_dir()
                {
                    let direct = path.join(relative);
                    if direct.is_dir() {
                        collect(&direct, Some(n))?;
                    }
                    for child in fs::read_dir(&path)? {
                        let trunk = child?.path();
                        if numbered(&trunk, "TRUNK").is_some() && trunk.join(relative).is_dir() {
                            collect(&trunk.join(relative), Some(n))?;
                        }
                    }
                }
            }
        }
    } else {
        collect(dir, None)?;
    }
    Ok(frames)
}

fn frames(source: &Path, spec: TemperatureResult, ranks: u16) -> io::Result<Frames> {
    let first = spec.start.unwrap_or(1);
    let single = spec.last == 1 && first == 1;
    let (mut all, selected) = match inventory(source) {
        Ok(pair) => pair,
        Err(_) if single && ranks == 1 => {
            return Ok(BTreeMap::from([(
                1,
                BTreeMap::from([(0, source.to_owned())]),
            )]));
        }
        Err(e) => return Err(e),
    };
    if single {
        let files = all
            .remove(&selected)
            .ok_or_else(|| Error::other("Missing selected heat frame"))?;
        return Ok(BTreeMap::from([(1, files)]));
    }
    let mut result = Frames::new();
    if spec.by_time() {
        result.extend(
            all.into_iter()
                .filter(|(n, _)| (first..=spec.last).contains(n)),
        );
        if result.is_empty() {
            return Err(Error::other(
                "No heat RES frames between SSTEP and READRESULT",
            ));
        }
    } else {
        let stride = spec.interval.unwrap_or(1);
        let previous = first.checked_sub(stride).ok_or_else(|| {
            Error::other("STEP would reference a negative heat step. Use SSTEP >= INTERVAL")
        })?;
        for step in (previous..=spec.last)
            .step_by(stride as usize)
            .filter(|&n| n > 0)
        {
            result.insert(
                step,
                all.remove(&step).ok_or_else(|| {
                    Error::other(format!("Missing required heat RES: step {step}"))
                })?,
            );
        }
    }
    Ok(result)
}

fn folder(limit: Option<u32>, step: u32, ranks: u16, rank: u16) -> PathBuf {
    let mut path = PathBuf::new();
    if let Some(limit) = limit {
        path.push(format!("fstrTEMP/STEP{step}"));
        if u32::from(ranks) > limit {
            path.push(format!("TRUNK{}", u32::from(rank) / limit));
        }
    }
    path
}
fn total_time(text: &str) -> io::Result<f64> {
    // FrontISTR uses global_val_item(1); retain double precision.
    let mut tokens = text
        .split_whitespace()
        .skip_while(|s| *s != "*global")
        .skip(1);
    if tokens.next() == Some("1")
        && tokens.next() == Some("1")
        && tokens
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case("TOTALTIME"))
        && let Some(value) = tokens.next()
        && let Ok(time) = crate::native_result::parse_result_number::<f64>(value)
        && time.is_finite()
    {
        return Ok(time);
    }
    Err(Error::other(
        "READTYPE=TIME requires a finite scalar TOTALTIME",
    ))
}

pub(super) fn stage(
    destination: &Path,
    stage: &Path,
    stem: &str,
    mesh: &FemMesh,
    settings: &mut FrontistrControlSettings,
    spec: TemperatureResult,
    ranks: u16,
) -> io::Result<Vec<String>> {
    let source = settings
        .temperature_file
        .as_deref()
        .ok_or_else(|| Error::other("Missing fstrTEMP"))?;
    let inputs = frames(source, spec, ranks)?;
    let output = settings.result_header(stem).into_owned();
    let limit = settings.subdirectory_limit();
    let used: std::collections::HashSet<_> = mesh
        .elements
        .iter()
        .flat_map(|e| e.nodes.iter().copied())
        .collect();
    let mut previous: Option<f64> = None;
    let mut snapshots = BTreeMap::new();
    for (&step, files) in &inputs {
        if files.keys().copied().ne(0..ranks) {
            return Err(Error::other(format!(
                "Heat step {step} requires exactly {ranks} rank files, starting at 0"
            )));
        }
        let mut seen = std::collections::HashSet::new();
        let mut stamp = None;
        let mut timed = 0;
        for (&rank, path) in files {
            let input = fs::canonicalize(path)?;
            let mut out_dir = destination.to_owned();
            if let Some(limit) = limit {
                out_dir.push("fstrRES");
                let source_step = input
                    .extension()
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(step);
                out_dir.push(format!("STEP{source_step}"));
                if u32::from(ranks) > limit {
                    out_dir.push(format!("TRUNK{}", u32::from(rank) / limit));
                }
            }
            let target = out_dir.join(format!("{output}.{rank}.1"));
            if target
                .with_extension(input.extension().unwrap_or_default())
                .canonicalize()
                .is_ok_and(|p| p == input)
            {
                return Err(Error::other(
                    "Choose another output folder: fstrRES could overwrite the heat RES",
                ));
            }
            let text = fs::read_to_string(&input)?;
            let (ids, count) =
                crate::native_result::temperature_layout(&text).map_err(|reason| {
                    Error::other(format!("Heat step {step} rank {rank}: {reason}"))
                })?;
            if ranks == 1
                && (count != mesh.elements.len()
                    || mesh
                        .nodes
                        .iter()
                        .filter(|n| used.contains(&n.id))
                        .map(|n| n.id)
                        .ne(ids.iter().copied()))
            {
                return Err(Error::other(
                    "Heat RES node order or element count differs from the structural mesh",
                ));
            }
            seen.extend(ids);
            if spec.by_time()
                || ranks > 1
                    && text
                        .split_whitespace()
                        .any(|s| s.eq_ignore_ascii_case("TOTALTIME"))
            {
                let time = total_time(&text)?;
                if stamp.is_some_and(|t| t != time) {
                    return Err(Error::other("Inconsistent rank TOTALTIME"));
                }
                stamp = Some(time);
                timed += 1;
            }
            let snapshot = stage.join(format!("snapshot.{rank}.{step}"));
            fs::write(&snapshot, text)?;
            snapshots.insert((step, rank), snapshot);
        }
        if seen != used {
            return Err(Error::other(format!(
                "Heat step {step}: global node IDs differ from mesh"
            )));
        }
        if timed != 0 && timed != ranks {
            return Err(Error::other("Some heat ranks lack TOTALTIME"));
        }
        if spec.by_time() && stamp.zip(previous).is_some_and(|(time, prev)| time <= prev) {
            return Err(Error::other(format!(
                "Non-increasing TOTALTIME at heat step {step}"
            )));
        }
        previous = stamp;
    }
    for n in 1..=10000 {
        let header = format!("bevyistr_temperature_{n}.res");
        if output.eq_ignore_ascii_case(&header)
            || settings
                .visual_header
                .as_ref()
                .is_some_and(|v| v.eq_ignore_ascii_case(&header))
        {
            continue;
        }
        let existing = scan(&destination.join(folder(limit, 1, ranks, 0)), &header)?;
        let mut names = Vec::new();
        if !existing.is_empty() {
            if existing.values().map(|m| m.len()).sum::<usize>() != snapshots.len()
                || !snapshots.iter().all(|(&(step, rank), src)| {
                    let path = destination
                        .join(folder(limit, step, ranks, rank))
                        .join(format!("{header}.{rank}.{step}"));
                    existing.get(&step).and_then(|m| m.get(&rank)) == Some(&path)
                        && fs::symlink_metadata(&path).is_ok_and(|m| m.is_file())
                        && fs::read(path).is_ok_and(|data| fs::read(src).is_ok_and(|b| b == data))
                })
            {
                continue;
            }
        } else {
            for (&(step, rank), snapshot) in &snapshots {
                let dir = folder(limit, step, ranks, rank);
                let mut parent = destination.to_owned();
                for component in dir.iter() {
                    parent.push(component);
                    if let Err(e) = fs::create_dir(&parent)
                        && !(e.kind() == io::ErrorKind::AlreadyExists
                            && fs::symlink_metadata(&parent)?.is_dir()
                            && parent
                                .canonicalize()?
                                .starts_with(destination.canonicalize()?))
                    {
                        return Err(e);
                    }
                }
                fs::create_dir_all(stage.join(&dir))?;
                let name = dir.join(format!("{header}.{rank}.{step}"));
                fs::rename(snapshot, stage.join(&name))?;
                names.push(name.to_string_lossy().into_owned());
            }
        }
        settings.temperature_file = Some(format!("{header}.0.1").into());
        return Ok(names);
    }
    Err(Error::other("No free temperature input name"))
}

/// FrontISTR assigns the temperature vector by position, including ghosts.
/// Compare against the actual partitioner output before launching any ranks.
pub fn verify_partitions(dir: &Path, prefix: &str, ranks: u16) -> Result<(), String> {
    let check = || -> io::Result<()> {
        let ctrl = crate::load_hecmw_ctrl(dir.join("hecmw_ctrl.dat"))?.settings;
        let source = ctrl.temperature_file.as_ref()
            .ok_or_else(|| Error::other("Missing staged fstrTEMP binding"))?;
        let (files, _) = inventory(source)?;
        if files.is_empty() || files.values().any(|m| m.keys().copied().ne(0..ranks)) {
            return Err(Error::other("Incomplete MPI temperature inputs"));
        }
        for rank in 0..ranks {
            let path = crate::ctrl_writer::partition_mesh_path(
                dir,
                prefix,
                ranks,
                rank,
                ctrl.subdirectory_limit(),
            );
            let mesh = crate::distributed_nodes::owned_entities(
                io::BufReader::new(fs::File::open(path)?),
                rank,
                ranks,
            )
            .map_err(Error::other)?;
            for (step, set) in &files {
                let (nodes, count) =
                    crate::native_result::temperature_layout(&fs::read_to_string(&set[&rank])?)
                        .map_err(Error::other)?;
                if nodes != mesh.local_nodes || count != mesh.local_elements {
                    return Err(Error::other(format!(
                        "Heat step {step}, rank {rank}: node order or element count differs. Use the same mesh and partition settings as the heat solve."
                    )));
                }
            }
        }
        Ok(())
    };
    check().map_err(|e| format!("fstrTEMP: {e}"))
}
