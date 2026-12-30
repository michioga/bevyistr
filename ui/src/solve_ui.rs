use crate::InteractionButton;
use crate::layout::{ChildSceneExt, SidebarPage, SidebarPageContent};
use crate::project_io::{ExportButton, ExportStatusText, OpenSetupButton};
use crate::solver_editor::spawn_solver_exact_editor;
use crate::solver_runner::spawn_solver_execution_ui;
use crate::ui_font::{ButtonIcon, button_icon_scene, button_text_scene};
use bevy::{prelude::*, scene::Scene, text::LineBreak};

const PANEL_BORDER: Color = Color::srgba(0.34, 0.40, 0.44, 0.72);
const TEXT_MAIN: Color = Color::srgb(0.88, 0.92, 0.94);
const TEXT_MUTED: Color = Color::srgb(0.58, 0.66, 0.70);
const BUTTON_NORMAL: Color = Color::srgba(0.10, 0.12, 0.14, 0.94);

#[derive(Component)]
pub(crate) struct AnalysisSetupStatsText;

#[derive(Component, FromTemplate)]
pub(crate) struct SetupImportDetails;

#[derive(Component)]
pub(crate) struct SetupImportWarningText;

/// Fixed, cross-page notice: opening a project must not hide import blockers
/// until the user happens to visit Solve or tries to run it.
pub(crate) fn spawn_import_warning(parent: &mut ChildSpawnerCommands) {
    let sidebar = parent.target_entity();
    parent
        .commands()
        .spawn_scene(bsn! {
            Text::new("")
            TextFont { font_size: FontSize::Px(10.5) }
            TextColor(Color::srgb(1.0, 0.72, 0.35))
            Node { display: Display::None, margin: UiRect::axes(px(10.0), px(4.0)) }
        })
        .insert((ChildOf(sidebar), SetupImportWarningText));
}

pub(crate) fn update_import_warning(
    setup: Res<fem_core::AnalysisSetup>,
    page: Res<SidebarPage>,
    mut query: Query<(&mut Text, &mut Node), With<SetupImportWarningText>>,
) {
    if !setup.is_changed() && !page.is_changed() {
        return;
    }
    for (mut text, mut node) in &mut query {
        node.display = if setup.import_issues.is_empty() {
            Display::None
        } else {
            Display::Flex
        };
        let viewing = if *page == SidebarPage::Results {
            "Saved result viewing is available."
        } else {
            "Mesh / result viewing is available."
        };
        let details = if *page == SidebarPage::Solve {
            "Details at the bottom of Solve."
        } else {
            "Details: Solve."
        };
        let count = setup.import_issues.len();
        let entry_label = if count == 1 { "entry" } else { "entries" };
        text.set_if_neq(Text::new(format!(
            "Input re-export blocked: {count} {entry_label}.\nSettings not preserved by bevyistr.\n{viewing}\nExport / Run blocked for edits. Try Run Original Project. {details}"
        )));
    }
}

pub(crate) fn spawn_solve_ui(parent: &mut ChildSpawnerCommands) {
    let section = parent.target_entity();
    let solve_page = SidebarPageContent::page(SidebarPage::Solve);
    parent
        .commands()
        .spawn_scene(bsn! {
            Node { column_gap: px(6.0) }
            Children [
                @setup_button("Open Setup", ButtonIcon::Open, TEXT_MAIN)
                BackgroundColor(BUTTON_NORMAL)
                BorderColor::all(PANEL_BORDER)
                OpenSetupButton
                Name::new("OpenSetupButton")
                --
                @setup_button("Export", ButtonIcon::Save, Color::srgb(0.75, 0.97, 0.80))
                BackgroundColor(Color::srgb(0.10, 0.32, 0.18))
                BorderColor::all(Color::srgb(0.15, 0.50, 0.28))
                ExportButton
                Name::new("ExportButton")
            ]
        })
        .insert((ChildOf(section), solve_page));
    parent
        .commands()
        .spawn_scene(bsn! {
            Text::new("")
            TextFont { font_size: FontSize::Px(10.5) }
            TextColor(TEXT_MUTED)
        })
        .insert((ChildOf(section), solve_page, ExportStatusText));
    crate::preflight_ui::spawn(parent);
    parent
        .commands()
        .spawn_scene(bsn! {
            Text::new("Setup: none loaded")
            TextFont { font_size: FontSize::Px(11.5) }
            TextColor(TEXT_MUTED)
        })
        .insert((ChildOf(section), solve_page, AnalysisSetupStatsText));

    parent
        .commands()
        .spawn_scene(bsn! {
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(4.0),
                margin: UiRect::top(px(6.0)),
                padding: UiRect::all(px(6.0)),
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(px(5.0)),
            }
            BorderColor::all(Color::srgba(0.30, 0.36, 0.55, 0.50))
            Name::new("SolverPanel")
            Children [
                Text::new("Solver Settings")
                TextFont { font_size: FontSize::Px(9.5) }
                TextColor(Color::srgba(0.55, 0.65, 0.90, 0.90))
            ]
        })
        .insert((ChildOf(section), solve_page))
        .with_children(|solver| {
            crate::solver_menu::spawn(solver);
            spawn_solver_exact_editor(solver);

            let panel = solver.target_entity();
            solver
                .commands()
                .spawn_scene(bsn! {
                    Text::new("Solver controls: CNT | Material tables: MSH")
                    TextFont { font_size: FontSize::Px(10.0) }
                    TextColor(Color::srgba(0.45, 0.54, 0.60, 0.80))
                })
                .insert(ChildOf(panel));
        });

    parent.spawn_scene(bsn! {
        Node { flex_direction: FlexDirection::Column, row_gap: px(5.) }
        Name::new("SolveOutputSettings")
    })
    .insert(solve_page)
    .with_children(crate::output_ui::spawn);
    spawn_solver_execution_ui(parent);

    parent
        .commands()
        .spawn_scene(bsn! {
            Node { flex_direction: FlexDirection::Column }
            Children [
                Text::new("")
                TextFont { font_size: FontSize::Px(10.5) }
                TextLayout { linebreak: LineBreak::WordOrCharacter }
                TextColor(TEXT_MUTED)
                Node { display: Display::None }
                SetupImportDetails
            ]
        })
        .insert((ChildOf(section), solve_page));
}

fn setup_button(label: &'static str, icon: ButtonIcon, color: Color) -> impl Scene {
    bsn! {
        InteractionButton
        Node {
            flex_grow: 1.0,
            height: px(28.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(px(1.0)),
            border_radius: BorderRadius::all(px(5.0)),
        }
        Children [
            @button_icon_scene(icon, 11.0, color)
            --
            @button_text_scene(label, 11.0, color)
        ]
    }
}

pub(crate) fn update_analysis_setup_stats_text(
    setup: Res<fem_core::AnalysisSetup>,
    mut query: Query<&mut Text, With<AnalysisSetupStatsText>>,
    mut details: Query<(&mut Text, &mut Node), (With<SetupImportDetails>, Without<AnalysisSetupStatsText>)>,
) {
    if !setup.is_changed() {
        return;
    }

    if let Ok(mut text) = query.single_mut() {
        let summary = if let Some(f) = &setup.solver.frequency {
            format!(
                "Eigen -> Frequency | {} modes | {} loads | {} samples",
                setup.solver.eigen.mode_count,
                f.loads.len(),
                f.samples
            )
        } else if setup.solver.analysis_type == fem_core::AnalysisType::Heat {
            format!(
                "{} heat ({}) | Initial {}  FIXTEMP {}  Film/Rad {}  Fluxes {}  Materials {}  Sections {}",
                setup.solver.heat.mode(),
                setup.solver.heat.rows.len(),
                setup.solver.initial_temperatures.len(),
                setup.solver.fixed_temperatures.len(),
                setup.solver.heat_exchanges.len(),
                setup.solver.heat_fluxes.len(),
                setup.materials.len(),
                setup.sections.len()
            )
        } else if setup.is_empty() {
            "Setup: none loaded".to_string()
        } else {
            let constrained_nodes: usize = setup.boundary_conditions.iter()
                .map(|condition| condition.nodes.len())
                .sum();
            format!(
                "Setup: BC {} ({} nodes)  Loads {}  MPC {}  Materials {}  Sections {}",
                setup.boundary_conditions.len(),
                constrained_nodes,
                setup.nodal_loads.len() + setup.distributed_loads.len(),
                setup.mpc_equations.len(),
                setup.materials.len(),
                setup.sections.len()
            )
        };
        text.set_if_neq(Text::new(summary));
    }

    if let Ok((mut text, mut node)) = details.single_mut() {
        node.display = if setup.import_issues.is_empty() { Display::None } else { Display::Flex };
        if setup.import_issues.is_empty() {
            text.0.clear();
        } else {
            let mut message = String::from(
                "INPUT RE-EXPORT DETAILS\nExport / Run is blocked to prevent settings loss. Run Original Project uses the unedited files.\n",
            );
            for issue in &setup.import_issues {
                message.push_str(&format!("\n{issue}\n"));
            }
            text.set_if_neq(Text::new(message));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ButtonInteraction, layout::update_sidebar_page_visibility,
        project_io::export_button_system, solver_runner::FrontistrRunState,
        step_import::StepImport,
    };
    use bevy::{asset::AssetPlugin, scene::ScenePlugin};
    use fem_core::{FemMesh, FemModel, MeshLoadStatus};

    #[test]
    fn import_warning_is_visible_and_details_survive_solver_edits() {
        let mut app = App::new();
        app.add_plugins((
            TaskPoolPlugin::default(),
            AssetPlugin::default(),
            ScenePlugin,
        ))
        .init_resource::<fem_core::AnalysisSetup>()
        .init_resource::<StepImport>()
        .init_resource::<MeshLoadStatus>()
        .init_resource::<FrontistrRunState>()
        .insert_resource(SidebarPage::Model)
        .insert_resource(FemModel::single_mesh("Demo", FemMesh::demo_hex8()))
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn(Node::default()).with_children(|sidebar| {
                spawn_import_warning(sidebar);
                spawn_solve_ui(sidebar);
            });
        })
        .add_systems(
            Update,
            (
                update_sidebar_page_visibility,
                update_import_warning,
                update_analysis_setup_stats_text,
                export_button_system,
            ),
        )
        .add_systems(PostUpdate, crate::preflight_ui::update);
        app.update();
        let world = app.world_mut();
        let notice = world
            .query_filtered::<Entity, With<SetupImportWarningText>>()
            .single(world)
            .unwrap();
        let details = world
            .query_filtered::<Entity, With<SetupImportDetails>>()
            .single(world)
            .unwrap();
        let open = world
            .query_filtered::<Entity, With<OpenSetupButton>>()
            .single(world)
            .unwrap();
        let export = world
            .query_filtered::<Entity, With<ExportButton>>()
            .single(world)
            .unwrap();
        let export_status = world
            .query_filtered::<Entity, With<ExportStatusText>>()
            .single(world)
            .unwrap();
        let row = world.get::<ChildOf>(open).unwrap().parent();

        assert_eq!(&world.get::<Children>(row).unwrap()[..], &[open, export]);
        assert_eq!(world.get::<Node>(row).unwrap().display, Display::None);
        assert_eq!(world.get::<Node>(notice).unwrap().display, Display::None);
        assert_eq!(world.get::<Node>(details).unwrap().display, Display::None);
        app.world_mut()
            .resource_mut::<fem_core::AnalysisSetup>()
            .import_issues
            .push(fem_core::SetupImportIssue {
                source: "heat.cnt".into(),
                line: 4,
                keyword: "!SOLUTION, TYPE=HEAT".into(),
                message: "Unsupported analysis".into(),
            });
        app.update();
        assert_eq!(
            app.world().get::<Node>(notice).unwrap().display,
            Display::Flex
        );
        assert!(
            app.world()
                .get::<Text>(details)
                .unwrap()
                .0
                .contains("heat.cnt:4")
        );
        let message = &app.world().get::<Text>(notice).unwrap().0;
        assert!(message.contains("Input re-export blocked: 1 entry."));
        assert!(message.contains("Settings not preserved by bevyistr"));
        assert!(message.contains("Mesh / result viewing is available"));
        // Changing pages updates the explanation without clearing blockers or
        // implying that the loaded result failed.
        *app.world_mut().resource_mut::<SidebarPage>() = SidebarPage::Results;
        app.update();
        let message = &app.world().get::<Text>(notice).unwrap().0;
        assert!(message.contains("Saved result viewing is available"));
        assert!(message.contains("Export / Run blocked"));
        assert!(message.contains("Details: Solve"));
        *app.world_mut().resource_mut::<SidebarPage>() = SidebarPage::Solve;
        app.update();
        assert!(
            app.world()
                .get::<Text>(notice)
                .unwrap()
                .0
                .contains("Details at the bottom of Solve")
        );
        assert_eq!(app.world().get::<Node>(row).unwrap().display, Display::Flex);
        app.world_mut()
            .entity_mut(export)
            .insert(ButtonInteraction::Pressed);
        app.update();
        assert!(
            app.world()
                .get::<Text>(export_status)
                .unwrap()
                .0
                .contains("input validation")
        );
        assert!(
            !app.world()
                .get::<Text>(export_status)
                .unwrap()
                .0
                .contains("OK ")
        );
        app.world_mut()
            .entity_mut(export)
            .insert(ButtonInteraction::None);
        assert_eq!(
            app.world()
                .resource::<fem_core::AnalysisSetup>()
                .import_issues
                .len(),
            1
        );
        app.world_mut()
            .resource_mut::<fem_core::AnalysisSetup>()
            .solver
            .analysis_type = fem_core::AnalysisType::Eigen;
        app.update();
        assert!(
            app.world()
                .get::<Text>(details)
                .unwrap()
                .0
                .contains("TYPE=HEAT")
        );
        app.world_mut()
            .resource_mut::<fem_core::AnalysisSetup>()
            .clear();
        app.update();
        assert_eq!(
            app.world().get::<Node>(notice).unwrap().display,
            Display::None
        );
    }
}
