//! Details and editing links for blocked Export and Run attempts.
use crate::InteractionButton;
use crate::layout::{ChildSceneExt, SidebarPage, SidebarPageButton, spawn_vertical_scrollbar};
use crate::setup_checklist::ChecklistItem;
use crate::solver_runner::FrontistrRunState;
use bevy::{
    prelude::*,
    text::LineBreak,
    ui_widgets::{ScrollArea, ScrollIntoView},
};
use fem_core::{AnalysisSetup, FemModel};
use hecmw::{FrontistrValidationReport, FrontistrValidationSeverity};

struct FailedPreflight {
    report: FrontistrValidationReport,
    model_tick: u32,
    setup_tick: u32,
}

#[derive(Default)]
pub(crate) struct PreflightFeedback {
    failed: Option<FailedPreflight>,
    reveal: bool,
}

impl PreflightFeedback {
    pub(crate) fn has_errors(&self) -> bool {
        self.failed.is_some()
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn show(
        &mut self,
        report: FrontistrValidationReport,
        model: &Res<FemModel>,
        setup: &Res<AnalysisSetup>,
    ) {
        self.failed = Some(FailedPreflight {
            report,
            model_tick: model.last_changed().get(),
            setup_tick: setup.last_changed().get(),
        });
        self.reveal = true;
    }
}

#[derive(Component)]
pub(crate) struct PreflightPanel;

#[derive(Component)]
pub(crate) struct PreflightDetails;

#[derive(Component)]
pub(crate) struct PreflightScroll;

pub(crate) fn spawn(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn_scene(bsn! {
            Node {
                display: Display::None,
                flex_direction: FlexDirection::Column,
                row_gap: px(5.0),
                padding: UiRect::all(px(7.0)),
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(px(4.0)),
            }
            BorderColor::all(Color::srgb(0.66, 0.44, 0.28))
            Name::new("PreflightPanel")
        })
        .insert(PreflightPanel)
        .with_children(|panel| {
            panel.spawn_scene(bsn! {
                Text::new("INPUT VALIDATION ERRORS")
                TextFont { font_size: FontSize::Px(10.5) }
                TextColor(Color::srgb(1.0, 0.74, 0.43))
            });
            panel.spawn(Node::default()).with_children(|row| {
                let area = row
                    .spawn_scene(bsn! {
                        Node {
                            flex_direction: FlexDirection::Column,
                            flex_grow: 1.0,
                            min_width: px(0.0),
                            max_height: px(145.0),
                            overflow: Overflow::scroll_y(),
                        }
                        ~{ScrollArea}
                    })
                    .insert(PreflightScroll)
                    .with_children(|details| {
                        details
                            .spawn_scene(bsn! {
                                Text::default()
                                TextFont { font_size: FontSize::Px(10.5) }
                                TextColor(Color::srgb(0.88, 0.92, 0.94))
                                TextLayout { linebreak: LineBreak::WordOrCharacter }
                                Name::new("PreflightDetails")
                            })
                            .insert(PreflightDetails);
                    })
                    .id();
                spawn_vertical_scrollbar(row, area);
            });
            panel
                .spawn_scene(bsn! {
                    Node {
                        flex_wrap: FlexWrap::Wrap,
                        column_gap: px(4.0),
                        row_gap: px(4.0),
                    }
                })
                .with_children(|links| {
                    for (item, label, name) in [
                        (
                            ChecklistItem::Materials,
                            "Open Materials",
                            "PreflightMaterials",
                        ),
                        (
                            ChecklistItem::BoundaryConditions,
                            "Open Constraints",
                            "PreflightConstraints",
                        ),
                        (ChecklistItem::Loads, "Open Loads", "PreflightLoads"),
                        (ChecklistItem::Contact, "Open Contact", "PreflightContact"),
                    ] {
                        links
                            .spawn_scene(bsn! {
                                InteractionButton
                                Node {
                                    display: Display::None,
                                    padding: UiRect::axes(px(7.0), px(4.0)),
                                    border: UiRect::all(px(1.0)),
                                    border_radius: BorderRadius::all(px(4.0)),
                                }
                                BackgroundColor(Color::srgb(0.10, 0.12, 0.14))
                                BorderColor::all(Color::srgb(0.34, 0.40, 0.44))
                                Name::new(name)
                                Children [
                                    Text::new(label)
                                    TextFont { font_size: FontSize::Px(10.5) }
                                    TextColor(Color::srgb(0.88, 0.92, 0.94))
                                ]
                            })
                            .insert((SidebarPageButton::Page(item.page()), item, PreflightLink));
                    }
                });
        });
}

#[derive(Component)]
pub(crate) struct PreflightLink;

pub(crate) fn update(
    mut run: ResMut<FrontistrRunState>,
    page: Res<SidebarPage>,
    model: Option<Res<FemModel>>,
    setup: Res<AnalysisSetup>,
    mut panel: Query<&mut Node, (With<PreflightPanel>, Without<PreflightLink>)>,
    mut details: Query<&mut Text, With<PreflightDetails>>,
    mut scroll: Query<&mut bevy::ui::ScrollPosition, With<PreflightScroll>>,
    mut links: Query<(&ChecklistItem, &mut Node), With<PreflightLink>>,
) {
    if run.preflight.failed.as_ref().is_some_and(|failed| {
        model
            .as_ref()
            .is_none_or(|model| model.last_changed().get() != failed.model_tick)
            || setup.last_changed().get() != failed.setup_tick
    }) {
        run.preflight.clear();
    }
    let Ok(mut panel) = panel.single_mut() else {
        return;
    };
    let report = run
        .preflight
        .failed
        .as_ref()
        .filter(|_| *page == SidebarPage::Solve);
    let display = if report.is_some() {
        Display::Flex
    } else {
        Display::None
    };
    let visibility_changed = panel.display != display;
    if visibility_changed {
        panel.display = display;
    }
    let Some(failed) = report else {
        return;
    };
    if !visibility_changed && !run.preflight.reveal {
        return;
    }

    if run.preflight.reveal
        && let Ok(mut position) = scroll.single_mut()
    {
        position.0.y = 0.0;
    }
    let errors = || {
        failed
            .report
            .issues
            .iter()
            .filter(|issue| issue.severity == FrontistrValidationSeverity::Error)
    };
    for (item, mut node) in &mut links {
        node.display = if errors().any(|issue| editing_target(&issue.location) == Some(*item)) {
            Display::Flex
        } else {
            Display::None
        };
    }
    if let Ok(mut text) = details.single_mut() {
        use std::fmt::Write;
        let mut message = String::new();
        for issue in errors() {
            if !message.is_empty() {
                message.push('\n');
            }
            let _ = write!(message, "{}\n{}", issue.location, issue.message);
        }
        text.set_if_neq(Text::new(message));
    }
}

pub(crate) fn reveal(
    mut run: ResMut<FrontistrRunState>,
    page: Res<SidebarPage>,
    panel: Query<Entity, With<PreflightPanel>>,
    mut commands: Commands,
) {
    if !run.preflight.reveal {
        return;
    }
    run.preflight.reveal = false;
    if *page == SidebarPage::Solve
        && let Ok(entity) = panel.single()
    {
        commands.trigger(ScrollIntoView { entity });
    }
}

/// The location identifies the input entry. The diagnostic text is display-only.
fn editing_target(location: &str) -> Option<ChecklistItem> {
    match location.split(['[', ' ']).next()? {
        "Material" | "Section" => Some(ChecklistItem::Materials),
        "BC" => Some(ChecklistItem::BoundaryConditions),
        "CLOAD" | "DLOAD" => Some(ChecklistItem::Loads),
        "Contact" => Some(ChecklistItem::Contact),
        _ => None,
    }
}
