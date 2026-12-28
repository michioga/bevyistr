//! CNT controls when to restart. The global control file binds the binary
//! state by IO direction, independently of the result file names.
use fem_core::{AnalysisSetup, AnalysisType, RestartFile, RestartIo};
use std::{
    fs,
    io::{self, Error, Read},
    path::{Path, PathBuf},
};

pub(crate) fn validate(setup: &AnalysisSetup) -> Result<(), &'static str> {
    let Some(control) = setup.solver.restart else {
        return Ok(());
    };
    if !control.valid() {
        return Err("Invalid RESTART FREQUENCY or VERSION");
    }
    if control.frequency.unwrap_or(0) == 0 {
        return Ok(());
    }
    match setup.solver.analysis_type {
        AnalysisType::Heat if setup.solver.heat.rows.iter().all(|r| r.increment > 0.0) => {}
        AnalysisType::NlStatic | AnalysisType::Dynamic => {}
        _ => {
            return Err(
                "RESTART requires transient heat, nonlinear static or time-history dynamic analysis",
            );
        }
    }
    if setup.solver.analysis_type == AnalysisType::NlStatic
        && setup
            .solver
            .solid_integration
            .iter()
            .any(|&(_, _, reduced)| reduced)
        && control.version.is_some_and(|v| v < 7)
    {
        return Err("Reduced integration requires RESTART VERSION=7 or later");
    }
    let files = &setup.frontistr_control.restart_files;
    if files.iter().filter(|f| f.io != RestartIo::In).count() != 1 {
        return Err("Set one DAT RESTART output (OUT or INOUT)");
    }
    if control.resumes() && files.iter().filter(|f| f.io != RestartIo::Out).count() != 1 {
        return Err("Resume requires one DAT RESTART input (IN or INOUT)");
    }
    for f in files {
        if crate::ctrl_reader::restart_binding(&f.name, f.io.keyword(), &f.header).is_none() {
            return Err("Invalid restart binding");
        }
    }
    Ok(())
}

fn state_path(file: &RestartFile, limit: Option<u32>, rank: u16, ranks: u16) -> PathBuf {
    let mut path = PathBuf::new();
    if let Some(limit) = limit {
        path.push(&file.name);
        if u32::from(ranks) > limit {
            path.push(format!("TRUNK{}", u32::from(rank) / limit));
        }
    }
    path.join(format!("{}.{rank}", file.header))
}

// hecmw_restart.c prefixes each record with a native size_t.
fn record(input: &mut impl Read) -> io::Result<usize> {
    let mut bytes = [0; size_of::<usize>()];
    input.read_exact(&mut bytes)?;
    Ok(usize::from_ne_bytes(bytes))
}

fn scalar<const N: usize>(input: &mut fs::File) -> io::Result<[u8; N]> {
    if record(input)? != N {
        return Err(Error::other("Unexpected restart record size"));
    }
    let mut bytes = [0; N];
    input.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn heat_state(path: &Path) -> io::Result<(i32, i32, f64, usize)> {
    let mut input = fs::File::open(path)?;
    let interval = i32::from_ne_bytes(scalar(&mut input)?);
    let step = i32::from_ne_bytes(scalar(&mut input)?);
    let time = f64::from_ne_bytes(scalar(&mut input)?);
    let bytes = record(&mut input)?;
    if interval <= 0
        || step <= 0
        || !time.is_finite()
        || time < 0.0
        || bytes == 0
        || bytes % 8 != 0
        || input
            .metadata()?
            .len()
            .checked_sub((4 * size_of::<usize>() + 16) as u64)
            != Some(bytes as u64)
    {
        return Err(Error::other("Incomplete or invalid heat restart file"));
    }
    Ok((interval, step, time, bytes / 8))
}

// FrontISTR fstr_Restart.f90 stores the format version from v7 onward.
// Earlier files have no version tag, so only check the available fields.
fn static_stamp(
    mut file: fs::File,
    version: Option<i32>,
) -> io::Result<([i32; 4], Option<[f64; 3]>)> {
    let bytes = record(&mut file)?;
    if !matches!(bytes, 12 | 16) {
        return Err(Error::other("Invalid NLSTATIC restart header"));
    }
    let mut ids = [0; 4];
    for id in &mut ids[..bytes / 4] {
        let mut buf = [0; 4];
        file.read_exact(&mut buf)?;
        *id = i32::from_ne_bytes(buf);
    }
    if ids[0] < 1
        || ids[1] < 1
        || ids[2] < 1
        || (bytes == 16 && ids[3] < 7)
        || version.is_some_and(|v| if bytes == 16 { v != ids[3] } else { v >= 7 })
    {
        return Err(Error::other(
            "Invalid NLSTATIC restart step or VERSION mismatch",
        ));
    }
    let times = if bytes == 16 || version.is_some_and(|v| v >= 5) {
        let data = scalar::<24>(&mut file)?;
        let times =
            std::array::from_fn(|i| f64::from_ne_bytes(data[i * 8..i * 8 + 8].try_into().unwrap()));
        if !times.iter().all(|v| v.is_finite()) {
            return Err(Error::other("Non-finite NLSTATIC restart time"));
        }
        Some(times)
    } else {
        None
    };
    Ok((ids, times))
}

fn parents(root: &Path, relative: &Path) -> io::Result<()> {
    let mut dir = root.to_path_buf();
    for component in relative.parent().unwrap().components() {
        dir.push(component);
        if let Err(e) = fs::create_dir(&dir)
            && !(e.kind() == io::ErrorKind::AlreadyExists
                && fs::symlink_metadata(&dir)?.is_dir()
                && dir.canonicalize()?.starts_with(root.canonicalize()?))
        {
            return Err(e);
        }
    }
    if dir.join(relative.file_name().unwrap()).is_symlink() {
        return Err(Error::other("Restart file cannot be a link"));
    }
    Ok(())
}

pub(crate) fn stage(
    dest: &Path,
    stage: &Path,
    setup: &AnalysisSetup,
    ranks: u16,
    nodes: usize,
    mesh: &Path,
) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    let Some(control) = setup.solver.restart else {
        return Ok(names);
    };
    if control.frequency.unwrap_or(0) == 0 {
        return Ok(names);
    }
    validate(setup).map_err(Error::other)?;
    let settings = &setup.frontistr_control;
    let limit = settings.subdirectory_limit();
    let output = settings
        .restart_files
        .iter()
        .find(|f| f.io != RestartIo::In)
        .unwrap();
    for rank in 0..ranks {
        parents(dest, &state_path(output, limit, rank, ranks))?;
    }
    if !control.resumes() {
        return Ok(names);
    }
    let input = settings
        .restart_files
        .iter()
        .find(|f| f.io != RestartIo::Out)
        .unwrap();
    let source = settings
        .restart_directory
        .as_deref()
        .unwrap_or(dest)
        .canonicalize()?;
    let global = source.join("hecmw_ctrl.dat");
    if global.is_file() {
        let old = crate::load_hecmw_ctrl(&global)?;
        if old.distributed_mesh_path.is_some() != (ranks > 1) {
            return Err(Error::other(
                "Restart launch mode differs from the original project",
            ));
        }
        if let Some(path) = crate::resolve_paths(&global, &old).0 {
            let a = crate::load_mesh_file(path).map_err(Error::other)?;
            let b = crate::load_mesh_file(mesh).map_err(Error::other)?;
            if a.elements != b.elements
                || a.nodes.len() != b.nodes.len()
                || a.nodes.iter().zip(&b.nodes).any(|(x, y)| {
                    x.id != y.id || a.precise_node_position(x) != b.precise_node_position(y)
                })
            {
                return Err(Error::other(
                    "Restart mesh geometry, connectivity or ID order changed",
                ));
            }
        }
    }
    let partition = source.join("hecmw_part_ctrl.dat");
    if ranks > 1 && partition.is_file() {
        let old = crate::partition_control::load(partition)?;
        if old.domains.get() != ranks
            || crate::partition_control::format(Some(&old), ranks)?
                != crate::partition_control::format(setup.frontistr_partition.as_ref(), ranks)?
        {
            return Err(Error::other(
                "Resume requires the original MPI partition settings",
            ));
        }
    }
    if source
        .join(state_path(input, limit, ranks, ranks))
        .is_file()
    {
        return Err(Error::other("More restart files than solver ranks"));
    }
    let mut stamp = None;
    let mut structural = None;
    for rank in 0..ranks {
        let relative = state_path(input, limit, rank, ranks);
        let path = source.join(&relative);
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() > 0)
            || !path.canonicalize()?.starts_with(&source)
        {
            return Err(Error::other(format!(
                "Missing or unsafe restart input: {}",
                path.display()
            )));
        }
        let target = dest.join(&relative);
        parents(dest, &relative)?;
        let check = if source == dest.canonicalize()? {
            path
        } else {
            if target.exists() {
                return Err(Error::other(
                    "Choose a fresh output directory to preserve existing restart data",
                ));
            }
            let snapshot = stage.join(&relative);
            fs::create_dir_all(snapshot.parent().unwrap())?;
            fs::copy(&path, &snapshot)?;
            names.push(relative.to_string_lossy().into_owned());
            snapshot
        };
        if setup.solver.analysis_type == AnalysisType::Heat {
            let (interval, step, time, count) = heat_state(&check)?;
            let rows = &setup.solver.heat.rows;
            let row = rows
                .get(interval as usize - 1)
                .ok_or_else(|| Error::other("Missing restart HEAT interval"))?;
            if ranks == 1 && count != nodes {
                return Err(Error::other("Heat restart node count mismatch"));
            }
            if stamp.is_some_and(|v| v != (interval, step, time)) {
                return Err(Error::other("Restart ranks have different times or steps"));
            }
            if row.duration.is_some_and(|end| {
                time > end * (1.0 + 1e-12)
                    || (interval as usize == rows.len() && time >= end * (1.0 - 1e-12))
            }) {
                return Err(Error::other(
                    "No remaining HEAT increments at the restart time",
                ));
            }
            stamp = Some((interval, step, time));
        } else {
            if setup.solver.analysis_type == AnalysisType::NlStatic {
                let current = static_stamp(fs::File::open(&check)?, control.version)?;
                if structural
                    .replace(current)
                    .is_some_and(|other| other != current)
                {
                    return Err(Error::other(
                        "NLSTATIC restart ranks have different steps, versions or times",
                    ));
                }
            }
            // Structural state has variable-length records. Check framing without
            // interpreting or converting solver-specific material history.
            let mut file = io::BufReader::new(fs::File::open(&check)?);
            let mut left = file.get_ref().metadata()?.len();
            let mut records = 0;
            while left > 0 {
                records += 1;
                let bytes = record(&mut file)? as u64;
                left = left
                    .checked_sub(size_of::<usize>() as u64)
                    .and_then(|n| n.checked_sub(bytes))
                    .ok_or_else(|| Error::other("Truncated restart record"))?;
                if io::copy(&mut (&mut file).take(bytes), &mut io::sink())? != bytes {
                    return Err(Error::other("Incomplete restart input"));
                }
            }
            if structural.is_some() && records < 5 {
                return Err(Error::other("Incomplete NLSTATIC restart state"));
            }
        }
    }
    Ok(names)
}

pub fn verify_heat_partitions(dir: &Path, prefix: &str, ranks: u16) -> Result<(), String> {
    let check = || -> io::Result<()> {
        let ctrl = crate::load_hecmw_ctrl(dir.join("hecmw_ctrl.dat"))?.settings;
        let limit = ctrl.subdirectory_limit();
        let input = ctrl
            .restart_files
            .iter()
            .find(|f| f.io != RestartIo::Out)
            .ok_or_else(|| Error::other("Missing restart input"))?;
        for rank in 0..ranks {
            let mesh = crate::ctrl_writer::partition_mesh_path(dir, prefix, ranks, rank, limit);
            let layout = crate::distributed_nodes::owned_entities(
                io::BufReader::new(fs::File::open(mesh)?),
                rank,
                ranks,
            )
            .map_err(Error::other)?;
            let (_, _, _, count) = heat_state(&dir.join(state_path(input, limit, rank, ranks)))?;
            if layout.local_nodes.len() != count {
                return Err(Error::other(format!(
                    "Heat restart node count mismatch on rank {rank}"
                )));
            }
        }
        Ok(())
    };
    check().map_err(|e| format!("RESTART: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Seek, Write};

    #[test]
    fn static_restart_checks_version_and_times() {
        let header = |time: f64| {
            let mut f = tempfile::tempfile().unwrap();
            f.write_all(&16usize.to_ne_bytes()).unwrap();
            for n in [1_i32, 5, 5, 7] {
                f.write_all(&n.to_ne_bytes()).unwrap();
            }
            f.write_all(&24usize.to_ne_bytes()).unwrap();
            for t in [time, 0.1, 0.0] {
                f.write_all(&t.to_ne_bytes()).unwrap();
            }
            f.rewind().unwrap();
            f
        };
        assert!(static_stamp(header(0.5), Some(6)).is_err());
        assert!(static_stamp(header(f64::NAN), None).is_err());
        assert_eq!(
            static_stamp(header(0.5), Some(7)).unwrap(),
            ([1, 5, 5, 7], Some([0.5, 0.1, 0.0]))
        );
    }
}
