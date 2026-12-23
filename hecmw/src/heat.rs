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
