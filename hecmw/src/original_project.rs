//! Stage the files of a single FrontISTR job without regenerating any cards.
use crate::{HecmwCtrlContent, ctrl_writer};
use std::{
    fs,
    io::{self, BufRead, BufReader},
    path::{Path, PathBuf},
    time::SystemTime,
};

struct Input {
    source: PathBuf,
    relative: PathBuf,
    size: u64,
    modified: SystemTime,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

fn relative_path(name: &str) -> io::Result<&Path> {
    if name.is_empty()
        || name.contains(':')
        || name.split(['/', '\\']).any(|s| {
            s.is_empty() || s == ".." || s.ends_with(' ') || (s.ends_with('.') && s != ".")
        })
    {
        return Err(invalid(format!(
            "Expected a project-relative file name: {name}"
        )));
    }
    Ok(Path::new(name))
}

impl Input {
    fn read(root: &Path, source: &Path, relative: &str) -> io::Result<Self> {
        let relative = relative_path(relative)?.to_owned();
        let source = source.canonicalize()?;
        if !source.starts_with(root) || !source.is_file() {
            return Err(invalid(format!(
                "Input outside project: {}",
                source.display()
            )));
        }
        let meta = source.metadata()?;
        Ok(Self {
            source,
            relative,
            size: meta.len(),
            modified: meta.modified()?,
        })
    }

    fn verify(&self) -> io::Result<()> {
        let meta = self.source.metadata()?;
        if meta.len() != self.size || meta.modified()? != self.modified {
            return Err(invalid(format!(
                "Input changed since opening: {}. Reopen the project.",
                self.source.display()
            )));
        }
        Ok(())
    }
}

pub struct OriginalProject {
    global: Input,
    mesh: Input,
    cnt: Input,
    partition_control: Option<Input>,
    control: fem_core::FrontistrControlSettings,
    partition: Option<(String, u16)>,
}

impl OriginalProject {
    /// Only global control issues affect staging. The editable model's MSH
    /// and CNT compatibility reports are deliberately independent.
    pub fn capture(
        ctrl: &Path,
        content: &HecmwCtrlContent,
        partition: Option<&fem_core::FrontistrPartitionSettings>,
    ) -> io::Result<Self> {
        // This path copies the original control verbatim and never partitions a direct mesh.
        if let Some(issue) = content.import_issues.iter().find(|i| {
            i.message != crate::ctrl_reader::UNUSED_PART_OUT
        }) {
            return Err(invalid(format!("{}: {}", issue.keyword, issue.message)));
        }
        let parent = ctrl.parent().unwrap_or(Path::new(""));
        let root = parent.join(".").canonicalize()?;
        let mesh = content
            .mesh_path
            .as_deref()
            .ok_or_else(|| invalid("Missing entire mesh"))?;
        let cnt = content
            .cnt_path
            .as_deref()
            .ok_or_else(|| invalid("Missing CNT"))?;
        let global = Input::read(&root, ctrl, "hecmw_ctrl.dat")?;
        let (partition_control, partition) = if let Some(prefix) = &content.distributed_mesh_path {
            let settings = partition.ok_or_else(|| invalid("Missing partition settings"))?;
            relative_path(prefix)?;
            if let Some(ucd) = &settings.ucd {
                relative_path(ucd)?;
            }
            let name = "hecmw_part_ctrl.dat";
            (
                Some(Input::read(&root, &parent.join(name), name)?),
                Some((prefix.clone(), settings.domains.get())),
            )
        } else {
            (None, None)
        };
        check_control(
            &fs::read_to_string(ctrl)?,
            mesh,
            cnt,
            content.distributed_mesh_path.as_deref(),
        )?;
        Ok(Self {
            global,
            mesh: Input::read(&root, &parent.join(relative_path(mesh)?), mesh)?,
            cnt: Input::read(&root, &parent.join(relative_path(cnt)?), cnt)?,
            partition_control,
            control: content.settings.clone(),
            partition,
        })
    }

    pub fn mesh_path(&self) -> &Path {
        &self.mesh.relative
    }

    pub fn control(&self) -> &fem_core::FrontistrControlSettings {
        &self.control
    }

    pub fn partition(&self) -> Option<(&str, u16)> {
        self.partition
            .as_ref()
            .map(|(prefix, domains)| (prefix.as_str(), *domains))
    }

    /// The caller keeps the fresh directory only once launch succeeds.
    pub fn stage(&self, parent: &Path) -> io::Result<tempfile::TempDir> {
        let dir = tempfile::Builder::new()
            .prefix("bevyistr-original-")
            .tempdir_in(parent)?;
        for input in [&self.global, &self.mesh, &self.cnt]
            .into_iter()
            .chain(&self.partition_control)
        {
            input.verify()?;
            let dest = dir.path().join(&input.relative);
            fs::create_dir_all(dest.parent().unwrap())?;
            let mut source = fs::File::open(&input.source)?;
            let mut output = fs::File::create_new(&dest)?;
            io::copy(&mut source, &mut output)?;
            input.verify()?;
        }
        for input in [&self.mesh, &self.cnt] {
            check_dependencies(&dir.path().join(&input.relative))?;
        }
        ctrl_writer::prepare_output_directories(dir.path(), &self.control)?;
        Ok(dir)
    }
}

// The project reader resolves a preferred mesh and control. Require an
// unambiguous single job and check even the partitioner's output prefix.
fn check_control(text: &str, mesh: &str, cnt: &str, distributed: Option<&str>) -> io::Result<()> {
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#') && !s.starts_with("!!"));
    let mut roles = std::collections::HashSet::new();
    while let Some(line) = lines.next() {
        let header = line.to_ascii_uppercase();
        let mut fields = header.split(',').map(str::trim);
        let keyword = fields.next().unwrap();
        if keyword == "!SUBDIR" {
            continue;
        }
        let field = |key: &str| {
            fields
                .clone()
                .filter_map(|s| s.split_once('='))
                .find(|(k, _)| k.trim() == key)
                .map(|(_, v)| v.trim())
                .unwrap_or("")
        };
        let name = field("NAME");
        let path = lines
            .next()
            .ok_or_else(|| invalid(format!("Missing file for {line}")))?;
        relative_path(path)?;
        let valid = match (keyword, name, field("TYPE")) {
            ("!MESH", "FSTRMSH", "HECMW-ENTIRE") => distributed.is_none() && path == mesh,
            ("!MESH", "PART_IN" | "MESH", "HECMW-ENTIRE") => path == mesh,
            // A direct job can include unused partitioner cards (tutorial 19).
            ("!MESH", "PART_OUT", "HECMW-DIST") => distributed.is_none_or(|p| p == path),
            ("!MESH", "FSTRMSH", "HECMW-DIST") => Some(path) == distributed,
            ("!CONTROL", "FSTRCNT", _) => path == cnt,
            ("!RESULT", "FSTRRES" | "VIS_OUT" | "RESULT", _) => true,
            _ => false,
        };
        if !valid || !roles.insert(name.to_owned()) {
            return Err(invalid(format!("Cannot stage this control card: {line}")));
        }
    }
    if !roles.contains("FSTRMSH")
        || !roles.contains("FSTRCNT")
        || (distributed.is_some() && !(roles.contains("PART_IN") && roles.contains("PART_OUT")))
    {
        return Err(invalid("Incomplete mesh, control or partition definitions"));
    }
    Ok(())
}

// Do not run a partial copy when the job needs additional files or a
// preceding solve. Never run project-supplied scripts.
fn check_dependencies(path: &Path) -> io::Result<()> {
    let mut reader = BufReader::new(fs::File::open(path)?);
    let mut row = String::new();
    while reader.read_line(&mut row)? != 0 {
        let card = row.trim_start();
        if card.starts_with('!') && !card.starts_with("!!") {
            let mut fields = card.split(',').map(str::trim);
            let key = fields.next().unwrap().to_ascii_uppercase();
            if matches!(key.as_str(), "!INCLUDE" | "!RESTART" | "!EIGENREAD")
                || fields.filter_map(|s| s.split_once('=')).any(|(k, _)| {
                    matches!(
                        k.trim().to_ascii_uppercase().as_str(),
                        "INPUT" | "FILE" | "FILENAME"
                    )
                })
            {
                return Err(invalid(format!(
                    "Additional project files are not supported: {}",
                    card.trim()
                )));
            }
        }
        row.clear();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONTROL: &str = "!MESH, NAME=fstrMSH, TYPE=HECMW-ENTIRE\n model/a.msh\n\
        !CONTROL, NAME=fstrCNT\n controls/b.cnt\n\
        !RESULT, NAME=fstrRES, IO=OUT\n out/c.res\n";

    fn project(ctrl: &str, cnt: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("model")).unwrap();
        fs::create_dir(root.join("controls")).unwrap();
        fs::write(
            root.join("model/a.msh"),
            b"!AMPLITUDE, NAME=AMP1\r\n0,0\r\n",
        )
        .unwrap();
        fs::write(root.join("controls/b.cnt"), cnt).unwrap();
        fs::write(root.join("job.dat"), ctrl).unwrap();
        dir
    }

    fn open(dir: &Path) -> io::Result<OriginalProject> {
        let path = dir.join("job.dat");
        let control = crate::load_hecmw_ctrl(&path)?;
        let partition = if control.distributed_mesh_path.is_some() {
            Some(crate::partition_control::load(
                dir.join("hecmw_part_ctrl.dat"),
            )?)
        } else {
            None
        };
        OriginalProject::capture(&path, &control, partition.as_ref())
    }

    #[test]
    fn direct_copies_nested_inputs_in_fresh_directories_and_ignores_unused_part_out() {
        let ctrl = format!("{CONTROL}!MESH, NAME=part_out, TYPE=HECMW-DIST\n a.part\n");
        let src = project(
            &ctrl,
            "!HYPERELASTIC, TYPE=ARRUDA-BOYCE\r\n0.71,1.7029,0.1408\r\n",
        );
        let dst = tempfile::tempdir().unwrap();
        let job = open(src.path()).unwrap();
        assert_eq!(job.partition(), None);
        let first = job.stage(dst.path()).unwrap();
        let second = job.stage(dst.path()).unwrap();
        assert_ne!(first.path(), second.path());
        assert!(first.path().join("out").is_dir());
        assert_eq!(
            fs::read_to_string(first.path().join("hecmw_ctrl.dat")).unwrap(),
            ctrl
        );
        for name in ["model/a.msh", "controls/b.cnt"] {
            assert_eq!(
                fs::read(src.path().join(name)).unwrap(),
                fs::read(first.path().join(name)).unwrap()
            );
        }
    }

    #[test]
    fn distributed_preserves_partition_control_and_requires_matching_prefix() {
        let ctrl = CONTROL.replace("fstrMSH", "part_in")
            + "!MESH, NAME=part_out, TYPE=HECMW-DIST\n pieces\n"
            + "!MESH, NAME=fstrMSH, TYPE=HECMW-DIST\n pieces\n";
        let src = project(&ctrl, "!END\n");
        let part = "!PARTITION,TYPE=NODE-BASED,METHOD=PMETIS,DOMAIN=4,UCD=part.inp\n";
        fs::write(src.path().join("hecmw_part_ctrl.dat"), part).unwrap();
        let job = open(src.path()).unwrap();
        assert_eq!(job.partition(), Some(("pieces", 4)));
        let staged = job.stage(src.path()).unwrap();
        assert_eq!(
            fs::read_to_string(staged.path().join("hecmw_part_ctrl.dat")).unwrap(),
            part
        );
        fs::write(
            src.path().join("job.dat"),
            ctrl.replacen("pieces", "wrong", 1),
        )
        .unwrap();
        assert!(open(src.path()).is_err());
    }

    #[test]
    fn escaping_paths_and_incomplete_jobs_do_not_leave_a_partial_copy() {
        for out in ["../bad.res", "/bad.res", "C:\\bad.res", "..\\bad.res"] {
            let src = project(&CONTROL.replace("out/c.res", out), "!END");
            assert!(open(src.path()).is_err());
        }
        let dst = tempfile::tempdir().unwrap();
        for cnt in [
            "!EIGENREAD",
            "!RESTART",
            "!INCLUDE, INPUT=other.cnt",
            "!EQUATION, input=../other",
        ] {
            let src = project(CONTROL, cnt);
            assert!(open(src.path()).unwrap().stage(dst.path()).is_err());
            assert_eq!(fs::read_dir(dst.path()).unwrap().count(), 0);
        }
    }
}
