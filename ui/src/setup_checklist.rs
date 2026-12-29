//! Summarizes the model setup and links to the existing assignment editors.
use crate::layout::{ChildSceneExt, SidebarPage, SidebarPageButton};
use crate::selection_ui::mesh_label;
use crate::{ButtonInteraction, InteractionButton};
use bevy::{prelude::*, text::LineBreak, ui_widgets::ScrollIntoView};
use fem_core::{AnalysisSetup, FemModel, FemModelVersion};

const TEXT_MAIN: Color = Color::srgb(0.88, 0.92, 0.94);
const TEXT_MUTED: Color = Color::srgb(0.60, 0.68, 0.72);
const DEFINED: Color = Color::srgb(0.60, 0.84, 0.70);
use crate::workflow::{Level, SetupAdvice};

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChecklistItem {
    Materials,
    BoundaryConditions,
    Loads,
    Contact,
}

impl ChecklistItem {
    pub(crate) fn page(self) -> SidebarPage {
        match self {
            Self::Materials => SidebarPage::Materials,
            Self::BoundaryConditions | Self::Loads => SidebarPage::Loads,
            Self::Contact => SidebarPage::Contact,
        }
    }
}

#[derive(Component)]
pub(crate) struct ChecklistStatus(ChecklistItem);

#[derive(Component)]
pub(crate) struct ChecklistAnchor(pub ChecklistItem);

pub(crate) fn spawn(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn_scene(bsn! {
            Text::new("PRE-ANALYSIS CHECKLIST")
            TextColor(Color::srgba(0.44, 0.60, 0.72, 0.90))
            TextLayout { linebreak: LineBreak::WordOrCharacter }
            Node { margin: UiRect::vertical(px(6.0)) }
        })
        .insert(crate::ui_font::heading_font(9.5));

    for (item, title, name) in [
        (ChecklistItem::Materials, "Materials", "ChecklistMaterials"),
        (
            ChecklistItem::BoundaryConditions,
            "Constraints",
            "ChecklistBoundaryConditions",
        ),
        (ChecklistItem::Loads, "Loads", "ChecklistLoads"),
        (ChecklistItem::Contact, "Contact", "ChecklistContact"),
    ] {
        parent
            .spawn_scene(bsn! {
                InteractionButton
                Node {
                    width: percent(100.0),
                    padding: UiRect::axes(px(5.0), px(4.0)),
                    margin: UiRect::bottom(px(4.0)),
                    column_gap: px(3.0),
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
                            TextFont { font_size: FontSize::Px(10.5) }
                            TextColor(TEXT_MAIN)
                            TextLayout { linebreak: LineBreak::WordOrCharacter }
                        });
                        row.spawn_scene(bsn! {
                            Text::default()
                            TextFont { font_size: FontSize::Px(10.0) }
                            TextColor(TEXT_MUTED)
                            TextLayout { linebreak: LineBreak::WordOrCharacter }
                            Name::new(format!("{name}Status"))
                        })
                        .insert(ChecklistStatus(item));
                    });
                button.spawn_scene(bsn! {
                    Text::new("›")
                    Node { flex_shrink: 0.0 }
                    TextFont { font_size: FontSize::Px(13.0) }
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
    mut buttons: Query<(&ChecklistItem, &mut SidebarPageButton)>,
    mut had_model: Local<bool>,
    mut advice: Query<&mut SetupAdvice>,
    mut labels: Query<(&ChecklistStatus, &mut Text, &mut TextColor)>,
) {
    let presence_changed = *had_model != model.is_some();
    *had_model = model.is_some();
    if !setup.is_changed()
        && !version.is_changed()
        && !model.as_ref().is_some_and(|model| model.is_changed())
        && !presence_changed
        && !labels.iter_mut().any(|(_, text, _)| text.is_added())
    {
        return;
    }

    let materials = material_status(model.as_deref(), &setup);
    if let Ok(mut advice) = advice.single_mut() {
        advice.set_if_neq(SetupAdvice::new(&setup, materials.1));
    }
    let heat = setup.solver.analysis_type == fem_core::AnalysisType::Heat;
    let heat_result = setup.solver.temperature_result.is_some();
    let temperatures = setup.solver.applied_temperatures.len() + usize::from(heat_result);
    let temperature_only = temperatures > 0 && setup.nodal_loads.is_empty()
        && setup.distributed_loads.is_empty();
    for (item, mut button) in &mut buttons {
        if *item == ChecklistItem::Loads {
            *button = SidebarPageButton::Page(if heat || temperature_only || setup.solver.frequency.is_some() {
                SidebarPage::Solve
            } else {
                item.page()
            });
        } else if *item == ChecklistItem::BoundaryConditions {
            *button = SidebarPageButton::Page(if heat {
                SidebarPage::Solve
            } else {
                item.page()
            });
        }
    }
    let constraints = if heat {
        setup.solver.fixed_temperatures.len() + setup.solver.heat_exchanges.len()
    } else {
        setup.boundary_conditions.len()
    };
    let flux_status = format!("{} heat fluxes", setup.solver.heat_fluxes.len());
    let harmonic = setup
        .solver
        .frequency
        .as_ref()
        .map(|f| format!("{} harmonic", f.loads.len()));
    let nodal = setup.nodal_loads.len();
    let distributed = setup.distributed_loads.len();
    let boundary_status = if heat {
        format!(
            "{} fixed · {} film/rad",
            setup.solver.fixed_temperatures.len(),
            setup.solver.heat_exchanges.len()
        )
    } else {
        format!("{constraints} defined")
    };
    let mut load_status = format!("{nodal} nodal · {distributed} distributed");
    if temperature_only {
        load_status = if heat_result { format!("Heat RES through {}", setup.solver.temperature_result.unwrap().last) } else {
            format!("{temperatures} temperature rows")
        };
    } else if temperatures > 0 {
        load_status.push_str(&format!(" · {temperatures} temp."));
    }
    let (contact_status, contact_color) = match model.as_deref() {
        None => ("No model".into(), TEXT_MUTED),
        Some(model) => match model.contacts.len() {
            0 => ("None defined".into(), TEXT_MUTED),
            1 => ("1 pair defined".into(), DEFINED),
            pairs => (format!("{pairs} pairs defined"), DEFINED),
        },
    };

    for (label, mut text, mut color) in &mut labels {
        let (value, tint) = match label.0 {
            ChecklistItem::Materials => (materials.0.as_str(), materials.1.color()),
            ChecklistItem::BoundaryConditions if constraints > 0 => {
                (boundary_status.as_str(), DEFINED)
            }
            ChecklistItem::Loads if heat && !setup.solver.heat_fluxes.is_empty() => {
                (flux_status.as_str(), DEFINED)
            }
            ChecklistItem::Loads if harmonic.is_some() => (harmonic.as_deref().unwrap(), DEFINED),
            ChecklistItem::Loads if nodal + distributed + temperatures > 0 => (load_status.as_str(), DEFINED),
            ChecklistItem::Loads if heat => ("Not required", TEXT_MUTED),
            ChecklistItem::Loads if setup.solver.analysis_type == fem_core::AnalysisType::Eigen => ("Not required", TEXT_MUTED),
            ChecklistItem::Loads if setup.solver.initial_velocity.is_some() => ("Initial velocity", DEFINED),
            ChecklistItem::Loads | ChecklistItem::BoundaryConditions => ("Not set", Level::Unset.color()),
            ChecklistItem::Contact => (contact_status.as_str(), contact_color),
        };
        text.set_if_neq(Text::new(value));
        color.set_if_neq(TextColor(tint));
    }
}

fn material_status(model: Option<&FemModel>, setup: &AnalysisSetup) -> (String, Level) {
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
        return ("No mesh elements".into(), Level::Empty);
    }
    if affected_parts == 0 {
        let assigned = if total == 1 {
            "1 element assigned".into()
        } else {
            format!("All {total} elements assigned")
        };
        return (assigned, Level::Done);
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
    let level = if invalid > 0 { Level::Error } else { Level::Unset };
    (format!("{} · {issues}\n{parts}", level.label()), level)
}
