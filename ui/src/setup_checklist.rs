//! Summarizes the model setup and links to the existing assignment editors.
use crate::layout::{ChildSceneExt, SidebarPage, SidebarPageButton};
use crate::selection_ui::mesh_label;
use crate::{ButtonInteraction, InteractionButton};
use bevy::{prelude::*, ui_widgets::ScrollIntoView};
use fem_core::{AnalysisSetup, FemModel, FemModelVersion};

const TEXT_MAIN: Color = Color::srgb(0.88, 0.92, 0.94);
const TEXT_MUTED: Color = Color::srgb(0.60, 0.68, 0.72);
const DEFINED: Color = Color::srgb(0.60, 0.84, 0.70);
const REVIEW: Color = Color::srgb(1.00, 0.74, 0.43);

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChecklistItem {
    Materials,
    BoundaryConditions,
    Loads,
}

impl ChecklistItem {
    fn page(self) -> SidebarPage {
        match self {
            Self::Materials => SidebarPage::Materials,
            Self::BoundaryConditions | Self::Loads => SidebarPage::Loads,
        }
    }
}

#[derive(Component)]
pub(crate) struct ChecklistStatus(ChecklistItem);

#[derive(Component)]
pub(crate) struct ChecklistAnchor(pub ChecklistItem);

pub(crate) fn spawn(parent: &mut ChildSpawnerCommands) {
    for (item, title, name) in [
        (ChecklistItem::Materials, "Materials", "ChecklistMaterials"),
        (
            ChecklistItem::BoundaryConditions,
            "Boundary Conditions",
            "ChecklistBoundaryConditions",
        ),
        (ChecklistItem::Loads, "Loads", "ChecklistLoads"),
    ] {
        parent
            .spawn_scene(bsn! {
                InteractionButton
                Node {
                    width: percent(100.0),
                    padding: UiRect::axes(px(8.0), px(5.0)),
                    column_gap: px(6.0),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    border: UiRect::all(px(1.0)),
                    border_radius: BorderRadius::all(px(5.0)),
                }
                BackgroundColor(Color::srgb(0.10, 0.12, 0.14))
                BorderColor::all(Color::srgb(0.34, 0.40, 0.44))
                Name::new(name)
            })
            .insert((SidebarPageButton::Page(item.page()), item))
            .with_children(|button| {
                button
                    .spawn_scene(bsn! {
                        Node {
                            flex_direction: FlexDirection::Column,
                            flex_grow: 1.0,
                            min_width: px(0.0),
                            row_gap: px(2.0),
                        }
                    })
                    .with_children(|row| {
                        row.spawn_scene(bsn! {
                            Text::new(title)
                            TextFont { font_size: FontSize::Px(11.5) }
                            TextColor(TEXT_MAIN)
                        });
                        row.spawn_scene(bsn! {
                            Text::default()
                            TextFont { font_size: FontSize::Px(10.5) }
                            TextColor(TEXT_MUTED)
                            Name::new(format!("{name}Status"))
                        })
                        .insert(ChecklistStatus(item));
                    });
                button.spawn_scene(bsn! {
                    Text::new("›")
                    TextFont { font_size: FontSize::Px(14.0) }
                    TextColor(TEXT_MUTED)
                });
            });
    }
}

pub(crate) fn reveal_settings(
    page: Res<SidebarPage>,
    buttons: Query<(&ChecklistItem, Ref<ButtonInteraction>)>,
    anchors: Query<(Entity, &ChecklistAnchor)>,
    mut commands: Commands,
) {
    if let Some((item, _)) = buttons.iter().find(|(item, interaction)| {
        item.page() == *page
            && interaction.is_changed()
            && **interaction == ButtonInteraction::Pressed
    }) && let Some((entity, _)) = anchors.iter().find(|(_, anchor)| anchor.0 == *item)
    {
        commands.trigger(ScrollIntoView { entity });
    }
}

pub(crate) fn update(
    model: Option<Res<FemModel>>,
    version: Res<FemModelVersion>,
    setup: Res<AnalysisSetup>,
    mut labels: Query<(&ChecklistStatus, &mut Text, &mut TextColor)>,
) {
    if !setup.is_changed()
        && !version.is_changed()
        && !model.as_ref().is_some_and(|model| model.is_changed())
        && !labels.iter_mut().any(|(_, text, _)| text.is_added())
    {
        return;
    }

    let materials = material_status(model.as_deref(), &setup);
    let constraints = setup.boundary_conditions.len();
    let nodal = setup.nodal_loads.len();
    let distributed = setup.distributed_loads.len();
    let boundary_status = format!("{constraints} defined");
    let load_status = format!("{nodal} nodal · {distributed} distributed");

    for (label, mut text, mut color) in &mut labels {
        let (value, tint) = match label.0 {
            ChecklistItem::Materials => (materials.0.as_str(), materials.1),
            ChecklistItem::BoundaryConditions if constraints > 0 => {
                (boundary_status.as_str(), DEFINED)
            }
            ChecklistItem::Loads if nodal + distributed > 0 => (load_status.as_str(), DEFINED),
            ChecklistItem::Loads | ChecklistItem::BoundaryConditions => ("None defined", REVIEW),
        };
        text.set_if_neq(Text::new(value));
        color.set_if_neq(TextColor(tint));
    }
}

fn material_status(model: Option<&FemModel>, setup: &AnalysisSetup) -> (String, Color) {
    let mut total = 0;
    let mut unassigned = 0;
    let mut invalid = 0;
    let mut affected_parts = 0;
    let mut part_names = Vec::new();

    if let Some(model) = model {
        for (index, mesh) in model.meshes.iter().enumerate() {
            total += mesh.elements.len();
            let issues = visualization::count_material_assignment_issues(setup, index, mesh);
            unassigned += issues.unassigned;
            invalid += issues.invalid;
            if issues.unassigned + issues.invalid > 0 {
                affected_parts += 1;
                if part_names.len() < 3 {
                    part_names.push(mesh_label(Some(model), index));
                }
            }
        }
    }

    if total == 0 {
        return ("No mesh elements".into(), TEXT_MUTED);
    }
    if affected_parts == 0 {
        let assigned = if total == 1 {
            "1 element assigned".into()
        } else {
            format!("All {total} elements assigned")
        };
        return (assigned, DEFINED);
    }

    let issues = match (unassigned, invalid) {
        (0, 1) => "1 invalid assignment".into(),
        (0, _) => format!("{invalid} invalid assignments"),
        (1, 0) => "1 unassigned element".into(),
        (_, 0) => format!("{unassigned} unassigned elements"),
        _ => format!("{unassigned} unassigned · {invalid} invalid"),
    };
    let mut parts = part_names.join(", ");
    if affected_parts > part_names.len() {
        let remaining = affected_parts - part_names.len();
        parts.push_str(&format!(" +{remaining} more"));
    }
    (format!("{issues}\n{parts}"), REVIEW)
}
