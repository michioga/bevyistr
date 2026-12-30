//! Discrete solver choices: click to commit, native menu dismissal to cancel.
use crate::InteractionButton;
use crate::layout::{ChildSceneExt, SidebarPage, UiInputCapture};
use crate::ui_font::button_text_scene;
use bevy::{
    input_focus::{
        FocusCause, InputFocus,
        tab_navigation::{NavAction, TabIndex},
    },
    picking::hover::Hovered,
    prelude::*,
    ui::Selected,
    ui_widgets::{
        ActiveDescendant, Button as WidgetButton, ListItem, MenuAction, MenuButton, MenuEvent,
        MenuFocusState, MenuPopup, ScrollArea, ValueChange,
        popover::{Popover, PopoverAlign, PopoverPlacement, PopoverSide},
    },
};
use fem_core::{
    AnalysisSetup, AnalysisType, ContactAlgorithm, LinearSolverMethod, MatrixDumpFormat,
    SOLVER_PRECONDITIONERS, SolverSettings, SolverTimeLog,
};

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Analysis,
    StepType,
    Method,
    Preconditioner,
    Scaling,
    ResidualLog,
    TimingLog,
    MatrixDump,
    DumpExit,
    ContactAlgorithm,
    FallbackMethod,
    ContactElimination,
}
#[derive(Component)]
struct Label(Kind);
#[derive(Component, FromTemplate)]
struct Selector;
#[derive(Component)]
struct SolverChoices;
#[derive(Component)]
struct Popup {
    original: SolverSettings,
}
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    Analysis(AnalysisType),
    ViscoStep(bool),
    Method(LinearSolverMethod),
    Preconditioner(u8),
    Scaling(Option<bool>),
    ResidualLog(Option<bool>),
    TimingLog(Option<SolverTimeLog>),
    MatrixDump(MatrixDumpFormat),
    DumpExit(bool),
    ContactAlgorithm(ContactAlgorithm),
    FallbackMethod(Option<LinearSolverMethod>),
    ContactElimination(Option<bool>),
}

impl Kind {
    fn title(self) -> &'static str {
        match self {
            Self::Analysis => "Analysis type",
            Self::StepType => "Step type",
            Self::Method => "Linear solver",
            Self::Preconditioner => "Preconditioner",
            Self::Scaling => "Matrix scaling",
            Self::ResidualLog => "Residual log",
            Self::TimingLog => "Solver timing log",
            Self::MatrixDump => "Matrix dump",
            Self::DumpExit => "Dump action",
            Self::ContactAlgorithm => "Contact algorithm",
            Self::FallbackMethod => "Fallback solver",
            Self::ContactElimination => "Contact DOF elimination",
        }
    }
    fn available(self, settings: &SolverSettings) -> bool {
        match self {
            Self::Preconditioner | Self::Scaling => settings.solver_method.is_iterative(),
            Self::StepType => {
                settings.analysis_type == AnalysisType::NlStatic
                    && match settings.nonlinear_steps.as_slice() {
                        [] => true,
                        [step] => step.time.is_some() || step.substeps.is_some(),
                        _ => false,
                    }
            }
            Self::ContactAlgorithm => settings.analysis_type == AnalysisType::NlStatic,
            Self::ContactElimination => settings.analysis_type == AnalysisType::NlStatic
                || settings.nonlinear_newmark(),
            Self::FallbackMethod => settings.solver_method.supports_fallback(),
            _ => true,
        }
    }
    fn current(self, settings: &SolverSettings) -> Choice {
        match self {
            Self::StepType => Choice::ViscoStep(settings.has_visco_step()),
            Self::Analysis => Choice::Analysis(settings.analysis_type),
            Self::Method => Choice::Method(settings.solver_method),
            Self::Preconditioner => Choice::Preconditioner(settings.preconditioner),
            Self::Scaling => Choice::Scaling(settings.matrix_scaling),
            Self::ResidualLog => Choice::ResidualLog(settings.iteration_log),
            Self::TimingLog => Choice::TimingLog(settings.time_log),
            Self::MatrixDump => Choice::MatrixDump(settings.matrix_dump_format),
            Self::DumpExit => Choice::DumpExit(settings.exit_after_matrix_dump),
            Self::ContactAlgorithm => Choice::ContactAlgorithm(settings.contact_algorithm),
            Self::FallbackMethod => Choice::FallbackMethod(settings.fallback_method),
            Self::ContactElimination => Choice::ContactElimination(settings.contact_elimination),
        }
    }
    fn choices(self) -> Vec<Choice> {
        match self {
            Self::StepType => vec![Choice::ViscoStep(false), Choice::ViscoStep(true)],
            Self::Analysis => [
                AnalysisType::Static,
                AnalysisType::NlStatic,
                AnalysisType::Dynamic,
                AnalysisType::Eigen,
                AnalysisType::Heat,
            ]
            .map(Choice::Analysis)
            .to_vec(),
            Self::Method => LinearSolverMethod::ALL.map(Choice::Method).to_vec(),
            Self::Preconditioner => SOLVER_PRECONDITIONERS.map(Choice::Preconditioner).to_vec(),
            Self::FallbackMethod => [
                None,
                Some(LinearSolverMethod::BiCgStab),
                Some(LinearSolverMethod::Gmres),
                Some(LinearSolverMethod::GpBiCg),
            ].map(Choice::FallbackMethod).to_vec(),
            Self::ContactElimination => [None, Some(false), Some(true)]
                .map(Choice::ContactElimination)
                .to_vec(),
            Self::Scaling => [None, Some(false), Some(true)].map(Choice::Scaling).to_vec(),
            Self::ResidualLog => [None, Some(false), Some(true)]
                .map(Choice::ResidualLog)
                .to_vec(),
            Self::TimingLog => [
                None,
                Some(SolverTimeLog::Off),
                Some(SolverTimeLog::Summary),
                Some(SolverTimeLog::Verbose),
            ]
            .map(Choice::TimingLog)
            .to_vec(),
            Self::MatrixDump => [
                MatrixDumpFormat::None,
                MatrixDumpFormat::MatrixMarket,
                MatrixDumpFormat::Csr,
                MatrixDumpFormat::Bsr,
            ]
            .map(Choice::MatrixDump)
            .to_vec(),
            Self::DumpExit => vec![Choice::DumpExit(false), Choice::DumpExit(true)],
            Self::ContactAlgorithm => [
                ContactAlgorithm::AugmentedLagrange,
                ContactAlgorithm::LagrangeMultipliers,
            ]
            .map(Choice::ContactAlgorithm)
            .to_vec(),
        }
    }
}
impl Choice {
    fn label(self) -> &'static str {
        match self {
            Self::ViscoStep(false) => "STATIC",
            Self::ViscoStep(true) => "VISCO",
            Self::Analysis(a) => a.label(),
            Self::Method(m) => m.label(),
            Self::Preconditioner(1) => "SSOR (1)",
            Self::Preconditioner(2) => "SSOR (2)",
            Self::Preconditioner(3) => "Diagonal scaling (3)",
            Self::Preconditioner(5) => "ML AMG (5)",
            Self::Preconditioner(10) => "Block ILU(0) (10)",
            Self::Preconditioner(11) => "Block ILU(1) (11)",
            Self::Preconditioner(12) => "Block ILU(2) (12)",
            Self::Preconditioner(22) => "SA-AMG (22)",
            Self::Preconditioner(_) => "Unsupported",
            Self::FallbackMethod(None) => "None",
            Self::FallbackMethod(Some(method)) => method.label(),
            Self::ContactElimination(None) => "Default",
            Self::ContactElimination(Some(false)) => "Iterative only (0)",
            Self::ContactElimination(Some(true)) => "Always (1)",
            Self::Scaling(None) | Self::ResidualLog(None) | Self::TimingLog(None) => "Default",
            Self::Scaling(Some(false))
            | Self::ResidualLog(Some(false))
            | Self::TimingLog(Some(SolverTimeLog::Off)) => "Off",
            Self::Scaling(Some(true)) | Self::ResidualLog(Some(true)) => "On",
            Self::TimingLog(Some(SolverTimeLog::Summary)) => "Summary",
            Self::TimingLog(Some(SolverTimeLog::Verbose)) => "Verbose",
            Self::MatrixDump(MatrixDumpFormat::None) => "Off",
            Self::MatrixDump(MatrixDumpFormat::MatrixMarket) => "Matrix Market (MM)",
            Self::MatrixDump(format) => format.frontistr_value(),
            Self::DumpExit(false) => "Continue solve",
            Self::DumpExit(true) => "Exit after dump",
            Self::ContactAlgorithm(value) => value.frontistr_value(),
        }
    }
    fn keyword(self) -> String {
        match self {
            Self::ViscoStep(true) => "!STEP, TYPE=VISCO".into(),
            Self::ViscoStep(false) => "!STEP (STATIC by default)".into(),
            Self::Analysis(AnalysisType::NlStatic) => "!SOLUTION, TYPE=STATIC, NONLINEAR".into(),
            Self::Analysis(a) => format!("!SOLUTION, TYPE={}", a.frontistr_type()),
            Self::Method(m) => format!("!SOLVER, METHOD={}", m.frontistr_method()),
            Self::Preconditioner(code) => format!("PRECOND={code}"),
            Self::FallbackMethod(None) => "!SOLVER without METHOD2".into(),
            Self::FallbackMethod(Some(method)) => format!("METHOD2={}", method.frontistr_method()),
            Self::ContactElimination(None) => "!SOLVER without CONTACT_ELIM".into(),
            Self::ContactElimination(Some(enabled)) => format!("CONTACT_ELIM={}", u8::from(enabled)),
            Self::Scaling(None) => "!SOLVER without SCALING".into(),
            Self::Scaling(Some(false)) => "SCALING=NO".into(),
            Self::Scaling(Some(true)) => "SCALING=YES".into(),
            Self::ResidualLog(None) => "!SOLVER without ITERLOG".into(),
            Self::ResidualLog(Some(false)) => "ITERLOG=NO".into(),
            Self::ResidualLog(Some(true)) => "ITERLOG=YES".into(),
            Self::TimingLog(None) => "!SOLVER without TIMELOG".into(),
            Self::TimingLog(Some(setting)) => format!("TIMELOG={}", setting.frontistr_value()),
            Self::MatrixDump(format) => format!("!SOLVER, DUMPTYPE={}", format.frontistr_value()),
            Self::DumpExit(false) => "!SOLVER, DUMPEXIT=NO".into(),
            Self::DumpExit(true) => "!SOLVER, DUMPEXIT=YES".into(),
            Self::ContactAlgorithm(value) => format!("!CONTACT_ALGO, TYPE={}", value.frontistr_value()),
        }
    }
    fn selected(self, settings: &SolverSettings) -> bool {
        match self {
            Self::ViscoStep(value) => settings.has_visco_step() == value,
            Self::Analysis(a) => settings.analysis_type == a,
            Self::Method(m) => settings.solver_method == m,
            Self::Preconditioner(code) => settings.preconditioner == code,
            Self::FallbackMethod(setting) => settings.fallback_method == setting,
            Self::ContactElimination(setting) => settings.contact_elimination == setting,
            Self::Scaling(setting) => settings.matrix_scaling == setting,
            Self::ResidualLog(setting) => settings.iteration_log == setting,
            Self::TimingLog(setting) => settings.time_log == setting,
            Self::MatrixDump(format) => settings.matrix_dump_format == format,
            Self::DumpExit(exit) => settings.exit_after_matrix_dump == exit,
            Self::ContactAlgorithm(value) => settings.contact_algorithm == value,
        }
    }
}

pub(crate) fn spawn(parent: &mut ChildSpawnerCommands) {
    let panel = parent.target_entity();
    for kind in [
        Kind::Analysis,
        Kind::StepType,
        Kind::Method,
        Kind::Preconditioner,
        Kind::FallbackMethod,
        Kind::ContactElimination,
        Kind::Scaling,
        Kind::ResidualLog,
        Kind::TimingLog,
        Kind::MatrixDump,
        Kind::DumpExit,
        Kind::ContactAlgorithm,
    ] {
        parent
            .commands()
            .spawn_scene(bsn! {
                ~{kind}
                Node { flex_direction: FlexDirection::Column }
                on(menu_event)
            })
            .insert(ChildOf(panel))
            .with_children(|anchor| {
                let parent = anchor.target_entity();
                anchor
                    .commands()
                    .spawn_scene(bsn! {
                        InteractionButton
                        ~{WidgetButton}
                        ~{MenuButton}
                        Selector
                        ~{TabIndex(0)}
                        ~{crate::popup_trigger::node()}
                        BackgroundColor(Color::srgb(0.14, 0.30, 0.37))
                    })
                    .insert((ChildOf(parent), crate::popup_trigger::bundle()))
                    .with_children(|button| {
                        crate::popup_trigger::content(
                            button,
                            kind.title(),
                            Label(kind),
                            "Click to choose a value. Enter opens; Esc closes.",
                        );
                    });
            });
    }
    parent.spawn_scene(button_text_scene(
        "Choose a value to apply. Ctrl+Z undoes. Launch Direct / MPI below is separate.",
        11.0,
        Color::WHITE,
    ));
}

fn menu_event(
    event: On<MenuEvent>,
    menus: Query<(Entity, &Kind, &Children)>,
    parents: Query<&ChildOf>,
    popups: Query<Entity, With<Popup>>,
    buttons: Query<(), With<Selector>>,
    setup: Res<AnalysisSetup>,
    page: Res<SidebarPage>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    let Some((anchor, kind, children)) = std::iter::once(event.source)
        .chain(parents.iter_ancestors(event.source))
        .find_map(|e| menus.get(e).ok())
    else {
        return;
    };
    let existing = children.iter().find(|e| popups.contains(*e));
    match event.action {
        MenuAction::CloseAll => {
            if let Some(e) = existing {
                commands.entity(e).despawn();
            }
        }
        MenuAction::FocusRoot => {
            if *page == SidebarPage::Solve && kind.available(&setup.solver) {
                if let Some(button) = children.iter().find(|e| buttons.contains(*e)) {
                    focus.set(button, FocusCause::Navigated);
                }
            }
        }
        MenuAction::Open(_) | MenuAction::Toggle => {
            if *page != SidebarPage::Solve || !kind.available(&setup.solver) {
                return;
            }
            if let Some(e) = existing {
                if matches!(event.action, MenuAction::Toggle) {
                    commands.entity(e).despawn();
                }
                return;
            }
            // Keep just one of our selectors open; other native menus also dismiss on focus loss.
            for e in &popups {
                commands.entity(e).despawn();
            }
            let nav = if let MenuAction::Open(nav) = event.action {
                nav
            } else {
                NavAction::First
            };
            spawn_popup(&mut commands, anchor, *kind, nav, &setup.solver);
        }
    }
}

fn spawn_popup(
    commands: &mut Commands,
    anchor: Entity,
    kind: Kind,
    nav: NavAction,
    settings: &SolverSettings,
) {
    commands
        .spawn_scene(bsn! {
            ~{MenuPopup::default()}
            ~{MenuFocusState::Opening(nav)}
            ~{GlobalZIndex(200)}
            ~{OverrideClip}
            ~{ScrollArea}
            Node {
                position_type: PositionType::Absolute,
                width: px(310),
                max_width: Val::Vw(90.0),
                max_height: Val::Vh(50.0),
                flex_direction: FlexDirection::Column,
                overflow: Overflow::scroll_y(),
                padding: UiRect::all(px(5)),
                row_gap: px(3),
            }
            BackgroundColor(Color::srgb(0.07, 0.10, 0.12))
        })
        .insert((
            ChildOf(anchor),
            Popup {
                original: settings.clone(),
            },
            UiInputCapture,
            Popover {
                positions: vec![
                    PopoverPlacement {
                        side: PopoverSide::Bottom,
                        align: PopoverAlign::Start,
                        gap: 4.0,
                    },
                    PopoverPlacement {
                        side: PopoverSide::Top,
                        align: PopoverAlign::Start,
                        gap: 4.0,
                    },
                ],
                window_margin: 10.0,
            },
        ))
        .with_children(|popup| {
            popup.spawn_scene(button_text_scene(
                format!("{} | click to apply; Esc cancels", kind.title()),
                11.0,
                Color::WHITE,
            ));
            crate::popup_select::list(popup, nav, |list| {
                let list_entity = list.target_entity();
                let mut commands = list.commands();
                kind.choices()
                    .into_iter()
                    .chain(
                        (matches!(kind, Kind::Analysis) && settings.frequency.is_some())
                            .then_some(Choice::Analysis(AnalysisType::Frequency)),
                    )
                    .map(|choice| {
                        let selected = choice.selected(settings);
                        let label = format!(
                            "{} {}\n{}",
                            if selected { "[x]" } else { "[ ]" },
                            choice.label(),
                            choice.keyword(),
                        );
                        let mut row = commands.spawn_scene(bsn! {
                            ~{ListItem}
                            ~{choice}
                            ~{Hovered::default()}
                            Node {
                                min_height: px(40),
                                flex_shrink: 0.0,
                                padding: UiRect::all(px(5)),
                            }
                            BackgroundColor(Color::srgb(0.10, 0.14, 0.17))
                            Children [ @button_text_scene(label, 11.0, Color::WHITE) ]
                        });
                        row.insert(ChildOf(list_entity));
                        if selected {
                            row.insert(Selected);
                        }
                        row.id()
                    })
                    .collect()
            })
            .insert(SolverChoices)
            .observe(choose);
        });
}

fn choose(
    event: On<ValueChange<Entity>>,
    choices: Query<&Choice>,
    parents: Query<&ChildOf>,
    popups: Query<&Popup>,
    page: Res<SidebarPage>,
    mut setup: ResMut<AnalysisSetup>,
    mut commands: Commands,
) {
    crate::popup_select::dismiss(event.source, &mut commands);
    if *page != SidebarPage::Solve {
        return;
    }
    let Ok(choice) = choices.get(event.value) else {
        return;
    };
    let Some(popup) = parents
        .iter_ancestors(event.value)
        .find_map(|e| popups.get(e).ok())
    else {
        return;
    };
    // Do not apply an old menu over a project load, undo or numeric edit.
    if setup.solver != popup.original || choice.selected(&setup.solver) {
        return;
    }
    match *choice {
        Choice::Analysis(value) => setup.solver.analysis_type = value,
        Choice::ViscoStep(value) => match setup.solver.nonlinear_steps.as_mut_slice() {
            [] => setup.solver.generated_step_visco = value,
            [step] => step.visco = value,
            _ => return,
        },
        Choice::Method(value) => setup.solver.solver_method = value,
        Choice::Preconditioner(code) => setup.solver.preconditioner = code,
        Choice::FallbackMethod(value) => setup.solver.fallback_method = value,
        Choice::ContactElimination(value) => setup.solver.contact_elimination = value,
        Choice::Scaling(setting) => setup.solver.matrix_scaling = setting,
        Choice::ResidualLog(setting) => setup.solver.iteration_log = setting,
        Choice::TimingLog(setting) => setup.solver.time_log = setting,
        Choice::MatrixDump(format) => setup.solver.matrix_dump_format = format,
        Choice::DumpExit(exit) => setup.solver.exit_after_matrix_dump = exit,
        Choice::ContactAlgorithm(value) => {
            setup.solver.contact_algorithm = value;
            if value != ContactAlgorithm::AugmentedLagrange {
                setup.solver.contact_augmentation_iterations = None;
            }
        }
    }
}

pub(crate) fn register(app: &mut App) {
    app.add_systems(
        Update,
        sync.after(crate::layout::sidebar_page_button_system)
            .after(crate::layout::undo_redo_system)
            .after(crate::solver_editor::solver_numeric_input_system).in_set(crate::popup_trigger::MenuSync),
    );
}
fn sync(
    page: Res<SidebarPage>,
    setup: Res<AnalysisSetup>,
    mut commands: Commands,
    popups: Query<(Entity, &Popup)>,
    mut labels: Query<(&Label, &mut Text)>,
    mut anchors: Query<(&Kind, &Children, &mut Node)>,
    mut items: Query<(Entity, &Choice, &Hovered, &mut BackgroundColor)>,
    mut focus: ResMut<InputFocus>,
    lists: Query<&ActiveDescendant>,
    menu_focus: Query<(), Or<(With<Selector>, With<SolverChoices>)>>,
) {
    if *page != SidebarPage::Solve && focus.get().is_some_and(|e| menu_focus.contains(e)) {
        focus.clear();
    }
    for (entity, popup) in &popups {
        if *page != SidebarPage::Solve || setup.solver != popup.original {
            if *page == SidebarPage::Solve && focus.get().is_some_and(|e| menu_focus.contains(e)) {
                focus.clear();
            }
            commands.entity(entity).despawn();
        }
    }
    for (label, mut value) in &mut labels {
        value.set_if_neq(Text::new(format!(
            "{}: {}",
            label.0.title(),
            label.0.current(&setup.solver).label()
        )));
    }
    for (kind, children, mut anchor) in &mut anchors {
        let display = if kind.available(&setup.solver) { Display::Flex } else { Display::None };
        if anchor.display != display {
            anchor.display = display;
        }
        if display == Display::None && focus.get().is_some_and(|entity| children.contains(&entity)) {
            focus.clear();
        }
    }
    let active_row = crate::popup_select::active_row(&focus, &lists);
    for (entity, choice, hovered, mut color) in &mut items {
        *color = BackgroundColor(if hovered.0 || active_row == Some(entity) {
            Color::srgb(0.22, 0.40, 0.47)
        } else if choice.selected(&setup.solver) {
            Color::srgb(0.18, 0.45, 0.55)
        } else {
            Color::srgb(0.10, 0.14, 0.17)
        });
    }
}

#[cfg(test)]
#[path = "solver_menu_tests.rs"]
pub(crate) mod tests;
