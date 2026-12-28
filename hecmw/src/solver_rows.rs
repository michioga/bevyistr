//! The two standard numeric rows on a FrontISTR SOLVER card.
use super::KeywordHeader;
use fem_core::{LinearSolverMethod, SolverSettings};
use std::str::FromStr;

pub(super) fn read(rows: &[&str], solver: &mut SolverSettings) -> Result<(), &'static str> {
    let options = solver.active_option_kind();
    let max_rows = options.map_or(2, |kind| 3 + usize::from(kind.columns().1 > 0));
    solver.gmres_pair = None;
    if rows.len() == 3
        && solver.solver_method == LinearSolverMethod::Gmres
        && solver.preconditioner == 1
    {
        let pair: [Option<f64>; 2] = read_option_row(rows[2], 2, "Invalid GMRES option")?;
        match pair {
            [Some(a), Some(b)] if a.is_finite() && b.is_finite() => {
                solver.gmres_pair = Some([a, b])
            }
            _ => return Err("Expected two GMRES values"),
        }
    } else if rows.len() > max_rows {
        return Err("Additional SOLVER data rows cannot be preserved");
    }
    let row = |index: usize| rows.get(index).copied().unwrap_or_default();
    let (integer_row, real_row) = (row(0), row(1));
    let mut integers = integer_row.split(',');
    let max_iterations = optional(integers.next(), "Invalid NITER")?;
    let preconditioner_iterations = optional(integers.next(), "Invalid iterPREmax")?;
    let gmres_subspaces = optional(integers.next(), "Invalid NREST")?;
    let ordering_colors = optional(integers.next(), "Invalid NCOLOR_IN")?;
    let preconditioner_reuse = optional(integers.next(), "Invalid RECYCLEPRE")?;

    let mut reals = real_row.split(',');
    let convergence_tol = optional(reals.next(), "Invalid RESID")?;
    let diagonal_scale = optional(reals.next(), "Invalid SIGMA_DIAG")?;
    let ssor_relaxation = optional(reals.next(), "Invalid OMEGA")?;
    if integers.next().is_some() || reals.next().is_some() {
        return Err("Additional SOLVER data fields cannot be preserved");
    }

    let mut candidate = solver.clone();
    candidate.max_iterations = max_iterations;
    candidate.preconditioner_iterations = preconditioner_iterations;
    candidate.gmres_subspaces = gmres_subspaces;
    candidate.ordering_colors = ordering_colors;
    candidate.preconditioner_reuse = preconditioner_reuse;
    candidate.convergence_tol = convergence_tol;
    candidate.diagonal_scale = diagonal_scale;
    candidate.ssor_relaxation = ssor_relaxation;
    if let Some(kind) = options {
        let (integer_columns, real_columns) = kind.columns();
        let values = candidate.options_mut(kind);
        values.integers = read_option_row(row(2), integer_columns, "Invalid integer SOLVER option")?;
        values.reals = read_option_row(row(3), real_columns, "Invalid real SOLVER option")?;
    }
    candidate.validate_linear_options()?;
    *solver = candidate;
    Ok(())
}

fn read_option_row<T: FromStr, const N: usize>(
    row: &str,
    columns: usize,
    error: &'static str,
) -> Result<[Option<T>; N], &'static str> {
    let mut values = std::array::from_fn(|_| None);
    let row = row.trim();
    if row.is_empty() || row == "," {
        return Ok(values);
    }
    for (index, column) in row.split(',').enumerate() {
        if index >= columns {
            return Err("Additional SOLVER option columns cannot be preserved");
        }
        values[index] = optional(Some(column), error)?;
    }
    Ok(values)
}

pub(super) fn read_advanced_header(
    header: &KeywordHeader,
    solver: &mut SolverSettings,
) -> Result<(), &'static str> {
    let read = |key| header.params.get(key).map(|value| value.trim());
    let parse_count = |key, error| {
        read(key)
            .map(|value| value.parse::<i32>().ok().and_then(|n| u32::try_from(n).ok()).ok_or(error))
            .transpose()
    };
    solver.solver_nset = read("NSET")
        .map(|v| {
            v.parse::<i8>()
                .ok()
                .filter(|n| (-1..=1).contains(n))
                .ok_or("NSET must be -1, 0 or +1")
        })
        .transpose()?;
    let log = parse_count("LOGLEVEL", "LOGLEVEL must be a nonnegative integer")?;
    let estimate = parse_count("ESTCOND", "ESTCOND must be a nonnegative integer")?;
    let recompute = read("RECOMPUTE_RESIDUAL")
        .map(|value| value.parse::<i32>().map_err(|_| "RECOMPUTE_RESIDUAL must be an integer"))
        .transpose()?;
    if recompute.is_some() && !solver.solver_method.supports_residual_recompute() {
        return Err("RECOMPUTE_RESIDUAL requires CG, BiCGSTAB, GPBiCG or PipeCG");
    }
    let fallback = read("METHOD2")
        .map(|value| {
            LinearSolverMethod::from_frontistr(value)
                .filter(|method| method.is_fallback_method())
                .ok_or("METHOD2 must be BiCGSTAB, GMRES or GPBiCG")
        })
        .transpose()?;
    if fallback.is_some() && !solver.solver_method.supports_fallback() {
        return Err("METHOD2 requires CG, PipeCG or GroppCG");
    }
    let elimination = match read("CONTACT_ELIM") {
        None => None,
        Some("0") => Some(false),
        Some("1") => Some(true),
        _ => return Err("CONTACT_ELIM must be 0 or 1"),
    };
    solver.preconditioner_log_level = log;
    solver.condition_estimate_period = estimate;
    solver.residual_recompute_period = recompute;
    solver.fallback_method = fallback;
    solver.contact_elimination = elimination;
    Ok(())
}

fn optional<T: FromStr>(field: Option<&str>, error: &'static str) -> Result<Option<T>, &'static str> {
    field
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.parse().map_err(|_| error))
        .transpose()
}
