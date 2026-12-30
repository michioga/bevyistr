//! Parser for the FrontISTR global control file (`hecmw_ctrl.dat`).
//!
//! Actual FrontISTR format uses !KEYWORD headers with file paths on the next line:
//!
//! ```text
//! !MESH, NAME=fstrMSH, TYPE=HECMW-ENTIRE
//!  hinge.msh
//! !CONTROL, NAME=fstrCNT
//!  hinge.cnt
//! !RESULT, NAME=fstrRES, IO=OUT
//!  hinge.res
//! ```

use fem_core::{FrontistrControlSettings, FrontistrSubdirectories, SetupImportIssue};
use std::{
    io,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Default)]
pub struct HecmwCtrlContent {
    /// Editable entire mesh. For a distributed solve, this is `part_in`,
    /// not the rank-file prefix used by `fstrMSH`.
    pub mesh_path: Option<String>,
    /// Rank mesh prefix for a solve using HECMW-DIST.
    pub distributed_mesh_path: Option<String>,
    pub cnt_path: Option<String>,
    pub result_path: Option<String>,
    pub settings: FrontistrControlSettings,
    pub has_partition_input: bool,
    pub import_issues: Vec<SetupImportIssue>,
}

pub fn load_hecmw_ctrl(path: impl AsRef<Path>) -> io::Result<HecmwCtrlContent> {
    let path = path.as_ref();
    let text = std::fs::read_to_string(path)?;
    let mut control = parse_ctrl(&text);
    if control
        .cnt_path
        .as_deref()
        .is_some_and(|s| s.ends_with("_freq.cnt"))
        && text.lines().any(|s| {
            s.to_ascii_uppercase().contains("RESULT-IN")
                || s.to_ascii_uppercase().contains("FSTRDYNA")
        })
    {
        match paired_controls(path, &text, &control) {
            Ok(checked) => control = checked,
            Err(reason) => control.import_issues.push(SetupImportIssue {
                source: String::new(),
                line: 1,
                keyword: "!RESULT".into(),
                message: reason.into(),
            }),
        }
    }
    if control.settings.restart_files.iter().any(|b| b.io != fem_core::RestartIo::Out) {
        control.settings.restart_directory = std::path::absolute(path)?.parent().map(Path::to_owned);
    }
    let nested = control.settings.subdirectory_limit().is_some();
    if let Some(file) = &mut control.settings.temperature_file {
        if nested {
            *file = Path::new("fstrTEMP/STEP1").join(&*file);
        }
        *file = std::path::absolute(path)?.parent().unwrap_or(Path::new(".")).join(&*file);
    }
    for issue in &mut control.import_issues {
        issue.source = path.display().to_string();
    }
    Ok(control)
}

// Only consume the two extra RESULT roles when both stages agree.
fn paired_controls(
    path: &Path,
    text: &str,
    ctrl: &HecmwCtrlContent,
) -> Result<HecmwCtrlContent, &'static str> {
    let cnt = ctrl.cnt_path.as_deref().unwrap();
    let base = cnt.strip_suffix("_freq.cnt").unwrap();
    let result = ctrl.result_path.as_deref().ok_or("Missing fstrRES")?;
    let history = format!(
        "{}_dyna.res",
        result.strip_suffix(".res").ok_or("Expected .res header")?
    );
    let modes = format!("eig_{result}");
    let mut roles = [
        ("!RESULT,NAME=FSTRDYNA,IO=OUT", history, false),
        ("!RESULT,NAME=RESULT-IN,IO=IN", modes.clone(), false),
    ];
    let mut filtered = String::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let key = line.replace([' ', '\t'], "").to_ascii_uppercase();
        if let Some((_, value, seen)) = roles.iter_mut().find(|r| r.0 == key) {
            if *seen || lines.next().map(str::trim) != Some(value.as_str()) {
                return Err("Unexpected frequency RESULT link");
            }
            *seen = true;
        } else {
            filtered.push_str(line);
            filtered.push('\n');
        }
    }
    if !roles.iter().all(|r| r.2) {
        return Err("Missing frequency history or mode input");
    }
    let eigen = parse_ctrl(
        &std::fs::read_to_string(path.with_file_name("hecmw_ctrl_eigen.dat"))
            .map_err(|_| "Missing hecmw_ctrl_eigen.dat")?,
    );
    let mut expected = ctrl.settings.clone();
    expected.result_header = Some(modes);
    if eigen.mesh_path != ctrl.mesh_path
        || eigen.cnt_path != Some(format!("{base}_eigen.cnt"))
        || eigen.settings != expected
        || !eigen.import_issues.is_empty()
        || eigen.distributed_mesh_path.is_some()
        || ctrl.distributed_mesh_path.is_some()
    {
        return Err(
            "Eigen and frequency controls must share a direct mesh and matching result links",
        );
    }
    Ok(parse_ctrl(&filtered))
}

/// Resolves the relative paths in `content` against the directory containing
/// `ctrl_path`, returning the mesh and cnt paths that actually exist on disk.
pub fn resolve_paths(
    ctrl_path: &Path,
    content: &HecmwCtrlContent,
) -> (Option<PathBuf>, Option<PathBuf>) {
    let dir = ctrl_path.parent().unwrap_or(Path::new("."));

    let resolve_file = |rel: &str| -> Option<PathBuf> {
        let p = dir.join(rel.trim());
        if p.exists() {
            return Some(p);
        }
        // Some ctrl files omit the extension — try appending it
        let with_ext = dir.join(format!("{}.msh", rel.trim()));
        with_ext.exists().then_some(with_ext)
    };

    let mesh = content.mesh_path.as_deref().and_then(resolve_file);
    let cnt = content.cnt_path.as_deref().and_then(|p| {
        let full = dir.join(p.trim());
        full.exists().then_some(full)
    });

    (mesh, cnt)
}

pub(crate) const UNUSED_PART_OUT: &str =
    "Unused part_out on a direct mesh cannot be regenerated";

fn parse_ctrl(text: &str) -> HecmwCtrlContent {
    let mut c = HecmwCtrlContent::default();
    let mut mesh_priority = 0;
    let mut solver_mesh = None;
    let mut partition_in = None;
    let mut partition_out = None;
    let mut seen_result = false;
    let mut seen_visual = false;
    let mut seen_subdir = false;
    let mut visualizer_mesh = None;
    let mut visualizer_result = None;
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i].trim();

        // Skip blank lines and comments (# or !!)
        if line.is_empty() || line.starts_with('#') || line.starts_with("!!") {
            i += 1;
            continue;
        }

        if line.starts_with('!') {
            let keyword = line.split(',').next().unwrap_or(line).trim();
            let parameter = |key: &str| {
                line.split(',').skip(1).find_map(|field| {
                    let (name, value) = field.split_once('=')?;
                    name.trim()
                        .eq_ignore_ascii_case(key)
                        .then_some(value.trim())
                })
            };
            let name = parameter("NAME").unwrap_or("");
            if keyword.eq_ignore_ascii_case("!MESH") && name.eq_ignore_ascii_case("part_in") {
                c.has_partition_input = true;
            }
            let result = keyword.eq_ignore_ascii_case("!RESULT");
            let filename = lines[i + 1..]
                .iter()
                .map(|line| line.trim())
                .find(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with("!!"))
                .filter(|line| !line.starts_with('!'));
            let mut problem = None;
            if keyword.eq_ignore_ascii_case("!SUBDIR") {
                if seen_subdir {
                    problem = Some("Repeated SUBDIR cards cannot be preserved");
                } else {
                    seen_subdir = true;
                    c.settings.subdirectories = parse_subdir(line);
                    if c.settings.subdirectories.is_none() {
                        problem = Some("Invalid SUBDIR options");
                    }
                }
            } else if result {
                if name.eq_ignore_ascii_case("fstrTEMP") {
                    let text = parameter("TYPE");
                    if c.settings.temperature_file.is_none()
                        && parameter("IO").is_some_and(|v| v.eq_ignore_ascii_case("IN"))
                        && text.is_none_or(|v| v.eq_ignore_ascii_case("TEXT"))
                        && line.split(',').count() == 3 + usize::from(text.is_some())
                        && let Some(header) = filename.filter(|s| super::ctrl_writer::is_relative_output_header(s))
                    {
                        c.settings.temperature_file = Some(format!("{header}.0.1").into());
                    } else {
                        problem = Some("Expected one relative fstrTEMP input with IO=IN and text format");
                    }
                } else if name.eq_ignore_ascii_case("fstrRES") {
                    c.result_path = filename.map(str::to_owned);
                    problem = read_result_output(
                        line, filename, &mut seen_result,
                        &mut c.settings.result_header, &mut c.settings.binary_result,
                    ).err();
                } else if name.eq_ignore_ascii_case("vis_out") {
                    problem = read_result_output(
                        line, filename, &mut seen_visual,
                        &mut c.settings.visual_header, &mut c.settings.binary_visual,
                    ).err();
                } else if name.eq_ignore_ascii_case("result")
                    && line.split(',').count() == 3
                    && parameter("IO").is_some_and(|io| io.eq_ignore_ascii_case("IN"))
                    && visualizer_result.is_none()
                    && let Some(path) = filename
                {
                    visualizer_result = Some((i, line, path));
                } else {
                    problem = Some("This global control setting cannot be regenerated");
                }
            } else if keyword.eq_ignore_ascii_case("!MESH") && name.eq_ignore_ascii_case("mesh") {
                if line.split(',').count() == 3
                    && parameter("TYPE")
                        .is_some_and(|kind| kind.eq_ignore_ascii_case("HECMW-ENTIRE"))
                    && visualizer_mesh.is_none()
                    && let Some(path) = filename
                {
                    visualizer_mesh = Some((i, line, path));
                } else {
                    problem =
                        Some("Unsupported visualizer mesh input; expected one HECMW-ENTIRE alias");
                }
            } else if keyword.eq_ignore_ascii_case("!RESTART") {
                if line.split(',').count() == 3
                    && let Some(binding) = restart_binding(name, parameter("IO").unwrap_or(""), filename.unwrap_or(""))
                    && !c.settings.restart_files.iter().any(|r| r.name.eq_ignore_ascii_case(name))
                {
                    c.settings.restart_files.push(binding);
                } else {
                    problem = Some("Invalid or duplicate RESTART binding (expected NAME, IO and relative header)");
                }
            } else if keyword.eq_ignore_ascii_case("!MESH") {
                let kind = parameter("TYPE").unwrap_or("");
                let dist = kind.eq_ignore_ascii_case("HECMW-DIST");
                let entire = kind.eq_ignore_ascii_case("HECMW-ENTIRE");
                let entry = (i, line, filename, dist);
                let supported = if name.eq_ignore_ascii_case("fstrMSH") {
                    solver_mesh.replace(entry).is_none() && (entire || dist)
                } else if name.eq_ignore_ascii_case("part_in") {
                    partition_in.replace(entry).is_none() && entire
                } else if name.eq_ignore_ascii_case("part_out") {
                    partition_out.replace(entry).is_none() && dist
                } else {
                    false
                };
                if !supported || filename.is_none() || !has_no_mesh_refinement(line)
                    || line.split(',').count() != 3 + usize::from(parameter("REFINE").is_some())
                {
                    problem = Some("Unsupported or duplicate MESH role, format or options");
                }
            } else if keyword.eq_ignore_ascii_case("!CONTROL") {
                if !name.eq_ignore_ascii_case("fstrCNT") || line.split(',').count() != 2
                    || filename.is_none() || c.cnt_path.is_some()
                {
                    problem = Some("Expected a single CONTROL with NAME=fstrCNT and a file");
                }
            } else {
                problem = Some("This global control card cannot be regenerated");
            }
            if let Some(message) = problem {
                c.import_issues.push(SetupImportIssue {
                    source: "hecmw_ctrl.dat".into(),
                    line: i + 1,
                    keyword: line.into(),
                    message: message.into(),
                });
            }
            let candidate_priority = if keyword.eq_ignore_ascii_case("!MESH")
                && parameter("TYPE").is_none_or(|kind| !kind.eq_ignore_ascii_case("HECMW-DIST"))
            {
                if name.eq_ignore_ascii_case("fstrMSH") {
                    3
                } else if name.eq_ignore_ascii_case("part_in") {
                    2
                } else {
                    1
                }
            } else {
                0
            };

            // Identify the block role by NAME parameter or keyword
            let role = if candidate_priority > 0 {
                Some("mesh")
            } else if keyword.eq_ignore_ascii_case("!MESH")
                && name.eq_ignore_ascii_case("fstrMSH")
                && parameter("TYPE").is_some_and(|kind| kind.eq_ignore_ascii_case("HECMW-DIST"))
            {
                Some("distributed")
            } else if keyword.eq_ignore_ascii_case("!CONTROL")
                && name.eq_ignore_ascii_case("fstrCNT") && c.cnt_path.is_none()
            {
                Some("cnt")
            } else {
                None
            };

            if let (Some(role), Some(path)) = (role, filename) {
                match role {
                    "mesh" if candidate_priority >= mesh_priority => {
                        c.mesh_path = Some(path.to_owned());
                        mesh_priority = candidate_priority;
                    }
                    "distributed" => c.distributed_mesh_path = Some(path.to_owned()),
                    "cnt" => c.cnt_path = Some(path.to_owned()),
                    _ => {}
                }
            }
        }

        i += 1;
    }

    // Partition aliases are valid only when they describe the solver mesh.
    for (alias, output) in [(partition_in, false), (partition_out, true)] {
        if let Some((i, line, path, _)) = alias
            && !solver_mesh.is_some_and(|(_, _, solver_path, dist)| {
                dist && (!output || solver_path == path)
            })
        {
            c.import_issues.push(SetupImportIssue {
                source: "hecmw_ctrl.dat".into(),
                line: i + 1,
                keyword: line.into(),
                message: if output && solver_mesh.is_some_and(|(_, _, _, dist)| !dist) {
                    UNUSED_PART_OUT
                } else {
                    "Partition entries must match a distributed fstrMSH mesh"
                }.into(),
            });
        }
    }
    for (alias, target, flag, message) in [
        (
            visualizer_mesh,
            c.mesh_path.as_deref(),
            &mut c.settings.visualizer_mesh_input,
            "Visualizer mesh input must use the same entire mesh as the project",
        ),
        (
            visualizer_result,
            c.settings.result_header.as_deref(),
            &mut c.settings.visualizer_result_input,
            "Visualizer result input must use the same file header as fstrRES",
        ),
    ] {
        if let Some((i, line, path)) = alias {
            if target == Some(path) {
                *flag = true;
            } else {
                c.import_issues.push(SetupImportIssue {
                    source: "hecmw_ctrl.dat".into(),
                    line: i + 1,
                    keyword: line.into(),
                    message: message.into(),
                });
            }
        }
    }
    c
}

fn has_no_mesh_refinement(line: &str) -> bool {
    let mut values = line.split(',').skip(1).filter_map(|field| {
        let (key, value) = field.split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case("REFINE")
            .then(|| value.trim())
    });
    values
        .next()
        .is_none_or(|value| value.parse::<u32>() == Ok(0))
        && values.next().is_none()
}

fn read_result_output(
    line: &str,
    filename: Option<&str>,
    seen: &mut bool,
    header: &mut Option<String>,
    binary: &mut Option<bool>,
) -> Result<(), &'static str> {
    if std::mem::replace(seen, true) {
        return Err("Repeated result output cards cannot be preserved");
    }
    let mut name = false;
    let mut output = false;
    let mut format = None;
    for field in line.split(',').skip(1) {
        let (key, value) = field.split_once('=').ok_or("Invalid result output option")?;
        let value = value.trim().to_ascii_uppercase();
        match (key.trim().to_ascii_uppercase().as_str(), value.as_str()) {
            ("NAME", _) if !name => name = true,
            ("IO", "OUT") if !output => output = true,
            ("TYPE", "BINARY") if format.is_none() => format = Some(true),
            ("TYPE", "TEXT") if format.is_none() => format = Some(false),
            _ => return Err("Unsupported or repeated result output option"),
        }
    }
    if !output {
        return Err("Only result cards with IO=OUT can be regenerated");
    }
    let filename = filename.ok_or("Missing result output file header")?;
    if !super::ctrl_writer::is_relative_output_header(filename) {
        return Err("Result output must name a relative file within the output folder");
    }
    *header = Some(filename.to_owned());
    *binary = format;
    Ok(())
}

pub fn restart_binding(name: &str, io: &str, header: &str) -> Option<fem_core::RestartFile> {
    use fem_core::RestartIo::*;
    if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') || name.len() > 63 || !name.bytes().all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
        || !super::ctrl_writer::is_relative_output_header(header) {
        return None;
    }
    let io = match io.to_ascii_uppercase().as_str() {
        "IN" => In, "OUT" => Out, "INOUT" => InOut, _ => return None,
    };
    Some(fem_core::RestartFile { name: name.into(), io, header: header.into() })
}

pub fn parse_subdir(line: &str) -> Option<FrontistrSubdirectories> {
    let mut enabled = None;
    let mut limit = None;
    for field in line.split(',').skip(1).map(str::trim) {
        match field.to_ascii_uppercase().as_str() {
            "ON" if enabled.is_none() => enabled = Some(true),
            "OFF" if enabled.is_none() => enabled = Some(false),
            _ => {
                let (key, value) = field.split_once('=')?;
                if !key.trim().eq_ignore_ascii_case("LIMIT") || limit.is_some() {
                    return None;
                }
                limit = Some(value.trim().parse().ok()?);
            }
        }
    }
    Some(FrontistrSubdirectories { enabled: enabled?, limit })
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &str = "#\n!MESH, NAME=fstrMSH, TYPE=HECMW-ENTIRE\n hinge.msh\n\
         !CONTROL, NAME=fstrCNT\n hinge.cnt\n\
         !RESULT, NAME=fstrRES, IO=OUT\n hinge.res\n";

    #[test]
    fn restart_bindings_require_safe_headers_and_unique_names() {
        let card = "!RESTART, NAME=restart-data, IO=INOUT\n state";
        let data = parse_ctrl(card);
        assert!(data.import_issues.is_empty());
        assert_eq!(data.settings.restart_files[0].io, fem_core::RestartIo::InOut);
        for invalid in [
            card.replace("state", "../state"),
            card.replace("INOUT", "BAD"),
            card.replace("NAME=", "UNKNOWN="),
            format!("{card}\n{card}"),
        ] {
            assert!(!parse_ctrl(&invalid).import_issues.is_empty());
        }
    }

    #[test]
    fn extra_global_cards_cannot_redirect_the_control_file_or_disappear() {
        let data = parse_ctrl(&format!("{SAMPLE}!RESTART, NAME=fstrCNT, IO=OUT\n state\n"));
        assert_eq!(data.cnt_path.as_deref(), Some("hinge.cnt"));
        assert_eq!(data.settings.restart_files[0].header, "state");
        for card in [
            "!MESH GROUP, NAME=g\n fstrMSH,second",
            "!MESH, NAME=second, TYPE=HECMW-ENTIRE\n second.msh",
            "!MESH, NAME=fstrMSH, TYPE=HECMW-ENTIRE\n other.msh",
            "!CONTROL, NAME=fstrCNT\n other.cnt",
            "!CONTROL, NAME=second\n other.cnt",
            "!RESTART, NAME=1data, IO=IN\n state",
            "!RESTART, NAME=-data, IO=OUT\n state",
        ] {
            let data = parse_ctrl(&format!("{SAMPLE}{card}"));
            assert_eq!(data.cnt_path.as_deref(), Some("hinge.cnt"));
            assert_eq!(data.import_issues[0].line, SAMPLE.lines().count() + 1, "{card}");
        }
        assert!(restart_binding("_state-1", "OUT", "file").is_some());
    }

    #[test]
    fn reports_frequency_result_roles_before_export() {
        let data = parse_ctrl(&format!(
            "{SAMPLE}!RESULT, NAME=fstrDYNA, IO=OUT\n history.res\n!RESULT, NAME=result-in, IO=IN\n modes.res\n"
        ));
        assert_eq!(data.import_issues.len(), 2);
        assert_eq!(data.result_path.as_deref(), Some("hinge.res"));
    }

    #[test]
    fn reports_unsafe_or_unwritable_result_cards_with_line_numbers() {
        for card in [
            "!RESULT,NAME=vis_out,IO=IN\nplots/view",
            "!RESULT,NAME=fstrRES,IO=OUT\n../escape.res",
            "!RESULT,NAME=fstrRES,IO=OUT\nC:/external/saved.res",
            "!RESULT,NAME=vis_out,IO=OUT\n/absolute/view",
            "!RESULT,NAME=fstrRES,IO=OUT\nresults/dir/../../escape.res",
            "!RESULT,NAME=vis_out,IO=OUT\n",
            "!RESULT,NAME=vis_out,IO=OUT,TYPE=UNKNOWN\nplot",
            "!RESULT,NAME=vis_out,IO=OUT\nplot\n!RESULT,NAME=vis_out,IO=OUT\nother",
        ] {
            let data = parse_ctrl(card);
            assert_eq!(data.import_issues.len(), 1, "{card}");
            let issue = &data.import_issues[0];
            assert_eq!(issue.line, if card.ends_with("other") { 3 } else { 1 });
        }
    }

    #[test]
    fn rejects_refinement_and_visualizer_aliases_that_point_to_other_files() {
        let text = format!(
            "{}!MESH,NAME=mesh,TYPE=HECMW-ENTIRE\nother.msh\n!RESULT,NAME=result,IO=IN\nother.res\n",
            SAMPLE.replace("TYPE=HECMW-ENTIRE", "TYPE=HECMW-ENTIRE, REFINE=1")
        );
        let c = parse_ctrl(&text);
        assert_eq!(c.import_issues.len(), 3);
        assert!(!c.settings.visualizer_mesh_input);
        assert!(!c.settings.visualizer_result_input);
        assert_eq!(c.mesh_path.as_deref(), Some("hinge.msh"));
        assert!(!has_no_mesh_refinement("!MESH, REFINE=0, REFINE=1"));
    }

    #[test]
    fn parses_mesh_and_cnt() {
        let c = parse_ctrl(SAMPLE);
        assert_eq!(c.mesh_path.as_deref(), Some("hinge.msh"));
        assert_eq!(c.cnt_path.as_deref(), Some("hinge.cnt"));
    }

    #[test]
    fn distributed_project_uses_partition_input_in_either_order() {
        let entire = "!MESH, NAME = part_in, TYPE = HECMW-ENTIRE\n hinge.msh\n";
        let distributed = "!MESH, NAME=part_out, TYPE=HECMW-DIST\n hinge_2\n\
            !MESH, NAME=fstrMSH, TYPE=HECMW-DIST\n hinge_2\n";
        for text in [
            format!("{entire}{distributed}"),
            format!("{distributed}{entire}"),
        ] {
            assert!(parse_ctrl(&text).import_issues.is_empty());
            assert!(!parse_ctrl(&text.replacen("hinge_2", "other", 1)).import_issues.is_empty());
            assert_eq!(parse_ctrl(&text).mesh_path.as_deref(), Some("hinge.msh"));
        }
        assert!(parse_ctrl(distributed).mesh_path.is_none());
    }

    #[test]
    fn direct_solver_mesh_takes_priority_over_partition_input() {
        let text = format!("{SAMPLE}!MESH, NAME=part_in, TYPE=HECMW-ENTIRE\n other.msh\n");
        assert_eq!(parse_ctrl(&text).mesh_path.as_deref(), Some("hinge.msh"));
    }

    #[test]
    fn non_distributed_import_types_remain_readable() {
        let text = "!MESH, NAME=fstrMSH, TYPE=ABAQUS\n hinge.inp\n";
        assert_eq!(parse_ctrl(text).mesh_path.as_deref(), Some("hinge.inp"));
    }
}
