//! Saves a reviewed face selection as mesh-scoped surface groups.
use crate::ButtonInteraction;
use crate::face_editor::selected_face_parts;
use crate::layout::{ChildSceneExt, SidebarPage, SidebarPageContent};
use crate::measurement::editable_value;
use crate::selection_ui::{selection_action_button, selection_button_color};
use crate::step_import::StepImport;
use bevy::{
    input_focus::{FocusCause, InputFocus, tab_navigation::TabIndex},
    prelude::*,
    text::EditableText,
    ui_widgets::TextInput,
};
use fem_core::{FemEntityRef, FemModel, FemModelVersion};
use selection::SelectionState;

const INPUT_BORDER: Color = Color::srgb(0.34, 0.40, 0.44);
const INPUT_FOCUS_BORDER: Color = Color::srgb(0.57, 0.86, 0.92);

#[derive(Component)]
pub(crate) struct OpenSurfaceGroupButton;

#[derive(Component)]
pub(crate) enum SurfaceGroupButton {
    Save,
    Cancel,
}

#[derive(Component)]
pub(crate) struct SurfaceGroupForm;

#[derive(Component)]
pub(crate) struct SurfaceGroupName;

#[derive(Component)]
pub(crate) struct SurfaceGroupStatus;

pub(crate) struct SurfaceGroupDraft {
    page: SidebarPage,
    model_version: u64,
    targets: Vec<FemEntityRef>,
    meshes: Vec<usize>,
}

pub(crate) fn spawn_surface_group_form(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn_scene(bsn! {
            Node {
                display: Display::None,
                flex_direction: FlexDirection::Column,
                row_gap: px(4.0),
            }
            Name::new("SurfaceGroupForm")
        })
        .insert(SurfaceGroupForm)
        .with_children(|form| {
            form.spawn_scene(bsn! {
                Text::new("Surface group name")
                TextFont { font_size: FontSize::Px(10.5) }
                TextColor(Color::WHITE)
            });
            form.spawn_scene(bsn! {
                Node {
                    height: px(26.0),
                    min_width: px(0.0),
                    padding: UiRect::axes(px(6.0), px(3.0)),
                    border: UiRect::all(px(1.0)),
                    border_radius: BorderRadius::all(px(4.0)),
                }
                TextFont { font_size: FontSize::Px(11.5) }
                TextColor(Color::WHITE)
                BorderColor::all(INPUT_BORDER)
                BackgroundColor(Color::srgb(0.075, 0.09, 0.10))
                Name::new("SurfaceGroupName")
            })
            .insert((
                TextInput,
                TabIndex(0),
                EditableText {
                    allow_newlines: false,
                    visible_width: Some(32.0),
                    ..EditableText::new("")
                },
                SurfaceGroupName,
            ));
            form.spawn_scene(bsn! {
                Node {
                    flex_direction: FlexDirection::Row,
                    column_gap: px(6.0),
                }
            })
            .with_children(|row| {
                selection_action_button(
                    row,
                    "Save Group",
                    SurfaceGroupButton::Save,
                    "SaveSurfaceGroup",
                );
                selection_action_button(
                    row,
                    "Cancel",
                    SurfaceGroupButton::Cancel,
                    "CancelSurfaceGroup",
                );
            });
        });
    parent
        .spawn_scene(bsn! {
            Text::default()
            TextFont { font_size: FontSize::Px(10.5) }
            TextColor(Color::srgb(0.61, 0.79, 0.90))
            Name::new("SurfaceGroupStatus")
        })
        .insert(SurfaceGroupStatus);
}

pub(crate) fn update_surface_group_editor(
    page: Res<SidebarPage>,
    step: Res<StepImport>,
    version: Res<FemModelVersion>,
    mut model: Option<ResMut<FemModel>>,
    selection: Res<SelectionState>,
    keys: Res<ButtonInput<KeyCode>>,
    mut focus: ResMut<InputFocus>,
    mut draft: Local<Option<SurfaceGroupDraft>>,
    open: Query<(&Node, Ref<ButtonInteraction>), With<OpenSurfaceGroupButton>>,
    mut form: Query<&mut Node, (With<SurfaceGroupForm>, Without<OpenSurfaceGroupButton>)>,
    mut input: Query<(Entity, &mut EditableText, &mut BorderColor), With<SurfaceGroupName>>,
    mut status: Query<&mut Text, With<SurfaceGroupStatus>>,
    mut buttons: Query<(
        &SurfaceGroupButton,
        Ref<ButtonInteraction>,
        &mut BackgroundColor,
    )>,
) {
    let (Ok(mut form), Ok((field, mut input, mut border)), Ok(mut status)) =
        (form.single_mut(), input.single_mut(), status.single_mut())
    else {
        return;
    };
    let available = SidebarPageContent::selection_summary().contains(*page)
        && !(*page == SidebarPage::Model && step.is_active());

    if !available || page.is_changed() || version.is_changed() {
        status.clear();
    }
    if draft.as_ref().is_some_and(|draft| {
        !available
            || draft.page != *page
            || draft.model_version != version.value
            || model.is_none()
            || draft.targets != selection.targets
    }) {
        *draft = None;
        if available {
            status.0 = "Selection or model changed. Review the faces before saving.".into();
        }
    }

    if available
        && open
            .iter()
            .any(|(node, interaction)| node.display != Display::None && pressed(&interaction))
        && let Some(parts) = model
            .as_deref()
            .and_then(|model| selected_face_parts(model, &selection))
    {
        status.0 = if parts.len() > 1 {
            "Saves one group with this name on each selected part.".into()
        } else {
            String::new()
        };
        input.editor_mut().set_text("");
        focus.set(field, FocusCause::Navigated);
        *draft = Some(SurfaceGroupDraft {
            page: *page,
            model_version: version.value,
            targets: selection.targets.clone(),
            meshes: parts.into_keys().collect(),
        });
    }

    let mut save =
        focus.get() == Some(field) && keys.just_pressed(KeyCode::Enter) && !input.is_composing();
    let mut cancel = false;
    for (action, interaction, mut color) in &mut buttons {
        color.set_if_neq(BackgroundColor(selection_button_color(*interaction)));
        if pressed(&interaction) {
            match action {
                SurfaceGroupButton::Save => save = true,
                SurfaceGroupButton::Cancel => cancel = true,
            }
        }
    }

    if let Some(review) = draft.as_ref() {
        if cancel {
            status.clear();
            *draft = None;
        } else if save && let Some(model) = model.as_mut() {
            let text = editable_value(&input);
            let name = text.trim();
            if let Err(error) = validate_name(name, model, &review.meshes) {
                status.0 = error;
                focus.set(field, FocusCause::Navigated);
            } else {
                let count = model.create_surface_set_from_targets(name, &review.targets);
                status.0 = format!("Saved {name} · {count} selected faces.");
                *draft = None;
            }
        }
    }

    form.display = if draft.is_some() {
        Display::Flex
    } else {
        if focus.get() == Some(field) {
            focus.clear();
        }
        Display::None
    };
    border.set_if_neq(BorderColor::all(if focus.get() == Some(field) {
        INPUT_FOCUS_BORDER
    } else {
        INPUT_BORDER
    }));
}

fn pressed(interaction: &Ref<ButtonInteraction>) -> bool {
    interaction.is_changed() && **interaction == ButtonInteraction::Pressed
}

fn validate_name(name: &str, model: &FemModel, meshes: &[usize]) -> Result<(), String> {
    let valid_chars = name
        .bytes()
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == b'_')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
    if !valid_chars || name.len() > 63 {
        return Err("Use up to 63 letters, digits, underscores, or hyphens. Start with a letter or underscore.".into());
    }
    // HEC-MW reads group names case-insensitively and reserves this prefix.
    let uppercase = name.to_ascii_uppercase();
    if uppercase.starts_with("HECMW") {
        return Err("Names beginning with HECMW are reserved.".into());
    }
    // These bare tokens are recognized as keywords in the mesh lexer.
    if matches!(
        uppercase.as_str(),
        "ABSOLUTE"
            | "BEAM"
            | "C"
            | "COMPOSITE"
            | "DEFINITION"
            | "EGRP"
            | "GENERATE"
            | "INP"
            | "INPUT"
            | "INTERFACE"
            | "ITEM"
            | "MATERIAL"
            | "MATITEM"
            | "NAME"
            | "NASTRAN"
            | "NGRP"
            | "NODE-ELEM"
            | "NODE-SURF"
            | "R"
            | "RELATIVE"
            | "SECOPT"
            | "SECTION"
            | "SGRP"
            | "SHELL"
            | "SOLID"
            | "STEPTIME"
            | "SUBITEM"
            | "SURF-SURF"
            | "SYSTEM"
            | "TABLE"
            | "TABULAR"
            | "TEMPERATURE"
            | "TIME"
            | "TIMEVALUE"
            | "TOTALTIME"
            | "TYPE"
            | "VALUE"
            | "VALUETIME"
    ) {
        return Err("This name is reserved by the HEC-MW mesh format.".into());
    }
    for &mesh_index in meshes {
        if model.meshes[mesh_index]
            .surface_sets
            .iter()
            .any(|group| group.name.eq_ignore_ascii_case(name))
        {
            let part = crate::selection_ui::mesh_label(Some(model), mesh_index);
            return Err(format!("{part} already has a surface group named {name}."));
        }
    }
    Ok(())
}
