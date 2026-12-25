//! Stage only a validated, self-contained fstrTEMP series. readtemp.f90
//! interpolates between adjacent STEP samples or searches existing TIME files.
use fem_core::{FemMesh, FrontistrControlSettings, TemperatureResult};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Error};
use std::path::{Path, PathBuf};

fn frames(source: &Path, spec: TemperatureResult) -> io::Result<BTreeMap<u32, PathBuf>> {
    let first = spec.start.unwrap_or(1);
    if spec.last == 1 && first == 1 {
        return Ok(BTreeMap::from([(1, source.to_owned())]));
    }
    let prefix = source
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.rsplit_once(".0."))
        .filter(|(_, n)| n.parse::<u32>().is_ok())
        .ok_or_else(|| Error::other("Choose a heat RES series member ending in .0.<step>"))?
        .0;
    let all = members(source.parent().unwrap(), prefix)?;
    let mut result = BTreeMap::new();
    if spec.by_time() {
        // TIME ignores INTERVAL and skips gaps, including a missing SSTEP.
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
        // Even at a sample boundary FrontISTR reads the previous value.
        // Step zero is the in-memory initial temperature.
        let previous = first.checked_sub(stride).ok_or_else(|| {
            Error::other("STEP would reference a negative heat step. Use SSTEP >= INTERVAL")
        })?;
        for step in (previous..=spec.last)
            .step_by(stride as usize)
            .filter(|&n| n > 0)
        {
            let path = all.get(&step).ok_or_else(|| {
                Error::other(format!("Missing required heat RES: {prefix}.0.{step}"))
            })?;
            result.insert(step, path.clone());
        }
    }
    Ok(result)
}

fn members(dir: &Path, header: &str) -> io::Result<BTreeMap<u32, PathBuf>> {
    let prefix = format!("{header}.0.");
    let mut paths = BTreeMap::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let Some(tail) = name.get(prefix.len()..) else {
            continue;
        };
        if !name.starts_with(&prefix)
            && !(cfg!(windows) && name[..prefix.len()].eq_ignore_ascii_case(&prefix))
        {
            continue;
        }
        if let Ok(n) = tail.parse::<u32>()
            && tail == n.to_string()
        {
            paths.insert(n, entry.path());
        }
    }
    Ok(paths)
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
) -> io::Result<Vec<String>> {
    let source = settings
        .temperature_file
        .as_deref()
        .ok_or_else(|| Error::other("Missing fstrTEMP"))?;
    let inputs = frames(source, spec)?;
    let output = settings.result_header(stem).into_owned();
    let mut previous = None;
    for (&step, path) in &inputs {
        let input = fs::canonicalize(path)?;
        let output_path = destination.join(format!("{output}.0.{step}"));
        if output_path.canonicalize().is_ok_and(|p| p == input)
            || destination
                .join(format!("{output}.0.1"))
                .canonicalize()
                .is_ok_and(|p| p == input)
        {
            return Err(Error::other(
                "Choose another output folder: fstrRES could overwrite the heat RES",
            ));
        }
        if !input.is_file() {
            return Err(Error::other("Select a regular temperature RES file"));
        }
        let text = fs::read_to_string(&input)?;
        crate::native_result::validate_temperature_frame(&text, mesh)
            .map_err(|reason| Error::other(format!("Heat step {step}: {reason}")))?;
        if spec.by_time() {
            let time = total_time(&text)?;
            if previous.is_some_and(|t| time <= t) {
                return Err(Error::other(format!(
                    "Non-increasing TOTALTIME at heat step {step}"
                )));
            }
            previous = Some(time);
        }
        fs::write(stage.join(format!("snapshot.{step}")), text.as_bytes())?;
    }

    // A stale intermediate frame would change TIME interpolation. Only reuse
    // an existing header when the entire set of frames is identical.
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
        let existing = members(destination, &header)?;
        if !existing.is_empty() {
            if existing.keys().ne(inputs.keys())
                || !existing.iter().all(|(step, path)| {
                    fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
                        && fs::read(path).is_ok_and(|bytes| {
                            fs::read(stage.join(format!("snapshot.{step}")))
                                .is_ok_and(|src| src == bytes)
                        })
                })
            {
                continue;
            }
            settings.temperature_file = Some(format!("{header}.0.1").into());
            return Ok(Vec::new());
        }
        let mut names = Vec::new();
        for step in inputs.keys() {
            let name = format!("{header}.0.{step}");
            fs::rename(stage.join(format!("snapshot.{step}")), stage.join(&name))?;
            names.push(name);
        }
        settings.temperature_file = Some(format!("{header}.0.1").into());
        return Ok(names);
    }
    Err(Error::other("No free temperature input name"))
}
