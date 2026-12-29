//! A single navigation hint. Only the checklist scans elements, on setup changes.
use crate::{
    ButtonInteraction, InteractionButton,
    layout::{ChildSceneExt, SidebarPage, SidebarPageButton},
    setup_checklist::{ChecklistAnchor, ChecklistItem},
    solver_runner::{FrontistrRunState, SolverRunPhase},
};
use bevy::{prelude::*, text::LineBreak};
use fem_core::{AnalysisSetup, AnalysisType, FemResultSet, MeshLoadStatus};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Level {
    Empty,
    Unset,
    Warning,
    Error,
    Info,
    Done,
}

impl Level {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Empty | Self::Unset => "Not set",
            Self::Warning => "Warning",
            Self::Error => "Error",
            Self::Info => "Current",
            Self::Done => "OK",
        }
    }

    pub(crate) fn color(self) -> Color {
        match self {
            Self::Empty | Self::Unset => Color::srgb(0.74, 0.79, 0.85),
            Self::Warning => Color::srgb(1., 0.76, 0.35),
            Self::Error => Color::srgb(1., 0.49, 0.47),
            Self::Info => Color::srgb(0.47, 0.84, 1.),
            Self::Done => Color::srgb(0.60, 0.84, 0.70),
        }
    }
}

#[derive(Component, Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) struct SetupAdvice(Level, &'static str, &'static str, Destination);

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    Model,
    Materials,
    Supports,
    Loads,
    Solve,
    Results,
    Log,
    Input,
    Output,
}

impl Destination {
    fn page(self) -> SidebarPage {
        match self {
            Self::Model => SidebarPage::Model,
            Self::Materials => SidebarPage::Materials,
            Self::Supports | Self::Loads => SidebarPage::Loads,
            Self::Results => SidebarPage::Results,
            _ => SidebarPage::Solve,
        }
    }
}

pub(crate) fn reveal(
    buttons: Query<(&Destination, &ButtonInteraction), Changed<ButtonInteraction>>,
    anchors: Query<(Entity, &ChecklistAnchor)>,
    log: Query<Entity, With<crate::solver_runner::FrontistrLogText>>,
    input: Query<Entity, With<crate::solve_ui::SetupImportDetails>>,
    output: Query<Entity, With<crate::solve_results_ui::OpenRunResultsButton>>,
    mut commands: Commands,
) {
    for (dest, interaction) in &buttons {
        if *interaction != ButtonInteraction::Pressed {
            continue;
        }
        let editor = |item| anchors.iter().find(|(_, a)| a.0 == item).map(|(e, _)| e);
        let anchor = match dest {
            Destination::Materials => editor(ChecklistItem::Materials),
            Destination::Supports => editor(ChecklistItem::BoundaryConditions),
            Destination::Loads => editor(ChecklistItem::Loads),
            Destination::Log => log.single().ok(),
            Destination::Input => input.single().ok(),
            Destination::Output => output.single().ok(),
            _ => None,
        };
        if let Some(entity) = anchor {
            commands.trigger(bevy::ui_widgets::ScrollIntoView { entity });
        }
    }
}

impl SetupAdvice {
    pub(crate) fn new(setup: &AnalysisSetup, materials: Level) -> Self {
        use Destination::*;
        use Level::*;
        let solver = &setup.solver;
        if !setup.import_issues.is_empty() {
            return Self(Error, "Export blocked", "Review input", Input);
        }
        match materials {
            Empty => return Self(Empty, "No model", "Open model", Model),
            Error => return Self(Error, "Invalid material", "Fix assignment", Materials),
            Unset => return Self(Unset, "Material missing", "Materials", Materials),
            _ => {}
        }
        if solver.analysis_type == AnalysisType::Heat {
            return Self(Info, "Heat setup", "Heat settings", Solve);
        }
        if setup.boundary_conditions.is_empty() && setup.mpc_equations.is_empty() {
            return Self(Warning, "No constraints", "Constraints", Supports);
        }
        if matches!(
            solver.analysis_type,
            AnalysisType::Static | AnalysisType::NlStatic
        ) && setup.nodal_loads.is_empty()
            && setup.distributed_loads.is_empty()
            && solver.applied_temperatures.is_empty()
            && solver.temperature_result.is_none()
            && !setup.boundary_conditions.iter().any(|bc| bc.value != 0.)
            && solver.restart.is_none()
        {
            return Self(Warning, "No applied load", "Loads", Loads);
        }
        Self(Info, "Setup", "Solver", Solve)
    }
}

#[derive(Component)]
pub(crate) enum HintText {
    Status,
    Action,
}

pub(crate) fn spawn(parent: &mut ChildSpawnerCommands) {
    parent.spawn_scene(bsn! {
        InteractionButton
        Node {
            width: percent(100.), flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(6.)), margin: UiRect::vertical(px(5.)),
            row_gap: px(4.), border: UiRect::all(px(1.)), border_radius: BorderRadius::all(px(5.)),
        }
        BackgroundColor(Color::srgb(0.10,0.12,0.14))
        BorderColor::all(Color::srgb(0.34,0.40,0.44))
        Name::new("WorkflowNext")
    }).insert((SetupAdvice(Level::Empty,"No model","Open model",Destination::Model),Destination::Model,SidebarPageButton::Page(SidebarPage::Model)))
        .with_children(|button| {
            for (name, kind) in [("WorkflowStatus", HintText::Status),("WorkflowAction",HintText::Action)] {
                button.spawn_scene(bsn! {
                    Text::default()
                    TextColor::default()
                    TextFont {font_size: FontSize::Px(10.5)}
                    TextLayout {linebreak: LineBreak::WordOrCharacter}
                    Name::new(name)
                }).insert(kind);
            }
        });
}

pub(crate) fn update(
    page: Res<SidebarPage>,
    run: Option<Res<FrontistrRunState>>,
    mesh: Option<Res<MeshLoadStatus>>,
    loading: Query<&Node, With<crate::project_io::CancelLoadButton>>,
    step: Option<Res<crate::step_import::StepImport>>,
    results: Option<Res<FemResultSet>>,
    manual: Option<Res<crate::result_open::ResultOpenState>>,
    automatic: Option<Res<crate::solve_results_ui::SolveResultsState>>,
    result_error: Option<Res<crate::results_ui::ResultLoadError>>,
    mut button: Query<(&SetupAdvice, &mut SidebarPageButton, &mut Destination)>,
    mut labels: Query<(&HintText, &mut Text, &mut TextColor)>,
    mut previous: Local<Option<SetupAdvice>>,
) {
    use Destination::*;
    use Level::*;
    use SolverRunPhase::*;
    let Ok((setup, mut target, mut destination)) = button.single_mut() else {
        return;
    };
    let phase = run.as_ref().map_or(Idle, |r| r.phase());
    let hint = if phase == Running {
        SetupAdvice(Info, "Solving", "Solver log", Log)
    } else if loading.iter().any(|node| node.display != Display::None) {
        SetupAdvice(Info, "Loading model", "View progress", Model)
    } else if manual.as_ref().is_some_and(|r| r.pending_load().is_some())
        || automatic
            .as_ref()
            .is_some_and(|r| r.pending_load().is_some())
    {
        SetupAdvice(Info, "Loading results", "View progress", Results)
    } else if *page == SidebarPage::Model && step.as_ref().is_some_and(|s| s.is_active()) {
        SetupAdvice(Info, "STEP import", "Review mesh", Model)
    } else if *page == SidebarPage::Model && mesh.as_ref().is_some_and(|m| m.error.is_some()) {
        SetupAdvice(Error, "Input failed", "Check input", Model)
    } else if *page == SidebarPage::Results && result_error.as_ref().is_some_and(|r| r.0.is_some())
    {
        SetupAdvice(Error, "Result read failed", "Check results", Results)
    } else if *page == SidebarPage::Results && results.as_ref().is_some_and(|r| r.active.is_some())
    {
        SetupAdvice(Done, "Viewing results", "Inspect fields", Results)
    } else if run.as_ref().is_some_and(|r| r.preflight.has_errors()) {
        SetupAdvice(Error, "Input blocked", "Review errors", Solve)
    } else {
        match phase {
            Failed => SetupAdvice(Error, "Last run failed", "Solver log", Log),
            ResultError => SetupAdvice(Error, "Result read failed", "Check run output", Output),
            Stopped if *page == SidebarPage::Solve => {
                SetupAdvice(Warning, "Run stopped", "Solver log", Log)
            }
            Succeeded
                if *page == SidebarPage::Solve
                    && run
                        .as_ref()
                        .is_some_and(|r| r.completed_results().is_some()) =>
            {
                SetupAdvice(Done, "Run finished", "View results", Results)
            }
            Blocked if *page == SidebarPage::Solve && setup.0 == Info => {
                SetupAdvice(Error, "Last run blocked", "Review run status", Log)
            }
            _ if *page == SidebarPage::Results => {
                SetupAdvice(Unset, "No results", "Open results", Results)
            }
            _ => *setup,
        }
    };
    if *previous == Some(hint) && !target.is_added() {
        return;
    }
    *previous = Some(hint);
    let SetupAdvice(level, reason, action, dest) = hint;
    *target = SidebarPageButton::Page(dest.page());
    *destination = dest;
    for (kind, mut text, mut color) in &mut labels {
        let (value, tint) = match kind {
            HintText::Status => (format!("{}\n{reason}", level.label()), level.color()),
            HintText::Action => (format!("Next › {action}"), Level::Info.color()),
        };
        text.set_if_neq(Text::new(value));
        color.set_if_neq(TextColor(tint));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_are_not_mandatory_for_heat_or_eigen_and_import_errors_take_priority() {
        let mut setup = AnalysisSetup::default();
        setup.add_constraint(0, vec![fem_core::NodeId(1)], 1, 3, 0.);
        for kind in [
            AnalysisType::Eigen,
            AnalysisType::Heat,
            AnalysisType::Dynamic,
        ] {
            setup.solver.analysis_type = kind;
            assert_eq!(SetupAdvice::new(&setup, Level::Done).0, Level::Info);
        }
        setup.import_issues.push(fem_core::SetupImportIssue {
            source: "test.cnt".into(),
            line: 1,
            keyword: "!UNKNOWN".into(),
            message: "Unsupported".into(),
        });
        let hint = SetupAdvice::new(&setup, Level::Unset);
        assert_eq!(hint.0, Level::Error);
        assert_eq!(hint.3.page(), SidebarPage::Solve);
    }
}
