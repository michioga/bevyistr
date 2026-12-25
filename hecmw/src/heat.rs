use super::KeywordHeader;
use fem_core::{
    HeatControl, HeatFlux, HeatFluxKind, HeatInterval, TimeBasis, TimePoints, TimeSchedule,
};

fn real(s: &str) -> Result<f64, &'static str> {
    s.trim()
        .replace(['D', 'd'], "e")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or("Expected a finite thermal value")
}

pub(super) fn control(h: &KeywordHeader, rows: &[&str]) -> Result<HeatControl, &'static str> {
    let heat = HeatControl {
        rows: rows
            .iter()
            .map(|line| parse_heat_interval(line))
            .collect::<Result<_, _>>()?,
        beta: h.params.get("BETA").map(|v| real(v)).transpose()?,
        timepoints: h.params.get("TIMEPOINTS").cloned(),
    };
    heat.valid()
        .then_some(heat)
        .ok_or("HEAT requires intervals, a valid TIMEPOINTS name and BETA in [0,1]")
}

pub(super) fn time_points(h: &KeywordHeader, rows: &[&str]) -> Result<TimePoints, &'static str> {
    let name = h.params.get("NAME").ok_or("Missing TIME_POINTS name")?;
    let basis = h.params.get("TIME").map(String::as_str).unwrap_or("");
    if h.params.contains_key("TIME") && basis.is_empty() {
        return Err("Expected STEP or TOTAL");
    }
    let generated = h.params.contains_key("GENERATE");
    let values = if generated {
        if rows.len() != 1 || !h.params["GENERATE"].is_empty() {
            return Err("GENERATE requires one start, end, interval row");
        }
        rows[0].split(',').collect()
    } else {
        rows.to_vec()
    };
    parse_heat_times(name, basis, generated, &values)
}

pub fn parse_heat_times(
    name: &str,
    basis: &str,
    generated: bool,
    values: &[&str],
) -> Result<TimePoints, &'static str> {
    let basis = match basis.to_ascii_uppercase().as_str() {
        "" => None,
        "STEP" => Some(TimeBasis::Step),
        "TOTAL" => Some(TimeBasis::Total),
        _ => return Err("TIME must be STEP or TOTAL"),
    };
    let schedule = if generated {
        let [start, end, interval] = values else {
            return Err("Expected start, end, interval");
        };
        TimeSchedule::Generate {
            start: real(start)?,
            end: real(end)?,
            interval: real(interval)?,
        }
    } else {
        TimeSchedule::Explicit(values.iter().map(|t| real(t)).collect::<Result<_, _>>()?)
    };
    let table = TimePoints {
        name: name.into(),
        basis,
        schedule,
    };
    table
        .valid()
        .then_some(table)
        .ok_or("Check name, ascending nonnegative times or positive interval")
}

pub fn parse_heat_interval(line: &str) -> Result<HeatInterval, &'static str> {
    let fields: Vec<_> = line.split(',').map(str::trim).collect();
    if fields.len() > 6 {
        return Err("Too many HEAT columns");
    }
    let col = |i: usize| fields.get(i).copied().filter(|s| !s.is_empty());
    let step = HeatInterval {
        increment: real(fields[0])?,
        duration: col(1).map(real).transpose()?,
        minimum_increment: col(2).map(real).transpose()?,
        max_temperature_change: col(3).map(real).transpose()?,
        iterations: col(4)
            .map(|s| s.parse().map_err(|_| "Invalid HEAT iteration limit"))
            .transpose()?,
        tolerance: col(5).map(real).transpose()?,
    };
    step.valid()
        .then_some(step)
        .ok_or("HEAT needs zero for steady or a positive increment and duration and valid limits")
}

pub(super) fn fluxes(h: &KeywordHeader, rows: &[&str]) -> Result<Vec<HeatFlux>, &'static str> {
    if rows.is_empty() {
        return Err("Missing heat flux rows");
    }
    rows.iter()
        .map(|line| {
            let mut cols = line.split(',').map(str::trim);
            let target = cols.next().unwrap_or_default().to_owned();
            let kind = if h.name == "CFLUX" {
                HeatFluxKind::Node
            } else if h.name == "SFLUX" {
                HeatFluxKind::Surface
            } else {
                match cols
                    .next()
                    .unwrap_or_default()
                    .to_ascii_uppercase()
                    .as_bytes()
                {
                    b"BF" => HeatFluxKind::Body,
                    [b'S', n @ b'0'..=b'6'] => HeatFluxKind::Face(n - b'0'),
                    _ => return Err("DFLUX requires BF or S0 through S6"),
                }
            };
            let value = real(cols.next().unwrap_or_default())?;
            let flux = HeatFlux {
                target,
                kind,
                value,
                amplitude: h.params.get("AMP").cloned(),
            };
            (flux.valid() && cols.next().is_none())
                .then_some(flux)
                .ok_or("Invalid flux target, AMP or extra column")
        })
        .collect()
}

pub(super) fn scalar(rows: &[&str]) -> Result<f64, &'static str> {
    let [value] = rows else { return Err("Expected one scalar row") };
    real(value)
}

pub(super) fn initial(
    h: &KeywordHeader,
    rows: &[&str],
) -> Result<Vec<fem_core::InitialTemperature>, &'static str> {
    if !h
        .params
        .get("TYPE")
        .is_some_and(|s| s.eq_ignore_ascii_case("TEMPERATURE"))
        || rows.is_empty()
    {
        return Err("Expected INITIAL_CONDITION, TYPE=TEMPERATURE with node group rows");
    }
    temperatures(rows, false)
}

pub(super) fn temperature_result(
    header: &KeywordHeader,
    rows: &[&str],
) -> Result<fem_core::TemperatureResult, &'static str> {
    use fem_core::TemperatureReadType;
    let p = &header.params;
    if !rows.is_empty() || p.get("GRPID").is_some_and(|v| v != "1") {
        return Err("READRESULT requires no temperature rows and the default group");
    }
    let number = |key: &str| p.get(key).map(|v| v.parse::<u32>()
        .map_err(|_| "Invalid heat result step or interval")).transpose();
    let input = fem_core::TemperatureResult {
        last: number("READRESULT")?.ok_or("Expected READRESULT")?,
        start: number("SSTEP")?,
        interval: number("INTERVAL")?,
        mode: match p.get("READTYPE").map(|s| s.to_ascii_uppercase()).as_deref() {
            None => None,
            Some("STEP") => Some(TemperatureReadType::Step),
            Some("TIME") => Some(TemperatureReadType::Time),
            _ => return Err("Expected READTYPE=STEP or TIME"),
        },
        explicit_group: p.contains_key("GRPID"),
    };
    input.valid().then_some(input).ok_or("Invalid READRESULT, SSTEP or INTERVAL")
}

pub(super) fn temperatures(rows: &[&str], applied: bool) -> Result<Vec<fem_core::InitialTemperature>, &'static str> {
    if rows.is_empty() {
        return Err("Expected node or group temperature rows");
    }
    rows.iter()
        .map(|line| {
            let (name, value) = line
                .split_once(',')
                .ok_or("Expected target, temperature")?;
            let row = fem_core::InitialTemperature {
                node_group: name.trim().to_owned(),
                temperature: real(value)?,
            };
            (if applied { row.valid_applied() } else { row.valid() })
                .then_some(row)
                .ok_or("Invalid temperature target or value")
        })
        .collect()
}

pub(super) fn exchanges(
    h: &KeywordHeader,
    rows: &[&str],
) -> Result<Vec<fem_core::HeatExchange>, &'static str> {
    use fem_core::HeatExchangeKind::*;
    let (kind, surface) = match h.name.as_str() {
        "FILM" => (Film, false),
        "SFILM" => (Film, true),
        "RADIATE" => (Radiation, false),
        "SRADIATE" => (Radiation, true),
        _ => return Err("Unknown heat exchange keyword"),
    };
    if rows.is_empty() {
        return Err("Missing heat transfer rows");
    }
    rows.iter()
        .map(|line| {
            let fields: Vec<_> = line.split(',').map(str::trim).collect();
            let (target, face, coefficient, ambient) = match (surface, fields.as_slice()) {
                (false, [target, code, k, t]) => {
                    let face = match code.to_ascii_uppercase().as_bytes() {
                        [prefix, n @ b'0'..=b'6'] if *prefix == kind.prefix() as u8 => n - b'0',
                        _ if kind == Radiation => return Err("RADIATE requires R0 through R6"),
                        _ => return Err("FILM requires F0 through F6"),
                    };
                    (*target, Some(face), *k, *t)
                }
                (true, [target, k, t]) => (*target, None, *k, *t),
                (true, _) => return Err("Expected surface group, coefficient, ambient temperature"),
                _ => return Err("Expected element or group, face, coefficient, ambient temperature"),
            };
            let row = fem_core::HeatExchange {
                kind,
                target: target.to_owned(),
                face,
                coefficient: real(coefficient)?,
                ambient: real(ambient)?,
                coefficient_amp: h.params.get("AMP1").cloned(),
                ambient_amp: h.params.get("AMP2").cloned(),
            };
            row.valid()
                .then_some(row)
                .ok_or("Invalid heat exchange target, coefficient or amplitude")
        })
        .collect()
}
