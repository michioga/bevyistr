//! Layout for the contiguous part-position workflow.

use super::*;
use crate::assembly_clearance::spawn_assembly_clearance_ui;
use crate::slider::{SliderConfig, spawn_slider};
use bevy::{scene::Scene, ui_widgets::ScrollArea};

pub(crate) fn spawn_assembly_ui(parent: &mut ChildSpawnerCommands) {
    let section = parent.target_entity();
    parent
        .commands()
        .spawn_scene(bsn! {
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(4.0),
                max_height: px(110.0),
                overflow: Overflow::scroll_y(),
            }
            ~{ScrollArea}
            Name::new("AssemblyPartsContainer")
        })
        .insert((ChildOf(section), AssemblyPartsContainer));
    parent
        .commands()
        .spawn_scene(bsn! {
            Text::new("No part selected")
            TextFont { font_size: FontSize::Px(10.5) }
            TextColor(TEXT_MUTED)
        })
        .insert((ChildOf(section), AssemblyStatusText));

    parent
        .commands()
        .spawn_scene(bsn! {
            Node { flex_direction: FlexDirection::Column, row_gap: px(6.0) }
            Name::new("AssemblyTransformControls")
        })
        .insert(ChildOf(section))
        .with_children(spawn_transform_controls);

    parent
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(6.0),
                margin: UiRect::top(px(6.0)),
                padding: UiRect::top(px(10.0)),
                border: UiRect::top(px(1.0)),
                ..default()
            },
            BorderColor::all(PANEL_BORDER),
            Name::new("AssemblyClearanceSection"),
        ))
        .with_children(|section| {
            let parent = section.target_entity();
            section
                .commands()
                .spawn_scene(hint_text("CLEARANCE"))
                .insert(ChildOf(parent));
            spawn_assembly_clearance_ui(section);
        });
}

fn spawn_transform_controls(parent: &mut ChildSpawnerCommands) {
    use AssemblyToolChoice::{Move, Rotate, Select};

    let controls = parent.target_entity();
    parent
        .commands()
        .spawn_scene(bsn! {
            Node
            Name::new("AssemblyToolBar")
            Children [
                @tool_button(Select, segment_style(true, false))
                --
                @tool_button(Move, segment_style(false, false))
                --
                @tool_button(Rotate, segment_style(false, true))
            ]
        })
        .insert(ChildOf(controls));
    parent
        .commands()
        .spawn_scene(hint_text(Select.hint()))
        .insert((ChildOf(controls), AssemblyToolHint));
    for mode in AssemblyGizmoMode::ALL {
        let (config, hint) = match mode {
            AssemblyGizmoMode::Move => (
                SliderConfig {
                    width: 272.0,
                    min: 0.1,
                    max: 10.0,
                    value: 1.0,
                    label: "Move step (% of part size)",
                    id: SliderId::AssemblyMovePercent,
                },
                "-/+ step along world X/Y/Z axes",
            ),
            AssemblyGizmoMode::Rotate => (
                SliderConfig {
                    width: 272.0,
                    min: 1.0,
                    max: 45.0,
                    value: 5.0,
                    label: "Rotate step (deg)",
                    id: SliderId::AssemblyRotationDegrees,
                },
                "RX/RY/RZ: world axes, part center, right-hand rule",
            ),
        };

        parent
            .commands()
            .spawn_scene(bsn! {
                @hidden_controls()
                Name::new(format!("AssemblyNudgeControls_{}", mode.label()))
            })
            .insert((ChildOf(controls), AssemblyNudgeControls(Some(mode))))
            .with_children(|group| {
                spawn_slider(group, config);
                let group_entity = group.target_entity();
                group
                    .commands()
                    .spawn_scene(bsn! {
                        Text::new("")
                        TextFont { font_size: FontSize::Px(10.5) }
                        TextColor(TEXT_MUTED)
                        Name::new(format!("AssemblyStepInfo_{}", mode.label()))
                    })
                    .insert((ChildOf(group_entity), AssemblyStepStatusText(mode)));
                group
                    .commands()
                    .spawn_scene(axis_nudge_row(mode))
                    .insert(ChildOf(group_entity));
                group
                    .commands()
                    .spawn_scene(hint_text(hint))
                    .insert(ChildOf(group_entity));
            });
    }

    parent
        .commands()
        .spawn_scene(bsn! {
            @hidden_controls()
            Name::new("AssemblyPoseActions")
            Children [
                @reset_pose_button()
                --
                @hint_text("Position changes clear contact candidates; run Detect again")
            ]
        })
        .insert((ChildOf(controls), AssemblyNudgeControls(None)));
}

fn hidden_controls() -> impl Scene {
    bsn! {
        Node { display: Display::None, flex_direction: FlexDirection::Column, row_gap: px(6.0) }
    }
}

fn tool_button(choice: AssemblyToolChoice, (radius, border): (BorderRadius, UiRect)) -> impl Scene {
    bsn! {
        InteractionButton
        Node {
            flex_grow: 1.0,
            height: px(29.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border,
            border_radius: radius,
        }
        BackgroundColor(BUTTON_NORMAL)
        BorderColor::all(PANEL_BORDER)
        ~{AssemblyToolButton { choice }}
        Name::new(format!("AssemblyTool_{}", choice.label()))
        Children [ @action_label(choice.label(), 11.0) ]
    }
}

fn axis_nudge_row(mode: AssemblyGizmoMode) -> impl Scene {
    let labels = match mode {
        AssemblyGizmoMode::Move => ["X", "Y", "Z"],
        AssemblyGizmoMode::Rotate => ["RX", "RY", "RZ"],
    };
    let groups = [Vec3::X, Vec3::Y, Vec3::Z]
        .into_iter()
        .zip(labels)
        .map(|(axis, label)| axis_nudge_group(mode, axis, label))
        .collect::<Vec<_>>();

    bsn! {
        Node { column_gap: px(5.0) }
        Children [ { groups } ]
    }
}

fn axis_nudge_group(mode: AssemblyGizmoMode, axis: Vec3, label: &'static str) -> impl Scene {
    let action = AssemblyTransformAction::for_axis(mode, axis);
    let (background, border) = transform_button_colors(action, ButtonInteraction::None);
    bsn! {
        Node {
            flex_grow: 1.0,
            flex_basis: px(0.0),
            min_width: px(0.0),
            height: px(30.0),
            border: UiRect::all(px(1.0)),
            border_radius: BorderRadius::all(px(5.0)),
        }
        BackgroundColor(background)
        BorderColor::all(border)
        Name::new(format!("AssemblyAxis_{label}"))
        Children [
            @axis_step_button(mode, -axis, label, "-", background)
            --
            Node {
                width: px(28.0),
                flex_shrink: 0.0,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border: UiRect::axes(px(1.0), px(0.0)),
            }
            BorderColor::all(border)
            Children [ @action_label(label, 11.5) ]
            --
            @axis_step_button(mode, axis, label, "+", background)
        ]
    }
}

fn axis_step_button(
    mode: AssemblyGizmoMode,
    axis: Vec3,
    label: &'static str,
    sign: &'static str,
    background: Color,
) -> impl Scene {
    let radius = if sign == "-" {
        BorderRadius::new(px(4.0), px(0.0), px(0.0), px(4.0))
    } else {
        BorderRadius::new(px(0.0), px(4.0), px(4.0), px(0.0))
    };
    let action = AssemblyTransformAction::for_axis(mode, axis);
    bsn! {
        InteractionButton
        Node {
            flex_grow: 1.0,
            flex_basis: px(0.0),
            min_width: px(26.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border_radius: radius,
        }
        BackgroundColor(background)
        BorderColor::all(PANEL_BORDER)
        ~{AssemblyTransformButton { action }}
        Name::new(format!("AssemblyStep_{sign}{label}"))
        Children [ @action_label(sign, 13.0) ]
    }
}

fn reset_pose_button() -> impl Scene {
    let action = AssemblyTransformAction::Reset;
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
        BackgroundColor(BUTTON_NORMAL)
        BorderColor::all(PANEL_BORDER)
        ~{AssemblyTransformButton { action }}
        Name::new("AssemblyResetPoseButton")
        Children [ @action_label("Reset selected part pose", 11.5) ]
    }
}

fn action_label(text: &'static str, font_size: f32) -> impl Scene {
    bsn! {
        Text::new(text)
        TextFont { font_size: FontSize::Px(font_size) }
        TextColor(TEXT_MAIN)
    }
}

fn hint_text(text: &'static str) -> impl Scene {
    bsn! {
        Text::new(text)
        TextFont { font_size: FontSize::Px(10.0) }
        TextColor(Color::srgba(0.45, 0.54, 0.60, 0.80))
    }
}

fn segment_style(is_first: bool, is_last: bool) -> (BorderRadius, UiRect) {
    let radius = 5.0;
    let border = UiRect {
        top: px(1.0),
        bottom: px(1.0),
        left: if is_first { px(1.0) } else { px(0.0) },
        right: px(1.0),
    };
    let (top_left, bottom_left) = if is_first {
        (radius, radius)
    } else {
        (0.0, 0.0)
    };
    let (top_right, bottom_right) = if is_last {
        (radius, radius)
    } else {
        (0.0, 0.0)
    };
    (
        BorderRadius::new(
            px(top_left),
            px(top_right),
            px(bottom_right),
            px(bottom_left),
        ),
        border,
    )
}
