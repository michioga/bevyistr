use super::KeywordHeader;
use fem_core::{HeatControl, HeatFlux, HeatFluxKind};

fn real(s: &str) -> Result<f64, &'static str> {
    s.trim()
        .replace(['D', 'd'], "e")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or("Expected a finite thermal value")
}

pub(super) fn control(h: &KeywordHeader, rows: &[&str]) -> Result<HeatControl, &'static str> {
    let [line] = rows else {
        return Err("Expected one HEAT row with increment and optional duration");
    };
    let fields: Vec<_> = line.split(',').map(str::trim).collect();
    if fields.len() > 6 {
        return Err("Too many HEAT columns");
    }
    let col = |i: usize| fields.get(i).copied().filter(|s| !s.is_empty());
    let step = HeatControl {
        increment: real(fields[0])?,
        duration: col(1).map(real).transpose()?,
        minimum_increment: col(2).map(real).transpose()?,
        max_temperature_change: col(3).map(real).transpose()?,
        iterations: col(4)
            .map(|s| s.parse().map_err(|_| "Invalid HEAT iteration limit"))
            .transpose()?,
        tolerance: col(5).map(real).transpose()?,
        beta: h.params.get("BETA").map(|v| real(v)).transpose()?,
    };
    step.valid().then_some(step).ok_or("HEAT needs zero for steady or a positive increment and duration, valid limits and BETA in [0,1]")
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
    rows.iter()
        .map(|line| {
            let (name, value) = line
                .split_once(',')
                .ok_or("Expected node group, initial temperature")?;
            let row = fem_core::InitialTemperature {
                node_group: name.trim().to_owned(),
                temperature: real(value)?,
            };
            row.valid()
                .then_some(row)
                .ok_or("Initial temperature requires a named node group")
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
