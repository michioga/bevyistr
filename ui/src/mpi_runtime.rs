//! Identify the solver and launcher independently. Never run candidate binaries
//! (including wrappers) to probe their version or modify the parent process PATH.
use super::{environment_value, executable_name, is_executable, resolve_program};
use std::{
    ffi::OsString,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Family {
    Microsoft,
    Intel,
    OpenMpi,
    Unknown,
}

impl Family {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Microsoft => "MS-MPI",
            Self::Intel => "Intel MPI",
            Self::OpenMpi => "Open MPI",
            Self::Unknown => "unknown MPI",
        }
    }
}

// Look for dependency names and vendor strings, not just a directory name.
// libmpi.so.12 and Hydra alone are ambiguous (e.g. MPICH vs Intel MPI).
fn identify(bytes: &[u8]) -> Family {
    let text = String::from_utf8_lossy(bytes);
    let has = |needle: &str| text.contains(needle);
    if has("msmpi.dll") || has("msmpi_mpiexec") || has("microsoft mpi") {
        Family::Microsoft
    } else if has("impi.dll")
        || has("intel(r) mpi")
        || has("intel mpi library")
        || has("i_mpi_root")
    {
        Family::Intel
    } else if has("libmpi.so.40")
        || has("libmpi_mpifh.so")
        || has("libmpi_usempi")
        || has("libopen-rte.so")
        || has("libopen-pal.so")
        || has("open mpi")
        || has("ompi_locallibdir")
        || has("libprrte.so")
        || has("ompi_mpi_comm_world")
    {
        Family::OpenMpi
    } else {
        Family::Unknown
    }
}

pub(super) fn detect(path: &Path) -> Family {
    // Scan in the worker, with bounded memory even for large static builds.
    if let Ok(file) = std::fs::File::open(path) {
        let mut input = file.take(128 * 1024 * 1024);
        let mut buf = vec![0; 65536];
        let mut start = 0;
        while let Ok(n) = input.read(&mut buf[start..]) {
            if n == 0 {
                break;
            }
            let end = start + n;
            buf[start..end].make_ascii_lowercase();
            let family = identify(&buf[..end]);
            if family != Family::Unknown {
                return family;
            }
            start = end.min(32);
            buf.copy_within(end - start..end, 0);
        }
    }
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    match canonical.file_name().and_then(|f| f.to_str()) {
        Some("orterun" | "mpirun.openmpi" | "mpiexec.openmpi") => Family::OpenMpi,
        _ => Family::Unknown,
    }
}

pub(super) fn launcher(
    solver: &Path,
    expected: Family,
    explicit: Option<&Path>,
    env: Option<&[(OsString, OsString)]>,
) -> Result<PathBuf, String> {
    if let Some(path) = explicit {
        let chosen = resolve_program(path, env)
            .ok_or_else(|| format!("MPI launcher was not found: {}", path.display()))?;
        let actual = detect(&chosen);
        // An explicitly selected wrapper can be opaque. Check reported ranks at run time.
        if actual != Family::Unknown && expected != Family::Unknown && actual != expected {
            return Err(format!(
                "MPI mismatch: fistr1 uses {}, but {} uses {}. Choose a matching launcher or Auto.",
                expected.label(),
                chosen.display(),
                actual.label()
            ));
        }
        return Ok(chosen);
    }
    if expected == Family::Unknown {
        return Err(
            "Cannot identify fistr1 MPI runtime. Choose a compatible mpiexec / mpirun explicitly."
                .into(),
        );
    }
    let var = |key: &str| match env {
        Some(entries) => environment_value(entries, key),
        None => std::env::var_os(key),
    };
    let mut dirs = Vec::new();
    if expected == Family::Microsoft {
        if let Some(bin) = var("MSMPI_BIN") {
            dirs.push(PathBuf::from(bin));
        }
        if let Some(root) = var("ProgramFiles") {
            dirs.push(PathBuf::from(root).join("Microsoft MPI").join("Bin"));
        }
    }
    if expected == Family::Intel
        && let Some(root) = var("I_MPI_ROOT")
    {
        dirs.push(PathBuf::from(root).join("bin"));
    }
    if let Some(path) = var("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    if let Some(bin) = solver.parent() {
        dirs.push(bin.to_owned());
    }
    let mut seen = std::collections::HashSet::new();
    for dir in dirs {
        if !dir.is_absolute() || !seen.insert(dir.clone()) {
            continue;
        }
        for name in ["mpiexec", "mpirun", "mpiexec.openmpi", "mpirun.openmpi"] {
            let candidate = dir.join(executable_name(name));
            if is_executable(&candidate) && detect(&candidate) == expected {
                return Ok(candidate);
            }
        }
    }
    Err(format!(
        "No matching launcher found for {}. Choose mpiexec / mpirun explicitly.",
        expected.label()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stub(path: &Path, data: &[u8]) {
        std::fs::write(path, data).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[test]
    fn recognizes_win32_and_linux_mpi_variants_without_starting_binaries() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fistr1");
        for (marker, kind) in [
            ("MSMPI.DLL", Family::Microsoft),
            ("impi.dll", Family::Intel),
            ("Intel(R) MPI Library", Family::Intel),
            ("libmpi_mpifh.so.40", Family::OpenMpi),
            ("libopen-rte.so.40", Family::OpenMpi),
            ("Open MPI v5.0", Family::OpenMpi),
            ("libmpi.so.12", Family::Unknown),
            ("hydra_pmi_proxy", Family::Unknown),
        ] {
            let mut bytes = vec![0; 65533];
            bytes.extend_from_slice(marker.as_bytes());
            stub(&path, &bytes);
            assert_eq!(detect(&path), kind, "{marker}");
        }
    }

    #[test]
    fn auto_skips_mismatched_path_entries_and_explicit_conflict_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let bins = ["intel", "ms", "open"].map(|part| dir.path().join(part));
        let solver = dir.path().join(executable_name("fistr1"));
        for bin in &bins {
            std::fs::create_dir(bin).unwrap();
        }
        let intel = bins[0].join(executable_name("mpiexec"));
        let ms = bins[1].join(executable_name("mpiexec"));
        let open = bins[2].join(executable_name("mpirun"));
        stub(&intel, b"Intel(R) MPI");
        stub(&ms, b"msmpi.dll");
        stub(&open, b"Open MPI");
        let entries = [("PATH".into(), std::env::join_paths(&bins).unwrap())];
        for (family, expected) in [
            (Family::Microsoft, &ms),
            (Family::Intel, &intel),
            (Family::OpenMpi, &open),
        ] {
            assert_eq!(
                launcher(&solver, family, None, Some(&entries)).unwrap(),
                *expected
            );
        }
        assert!(
            launcher(&solver, Family::Microsoft, Some(&intel), Some(&entries))
                .unwrap_err()
                .contains("MPI mismatch")
        );
        assert!(launcher(&solver, Family::OpenMpi, None, Some(&[])).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn linux_alternatives_can_resolve_to_orterun() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("orterun");
        stub(&target, b"");
        let link = dir.path().join("mpiexec");
        std::os::unix::fs::symlink(target, &link).unwrap();
        assert_eq!(detect(&link), Family::OpenMpi);
    }
}
