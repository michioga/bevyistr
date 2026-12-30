use std::path::PathBuf;

use super::{
    SidebarPage, SidebarPageContent, page_supports_part_position, page_supports_tool,
    sidebar_page_display,
};
use crate::bc_loads_ui::{selected_nodes_by_mesh, signed_preview_direction};
use crate::contact_ui::{
    ContactDefinitionSettings, ContactPairKind, create_contact_from_candidate,
    create_contact_from_draft, sync_contact_measurement_box,
};
use crate::measurement::{MeasurementBoxState, MeasurementTarget};
use crate::mpc_ui::{next_mpc_pair_name, pair_mpc_equations, remove_mpc_equation_or_group};
use crate::project_io::{CameraFitRequest, apply_mesh, merge_mesh_contact_pairs};
use crate::selection_ui::{
    SurfaceSelectionMode, SurfaceSelectionSettings, selection_context_for_page,
    selection_operation_hint, supports_surface_growth, surface_selection_hint,
    update_hover_preview_group,
};
use bevy::prelude::{App, Display, Update, Vec3};
use fem_core::{
    AnalysisSetup, ContactCandidate, ElementId, ElementType, FemElement, FemEntityId, FemEntityRef,
    FemMesh, FemModel, FemModelVersion, FemNode, HoverPreviewTargets, MeshLoadStatus, MpcEquation,
    NodeId, SelectionHit, SelectionLevel, ViewportTool,
};
use interaction::HoverResult;
use selection::{SelectionOperation, SelectionState};
use visualization::{ContactDraftPreview, ContactDraftSlave, ContactDraftSurface};

#[test]
fn workspace_attaches_corner_overlays_to_the_model_pane() {
    use bevy::prelude::*;

    let mut app = App::new();
    app.add_systems(Update, super::attach_workspace_overlays);
    let viewport = app.world_mut().spawn((Node::default(), super::WorkspaceViewport)).id();
    let cube = app.world_mut().spawn(camera::NavigationCubeHitArea).id();
    let colorbar = app.world_mut().spawn(visualization::ColorbagRoot).id();
    let measurement = app.world_mut().spawn(crate::measurement::MeasurementBoxRoot).id();
    app.update();

    for overlay in [cube, colorbar, measurement] {
        assert_eq!(
            app.world().get::<ChildOf>(overlay).unwrap().parent(),
            viewport
        );
    }
    assert!(app.world().get::<super::UiInputCapture>(cube).is_some());
    assert!(app.world().get::<super::UiInputCapture>(viewport).is_none());
}

#[test]
fn model_viewport_uses_physical_pane_bounds_at_high_dpi_and_after_resize() {
    use bevy::prelude::{UVec2, Vec2};

    let size = Vec2::new(900.0, 690.0);
    let center = Vec2::new(684.0, 465.0);
    let viewport = super::viewport_from_node(size, center, UVec2::new(1647, 810)).unwrap();
    assert_eq!(viewport.physical_position, UVec2::new(234, 120));
    assert_eq!(viewport.physical_size, UVec2::new(900, 690));

    let resized = super::viewport_from_node(size, center, UVec2::new(950, 760)).unwrap();
    assert_eq!(resized.physical_position, viewport.physical_position);
    assert_eq!(resized.physical_size, UVec2::new(716, 640));
    assert!(super::viewport_from_node(Vec2::ZERO, center, UVec2::new(950, 760)).is_none());
}

#[test]
fn workflow_pane_scrolls_vertically_over_its_buttons() {
    use bevy::{
        camera::NormalizedRenderTarget,
        input::{
            mouse::{MouseScrollPixelsPerLine, MouseScrollUnit},
            touch::TouchPhase,
        },
        picking::{
            backend::HitData,
            events::{Pointer, PointerScroll},
            pointer::{Location, PointerId},
        },
        prelude::*,
        ui::ScrollPosition,
        ui_widgets::{ScrollArea, ScrollAreaPlugin, Scrollbar},
    };

    let mut app = App::new();
    crate::widget_test_input::enable_bsn(&mut app);
    app.add_plugins(ScrollAreaPlugin)
        .init_resource::<MouseScrollPixelsPerLine>()
        .add_systems(Startup, |mut commands: Commands| {
            commands
                .spawn(Node::default())
                .with_children(super::spawn_sidebar_navigation);
        });
    app.world_mut().register_component::<Window>();
    app.update();

    let navigation = app.world_mut().query_filtered::<Entity, With<ScrollArea>>()
        .single(app.world())
        .unwrap();
    let scrollbar = app.world_mut().query::<&Scrollbar>().single(app.world()).unwrap();
    assert_eq!(scrollbar.target, navigation);
    let mut computed = app.world_mut().get_mut::<ComputedNode>(navigation).unwrap();
    computed.size = Vec2::new(120.0, 100.0);
    computed.content_size = Vec2::new(135.0, 280.0);
    computed.inverse_scale_factor = 1.0;

    let button = app.world_mut().query_filtered::<Entity, With<super::SidebarPageButton>>()
        .iter(app.world())
        .next()
        .unwrap();
    let scroll = |app: &mut App, y| {
        let location = Location {
            target: NormalizedRenderTarget::None { width: 120, height: 100 },
            position: Vec2::new(30.0, 30.0),
        };
        app.world_mut().trigger(PointerScroll {
            entity: button,
            pointer: Pointer::new(PointerId::Mouse, location),
            unit: MouseScrollUnit::Pixel,
            x: -10.0,
            y,
            hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None),
            phase: TouchPhase::Moved,
        });
        app.world_mut().flush();
    };
    let position = |app: &App| app.world().get::<ScrollPosition>(navigation).unwrap().0;
    scroll(&mut app, -40.0);
    assert_eq!(position(&app), Vec2::new(0.0, 40.0));
    scroll(&mut app, 15.0);
    assert_eq!(position(&app), Vec2::new(0.0, 25.0));
}

#[test]
fn setup_navigation_returns_to_the_last_settings_page() {
    use super::{PanelScrollArea, sidebar_page_button_system, spawn_sidebar_navigation};
    use crate::{ButtonInteraction, measurement::MeasurementBoxState, step_import::StepImport};
    use bevy::prelude::*;
    use bevy::ui::ScrollPosition;

    let mut app = App::new();
    crate::widget_test_input::enable_bsn(&mut app);
    app.init_resource::<SidebarPage>()
        .init_resource::<ViewportTool>()
        .init_resource::<MeasurementBoxState>()
        .init_resource::<crate::face_editor::FaceEditorRequest>()
        .init_resource::<StepImport>()
        .add_systems(Startup, |mut commands: Commands| {
            commands
                .spawn(Node::default())
                .with_children(spawn_sidebar_navigation);
        })
        .add_systems(
            Update,
            (
                sidebar_page_button_system,
                super::update_sidebar_page_visibility,
            )
                .chain(),
        );
    app.update();

    let find = |app: &mut App, wanted: &str| {
        app.world_mut()
            .query::<(Entity, &Name)>()
            .iter(app.world())
            .find_map(|(entity, name)| (name.as_str() == wanted).then_some(entity))
            .unwrap()
    };
    let click = |app: &mut App, label: &str| {
        let button = find(app, &format!("SidebarPage_{label}"));
        app.world_mut()
            .entity_mut(button)
            .insert(ButtonInteraction::Pressed);
        app.update();
        app.world_mut()
            .entity_mut(button)
            .insert(ButtonInteraction::None);
        app.update();
    };
    let navigation = find(&mut app, "SetupNavigation");
    let setup = find(&mut app, "SidebarPage_Setup");
    let display = |app: &App| app.world().get::<Node>(navigation).unwrap().display;
    let page = |app: &App| *app.world().resource::<SidebarPage>();
    let scroll = app
        .world_mut()
        .spawn((PanelScrollArea, ScrollPosition(Vec2::new(0.0, 80.0))))
        .id();

    assert_eq!(display(&app), Display::None);
    click(&mut app, "Setup");
    assert_eq!(page(&app), SidebarPage::Materials);
    assert_eq!(display(&app), Display::Flex);
    assert_eq!(app.world().get::<ScrollPosition>(scroll).unwrap().0.y, 0.0);
    click(&mut app, "BC / Loads");
    assert_eq!(page(&app), SidebarPage::Loads);
    assert_eq!(
        *app.world().get::<BackgroundColor>(setup).unwrap(),
        BackgroundColor(super::BUTTON_ACTIVE)
    );

    *app.world_mut().resource_mut::<ViewportTool>() = ViewportTool::LoadDirection;
    click(&mut app, "Solve");
    assert_eq!(page(&app), SidebarPage::Solve);
    assert_eq!(display(&app), Display::None);
    assert_eq!(
        *app.world().resource::<ViewportTool>(),
        ViewportTool::Selection
    );

    click(&mut app, "Setup");
    assert_eq!(page(&app), SidebarPage::Loads);
    assert_eq!(display(&app), Display::Flex);
}

#[test]
fn contact_lists_part_numbers_for_identically_named_sets_and_omits_element_sets() {
    use crate::selection_ui::{rebuild_sets_list, spawn_contact_sets_ui, spawn_model_sets_ui};
    use bevy::prelude::{Children, Commands, Name, Node, Startup};
    use fem_core::{FemElementSet, FemNodeSet};

    let mut mesh = FemMesh::demo_hex8();
    mesh.node_sets.push(FemNodeSet {
        name: "STEP_FACE_1".into(),
        nodes: vec![mesh.nodes[0].id],
    });
    mesh.element_sets.push(FemElementSet {
        name: "STEP_SOLID".into(),
        elements: vec![mesh.elements[0].id],
    });
    let mut model = FemModel::single_mesh("A", mesh.clone());
    model.add_mesh("B", mesh);

    let mut app = App::new();
    crate::widget_test_input::enable_bsn(&mut app);
    app.insert_resource(model)
        .init_resource::<FemModelVersion>()
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn(Node::default()).with_children(|root| {
                spawn_model_sets_ui(root);
                spawn_contact_sets_ui(root);
            });
        })
        .add_systems(Update, rebuild_sets_list);
    app.update();

    let mut lists = app.world_mut().query::<(&Name, &Children)>();
    let lists = lists
        .iter(app.world())
        .filter(|(name, _)| matches!(name.as_str(), "SetsListContainer" | "ContactSetsList"))
        .collect::<Vec<_>>();
    assert_eq!(lists.len(), 2);
    for (name, children) in lists {
        let rows = children
            .iter()
            .filter_map(|&entity| app.world().get::<Name>(entity))
            .map(Name::as_str)
            .collect::<Vec<_>>();
        assert!(rows.contains(&"SetButton_[1] [N] STEP_FACE_1  (1 nodes)"));
        assert!(rows.contains(&"SetButton_[2] [N] STEP_FACE_1  (1 nodes)"));
        assert_eq!(
            rows.iter().any(|row| row.contains("STEP_SOLID")),
            name.as_str() == "SetsListContainer"
        );
    }
}

#[test]
fn analysis_shell_is_limited_to_analysis_pages() {
    let pages = SidebarPageContent::analysis();

    assert!(!pages.contains(SidebarPage::Model));
    assert!(!pages.contains(SidebarPage::Contact));
    assert!(pages.contains(SidebarPage::Loads));
    assert!(pages.contains(SidebarPage::Materials));
    assert!(pages.contains(SidebarPage::Solve));
    assert!(!pages.contains(SidebarPage::Results));
}

#[test]
fn removing_a_grouped_mpc_keeps_unrelated_equations_intact() {
    let mut equations = vec![
        MpcEquation::new("SPIDER_1_U1", 0.0, Vec::new()).with_group("SPIDER_1"),
        MpcEquation::new("SPIDER_1_U2", 0.0, Vec::new()).with_group("SPIDER_1"),
        MpcEquation::new("INDEPENDENT", 0.0, Vec::new()),
    ];

    assert_eq!(remove_mpc_equation_or_group(&mut equations, 0), 2);
    assert_eq!(equations.len(), 1);
    assert_eq!(equations[0].name, "INDEPENDENT");
    assert_eq!(remove_mpc_equation_or_group(&mut equations, 0), 1);
    assert!(equations.is_empty());
}

#[test]
fn pair_mpc_xyz_builds_three_grouped_equal_displacement_equations() {
    let equations = pair_mpc_equations("MPC_PAIR_1", (0, NodeId(10)), (1, NodeId(20)), 0).unwrap();

    assert_eq!(equations.len(), 3);
    for (index, equation) in equations.iter().enumerate() {
        let dof = index as u8 + 1;
        assert_eq!(equation.group.as_deref(), Some("MPC_PAIR_1"));
        assert!(equation.is_valid());
        assert_eq!(equation.terms.len(), 2);
        assert_eq!(equation.terms[0].mesh_index, 0);
        assert_eq!(equation.terms[0].node, NodeId(10));
        assert_eq!(equation.terms[0].dof, dof);
        assert_eq!(equation.terms[0].coefficient, 1.0);
        assert_eq!(equation.terms[1].mesh_index, 1);
        assert_eq!(equation.terms[1].node, NodeId(20));
        assert_eq!(equation.terms[1].dof, dof);
        assert_eq!(equation.terms[1].coefficient, -1.0);
    }
}

#[test]
fn pair_mpc_single_dof_and_name_generation_are_collision_safe() {
    let equations = pair_mpc_equations("MPC_PAIR_2", (0, NodeId(1)), (0, NodeId(2)), 2).unwrap();
    assert_eq!(equations.len(), 1);
    assert_eq!(equations[0].name, "MPC_PAIR_2_UY");
    assert_eq!(equations[0].terms[0].dof, 2);

    let mut setup = AnalysisSetup::default();
    setup
        .mpc_equations
        .push(MpcEquation::new("MPC_PAIR_1_UX", 0.0, Vec::new()).with_group("MPC_PAIR_1"));
    setup
        .mpc_equations
        .push(MpcEquation::new("MPC_PAIR_2_UZ", 0.0, Vec::new()));
    assert_eq!(next_mpc_pair_name(&setup), "MPC_PAIR_3");
}

#[test]
fn part_position_controls_are_shared_by_model_and_contact() {
    let pages = SidebarPageContent::part_position();

    assert!(pages.contains(SidebarPage::Model));
    assert!(pages.contains(SidebarPage::Contact));
    assert!(!pages.contains(SidebarPage::Loads));
    assert!(page_supports_part_position(SidebarPage::Model));
    assert!(page_supports_part_position(SidebarPage::Contact));
    assert!(!page_supports_part_position(SidebarPage::Materials));
}

#[test]
fn viewport_tools_are_limited_to_their_workflow_pages() {
    assert!(page_supports_tool(
        SidebarPage::Contact,
        ViewportTool::Assembly
    ));
    assert!(!page_supports_tool(
        SidebarPage::Loads,
        ViewportTool::Assembly
    ));
    assert!(page_supports_tool(
        SidebarPage::Loads,
        ViewportTool::LoadDirection
    ));
    assert!(!page_supports_tool(
        SidebarPage::Model,
        ViewportTool::LoadDirection
    ));
}

#[test]
fn contact_measurement_sync_preserves_part_position_input() {
    let mut measurement = MeasurementBoxState::default();
    measurement.begin_assembly_translation(0, Vec3::X);

    let mut app = App::new();
    crate::widget_test_input::enable_bsn(&mut app);
    app.insert_resource(SidebarPage::Contact);
    app.insert_resource(ViewportTool::Assembly);
    app.init_resource::<ContactDefinitionSettings>();
    app.insert_resource(measurement);
    app.add_systems(Update, sync_contact_measurement_box);
    app.update();

    assert!(matches!(
        app.world().resource::<MeasurementBoxState>().target,
        Some(MeasurementTarget::AssemblyTranslation { .. })
    ));
}

#[test]
fn contact_measurement_sync_preserves_exact_mpc_input() {
    let mut measurement = MeasurementBoxState::default();
    measurement.begin_mpc_coefficient(2, 4, -0.5);

    let mut app = App::new();
    crate::widget_test_input::enable_bsn(&mut app);
    app.insert_resource(SidebarPage::Contact);
    app.insert_resource(ViewportTool::Selection);
    app.init_resource::<ContactDefinitionSettings>();
    app.insert_resource(measurement);
    app.add_systems(Update, sync_contact_measurement_box);
    app.update();

    assert!(matches!(
        app.world().resource::<MeasurementBoxState>().target,
        Some(MeasurementTarget::MpcCoefficient {
            equation: 2,
            term: 4
        })
    ));
}

#[test]
fn single_page_masks_do_not_leak_to_other_pages() {
    let all_pages = [
        SidebarPage::Model,
        SidebarPage::Contact,
        SidebarPage::Loads,
        SidebarPage::Materials,
        SidebarPage::Solve,
        SidebarPage::Results,
    ];

    for selected in all_pages {
        let content = SidebarPageContent::page(selected);
        for candidate in all_pages {
            assert_eq!(content.contains(candidate), selected == candidate);
        }
    }
}

#[test]
fn inactive_sidebar_pages_are_removed_from_layout() {
    let contact = SidebarPageContent::page(SidebarPage::Contact);

    assert_eq!(
        sidebar_page_display(contact, SidebarPage::Contact),
        Display::Flex
    );
    assert_eq!(
        sidebar_page_display(contact, SidebarPage::Model),
        Display::None
    );
}

#[test]
fn selection_targets_follow_the_active_workflow() {
    let model = selection_context_for_page(SidebarPage::Model);
    assert_eq!(model.levels.len(), 4);

    let contact = selection_context_for_page(SidebarPage::Contact);
    assert_eq!(
        contact.levels,
        &[
            SelectionLevel::Node,
            SelectionLevel::Face,
            SelectionLevel::Element,
        ]
    );
    assert_eq!(contact.preferred, SelectionLevel::Node);

    let loads = selection_context_for_page(SidebarPage::Loads);
    assert!(loads.levels.contains(&SelectionLevel::Node));
    assert!(!loads.levels.contains(&SelectionLevel::Edge));

    let materials = selection_context_for_page(SidebarPage::Materials);
    assert!(materials.levels.is_empty()); // object-first workflow has its own picker
    assert!(page_supports_tool(SidebarPage::Materials, ViewportTool::MaterialAssignment));
    assert!(!page_supports_tool(SidebarPage::Contact, ViewportTool::MaterialAssignment));

    assert!(
        selection_context_for_page(SidebarPage::Solve)
            .levels
            .is_empty()
    );
    assert!(
        selection_context_for_page(SidebarPage::Results)
            .levels
            .is_empty()
    );
}

fn face_editor_app() -> App {
    use crate::{
        bc_loads_ui::{
            ActiveLoadEditor, SelectedDloadKind, SelectedLoadDirection, apply_dload_button_system,
            sync_load_measurement_box,
        },
        boundary_editor::{
            BoundaryLoadEditorState, apply_constraint_button_system, update_apply_constraint_label,
            update_dload_exact_field_visibility,
        },
        contact_ui::{capture_contact_side_button_system, update_contact_draft_status},
        face_editor::{FaceEditorRequest, open_from_selected_faces, reveal_opened_editor},
        material_assignment::{MaterialViewportHover, material_assignment_tool},
        material_library::MaterialLibraryState,
        materials_ui::{
            MaterialFaceSource, SelectedEgrp, SelectedMaterialForSection, SelectedSectionType,
            add_section_button_system, egrp_select_button_system, material_select_button_system,
            rebuild_section_def_panel, update_material_workflow,
        },
        selection_ui::{rebuild_sets_list, update_selection_context, update_selection_info_text},
        step_import::StepImport,
        surface_group_editor::update_surface_group_editor,
    };
    use bevy::prelude::*;
    use bevy::ui_widgets::ScrollAreaPlugin;
    use fem_core::{ContactCandidateState, SelectionFilter};
    use visualization::MpcPairDraftPreview;

    let mut app = App::new();
    crate::widget_test_input::enable_bsn(&mut app);
    app.init_asset::<Font>()
        .init_asset::<Image>()
        .init_resource::<bevy::feathers::controls::UnitsRegistry>()
        .init_resource::<bevy::feathers::theme::UiTheme>()
        .init_resource::<bevy::input_focus::InputFocus>();
    crate::button_interaction::register(&mut app);
    let demo_part = || {
        let mut mesh = FemMesh::demo_hex8();
        for node in &mut mesh.nodes {
            node.id.0 += 1;
        }
        for element in &mut mesh.elements {
            element.id.0 += 1;
            for node in &mut element.nodes {
                node.0 += 1;
            }
        }
        mesh
    };
    let mut model = FemModel::single_mesh("Housing", demo_part());
    model.add_mesh("Cover", demo_part());
    app.insert_resource(model)
        .insert_resource(SelectionFilter {
            level: SelectionLevel::Face,
        })
        .init_resource::<bevy::picking::events::PointerState>()
        .init_resource::<bevy::input::mouse::MouseScrollPixelsPerLine>()
        .init_resource::<FaceEditorRequest>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<FemModelVersion>()
        .init_resource::<MaterialFaceSource>()
        .init_resource::<MaterialLibraryState>()
        .init_resource::<MaterialViewportHover>()
        .init_resource::<HoverPreviewTargets>()
        .init_resource::<SelectedEgrp>()
        .init_resource::<SelectedMaterialForSection>()
        .init_resource::<SelectedSectionType>()
        .init_resource::<SidebarPage>()
        .init_resource::<ViewportTool>()
        .init_resource::<StepImport>()
        .init_resource::<SelectionState>()
        .init_resource::<HoverResult>()
        .init_resource::<MeasurementBoxState>()
        .init_resource::<SelectedDloadKind>()
        .init_resource::<SelectedLoadDirection>()
        .init_resource::<ActiveLoadEditor>()
        .init_resource::<BoundaryLoadEditorState>()
        .init_resource::<AnalysisSetup>()
        .init_resource::<ContactCandidateState>()
        .init_resource::<ContactDefinitionSettings>()
        .init_resource::<ContactDraftPreview>()
        .init_resource::<MpcPairDraftPreview>()
        .add_plugins(ScrollAreaPlugin)
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn(Node::default()).with_children(|panes| {
                panes
                    .spawn(Node::default())
                    .with_children(super::spawn_sidebar_navigation);
                panes
                    .spawn(Node::default())
                    .with_children(super::spawn_sidebar_content);
            });
        })
        .add_systems(
            Update,
            (
                open_from_selected_faces,
                super::sidebar_page_button_system,
                super::update_sidebar_page_visibility,
                update_selection_context,
                material_assignment_tool,
                capture_contact_side_button_system,
                update_selection_info_text,
                update_surface_group_editor,
                rebuild_sets_list,
                update_contact_draft_status,
                sync_load_measurement_box,
                update_dload_exact_field_visibility,
                apply_dload_button_system,
                apply_constraint_button_system,
                update_apply_constraint_label,
                egrp_select_button_system,
                material_select_button_system,
                rebuild_section_def_panel,
                add_section_button_system,
                update_material_workflow,
            )
                .chain(),
        )
        .add_systems(
            PostUpdate,
            (
                reveal_opened_editor,
                crate::setup_checklist::update,
                crate::panel_context::update,
                crate::workflow::reveal,
                crate::workflow::update.after(crate::setup_checklist::update),
                crate::setup_checklist::reveal_settings,
            ),
        );
    app.update();
    app
}

fn named_entity(app: &mut App, expected: &str) -> bevy::prelude::Entity {
    use bevy::prelude::*;

    app.world_mut()
        .query::<(Entity, &Name)>()
        .iter(app.world())
        .find_map(|(entity, name)| (name.as_str() == expected).then_some(entity))
        .unwrap_or_else(|| panic!("Missing UI node {expected}"))
}

fn press_face_editor_button(app: &mut App, name: &str) {
    use bevy::{
        camera::NormalizedRenderTarget,
        picking::{
            backend::HitData,
            events::{Pointer, PointerPress},
            pointer::{Location, PointerButton, PointerId},
        },
        prelude::*,
    };

    let entity = named_entity(app, name);
    app.world_mut()
        .entity_mut(entity)
        .insert(InheritedVisibility::VISIBLE);
    app.world_mut().write_message(PointerPress {
        entity,
        pointer: Pointer::new(
            PointerId::Mouse,
            Location {
                target: NormalizedRenderTarget::None {
                    width: 1280,
                    height: 720,
                },
                position: Vec2::ZERO,
            },
        ),
        button: PointerButton::Primary,
        hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None),
        count: 1,
    });
    app.update();
}

fn prepare_face_editor_scroll(app: &mut App, apply: &str) -> bevy::prelude::Entity {
    use bevy::{prelude::*, ui::UiGlobalTransform};

    let pane = named_entity(app, "PanelScrollArea");
    let apply = named_entity(app, apply);
    for (entity, height, content_height, y) in
        [(pane, 200.0, 900.0, 100.0), (apply, 24.0, 24.0, 500.0)]
    {
        let mut computed = app.world_mut().get_mut::<ComputedNode>(entity).unwrap();
        computed.size = Vec2::new(300.0, height);
        computed.content_size = Vec2::new(300.0, content_height);
        computed.inverse_scale_factor = 1.0;
        app.world_mut()
            .entity_mut(entity)
            .insert(UiGlobalTransform::from_xy(150.0, y));
    }
    pane
}

#[test]
fn workflow_hint_tracks_setup_errors_and_opens_the_corresponding_editor() {
    use bevy::prelude::Text;
    use fem_core::SectionKind;
    let mut app = face_editor_app();
    let status = named_entity(&mut app, "WorkflowStatus");
    let message = |app: &App| app.world().get::<Text>(status).unwrap().0.clone();
    assert_eq!(message(&app), "Not set\nMaterial missing");
    app.init_resource::<crate::workspace_panes::PaneState>();
    app.world_mut().resource_mut::<crate::workspace_panes::PaneState>().folded[1] = true;
    press_face_editor_button(&mut app, "WorkflowNext");
    assert_eq!(*app.world().resource::<SidebarPage>(), SidebarPage::Materials);
    assert!(!app.world().resource::<crate::workspace_panes::PaneState>().folded[1]);
    {
        let mut setup = app.world_mut().resource_mut::<AnalysisSetup>();
        setup.add_material("STEEL", Some(210e9), Some(0.3), None);
        setup.add_section(0, "STEEL", None, SectionKind::Solid);
        setup.add_section(1, "UNKNOWN", None, SectionKind::Solid);
    }
    app.update();
    assert_eq!(message(&app), "Error\nInvalid material");
    app.world_mut().resource_mut::<AnalysisSetup>().sections[1].material_name = "STEEL".into();
    app.update();
    assert_eq!(message(&app), "Warning\nNo constraints");
    press_face_editor_button(&mut app, "WorkflowNext");
    assert_eq!(*app.world().resource::<SidebarPage>(), SidebarPage::Loads);
    app.world_mut().resource_mut::<AnalysisSetup>().add_constraint(0, vec![NodeId(1)], 1, 3, 0.);
    app.update();
    assert_eq!(message(&app), "Warning\nNo applied load");
    app.world_mut().resource_mut::<AnalysisSetup>().boundary_conditions[0].value = 1.;
    app.update();
    assert_eq!(message(&app), "Current\nSetup");
    *app.world_mut().resource_mut::<SidebarPage>() = SidebarPage::Results;
    app.update();
    assert_eq!(message(&app), "Not set\nNo results");
}

#[test]
fn checklist_tracks_partial_assignments_and_links_to_existing_editors() {
    use bevy::prelude::{ChildOf, Node, Text, Vec2};
    use bevy::ui::ScrollPosition;
    use fem_core::{FemElementSet, SectionKind};

    let mut app = face_editor_app();
    let navigation = named_entity(&mut app, "SidebarNavigation");
    let checklist = named_entity(&mut app, "SetupChecklist");
    assert_eq!(
        app.world().get::<ChildOf>(checklist).unwrap().parent(),
        navigation
    );
    let materials = named_entity(&mut app, "ChecklistMaterialsStatus");
    let conditions = named_entity(&mut app, "ChecklistBoundaryConditionsStatus");
    let loads = named_entity(&mut app, "ChecklistLoadsStatus");
    assert_eq!(
        app.world().get::<Text>(materials).unwrap().0,
        "Not set · 2 unassigned elements\nHousing, Cover"
    );
    for status in [conditions, loads] {
        assert_eq!(app.world().get::<Text>(status).unwrap().0, "Not set");
    }

    {
        let mut model = app.world_mut().resource_mut::<FemModel>();
        let mesh = &mut model.meshes[0];
        let mut second = mesh.elements[0].clone();
        second.id = ElementId(2);
        mesh.elements.push(second);
        mesh.element_sets.push(FemElementSet {
            name: "PATCH".into(),
            elements: vec![ElementId(1)],
        });
    }
    {
        let mut setup = app.world_mut().resource_mut::<AnalysisSetup>();
        setup.add_material("STEEL", Some(210e9), Some(0.3), None);
        setup.add_section(0, "STEEL", Some("PATCH".into()), SectionKind::Solid);
        setup.add_section(1, "UNDEFINED", None, SectionKind::Solid);
        setup.add_constraint(0, vec![NodeId(1)], 1, 3, 0.0);
        setup.add_load(1, &[NodeId(1), NodeId(2)], 2, 100.0);
    }
    app.update();
    assert_eq!(
        app.world().get::<Text>(materials).unwrap().0,
        "Error · 1 unassigned · 1 invalid\nHousing, Cover"
    );
    assert_eq!(app.world().get::<Text>(conditions).unwrap().0, "1 defined");
    assert_eq!(
        app.world().get::<Text>(loads).unwrap().0,
        "2 nodal · 0 distributed"
    );

    {
        let mut setup = app.world_mut().resource_mut::<AnalysisSetup>();
        setup.add_section(0, "STEEL", None, SectionKind::Solid);
        setup.sections[1].material_name = "STEEL".into();
    }
    app.update();
    assert_eq!(
        app.world().get::<Text>(materials).unwrap().0,
        "All 3 elements assigned"
    );

    for (origin, button, expected_page, anchor) in [
        (
            SidebarPage::Solve,
            "ChecklistMaterials",
            SidebarPage::Materials,
            "SectionDefEgrpRow",
        ),
        (
            SidebarPage::Materials,
            "ChecklistBoundaryConditions",
            SidebarPage::Loads,
            "ApplyConstraintButton",
        ),
        (
            SidebarPage::Loads,
            "ChecklistLoads",
            SidebarPage::Loads,
            "ApplyLoadButton",
        ),
    ] {
        *app.world_mut().resource_mut::<SidebarPage>() = origin;
        app.update();
        let pane = prepare_face_editor_scroll(&mut app, anchor);
        let left_offset = Vec2::new(0.0, 40.0);
        app.world_mut()
            .entity_mut(navigation)
            .insert(ScrollPosition(left_offset));
        press_face_editor_button(&mut app, button);
        assert_eq!(
            app.world().get::<ScrollPosition>(navigation).unwrap().0,
            left_offset
        );
        assert_eq!(*app.world().resource::<SidebarPage>(), expected_page);
        assert!(app.world().get::<ScrollPosition>(pane).unwrap().0.y > 0.0);
    }
    *app.world_mut().resource_mut::<SidebarPage>() = SidebarPage::Results;
    app.update();
    assert_eq!(app.world().get::<Node>(checklist).unwrap().display, Display::None);
}

#[test]
fn checklist_contact_opens_definition_and_counts_only_saved_pairs() {
    use bevy::{
        prelude::{Text, TextColor},
        ui::ScrollPosition,
    };

    let mut app = face_editor_app();
    let contact = named_entity(&mut app, "ChecklistContactStatus");
    let boundary = named_entity(&mut app, "ChecklistBoundaryConditionsStatus");
    assert_eq!(app.world().get::<Text>(contact).unwrap().0, "None defined");
    assert_ne!(
        app.world().get::<TextColor>(contact),
        app.world().get::<TextColor>(boundary)
    );

    *app.world_mut().resource_mut::<SidebarPage>() = SidebarPage::Solve;
    app.update();
    let pane = prepare_face_editor_scroll(&mut app, "FinalizeContactButton");
    press_face_editor_button(&mut app, "ChecklistContact");
    assert_eq!(*app.world().resource::<SidebarPage>(), SidebarPage::Contact);
    assert!(app.world().get::<ScrollPosition>(pane).unwrap().0.y > 0.0);

    let surface = |mesh_index: usize| ContactDraftSurface {
        mesh_index,
        surfaces: vec![
            app.world().resource::<FemModel>().meshes[mesh_index].cached_boundary_faces()[0]
                .element_face_ref()
                .unwrap(),
        ],
    };
    let draft = ContactDraftPreview {
        master: Some(surface(0)),
        slave: Some(ContactDraftSlave::Surface(surface(1))),
        active: true,
    };
    app.insert_resource(draft.clone());
    app.update();
    assert_eq!(app.world().get::<Text>(contact).unwrap().0, "None defined");

    create_contact_from_draft(
        &mut app.world_mut().resource_mut::<FemModel>(),
        &draft,
        ContactPairKind::SurfaceSurface,
        fem_core::ContactType::Tied,
        0.0,
        None,
    )
    .unwrap();
    app.update();
    assert_eq!(
        app.world().get::<Text>(contact).unwrap().0,
        "1 pair defined"
    );

    app.world_mut().resource_mut::<FemModel>().contacts.clear();
    app.update();
    assert_eq!(app.world().get::<Text>(contact).unwrap().0, "None defined");
}

#[test]
fn blocked_export_and_run_reveal_input_errors_and_link_to_the_editors() {
    use crate::preflight_ui;
    use crate::solver_runner::{FrontistrRunState, run_frontistr_button_system};
    use bevy::{prelude::*, ui::ScrollPosition};
    use fem_core::SectionKind;

    let mut app = face_editor_app();
    app.init_resource::<FrontistrRunState>()
        .init_resource::<MeshLoadStatus>()
        .add_systems(
            Update,
            (
                crate::project_io::export_button_system,
                run_frontistr_button_system,
            )
                .chain(),
        )
        .add_systems(
            PostUpdate,
            (preflight_ui::update, preflight_ui::reveal).chain(),
        );
    {
        let mut setup = app.world_mut().resource_mut::<AnalysisSetup>();
        for missing_node in 100..107 {
            setup.add_constraint(0, vec![NodeId(missing_node)], 1, 3, 0.0);
        }
        setup.add_section(1, "UNDEFINED_STEEL", None, SectionKind::Solid);
    }
    *app.world_mut().resource_mut::<SidebarPage>() = SidebarPage::Solve;
    app.update();

    let pane = prepare_face_editor_scroll(&mut app, "PreflightPanel");
    let panel = named_entity(&mut app, "PreflightPanel");
    let details = named_entity(&mut app, "PreflightDetails");
    let materials = named_entity(&mut app, "PreflightMaterials");
    let constraints = named_entity(&mut app, "PreflightConstraints");
    let loads = named_entity(&mut app, "PreflightLoads");
    assert_eq!(
        app.world().get::<Node>(panel).unwrap().display,
        Display::None
    );
    for action in ["ExportButton", "RunFrontistrButton"] {
        app.world_mut().get_mut::<ScrollPosition>(pane).unwrap().0.y = 0.0;
        press_face_editor_button(&mut app, action);
        assert_eq!(
            app.world().get::<Node>(panel).unwrap().display,
            Display::Flex
        );
        assert!(app.world().get::<ScrollPosition>(pane).unwrap().0.y > 0.0);
        let text = &app.world().get::<Text>(details).unwrap().0;
        assert!(text.contains("BC[7]"));
        assert!(text.contains("references missing material UNDEFINED_STEEL"));
        assert_eq!(
            app.world().get::<Node>(materials).unwrap().display,
            Display::Flex
        );
        assert_eq!(
            app.world().get::<Node>(constraints).unwrap().display,
            Display::Flex
        );
        assert_eq!(
            app.world().get::<Node>(loads).unwrap().display,
            Display::None
        );
        assert!(
            app.world()
                .resource::<FrontistrRunState>()
                .project()
                .is_none()
        );
    }

    prepare_face_editor_scroll(&mut app, "SectionDefEgrpRow");
    press_face_editor_button(&mut app, "PreflightMaterials");
    assert_eq!(
        *app.world().resource::<SidebarPage>(),
        SidebarPage::Materials
    );
    assert!(app.world().get::<ScrollPosition>(pane).unwrap().0.y > 0.0);
    app.world_mut().resource_mut::<AnalysisSetup>().clear();
    *app.world_mut().resource_mut::<SidebarPage>() = SidebarPage::Solve;
    app.update();
    assert_eq!(
        app.world().get::<Node>(panel).unwrap().display,
        Display::None
    );
}

#[test]
fn selected_faces_open_fixed_constraint_editor_and_apply_to_their_nodes() {
    use crate::bc_loads_ui::ActiveLoadEditor;
    use crate::boundary_editor::{ApplyConstraintLabel, BoundaryLoadEditorState};
    use crate::face_editor::FaceEditorText;
    use bevy::{prelude::*, ui::ScrollPosition};
    use fem_core::{FaceId, SelectionFilter};
    use std::collections::BTreeSet;

    let mut app = face_editor_app();
    let shortcut = named_entity(&mut app, "OpenFaceFixedConstraint");
    assert_eq!(
        app.world().get::<Node>(shortcut).unwrap().display,
        Display::None
    );

    let targets = vec![
        FemEntityRef::new(0, FemEntityId::Face(FaceId(0))),
        FemEntityRef::new(0, FemEntityId::Face(FaceId(1))),
        FemEntityRef::new(1, FemEntityId::Face(FaceId(0))),
    ];
    app.world_mut().resource_mut::<SelectionFilter>().level = SelectionLevel::Face;
    app.world_mut().resource_mut::<SelectionState>().targets = targets.clone();
    app.update();
    assert_eq!(
        app.world().get::<Node>(shortcut).unwrap().display,
        Display::Flex
    );

    let pane = prepare_face_editor_scroll(&mut app, "ApplyConstraintButton");
    *app.world_mut().resource_mut::<ActiveLoadEditor>() = ActiveLoadEditor::Distributed;
    app.world_mut()
        .resource_mut::<BoundaryLoadEditorState>()
        .constraint_values = [2.0; 6];
    press_face_editor_button(&mut app, "OpenFaceFixedConstraint");
    assert_eq!(*app.world().resource::<SidebarPage>(), SidebarPage::Loads);
    assert_eq!(
        *app.world().resource::<ActiveLoadEditor>(),
        ActiveLoadEditor::None
    );
    assert_eq!(app.world().resource::<SelectionState>().targets, targets);
    assert_eq!(
        app.world().resource::<SelectionFilter>().level,
        SelectionLevel::Face
    );
    assert_eq!(app.world().get::<ScrollPosition>(pane).unwrap().0.y, 312.0);
    assert!(
        app.world()
            .resource::<AnalysisSetup>()
            .boundary_conditions
            .is_empty()
    );

    let draft = app.world().resource::<BoundaryLoadEditorState>();
    assert_eq!(
        draft.constraint_enabled,
        [true, true, true, false, false, false]
    );
    assert_eq!(&draft.constraint_values[..3], &[0.0; 3]);

    let apply = named_entity(&mut app, "ApplyConstraintButton");
    let parent = app.world().get::<ChildOf>(apply).unwrap().parent();
    assert!(
        app.world()
            .get::<Children>(parent)
            .unwrap()
            .iter()
            .any(|child| {
                matches!(
                    app.world().get::<FaceEditorText>(child),
                    Some(FaceEditorText::Targets)
                ) && app.world().get::<Text>(child).unwrap().0
                    == "Housing · Face IDs 0–1\nCover · Face IDs 0"
            })
    );
    let label = app
        .world_mut()
        .query_filtered::<&Text, With<ApplyConstraintLabel>>()
        .single(app.world())
        .unwrap();
    assert_eq!(label.0, "Apply 3 DOF to 10 nodes");

    press_face_editor_button(&mut app, "ApplyConstraintButton");
    let model = app.world().resource::<FemModel>();
    let conditions = &app.world().resource::<AnalysisSetup>().boundary_conditions;
    assert_eq!(conditions.len(), 6);
    for (part, conditions) in conditions.chunks_exact(3).enumerate() {
        let boundary = model.meshes[part].cached_boundary_faces();
        let face_count = if part == 0 { 2 } else { 1 };
        let nodes = boundary[..face_count]
            .iter()
            .flat_map(|face| face.nodes.iter().copied())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        for (condition, dof) in conditions.iter().zip(1..=3) {
            assert_eq!(condition.mesh_index, part);
            assert_eq!(condition.nodes, nodes);
            assert_eq!(
                (condition.dof_start, condition.dof_end, condition.value),
                (dof, dof, 0.0)
            );
            assert!(condition.rotation_center.is_none());
        }
    }

    // Export the constraints applied by the face editor and read the real
    // project inputs back. Both parts start with the same local node IDs.
    let dir = tempfile::tempdir().unwrap();
    let setup = app.world().resource::<AnalysisSetup>();
    let summary = hecmw::write_frontistr_project(dir.path(), "fixed_faces", model, setup).unwrap();
    assert_eq!(summary.part_count, 2);
    let project = hecmw::load_mesh_project(dir.path().join("fixed_faces.msh")).unwrap();
    assert!(
        project.import_issues.is_empty(),
        "{:?}",
        project.import_issues
    );
    let control =
        hecmw::load_cnt_file(dir.path().join("fixed_faces.cnt"), &project.mesh, 0).unwrap();
    assert!(
        control.import_issues.is_empty(),
        "{:?}",
        control.import_issues
    );

    // Housing contributes nodes 1–6. Cover's local nodes 1–4 have an offset of 9.
    let expected = (1..=6)
        .chain(10..=13)
        .flat_map(|node| (1..=3).map(move |dof| (NodeId(node), dof)))
        .collect::<BTreeSet<_>>();
    let mut applied = BTreeSet::new();
    for constraint in &control.boundary_conditions {
        assert_eq!(constraint.value, 0.0);
        assert!(constraint.rotation_center.is_none());
        for &node in &constraint.nodes {
            for dof in constraint.dof_start..=constraint.dof_end {
                assert!(
                    applied.insert((node, dof)),
                    "duplicate constraint on {node:?}, DOF {dof}"
                );
            }
        }
    }
    assert_eq!(applied, expected);

    app.world_mut().resource_mut::<SelectionFilter>().level = SelectionLevel::Node;
    app.world_mut().resource_mut::<SelectionState>().targets =
        vec![FemEntityRef::new(1, FemEntityId::Node(NodeId(7)))];
    app.update();
    assert_eq!(
        app.world().get::<Node>(shortcut).unwrap().display,
        Display::None
    );
    press_face_editor_button(&mut app, "ApplyConstraintButton");
    let constraints = &app.world().resource::<AnalysisSetup>().boundary_conditions;
    assert_eq!(constraints.len(), 9);
    assert!(
        constraints[6..]
            .iter()
            .all(|bc| bc.mesh_index == 1 && bc.nodes == [NodeId(7)])
    );
}

#[test]
fn selected_faces_open_existing_pressure_editor_and_apply_to_each_part() {
    use crate::bc_loads_ui::{ActiveLoadEditor, SelectedDloadKind};
    use crate::face_editor::FaceEditorText;
    use bevy::{prelude::*, ui::ScrollPosition};
    use fem_core::{DistributedLoadKind, DistributedLoadTarget, FaceId};

    let mut app = face_editor_app();
    let pressure = named_entity(&mut app, "OpenFacePressure");
    let contact = named_entity(&mut app, "OpenFaceContact");
    assert_eq!(
        app.world().get::<Node>(pressure).unwrap().display,
        Display::None
    );

    let targets = vec![
        FemEntityRef::new(0, FemEntityId::Face(FaceId(0))),
        FemEntityRef::new(1, FemEntityId::Face(FaceId(0))),
    ];
    app.world_mut().resource_mut::<SelectionState>().targets = targets.clone();
    *app.world_mut().resource_mut::<SelectedDloadKind>() = SelectedDloadKind::Gravity;
    app.update();
    assert_eq!(
        app.world().get::<Node>(pressure).unwrap().display,
        Display::Flex
    );
    assert_eq!(
        app.world().get::<Node>(contact).unwrap().display,
        Display::None
    );

    let pane = prepare_face_editor_scroll(&mut app, "ApplyDloadButton");

    press_face_editor_button(&mut app, "OpenFacePressure");
    assert_eq!(*app.world().resource::<SidebarPage>(), SidebarPage::Loads);
    assert_eq!(
        *app.world().resource::<SelectedDloadKind>(),
        SelectedDloadKind::Pressure
    );
    assert_eq!(
        *app.world().resource::<ActiveLoadEditor>(),
        ActiveLoadEditor::Distributed
    );
    assert!(matches!(
        app.world().resource::<MeasurementBoxState>().target,
        Some(MeasurementTarget::SliderValue {
            label: "Pressure",
            ..
        })
    ));
    assert_eq!(app.world().resource::<SelectionState>().targets, targets);
    assert_eq!(app.world().get::<ScrollPosition>(pane).unwrap().0.y, 312.0);
    assert!(
        app.world()
            .resource::<AnalysisSetup>()
            .distributed_loads
            .is_empty()
    );
    assert!(
        app.world_mut()
            .query::<(&FaceEditorText, &Text)>()
            .iter(app.world())
            .any(|(kind, text)| matches!(kind, FaceEditorText::Targets)
                && text.0 == "Housing · Face IDs 0\nCover · Face IDs 0")
    );

    press_face_editor_button(&mut app, "ApplyDloadButton");
    let loads = &app.world().resource::<AnalysisSetup>().distributed_loads;
    assert_eq!(loads.len(), 2);
    for (index, load) in loads.iter().enumerate() {
        assert_eq!(load.kind, DistributedLoadKind::Pressure);
        assert_eq!(load.mesh_index, index);
        let expected = app.world().resource::<FemModel>().meshes[index].cached_boundary_faces()[0]
            .element_face_ref()
            .unwrap();
        assert_eq!(load.target, DistributedLoadTarget::Faces(vec![expected]));
    }
}

#[test]
fn right_pane_tracks_targets_and_analysis_without_losing_drafts() {
    use bevy::prelude::Node;
    use fem_core::{AnalysisType, FaceId};
    use crate::boundary_editor::BoundaryLoadEditorState;
    let mut app = face_editor_app();
    let visible = |app: &mut App, name: &str| {
        let id = named_entity(app, name);
        app.world().get::<Node>(id).unwrap().display != Display::None
    };
    let select = |app: &mut App, target| {
        app.world_mut().resource_mut::<SelectionState>().targets = vec![FemEntityRef::new(0, target)];
        app.update();
    };
    *app.world_mut().resource_mut::<SidebarPage>() = SidebarPage::Loads;
    select(&mut app, FemEntityId::Node(NodeId(1)));
    assert!(visible(&mut app, "ContextConstraints"));
    assert!(visible(&mut app, "ContextNodal"));
    assert!(visible(&mut app, "MakeNodeGroupButton"));
    assert!(!visible(&mut app, "DloadPanel"));
    assert!(!visible(&mut app, "SolveOutputSettings"));
    app.world_mut().resource_mut::<BoundaryLoadEditorState>().pressure = 17.5;
    select(&mut app, FemEntityId::Element(ElementId(1)));
    assert!(!visible(&mut app, "ContextConstraints"));
    assert!(!visible(&mut app, "ContextNodal"));
    assert!(visible(&mut app, "DloadPanel"));
    assert!(visible(&mut app, "MakeElementGroupButton"));
    assert!(!visible(&mut app, "MakeNodeGroupButton"));
    select(&mut app, FemEntityId::Face(FaceId(0)));
    assert!(visible(&mut app, "ContextConstraints"));
    assert!(!visible(&mut app, "ContextNodal"));
    assert!(visible(&mut app, "OpenFacePressure"));
    assert!(!visible(&mut app, "OpenFaceContact"));
    let change = |app: &mut App, kind| {
        app.world_mut().resource_mut::<AnalysisSetup>().solver.analysis_type = kind;
        app.update();
    };
    change(&mut app, AnalysisType::Heat);
    assert!(!visible(&mut app, "OpenFacePressure"));
    assert!(!visible(&mut app, "OpenFaceFixedConstraint"));
    assert!(visible(&mut app, "ContextHeat"));
    assert!(!visible(&mut app, "ContextConstraints"));
    assert!(!visible(&mut app, "DloadPanel"));
    change(&mut app, AnalysisType::Frequency);
    assert!(visible(&mut app, "ContextFrequency"));
    assert!(visible(&mut app, "ContextConstraints"));
    assert!(!visible(&mut app, "DloadPanel"));
    change(&mut app, AnalysisType::Eigen);
    assert!(visible(&mut app, "OpenFaceFixedConstraint"));
    assert!(!visible(&mut app, "OpenFacePressure"));
    assert!(!visible(&mut app, "ContextFrequency"));
    change(&mut app, AnalysisType::NlStatic);
    assert!(visible(&mut app, "OpenFaceContact"));
    assert!(visible(&mut app, "DloadPanel"));
    assert_eq!(app.world().resource::<BoundaryLoadEditorState>().pressure, 17.5);
    *app.world_mut().resource_mut::<SidebarPage>() = SidebarPage::Solve;
    app.update();
    assert!(visible(&mut app, "SolveOutputSettings"));
}

#[test]
fn selected_faces_open_contact_and_show_captured_face_ids() {
    use crate::contact_ui::ContactDraftStatusText;
    use bevy::prelude::{Text, With};
    use fem_core::FaceId;

    let mut app = face_editor_app();
    app.world_mut().resource_mut::<AnalysisSetup>().solver.analysis_type = fem_core::AnalysisType::NlStatic;
    let targets = vec![
        FemEntityRef::new(1, FemEntityId::Face(FaceId(3))),
        FemEntityRef::new(1, FemEntityId::Face(FaceId(4))),
    ];
    app.world_mut().resource_mut::<SelectionState>().targets = targets.clone();
    app.update();

    press_face_editor_button(&mut app, "OpenFaceContact");
    assert_eq!(*app.world().resource::<SidebarPage>(), SidebarPage::Contact);
    assert_eq!(
        app.world()
            .resource::<ContactDefinitionSettings>()
            .pair_kind,
        ContactPairKind::SurfaceSurface
    );
    assert_eq!(app.world().resource::<SelectionState>().targets, targets);
    let draft = app.world().resource::<ContactDraftPreview>();
    assert!(draft.master.is_none() && draft.slave.is_none());

    let status = |app: &mut App| {
        app.world_mut()
            .query_filtered::<&Text, With<ContactDraftStatusText>>()
            .single(app.world())
            .unwrap()
            .0
            .clone()
    };
    press_face_editor_button(&mut app, "CaptureContactMasterButton");
    assert!(app.world().resource::<SelectionState>().targets.is_empty());
    assert!(status(&mut app).contains("Master: Cover · Face IDs 3–4"));
    assert!(status(&mut app).contains("Master surface captured; select the slave surface"));

    app.world_mut().resource_mut::<SelectionState>().targets =
        vec![FemEntityRef::new(0, FemEntityId::Face(FaceId(1)))];
    press_face_editor_button(&mut app, "CaptureContactSlaveButton");
    assert!(app.world().resource::<FemModel>().contacts.is_empty());
    let captured = status(&mut app);
    assert!(captured.contains("Slave: Housing · Face IDs 1"));
    assert!(captured.contains("Master: Cover · Face IDs 3–4"));
    assert!(captured.contains("Both sides captured; create the contact pair"));

    let pending = ContactDraftSlave::Nodes {
        mesh_index: 0,
        nodes: vec![NodeId(1)],
    };
    app.world_mut().resource_mut::<ContactDraftPreview>().slave = Some(pending.clone());
    app.world_mut()
        .resource_mut::<ContactDefinitionSettings>()
        .pair_kind = ContactPairKind::NodeSurface;
    app.world_mut().resource_mut::<SelectionState>().targets = targets.clone();
    app.update();

    press_face_editor_button(&mut app, "OpenFaceContact");
    let contact = app.world().resource::<ContactDefinitionSettings>();
    assert_eq!(contact.pair_kind, ContactPairKind::NodeSurface);
    assert_eq!(contact.message, "Capture the selected faces as Master");
    assert_eq!(
        app.world().resource::<ContactDraftPreview>().slave,
        Some(pending)
    );
    assert_eq!(app.world().resource::<SelectionState>().targets, targets);
}

#[test]
fn selected_faces_open_existing_material_editor_with_part_and_group_targets() {
    use bevy::prelude::{Node, Text, With};
    use bevy::ui::ScrollPosition;
    use fem_core::{FaceId, FemElementSet};

    let mut app = face_editor_app();
    app.world_mut().resource_mut::<FemModel>().meshes[1]
        .element_sets
        .push(FemElementSet {
            name: "PATCH".into(),
            elements: vec![ElementId(1)],
        });
    app.world_mut()
        .resource_mut::<AnalysisSetup>()
        .add_material("STEEL", Some(210e9), Some(0.3), Some(7850.0));
    let cover_faces = vec![
        FemEntityRef::new(1, FemEntityId::Face(FaceId(3))),
        FemEntityRef::new(1, FemEntityId::Face(FaceId(4))),
    ];
    app.world_mut().resource_mut::<SelectionState>().targets = cover_faces.clone();
    app.update();

    let button = named_entity(&mut app, "OpenFaceMaterial");
    let status = named_entity(&mut app, "MaterialTargetStatus");
    let pane = prepare_face_editor_scroll(&mut app, "MaterialTargetStatus");
    assert_eq!(
        app.world().get::<Node>(button).unwrap().display,
        Display::Flex
    );
    press_face_editor_button(&mut app, "OpenFaceMaterial");

    assert_eq!(*app.world().resource::<SidebarPage>(), SidebarPage::Materials);
    assert_eq!(
        *app.world().resource::<ViewportTool>(),
        ViewportTool::MaterialAssignment
    );
    assert!(app.world().resource::<SelectionState>().targets.is_empty());
    assert!(app.world().get::<ScrollPosition>(pane).unwrap().0.y > 0.0);
    assert_eq!(
        app.world().get::<Text>(status).unwrap().0,
        "Selected faces: Cover · Face IDs 3–4\nAssignment target: [2] Cover / whole part"
    );
    assert!(app.world().resource::<AnalysisSetup>().sections.is_empty());

    press_face_editor_button(&mut app, "Assignment_1_GROUP_PATCH");
    assert_eq!(
        app.world().get::<Text>(status).unwrap().0,
        "Selected faces: Cover · Face IDs 3–4\nAssignment target: [2] Cover / PATCH"
    );
    press_face_editor_button(&mut app, "MatSel_STEEL");
    let confirmation = app
        .world_mut()
        .query_filtered::<&Text, With<crate::materials_ui::AddSectionLabel>>()
        .single(app.world())
        .unwrap();
    assert_eq!(confirmation.0, "Confirm: STEEL -> [2] Cover / PATCH");
    assert!(app.world().resource::<AnalysisSetup>().sections.is_empty());
    press_face_editor_button(&mut app, "AddSectionButton");
    let sections = &app.world().resource::<AnalysisSetup>().sections;
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].mesh_index, 1);
    assert_eq!(sections[0].element_set_name.as_deref(), Some("PATCH"));
    assert_eq!(sections[0].material_name, "STEEL");

    press_face_editor_button(&mut app, "Assignment_0_WHOLE");
    assert_eq!(
        app.world().get::<Text>(status).unwrap().0,
        "Assignment target: [1] Housing / whole part"
    );
    press_face_editor_button(&mut app, "Assignment_1_WHOLE");
    assert_eq!(
        app.world().get::<Text>(status).unwrap().0,
        "Assignment target: [2] Cover / whole part"
    );
}

#[test]
fn material_shortcut_requires_faces_from_one_part() {
    use crate::face_editor::FaceEditorText;
    use bevy::prelude::{Node, Text};
    use fem_core::FaceId;

    let mut app = face_editor_app();
    let button = named_entity(&mut app, "OpenFaceMaterial");
    assert_eq!(app.world().get::<Node>(button).unwrap().display, Display::None);

    app.world_mut().resource_mut::<SelectionState>().targets = vec![
        FemEntityRef::new(0, FemEntityId::Face(FaceId(3))),
        FemEntityRef::new(1, FemEntityId::Face(FaceId(3))),
    ];
    app.update();
    assert_eq!(app.world().get::<Node>(button).unwrap().display, Display::None);
    assert!(
        app.world_mut()
            .query::<(&FaceEditorText, &Text, &Node)>()
            .iter(app.world())
            .any(|(kind, text, node)| matches!(kind, FaceEditorText::SinglePartHint)
                && text.0.contains("material assignment")
                && node.display == Display::Flex)
    );
    press_face_editor_button(&mut app, "OpenFaceMaterial");
    assert_eq!(*app.world().resource::<SidebarPage>(), SidebarPage::Model);
}

#[test]
fn selected_faces_save_named_groups_on_their_parts_and_round_trip() {
    use bevy::{
        prelude::{Node, Text},
        text::EditableText,
    };
    use fem_core::{FaceId, FemSurfaceSet};

    let mut app = face_editor_app();
    app.world_mut().resource_mut::<FemModel>().meshes[1]
        .surface_sets
        .push(FemSurfaceSet::new("Existing"));
    let targets = vec![
        FemEntityRef::new(0, FemEntityId::Face(FaceId(3))),
        FemEntityRef::new(1, FemEntityId::Face(FaceId(3))),
        FemEntityRef::new(1, FemEntityId::Face(FaceId(4))),
    ];
    app.world_mut().resource_mut::<SelectionState>().targets = targets.clone();
    app.update();
    press_face_editor_button(&mut app, "OpenSurfaceGroup");

    let form = named_entity(&mut app, "SurfaceGroupForm");
    let input = named_entity(&mut app, "SurfaceGroupName");
    let status = named_entity(&mut app, "SurfaceGroupStatus");
    assert_eq!(
        app.world().get::<Node>(form).unwrap().display,
        Display::Flex
    );
    let summary = app
        .world_mut()
        .query_filtered::<&Text, bevy::prelude::With<crate::selection_ui::SelectionInfoText>>()
        .single(app.world())
        .unwrap();
    assert!(summary.0.contains("Housing · Face IDs 3"));
    assert!(summary.0.contains("Cover · Face IDs 3–4"));
    assert!(
        app.world().resource::<FemModel>().meshes[0]
            .surface_sets
            .is_empty()
    );

    for (name, expected_error) in [
        ("", "Start with a letter or underscore"),
        ("a,b", "Start with a letter or underscore"),
        ("SGRP", "is reserved by the HEC-MW mesh format"),
        ("existing", "Cover already has a surface group"),
    ] {
        app.world_mut()
            .get_mut::<EditableText>(input)
            .unwrap()
            .editor_mut()
            .set_text(name);
        press_face_editor_button(&mut app, "SaveSurfaceGroup");
        assert!(
            app.world()
                .get::<Text>(status)
                .unwrap()
                .0
                .contains(expected_error)
        );
        let model = app.world().resource::<FemModel>();
        assert!(model.meshes[0].surface_sets.is_empty());
        assert_eq!(model.meshes[1].surface_sets.len(), 1);
    }

    app.world_mut()
        .get_mut::<EditableText>(input)
        .unwrap()
        .editor_mut()
        .set_text("Bolt_Seats");
    press_face_editor_button(&mut app, "SaveSurfaceGroup");
    assert_eq!(
        app.world().get::<Node>(form).unwrap().display,
        Display::None
    );
    assert!(
        app.world()
            .get::<Text>(status)
            .unwrap()
            .0
            .contains("Saved Bolt_Seats")
    );
    assert_eq!(app.world().resource::<SelectionState>().targets, targets);
    named_entity(&mut app, "SetButton_[1] [S] Bolt_Seats  (1 faces)");
    named_entity(&mut app, "SetButton_[2] [S] Bolt_Seats  (2 faces)");

    let model = app.world().resource::<FemModel>();
    let housing = &model.meshes[0];
    let cover = &model.meshes[1];
    assert_eq!(
        housing.surface_set_targets(&housing.surface_sets[0]),
        [targets[0].entity]
    );
    assert_eq!(
        cover.surface_set_targets(&cover.surface_sets[1]),
        [targets[1].entity, targets[2].entity]
    );

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("surface-groups.msh");
    hecmw::write_msh_assembly(&path, model).unwrap();
    let reloaded = hecmw::load_mesh_file(path).unwrap();
    let offsets = hecmw::assembly_id_offsets(model);
    for (mesh_index, prefix, group) in [
        (0, "HOUSING", &housing.surface_sets[0]),
        (1, "COVER", &cover.surface_sets[1]),
    ] {
        let exported = reloaded
            .surface_sets
            .iter()
            .find(|set| {
                set.name
                    .eq_ignore_ascii_case(&format!("{prefix}_{}", group.name))
            })
            .unwrap();
        let refs = group
            .surfaces
            .iter()
            .copied()
            .map(|mut face| {
                face.element = hecmw::remap_element(&offsets, mesh_index, face.element);
                face
            })
            .collect::<Vec<_>>();
        assert_eq!(exported.surfaces, refs);
    }
}

#[test]
fn surface_group_review_cancels_on_selection_change_or_cancel() {
    use bevy::{prelude::Node, text::EditableText};
    use fem_core::FaceId;

    let mut app = face_editor_app();
    let open = named_entity(&mut app, "OpenSurfaceGroup");
    let form = named_entity(&mut app, "SurfaceGroupForm");
    let input = named_entity(&mut app, "SurfaceGroupName");
    assert_eq!(
        app.world().get::<Node>(open).unwrap().display,
        Display::None
    );
    app.world_mut().resource_mut::<SelectionState>().targets =
        vec![FemEntityRef::new(0, FemEntityId::Face(FaceId(3)))];
    app.update();
    press_face_editor_button(&mut app, "OpenSurfaceGroup");
    app.world_mut()
        .get_mut::<EditableText>(input)
        .unwrap()
        .editor_mut()
        .set_text("OldSelection");

    app.world_mut().resource_mut::<SelectionState>().targets =
        vec![FemEntityRef::new(1, FemEntityId::Face(FaceId(3)))];
    press_face_editor_button(&mut app, "SaveSurfaceGroup");
    assert_eq!(
        app.world().get::<Node>(form).unwrap().display,
        Display::None
    );

    press_face_editor_button(&mut app, "OpenSurfaceGroup");
    assert_eq!(
        app.world().get::<Node>(form).unwrap().display,
        Display::Flex
    );
    press_face_editor_button(&mut app, "CancelSurfaceGroup");
    assert_eq!(
        app.world().get::<Node>(form).unwrap().display,
        Display::None
    );
    assert!(
        app.world()
            .resource::<FemModel>()
            .meshes
            .iter()
            .all(|mesh| mesh.surface_sets.is_empty())
    );
}

#[test]
fn node_surface_draft_creates_groups_and_contact_only_when_finalized() {
    let mut model = FemModel::demo_hex8();
    let master_face = model.meshes[0].cached_boundary_faces()[0]
        .element_face_ref()
        .unwrap();
    let draft = ContactDraftPreview {
        master: Some(ContactDraftSurface {
            mesh_index: 0,
            surfaces: vec![master_face],
        }),
        slave: Some(ContactDraftSlave::Nodes {
            mesh_index: 0,
            nodes: vec![NodeId(0), NodeId(1)],
        }),
        active: true,
    };

    assert!(model.contacts.is_empty());
    assert!(model.meshes[0].node_sets.is_empty());
    assert!(model.meshes[0].surface_sets.is_empty());

    let index = create_contact_from_draft(
        &mut model,
        &draft,
        ContactPairKind::NodeSurface,
        fem_core::ContactType::FiniteSliding,
        0.15,
        Some(2.5e5),
    )
    .unwrap();

    assert_eq!(index, 0);
    assert_eq!(model.meshes[0].node_sets[0].nodes.len(), 2);
    assert_eq!(model.meshes[0].surface_sets[0].surfaces.len(), 1);
    assert_eq!(
        model.contacts[0].slave,
        fem_core::ContactSlaveRef::Nodes(fem_core::NodeSetRef::new(0, 0))
    );
    assert_eq!(
        model.contacts[0].contact_type,
        fem_core::ContactType::FiniteSliding
    );
    assert_eq!(model.contacts[0].friction_coefficient, 0.15);
    assert_eq!(model.contacts[0].penalty_factor, Some(2.5e5));
}

#[test]
fn sliding_contact_rejects_invalid_parameters_before_creating_groups() {
    let mut model = FemModel::demo_hex8();
    let master_face = model.meshes[0].cached_boundary_faces()[0]
        .element_face_ref()
        .unwrap();
    let draft = ContactDraftPreview {
        master: Some(ContactDraftSurface {
            mesh_index: 0,
            surfaces: vec![master_face],
        }),
        slave: Some(ContactDraftSlave::Nodes {
            mesh_index: 0,
            nodes: vec![NodeId(0)],
        }),
        active: true,
    };

    let friction_error = create_contact_from_draft(
        &mut model,
        &draft,
        ContactPairKind::NodeSurface,
        fem_core::ContactType::FiniteSliding,
        -0.1,
        None,
    )
    .unwrap_err();
    assert!(friction_error.contains("Friction coefficient"));

    let penalty_error = create_contact_from_draft(
        &mut model,
        &draft,
        ContactPairKind::NodeSurface,
        fem_core::ContactType::FiniteSliding,
        0.1,
        Some(0.0),
    )
    .unwrap_err();
    assert!(penalty_error.contains("penalty factor"));
    assert!(model.contacts.is_empty());
    assert!(model.meshes[0].node_sets.is_empty());
    assert!(model.meshes[0].surface_sets.is_empty());
}

#[test]
fn detected_contact_uses_selected_behavior_and_exact_parameters() {
    let mut model = FemModel::demo_hex8();
    model.add_mesh("Second", FemMesh::demo_hex8());
    let candidate = ContactCandidate {
        mesh_a: 0,
        mesh_b: 1,
        faces_a: vec![model.meshes[0].cached_boundary_faces()[0].id],
        faces_b: vec![model.meshes[1].cached_boundary_faces()[0].id],
        pair_count: 1,
        average_gap: 0.0,
    };

    let index = create_contact_from_candidate(
        &mut model,
        &candidate,
        fem_core::ContactType::FiniteSliding,
        0.27,
        Some(3.5e5),
    )
    .unwrap();

    assert_eq!(model.contacts[index].name, "CONTACT_1");
    assert_eq!(
        model.contacts[index].contact_type,
        fem_core::ContactType::FiniteSliding
    );
    assert_eq!(model.contacts[index].friction_coefficient, 0.27);
    assert_eq!(model.contacts[index].penalty_factor, Some(3.5e5));
    assert!(matches!(
        model.contacts[index].slave,
        fem_core::ContactSlaveRef::Surface(_)
    ));
}

#[test]
fn replacing_a_mesh_clears_setup_inside_the_load_transaction() {
    let mut model = FemModel::demo_hex8();
    let mut setup = AnalysisSetup::default();
    setup.add_constraint(0, vec![NodeId(0)], 1, 3, 0.0);
    let mut status = MeshLoadStatus::default();
    let mut version = FemModelVersion::default();
    let mut camera_fit = CameraFitRequest::default();

    apply_mesh(
        FemMesh::demo_hex8(),
        &PathBuf::from("replacement.msh"),
        false,
        &mut model,
        &mut status,
        &mut version,
        &mut camera_fit,
        &mut setup,
        None,
    );

    assert!(setup.is_empty());
    assert_eq!(version.value, 1);
    assert_eq!(camera_fit.revision, 1);
}

#[test]
fn importing_an_assembly_part_preserves_existing_setup() {
    let mut model = FemModel::demo_hex8();
    let mut setup = AnalysisSetup::default();
    setup.add_constraint(0, vec![NodeId(0)], 1, 3, 0.0);
    let mut status = MeshLoadStatus::default();
    let mut version = FemModelVersion::default();
    let mut camera_fit = CameraFitRequest::default();

    apply_mesh(
        FemMesh::demo_hex8(),
        &PathBuf::from("part.msh"),
        true,
        &mut model,
        &mut status,
        &mut version,
        &mut camera_fit,
        &mut setup,
        None,
    );

    assert_eq!(setup.boundary_conditions.len(), 1);
    assert_eq!(model.meshes.len(), 2);
}

#[test]
fn mesh_contact_pair_resolves_tutorial_node_surface_groups() {
    let mut model = FemModel::demo_hex8();
    model.meshes[0].node_sets.push(fem_core::FemNodeSet {
        name: "slave".to_string(),
        nodes: vec![NodeId(0)],
    });
    model.meshes[0]
        .surface_sets
        .push(fem_core::FemSurfaceSet::new("master"));

    let count = merge_mesh_contact_pairs(
        &mut model,
        0,
        vec![hecmw::HecmwContactPairDefinition {
            name: "CP1".to_string(),
            pair_type: hecmw::HecmwContactPairType::NodeSurface,
            slave_group_name: "SLAVE".to_string(),
            master_surface_name: "MASTER".to_string(),
        }],
    );

    assert_eq!(count, 1);
    assert_eq!(model.contacts[0].name, "CP1");
    assert_eq!(model.contacts[0].master, fem_core::SurfaceSetRef::new(0, 0));
    assert_eq!(
        model.contacts[0].slave,
        fem_core::ContactSlaveRef::Nodes(fem_core::NodeSetRef::new(0, 0))
    );
    assert_eq!(
        model.contacts[0].contact_type,
        fem_core::ContactType::SmallSliding
    );
}

#[test]
fn selected_nodes_remain_partitioned_by_mesh() {
    let selection = SelectionState {
        targets: vec![
            FemEntityRef::node(0, NodeId(7)),
            FemEntityRef::node(1, NodeId(7)),
        ],
        ..Default::default()
    };

    let grouped = selected_nodes_by_mesh(&selection);

    assert_eq!(grouped.get(&0), Some(&vec![NodeId(7)]));
    assert_eq!(grouped.get(&1), Some(&vec![NodeId(7)]));
}

#[test]
fn load_preview_direction_tracks_the_sign_but_hides_zero_loads() {
    assert_eq!(signed_preview_direction(Vec3::X, 12.0), Vec3::X);
    assert_eq!(signed_preview_direction(Vec3::X, -12.0), Vec3::NEG_X);
    assert_eq!(signed_preview_direction(Vec3::X, 0.0), Vec3::ZERO);
}

#[test]
fn surface_growth_hint_keeps_face_and_element_meanings_distinct() {
    assert_eq!(
        surface_selection_hint(SelectionLevel::Face, SurfaceSelectionMode::Smooth),
        "Face Smooth = connected curved surface patch"
    );
    assert_eq!(
        surface_selection_hint(SelectionLevel::Element, SurfaceSelectionMode::Smooth),
        "Element Smooth = whole elements behind curved patch"
    );
}

#[test]
fn surface_growth_controls_only_apply_to_face_and_element() {
    assert!(!supports_surface_growth(SelectionLevel::Node));
    assert!(!supports_surface_growth(SelectionLevel::Edge));
    assert!(supports_surface_growth(SelectionLevel::Face));
    assert!(supports_surface_growth(SelectionLevel::Element));
}

#[test]
fn selection_operation_hint_names_every_modifier_operation() {
    assert!(
        selection_operation_hint(SelectionOperation::Replace)
            .0
            .contains("REPLACE")
    );
    assert!(
        selection_operation_hint(SelectionOperation::Add)
            .0
            .contains("ADD")
    );
    assert!(
        selection_operation_hint(SelectionOperation::Toggle)
            .0
            .contains("TOGGLE")
    );
    assert!(
        selection_operation_hint(SelectionOperation::Remove)
            .0
            .contains("REMOVE")
    );
}

#[test]
fn element_surface_growth_keeps_element_targets_but_highlights_faces() {
    let model = FemModel::demo_hex8();
    let face = model.meshes[0].cached_boundary_faces()[0].clone();
    let element = face.element.expect("a solid boundary face has an owner");
    let hit = SelectionHit::new(FemEntityRef::element(0, element), Vec3::ZERO, 0.0)
        .with_surface(face.id, face.element);

    let mut app = App::new();
    crate::widget_test_input::enable_bsn(&mut app);
    app.insert_resource(model);
    app.insert_resource(HoverResult {
        entity: None,
        hit: Some(hit),
    });
    app.insert_resource(SurfaceSelectionSettings {
        mode: SurfaceSelectionMode::Coplanar,
    });
    app.init_resource::<HoverPreviewTargets>();
    app.add_systems(Update, update_hover_preview_group);

    app.update();

    let preview = app.world().resource::<HoverPreviewTargets>();
    assert!(
        preview
            .targets
            .iter()
            .all(|target| matches!(target.entity, FemEntityId::Element(_)))
    );
    assert!(
        preview
            .highlight_targets
            .iter()
            .all(|target| matches!(target.entity, FemEntityId::Face(_)))
    );
    assert!(!preview.targets.is_empty());
    assert!(!preview.highlight_targets.is_empty());
}

#[test]
fn edge_hover_previews_a_continuous_feature_chain() {
    let mesh = FemMesh::new(
        vec![
            FemNode::new(NodeId(0), Vec3::new(0.0, 0.0, 0.0)),
            FemNode::new(NodeId(1), Vec3::new(1.0, 0.0, 0.0)),
            FemNode::new(NodeId(2), Vec3::new(1.0, 1.0, 0.0)),
            FemNode::new(NodeId(3), Vec3::new(0.0, 1.0, 0.0)),
            FemNode::new(NodeId(4), Vec3::new(2.0, 0.0, 0.0)),
            FemNode::new(NodeId(5), Vec3::new(2.0, 1.0, 0.0)),
        ],
        vec![
            FemElement::new(
                ElementId(0),
                ElementType::ShellQuad4,
                vec![NodeId(0), NodeId(1), NodeId(2), NodeId(3)],
            ),
            FemElement::new(
                ElementId(1),
                ElementType::ShellQuad4,
                vec![NodeId(1), NodeId(4), NodeId(5), NodeId(2)],
            ),
        ],
    );
    let seed = mesh
        .cached_boundary_edges()
        .iter()
        .find(|edge| edge.nodes.contains(&NodeId(0)) && edge.nodes.contains(&NodeId(1)))
        .expect("bottom-left edge")
        .id;
    let model = FemModel::single_mesh("shells", mesh);
    let hit = SelectionHit::new(FemEntityRef::edge(0, seed), Vec3::ZERO, 0.0);

    let mut app = App::new();
    crate::widget_test_input::enable_bsn(&mut app);
    app.insert_resource(model);
    app.insert_resource(HoverResult {
        entity: None,
        hit: Some(hit),
    });
    app.insert_resource(SurfaceSelectionSettings {
        mode: SurfaceSelectionMode::Smooth,
    });
    app.init_resource::<HoverPreviewTargets>();
    app.add_systems(Update, update_hover_preview_group);

    app.update();

    let preview = app.world().resource::<HoverPreviewTargets>();
    assert_eq!(preview.targets.len(), 2);
    assert_eq!(preview.highlight_targets, preview.targets);
    assert!(
        preview
            .targets
            .iter()
            .all(|target| matches!(target.entity, FemEntityId::Edge(_)))
    );
}
