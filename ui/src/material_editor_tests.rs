use crate::ButtonInteraction;
use super::*;
use crate::layout::{UndoInProgress, UndoStack, push_undo_before_setup_change, undo_redo_system};
use crate::material_library::{MaterialLibraryState, material_library_system};
use crate::materials_ui::{
    material_select_button_system, rebuild_section_def_panel, spawn_materials_ui,
};

fn editor_app() -> App {
    let mut setup = AnalysisSetup::default();
    setup.add_material("STEEL", Some(210_000.0), Some(0.3), Some(7.85e-9));
    setup.add_material("AL", Some(69_000.0), Some(0.33), None);
    setup.add_section(0, "STEEL", None, fem_core::SectionKind::Solid);
    setup.add_section(1, "STEEL", None, fem_core::SectionKind::Solid);
    let mut app = App::new();
    crate::widget_test_input::enable_bsn(&mut app);
    app.add_plugins(bevy::ui_widgets::ButtonPlugin)
        .insert_resource(setup)
        .insert_resource(SidebarPage::Materials)
        .init_resource::<FemModelVersion>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<InputFocus>()
        .init_resource::<UiKeyboardState>()
        .insert_resource(SelectedMaterialForSection(Some("STEEL".into())))
        .insert_resource(crate::materials_ui::SelectedEgrp(Some(
            crate::materials_ui::AssignmentTarget {
                mesh_index: 0,
                group: None,
            },
        )))
        .init_resource::<MaterialEditorState>()
        .init_resource::<crate::plasticity_editor::PlasticityEditor>()
        .insert_resource(MaterialLibraryState::from_path(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("test-data/materials.toml"),
        ))
        .init_resource::<UndoStack>()
        .init_resource::<UndoInProgress>()
        .add_systems(Startup, |mut commands: Commands| {
            commands
                .spawn(Node::default())
                .with_children(spawn_materials_ui);
        })
        .add_systems(
            Update,
            (
                material_library_system,
                material_select_button_system,
                crate::plasticity_editor::update,
                material_numeric_input_system,
                rebuild_section_def_panel,
                push_undo_before_setup_change,
                undo_redo_system,
            )
                .chain(),
        );
    app.update();
    app
}

#[test]
fn imported_plasticity_is_shown_for_the_selected_material() {
    let mut app = editor_app();
    app.world_mut().resource_mut::<AnalysisSetup>().materials[0].plasticity =
        Some(Plasticity::Bilinear {
            initial_yield_stress: 450.0,
            hardening_modulus: 0.0,
        });
    app.update();
    let row = app
        .world_mut()
        .query::<(Entity, &MaterialRow)>()
        .iter(app.world())
        .find_map(|(entity, row)| matches!(row, MaterialRow::Plasticity).then_some(entity))
        .unwrap();
    assert_eq!(app.world().get::<Node>(row).unwrap().display, Display::Flex);
    assert!(
        app.world()
            .get::<Text>(row)
            .unwrap()
            .contains("Yield stress: 4.5e2")
    );
    app.world_mut()
        .resource_mut::<SelectedMaterialForSection>()
        .0 = Some("AL".into());
    app.update();
    assert_eq!(app.world().get::<Node>(row).unwrap().display, Display::None);
}

#[test]
fn bilinear_plasticity_is_committed_as_one_change_and_round_trips() {
    use fem_core::AnalysisType;

    let mut app = editor_app();
    app.world_mut()
        .resource_mut::<AnalysisSetup>()
        .solver
        .analysis_type = AnalysisType::NlStatic;
    app.update();
    let undo_before_edit = app.world().resource::<UndoStack>().undo.len();
    click_widget(&mut app, "PlasticityOpen");
    click_widget(&mut app, "PlasticityBilinear");
    type_plasticity(&mut app, "PlasticityYield", "4.500000000001D2");
    type_plasticity(&mut app, "PlasticityModulus", "-1");
    click_widget(&mut app, "PlasticityApply");
    assert_eq!(plasticity(&app, 0), None);
    assert!(plasticity_status(&mut app).contains("nonnegative"));

    type_plasticity(&mut app, "PlasticityModulus", "0");
    click_widget(&mut app, "PlasticityApply");
    let expected = Some(Plasticity::Bilinear {
        initial_yield_stress: 450.0000000001,
        hardening_modulus: 0.0,
    });
    assert_eq!(plasticity(&app, 0), expected);
    assert_eq!(plasticity(&app, 1), None);
    assert_eq!(
        app.world().resource::<UndoStack>().undo.len(),
        undo_before_edit + 1
    );

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("edited.cnt");
    let setup = app.world().resource::<AnalysisSetup>();
    hecmw::write_cnt_file(&path, setup).unwrap();
    let loaded = hecmw::load_cnt_file(&path, &fem_core::FemMesh::demo_hex8(), 0).unwrap();
    assert!(
        loaded.import_issues.is_empty(),
        "{:?}",
        loaded.import_issues
    );
    assert_eq!(loaded.materials[0].plasticity, expected);

    click_widget(&mut app, "PlasticityOpen");
    click_widget(&mut app, "PlasticityApply");
    assert_eq!(
        app.world().resource::<UndoStack>().undo.len(),
        undo_before_edit + 1
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ControlLeft);
    key(&mut app, KeyCode::KeyZ);
    assert_eq!(plasticity(&app, 0), None);
}

#[test]
fn multilinear_paste_validates_the_table_and_stale_drafts_do_not_apply() {
    use fem_core::PlasticHardeningPoint;

    let mut app = editor_app();
    click_widget(&mut app, "PlasticityOpen");
    click_widget(&mut app, "PlasticityMultilinear");
    type_plasticity(
        &mut app,
        "PlasticityCurve",
        "450\t0\r\n608\t0.05\r\n780\t0.05",
    );
    click_widget(&mut app, "PlasticityApply");
    assert!(plasticity_status(&mut app).contains("strictly increasing"));
    assert_eq!(plasticity(&app, 0), None);
    type_plasticity(&mut app, "PlasticityCurve", "450, 0\n608, bad\n780, 0.5");
    click_widget(&mut app, "PlasticityApply");
    assert!(plasticity_status(&mut app).contains("Row 2"));

    type_plasticity(
        &mut app,
        "PlasticityCurve",
        "450\t0\r\n608\t0.05\r\n780,0.5",
    );
    assert_eq!(plasticity(&app, 0), None);
    click_widget(&mut app, "PlasticityApply");
    let expected = Some(Plasticity::Multilinear(vec![
        PlasticHardeningPoint {
            yield_stress: 450.0,
            plastic_strain: 0.0,
        },
        PlasticHardeningPoint {
            yield_stress: 608.0,
            plastic_strain: 0.05,
        },
        PlasticHardeningPoint {
            yield_stress: 780.0,
            plastic_strain: 0.5,
        },
    ]));
    assert_eq!(plasticity(&app, 0), expected);
    click_widget(&mut app, "PlasticityOpen");
    let curve = named_entity(&mut app, "PlasticityCurve");
    assert_eq!(
        editable_value(app.world().get::<EditableText>(curve).unwrap()),
        "4.5e2, 0e0\n6.08e2, 5e-2\n7.8e2, 5e-1"
    );
    click_widget(&mut app, "PlasticityElastic");
    key(&mut app, KeyCode::Escape);
    assert_eq!(plasticity(&app, 0), expected);

    click_widget(&mut app, "PlasticityOpen");
    click_widget(&mut app, "PlasticityElastic");
    app.world_mut()
        .resource_mut::<SelectedMaterialForSection>()
        .0 = Some("AL".into());
    click_widget(&mut app, "PlasticityApply");
    assert_eq!(plasticity(&app, 0), expected);
    assert_eq!(plasticity(&app, 1), None);

    click(&mut app, "MatSel_STEEL");
    click_widget(&mut app, "PlasticityOpen");
    click_widget(&mut app, "PlasticityElastic");
    click_widget(&mut app, "PlasticityApply");
    assert_eq!(plasticity(&app, 0), None);
}

fn plasticity(app: &App, index: usize) -> Option<Plasticity> {
    app.world().resource::<AnalysisSetup>().materials[index]
        .plasticity
        .clone()
}

fn plasticity_status(app: &mut App) -> String {
    app.world_mut()
        .query_filtered::<&Text, With<crate::plasticity_editor::Status>>()
        .single(app.world())
        .unwrap()
        .0
        .clone()
}

fn type_plasticity(app: &mut App, name: &str, value: &str) {
    let entity = named_entity(app, name);
    app.world_mut()
        .get_mut::<EditableText>(entity)
        .unwrap()
        .editor_mut()
        .set_text(value);
}

fn click_widget(app: &mut App, name: &str) {
    let entity = named_entity(app, name);
    crate::widget_test_input::click(app.world_mut(), entity);
    app.update();
}

#[test]
fn fluid_editor_shows_viscosity_and_requires_positive_density() {
    let mut app = editor_app();
    let fluid = FemMaterial {
        mesh_fluid_placeholder: true,
        ..FemMaterial::new("FLUID")
    };
    app.world_mut().resource_mut::<AnalysisSetup>().materials.push(fluid);
    app.world_mut().resource_mut::<SelectedMaterialForSection>().0 = Some("FLUID".into());
    app.update();
    for (field, display) in [
        (MaterialField::Young, Display::None),
        (MaterialField::Viscosity, Display::Flex),
        (MaterialField::Density, Display::Flex),
    ] {
        let input = input_entity(&mut app, field);
        let row = app.world().get::<ChildOf>(input).unwrap().parent();
        assert_eq!(app.world().get::<Node>(row).unwrap().display, display);
    }
    assert_eq!(text(&mut app, MaterialField::Viscosity), "");
    assert_eq!(text(&mut app, MaterialField::Density), "");
    type_value(&mut app, MaterialField::Density, "1000");
    key(&mut app, KeyCode::Enter);
    type_value(&mut app, MaterialField::Viscosity, "2.3e-3");
    key(&mut app, KeyCode::Enter);
    type_value(&mut app, MaterialField::Density, "");
    key(&mut app, KeyCode::Enter);
    let setup = app.world().resource::<AnalysisSetup>();
    let fluid = setup.material_by_name("FLUID").unwrap();
    assert_eq!(fluid.dynamic_viscosity, Some(2.3e-3));
    assert_eq!(fluid.density, Some(1000.0));
}

fn input_entity(app: &mut App, field: MaterialField) -> Entity {
    app.world_mut()
        .query::<(Entity, &MaterialValueInput)>()
        .iter(app.world())
        .find(|(_, input)| input.0 == field)
        .unwrap()
        .0
}

fn text(app: &mut App, field: MaterialField) -> String {
    let entity = input_entity(app, field);
    editable_value(app.world().get::<EditableText>(entity).unwrap())
}

fn type_value(app: &mut App, field: MaterialField, value: &str) -> Entity {
    let entity = input_entity(app, field);
    app.world_mut()
        .resource_mut::<InputFocus>()
        .set(entity, bevy::input_focus::FocusCause::Navigated);
    app.world_mut()
        .get_mut::<EditableText>(entity)
        .unwrap()
        .editor_mut()
        .set_text(value);
    app.update();
    entity
}

fn key(app: &mut App, code: KeyCode) {
    app.world_mut()
        .resource_mut::<UiKeyboardState>()
        .text_editing = false;
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(code);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
}

fn named_entity(app: &mut App, name: &str) -> Entity {
    app.world_mut()
        .query::<(Entity, &Name)>()
        .iter(app.world())
        .find(|(_, item)| item.as_str() == name)
        .unwrap()
        .0
}

fn click(app: &mut App, name: &str) {
    let entity = named_entity(app, name);
    app.world_mut()
        .entity_mut(entity)
        .insert(ButtonInteraction::Pressed);
    app.update();
    if let Ok(mut entity) = app.world_mut().get_entity_mut(entity) {
        entity.insert(ButtonInteraction::None);
    }
}

#[test]
fn material_domains_reject_invalid_values_but_allow_auxetic_poisson_ratios() {
    for field in MaterialField::ALL {
        for invalid in ["abc", "NaN", "inf", "-inf", "1e999", "1e-999", "--1"] {
            assert!(
                parse_material_value(field, invalid).is_err(),
                "{field:?} {invalid}"
            );
        }
        assert_eq!(
            parse_material_value(field, "1e-90").is_ok(),
            field.is_coefficient()
        );
    }
    for field in [MaterialField::Young, MaterialField::Density] {
        for invalid in ["-1", "0", "-0"] {
            assert!(parse_material_value(field, invalid).is_err());
        }
    }
    for invalid in ["-1", "-1.1", "0.5", "1", ""] {
        assert!(parse_material_value(MaterialField::Poisson, invalid).is_err());
    }
    assert_eq!(
        parse_material_value(MaterialField::Poisson, "-0.2"),
        Ok(Some(f64::from(-0.2_f32)))
    );
    assert_eq!(
        parse_material_value(MaterialField::Poisson, "0"),
        Ok(Some(0.0))
    );
    assert_eq!(
        parse_material_value(MaterialField::Density, " 7.85e-9 "),
        Ok(Some(f64::from(7.85e-9_f32)))
    );
    assert_eq!(parse_material_value(MaterialField::Density, " "), Ok(None));
    assert!(parse_material_value(MaterialField::Young, " ").is_err());
}

#[test]
fn displayed_values_round_trip_without_a_fixed_decimal_limit() {
    for value in [
        210_000.0,
        2.05e11,
        7.85e-9,
        0.33333334,
        5.0e-8,
        1.2345679e-28,
        f32::MIN_POSITIVE,
        f32::MAX,
    ] {
        assert_eq!(
            value_text(Some(value)).parse::<f32>().unwrap().to_bits(),
            value.to_bits()
        );
    }
    assert_eq!(value_text(None), "");
}

#[test]
fn imported_values_are_selected_without_converting_or_filling_missing_properties() {
    let mut app = editor_app();
    assert_eq!(
        app.world()
            .resource::<SelectedMaterialForSection>()
            .0
            .as_deref(),
        Some("STEEL")
    );
    assert_eq!(text(&mut app, MaterialField::Young), "210000");
    assert_eq!(
        text(&mut app, MaterialField::Density)
            .parse::<f32>()
            .unwrap(),
        7.85e-9
    );
    click(&mut app, "MatSel_AL");
    assert_eq!(text(&mut app, MaterialField::Density), "");
    assert_eq!(
        app.world().resource::<AnalysisSetup>().materials[1].density,
        None
    );
    assert!(app.world().resource::<UndoStack>().undo.is_empty());
}

#[test]
fn only_enter_commits_and_only_the_selected_property_is_changed() {
    let mut app = editor_app();
    let before = app.world().resource::<AnalysisSetup>().clone();
    type_value(&mut app, MaterialField::Young, "215123.45");
    assert_eq!(
        app.world().resource::<AnalysisSetup>().materials,
        before.materials
    );
    key(&mut app, KeyCode::Enter);
    let setup = app.world().resource::<AnalysisSetup>();
    assert_eq!(setup.materials[0].young_modulus, Some(215123.45));
    assert_eq!(
        setup.materials[0].poisson_ratio,
        before.materials[0].poisson_ratio
    );
    assert_eq!(setup.materials[0].density, before.materials[0].density);
    assert_eq!(setup.materials[1], before.materials[1]);
    assert_eq!(setup.sections, before.sections);
    assert!(app.world().resource::<InputFocus>().get().is_none());
    assert!(app.world().resource::<UiKeyboardState>().text_editing);
    assert_eq!(app.world().resource::<UndoStack>().undo.len(), 1);
}

#[test]
fn invalid_enter_does_not_modify_the_model_and_escape_restores_the_value() {
    let mut app = editor_app();
    let entity = type_value(&mut app, MaterialField::Poisson, "0.5");
    key(&mut app, KeyCode::Enter);
    assert_eq!(
        app.world().resource::<AnalysisSetup>().materials[0].poisson_ratio,
        Some(0.3)
    );
    assert_eq!(app.world().resource::<InputFocus>().get(), Some(entity));
    assert!(
        app.world()
            .resource::<MaterialEditorState>()
            .error
            .is_some()
    );
    key(&mut app, KeyCode::Escape);
    assert_eq!(text(&mut app, MaterialField::Poisson), "0.3");
    assert!(
        app.world()
            .resource::<MaterialEditorState>()
            .error
            .is_none()
    );
    assert!(app.world().resource::<UndoStack>().undo.is_empty());
}

#[test]
fn density_can_be_unset_without_affecting_elastic_constants() {
    let mut app = editor_app();
    type_value(&mut app, MaterialField::Density, "");
    key(&mut app, KeyCode::Enter);
    let material = &app.world().resource::<AnalysisSetup>().materials[0];
    assert_eq!(material.density, None);
    assert_eq!(material.young_modulus, Some(210_000.0));
    assert_eq!(material.poisson_ratio, Some(0.3));
}

#[test]
fn switching_material_or_page_cannot_commit_a_stale_draft() {
    for change_page in [false, true] {
        let mut app = editor_app();
        let before = app.world().resource::<AnalysisSetup>().materials.clone();
        type_value(&mut app, MaterialField::Young, "123");
        if change_page {
            *app.world_mut().resource_mut::<SidebarPage>() = SidebarPage::Solve;
        } else {
            app.world_mut()
                .resource_mut::<SelectedMaterialForSection>()
                .0 = Some("AL".to_string());
        }
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.world().resource::<AnalysisSetup>().materials, before);
        assert!(app.world().resource::<InputFocus>().get().is_none());
        assert_eq!(
            text(&mut app, MaterialField::Young),
            if change_page { "210000" } else { "69000" }
        );
    }
}

#[test]
fn reload_deletion_and_external_changes_invalidate_pending_input() {
    for action in 0..3 {
        let mut app = editor_app();
        type_value(&mut app, MaterialField::Young, "123");
        match action {
            0 => app.world_mut().resource_mut::<FemModelVersion>().bump(),
            1 => {
                app.world_mut()
                    .resource_mut::<AnalysisSetup>()
                    .materials
                    .remove(0);
            }
            _ => {
                app.world_mut().resource_mut::<AnalysisSetup>().materials[0].young_modulus =
                    Some(99.0);
            }
        }
        key(&mut app, KeyCode::Enter);
        assert!(app.world().resource::<InputFocus>().get().is_none());
        let expected = [210_000.0, 69_000.0, 99.0][action];
        assert_eq!(
            app.world().resource::<AnalysisSetup>().materials[0].young_modulus,
            Some(expected)
        );
    }
}

#[test]
fn an_empty_or_ambiguous_material_list_has_no_editable_fields() {
    for duplicate in [false, true] {
        let mut app = editor_app();
        if duplicate {
            app.world_mut()
                .resource_mut::<AnalysisSetup>()
                .add_material("STEEL", Some(123.0), Some(0.2), None);
        } else {
            app.world_mut()
                .resource_mut::<AnalysisSetup>()
                .materials
                .clear();
        }
        app.update();
        for panel in app
            .world_mut()
            .query_filtered::<&Node, With<MaterialFields>>()
            .iter(app.world())
        {
            assert_eq!(panel.display, Display::None);
        }
        let before = app.world().resource::<AnalysisSetup>().materials.clone();
        type_value(&mut app, MaterialField::Young, "123");
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.world().resource::<AnalysisSetup>().materials, before);
    }
}

#[test]
fn an_imported_nonfinite_value_can_be_repaired() {
    let mut app = editor_app();
    app.world_mut().resource_mut::<AnalysisSetup>().materials[0].young_modulus = Some(f32::NAN);
    app.update();
    type_value(&mut app, MaterialField::Young, "2.1e5");
    key(&mut app, KeyCode::Enter);
    assert_eq!(
        app.world().resource::<AnalysisSetup>().materials[0].young_modulus,
        Some(210_000.0)
    );
}

#[test]
fn library_choice_is_only_a_draft_and_project_choice_cancels_it() {
    let mut app = editor_app();
    click(&mut app, "Library_TI6AL4V");
    assert!(
        app.world()
            .resource::<MaterialLibraryState>()
            .draft()
            .is_none()
    );
    click(&mut app, "LibraryUnits_Millimetres");
    assert_eq!(
        app.world()
            .resource::<MaterialLibraryState>()
            .draft()
            .unwrap()
            .density,
        Some(4.42e-9)
    );
    assert_eq!(app.world().resource::<AnalysisSetup>().materials.len(), 2);
    assert!(
        app.world()
            .resource::<SelectedMaterialForSection>()
            .0
            .is_none()
    );
    assert!(app.world().resource::<UndoStack>().undo.is_empty());
    click(&mut app, "MatSel_AL");
    assert!(
        app.world()
            .resource::<MaterialLibraryState>()
            .draft()
            .is_none()
    );
    assert_eq!(text(&mut app, MaterialField::Young), "69000");
    *app.world_mut().resource_mut::<SidebarPage>() = SidebarPage::Model;
    click(&mut app, "Library_STEEL");
    assert!(
        app.world()
            .resource::<MaterialLibraryState>()
            .selected
            .is_none()
    );
}

#[test]
fn material_library_uses_the_fixed_standard_file_and_reload_only() {
    let mut app = editor_app();
    let mut names = app.world_mut().query::<&Name>();
    let names = names
        .iter(app.world())
        .map(|name| name.as_str().to_owned())
        .collect::<Vec<_>>();
    assert!(names.iter().any(|name| name == "ReloadMaterialLibrary"));
    assert!(!names.iter().any(|name| name == "OpenMaterialLibrary"));

    let expected =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("test-data/materials.toml");
    assert_eq!(
        app.world().resource::<MaterialLibraryState>().path,
        expected
    );
    let mut paths = app
        .world_mut()
        .query_filtered::<&Text, With<crate::material_library::LibraryPath>>();
    let path = paths.single(app.world()).unwrap();
    assert!(path.0.starts_with("Standard file: "));
    assert!(path.0.ends_with("materials.toml"));
}

#[test]
fn undo_redo_restores_material_constants_and_enter_on_unchanged_value_is_a_noop() {
    let mut app = editor_app();
    type_value(&mut app, MaterialField::Young, "210000");
    key(&mut app, KeyCode::Enter);
    assert!(app.world().resource::<UndoStack>().undo.is_empty());
    type_value(&mut app, MaterialField::Young, "215000");
    key(&mut app, KeyCode::Enter);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ControlLeft);
    key(&mut app, KeyCode::KeyZ);
    app.update();
    assert_eq!(text(&mut app, MaterialField::Young), "210000");
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ControlLeft);
    key(&mut app, KeyCode::KeyY);
    app.update();
    assert_eq!(text(&mut app, MaterialField::Young), "215000");
}

#[test]
fn object_material_and_confirmation_follow_reading_order() {
    let mut app = editor_app();
    let selector = named_entity(&mut app, "MaterialSelectorRow");
    let editor = named_entity(&mut app, "MaterialExactEditor");
    let sections = named_entity(&mut app, "SectionDefPanel");
    let parent = app.world().get::<ChildOf>(selector).unwrap().parent();
    for entity in [editor] {
        assert_eq!(app.world().get::<ChildOf>(entity).unwrap().parent(), parent);
    }
    let root = app.world().get::<ChildOf>(parent).unwrap().parent();
    assert_eq!(app.world().get::<ChildOf>(sections).unwrap().parent(), root);
    let target = named_entity(&mut app, "SectionDefEgrpRow");
    let children = app.world().get::<Children>(root).unwrap();
    let positions = [target, parent, sections]
        .map(|entity| children.iter().position(|child| child == entity).unwrap());
    assert!(positions[0] < positions[1] && positions[1] < positions[2]);
}

#[test]
fn material_editor_integrates_with_the_full_ui_schedule() {
    let mut app = App::new();
    crate::widget_test_input::enable_bsn(&mut app);
    app.init_asset::<bevy::shader::Shader>();
    app.add_plugins((
        interaction::InteractionPlugin,
        visualization::VisualizationPlugin,
        crate::UiPlugin,
    ));
    app.world_mut().schedule_scope(Update, |world, schedule| {
        schedule
            .initialize(world)
            .expect("UI schedule must have no dependency cycles or conflicting queries");
    });
}

#[test]
fn hyperelastic_fields_commit_precision_and_round_trip_through_cnt() {
    use MaterialField::*;
    for (model, initial, fields, edits) in [
        (
            "MOONEY-RIVLIN",
            "0.1486,0.4849,0.0789",
            [C10, C01, D],
            ["0.14860000000001", "-0.1", "0.07"],
        ),
        (
            "ARRUDA-BOYCE",
            "0.71,1.7029,0.1408",
            [Mu, LambdaM, D],
            ["0.71000000000001", "1.8", "0.16"],
        ),
    ] {
        let mut app = editor_app();
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("hyper.cnt");
        let mesh = fem_core::FemMesh::demo_hex8();
        std::fs::write(&path, format!("!SOLUTION, TYPE=NLSTATIC\n!MATERIAL, NAME=STEEL\n!HYPERELASTIC, TYPE={model}\n{initial}\n!END\n")).unwrap();
        let data = hecmw::load_cnt_file(&path, &mesh, 0).unwrap();
        assert!(data.import_issues.is_empty(), "{:?}", data.import_issues);
        data.merge_into(&mut app.world_mut().resource_mut::<AnalysisSetup>());
        app.update();
        for field in MaterialField::ALL {
            let input = input_entity(&mut app, field);
            let row = app.world().get::<ChildOf>(input).unwrap().parent();
            let expected = fields.contains(&field) || field == Density;
            assert_eq!(
                app.world().get::<Node>(row).unwrap().display == Display::Flex,
                expected
            );
        }
        for ((field, original), edit) in fields.into_iter().zip(initial.split(',')).zip(edits) {
            assert_eq!(text(&mut app, field), original);
            type_value(&mut app, field, edit);
            key(&mut app, KeyCode::Enter);
            assert_eq!(text(&mut app, field), edit);
        }
        type_value(&mut app, D, "0");
        key(&mut app, KeyCode::Enter);
        key(&mut app, KeyCode::Escape);
        assert_eq!(text(&mut app, D), edits[2]);
        let setup = app.world().resource::<AnalysisSetup>();
        let law = setup.materials[0].hyperelastic.unwrap();
        assert_eq!(law.coefficients(), edits.map(|v| v.parse::<f64>().unwrap()));
        hecmw::write_cnt_file(&path, setup).unwrap();
        let reloaded = hecmw::load_cnt_file(&path, &mesh, 0).unwrap();
        assert!(
            reloaded.import_issues.is_empty(),
            "{:?}",
            reloaded.import_issues
        );
        assert_eq!(reloaded.materials[0].hyperelastic, Some(law));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ControlLeft);
        key(&mut app, KeyCode::KeyZ);
        assert_eq!(
            app.world().resource::<AnalysisSetup>().materials[0]
                .hyperelastic
                .unwrap()
                .coefficients()[2],
            initial.split(',').last().unwrap().parse::<f64>().unwrap()
        );
    }
}

/// Exercise the same material widgets in an already loaded solver workflow.
fn open_project_material(app: &mut App) {
    let name = app.world().resource::<AnalysisSetup>().materials[0]
        .name
        .clone();
    crate::widget_test_input::enable_bsn(app);
    crate::widget_test_input::enable_menu_widgets(app);
    app.insert_resource(SidebarPage::Materials)
        .insert_resource(SelectedMaterialForSection(Some(name)))
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<InputFocus>()
        .init_resource::<UiKeyboardState>()
        .init_resource::<MaterialEditorState>()
        .init_resource::<crate::plasticity_editor::PlasticityEditor>()
        .add_systems(
            Update,
            (
                crate::plasticity_editor::update,
                material_numeric_input_system,
            )
                .chain(),
        );
    app.world_mut()
        .commands()
        .spawn(Node::default())
        .with_children(spawn_material_exact_editor);
    app.world_mut().flush();
    app.update();
}

pub(crate) fn edit_project_law(app: &mut App, field: &str, value: &str) {
    open_project_material(app);
    click_widget(app, "PlasticityOpen");
    type_plasticity(app, field, value);
    click_widget(app, "PlasticityApply");
    app.insert_resource(SidebarPage::Solve);
    app.update();
}

pub(crate) fn edit_project_coefficient(app: &mut App, field: MaterialField, value: &str) {
    open_project_material(app);
    let input = input_entity(app, field);
    crate::widget_test_input::focus_text_input(app, input);
    app.world_mut()
        .get_mut::<EditableText>(input)
        .unwrap()
        .editor_mut()
        .set_text(value);
    key(app, KeyCode::Enter);
    assert_eq!(text(app, field), value);
    app.insert_resource(SidebarPage::Solve);
    app.update();
}

#[test]
fn drucker_prager_draft_preserves_omitted_dilation_and_explicit_zero() {
    let mut app = editor_app();
    app.world_mut()
        .resource_mut::<AnalysisSetup>()
        .solver
        .analysis_type = fem_core::AnalysisType::NlStatic;
    app.update();
    click_widget(&mut app, "PlasticityOpen");
    click_widget(&mut app, "PlasticityDruckerPrager");
    type_plasticity(&mut app, "PlasticityCohesion", "500.00000000001");
    type_plasticity(&mut app, "PlasticityFriction", "90");
    type_plasticity(&mut app, "PlasticityDruckerModulus", "0");
    click_widget(&mut app, "PlasticityApply");
    assert!(plasticity_status(&mut app).contains("degrees"));
    assert_eq!(plasticity(&app, 0), None);
    type_plasticity(&mut app, "PlasticityFriction", "20");
    click_widget(&mut app, "PlasticityApply");
    let expected = Some(Plasticity::DruckerPrager {
        cohesion: 500.00000000001,
        friction_deg: 20.0,
        hardening_modulus: Some(0.0),
        dilation_deg: None,
    });
    assert_eq!(plasticity(&app, 0), expected);
    click_widget(&mut app, "PlasticityOpen");
    click_widget(&mut app, "PlasticityBilinear");
    click_widget(&mut app, "PlasticityDruckerPrager");
    type_plasticity(&mut app, "PlasticityDilation", "0");
    click_widget(&mut app, "PlasticityApply");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("edited.cnt");
    hecmw::write_cnt_file(&path, app.world().resource::<AnalysisSetup>()).unwrap();
    let loaded = hecmw::load_cnt_file(&path, &fem_core::FemMesh::demo_hex8(), 0).unwrap();
    assert!(
        loaded.import_issues.is_empty(),
        "{:?}",
        loaded.import_issues
    );
    assert_eq!(
        loaded.materials[0].plasticity,
        Some(Plasticity::DruckerPrager {
            cohesion: 500.00000000001,
            friction_deg: 20.0,
            hardening_modulus: Some(0.0),
            dilation_deg: Some(0.0),
        })
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ControlLeft);
    key(&mut app, KeyCode::KeyZ);
    assert_eq!(plasticity(&app, 0), expected);
}

#[test]
fn time_law_drafts_edit_relaxation_and_norton_without_changing_step_type() {
    use fem_core::{RelaxationTerm, TimeDependentLaw};
    let mut app = editor_app();
    app.world_mut()
        .resource_mut::<AnalysisSetup>()
        .solver
        .analysis_type = fem_core::AnalysisType::NlStatic;
    app.update();
    let law = |app: &App| {
        app.world().resource::<AnalysisSetup>().materials[0]
            .time_dependent
            .clone()
    };
    click_widget(&mut app, "PlasticityOpen");
    click_widget(&mut app, "ViscoelasticLaw");
    type_plasticity(&mut app, "RelaxationTerms", "0.5,0");
    click_widget(&mut app, "PlasticityApply");
    assert!(law(&app).is_none());
    type_plasticity(
        &mut app,
        "RelaxationTerms",
        "0.5, 1.00000000000001\n0.2\t5.0",
    );
    click_widget(&mut app, "PlasticityApply");
    let terms = Some(TimeDependentLaw::Viscoelastic(vec![
        RelaxationTerm {
            fraction: 0.5,
            relaxation_time: 1.00000000000001,
        },
        RelaxationTerm {
            fraction: 0.2,
            relaxation_time: 5.0,
        },
    ]));
    assert_eq!(law(&app), terms);
    click_widget(&mut app, "PlasticityOpen");
    click_widget(&mut app, "NortonLaw");
    type_plasticity(&mut app, "CreepA", "2.0000000000001D-10");
    type_plasticity(&mut app, "CreepN", "5");
    type_plasticity(&mut app, "CreepM", "-1");
    click_widget(&mut app, "PlasticityApply");
    assert_eq!(law(&app), terms);
    type_plasticity(&mut app, "CreepM", "0");
    click_widget(&mut app, "PlasticityApply");
    assert_eq!(
        law(&app),
        Some(TimeDependentLaw::Norton {
            a: 2.0000000000001e-10,
            n: 5.0,
            m: 0.0
        })
    );
    click_widget(&mut app, "PlasticityOpen");
    type_plasticity(&mut app, "CreepM", "1");
    click_widget(&mut app, "PlasticityCancel");
    let setup = app.world().resource::<AnalysisSetup>();
    assert!(setup.solver.nonlinear_steps.is_empty());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("time.cnt");
    hecmw::write_cnt_file(&path, setup).unwrap();
    let after = hecmw::load_cnt_file(&path, &fem_core::FemMesh::demo_hex8(), 0).unwrap();
    assert!(after.import_issues.is_empty(), "{:?}", after.import_issues);
    assert_eq!(
        after.materials[0].time_dependent,
        Some(TimeDependentLaw::Norton {
            a: 2.0000000000001e-10,
            n: 5.0,
            m: 0.0
        })
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ControlLeft);
    key(&mut app, KeyCode::KeyZ);
    assert_eq!(law(&app), terms);
}

#[test]
fn neo_hooke_fields_accept_pointer_focus_and_keep_two_coefficients() {
    let mut app = editor_app();
    let mut mat = fem_core::FemMaterial::new("STEEL".to_string());
    mat.hyperelastic = Some(fem_core::Hyperelastic::NeoHooke {
        c10: 1000.,
        d: 5e-5,
    });
    app.world_mut().resource_mut::<AnalysisSetup>().materials[0] = mat;
    app.update();
    for (field, edit) in [(MaterialField::C10, "975"), (MaterialField::D, "0.00006")] {
        let input = input_entity(&mut app, field);
        crate::widget_test_input::focus_text_input(&mut app, input);
        app.world_mut()
            .get_mut::<EditableText>(input)
            .unwrap()
            .editor_mut()
            .set_text(edit);
        key(&mut app, KeyCode::Enter);
    }
    let law = app.world().resource::<AnalysisSetup>().materials[0]
        .hyperelastic
        .unwrap();
    assert_eq!(law.coefficients(), [975., 6e-5]);
    for (shortcut, c10, d) in [
        (KeyCode::KeyZ, "975", "0.00005"),
        (KeyCode::KeyZ, "1000", "0.00005"),
        (KeyCode::KeyY, "975", "0.00005"),
        (KeyCode::KeyY, "975", "0.00006"),
    ] {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ControlLeft);
        key(&mut app, shortcut);
        app.update();
        assert_eq!(text(&mut app, MaterialField::C10), c10);
        assert_eq!(text(&mut app, MaterialField::D), d);
    }
}
