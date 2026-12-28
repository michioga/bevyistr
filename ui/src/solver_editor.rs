//! Exact numeric editor for solver controls shown on the Solve page.
//!
//! Values are committed only by Enter. This keeps partially typed text out
//! of `AnalysisSetup`, while Esc reliably restores the last solver value.

use crate::layout::UiInputCapture;
use crate::measurement::editable_value;
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::scene::Scene;
use bevy::text::{EditableText, EditableTextFilter, TextCursorStyle};
use bevy::ui_widgets::{SelectAllOnFocus, TextInput};
use fem_core::{
    AnalysisType, ContactAlgorithm, DynamicStep, LinearSolverMethod, NonlinearStep, SolverSettings,
    SolverOptionKind, StepGroup, UiKeyboardState,
};

const INPUT_BG: Color = Color::srgba(0.075, 0.09, 0.10, 0.98);
const INPUT_BORDER: Color = Color::srgba(0.34, 0.40, 0.44, 0.72);
const INPUT_FOCUS_BORDER: Color = Color::srgb(0.57, 0.86, 0.92);
const INPUT_ERROR_BORDER: Color = Color::srgb(0.98, 0.36, 0.30);
const TEXT_MAIN: Color = Color::srgb(0.88, 0.92, 0.94);
const TEXT_MUTED: Color = Color::srgb(0.58, 0.66, 0.70);

#[cfg(test)]
#[path = "eigen_editor_tests.rs"]
mod eigen_tests;

#[cfg(test)]
#[path = "dynamic_editor_tests.rs"]
pub(crate) mod dynamic_tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SolverField {
    Substeps,
    StepIncrement,
    StepDuration,
    MaxIterations,
    ConvergenceTolerance,
    PreconditionerIterations,
    GmresSubspaces,
    OrderingColors,
    PreconditionerReuse,
    DiagonalScale,
    SsorRelaxation,
    PreconditionerLogLevel,
    ConditionEstimatePeriod,
    ResidualRecomputePeriod,
    OptionInteger(SolverOptionKind, usize, &'static str),
    OptionReal(SolverOptionKind, usize, &'static str),
    NonlinearMaxIterations,
    NonlinearConvergenceTolerance,
    EigenModes,
    EigenTolerance,
    EigenMaxIterations,
    EigenShift,
    DynamicStepIncrement,
    DynamicStepDuration,
    FreqStart,
    FreqEnd,
    FreqCount,
    Excitation,
    ModeFirst,
    ModeLast,
    RayleighMass,
    RayleighStiffness,
    FloadIndex,
    FloadAmplitude,
    HeatRowIndex,
    HeatRowEntry,
    TimeSetIndex,
    TimeSetEntry,
    HeatTimeName,
    HeatIncrement,
    HeatDuration,
    HeatBeta,
    DatSubdir,
    DatRestart,
    RestartFrequency,
    RestartVersion,
    RestartDirectory,
    HeatResultFile,
    ReadResult,
    ReadStart,
    ReadInterval,
    ReadType,
    ReferenceTemp,
    AppliedIndex,
    AppliedEntry,
    ExpansionMaterial,
    ExpansionValue,
    InitialIndex,
    InitialEntry,
    ExchangeIndex,
    ExchangeEntry,
    FluxIndex,
    FluxEntry,
    FixedGroup,
    FixedEntry,
    NewHeatAmp,
    FixedValue,
    HeatTable,
    HeatPoint,
    HeatTemperature,
    HeatValue,
    InitialVelocity,
    DynamicMaxIterations,
    DynamicTolerance,
    DynamicStepCount,
    DynamicLog,
    DynamicUtable,
    DynamicEnd,
    TableNumber,
    TableRow,
    TableValue,
    TableTime,
    DynamicSubsteps,
    DynamicIncrement,
    NewmarkGamma,
    NewmarkBeta,
    ContactAugmentationIterations,
}

impl SolverField {
    fn label(self) -> &'static str {
        match self {
            Self::Substeps => "Substeps",
            Self::StepIncrement => "Step increment (DTIME)",
            Self::StepDuration => "Step duration (ETIME)",
            Self::MaxIterations => "Linear max iterations",
            Self::ConvergenceTolerance => "Linear tolerance",
            Self::PreconditionerIterations => "Preconditioner iterations",
            Self::GmresSubspaces => "GMRES subspaces",
            Self::OrderingColors => "Ordering colors",
            Self::PreconditionerReuse => "Preconditioner reuse",
            Self::DiagonalScale => "Diagonal scaling factor",
            Self::SsorRelaxation => "SSOR relaxation",
            Self::PreconditionerLogLevel => "Diagnostics level",
            Self::ConditionEstimatePeriod => "Condition estimate period",
            Self::ResidualRecomputePeriod => "Residual recompute period",
            Self::OptionInteger(_, _, label) | Self::OptionReal(_, _, label) => label,
            Self::NonlinearMaxIterations => "Nonlinear max iterations",
            Self::NonlinearConvergenceTolerance => "Nonlinear residual tolerance",
            Self::EigenModes => "Requested modes",
            Self::EigenTolerance => "Eigen tolerance",
            Self::EigenMaxIterations => "Eigen maximum iterations",
            Self::EigenShift => "Eigen shift",
            Self::DynamicStepIncrement => "STEP increment (DTIME)",
            Self::DynamicStepDuration => "STEP duration (ETIME)",
            Self::FreqStart => "Start (Hz)",
            Self::FreqEnd => "End (Hz)",
            Self::FreqCount => "Sweep intervals",
            Self::Excitation => "History (Hz)",
            Self::ModeFirst => "First mode",
            Self::ModeLast => "Last mode",
            Self::RayleighMass => "Rayleigh alpha",
            Self::RayleighStiffness => "Rayleigh beta",
            Self::FloadIndex => "Load no.",
            Self::FloadAmplitude => "Amplitude",
            Self::HeatRowIndex => "Heat interval number",
            Self::HeatRowEntry => "Heat interval",
            Self::TimeSetIndex => "Time points table number",
            Self::TimeSetEntry => "Time points table",
            Self::HeatTimeName => "Active time points",
            Self::HeatIncrement => "Heat increment",
            Self::HeatDuration => "Heat duration",
            Self::HeatBeta => "Heat beta",
            Self::DatSubdir => "SUBDIR: ON or OFF, optional LIMIT=n",
            Self::RestartFrequency => "RESTART frequency: +n saves, -n resumes, blank clears",
            Self::RestartVersion => "RESTART VERSION (blank uses solver default, reduced integration needs 7+)",
            Self::RestartDirectory => "Resume from project folder (blank uses run folder)",
            Self::DatRestart => "RESTART: name,IO,header (separate entries with ;)",
            Self::HeatResultFile => "Heat result file",
            Self::ReadResult => "Last heat step (READRESULT)",
            Self::ReadStart => "First heat step (SSTEP)",
            Self::ReadInterval => "Heat step interval",
            Self::ReadType => "Heat result mode (STEP or TIME)",
            Self::ReferenceTemp => "Reference temperature",
            Self::AppliedIndex => "Applied temperature number",
            Self::AppliedEntry => "Applied temperature",
            Self::ExpansionMaterial => "Expansion material number",
            Self::ExpansionValue => "Expansion coefficient",
            Self::InitialIndex => "Initial temperature number",
            Self::InitialEntry => "Initial temperature",
            Self::ExchangeIndex => "Film / radiation number",
            Self::ExchangeEntry => "Heat transfer",
            Self::FluxIndex => "Heat flux number",
            Self::FluxEntry => "Heat flux",
            Self::FixedEntry => "Fixed node/group, temperature, AMP",
            Self::NewHeatAmp => "New heat amplitude",
            Self::FixedGroup => "FIXTEMP group",
            Self::FixedValue => "Fixed temperature",
            Self::HeatTable => "Thermal table",
            Self::HeatPoint => "Thermal point",
            Self::HeatTemperature => "Table temperature",
            Self::HeatValue => "Thermal property",
            Self::InitialVelocity => "Initial velocity",
            Self::DynamicMaxIterations => "STEP max iterations",
            Self::DynamicTolerance => "STEP convergence",
            Self::DynamicStepCount => "STEP substeps",
            Self::DynamicLog => "LOG frequency",
            Self::DynamicUtable => "UTABLE frequency",
            Self::DynamicEnd => "DYNAMIC end time",
            Self::TableNumber => "Amplitude table",
            Self::TableRow => "Amplitude point",
            Self::TableValue => "Amplitude value",
            Self::TableTime => "Amplitude time",
            Self::DynamicSubsteps => "Fallback substeps",
            Self::DynamicIncrement => "Time increment (t_delta)",
            Self::NewmarkGamma => "Newmark gamma",
            Self::NewmarkBeta => "Newmark beta",
            Self::ContactAugmentationIterations => "Contact AUGITER",
        }
    }

    fn active(self, settings: &SolverSettings) -> bool {
        let iterative = settings.solver_method.is_iterative();
        match self {
            Self::MaxIterations
            | Self::ConvergenceTolerance
            | Self::PreconditionerIterations
            | Self::OrderingColors => iterative,
            Self::GmresSubspaces => settings.solver_method == LinearSolverMethod::Gmres
                || settings.solver_method.supports_fallback()
                    && settings.fallback_method == Some(LinearSolverMethod::Gmres),
            Self::ConditionEstimatePeriod => iterative,
            Self::PreconditionerLogLevel => !iterative || matches!(settings.preconditioner, 5 | 22),
            Self::ResidualRecomputePeriod => settings.solver_method.supports_residual_recompute(),
            Self::OptionInteger(kind, ..) | Self::OptionReal(kind, ..) => {
                settings.active_option_kind() == Some(kind)
            },
            Self::PreconditionerReuse => {
                iterative && settings.analysis_type == AnalysisType::NlStatic
            }
            Self::DiagonalScale => iterative && matches!(settings.preconditioner, 3 | 10..=12),
            Self::SsorRelaxation => iterative && matches!(settings.preconditioner, 1 | 2),
            Self::EigenModes
            | Self::EigenTolerance
            | Self::EigenMaxIterations
            | Self::EigenShift => matches!(
                settings.analysis_type,
                AnalysisType::Eigen | AnalysisType::Frequency
            ),
            Self::FreqStart
            | Self::FreqEnd
            | Self::FreqCount
            | Self::Excitation
            | Self::ModeFirst
            | Self::ModeLast
            | Self::RayleighMass
            | Self::RayleighStiffness
            | Self::FloadIndex
            | Self::FloadAmplitude => {
                settings.analysis_type == AnalysisType::Frequency
                    && settings
                        .frequency
                        .as_ref()
                        .is_some_and(|f| !f.loads.is_empty())
            }
            Self::HeatRowIndex
            | Self::HeatRowEntry
            | Self::TimeSetIndex
            | Self::TimeSetEntry
            | Self::HeatTimeName
            | Self::HeatIncrement
            | Self::HeatDuration
            | Self::HeatBeta
            | Self::ExchangeIndex
            | Self::ExchangeEntry
            | Self::FluxIndex
            | Self::FluxEntry => settings.analysis_type == AnalysisType::Heat,
            Self::DatSubdir | Self::DatRestart => true,
            Self::RestartFrequency => settings.restart.is_some() || matches!(settings.analysis_type,
                AnalysisType::NlStatic | AnalysisType::Dynamic | AnalysisType::Heat),
            Self::RestartVersion => settings.restart.is_some(),
            Self::RestartDirectory => settings.restart.is_some_and(|r| r.resumes()),
            Self::InitialIndex | Self::InitialEntry => matches!(settings.analysis_type, AnalysisType::Heat | AnalysisType::Static | AnalysisType::NlStatic),
            Self::AppliedIndex | Self::AppliedEntry | Self::ReferenceTemp | Self::HeatResultFile
            | Self::ExpansionMaterial | Self::ExpansionValue => matches!(settings.analysis_type, AnalysisType::Static | AnalysisType::NlStatic),
            Self::ReadResult | Self::ReadStart | Self::ReadInterval | Self::ReadType =>
                matches!(settings.analysis_type, AnalysisType::Static | AnalysisType::NlStatic)
                    && settings.temperature_result.is_some(),
            Self::FixedGroup | Self::FixedEntry | Self::NewHeatAmp => settings.analysis_type == AnalysisType::Heat,
            Self::FixedValue => {
                settings.analysis_type == AnalysisType::Heat
                    && !settings.fixed_temperatures.is_empty()
            }
            Self::HeatTable | Self::HeatPoint | Self::HeatTemperature | Self::HeatValue => {
                settings.analysis_type == AnalysisType::Heat
            }
            Self::InitialVelocity => {
                settings.nonlinear_newmark() && settings.initial_velocity.is_some()
            }
            Self::DynamicMaxIterations | Self::DynamicTolerance => {
                settings.nonlinear_newmark() && settings.dynamic_step.is_some()
            }
            Self::DynamicStepIncrement | Self::DynamicStepDuration | Self::DynamicStepCount => {
                settings.analysis_type == AnalysisType::Dynamic && settings.dynamic_step.is_some()
            }
            Self::NewmarkGamma | Self::NewmarkBeta => {
                settings.analysis_type == AnalysisType::Dynamic
                    && settings
                        .dynamic
                        .as_ref()
                        .is_some_and(|d| d.integration == fem_core::TimeIntegration::Newmark)
            }
            Self::DynamicSubsteps
            | Self::DynamicIncrement
            | Self::DynamicEnd
            | Self::DynamicLog
            | Self::DynamicUtable => {
                settings.analysis_type == AnalysisType::Dynamic && settings.dynamic.is_some()
            }
            Self::TableNumber
            | Self::TableRow
            | Self::TableValue
            | Self::TableTime => {
                settings.analysis_type == AnalysisType::Heat
                    || (settings.analysis_type == AnalysisType::Dynamic && settings.dynamic.is_some())
            }
            Self::ContactAugmentationIterations => {
                settings.analysis_type == AnalysisType::NlStatic
                    && settings.contact_algorithm == ContactAlgorithm::AugmentedLagrange
            }
            Self::StepIncrement | Self::StepDuration => {
                settings.analysis_type == AnalysisType::NlStatic
                    && matches!(settings.nonlinear_steps.as_slice(), [step] if step.time.is_some())
            }
            Self::Substeps => {
                settings.analysis_type == AnalysisType::NlStatic
                    && settings.nonlinear_steps.len() <= 1
                    && !matches!(settings.nonlinear_steps.as_slice(), [step] if step.time.is_some() && step.substeps.is_none())
            }
            Self::NonlinearMaxIterations | Self::NonlinearConvergenceTolerance => {
                settings.analysis_type == AnalysisType::NlStatic
                    && settings.nonlinear_steps.len() <= 1
            }
        }
    }

    fn visible(self, setup: &fem_core::AnalysisSetup) -> bool {
        self.active(&setup.solver)
            && match self {
                Self::HeatTable | Self::HeatPoint | Self::HeatTemperature | Self::HeatValue => {
                    !setup.materials.is_empty()
                        && setup.materials.iter().all(|m| {
                            m.thermal
                                .as_ref()
                                .is_some_and(|p| p.tables.iter().all(|t| !t.is_empty()))
                        })
                }
                Self::AppliedIndex | Self::AppliedEntry => setup.solver.temperature_result.is_none(),
                Self::HeatResultFile => setup.solver.applied_temperatures.is_empty(),
                Self::ExpansionMaterial | Self::ExpansionValue => !setup.materials.is_empty(),
                Self::TableNumber => setup.amplitudes.len() > 1,
                Self::TableRow | Self::TableValue | Self::TableTime => !setup.amplitudes.is_empty(),
                _ => true,
            }
    }

    fn optional(self) -> bool {
        matches!(
            self,
            Self::HeatDuration
                | Self::HeatBeta
                | Self::ReadStart | Self::ReadInterval
                | Self::ReferenceTemp | Self::ExpansionValue
                | Self::DynamicLog
                | Self::DynamicUtable
                | Self::DynamicMaxIterations
                | Self::DynamicTolerance
                | Self::DynamicStepCount
                | Self::MaxIterations
                | Self::ConvergenceTolerance
                | Self::PreconditionerIterations
                | Self::GmresSubspaces
                | Self::OrderingColors
                | Self::PreconditionerReuse
                | Self::DiagonalScale
                | Self::SsorRelaxation
                | Self::ContactAugmentationIterations
                | Self::PreconditionerLogLevel
                | Self::ConditionEstimatePeriod
                | Self::ResidualRecomputePeriod
                | Self::OptionInteger(..)
                | Self::OptionReal(..)
        )
    }

    fn integer(self) -> bool {
        matches!(
            self,
            Self::Substeps
                | Self::MaxIterations
                | Self::PreconditionerIterations
                | Self::GmresSubspaces
                | Self::OrderingColors
                | Self::PreconditionerReuse
                | Self::NonlinearMaxIterations
                | Self::EigenModes
                | Self::EigenMaxIterations
                | Self::FreqCount
                | Self::ModeFirst
                | Self::ModeLast
                | Self::FloadIndex
                | Self::ReadStart | Self::ReadInterval | Self::ReadResult
                | Self::AppliedIndex | Self::ExpansionMaterial
                | Self::InitialIndex
                | Self::HeatRowIndex
                | Self::TimeSetIndex
                | Self::ExchangeIndex
                | Self::FluxIndex
                | Self::FixedGroup
                | Self::HeatTable
                | Self::HeatPoint
                | Self::TableNumber
                | Self::TableRow
                | Self::DynamicMaxIterations
                | Self::DynamicStepCount
                | Self::DynamicLog
                | Self::DynamicUtable
                | Self::DynamicSubsteps
                | Self::ContactAugmentationIterations
                | Self::PreconditionerLogLevel
                | Self::ConditionEstimatePeriod
                | Self::ResidualRecomputePeriod
                | Self::OptionInteger(..)
        )
    }

    fn signed_integer(self) -> bool {
        matches!(self, Self::ResidualRecomputePeriod | Self::OptionInteger(..))
    }
}

#[derive(Component, Clone, Copy)]
pub(crate) enum SolverControlGroup {
    Linear,
    Field(SolverField),
    Nonlinear,
    DirectHint,
    SolverOptions(SolverOptionKind),
    Eigen,
    Dynamic,
    DynamicStep,
    DynamicInfo,
    FrequencyInfo,
    HeatInfo,
    AmplitudeInfo,
    NonlinearSteps,
}

#[derive(Component, Clone, Copy)]
#[require(UiInputCapture = UiInputCapture)]
pub(crate) struct SolverValueInput(SolverField);

#[derive(Component)]
pub(crate) struct ChooseHeatResult;

#[derive(Component)]
pub(crate) struct SolverInputStatus;

#[derive(Resource, Debug, Clone, Default)]
pub(crate) struct SolverEditorState {
    error: Option<(SolverField, String)>,
    version: u64,
    load_index: usize,
    fixed: usize,
    applied: usize,
    expansion_material: usize,
    initial: usize,
    exchange: usize,
    interval: usize,
    time_set: usize,
    flux: usize,
    heat_table: usize,
    heat_point: usize,
    table: usize,
    row: usize,
}

#[derive(Debug, Clone, PartialEq)]
enum ParsedSolverValue {
    Subdir(Option<fem_core::FrontistrSubdirectories>),
    RestartFrequency(Option<i32>),
    RestartVersion(Option<i32>),
    RestartDirectory(Option<std::path::PathBuf>),
    Restarts(Vec<fem_core::RestartFile>),
    HeatFile(Option<std::path::PathBuf>),
    ReadMode(Option<fem_core::TemperatureReadType>),
    Fixed(Option<fem_core::FixedTemperature>),
    NewAmp(fem_core::Amplitude),
    Initial(Option<fem_core::InitialTemperature>),
    Exchange(Option<fem_core::HeatExchange>),
    HeatRow(Option<fem_core::HeatInterval>),
    TimeSet(Option<fem_core::TimePoints>),
    TimeName(Option<String>),
    Flux(Option<fem_core::HeatFlux>),
    Integer(u32),
    OptionalInteger(Option<u32>),
    OptionalSignedInteger(Option<i32>),
    Double(f64),
    OptionalDouble(Option<f64>),
}

pub(crate) fn spawn_solver_exact_editor(parent: &mut ChildSpawnerCommands) {
    use SolverField::*;

    let panel = parent.target_entity();
    let mut commands = parent.commands();
    commands
        .spawn_scene(solver_group(
            SolverControlGroup::Linear,
            "LINEAR ITERATION | !SOLVER",
            [
                ("Max iterations", MaxIterations, "SolverMaxIterationsInput"),
                (
                    "Relative residual",
                    ConvergenceTolerance,
                    "SolverConvergenceToleranceInput",
                ),
                (
                    "Precond. iterations",
                    PreconditionerIterations,
                    "SolverPreconditionerIterationsInput",
                ),
                (
                    "GMRES subspaces",
                    GmresSubspaces,
                    "SolverGmresSubspacesInput",
                ),
                (
                    "Ordering colors",
                    OrderingColors,
                    "SolverOrderingColorsInput",
                ),
                (
                    "Precond. reuse",
                    PreconditionerReuse,
                    "SolverPreconditionerReuseInput",
                ),
                ("Diagonal scale", DiagonalScale, "SolverDiagonalScaleInput"),
                (
                    "SSOR relaxation",
                    SsorRelaxation,
                    "SolverSsorRelaxationInput",
                ),
                ("Condition estimate period", ConditionEstimatePeriod, "SolverEstcondInput"),
                ("Residual recompute period", ResidualRecomputePeriod, "SolverRecomputeResidualInput"),
            ],
            Some("Blank optional fields use FrontISTR defaults."),
        ))
        .insert(ChildOf(panel));

    let direct_hint = "Direct method: linear iteration controls are not used. Availability depends on the FrontISTR build.";
    commands
        .spawn_scene(bsn! {
            Node
            Children [ @solver_hint(direct_hint, 9.5) ]
        })
        .insert((ChildOf(panel), SolverControlGroup::DirectHint));

    commands
        .spawn_scene(solver_value_row(
            "Diagnostics level",
            PreconditionerLogLevel,
            "SolverLogLevelInput",
        ))
        .insert(ChildOf(panel));

    for &SolverOptionGroup { kind, heading, integers, reals, hint } in SOLVER_OPTION_GROUPS {
        let fields = integers.iter().enumerate()
            .filter_map(|(index, label)| label.map(|label| (label, OptionInteger(kind, index, label), label)))
            .chain(reals.iter().enumerate()
                .map(|(index, &label)| (label, OptionReal(kind, index, label), label)));
        commands
            .spawn_scene(solver_group(SolverControlGroup::SolverOptions(kind), heading, fields, Some(hint)))
            .insert(ChildOf(panel));
    }

    commands
        .spawn_scene(solver_group(
            SolverControlGroup::Nonlinear,
            "NONLINEAR STEP | !STEP (fixed increment)",
            [
                ("Substeps", Substeps, "SolverSubstepsInput"),
                (
                    "Increment (DTIME)",
                    StepIncrement,
                    "SolverStepIncrementInput",
                ),
                ("Duration (ETIME)", StepDuration, "SolverStepDurationInput"),
                (
                    "Newton max iter.",
                    NonlinearMaxIterations,
                    "SolverNonlinearIterationsInput",
                ),
                (
                    "Residual tol.",
                    NonlinearConvergenceTolerance,
                    "SolverNonlinearToleranceInput",
                ),
            ],
            Some(
                "Independent of linear tolerance. Other nonlinear criteria use FrontISTR defaults.",
            ),
        ))
        .insert(ChildOf(panel));

    commands
        .spawn_scene(solver_value_row(
            "Contact AUGITER",
            ContactAugmentationIterations,
            "ContactAugmentationIterationsInput",
        ))
        .insert(ChildOf(panel));

    commands
        .spawn_scene(solver_group(
            SolverControlGroup::Eigen,
            "EIGENVALUE | !EIGEN (Lanczos)",
            [
                ("Requested modes", EigenModes, "EigenModesInput"),
                ("Tolerance", EigenTolerance, "EigenToleranceInput"),
                ("Max iterations", EigenMaxIterations, "EigenIterationsInput"),
                ("Shift (sigma)", EigenShift, "EigenShiftInput"),
            ],
            Some("Max iterations must exceed modes; allow ample margin. Shift is a solver parameter, not Hz. Independent of linear iterations."),
        ))
        .insert(ChildOf(panel));

    commands
        .spawn_scene(solver_hint("", 10.0))
        .insert((ChildOf(panel), SolverControlGroup::DynamicInfo));
    commands
        .spawn_scene(solver_group(
            SolverControlGroup::Dynamic,
            "TIME INTEGRATION | !DYNAMIC",
            [
                ("End time", DynamicEnd, "DynamicEndInput"),
                ("Fallback substeps", DynamicSubsteps, "DynamicSubstepsInput"),
                (
                    "Increment (t_delta)",
                    DynamicIncrement,
                    "DynamicIncrementInput",
                ),
                ("Newmark gamma", NewmarkGamma, "DynamicGammaInput"),
                ("Newmark beta", NewmarkBeta, "DynamicBetaInput"),
                (
                    "STEP DTIME",
                    DynamicStepIncrement,
                    "DynamicStepIncrementInput",
                ),
                (
                    "STEP ETIME",
                    DynamicStepDuration,
                    "DynamicStepDurationInput",
                ),
                ("STEP substeps", DynamicStepCount, "DynamicStepCountInput"),
                (
                    "STEP max iterations",
                    DynamicMaxIterations,
                    "DynamicMaxIterationsInput",
                ),
                (
                    "STEP convergence",
                    DynamicTolerance,
                    "DynamicToleranceInput",
                ),
                ("Initial velocity", InitialVelocity, "InitialVelocityInput"),
                ("LOG every (steps)", DynamicLog, "DynamicLogInput"),
                ("UTABLE every (steps)", DynamicUtable, "DynamicUtableInput"),
            ],
            None,
        ))
        .insert(ChildOf(panel));

    commands
        .spawn_scene(solver_hint("", 10.0))
        .insert((ChildOf(panel), SolverControlGroup::FrequencyInfo));
    for (label, field, name) in [
        ("Start (Hz)", FreqStart, "FreqStartInput"),
        ("End (Hz)", FreqEnd, "FreqEndInput"),
        ("Sweep intervals", FreqCount, "FreqCountInput"),
        ("History (Hz)", Excitation, "ExcitationInput"),
        ("First mode", ModeFirst, "ModeFirstInput"),
        ("Last mode", ModeLast, "ModeLastInput"),
        ("Rayleigh alpha", RayleighMass, "RayleighMassInput"),
        ("Rayleigh beta", RayleighStiffness, "RayleighStiffnessInput"),
        ("Load no.", FloadIndex, "FloadIndexInput"),
        ("Amplitude", FloadAmplitude, "FloadAmplitudeInput"),
    ] {
        commands
            .spawn_scene(solver_value_row(label, field, name))
            .insert(ChildOf(panel));
    }
    commands
        .spawn_scene(solver_hint("", 10.0))
        .insert((ChildOf(panel), SolverControlGroup::HeatInfo));
    commands
        .spawn_scene(crate::solver_runner::execution_icon_button(
            crate::ui_font::ButtonIcon::Open, "Choose heat RES frame or series...", 10.5, TEXT_MAIN,
        ))
        .insert((ChildOf(panel), ChooseHeatResult, SolverControlGroup::Field(HeatResultFile), BackgroundColor(INPUT_BG)));
    for (label, field, name) in [
        ("Heat row no.", HeatRowIndex, "HeatRowIndex"),
        ("Interval (CSV)", HeatRowEntry, "HeatRowEntry"),
        ("Heat dt (0 steady)", HeatIncrement, "HeatIncrementInput"),
        ("Duration", HeatDuration, "HeatDurationInput"),
        ("Beta (optional)", HeatBeta, "HeatBetaInput"),
        ("Time table no.", TimeSetIndex, "TimeSetIndex"),
        ("Time points (CSV)", TimeSetEntry, "TimeSetEntry"),
        ("Use table", HeatTimeName, "HeatTimeName"),
        ("SUBDIR ON/OFF", DatSubdir, "DatSubdir"),
        ("RESTART (DAT)", DatRestart, "DatRestart"),
        ("+Save / -Resume", RestartFrequency, "RestartFrequency"),
        ("Restart version", RestartVersion, "RestartVersion"),
        ("Resume folder", RestartDirectory, "RestartDirectory"),
        ("Heat RES path", HeatResultFile, "HeatResultFile"),
        ("READRESULT (last)", ReadResult, "ReadResult"),
        ("SSTEP (first)", ReadStart, "ReadStart"),
        ("INTERVAL", ReadInterval, "ReadInterval"),
        ("READTYPE", ReadType, "ReadType"),
        ("Ref. temp.", ReferenceTemp, "ReferenceTemp"),
        ("Applied temp. no.", AppliedIndex, "AppliedIndex"),
        ("ID/group, temp.", AppliedEntry, "AppliedEntry"),
        ("Expansion mat. no.", ExpansionMaterial, "ExpansionMaterial"),
        ("Expansion coeff.", ExpansionValue, "ExpansionValue"),
        ("Initial temp. no.", InitialIndex, "InitialTemperatureIndex"),
        ("Group, temp.", InitialEntry, "InitialTemperatureEntry"),
        ("Film / rad. no.", ExchangeIndex, "ExchangeIndex"),
        ("Type, ID, k, temp.", ExchangeEntry, "ExchangeEntry"),
        ("Flux no.", FluxIndex, "FluxIndexInput"),
        ("Type, target, value", FluxEntry, "FluxEntryInput"),
        ("Group no.", FixedGroup, "FixedGroupInput"),
        ("ID, temp., AMP", FixedEntry, "FixedEntryInput"),
        ("Fixed temperature", FixedValue, "FixedValueInput"),
        ("Property no.", HeatTable, "HeatTableInput"),
        ("Point no.", HeatPoint, "HeatPointInput"),
        ("Temperature", HeatTemperature, "HeatTemperatureInput"),
        ("Property value", HeatValue, "HeatValueInput"),
    ] {
        commands
            .spawn_scene(solver_value_row(label, field, name))
            .insert(ChildOf(panel));
    }
    commands
        .spawn_scene(solver_hint("", 10.0))
        .insert((ChildOf(panel), SolverControlGroup::AmplitudeInfo));
    for (label, field, name) in [
        ("New AMP (CSV)", NewHeatAmp, "NewHeatAmpInput"),
        ("Table no.", TableNumber, "AmplitudeTableInput"),
        ("Point no.", TableRow, "AmplitudeRowInput"),
        ("Value", TableValue, "AmplitudeValueInput"),
        ("Time", TableTime, "AmplitudeTimeInput"),
    ] {
        commands
            .spawn_scene(solver_value_row(label, field, name))
            .insert(ChildOf(panel));
    }

    for group in [
        SolverControlGroup::DynamicStep,
        SolverControlGroup::NonlinearSteps,
    ] {
        commands
            .spawn_scene(solver_hint("", 9.5))
            .insert((ChildOf(panel), group));
    }
    commands
        .spawn_scene(solver_hint(
            "Enter applies an exact value; Esc restores",
            9.0,
        ))
        .insert((ChildOf(panel), SolverInputStatus));
}

struct SolverOptionGroup {
    kind: SolverOptionKind,
    heading: &'static str,
    integers: &'static [Option<&'static str>],
    reals: &'static [&'static str],
    hint: &'static str,
}

const SOLVER_OPTION_GROUPS: &[SolverOptionGroup] = &[
    SolverOptionGroup {
        kind: SolverOptionKind::MlAmg,
        heading: "ML AMG | PRECOND=5",
        integers: &[
            Some("Coarse solver"), Some("Smoother"), Some("Multigrid cycle"),
            Some("Max levels"), Some("Coarsening scheme"), Some("Smoother sweeps"),
            Some("Coarse size"),
        ],
        reals: &[],
        hint: "Requires ML. Blank uses the FrontISTR default.",
    },
    SolverOptionGroup {
        kind: SolverOptionKind::SaAmg,
        heading: "SA-AMG | PRECOND=22",
        integers: &[
            Some("Coarse solver"), Some("Smoother"), Some("Multigrid cycle"),
            Some("Max levels"), None, Some("Chebyshev degree"), Some("Coarse size"),
            Some("Max aggregate size"), Some("Low-memory Galerkin"),
        ],
        reals: &[
            "Connection threshold", "Chebyshev alpha", "Spectral safety",
            "Coarsening taper", "Aggregate ordering", "Min aggregate size",
            "Verify hierarchy", "Dump aggregation VTK",
        ],
        hint: "Requires LAPACK. Blank or 0 uses the FrontISTR default.",
    },
    SolverOptionGroup {
        kind: SolverOptionKind::DirectMf,
        heading: "MULTIFRONTAL | DIRECTmf",
        integers: &[
            Some("Ordering"), Some("Mode (0/1/2)"), Some("BLR (0/1)"),
            Some("Max refinement steps"), Some("Tile size"), Some("Amalgamation width"),
            Some("BLR skip distance"), Some("BLR rank reuse (0/1)"),
        ],
        reals: &[
            "BLR epsilon", "Refinement residual", "Pivot threshold",
            "Zero pivot factor", "BLR gain cap",
        ],
        hint: "FrontISTR 6.0. Mode: 0 auto, 1 LDLT, 2 LU. BLR requires LAPACK.",
    },
];

fn solver_group(
    group: SolverControlGroup,
    heading: &'static str,
    fields: impl IntoIterator<Item = (&'static str, SolverField, &'static str)>,
    hint: Option<&'static str>,
) -> impl Scene {
    let rows = fields
        .into_iter()
        .map(|(label, field, name)| solver_value_row(label, field, name))
        .collect::<Vec<_>>();
    let hint = hint.map(|text| bsn_list! { @solver_hint(text, 9.5) });

    bsn! {
        ~{group}
        Node { flex_direction: FlexDirection::Column, row_gap: px(4.0) }
        Children [
            @solver_hint(heading, 9.5)
            --
            { rows }
            --
            { hint }
        ]
    }
}

fn solver_hint(label: &'static str, font_size: f32) -> impl Scene {
    bsn! {
        Text::new(label)
        TextFont { font_size: FontSize::Px(font_size) }
        TextColor(TEXT_MUTED)
    }
}

fn solver_value_row(label: &'static str, field: SolverField, name: &'static str) -> impl Scene {
    let row_input = matches!(
        field,
        SolverField::ReadType | SolverField::FluxEntry
            | SolverField::AppliedEntry
            | SolverField::InitialEntry
            | SolverField::ExchangeEntry
            | SolverField::FixedEntry
            | SolverField::NewHeatAmp
            | SolverField::HeatRowEntry
            | SolverField::TimeSetEntry
            | SolverField::HeatTimeName
    );
    let editable = EditableText {
        visible_width: Some(12.0),
        max_characters: if matches!(field, SolverField::RestartDirectory | SolverField::DatSubdir | SolverField::DatRestart | SolverField::HeatResultFile | SolverField::TimeSetEntry | SolverField::NewHeatAmp) {
            None
        } else {
            Some(if row_input { 256 } else { 32 })
        },
        allow_newlines: false,
        ..EditableText::new("0")
    };
    let filter = EditableTextFilter::new(move |character| {
        (matches!(field,SolverField::HeatResultFile | SolverField::DatSubdir | SolverField::DatRestart | SolverField::RestartDirectory) && !character.is_control())
            || (row_input && (character.is_ascii_alphanumeric() || matches!(character, '_' | ',' | ' ')))
            || character.is_ascii_digit()
            || ((!field.integer() || field.signed_integer()) && matches!(character, '+' | '-'))
            || (!field.integer() && matches!(character, '.' | 'e' | 'E'))
    });
    let cursor = TextCursorStyle {
        color: INPUT_FOCUS_BORDER,
        selected_text_color: Some(Color::srgb(0.02, 0.04, 0.05)),
        ..default()
    };
    bsn! {
        ~{SolverControlGroup::Field(field)}
        Node {
            width: percent(100.0),
            height: px(25.0),
            align_items: AlignItems::Center,
            column_gap: px(5.0),
        }
        Children [
            Text::new(label)
            Node { width: px(112.0) }
            TextFont { font_size: FontSize::Px(9.5) }
            TextColor(TEXT_MAIN)
            --
            Node {
                flex_grow: 1.0,
                min_width: px(70.0),
                height: px(25.0),
                padding: UiRect::axes(px(5.0), px(2.0)),
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(px(3.0)),
            }
            ~{TextInput}
            ~{bevy::input_focus::tab_navigation::TabIndex(0)}
            ~{editable}
            ~{filter}
            ~{TextLayout { justify: Justify::End, ..TextLayout::no_wrap() }}
            TextFont { font_size: FontSize::Px(10.0) }
            TextColor(TEXT_MAIN)
            ~{cursor}
            ~{SelectAllOnFocus}
            BackgroundColor(INPUT_BG)
            BorderColor::all(INPUT_BORDER)
            ~{SolverValueInput(field)}
            Name::new(name)
        ]
    }
}

pub(crate) fn solver_numeric_input_system(
    keys: Res<ButtonInput<KeyCode>>,
    mut input_focus: ResMut<InputFocus>,
    mut keyboard_state: ResMut<UiKeyboardState>,
    mut setup: ResMut<fem_core::AnalysisSetup>,
    mut state: ResMut<SolverEditorState>,
    version: Option<Res<fem_core::FemModelVersion>>,
    mut inputs: Query<(
        Entity,
        &SolverValueInput,
        &mut EditableText,
        &mut BorderColor,
    )>,
    mut statuses: Query<&mut Text, (With<SolverInputStatus>, Without<SolverControlGroup>)>,
    mut groups: Query<(&SolverControlGroup, &mut Node, Option<&mut Text>)>,
    mut heat_buttons: Query<(Ref<crate::ButtonInteraction>, &mut BackgroundColor), With<ChooseHeatResult>>,
) {
    let version = version.map_or(0, |v| v.value);
    if state.version != version {
        if input_focus.get().is_some_and(|e| inputs.contains(e)) {
            input_focus.clear();
        }
        *state = SolverEditorState {
            version,
            ..default()
        };
    }
    if state.load_index != 0
        && setup
            .solver
            .frequency
            .as_ref()
            .is_none_or(|f| state.load_index >= f.loads.len())
    {
        state.load_index = 0;
    }
    if state.interval > setup.solver.heat.rows.len() {
        state.interval = 0;
    }
    if state.time_set > setup.solver.heat_timepoints.len() {
        state.time_set = 0;
    }
    if state.initial > setup.solver.initial_temperatures.len() {
        state.initial = 0;
    }
    if state.applied > setup.solver.applied_temperatures.len() {
        state.applied = 0;
    }
    if state.expansion_material >= setup.materials.len() {
        state.expansion_material = 0;
    }
    if state.exchange > setup.solver.heat_exchanges.len() {
        state.exchange = 0;
    }
    if state.flux > setup.solver.heat_fluxes.len() {
        state.flux = 0;
    }
    if state.fixed > setup.solver.fixed_temperatures.len() {
        state.fixed = 0;
    }
    if state.heat_table != 0 && state.heat_table >= setup.materials.len() * 3 {
        state.heat_table = 0;
    }
    if state.heat_point != 0 && state.heat_point >= state.thermal_points(&setup).len() {
        state.heat_point = 0;
    }
    if state.table >= setup.amplitudes.len() && state.table != 0 {
        state.table = 0;
    }
    if state.row != 0
        && setup
            .amplitudes
            .get(state.table)
            .is_none_or(|a| state.row >= a.points.len())
    {
        state.row = 0;
    }
    if SolverField::HeatResultFile.visible(&setup) {
        for (interaction, mut color) in &mut heat_buttons {
            color.0 = crate::solver_runner::ordinary_button_color(*interaction, true);
            if interaction.is_changed() && *interaction == crate::ButtonInteraction::Pressed
                && let Some(file) = rfd::FileDialog::new()
                    .set_title("Choose an ASCII temperature RES or series member").pick_file()
            {
                input_focus.clear();
                state.apply(&mut setup, SolverField::HeatResultFile, ParsedSolverValue::HeatFile(Some(file)));
            }
        }
    }
    let focused_entity = input_focus.get();
    if state.error.is_some() && !focused_entity.is_some_and(|entity| inputs.contains(entity)) {
        state.error = None;
    }

    for (entity, field, mut input, mut border) in &mut inputs {
        let active = field.0.visible(&setup)
            && (!matches!(field.0, SolverField::TableValue | SolverField::TableTime)
                || setup
                    .amplitudes
                    .get(state.table)
                    .is_some_and(|a| !a.points.is_empty()));
        if !active && focused_entity == Some(entity) {
            input_focus.clear();
            state.error = None;
        }
        let focused = active && focused_entity == Some(entity);
        let current = editable_value(&input);

        if focused {
            if keys.just_pressed(KeyCode::Escape) {
                let restored = state.value_text(&setup, field.0);
                input.editor_mut().set_text(&restored);
                input.queue_edit(bevy::text::TextEdit::TextEnd(false));
                state.error = None;
                input_focus.clear();
                keyboard_state.text_editing = true;
            } else {
                match state.parse(&setup, field.0, &current) {
                    Ok(value) => {
                        state.error = None;
                        if keys.just_pressed(KeyCode::Enter) && !input.is_composing() {
                            state.apply(&mut setup, field.0, value);
                            input_focus.clear();
                            keyboard_state.text_editing = true;
                        }
                    }
                    Err(message) => state.error = Some((field.0, message)),
                }
            }
        } else {
            let desired = state.value_text(&setup, field.0);
            if current != desired {
                input.editor_mut().set_text(&desired);
                input.queue_edit(bevy::text::TextEdit::TextEnd(false));
            }
        }

        let field_has_error = state
            .error
            .as_ref()
            .is_some_and(|(error_field, _)| *error_field == field.0);
        *border = BorderColor::all(if field_has_error {
            INPUT_ERROR_BORDER
        } else if focused {
            INPUT_FOCUS_BORDER
        } else {
            INPUT_BORDER
        });
    }

    // Read the change ticks after committing edits. This system won't see
    // its own writes as new changes on the next frame.
    for (group, mut node, summary) in &mut groups {
        let visible = match group {
            SolverControlGroup::Linear => setup.solver.solver_method.is_iterative(),
            SolverControlGroup::Field(field) => field.visible(&setup),
            SolverControlGroup::Nonlinear => {
                SolverField::NonlinearMaxIterations.active(&setup.solver)
            }
            SolverControlGroup::DirectHint => !setup.solver.solver_method.is_iterative(),
            SolverControlGroup::SolverOptions(kind) => {
                setup.solver.active_option_kind() == Some(*kind)
            }
            SolverControlGroup::Eigen => {
                matches!(
                    setup.solver.analysis_type,
                    AnalysisType::Eigen | AnalysisType::Frequency
                )
            }
            SolverControlGroup::Dynamic => SolverField::DynamicSubsteps.active(&setup.solver),
            SolverControlGroup::DynamicInfo => {
                let visible = SolverField::DynamicEnd.visible(&setup);
                if visible
                    && let Some(mut text) = summary
                    && (setup.is_changed() || text.0.is_empty())
                {
                    let d = setup.solver.dynamic.as_ref().unwrap();
                    let method = match d.integration {
                        fem_core::TimeIntegration::CentralDifference => {
                            "Explicit central difference (11, 1)"
                        }
                        fem_core::TimeIntegration::Newmark => "Implicit Newmark (1, 1)",
                    };
                    let kind = if d.nonlinear { "Nonlinear" } else { "Linear" };
                    let velocity =
                        setup
                            .solver
                            .initial_velocity
                            .as_ref()
                            .map_or_else(String::new, |v| {
                                format!(
                                    "\nInitial velocity | {} | DOF {} | GRPID {}",
                                    v.node_group, v.dof, v.group_id
                                )
                            });
                    text.set_if_neq(Text::new(format!(
                        "{kind} | {method}\nMonitor {} every {} steps{velocity}",
                        d.monitor_node_or_group, d.monitor_interval
                    )));
                }
                visible
            }
            SolverControlGroup::FrequencyInfo => {
                let visible = SolverField::FreqStart.visible(&setup);
                if visible
                    && let Some(mut text) = summary
                    && (text.0.is_empty() || setup.is_changed() || state.is_changed())
                {
                    let f = setup.solver.frequency.as_ref().unwrap();
                    let l = &f.loads[state.load_index];
                    text.set_if_neq(Text::new(format!("DIRECT | 1. Eigen -> 2. Frequency\nModes {}-{} | Monitor node {}\nFLOAD {}/{} | {} | DOF {} | {}",f.first_mode,f.last_mode,f.monitor,state.load_index+1,f.loads.len(),l.group,l.dof,if l.case==1{"Real"}else{"Imaginary"})));
                }
                visible
            }
            SolverControlGroup::HeatInfo if matches!(setup.solver.analysis_type, AnalysisType::Static | AnalysisType::NlStatic) => {
                if let Some(mut text) = summary
                    && (text.0.is_empty() || setup.is_changed() || state.is_changed())
                {
                    let material = setup.materials.get(state.expansion_material)
                        .map_or("none", |m| m.name.as_str());
                    let source = match &setup.frontistr_control.temperature_file {
                        Some(path) => {
                            let r = setup.solver.temperature_result.unwrap_or_default();
                            let mode = if r.by_time() { "TIME uses TOTALTIME; ignores INTERVAL" }
                                else { "STEP uses INTERVAL (default 1)" };
                            format!("Direct / MPI | {} to {} | match heat partition\n{mode}\n{}\nEnter - to clear the heat RES",
                                r.start.unwrap_or(1), r.last, path.display())
                        }
                        None if setup.solver.temperature_result.is_some() => "READRESULT | Select a heat RES".into(),
                        None => format!("Applied: {} | Initial: {}\nNext number adds a row; - removes it\nClear applied rows to choose a heat RES",
                            setup.solver.applied_temperatures.len(), setup.solver.initial_temperatures.len()),
                    };
                    text.set_if_neq(Text::new(format!(
                        "THERMAL STRESS | optional\nExpansion material: {material}\n{source}"
                    )));
                }
                true
            }
            SolverControlGroup::HeatInfo => {
                let visible = setup.solver.analysis_type == AnalysisType::Heat;
                if visible
                    && let Some(mut text) = summary
                    && (text.0.is_empty() || setup.is_changed() || state.is_changed())
                {
                    let heat = &setup.solver.heat;
                    let mode = heat.mode();
                    let rows = &setup.solver.heat_fluxes;
                    let mut label = format!(
                        "{mode} HEAT | Enter to apply\nFlux {} | {} | {} to add\nN / BF / S0-S6, ID/group, value[, AMP]\nSF, surface group, value[, AMP]\nEnter - to remove a selected row",
                        state.flux + 1,
                        rows.get(state.flux)
                            .map(flux_text)
                            .unwrap_or_else(|| "new".into()),
                        rows.len() + 1
                    );
                    label.push_str(&format!(
                        "\nHeat row {} of {} | {} to add\n\
                         dt, duration, min dt, max dT, iters, tol\n\
                         Time table {} of {} | {} to add\n\
                         Name, STEP/TOTAL, LIST, t1, t2, ...\n\
                         or Name, TOTAL, GENERATE, t0, end, dt\n\
                         Use table: {} (- to clear)",
                        state.interval + 1,
                        heat.rows.len(),
                        heat.rows.len() + 1,
                        state.time_set + 1,
                        setup.solver.heat_timepoints.len(),
                        setup.solver.heat_timepoints.len() + 1,
                        heat.timepoints.as_deref().unwrap_or("none"),
                    ));
                    if heat.timepoints.is_some()
                        && heat
                            .rows
                            .iter()
                            .any(|r| r.minimum_increment.unwrap_or(0.) == 0.)
                    {
                        label.push_str("\nTime points inactive on rows without positive min dt");
                    }
                    let init = &setup.solver.initial_temperatures;
                    let exchanges = &setup.solver.heat_exchanges;
                    label.push_str(&format!(
                        "\nInitial {} | {} | {} to add\nFilm / radiation {} | {} | {} to add\
                         \nFilm F0-F6/SF | Radiation R0-R6/SR\
                         \nType, target, coefficient, ambient\nOptional columns: AMP1, AMP2",
                        state.initial + 1,
                        init.get(state.initial).map(initial_text).unwrap_or_else(|| "new".into()),
                        init.len() + 1,
                        state.exchange + 1,
                        exchanges.get(state.exchange).map(exchange_text).unwrap_or_else(|| "new".into()),
                        exchanges.len() + 1,
                    ));
                    let fixed = &setup.solver.fixed_temperatures;
                    label.push_str(&format!(
                        "\nFIXTEMP {} | {} | {} to add\nNode/group, temperature[, AMP]\
                         \nNew AMP: name, RELATIVE/ABSOLUTE,\nvalue, time, ...",
                        state.fixed + 1,
                        fixed.get(state.fixed).map(fixed_text).unwrap_or_else(|| "new".into()),
                        fixed.len() + 1,
                    ));
                    if SolverField::HeatTable.visible(&setup) {
                        label.push_str(&format!(
                            "\n{} | {} ({}/{}) | point {}/{}",
                            setup.materials[state.heat_table / 3].name,
                            fem_core::ThermalProperties::NAMES[state.heat_table % 3],
                            state.heat_table + 1,
                            setup.materials.len() * 3,
                            state.heat_point + 1,
                            state.thermal_points(&setup).len()
                        ));
                    }
                    text.set_if_neq(Text::new(label));
                }
                visible
            }
            SolverControlGroup::AmplitudeInfo => {
                let visible = SolverField::TableRow.visible(&setup);
                if visible
                    && let Some(mut text) = summary
                    && (text.0.is_empty() || setup.is_changed() || state.is_changed())
                {
                    let table = &setup.amplitudes[state.table];
                    text.set_if_neq(Text::new(format!(
                        "{} !AMPLITUDE | {} ({}/{})\nPoint {} / {} | {}",
                        match table.source {
                            fem_core::AmplitudeSource::Msh => "MSH",
                            fem_core::AmplitudeSource::Cnt => "CNT",
                        },
                        table.name,
                        state.table + 1,
                        setup.amplitudes.len(),
                        state.row + 1,
                        table.points.len(),
                        if table.absolute {
                            "Absolute"
                        } else {
                            "Relative"
                        }
                    )));
                }
                visible
            }
            SolverControlGroup::NonlinearSteps => {
                let steps = &setup.solver.nonlinear_steps;
                let inactive = !setup.solver.has_visco_step()
                    && setup.materials.iter().any(|m| m.time_dependent.is_some());
                let visible = setup.solver.analysis_type == AnalysisType::NlStatic
                    && (!steps.is_empty() || inactive);
                if visible
                    && let Some(mut text) = summary
                    && (setup.is_changed() || text.0.is_empty())
                {
                    let mut message = if steps.is_empty() {
                        String::new()
                    } else {
                        nonlinear_steps_summary(steps)
                    };
                    if inactive {
                        message.push_str("\nSTATIC: no time evolution for creep or viscoelasticity. VISCO changes loading and may require different increments.");
                    }
                    text.set_if_neq(Text::new(message));
                }
                visible
            }
            SolverControlGroup::DynamicStep => {
                if let Some(step) = setup.solver.dynamic_step.as_ref()
                    && setup.solver.analysis_type == AnalysisType::Dynamic
                {
                    if let Some(mut text) = summary
                        && (setup.is_changed() || text.0.is_empty())
                    {
                        let mut value = dynamic_step_summary(step);
                        if step
                            .groups
                            .iter()
                            .any(|g| matches!(g, StepGroup::Contact(_)))
                        {
                            value.push_str("\nContact algorithm: ");
                            value.push_str(setup.solver.contact_algorithm.frontistr_value());
                        }
                        if text.0 != value {
                            text.0 = value;
                        }
                    }
                    true
                } else {
                    false
                }
            }
        };
        let display = if visible { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
    if let Ok(mut status) = statuses.single_mut() {
        **status = state
            .error
            .as_ref()
            .map(|(field, message)| format!("{}: {message}; Esc restores", field.label()))
            .unwrap_or_else(|| "Enter applies an exact value; Esc restores".to_string());
    }
}

impl SolverEditorState {
    fn thermal_points<'a>(&self, setup: &'a fem_core::AnalysisSetup) -> &'a [(f64, f64)] {
        setup
            .materials
            .get(self.heat_table / 3)
            .and_then(|m| m.thermal.as_ref())
            .map_or(&[], |p| p.tables[self.heat_table % 3].as_slice())
    }
    fn value_text(&self, setup: &fem_core::AnalysisSetup, field: SolverField) -> String {
        match field {
            SolverField::FloadIndex => (self.load_index + 1).to_string(),
            SolverField::FloadAmplitude => format_optional_real(
                setup
                    .solver
                    .frequency
                    .as_ref()
                    .and_then(|f| f.loads.get(self.load_index))
                    .map(|l| l.amplitude),
            ),
            SolverField::HeatRowIndex => (self.interval + 1).to_string(),
            SolverField::HeatRowEntry => setup
                .solver
                .heat
                .rows
                .get(self.interval)
                .map(heat_interval_text)
                .unwrap_or_default(),
            SolverField::HeatIncrement => setup
                .solver
                .heat
                .rows
                .get(self.interval)
                .map(|r| format!("{:e}", r.increment))
                .unwrap_or_default(),
            SolverField::HeatDuration => format_optional_real(
                setup
                    .solver
                    .heat
                    .rows
                    .get(self.interval)
                    .and_then(|r| r.duration),
            ),
            SolverField::TimeSetIndex => (self.time_set + 1).to_string(),
            SolverField::TimeSetEntry => setup
                .solver
                .heat_timepoints
                .get(self.time_set)
                .map(time_set_text)
                .unwrap_or_default(),
            SolverField::HeatTimeName => setup.solver.heat.timepoints.clone().unwrap_or_default(),
            SolverField::RestartFrequency => setup.solver.restart.and_then(|r|r.frequency).map(|n|n.to_string()).unwrap_or_default(),
            SolverField::RestartVersion => setup.solver.restart.and_then(|r|r.version).map(|n|n.to_string()).unwrap_or_default(),
            SolverField::RestartDirectory => setup.frontistr_control.restart_directory.as_ref().map(|p|p.display().to_string()).unwrap_or_default(),
            SolverField::DatSubdir => setup.frontistr_control.subdirectories.map(|v| {
                let mode = if v.enabled { "ON" } else { "OFF" };
                v.limit.map_or_else(|| mode.to_string(), |n| format!("{mode},LIMIT={n}"))
            }).unwrap_or_default(),
            SolverField::DatRestart => setup.frontistr_control.restart_files.iter()
                .map(|v| format!("{},{},{}", v.name, v.io.keyword(), v.header))
                .collect::<Vec<_>>().join(";"),
            SolverField::ReadResult => format_optional_count(setup.solver.temperature_result.map(|r| r.last)),
            SolverField::ReadStart => format_optional_count(setup.solver.temperature_result.and_then(|r| r.start)),
            SolverField::ReadInterval => format_optional_count(setup.solver.temperature_result.and_then(|r| r.interval)),
            SolverField::ReadType => setup.solver.temperature_result.and_then(|r| r.mode)
                .map_or("", |m| m.keyword()).to_owned(),
            SolverField::HeatResultFile => setup.frontistr_control.temperature_file.as_deref()
                .map(|p| p.display().to_string()).unwrap_or_default(),
            SolverField::AppliedIndex => (self.applied + 1).to_string(),
            SolverField::AppliedEntry => setup.solver.applied_temperatures
                .get(self.applied).map(initial_text).unwrap_or_default(),
            SolverField::ExpansionMaterial => (self.expansion_material + 1).to_string(),
            SolverField::ExpansionValue => format_optional_real(setup.materials
                .get(self.expansion_material).and_then(|mat| mat.expansion)),
            SolverField::InitialIndex => (self.initial + 1).to_string(),
            SolverField::InitialEntry => setup
                .solver
                .initial_temperatures
                .get(self.initial)
                .map(initial_text)
                .unwrap_or_default(),
            SolverField::ExchangeIndex => (self.exchange + 1).to_string(),
            SolverField::ExchangeEntry => setup
                .solver
                .heat_exchanges
                .get(self.exchange)
                .map(exchange_text)
                .unwrap_or_default(),
            SolverField::FluxIndex => (self.flux + 1).to_string(),
            SolverField::FluxEntry => setup
                .solver
                .heat_fluxes
                .get(self.flux)
                .map(flux_text)
                .unwrap_or_default(),
            SolverField::NewHeatAmp => String::new(),
            SolverField::FixedEntry => setup.solver.fixed_temperatures.get(self.fixed)
                .map(fixed_text).unwrap_or_default(),
            SolverField::FixedGroup => (self.fixed + 1).to_string(),
            SolverField::FixedValue => format_optional_real(
                setup
                    .solver
                    .fixed_temperatures
                    .get(self.fixed)
                    .map(|bc| bc.temperature),
            ),
            SolverField::HeatTable => (self.heat_table + 1).to_string(),
            SolverField::HeatPoint => (self.heat_point + 1).to_string(),
            SolverField::HeatTemperature | SolverField::HeatValue => {
                format_optional_real(self.thermal_points(setup).get(self.heat_point).map(|p| {
                    if field == SolverField::HeatTemperature {
                        p.1
                    } else {
                        p.0
                    }
                }))
            }
            SolverField::DynamicUtable => format_optional_count(setup.output.utable_frequency),
            SolverField::DynamicLog => format_optional_count(setup.output.log_frequency),
            SolverField::TableNumber => (self.table + 1).to_string(),
            SolverField::TableRow => (self.row + 1).to_string(),
            SolverField::TableValue | SolverField::TableTime => {
                let point = setup
                    .amplitudes
                    .get(self.table)
                    .and_then(|a| a.points.get(self.row));
                format_optional_real(point.map(|p| {
                    if field == SolverField::TableTime {
                        p.1
                    } else {
                        p.0
                    }
                }))
            }
            _ => solver_value_text(&setup.solver, field),
        }
    }

    fn parse(
        &self,
        setup: &fem_core::AnalysisSetup,
        field: SolverField,
        text: &str,
    ) -> Result<ParsedSolverValue, String> {
        let heat = &setup.solver.heat;
        let tables = &setup.solver.heat_timepoints;
        let fixed = &setup.solver.fixed_temperatures;
        if matches!(field, SolverField::RestartFrequency | SolverField::RestartVersion) {
            let n = if text.trim().is_empty() { None } else {
                Some(text.trim().parse::<i32>().map_err(|_| "enter a signed integer")?)
            };
            if field == SolverField::RestartVersion {
                if n.is_some_and(|v| v <= 0) { return Err("VERSION must be positive".into()); }
                return Ok(ParsedSolverValue::RestartVersion(n));
            }
            if n == Some(i32::MIN) { return Err("frequency out of range".into()); }
            return Ok(ParsedSolverValue::RestartFrequency(n));
        }
        if field == SolverField::RestartDirectory {
            if matches!(text.trim(), "" | "-") { return Ok(ParsedSolverValue::RestartDirectory(None)); }
            let path = std::path::PathBuf::from(text.trim());
            if !path.is_absolute() || !path.is_dir() { return Err("enter the full restart folder path".into()); }
            return Ok(ParsedSolverValue::RestartDirectory(Some(path)));
        }
        if field == SolverField::DatSubdir {
            let value = text.trim();
            if matches!(value, "" | "-") { return Ok(ParsedSolverValue::Subdir(None)); }
            return hecmw::ctrl_reader::parse_subdir(&format!("!SUBDIR,{value}"))
                .map(|v| ParsedSolverValue::Subdir(Some(v)))
                .ok_or_else(|| "enter OFF or ON,LIMIT=5000".into());
        }
        if field == SolverField::DatRestart {
            let mut files = Vec::<fem_core::RestartFile>::new();
            if !matches!(text.trim(), "" | "-") {
                for row in text.split(';') {
                    let fields = row.split(',').map(str::trim).collect::<Vec<_>>();
                    let [name, io, header] = fields.as_slice() else {
                        return Err("enter name,IN/OUT/INOUT,relative_header".into());
                    };
                    let file = hecmw::ctrl_reader::restart_binding(name, io, header)
                        .ok_or("invalid restart binding")?;
                    if files.iter().any(|f| f.name.eq_ignore_ascii_case(name)) {
                        return Err("duplicate restart name".into());
                    }
                    files.push(file);
                }
            }
            return Ok(ParsedSolverValue::Restarts(files));
        }
        if field == SolverField::ReadType {
            return Ok(ParsedSolverValue::ReadMode(match text.trim().to_ascii_uppercase().as_str() {
                "" => None,
                "STEP" => Some(fem_core::TemperatureReadType::Step),
                "TIME" => Some(fem_core::TemperatureReadType::Time),
                _ => return Err("enter STEP or TIME".into()),
            }));
        }
        if field == SolverField::HeatResultFile {
            let name = text.trim();
            if matches!(name, "" | "-") {
                return Ok(ParsedSolverValue::HeatFile(None));
            }
            let path = std::path::PathBuf::from(name);
            if !path.is_absolute() {
                return Err("enter a full path to a heat RES frame".into());
            }
            return Ok(ParsedSolverValue::HeatFile(Some(path)));
        }
        if field == SolverField::NewHeatAmp {
            let table = parse_new_heat_amp(text)?;
            if setup.amplitudes.iter().any(|a| a.name.eq_ignore_ascii_case(&table.name)) {
                return Err("amplitude name already used".into());
            }
            return Ok(ParsedSolverValue::NewAmp(table));
        }
        if field == SolverField::FixedValue && self.fixed >= fixed.len() {
            return Err("add the new row with ID, temp., AMP first".into());
        }
        if field == SolverField::FixedEntry {
            if text.trim() == "-" && self.fixed < fixed.len() {
                return Ok(ParsedSolverValue::Fixed(None));
            }
            let cols: Vec<_> = text.split(',').map(str::trim).collect();
            if !(2..=3).contains(&cols.len()) {
                return Err("enter node/group, temperature[, AMP]".into());
            }
            let amplitude = cols.get(2).filter(|a| !a.is_empty()).map(|a| a.to_string());
            if let Some(name) = &amplitude
                && !setup.amplitudes.iter().any(|a| a.name.eq_ignore_ascii_case(name))
            {
                return Err("unknown AMP, add the amplitude table first".into());
            }
            let row = fem_core::FixedTemperature {
                node_group: cols[0].into(),
                temperature: cols[1].parse().map_err(|_| "invalid temperature")?,
                starts_card: fixed.get(self.fixed).is_none_or(|old| old.starts_card || old.amplitude != amplitude),
                amplitude,
            };
            if !row.valid() || fixed.iter().enumerate().any(|(i,r)| i != self.fixed && r.node_group.eq_ignore_ascii_case(cols[0])) {
                return Err("check target, duplicate group and finite temperature".into());
            }
            return Ok(ParsedSolverValue::Fixed(Some(row)));
        }
        if field == SolverField::HeatRowEntry {
            if text.trim() == "-" {
                if heat.rows.len() <= 1 || self.interval >= heat.rows.len() {
                    return Err("keep at least one heat row".into());
                }
                return Ok(ParsedSolverValue::HeatRow(None));
            }
            return Ok(ParsedSolverValue::HeatRow(Some(
                hecmw::cnt::parse_heat_interval(text)?,
            )));
        }
        if matches!(
            field,
            SolverField::HeatIncrement | SolverField::HeatDuration
        ) && self.interval >= heat.rows.len()
        {
            return Err("add the new row with Interval (CSV) first".into());
        }
        if field == SolverField::TimeSetEntry {
            if text.trim() == "-" && self.time_set < tables.len() {
                if heat
                    .timepoints
                    .as_ref()
                    .is_some_and(|n| tables[self.time_set].name.eq_ignore_ascii_case(n))
                {
                    return Err("clear Use table before deleting the active table".into());
                }
                return Ok(ParsedSolverValue::TimeSet(None));
            }
            let cols: Vec<_> = text.split(',').map(str::trim).collect();
            let [name, basis, mode, times @ ..] = cols.as_slice() else {
                return Err("enter name, STEP/TOTAL, LIST/GENERATE, times".into());
            };
            let generated = match mode.to_ascii_uppercase().as_str() {
                "LIST" => false,
                "GENERATE" => true,
                _ => return Err("use LIST or GENERATE".into()),
            };
            let table = hecmw::cnt::parse_heat_times(name, basis, generated, times)?;
            if tables
                .iter()
                .enumerate()
                .any(|(i, t)| i != self.time_set && t.name.eq_ignore_ascii_case(name))
            {
                return Err("table name already used".into());
            }
            return Ok(ParsedSolverValue::TimeSet(Some(table)));
        }
        if field == SolverField::HeatTimeName {
            let name = text.trim();
            if matches!(name, "" | "-") {
                return Ok(ParsedSolverValue::TimeName(None));
            }
            let table = tables
                .iter()
                .find(|t| t.name.eq_ignore_ascii_case(name))
                .ok_or("unknown time table")?;
            return Ok(ParsedSolverValue::TimeName(Some(table.name.clone())));
        }
        if matches!(field, SolverField::InitialEntry | SolverField::AppliedEntry) {
            let applied = field == SolverField::AppliedEntry;
            let existing = if applied {
                self.applied < setup.solver.applied_temperatures.len()
            } else {
                self.initial < setup.solver.initial_temperatures.len()
            };
            if text.trim() == "-" && existing {
                return Ok(ParsedSolverValue::Initial(None));
            }
            let (group, value) = text.split_once(',').ok_or("enter group, temperature")?;
            let row = fem_core::InitialTemperature {
                node_group: group.trim().into(),
                temperature: value.trim().parse().map_err(|_| "invalid temperature")?,
            };
            if applied && !row.valid_applied() {
                return Err("enter node ID or group and finite temperature".into());
            }
            if !applied && !row.valid() {
                return Err("enter a node group and finite temperature".into());
            }
            return Ok(ParsedSolverValue::Initial(Some(row)));
        }
        if field == SolverField::ExchangeEntry {
            if text.trim() == "-" && self.exchange < setup.solver.heat_exchanges.len() {
                return Ok(ParsedSolverValue::Exchange(None));
            }
            return parse_exchange(text).map(|row| ParsedSolverValue::Exchange(Some(row)));
        }
        if field == SolverField::FluxEntry {
            if text.trim() == "-" && self.flux < setup.solver.heat_fluxes.len() {
                return Ok(ParsedSolverValue::Flux(None));
            }
            return parse_flux(text).map(|flux| ParsedSolverValue::Flux(Some(flux)));
        }
        let value = parse_solver_value(field, text)?;
        match (field, value.clone()) {
            (SolverField::HeatRowIndex, ParsedSolverValue::Integer(n))
                if n as usize > heat.rows.len() + 1 =>
            {
                return Err("select an existing interval or the next number".into());
            }
            (SolverField::TimeSetIndex, ParsedSolverValue::Integer(n))
                if n as usize > tables.len() + 1 =>
            {
                return Err("select an existing time table or the next number".into());
            }
            (SolverField::AppliedIndex, ParsedSolverValue::Integer(n))
                if n as usize > setup.solver.applied_temperatures.len() + 1 =>
            {
                return Err("select an existing temperature or the next number".into());
            }
            (SolverField::ExpansionMaterial, ParsedSolverValue::Integer(n))
                if n as usize > setup.materials.len() =>
            {
                return Err("select an existing material".into());
            }
            (SolverField::ExpansionValue, _) if self.expansion_material >= setup.materials.len() => {
                return Err("select an existing material".into());
            }
            (SolverField::InitialIndex, ParsedSolverValue::Integer(n))
                if n as usize > setup.solver.initial_temperatures.len() + 1 =>
            {
                return Err("select an existing row or the next number".into());
            }
            (SolverField::ExchangeIndex, ParsedSolverValue::Integer(n))
                if n as usize > setup.solver.heat_exchanges.len() + 1 =>
            {
                return Err("select an existing heat exchange or the next number".into());
            }
            (SolverField::FluxIndex, ParsedSolverValue::Integer(n))
                if n as usize > setup.solver.heat_fluxes.len() + 1 =>
            {
                return Err("select an existing flux or the next number".into());
            }
            (SolverField::HeatIncrement, ParsedSolverValue::Double(v)) if v < 0. => {
                return Err("use zero for steady or positive dt".into());
            }
            (SolverField::HeatDuration, ParsedSolverValue::OptionalDouble(Some(v))) if v <= 0. => {
                return Err("enter a positive duration".into());
            }
            (SolverField::HeatBeta, ParsedSolverValue::OptionalDouble(Some(v)))
                if !(0.0..=1.0).contains(&v) =>
            {
                return Err("beta must be between zero and one".into());
            }
            (SolverField::FloadIndex, ParsedSolverValue::Integer(n))
                if n as usize > setup.solver.frequency.as_ref().unwrap().loads.len() =>
            {
                return Err("load number out of range".into());
            }
            (SolverField::FixedGroup, ParsedSolverValue::Integer(n))
                if n as usize > setup.solver.fixed_temperatures.len() + 1 =>
            {
                return Err("group out of range".into());
            }
            (SolverField::HeatTable, ParsedSolverValue::Integer(n))
                if n as usize > setup.materials.len() * 3 =>
            {
                return Err("property out of range".into());
            }
            (SolverField::HeatPoint, ParsedSolverValue::Integer(n))
                if n as usize > self.thermal_points(setup).len() =>
            {
                return Err("point out of range".into());
            }
            (SolverField::HeatValue, ParsedSolverValue::Double(v)) if v <= 0. => {
                return Err("enter a positive property".into());
            }
            (SolverField::HeatTemperature, ParsedSolverValue::Double(v)) => {
                let t = self.thermal_points(setup);
                if (self.heat_point > 0 && t[self.heat_point - 1].1 >= v)
                    || t.get(self.heat_point + 1).is_some_and(|p| p.1 <= v)
                {
                    return Err("temperatures must increase".into());
                }
            }
            (SolverField::TableNumber, ParsedSolverValue::Integer(n))
                if n as usize > setup.amplitudes.len() =>
            {
                return Err("table number out of range".into());
            }
            (SolverField::TableRow, ParsedSolverValue::Integer(n))
                if n as usize > setup.amplitudes[self.table].points.len() =>
            {
                return Err("point number out of range".into());
            }
            (SolverField::TableTime, ParsedSolverValue::Double(time)) => {
                let points = &setup.amplitudes[self.table].points;
                if (self.row > 0 && points[self.row - 1].1 >= time)
                    || points.get(self.row + 1).is_some_and(|p| p.1 <= time)
                {
                    return Err("time must stay between adjacent points".into());
                }
            }
            (SolverField::DynamicEnd, ParsedSolverValue::Double(t))
                if t <= setup.solver.dynamic.as_ref().unwrap().start_time =>
            {
                return Err("end must follow start".into());
            }
            _ => {}
        }
        Ok(value)
    }

    fn apply(
        &mut self,
        setup: &mut ResMut<fem_core::AnalysisSetup>,
        field: SolverField,
        value: ParsedSolverValue,
    ) {
        match (field, value) {
            (SolverField::FloadIndex, ParsedSolverValue::Integer(n)) => {
                self.load_index = n as usize - 1
            }
            (SolverField::FloadAmplitude, ParsedSolverValue::Double(v)) => {
                setup.solver.frequency.as_mut().unwrap().loads[self.load_index].amplitude = v
            }
            (SolverField::HeatRowIndex, ParsedSolverValue::Integer(n)) => {
                self.interval = n as usize - 1
            }
            (SolverField::HeatRowEntry, ParsedSolverValue::HeatRow(entry)) => {
                let rows = &mut setup.solver.heat.rows;
                update_heat_row(rows, self.interval, entry);
                self.interval = self.interval.min(rows.len() - 1);
            }
            (SolverField::HeatIncrement, ParsedSolverValue::Double(v)) => {
                setup.solver.heat.rows[self.interval].increment = v
            }
            (SolverField::HeatDuration, ParsedSolverValue::OptionalDouble(v)) => {
                setup.solver.heat.rows[self.interval].duration = v
            }
            (SolverField::TimeSetIndex, ParsedSolverValue::Integer(n)) => {
                self.time_set = n as usize - 1
            }
            (SolverField::TimeSetEntry, ParsedSolverValue::TimeSet(entry)) => {
                let solver = &mut setup.solver;
                if let (Some(old), Some(new), Some(active)) = (
                    solver.heat_timepoints.get(self.time_set),
                    &entry,
                    &mut solver.heat.timepoints,
                ) && active.eq_ignore_ascii_case(&old.name)
                {
                    active.clone_from(&new.name);
                }
                update_heat_row(&mut solver.heat_timepoints, self.time_set, entry);
            }
            (SolverField::HeatTimeName, ParsedSolverValue::TimeName(name)) => {
                setup.solver.heat.timepoints = name
            }
            (SolverField::ReadResult, ParsedSolverValue::Integer(n)) => {
                setup.solver.temperature_result.as_mut().unwrap().last = n;
            }
            (SolverField::ReadStart, ParsedSolverValue::OptionalInteger(n)) => {
                setup.solver.temperature_result.as_mut().unwrap().start = n;
            }
            (SolverField::ReadInterval, ParsedSolverValue::OptionalInteger(n)) => {
                setup.solver.temperature_result.as_mut().unwrap().interval = n;
            }
            (SolverField::ReadType, ParsedSolverValue::ReadMode(mode)) => {
                setup.solver.temperature_result.as_mut().unwrap().mode = mode;
            }
            (SolverField::RestartFrequency, ParsedSolverValue::RestartFrequency(value)) => {
                setup.solver.restart = value.map(|frequency| fem_core::RestartControl {
                    frequency: Some(frequency),
                    version: setup.solver.restart.and_then(|r| r.version),
                });
                if value.is_some_and(|n| n != 0) && setup.frontistr_control.restart_files.is_empty() {
                    setup.frontistr_control.restart_files.push(fem_core::RestartFile {
                        name: "restart".into(), io: fem_core::RestartIo::InOut, header: "restart".into(),
                    });
                }
            }
            (SolverField::RestartVersion, ParsedSolverValue::RestartVersion(value)) => {
                setup.solver.restart.get_or_insert_default().version = value;
            }
            (SolverField::RestartDirectory, ParsedSolverValue::RestartDirectory(value)) => {
                setup.frontistr_control.restart_directory = value;
            }
            (SolverField::DatSubdir, ParsedSolverValue::Subdir(value)) => {
                setup.frontistr_control.subdirectories = value;
            }
            (SolverField::DatRestart, ParsedSolverValue::Restarts(files)) => {
                setup.frontistr_control.restart_files = files;
            }
            (SolverField::HeatResultFile, ParsedSolverValue::HeatFile(path)) => {
                setup.solver.temperature_result = path.as_ref()
                    .map(|_| setup.solver.temperature_result.unwrap_or_default());
                setup.frontistr_control.temperature_file = path;
            }
            (SolverField::AppliedIndex, ParsedSolverValue::Integer(n)) => self.applied = n as usize - 1,
            (SolverField::AppliedEntry, ParsedSolverValue::Initial(entry)) => {
                let rows = &mut setup.solver.applied_temperatures;
                update_heat_row(rows, self.applied, entry);
                self.applied = self.applied.min(rows.len());
            }
            (SolverField::ExpansionMaterial, ParsedSolverValue::Integer(n)) => {
                self.expansion_material = n as usize - 1;
            }
            (SolverField::ExpansionValue, ParsedSolverValue::OptionalDouble(value)) => {
                let mat = &mut setup.materials[self.expansion_material];
                mat.expansion = value;
                mat.expansion_in_mesh &= value.is_some();
            }
            (SolverField::InitialIndex, ParsedSolverValue::Integer(n)) => {
                self.initial = n as usize - 1
            }
            (SolverField::InitialEntry, ParsedSolverValue::Initial(entry)) => {
                update_heat_row(&mut setup.solver.initial_temperatures, self.initial, entry)
            }
            (SolverField::ExchangeIndex, ParsedSolverValue::Integer(n)) => {
                self.exchange = n as usize - 1
            }
            (SolverField::ExchangeEntry, ParsedSolverValue::Exchange(entry)) => {
                update_heat_row(&mut setup.solver.heat_exchanges, self.exchange, entry)
            }
            (SolverField::FluxIndex, ParsedSolverValue::Integer(n)) => self.flux = n as usize - 1,
            (SolverField::FluxEntry, ParsedSolverValue::Flux(entry)) => {
                update_heat_row(&mut setup.solver.heat_fluxes, self.flux, entry)
            }
            (SolverField::NewHeatAmp, ParsedSolverValue::NewAmp(table)) => {
                self.table = setup.amplitudes.len();
                self.row = 0;
                setup.amplitudes.push(table);
            }
            (SolverField::FixedEntry, ParsedSolverValue::Fixed(entry)) => {
                let rows = &mut setup.solver.fixed_temperatures;
                if let Some(old) = rows.get(self.fixed)
                    && entry.as_ref().map_or(old.starts_card, |new| new.amplitude != old.amplitude)
                    && let Some(next) = rows.get_mut(self.fixed + 1)
                {
                    next.starts_card = true;
                }
                update_heat_row(rows, self.fixed, entry);
                self.fixed = self.fixed.min(rows.len().saturating_sub(1));
            }
            (SolverField::FixedGroup, ParsedSolverValue::Integer(n)) => self.fixed = n as usize - 1,
            (SolverField::FixedValue, ParsedSolverValue::Double(v)) => {
                setup.solver.fixed_temperatures[self.fixed].temperature = v
            }
            (SolverField::HeatTable, ParsedSolverValue::Integer(n)) => {
                self.heat_table = n as usize - 1;
                self.heat_point = 0;
            }
            (SolverField::HeatPoint, ParsedSolverValue::Integer(n)) => {
                self.heat_point = n as usize - 1
            }
            (
                SolverField::HeatTemperature | SolverField::HeatValue,
                ParsedSolverValue::Double(v),
            ) => {
                let point = &mut setup.materials[self.heat_table / 3]
                    .thermal
                    .as_mut()
                    .unwrap()
                    .tables[self.heat_table % 3][self.heat_point];
                if field == SolverField::HeatTemperature {
                    point.1 = v;
                } else {
                    point.0 = v;
                }
            }
            (SolverField::DynamicUtable, ParsedSolverValue::OptionalInteger(n)) => {
                setup.output.utable_frequency = n
            }
            (SolverField::DynamicLog, ParsedSolverValue::OptionalInteger(n)) => {
                setup.output.log_frequency = n
            }
            (SolverField::TableNumber, ParsedSolverValue::Integer(n)) => {
                self.table = n as usize - 1;
                self.row = 0;
            }
            (SolverField::TableRow, ParsedSolverValue::Integer(n)) => self.row = n as usize - 1,
            (SolverField::TableTime | SolverField::TableValue, ParsedSolverValue::Double(v)) => {
                let point = &mut std::sync::Arc::make_mut(&mut setup.amplitudes[self.table].points)
                    [self.row];
                if field == SolverField::TableTime {
                    point.1 = v;
                } else {
                    point.0 = v;
                }
            }
            (_, value) => apply_solver_value(&mut setup.solver, field, value),
        }
        let amplitude = match field {
            SolverField::FixedGroup | SolverField::FixedEntry => setup.solver.fixed_temperatures
                .get(self.fixed).and_then(|bc| bc.amplitude.as_deref()),
            SolverField::FluxIndex | SolverField::FluxEntry => setup.solver.heat_fluxes
                .get(self.flux).and_then(|flux| flux.amplitude.as_deref()),
            _ => None,
        };
        if let Some(name) = amplitude
            && let Some(index) = setup.amplitudes.iter()
                .position(|table| table.name.eq_ignore_ascii_case(name))
            && index != self.table
        {
            self.table = index;
            self.row = 0;
        }
    }
}

fn solver_value_text(settings: &SolverSettings, field: SolverField) -> String {
    match field {
        SolverField::Substeps => settings.substeps.to_string(),
        SolverField::StepIncrement => format_optional_real(
            settings
                .nonlinear_steps
                .first()
                .and_then(|s| s.time)
                .map(|t| t.increment),
        ),
        SolverField::StepDuration => format_optional_real(
            settings
                .nonlinear_steps
                .first()
                .and_then(|s| s.time)
                .map(|t| t.duration),
        ),
        SolverField::ContactAugmentationIterations => {
            format_optional_count(settings.contact_augmentation_iterations)
        }
        SolverField::MaxIterations => format_optional_count(settings.max_iterations),
        SolverField::ConvergenceTolerance => format_optional_real(settings.convergence_tol),
        SolverField::PreconditionerIterations => format_optional_count(settings.preconditioner_iterations),
        SolverField::GmresSubspaces => format_optional_count(settings.gmres_subspaces),
        SolverField::OrderingColors => format_optional_count(settings.ordering_colors),
        SolverField::PreconditionerReuse => format_optional_count(settings.preconditioner_reuse),
        SolverField::DiagonalScale => format_optional_real(settings.diagonal_scale),
        SolverField::SsorRelaxation => format_optional_real(settings.ssor_relaxation),
        SolverField::PreconditionerLogLevel => format_optional_count(settings.preconditioner_log_level),
        SolverField::ConditionEstimatePeriod => format_optional_count(settings.condition_estimate_period),
        SolverField::ResidualRecomputePeriod => format_optional_count(settings.residual_recompute_period),
        SolverField::OptionInteger(kind, index, _) => format_optional_count(settings.options(kind).integers[index]),
        SolverField::OptionReal(kind, index, _) => format_optional_real(settings.options(kind).reals[index]),
        SolverField::NonlinearMaxIterations => settings.nonlinear_max_iterations.to_string(),
        SolverField::NonlinearConvergenceTolerance => match settings.nonlinear_steps.as_slice() {
            [step] if step.convergence.is_some() => format_optional_real(step.convergence),
            _ => format!("{:.8e}", settings.nonlinear_convergence_tol),
        },
        SolverField::FreqStart => settings
            .frequency
            .as_ref()
            .map(|f| f.start_hz.to_string())
            .unwrap_or_default(),
        SolverField::FreqEnd => settings
            .frequency
            .as_ref()
            .map(|f| f.end_hz.to_string())
            .unwrap_or_default(),
        SolverField::FreqCount => settings
            .frequency
            .as_ref()
            .map(|f| f.samples.to_string())
            .unwrap_or_default(),
        SolverField::Excitation => settings
            .frequency
            .as_ref()
            .map(|f| f.excitation_hz.to_string())
            .unwrap_or_default(),
        SolverField::ModeFirst => settings
            .frequency
            .as_ref()
            .map(|f| f.first_mode.to_string())
            .unwrap_or_default(),
        SolverField::ModeLast => settings
            .frequency
            .as_ref()
            .map(|f| f.last_mode.to_string())
            .unwrap_or_default(),
        SolverField::RayleighMass => settings
            .frequency
            .as_ref()
            .map(|f| f.alpha.to_string())
            .unwrap_or_default(),
        SolverField::RayleighStiffness => settings
            .frequency
            .as_ref()
            .map(|f| f.beta.to_string())
            .unwrap_or_default(),
        SolverField::FloadIndex | SolverField::FloadAmplitude => unreachable!("project field"),
        SolverField::EigenModes => settings.eigen.mode_count.to_string(),
        SolverField::EigenMaxIterations => settings.eigen.max_iterations.to_string(),
        SolverField::EigenTolerance => format!("{:.16e}", settings.eigen.tolerance),
        SolverField::EigenShift => format!("{:.16e}", settings.eigen.shift),
        SolverField::HeatRowIndex
        | SolverField::HeatRowEntry
        | SolverField::TimeSetIndex
        | SolverField::TimeSetEntry
        | SolverField::HeatTimeName
        | SolverField::HeatIncrement
        | SolverField::HeatDuration => unreachable!("project field"),
        SolverField::HeatBeta => format_optional_real(settings.heat.beta),
        SolverField::ReferenceTemp => format_optional_real(settings.reference_temperature),
        SolverField::ReadResult | SolverField::ReadStart | SolverField::ReadInterval | SolverField::ReadType
        | SolverField::RestartFrequency | SolverField::RestartVersion | SolverField::RestartDirectory
        | SolverField::DatSubdir | SolverField::DatRestart
        | SolverField::HeatResultFile | SolverField::AppliedIndex | SolverField::AppliedEntry
        | SolverField::ExpansionMaterial | SolverField::ExpansionValue
        | SolverField::InitialIndex
        | SolverField::InitialEntry
        | SolverField::ExchangeIndex
        | SolverField::ExchangeEntry
        | SolverField::FluxIndex
        | SolverField::FluxEntry
        | SolverField::FixedEntry
        | SolverField::NewHeatAmp
        | SolverField::FixedGroup
        | SolverField::FixedValue
        | SolverField::HeatTable
        | SolverField::HeatPoint
        | SolverField::HeatTemperature
        | SolverField::HeatValue
        | SolverField::DynamicUtable
        | SolverField::DynamicLog
        | SolverField::TableNumber
        | SolverField::TableRow
        | SolverField::TableValue
        | SolverField::TableTime => unreachable!("project field"),
        SolverField::InitialVelocity => {
            format_optional_real(settings.initial_velocity.as_ref().map(|v| v.value))
        }
        SolverField::DynamicMaxIterations => format_optional_count(
            settings
                .dynamic_step
                .as_ref()
                .and_then(|s| s.max_iterations),
        ),
        SolverField::DynamicTolerance => {
            format_optional_real(settings.dynamic_step.as_ref().and_then(|s| s.convergence))
        }
        SolverField::DynamicStepCount => {
            format_optional_count(settings.dynamic_step.as_ref().and_then(|s| s.substeps))
        }
        SolverField::DynamicStepIncrement => {
            format_optional_real(settings.dynamic_step.as_ref().map(|s| s.increment))
        }
        SolverField::DynamicStepDuration => {
            format_optional_real(settings.dynamic_step.as_ref().map(|s| s.duration))
        }
        SolverField::DynamicEnd => {
            format_optional_real(settings.dynamic.as_ref().map(|d| d.end_time))
        }
        SolverField::DynamicSubsteps => {
            format_optional_count(settings.dynamic.as_ref().map(|d| d.fallback_substeps))
        }
        SolverField::DynamicIncrement => {
            format_optional_real(settings.dynamic.as_ref().map(|d| d.fallback_increment))
        }
        SolverField::NewmarkGamma => {
            format_optional_real(settings.dynamic.as_ref().map(|d| d.gamma))
        }
        SolverField::NewmarkBeta => format_optional_real(settings.dynamic.as_ref().map(|d| d.beta)),
    }
}

fn dynamic_step_summary(step: &DynamicStep) -> String {
    let substeps = format_optional_count(step.substeps);
    let iterations = format_optional_count(step.max_iterations);
    let convergence = format_optional_real(step.convergence);
    let default = |value: String| {
        if value.is_empty() {
            "solver default".to_owned()
        } else {
            value
        }
    };
    let boundary = step
        .groups
        .iter()
        .filter_map(|group| match group {
            StepGroup::Boundary(id) => Some(id.to_string()),
            StepGroup::Load(_) | StepGroup::Contact(_) => None,
        })
        .collect::<Vec<_>>();
    let load = step
        .groups
        .iter()
        .filter_map(|group| match group {
            StepGroup::Boundary(_) | StepGroup::Contact(_) => None,
            StepGroup::Load(id) => Some(id.to_string()),
        })
        .collect::<Vec<_>>();
    let contacts = step
        .groups
        .iter()
        .filter_map(|group| match group {
            StepGroup::Contact(id) => Some(id.to_string()),
            _ => None,
        })
        .collect::<Vec<_>>();
    let group_list = |ids: Vec<String>| {
        if ids.is_empty() {
            "none listed".to_owned()
        } else {
            ids.join(", ")
        }
    };
    format!(
        "IMPORTED !STEP | fixed increment\nDTIME {:e} | ETIME {:e}\nSUBSTEPS {} | MAXITER {}\nCONVERG {}\nBOUNDARY groups: {}\nLOAD groups: {}{}",
        step.increment,
        step.duration,
        default(substeps),
        default(iterations),
        default(convergence),
        group_list(boundary),
        group_list(load),
        if contacts.is_empty() {
            String::new()
        } else {
            format!("\nCONTACT groups: {}", contacts.join(", "))
        },
    )
}

fn nonlinear_steps_summary(steps: &[NonlinearStep]) -> String {
    use std::fmt::Write as _;
    let mut text = format!("IMPORTED !STEP | {} fixed-increment step(s)", steps.len());
    for (index, step) in steps.iter().enumerate() {
        let groups = step
            .groups
            .iter()
            .map(|group| match group {
                StepGroup::Boundary(id) => format!("BOUNDARY {id}"),
                StepGroup::Load(id) => format!("LOAD {id}"),
                StepGroup::Contact(id) => format!("CONTACT {id}"),
            })
            .collect::<Vec<_>>();
        let count = |n: Option<u32>| n.map_or_else(|| "default".into(), |v| v.to_string());
        let convergence = step
            .convergence
            .map_or_else(|| "default".into(), |v| format!("{v:e}"));
        let _ = write!(text, "\nStep {}", index + 1);
        if step.visco {
            text.push_str(" | TYPE=VISCO");
        }
        if steps.len() > 1 {
            let _ = write!(
                text,
                " | SUBSTEPS {} | MAXITER {} | CONVERG {}",
                count(step.substeps),
                count(step.max_iterations),
                convergence
            );
        }
        if let Some(time) = step.time {
            let _ = write!(
                text,
                "\nDTIME {:e} | ETIME {:e}",
                time.increment, time.duration
            );
        }
        if groups.is_empty() {
            text.push_str("\nNo explicit group rows");
        } else {
            let _ = write!(text, "\n{}", groups.join(" | "));
        }
    }
    text
}

fn format_optional_count(value: Option<impl ToString>) -> String {
    value.map(|count| count.to_string()).unwrap_or_default()
}

fn format_optional_real(value: Option<f64>) -> String {
    value.map(|number| format!("{number:e}")).unwrap_or_default()
}

fn update_heat_row<T>(rows: &mut Vec<T>, index: usize, entry: Option<T>) {
    match entry {
        Some(row) if index == rows.len() => rows.push(row),
        Some(row) => rows[index] = row,
        None => {
            rows.remove(index);
        }
    }
}

fn heat_interval_text(row: &fem_core::HeatInterval) -> String {
    [
        row.increment.to_string(),
        format_optional_real(row.duration),
        format_optional_real(row.minimum_increment),
        format_optional_real(row.max_temperature_change),
        format_optional_count(row.iterations),
        format_optional_real(row.tolerance),
    ]
    .join(",")
    .trim_end_matches(',')
    .to_owned()
}

fn time_set_text(table: &fem_core::TimePoints) -> String {
    let basis = match table.basis {
        Some(fem_core::TimeBasis::Step) => "STEP",
        Some(fem_core::TimeBasis::Total) => "TOTAL",
        None => "",
    };
    let data = match &table.schedule {
        fem_core::TimeSchedule::Explicit(times) => format!(
            "LIST, {}",
            times
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        fem_core::TimeSchedule::Generate {
            start,
            end,
            interval,
        } => format!("GENERATE, {start}, {end}, {interval}"),
    };
    format!("{}, {basis}, {data}", table.name)
}

fn fixed_text(row: &fem_core::FixedTemperature) -> String {
    let mut text = format!("{}, {:e}", row.node_group, row.temperature);
    if let Some(amp) = &row.amplitude {
        text.push_str(&format!(", {amp}"));
    }
    text
}

fn parse_new_heat_amp(text: &str) -> Result<fem_core::Amplitude, String> {
    let cols: Vec<_> = text.split(',').map(str::trim).collect();
    let [name, mode, data @ ..] = cols.as_slice() else {
        return Err("enter name, RELATIVE/ABSOLUTE, value, time, ...".into());
    };
    let absolute = match mode.to_ascii_uppercase().as_str() {
        "RELATIVE" => false,
        "ABSOLUTE" => true,
        _ => return Err("use RELATIVE or ABSOLUTE".into()),
    };
    let mut points = Vec::new();
    for pair in data.chunks(2) {
        let [value, time] = pair else { return Err("enter value, time pairs".into()); };
        points.push((value.parse().map_err(|_| "invalid amplitude")?,
                     time.parse().map_err(|_| "invalid time")?));
    }
    let table = fem_core::Amplitude {
        name: (*name).into(),
        source: fem_core::AmplitudeSource::Cnt,
        absolute,
        points: points.into(),
    };
    table.validate()?;
    Ok(table)
}

fn initial_text(row: &fem_core::InitialTemperature) -> String {
    format!("{}, {:e}", row.node_group, row.temperature)
}

fn exchange_text(row: &fem_core::HeatExchange) -> String {
    let prefix = row.kind.prefix();
    let kind = row
        .face
        .map_or_else(|| format!("S{prefix}"), |n| format!("{prefix}{n}"));
    let mut text = format!(
        "{kind}, {}, {:e}, {:e}",
        row.target, row.coefficient, row.ambient
    );
    if row.coefficient_amp.is_some() || row.ambient_amp.is_some() {
        text.push_str(&format!(
            ", {}",
            row.coefficient_amp.as_deref().unwrap_or_default()
        ));
    }
    if let Some(a) = &row.ambient_amp {
        text.push_str(&format!(", {a}"));
    }
    text
}

fn parse_exchange(text: &str) -> Result<fem_core::HeatExchange, String> {
    let cols: Vec<_> = text.split(',').map(str::trim).collect();
    if !(4..=6).contains(&cols.len()) {
        return Err("enter Fn/SF/Rn/SR, target, coefficient, ambient[, AMP1, AMP2]".into());
    }
    use fem_core::HeatExchangeKind::{Film, Radiation};
    let (kind, face) = match cols[0].to_ascii_uppercase().as_bytes() {
        b"SF" => (Film, None),
        b"SR" => (Radiation, None),
        [b'F', n @ b'0'..=b'6'] => (Film, Some(n - b'0')),
        [b'R', n @ b'0'..=b'6'] => (Radiation, Some(n - b'0')),
        _ => return Err("expected F0-F6, SF, R0-R6 or SR".into()),
    };
    let amp = |i: usize| cols.get(i).filter(|s| !s.is_empty()).map(|s| s.to_string());
    let row = fem_core::HeatExchange {
        kind,
        face,
        target: cols[1].into(),
        coefficient: cols[2].parse().map_err(|_| "invalid coefficient")?,
        ambient: cols[3].parse().map_err(|_| "invalid ambient temperature")?,
        coefficient_amp: amp(4),
        ambient_amp: amp(5),
    };
    row.valid()
        .then_some(row)
        .ok_or_else(|| "check target, nonnegative coefficient, temperature and amplitudes".into())
}

fn flux_text(flux: &fem_core::HeatFlux) -> String {
    use fem_core::HeatFluxKind::*;
    let kind = match flux.kind {
        Node => "N".into(),
        Surface => "SF".into(),
        Body => "BF".into(),
        Face(n) => format!("S{n}"),
    };
    let mut text = format!("{kind}, {}, {:e}", flux.target, flux.value);
    if let Some(a) = &flux.amplitude {
        text.push_str(&format!(", {a}"));
    }
    text
}

fn parse_flux(text: &str) -> Result<fem_core::HeatFlux, String> {
    use fem_core::HeatFluxKind::*;
    let cols: Vec<_> = text.split(',').map(str::trim).collect();
    if !(3..=4).contains(&cols.len()) {
        return Err("enter N/BF/S1/SF, target, value[, AMP]".into());
    }
    let kind = match cols[0].to_ascii_uppercase().as_bytes() {
        b"N" => Node,
        b"SF" => Surface,
        b"BF" => Body,
        [b'S', n @ b'0'..=b'6'] => Face(n - b'0'),
        _ => return Err("expected N, BF, S0-S6 or SF".into()),
    };
    let flux = fem_core::HeatFlux {
        kind,
        target: cols[1].into(),
        value: cols[2].parse().map_err(|_| "invalid flux")?,
        amplitude: cols.get(3).map(|s| s.to_string()),
    };
    flux.valid()
        .then_some(flux)
        .ok_or_else(|| "invalid target, value or amplitude".into())
}

fn parse_solver_value(field: SolverField, text: &str) -> Result<ParsedSolverValue, String> {
    let text = text.trim();
    let optional = field.optional();
    if field.signed_integer() {
        let value = if text.is_empty() {
            None
        } else {
            Some(text.parse::<i32>().map_err(|_| "enter a signed 32-bit integer")?)
        };
        return Ok(ParsedSolverValue::OptionalSignedInteger(value));
    }
    if field.integer() {
        if optional && text.is_empty() {
            return Ok(ParsedSolverValue::OptionalInteger(None));
        }
        let minimum = u32::from(!matches!(field, SolverField::ReadStart | SolverField::PreconditionerReuse
            | SolverField::PreconditionerLogLevel | SolverField::ConditionEstimatePeriod));
        let value = text.parse::<u32>().ok()
            .filter(|value| (minimum..=i32::MAX as u32).contains(value))
            .ok_or_else(|| format!("enter a whole number from {minimum} to {}", i32::MAX))?;
        return Ok(if optional {
            ParsedSolverValue::OptionalInteger(Some(value))
        } else {
            ParsedSolverValue::Integer(value)
        });
    }

    if optional && text.is_empty() {
        return Ok(ParsedSolverValue::OptionalDouble(None));
    }
    let value = text.parse::<f64>().ok().filter(|value| value.is_finite())
        .ok_or("enter a finite number")?;
    if field == SolverField::NonlinearConvergenceTolerance
        && (!(value as f32).is_finite() || value as f32 <= 0.0)
    {
        return Err("enter a finite positive tolerance in the supported range".into());
    }
    if matches!(
        field,
        SolverField::EigenTolerance
            | SolverField::ConvergenceTolerance
            | SolverField::DynamicTolerance
    ) && value <= 0.0
    {
        return Err("tolerance must be finite and positive".into());
    }
    if matches!(
        field,
        SolverField::DynamicIncrement
            | SolverField::DynamicStepIncrement
            | SolverField::DynamicStepDuration
            | SolverField::NewmarkBeta
            | SolverField::StepIncrement
            | SolverField::StepDuration
    ) && value <= 0.0
    {
        return Err("enter a finite positive number".into());
    }
    Ok(if optional {
        ParsedSolverValue::OptionalDouble(Some(value))
    } else {
        ParsedSolverValue::Double(value)
    })
}

fn apply_solver_value(
    settings: &mut SolverSettings,
    field: SolverField,
    value: ParsedSolverValue,
) {
    match (field, value) {
        (
            SolverField::StepIncrement | SolverField::StepDuration,
            ParsedSolverValue::Double(value),
        ) => {
            if let [step] = settings.nonlinear_steps.as_mut_slice()
                && let Some(time) = &mut step.time
            {
                if field == SolverField::StepIncrement {
                    time.increment = value;
                } else {
                    time.duration = value;
                }
            }
        }
        (SolverField::Substeps, ParsedSolverValue::Integer(value)) => {
            settings.substeps = value;
            if let [step] = settings.nonlinear_steps.as_mut_slice() {
                step.substeps = Some(value);
            }
        }
        (SolverField::ContactAugmentationIterations, ParsedSolverValue::OptionalInteger(value)) => {
            settings.contact_augmentation_iterations = value;
        }
        (SolverField::MaxIterations, ParsedSolverValue::OptionalInteger(value)) => {
            settings.max_iterations = value;
        }
        (SolverField::ConvergenceTolerance, ParsedSolverValue::OptionalDouble(value)) => {
            settings.convergence_tol = value;
        }
        (SolverField::PreconditionerIterations, ParsedSolverValue::OptionalInteger(value)) => {
            settings.preconditioner_iterations = value;
        }
        (SolverField::GmresSubspaces, ParsedSolverValue::OptionalInteger(value)) => {
            settings.gmres_subspaces = value;
        }
        (SolverField::OrderingColors, ParsedSolverValue::OptionalInteger(value)) => {
            settings.ordering_colors = value;
        }
        (SolverField::PreconditionerReuse, ParsedSolverValue::OptionalInteger(value)) => {
            settings.preconditioner_reuse = value;
        }
        (SolverField::DiagonalScale, ParsedSolverValue::OptionalDouble(value)) => {
            settings.diagonal_scale = value;
        }
        (SolverField::SsorRelaxation, ParsedSolverValue::OptionalDouble(value)) => {
            settings.ssor_relaxation = value;
        }
        (SolverField::PreconditionerLogLevel, ParsedSolverValue::OptionalInteger(value)) => {
            settings.preconditioner_log_level = value;
        }
        (SolverField::ConditionEstimatePeriod, ParsedSolverValue::OptionalInteger(value)) => {
            settings.condition_estimate_period = value;
        }
        (SolverField::ResidualRecomputePeriod, ParsedSolverValue::OptionalSignedInteger(value)) => {
            settings.residual_recompute_period = value;
        }
        (SolverField::OptionInteger(kind, index, _), ParsedSolverValue::OptionalSignedInteger(value)) => {
            settings.options_mut(kind).integers[index] = value;
        }
        (SolverField::OptionReal(kind, index, _), ParsedSolverValue::OptionalDouble(value)) => {
            settings.options_mut(kind).reals[index] = value;
        }
        (SolverField::NonlinearMaxIterations, ParsedSolverValue::Integer(value)) => {
            settings.nonlinear_max_iterations = value;
            if let [step] = settings.nonlinear_steps.as_mut_slice() {
                step.max_iterations = Some(value);
            }
        }
        (SolverField::NonlinearConvergenceTolerance, ParsedSolverValue::Double(value)) => {
            settings.nonlinear_convergence_tol = value as f32;
            if let [step] = settings.nonlinear_steps.as_mut_slice() {
                step.convergence = Some(value);
            }
        }
        (SolverField::FreqStart, ParsedSolverValue::Double(v)) => {
            settings.frequency.as_mut().unwrap().start_hz = v
        }
        (SolverField::FreqEnd, ParsedSolverValue::Double(v)) => {
            settings.frequency.as_mut().unwrap().end_hz = v
        }
        (SolverField::FreqCount, ParsedSolverValue::Integer(v)) => {
            settings.frequency.as_mut().unwrap().samples = v
        }
        (SolverField::Excitation, ParsedSolverValue::Double(v)) => {
            settings.frequency.as_mut().unwrap().excitation_hz = v
        }
        (SolverField::ModeFirst, ParsedSolverValue::Integer(v)) => {
            settings.frequency.as_mut().unwrap().first_mode = v
        }
        (SolverField::ModeLast, ParsedSolverValue::Integer(v)) => {
            settings.frequency.as_mut().unwrap().last_mode = v
        }
        (SolverField::RayleighMass, ParsedSolverValue::Double(v)) => {
            settings.frequency.as_mut().unwrap().alpha = v
        }
        (SolverField::RayleighStiffness, ParsedSolverValue::Double(v)) => {
            settings.frequency.as_mut().unwrap().beta = v
        }
        (SolverField::EigenModes, ParsedSolverValue::Integer(value)) => {
            settings.eigen.mode_count = value
        }
        (SolverField::EigenMaxIterations, ParsedSolverValue::Integer(value)) => {
            settings.eigen.max_iterations = value
        }
        (SolverField::EigenTolerance, ParsedSolverValue::Double(value)) => {
            settings.eigen.tolerance = value
        }
        (SolverField::ReferenceTemp, ParsedSolverValue::OptionalDouble(v)) => settings.reference_temperature = v,
        (SolverField::HeatBeta, ParsedSolverValue::OptionalDouble(v)) => settings.heat.beta = v,
        (SolverField::EigenShift, ParsedSolverValue::Double(value)) => settings.eigen.shift = value,
        (SolverField::InitialVelocity, ParsedSolverValue::Double(v)) => {
            settings.initial_velocity.as_mut().unwrap().value = v
        }
        (SolverField::DynamicMaxIterations, ParsedSolverValue::OptionalInteger(n)) => {
            settings.dynamic_step.as_mut().unwrap().max_iterations = n
        }
        (SolverField::DynamicTolerance, ParsedSolverValue::OptionalDouble(v)) => {
            settings.dynamic_step.as_mut().unwrap().convergence = v
        }
        (SolverField::DynamicStepCount, ParsedSolverValue::OptionalInteger(n)) => {
            settings.dynamic_step.as_mut().unwrap().substeps = n
        }
        (SolverField::DynamicStepIncrement, ParsedSolverValue::Double(v)) => {
            settings.dynamic_step.as_mut().unwrap().increment = v
        }
        (SolverField::DynamicStepDuration, ParsedSolverValue::Double(v)) => {
            settings.dynamic_step.as_mut().unwrap().duration = v
        }
        (SolverField::DynamicEnd, ParsedSolverValue::Double(v)) => {
            settings.dynamic.as_mut().unwrap().end_time = v
        }
        (SolverField::DynamicSubsteps, ParsedSolverValue::Integer(value)) => {
            settings.dynamic.as_mut().unwrap().fallback_substeps = value;
        }
        (SolverField::DynamicIncrement, ParsedSolverValue::Double(value)) => {
            settings.dynamic.as_mut().unwrap().fallback_increment = value;
        }
        (SolverField::NewmarkGamma, ParsedSolverValue::Double(value)) => {
            settings.dynamic.as_mut().unwrap().gamma = value;
        }
        (SolverField::NewmarkBeta, ParsedSolverValue::Double(value)) => {
            settings.dynamic.as_mut().unwrap().beta = value;
        }
        _ => unreachable!("parsed solver value must match its field"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{asset::AssetPlugin, scene::ScenePlugin};

    #[test]
    fn visco_step_edits_time_without_inventing_a_substep_count() {
        let mut settings = SolverSettings::default();
        settings.analysis_type = AnalysisType::NlStatic;
        settings.nonlinear_steps.push(NonlinearStep {
            visco: true,
            time: Some(fem_core::NonlinearStepTime {
                increment: 0.2,
                duration: 2.0,
            }),
            substeps: None,
            max_iterations: None,
            convergence: None,
            groups: Vec::new(),
        });
        assert!(!SolverField::Substeps.active(&settings));
        for (field, text) in [
            (SolverField::StepIncrement, "0.125"),
            (SolverField::StepDuration, "3"),
        ] {
            assert!(field.active(&settings));
            assert!(parse_solver_value(field, "0").is_err());
            apply_solver_value(
                &mut settings,
                field,
                parse_solver_value(field, text).unwrap(),
            );
        }
        let step = &settings.nonlinear_steps[0];
        assert_eq!(step.time.unwrap().increment, 0.125);
        assert_eq!(step.time.unwrap().duration, 3.0);
        assert!(step.visco && step.substeps.is_none());
        assert!(nonlinear_steps_summary(&settings.nonlinear_steps).contains("TYPE=VISCO"));
    }

    #[test]
    fn solver_value_parser_enforces_integer_and_positive_domains() {
        assert_eq!(
            parse_solver_value(SolverField::Substeps, "12"),
            Ok(ParsedSolverValue::Integer(12))
        );
        assert!(parse_solver_value(SolverField::Substeps, "1.5").is_err());
        assert!(parse_solver_value(SolverField::MaxIterations, "0").is_err());
        assert_eq!(
            parse_solver_value(SolverField::ConvergenceTolerance, "1e-8"),
            Ok(ParsedSolverValue::OptionalDouble(Some(1.0e-8)))
        );
        assert!(parse_solver_value(SolverField::ConvergenceTolerance, "-1e-8").is_err());
    }

    #[test]
    fn gmres_field_edits_the_optional_subspace_count() {
        use fem_core::LinearSolverMethod::{Cg, Gmres};

        let field = SolverField::GmresSubspaces;
        let mut settings = fem_core::SolverSettings::default();
        settings.ordering_colors = Some(100);
        assert!(!field.active(&settings));
        settings.solver_method = Gmres;
        assert!(field.active(&settings));
        assert!(parse_solver_value(field, "0").is_err());
        apply_solver_value(&mut settings, field, parse_solver_value(field, "40").unwrap());
        settings.solver_method = Cg;
        assert!(!field.active(&settings));
        settings.solver_method = Gmres;
        assert_eq!(solver_value_text(&settings, field), "40");
        apply_solver_value(&mut settings, field, parse_solver_value(field, "").unwrap());
        assert_eq!(solver_value_text(&settings, field), "");
        assert_eq!(settings.ordering_colors, Some(100));
    }

    #[test]
    fn solve_numeric_options_commit_and_round_trip_through_cnt() {
        let mut setup = fem_core::AnalysisSetup::default();
        setup.solver.analysis_type = AnalysisType::NlStatic;
        setup.solver.solver_method = LinearSolverMethod::Gmres;
        let mut app = App::new();
        app.add_plugins((
            TaskPoolPlugin::default(),
            AssetPlugin::default(),
            ScenePlugin,
        ));
        app.insert_resource(setup)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputFocus>()
            .init_resource::<UiKeyboardState>()
            .init_resource::<SolverEditorState>()
            .add_systems(Startup, |mut commands: Commands| {
                commands
                    .spawn(Node::default())
                    .with_children(spawn_solver_exact_editor);
            })
            .add_systems(Update, solver_numeric_input_system);
        app.update();

        let diagonal_scale = 1.2345678901234567_f64;
        for (field, typed) in [
            (SolverField::MaxIterations, ""),
            (SolverField::ConvergenceTolerance, "1.2345678901234567e-25"),
            (SolverField::PreconditionerIterations, "2"),
            (SolverField::OrderingColors, "24"),
            (SolverField::PreconditionerReuse, "0"),
            (SolverField::ContactAugmentationIterations, "4"),
            (SolverField::SsorRelaxation, "1.125"),
            (SolverField::DiagonalScale, "1.2345678901234567"),
        ] {
            if field == SolverField::DiagonalScale {
                app.world_mut()
                    .resource_mut::<fem_core::AnalysisSetup>()
                    .solver
                    .preconditioner = 3;
            }
            let input = app
                .world_mut()
                .query::<(Entity, &SolverValueInput)>()
                .iter(app.world())
                .find(|(_, input)| input.0 == field)
                .unwrap()
                .0;
            let input_entity = app.world().entity(input);
            assert!(input_entity.contains::<TextInput>());
            assert!(input_entity.contains::<SelectAllOnFocus>());
            assert!(input_entity.contains::<UiInputCapture>());
            assert!(input_entity.contains::<EditableTextFilter>());
            app.world_mut()
                .get_mut::<EditableText>(input)
                .unwrap()
                .editor_mut()
                .set_text(typed);
            app.world_mut()
                .resource_mut::<InputFocus>()
                .set(input, bevy::input_focus::FocusCause::Navigated);
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(KeyCode::Enter);
            app.update();
            assert!(
                app.world().resource::<InputFocus>().get().is_none(),
                "{field:?}"
            );
        }

        let setup = app.world().resource::<fem_core::AnalysisSetup>();
        assert_eq!(setup.solver.max_iterations, None);
        assert_eq!(setup.solver.convergence_tol, Some(1.2345678901234567e-25));
        assert_eq!(setup.solver.preconditioner_iterations, Some(2));
        assert_eq!(setup.solver.ordering_colors, Some(24));
        assert_eq!(setup.solver.preconditioner_reuse, Some(0));
        assert_eq!(setup.solver.contact_augmentation_iterations, Some(4));
        assert_eq!(setup.solver.diagonal_scale, Some(diagonal_scale));
        assert_eq!(setup.solver.ssor_relaxation, Some(1.125));
        assert_eq!(setup.solver.gmres_subspaces, None);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("solver.cnt");
        let pair = fem_core::ContactPair::new(
            "CP1",
            fem_core::SurfaceSetRef::new(0, 0),
            fem_core::SurfaceSetRef::new(0, 1),
            fem_core::ContactType::SmallSliding,
        );
        hecmw::write_cnt_file_with_contacts(&path, setup, &[pair]).unwrap();
        let data = hecmw::load_cnt_file(&path, &fem_core::FemMesh::demo_hex8(), 0).unwrap();
        assert!(data.import_issues.is_empty(), "{:?}", data.import_issues);
        let mut reloaded = data.solver.unwrap();
        assert_eq!(reloaded.nonlinear_steps.len(), 1);
        reloaded.nonlinear_steps.clear();
        assert_eq!(&reloaded, &setup.solver);
    }

    #[test]
    fn parsed_values_update_only_the_requested_solver_setting() {
        let mut settings = fem_core::SolverSettings::default();
        apply_solver_value(
            &mut settings,
            SolverField::MaxIterations,
            ParsedSolverValue::OptionalInteger(Some(250)),
        );

        assert_eq!(settings.substeps, 1);
        assert_eq!(settings.max_iterations, Some(250));
        assert_eq!(settings.convergence_tol, Some(1.0e-6));
        assert_eq!(settings.nonlinear_max_iterations, 50);
        apply_solver_value(
            &mut settings,
            SolverField::NonlinearMaxIterations,
            ParsedSolverValue::Integer(37),
        );
        assert_eq!(settings.max_iterations, Some(250));
        assert_eq!(settings.nonlinear_max_iterations, 37);
    }

    #[test]
    fn tolerances_round_trip_without_display_rounding() {
        let mut settings = fem_core::SolverSettings::default();
        settings.nonlinear_steps.push(NonlinearStep {
            visco: false,
            time: None,
            substeps: None,
            max_iterations: None,
            convergence: None,
            groups: Vec::new(),
        });
        for (field, value) in [
            (
                SolverField::ConvergenceTolerance,
                ParsedSolverValue::OptionalDouble(Some(1.2345678901234567e-125)),
            ),
            (
                SolverField::ConvergenceTolerance,
                ParsedSolverValue::OptionalDouble(None),
            ),
            (
                SolverField::NonlinearConvergenceTolerance,
                ParsedSolverValue::Double(1.2345678901234567e-9),
            ),
        ] {
            apply_solver_value(&mut settings, field, value.clone());
            assert_eq!(parse_solver_value(field, &solver_value_text(&settings, field)), Ok(value));
            for invalid in ["NaN", "inf", "0", "-1"] {
                assert!(parse_solver_value(field, invalid).is_err());
            }
        }
        assert!(parse_solver_value(SolverField::NonlinearMaxIterations, "4294967295").is_err());
    }

    #[test]
    fn nonlinear_editor_commits_on_enter_and_restores_on_escape() {
        let mut app = App::new();
        let mut setup = fem_core::AnalysisSetup::default();
        setup.solver.analysis_type = fem_core::AnalysisType::NlStatic;
        setup.solver.solver_method = fem_core::LinearSolverMethod::Mumps;
        app.insert_resource(setup)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputFocus>()
            .init_resource::<UiKeyboardState>()
            .init_resource::<SolverEditorState>()
            .add_systems(Update, solver_numeric_input_system);
        let input = app
            .world_mut()
            .spawn((
                SolverValueInput(SolverField::NonlinearMaxIterations),
                EditableText::new("37"),
                BorderColor::all(INPUT_BORDER),
            ))
            .id();
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(input, bevy::input_focus::FocusCause::Navigated);
        app.update();
        assert_eq!(
            app.world()
                .resource::<fem_core::AnalysisSetup>()
                .solver
                .nonlinear_max_iterations,
            50
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        assert_eq!(
            app.world()
                .resource::<fem_core::AnalysisSetup>()
                .solver
                .nonlinear_max_iterations,
            37
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .get_mut::<EditableText>(input)
            .unwrap()
            .editor_mut()
            .set_text("99");
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(input, bevy::input_focus::FocusCause::Navigated);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        assert_eq!(
            editable_value(app.world().get::<EditableText>(input).unwrap()),
            "37"
        );
        assert_eq!(
            app.world()
                .resource::<fem_core::AnalysisSetup>()
                .solver
                .max_iterations,
            Some(100)
        );
        assert_eq!(
            app.world()
                .resource::<fem_core::AnalysisSetup>()
                .solver
                .nonlinear_max_iterations,
            37
        );
    }

    #[test]
    fn hidden_controls_discard_pending_enter_and_restore_stored_value() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputFocus>()
            .init_resource::<UiKeyboardState>()
            .init_resource::<fem_core::AnalysisSetup>()
            .init_resource::<SolverEditorState>()
            .add_systems(Update, solver_numeric_input_system);
        let linear = app
            .world_mut()
            .spawn((Node::default(), SolverControlGroup::Linear))
            .id();
        let nonlinear = app
            .world_mut()
            .spawn((Node::default(), SolverControlGroup::Nonlinear))
            .id();
        let direct = app
            .world_mut()
            .spawn((Node::default(), SolverControlGroup::DirectHint))
            .id();
        let input = app
            .world_mut()
            .spawn((
                SolverValueInput(SolverField::MaxIterations),
                EditableText::new("999"),
                BorderColor::all(INPUT_BORDER),
            ))
            .id();
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(input, bevy::input_focus::FocusCause::Navigated);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.world_mut()
            .resource_mut::<fem_core::AnalysisSetup>()
            .solver
            .solver_method = fem_core::LinearSolverMethod::Mumps;
        app.update();
        assert_eq!(
            app.world()
                .resource::<fem_core::AnalysisSetup>()
                .solver
                .max_iterations,
            Some(100)
        );
        assert!(app.world().resource::<InputFocus>().get().is_none());
        assert_eq!(
            editable_value(app.world().get::<EditableText>(input).unwrap()),
            "100"
        );
        assert_eq!(
            app.world().get::<Node>(linear).unwrap().display,
            Display::None
        );
        assert_eq!(
            app.world().get::<Node>(nonlinear).unwrap().display,
            Display::None
        );
        assert_eq!(
            app.world().get::<Node>(direct).unwrap().display,
            Display::Flex
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        {
            let mut setup = app.world_mut().resource_mut::<fem_core::AnalysisSetup>();
            setup.solver.analysis_type = fem_core::AnalysisType::NlStatic;
            setup.solver.solver_method = fem_core::LinearSolverMethod::Cg;
        }
        app.update();
        assert_eq!(
            app.world().get::<Node>(linear).unwrap().display,
            Display::Flex
        );
        assert_eq!(
            app.world().get::<Node>(nonlinear).unwrap().display,
            Display::Flex
        );
        assert_eq!(
            app.world().get::<Node>(direct).unwrap().display,
            Display::None
        );
    }
}
