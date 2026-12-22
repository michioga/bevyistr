use super::{CntData, card_rows, parse_cnt, parse_keyword_header, strip_comment};
use fem_core::{AnalysisType, FemMesh, FrequencyLoad, FrequencyResponse};
use std::path::Path;

fn fields<const N: usize>(line: &str) -> Option<[&str; N]> {
    line.split(',')
        .map(str::trim)
        .collect::<Vec<_>>()
        .try_into()
        .ok()
}
fn real(s: &str) -> Option<f64> {
    s.replace(['D', 'd'], "e").parse().ok()
}

pub(super) fn parse(lines: &[&str]) -> Option<FrequencyResponse> {
    let (mut dynamic, mut modes, mut loads) = (None, None, Vec::new());
    for (i, line) in lines.iter().enumerate() {
        let raw = strip_comment(line);
        if !raw.starts_with('!') {
            continue;
        }
        let h = parse_keyword_header(raw);
        match h.name.as_str() {
            "DYNAMIC" => {
                if dynamic.is_some() || !h.params.is_empty() {
                    return None;
                }
                dynamic = Some(card_rows(&lines[i + 1..]));
            }
            "EIGENREAD" => {
                if modes.is_some() || !h.params.is_empty() {
                    return None;
                }
                let rows = card_rows(&lines[i + 1..]);
                let ["eigen_0.log", range] = rows.as_slice() else {
                    return None;
                };
                modes = Some(fields::<2>(range)?);
            }
            "FLOAD" => {
                if h.params.len() != 1 || raw.split(',').count() != 2 {
                    return None;
                }
                let case = h.params.get("LOAD CASE")?.parse().ok()?;
                let rows = card_rows(&lines[i + 1..]);
                if rows.is_empty() {
                    return None;
                }
                for row in rows {
                    let [group, dof, amp] = fields(row)?;
                    loads.push(FrequencyLoad {
                        group: group.to_string(),
                        case,
                        dof: dof.parse().ok()?,
                        amplitude: real(amp)?,
                    });
                }
            }
            _ => {}
        }
    }
    let rows = dynamic?;
    let [kind, sweep, time, damping, output, flags] = rows.as_slice() else {
        return None;
    };
    if fields(kind)? != ["11", "2"] || fields(flags)? != ["1"; 6] {
        return None;
    }
    let [start, end, count, hz] = fields(sweep)?;
    let [t0, t1] = fields(time)?;
    let ["1", "1", alpha, beta] = fields(damping)? else {
        return None;
    };
    let [history, "2", monitor] = fields(output)? else {
        return None;
    };
    let [first, last] = modes?;
    let f = FrequencyResponse {
        start_hz: real(start)?,
        end_hz: real(end)?,
        samples: count.parse().ok()?,
        excitation_hz: real(hz)?,
        start_time: real(t0)?,
        end_time: real(t1)?,
        alpha: real(alpha)?,
        beta: real(beta)?,
        history_samples: history.parse().ok()?,
        monitor: monitor.parse().ok()?,
        first_mode: first.parse().ok()?,
        last_mode: last.parse().ok()?,
        loads,
    };
    f.valid(i32::MAX as u32).then_some(f)
}

pub(super) fn attach_eigen(
    path: &Path,
    mesh: &FemMesh,
    index: usize,
    data: &mut CntData,
) -> Result<(), String> {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_suffix("_freq"))
        .ok_or("Expected paired *_freq.cnt and *_eigen.cnt")?;
    let file = path.with_file_name(format!("{stem}_eigen.cnt"));
    let eigen = parse_cnt(
        &std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?,
        mesh,
        index,
    );
    let solver = data.solver.as_mut().unwrap();
    let mut first = eigen.solver.ok_or("Missing eigen solver settings")?;
    if first.analysis_type != AnalysisType::Eigen
        || !eigen.import_issues.is_empty()
        || !eigen.materials.is_empty()
        || !eigen.sections.is_empty()
        || !eigen.contact_settings.is_empty()
        || !eigen.distributed_loads.is_empty()
        || !eigen.nodal_loads.is_empty()
        || data.boundary_conditions != eigen.boundary_conditions
        || data.output != eigen.output
    {
        return Err(
            "Expected compatible eigen CNT with the same constraints and output controls".into(),
        );
    }
    solver.eigen = first.eigen.clone();
    first.analysis_type = AnalysisType::Frequency;
    first.frequency = solver.frequency.clone();
    if &first != solver {
        return Err("The two stages must share linear solver controls".into());
    }
    Ok(())
}
