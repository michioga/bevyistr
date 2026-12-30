mod assembly;
mod assembly_clearance;
mod assembly_ui;
mod bc_loads_ui;
mod boundary_editor;
mod button_interaction;
mod contact_ui;
mod face_editor;
mod preflight_ui;
mod setup_checklist;
mod workflow;
mod panel_context;
mod surface_group_editor;
mod layout;
mod workspace_panes;
pub use layout::WorkspaceIcon;
mod load_direction;
mod material_editor;
mod material_catalog;
mod material_assignment;
mod material_library;
mod materials_ui;
mod plasticity_editor;
mod measurement;
mod mpc_ui;
mod project_io;
pub use project_io::StartupInput;
mod quick_guide;
mod results_ui;
mod result_open;
mod result_loading;
mod result_load_panel;
mod result_requests;
mod result_menu;
mod result_range_ui;
mod result_section_ui;
mod result_probe_ui;
mod result_probe_cache;
mod result_probe_pin;
mod probe_history;
mod probe_comparison;
mod probe_history_data;
mod probe_history_csv;
mod playback_controls;
mod result_seek;
mod result_number_input;
#[cfg(test)]
mod widget_test_input;
mod output_ui;
mod output_interval;
mod selection_ui;
mod beam_axes;
#[cfg(test)]
mod selection_performance_tests;
pub mod slider;
mod solve_ui;
mod solver_editor;
mod solver_menu;
mod popup_keyboard;
mod popup_trigger;
mod popup_select;
mod app_settings;
mod unsaved;
mod run_output;
mod run_results;
mod solve_results_ui;
mod solver_log;
mod solver_process;
mod solver_runner;
mod step_import;
mod step_preview_view;
mod ui_font;

use bevy::prelude::*;
use button_interaction::{ButtonInteraction, InteractionButton};
use interaction::InteractionSystems;

use assembly::{
    AssemblyEditorState, assembly_viewport_hover_system, assembly_viewport_input_system,
    spawn_assembly_viewport_visuals, sync_assembly_overlay_camera, update_assembly_gizmo_visuals,
    update_assembly_part_overlays,
};
use assembly_clearance::{
    AssemblyClearanceGizmos, AssemblyClearanceState, assembly_clearance_button_system,
    assembly_clearance_review_button_system, draw_assembly_clearance_preview,
    sync_assembly_clearance_review, update_assembly_clearance_controls,
    update_assembly_clearance_text,
};
use assembly_ui::{
    assembly_part_button_system, assembly_tool_button_system, assembly_transform_button_system,
    rebuild_assembly_parts, update_assembly_nudge_visibility, update_assembly_status_text,
};

use bc_loads_ui::{
    ActiveLoadEditor, SelectedDloadKind, SelectedLoadDirection, apply_dload_button_system,
    apply_load_button_system, clear_all_bc_loads_button_system, constraint_preset_button_system,
    dload_kind_button_system, load_direction_button_system, rebuild_boundary_loads_list,
    sync_load_measurement_box, toggle_constraints_button_system, toggle_loads_button_system,
    update_apply_dload_label, update_apply_load_label, update_boundary_load_preview,
    update_constraint_button_labels,
};

use boundary_editor::{
    BoundaryLoadEditorState, QuickLoadControlState, apply_constraint_button_system,
    constraint_dof_toggle_system, engineering_numeric_input_system, rotation_center_button_system,
    rotational_input_mode_button_system, sync_quick_load_controls, update_apply_constraint_label,
    update_dload_exact_field_visibility, update_rotation_center_status,
};
use contact_ui::{
    ContactDefinitionSettings, accept_contact_button_system, capture_contact_side_button_system,
    contact_behavior_button_system, contact_candidate_action_button_system,
    contact_ghost_toggle_button_system, contact_pair_kind_button_system,
    contact_parameter_button_system, contact_penalty_toggle_button_system,
    create_contact_button_system, create_surface_button_system, defined_contact_button_system,
    detect_contacts_button_system, finalize_contact_button_system,
    rebuild_contact_definitions_list, sync_contact_measurement_box, sync_contact_search_params,
    sync_defined_contact_preview, update_contact_candidate_text, update_contact_draft_status,
    update_contact_parameter_controls, update_contact_review_controls,
    update_contact_review_settings,
};
use layout::{
    SidebarPage, UndoInProgress, UndoStack, delete_setup_entry_button_system,
    push_undo_before_setup_change, render_mode_button_system,
    sidebar_page_button_system, spawn_ui, undo_redo_system, update_sidebar_page_visibility,
    update_ui_pointer_state,
};
use load_direction::{
    LoadDirectionPickerState, load_direction_picker_button_system,
    load_direction_picker_hover_system, load_direction_picker_input_system,
    spawn_load_direction_gizmo, update_load_direction_gizmo_visuals,
};
use material_editor::{MaterialEditorState, material_numeric_input_system};
use material_library::{MaterialLibraryState, material_library_system};
use material_assignment::{MaterialViewportHover, material_assignment_tool, material_assignment_hover, material_assignment_click, draw_material_target};
use materials_ui::{
    SelectedEgrp, SelectedMaterialForSection, SelectedSectionType, add_section_button_system,
    egrp_select_button_system, material_color_button_system, material_select_button_system,
    rebuild_materials_sections_list, rebuild_section_def_panel, section_type_button_system,
    update_material_workflow,
};
use measurement::{
    MeasurementBoxState, TextInputEscape, capture_text_input_escape, measurement_box_input_system,
    spawn_measurement_box,
    update_measurement_box_visuals, update_ui_keyboard_state,
};
use mpc_ui::{
    MpcEquationEditorState, MpcPairDraftState, accept_rigid_spider_button_system,
    capture_mpc_pair_node_button_system, clear_mpc_pair_button_system,
    create_mpc_pair_button_system, defined_mpc_action_button_system,
    detect_rigid_spiders_button_system, mpc_pair_dof_button_system,
    rigid_spider_action_button_system, sync_defined_mpc_preview, sync_mpc_pair_draft_preview,
    sync_rigid_spider_review, sync_rigid_spider_search_params, update_defined_mpc_text,
    update_mpc_pair_draft_text, update_rigid_spider_candidate_text,
};
use project_io::{
    CameraFitRequest, add_mesh_button_system, camera_refit_on_reload, export_button_system,
    mesh_load_system, open_mesh_button_system, open_project_button_system,
    open_setup_button_system, save_step_mesh_button_system, update_mesh_stats_text,
};
use results_ui::{
    PlaybackState, apply_slider_to_results, open_result_button_system, playback_advance_system,
    playback_button_system, step_keyboard_navigation, update_result_stats_text,
};
use selection_ui::{
    SurfaceSelectionSettings, make_element_group_button_system, make_node_group_button_system,
    rebuild_sets_list, selection_level_button_system, set_button_system,
    surface_selection_mode_button_system, update_hover_preview_group, update_selection_context,
    update_selection_info_text, update_selection_operation_hint, update_selection_stats_text,
    update_surface_selection_hint,
};
use solve_ui::update_analysis_setup_stats_text;
use solver_editor::{SolverEditorState, solver_numeric_input_system};
use app_settings::{AppSettings, save_settings_system, update_settings_text_system};
use solver_runner::{
    FrontistrRunState, mpi_rank_adjust_button_system, poll_frontistr_process_system,
    openmp_thread_adjust_button_system,
    run_frontistr_button_system, select_frontistr_executable_system,
    solver_launch_mode_button_system, stop_frontistr_button_system, update_frontistr_run_ui_system,
    update_mpi_partition, update_mpi_rank_controls_system, update_mpi_tools,
    update_openmp_thread_controls_system,
};

pub use slider::{SliderConfig, SliderId, SliderState, SliderThumb, SliderTrack, spawn_slider};

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        button_interaction::register(app);
        app.add_systems(PreStartup, ui_font::load_fonts);
        app.add_systems(
            Update,
            (
                result_seek::pause_while_seeking
                    .after(slider::update_sliders)
                    .before(playback_advance_system),
                result_seek::sync.after(apply_slider_to_results),
            ),
        );
        app.add_systems(
            PostUpdate,
            (
                slider::sync_slider_visuals.before(bevy::ui::UiSystems::Layout),
                popup_select::reveal_focused_row.after(bevy::ui::UiSystems::Layout),
                face_editor::reveal_opened_editor.after(bevy::ui::UiSystems::Layout),
                panel_context::update.before(bevy::ui::UiSystems::Layout),
                workflow::reveal.after(bevy::ui::UiSystems::Layout),
                workflow::update.after(setup_checklist::update).after(preflight_ui::update).before(bevy::ui::UiSystems::Layout),
                setup_checklist::update.before(bevy::ui::UiSystems::Layout),
                preflight_ui::update.before(bevy::ui::UiSystems::Layout),
                preflight_ui::reveal.after(bevy::ui::UiSystems::Layout),
                setup_checklist::reveal_settings.after(bevy::ui::UiSystems::Layout),
            ),
        );
        if !app.is_plugin_added::<bevy::input_focus::tab_navigation::TabNavigationPlugin>() {
            app.add_plugins(bevy::input_focus::tab_navigation::TabNavigationPlugin);
        }
        result_number_input::register(app);
        result_menu::register(app);
        result_range_ui::register(app);
        result_section_ui::register(app);
        result_probe_ui::register(app);
        output_ui::register(app);
        solver_menu::register(app);
        popup_trigger::register(app);
        beam_axes::register(app);
        app.init_gizmo_group::<AssemblyClearanceGizmos>();
        {
            let mut configs = app.world_mut().resource_mut::<GizmoConfigStore>();
            let (config, _) = configs.config_mut::<AssemblyClearanceGizmos>();
            config.line.width = 3.0;
            config.depth_bias = -0.002;
        }
        app.init_resource::<fem_core::MeshLoadRequest>();
        app.init_resource::<fem_core::MeshLoadStatus>();
        app.init_resource::<project_io::StepMeshSettings>();
        app.init_resource::<step_import::StepImport>();
        app.init_resource::<fem_core::FemModelVersion>();
        app.init_resource::<fem_core::PendingCntLoad>();
        app.init_resource::<fem_core::UiPointerState>();
        app.add_systems(PostUpdate, app_settings::remember_layout)
            .add_systems(Update, workspace_panes::resize.before(update_ui_pointer_state).in_set(InteractionSystems::UiInput));
        app.init_resource::<fem_core::UiKeyboardState>();
        app.init_resource::<TextInputEscape>();
        app.add_systems(
            PreUpdate,
            capture_text_input_escape
                .after(bevy::input::InputSystems)
                .before(bevy::input_focus::InputFocusSystems::Dispatch),
        );
        app.init_resource::<fem_core::ViewportTool>();
        app.init_resource::<fem_core::ContactCandidateState>();
        app.init_resource::<fem_core::RigidSpiderCandidateState>();
        app.init_resource::<fem_core::FemResultSet>();
        app.init_resource::<results_ui::ResultLoadError>();
        app.init_resource::<result_open::ResultOpenState>();
        app.init_resource::<result_requests::ResultRequests>();
        app.init_resource::<fem_core::ResultGeometry>();
        app.add_systems(Update, (
            result_open::poll_result_open
                .after(open_result_button_system)
                .after(solve_results_ui::open_run_results_system)
                .after(playback_button_system)
                .after(playback_advance_system)
                .before(apply_slider_to_results)
                .before(update_result_stats_text),
            result_open::sync_load_full_series.after(result_open::poll_result_open),
            result_open::sync_result_source.after(apply_slider_to_results),
            result_open::sync_result_page
                .after(result_open::poll_result_open)
                .after(solve_results_ui::poll_run_results_system)
                .after(sidebar_page_button_system),
        ));
        app.init_resource::<fem_core::AnalysisSetup>();
        app.init_resource::<fem_core::HoverPreviewTargets>();
        app.init_resource::<visualization::VisualizationSettings>();
        app.init_resource::<visualization::ContactReviewSettings>();
        app.init_resource::<visualization::DefinedContactPreview>();
        app.init_resource::<visualization::ContactDraftPreview>();
        app.init_resource::<visualization::RigidSpiderReviewSettings>();
        app.init_resource::<visualization::DefinedMpcPreview>();
        app.init_resource::<visualization::MpcPairDraftPreview>();
        app.init_resource::<visualization::BoundaryVisualSettings>();
        app.init_resource::<visualization::BoundaryLoadPreview>();
        app.init_resource::<SidebarPage>();
        app.init_resource::<AssemblyEditorState>();
        app.init_resource::<AssemblyClearanceState>();
        app.init_resource::<BoundaryLoadEditorState>();
        app.init_resource::<QuickLoadControlState>();
        app.init_resource::<MeasurementBoxState>();
        app.init_resource::<CameraFitRequest>();
        app.init_resource::<SelectedLoadDirection>();
        app.init_resource::<LoadDirectionPickerState>();
        app.init_resource::<ActiveLoadEditor>();
        app.init_resource::<SelectedSectionType>();
        app.init_resource::<SelectedEgrp>();
        app.init_resource::<materials_ui::MaterialFaceSource>();
        app.init_resource::<SelectedMaterialForSection>();
        app.init_resource::<MaterialEditorState>();
        app.init_resource::<plasticity_editor::PlasticityEditor>();
        app.init_resource::<MaterialLibraryState>();
        app.init_resource::<MaterialViewportHover>();
        app.init_resource::<visualization::MaterialColorMode>();
        app.init_resource::<SurfaceSelectionSettings>();
        app.init_resource::<ContactDefinitionSettings>();
        app.init_resource::<face_editor::FaceEditorRequest>();
        app.init_resource::<MpcEquationEditorState>();
        app.init_resource::<MpcPairDraftState>();
        app.init_resource::<SolverEditorState>();
        let settings = AppSettings::load_default();
        settings.layout.restore(app.world_mut());
        if !app.world().contains_resource::<FrontistrRunState>() {
            app.insert_resource(FrontistrRunState::from_preferences(&settings.solver));
        }
        let opening_project = app.world().contains_resource::<StartupInput>();
        app.insert_resource(quick_guide::QuickGuide::on_startup(&settings, opening_project));
        app.insert_resource(settings);
        app.init_resource::<solve_results_ui::SolveResultsState>();
        app.init_resource::<SelectedDloadKind>();
        app.init_resource::<PlaybackState>();
        app.init_resource::<UndoStack>();
        app.init_resource::<unsaved::DiscardPrompt>()
            .add_systems(Last, unsaved::guard_close.before(bevy::window::close_when_requested));
        app.init_resource::<UndoInProgress>();
        app.add_systems(
            Startup,
            (
                spawn_ui,
                spawn_assembly_viewport_visuals,
                spawn_load_direction_gizmo,
                spawn_measurement_box,
            ),
        );

        app.add_systems(
            Update,
            (
                layout::attach_workspace_overlays,
                quick_guide::update.before(update_ui_pointer_state),
                layout::update_workspace_viewport.before(camera_refit_on_reload),
            ),
        );

        // Shared text-input capture and exact viewport value submission.
        app.add_systems(
            Update,
            (
                update_ui_keyboard_state
                    .before(measurement_box_input_system)
                    .before(engineering_numeric_input_system)
                    .before(solver_numeric_input_system)
                    .before(material_numeric_input_system)
                    .before(selection::selection_filter_shortcut_system)
                    .before(selection::clear_selection_shortcut_system),
                measurement_box_input_system,
                engineering_numeric_input_system
                    .after(update_ui_keyboard_state)
                    .after(face_editor::open_from_selected_faces),
                boundary_editor::edit_group_pressure
                    .after(update_ui_keyboard_state)
                    .after(sidebar_page_button_system)
                    .before(rebuild_boundary_loads_list),
                solver_numeric_input_system.after(update_ui_keyboard_state),
                output_interval::update.after(update_ui_keyboard_state).after(sidebar_page_button_system),
            )
                .in_set(InteractionSystems::UiInput),
        );

        app.add_systems(
            Update,
            (
                plasticity_editor::update.before(selection::clear_selection_shortcut_system),
                material_numeric_input_system,
            )
                .chain()
                .after(update_ui_keyboard_state)
                .after(sidebar_page_button_system)
                .after(material_library_system)
                .after(material_select_button_system)
                .after(delete_setup_entry_button_system)
                .after(mesh_load_system)
                .before(add_section_button_system)
                .in_set(InteractionSystems::UiInput),
        );

        app.add_systems(Startup, project_io::queue_startup_input);

        // Group 1: pointer, navigation, mesh loading (≤16 systems)
        app.add_systems(
            Update,
            (
                update_ui_pointer_state
                    .after(mesh_load_system)
                    .after(sidebar_page_button_system)
                    .in_set(InteractionSystems::UiInput),
                sidebar_page_button_system,
                update_sidebar_page_visibility
                    .after(sidebar_page_button_system)
                    .after(mesh_load_system),
                open_project_button_system,
                open_mesh_button_system,
                add_mesh_button_system,
                step_import::step_action_buttons,
                mesh_load_system
                    .after(step_import::step_action_buttons)
                    .after(open_mesh_button_system)
                    .after(add_mesh_button_system)
                    .after(open_project_button_system)
                    .after(open_setup_button_system),
                camera_refit_on_reload
                    .after(mesh_load_system)
                    .after(step_preview_view::draw_step_preview),
                save_step_mesh_button_system
                    .after(mesh_load_system)
                    .after(assembly_part_button_system),
                rebuild_sets_list
                    .after(mesh_load_system)
                    .after(surface_group_editor::update_surface_group_editor),
                set_button_system,
                make_node_group_button_system,
                make_element_group_button_system,
                selection_level_button_system.in_set(InteractionSystems::UiInput),
                render_mode_button_system,
            ),
        );
        app.add_systems(
            Update,
            (
                step_import::update_step_import_ui
                    .after(mesh_load_system)
                    .after(step_preview_view::pick_step_contact_face),
                step_preview_view::pick_step_contact_face
                    .in_set(InteractionSystems::Picking)
                    .after(step_preview_view::draw_step_preview),
                step_preview_view::update_step_contact_highlight
                    .after(step_preview_view::pick_step_contact_face),
                step_preview_view::draw_step_preview
                    .after(mesh_load_system)
                    .after(sidebar_page_button_system)
                    .after(InteractionSystems::Navigation),
            ),
        );
        app.add_systems(
            Update,
            surface_group_editor::update_surface_group_editor.after(update_selection_info_text),
        );
        app.add_systems(
            Update,
            face_editor::open_from_selected_faces
                .after(mesh_load_system)
                .before(sidebar_page_button_system),
        );
        app.add_systems(
            Update,
            update_selection_context
                .after(sidebar_page_button_system)
                .after(mesh_load_system)
                .after(selection::selection_filter_shortcut_system)
                .before(selection_level_button_system)
                .in_set(InteractionSystems::UiInput),
        );

        // Group 2: contact, results, playback (≤12 systems)
        app.add_systems(
            Update,
            (
                create_surface_button_system,
                create_contact_button_system,
                detect_contacts_button_system.after(sync_contact_search_params),
                accept_contact_button_system
                    .after(contact_behavior_button_system)
                    .after(contact_penalty_toggle_button_system)
                    .after(slider::update_sliders),
                contact_candidate_action_button_system,
                contact_ghost_toggle_button_system,
                update_contact_review_controls
                    .after(detect_contacts_button_system)
                    .after(contact_candidate_action_button_system)
                    .after(accept_contact_button_system),
                open_result_button_system.after(solve_results_ui::open_run_results_system),
                playback_button_system,
                playback_advance_system,
            ),
        );
        app.add_systems(
            Update,
            (
                capture_mpc_pair_node_button_system,
                mpc_pair_dof_button_system,
                create_mpc_pair_button_system
                    .after(capture_mpc_pair_node_button_system)
                    .after(mpc_pair_dof_button_system),
                clear_mpc_pair_button_system.after(capture_mpc_pair_node_button_system),
                sync_mpc_pair_draft_preview
                    .after(sidebar_page_button_system)
                    .after(capture_mpc_pair_node_button_system)
                    .after(create_mpc_pair_button_system)
                    .after(clear_mpc_pair_button_system)
                    .after(detect_contacts_button_system)
                    .after(detect_rigid_spiders_button_system),
                update_mpc_pair_draft_text
                    .after(capture_mpc_pair_node_button_system)
                    .after(create_mpc_pair_button_system)
                    .after(clear_mpc_pair_button_system)
                    .after(mpc_pair_dof_button_system),
            ),
        );
        app.add_systems(
            Update,
            (
                detect_rigid_spiders_button_system.after(sync_rigid_spider_search_params),
                rigid_spider_action_button_system,
                accept_rigid_spider_button_system,
                update_rigid_spider_candidate_text
                    .after(detect_rigid_spiders_button_system)
                    .after(rigid_spider_action_button_system)
                    .after(accept_rigid_spider_button_system),
                sync_rigid_spider_review
                    .after(sidebar_page_button_system)
                    .after(detect_rigid_spiders_button_system)
                    .after(rigid_spider_action_button_system)
                    .after(accept_rigid_spider_button_system)
                    .after(defined_mpc_action_button_system),
            ),
        );
        app.add_systems(
            Update,
            (
                defined_mpc_action_button_system.after(accept_rigid_spider_button_system),
                sync_defined_mpc_preview
                    .after(sidebar_page_button_system)
                    .after(mesh_load_system)
                    .after(defined_mpc_action_button_system)
                    .after(sync_mpc_pair_draft_preview)
                    .after(detect_contacts_button_system)
                    .after(detect_rigid_spiders_button_system),
                update_defined_mpc_text
                    .after(sync_defined_mpc_preview)
                    .after(accept_rigid_spider_button_system),
            ),
        );
        app.add_systems(
            Update,
            (
                contact_pair_kind_button_system.after(face_editor::open_from_selected_faces),
                contact_behavior_button_system.after(contact_pair_kind_button_system),
                contact_penalty_toggle_button_system.after(contact_behavior_button_system),
                contact_parameter_button_system.after(contact_penalty_toggle_button_system),
                sync_contact_search_params.after(slider::update_sliders),
                sync_rigid_spider_search_params.after(slider::update_sliders),
                update_contact_parameter_controls
                    .after(contact_behavior_button_system)
                    .after(contact_penalty_toggle_button_system),
                sync_contact_measurement_box
                    .after(contact_behavior_button_system)
                    .after(contact_penalty_toggle_button_system)
                    .after(contact_parameter_button_system)
                    .after(defined_mpc_action_button_system)
                    .after(slider::update_sliders),
                capture_contact_side_button_system.after(contact_pair_kind_button_system),
                finalize_contact_button_system
                    .after(capture_contact_side_button_system)
                    .after(slider::update_sliders),
                update_contact_draft_status
                    .after(contact_pair_kind_button_system)
                    .after(contact_behavior_button_system)
                    .after(capture_contact_side_button_system)
                    .after(finalize_contact_button_system),
            ),
        );
        app.add_systems(
            Update,
            (
                rebuild_contact_definitions_list.after(mesh_load_system),
                defined_contact_button_system
                    .after(rebuild_contact_definitions_list)
                    .after(defined_mpc_action_button_system),
                sync_defined_contact_preview
                    .after(sidebar_page_button_system)
                    .after(rebuild_contact_definitions_list)
                    .after(defined_contact_button_system)
                    .after(sync_defined_mpc_preview)
                    .after(sync_mpc_pair_draft_preview)
                    .after(detect_contacts_button_system)
                    .after(contact_candidate_action_button_system)
                    .after(accept_contact_button_system)
                    .after(capture_contact_side_button_system)
                    .after(finalize_contact_button_system),
            ),
        );

        // Group 3: analysis setup — BCs, loads, materials
        app.add_systems(
            Update,
            (
                export_button_system,
                open_setup_button_system,
                constraint_preset_button_system.after(face_editor::open_from_selected_faces),
                load_direction_button_system,
                load_direction_picker_button_system.in_set(InteractionSystems::UiInput),
                apply_load_button_system,
                dload_kind_button_system.after(face_editor::open_from_selected_faces),
                apply_dload_button_system,
                sync_load_measurement_box
                    .after(sidebar_page_button_system)
                    .after(load_direction_button_system)
                    .after(dload_kind_button_system)
                    .after(sync_quick_load_controls)
                    .after(slider::update_sliders),
                update_boundary_load_preview
                    .after(load_direction_button_system)
                    .after(dload_kind_button_system)
                    .after(sync_quick_load_controls)
                    .after(slider::update_sliders),
                material_library_system.after(sidebar_page_button_system).after(egrp_select_button_system),
                material_select_button_system.after(material_library_system),
                delete_setup_entry_button_system,
                clear_all_bc_loads_button_system,
                section_type_button_system,
                egrp_select_button_system.after(sidebar_page_button_system),
                add_section_button_system.after(egrp_select_button_system),
            ),
        );
        app.add_systems(
            Update,
            (
                select_frontistr_executable_system,
                solver_launch_mode_button_system,
                update_mpi_tools.after(solver_launch_mode_button_system),
                mpi_rank_adjust_button_system.after(solver_launch_mode_button_system),
                update_mpi_partition.after(mpi_rank_adjust_button_system),
                openmp_thread_adjust_button_system,
                run_frontistr_button_system
                    .after(solver_launch_mode_button_system)
                    .after(update_mpi_tools)
                    .after(update_mpi_partition)
                    .after(mpi_rank_adjust_button_system)
                    .after(openmp_thread_adjust_button_system)
                    .after(select_frontistr_executable_system)
                    .after(export_button_system)
                    .after(solver_numeric_input_system),
                stop_frontistr_button_system,
                poll_frontistr_process_system
                    .after(run_frontistr_button_system)
                    .after(stop_frontistr_button_system),
                update_frontistr_run_ui_system.after(poll_frontistr_process_system),
                save_settings_system.after(poll_frontistr_process_system),
                update_settings_text_system.after(save_settings_system),
                update_mpi_rank_controls_system
                    .after(solver_launch_mode_button_system)
                    .after(mpi_rank_adjust_button_system),
                update_openmp_thread_controls_system.after(openmp_thread_adjust_button_system),
            ),
        );

        // Group 4: UI rebuild + toggles (≤10 systems)
        app.add_systems(Update, (
            solve_results_ui::open_run_results_system.after(poll_frontistr_process_system),
            result_load_panel::cancel.before(solve_results_ui::open_run_results_system),
            result_load_panel::sync
                .after(solve_results_ui::poll_run_results_system)
                .after(result_open::poll_result_open),
            solve_results_ui::poll_run_results_system
                .after(solve_results_ui::open_run_results_system)
                .after(open_result_button_system)
                .after(playback_button_system)
                .after(playback_advance_system)
                .before(apply_slider_to_results)
                .before(update_result_stats_text),
        ));
        app.add_systems(
            Update,
            (
                rebuild_section_def_panel
                    .after(material_numeric_input_system)
                    .before(add_section_button_system),
                update_material_workflow
                    .after(rebuild_section_def_panel)
                    .after(egrp_select_button_system)
                    .after(material_assignment_click),
                rebuild_boundary_loads_list,
                rebuild_materials_sections_list.after(material_numeric_input_system),
                toggle_constraints_button_system,
                toggle_loads_button_system,
                surface_selection_mode_button_system
                    .after(update_selection_context)
                    .after(selection_level_button_system)
                    .in_set(InteractionSystems::UiInput),
                update_selection_operation_hint.in_set(InteractionSystems::UiInput),
                update_hover_preview_group
                    .after(slider::update_sliders)
                    .in_set(InteractionSystems::Preview),
            ),
        );

        // Group 5: undo/redo, surface selection, sliders, text updates (≤16 systems)
        app.add_systems(
            Update,
            (
                push_undo_before_setup_change
                    .after(mesh_load_system)
                    .after(defined_mpc_action_button_system)
                    .after(create_mpc_pair_button_system)
                    .after(solver_numeric_input_system)
                    .after(material_numeric_input_system)
                    .after(output_interval::update)
                    .after(update_mpi_partition)
                    .after(add_section_button_system)
                    .after(measurement_box_input_system),
                undo_redo_system
                    .after(push_undo_before_setup_change)
                    .after(update_ui_keyboard_state),
                update_selection_info_text
                    .after(InteractionSystems::Selection)
                    .after(capture_contact_side_button_system)
                    .after(set_button_system),
                update_surface_selection_hint.after(update_selection_context),
                update_constraint_button_labels,
                update_apply_load_label,
                update_apply_dload_label,
                step_keyboard_navigation
                    .after(update_ui_keyboard_state)
                    .after(sidebar_page_button_system)
                    .before(playback_advance_system),
                slider::update_sliders.after(step_keyboard_navigation),
                update_contact_review_settings
                    .after(sidebar_page_button_system)
                    .after(contact_candidate_action_button_system)
                    .after(accept_contact_button_system)
                    .after(slider::update_sliders),
                apply_slider_to_results.after(slider::update_sliders).after(playback_advance_system),
                update_mesh_stats_text.after(mesh_load_system),
                update_selection_stats_text,
                update_contact_candidate_text,
                update_result_stats_text.after(apply_slider_to_results),
                update_analysis_setup_stats_text,
            ),
        );

        app.add_systems(
            Update,
            material_color_button_system.in_set(InteractionSystems::UiInput),
        );
        app.add_systems(Update, material_assignment_tool.after(sidebar_page_button_system)
            .after(assembly_tool_button_system).in_set(InteractionSystems::UiInput));
        app.add_systems(Update, material_assignment_hover.in_set(InteractionSystems::Picking));
        app.add_systems(Update, material_assignment_click.in_set(InteractionSystems::Selection));
        app.add_systems(Update, draw_material_target.after(InteractionSystems::Selection));

        app.add_systems(Update, solve_ui::update_import_warning);

        // Group 6: assembly part selection and pose editing.
        app.add_systems(
            Update,
            (
                rebuild_assembly_parts.after(mesh_load_system),
                assembly_tool_button_system
                    .after(sidebar_page_button_system)
                    .in_set(InteractionSystems::UiInput),
                update_assembly_nudge_visibility
                    .after(assembly_tool_button_system)
                    .in_set(InteractionSystems::UiInput),
                assembly_part_button_system
                    .after(rebuild_assembly_parts)
                    .in_set(InteractionSystems::UiInput),
                assembly_transform_button_system
                    .after(assembly_tool_button_system)
                    .after(assembly_part_button_system)
                    .after(sidebar_page_button_system)
                    .after(slider::update_sliders)
                    .in_set(InteractionSystems::UiInput),
                assembly_clearance_button_system
                    .after(assembly_transform_button_system)
                    .after(update_contact_review_settings)
                    .in_set(InteractionSystems::UiInput),
                assembly_clearance_review_button_system
                    .after(assembly_clearance_button_system)
                    .in_set(InteractionSystems::UiInput),
                update_assembly_status_text.after(assembly_transform_button_system),
            ),
        );

        // Invalidate after every geometry/part edit, including drag release and
        // exact input, before presenting any clearance measurements this frame.
        app.add_systems(
            Update,
            sync_assembly_clearance_review
                .after(InteractionSystems::Selection)
                .after(mesh_load_system)
                .after(update_contact_review_settings),
        );
        app.add_systems(
            Update,
            (
                update_assembly_clearance_text,
                update_assembly_clearance_controls,
                draw_assembly_clearance_preview,
            )
                .after(sync_assembly_clearance_review),
        );

        app.add_systems(
            Update,
            (
                assembly_viewport_hover_system,
                load_direction_picker_hover_system,
            )
                .in_set(InteractionSystems::Picking),
        );
        app.add_systems(
            Update,
            (
                constraint_dof_toggle_system.in_set(InteractionSystems::UiInput),
                rotational_input_mode_button_system.in_set(InteractionSystems::UiInput),
                rotation_center_button_system.in_set(InteractionSystems::UiInput),
                apply_constraint_button_system.after(constraint_preset_button_system),
                sync_quick_load_controls
                    .after(engineering_numeric_input_system)
                    .after(load_direction_button_system)
                    .after(dload_kind_button_system)
                    .after(slider::update_sliders),
                update_apply_constraint_label
                    .after(update_selection_info_text)
                    .after(constraint_preset_button_system)
                    .after(constraint_dof_toggle_system)
                    .after(rotational_input_mode_button_system)
                    .after(rotation_center_button_system),
                update_rotation_center_status
                    .after(rotational_input_mode_button_system)
                    .after(rotation_center_button_system),
                update_dload_exact_field_visibility.after(dload_kind_button_system),
            ),
        );
        app.add_systems(
            Update,
            (
                assembly_viewport_input_system,
                load_direction_picker_input_system,
            )
                .in_set(InteractionSystems::Selection),
        );
        app.add_systems(
            Update,
            (
                update_assembly_part_overlays,
                update_assembly_gizmo_visuals,
                update_load_direction_gizmo_visuals,
                sync_assembly_overlay_camera.after(step_preview_view::draw_step_preview),
                update_measurement_box_visuals
                    .after(sync_load_measurement_box)
                    .after(sync_contact_measurement_box),
            )
                .after(assembly_viewport_input_system)
                .after(load_direction_picker_input_system),
        );
    }
}
