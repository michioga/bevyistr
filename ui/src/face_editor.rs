use crate::ButtonInteraction;
use crate::bc_loads_ui::{ActiveLoadEditor, SelectedDloadKind};
use crate::boundary_editor::BoundaryLoadEditorState;
use crate::contact_ui::{ContactDefinitionSettings, ContactPairKind};
use crate::layout::{ChildSceneExt, SidebarPage};
use crate::material_library::MaterialLibraryState;
use crate::materials_ui::{
    AssignmentTarget, MaterialFaceSource, MaterialFaceSourceDetails, SelectedEgrp,
    SelectedMaterialForSection, choose_assignment_target,
};
use crate::selection_ui::mesh_label;
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::ui_widgets::ScrollIntoView;
use fem_core::{FaceId, FemEntityId, FemModel, FemModelVersion};
use selection::SelectionState;
use std::collections::BTreeMap;
use visualization::ContactDraftPreview;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FaceEditor {
    FixedConstraint,
    Pressure,
    Contact,
    Material,
}

impl FaceEditor {
    pub(crate) fn page(self) -> SidebarPage {
        match self {
            Self::FixedConstraint | Self::Pressure => SidebarPage::Loads,
            Self::Contact => SidebarPage::Contact,
            Self::Material => SidebarPage::Materials,
        }
    }
}

/// Retained until UI layout has placed the newly opened editor.
#[derive(Resource, Default)]
pub(crate) struct FaceEditorRequest(pub Option<FaceEditor>);

#[derive(Component)]
pub(crate) struct FaceEditorAnchor(pub FaceEditor);

#[derive(Component)]
pub(crate) enum FaceEditorText {
    Targets,
    SinglePartHint,
}

pub(crate) fn spawn_face_editor_text(parent: &mut ChildSpawnerCommands, kind: FaceEditorText) {
    parent
        .spawn_scene(bsn! {
            Text::default()
            Node { display: Display::None }
            TextFont { font_size: FontSize::Px(10.5) }
            TextColor(Color::srgb(0.61, 0.79, 0.90))
        })
        .insert(kind);
}

pub(crate) fn open_from_selected_faces(
    model: Option<Res<FemModel>>,
    selection: Res<SelectionState>,
    buttons: Query<(&FaceEditor, &Node, Ref<ButtonInteraction>)>,
    mut request: ResMut<FaceEditorRequest>,
    mut load_kind: ResMut<SelectedDloadKind>,
    mut active_load: ResMut<ActiveLoadEditor>,
    mut boundary: ResMut<BoundaryLoadEditorState>,
    mut focus: ResMut<InputFocus>,
    mut contact: ResMut<ContactDefinitionSettings>,
    draft: Res<ContactDraftPreview>,
    version: Res<FemModelVersion>,
    mut material_source: ResMut<MaterialFaceSource>,
    mut target: ResMut<SelectedEgrp>,
    mut material: ResMut<SelectedMaterialForSection>,
    mut library: ResMut<MaterialLibraryState>,
) {
    let Some(editor) = buttons.iter().find_map(|(&editor, node, interaction)| {
        (node.display != Display::None
            && interaction.is_changed()
            && *interaction == ButtonInteraction::Pressed)
            .then_some(editor)
    }) else {
        return;
    };
    let Some(parts) = model
        .as_deref()
        .and_then(|model| selected_face_parts(model, &selection))
    else {
        return;
    };

    match editor {
        FaceEditor::FixedConstraint => {
            focus.clear();
            boundary.set_constraint_preset(1, 3);
            active_load.set_if_neq(ActiveLoadEditor::None);
        }
        FaceEditor::Pressure => {
            *load_kind = SelectedDloadKind::Pressure;
            *active_load = ActiveLoadEditor::Distributed;
        }
        FaceEditor::Contact if parts.len() == 1 => {
            if draft.slave.is_none() {
                contact.pair_kind = ContactPairKind::SurfaceSurface;
            }
            contact.message = match contact.pair_kind {
                ContactPairKind::SurfaceSurface => {
                    "Capture the selected faces as Slave or Master".to_owned()
                }
                ContactPairKind::NodeSurface => "Capture the selected faces as Master".to_owned(),
            };
        }
        FaceEditor::Material if parts.len() == 1 => {
            let (mesh_index, faces) = parts.into_iter().next().unwrap();
            focus.clear();
            choose_assignment_target(
                &mut target,
                Some(AssignmentTarget {
                    mesh_index,
                    group: None,
                }),
                &mut material,
                &mut library,
            );
            // The Materials viewport switches to part picking and clears the face selection.
            material_source.0 = Some(MaterialFaceSourceDetails {
                mesh_index,
                model_version: version.value,
                label: part_face_label(model.as_deref(), mesh_index, faces),
            });
        }
        FaceEditor::Contact | FaceEditor::Material => return,
    }

    request.0 = Some(editor);
}

pub(crate) fn reveal_opened_editor(
    mut request: ResMut<FaceEditorRequest>,
    page: Res<SidebarPage>,
    anchors: Query<(Entity, &FaceEditorAnchor)>,
    mut commands: Commands,
) {
    let Some(editor) = request.0 else {
        return;
    };
    request.0 = None;
    if editor.page() == *page
        && let Some((entity, _)) = anchors.iter().find(|(_, anchor)| anchor.0 == editor)
    {
        commands.trigger(ScrollIntoView { entity });
    }
}

pub(crate) fn selected_face_parts(
    model: &FemModel,
    selection: &SelectionState,
) -> Option<BTreeMap<usize, Vec<FaceId>>> {
    let mut parts = BTreeMap::<_, Vec<_>>::new();
    for target in &selection.targets {
        let FemEntityId::Face(id) = target.entity else {
            return None;
        };
        let face = model
            .meshes
            .get(target.mesh_index)?
            .cached_boundary_faces()
            .get(id.0 as usize)?;
        if face.id != id || face.element_face_ref().is_none() {
            return None;
        }
        parts.entry(target.mesh_index).or_default().push(id);
    }
    (!parts.is_empty()).then_some(parts)
}

pub(crate) fn part_face_label(
    model: Option<&FemModel>,
    mesh_index: usize,
    mut faces: Vec<FaceId>,
) -> String {
    let name = mesh_label(model, mesh_index);
    faces.sort_unstable();
    faces.dedup();

    let mut ranges = Vec::new();
    let mut ids = faces.into_iter().map(|face| face.0).peekable();
    while let Some(first) = ids.next() {
        let mut last = first;
        while ids
            .peek()
            .copied()
            .is_some_and(|next| last.checked_add(1) == Some(next))
        {
            last = ids.next().unwrap();
        }
        ranges.push(if first == last {
            first.to_string()
        } else {
            format!("{first}–{last}")
        });
    }
    let ids = ranges.join(", ");
    format!("{name} · Face IDs {ids}")
}
