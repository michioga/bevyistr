//! Dismissible controls and one worked example for new users.
use crate::app_settings::AppSettings;
use crate::layout::{ChildSceneExt, UiInputCapture};
use crate::{ButtonInteraction, InteractionButton};
use bevy::{prelude::*, text::LineBreak};

const TEXT_MAIN: Color = Color::srgb(0.88, 0.92, 0.94);
const TEXT_MUTED: Color = Color::srgb(0.65, 0.76, 0.83);
const BORDER: Color = Color::srgb(0.34, 0.40, 0.44);
const NORMAL: Color = Color::srgb(0.10, 0.12, 0.14);
const HOVERED: Color = Color::srgb(0.18, 0.22, 0.24);
const ACTIVE: Color = Color::srgb(0.18, 0.45, 0.55);

#[derive(Resource)]
pub(crate) struct QuickGuide {
    open: bool,
}

impl QuickGuide {
    pub(crate) fn on_startup(settings: &AppSettings, opening_project: bool) -> Self {
        Self {
            open: !settings.quick_guide_seen() && !opening_project,
        }
    }
}

#[derive(Component, Clone, Copy)]
pub(crate) enum GuideButton {
    Toggle,
    Dismiss,
}

#[derive(Component)]
pub(crate) struct GuidePanel;

pub(crate) fn spawn_launcher(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn_scene(bsn! {
            InteractionButton
            Node {
                display: Display::None,
                margin: UiRect::left(px(12.0)),
                padding: UiRect::axes(px(9.0), px(5.0)),
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(px(5.0)),
            }
            BackgroundColor(NORMAL)
            BorderColor::all(BORDER)
            Name::new("CancelLoadButton")
            Children [
                Text::new("Loading... Cancel")
                TextFont { font_size: FontSize::Px(11.0) }
                TextColor(TEXT_MAIN)
            ]
        })
        .insert(crate::project_io::CancelLoadButton);
    parent
        .spawn_scene(bsn! {
            InteractionButton
            Node {
                margin: UiRect::left(Val::Auto),
                padding: UiRect::axes(px(9.0), px(5.0)),
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(px(5.0)),
            }
            BackgroundColor(NORMAL)
            BorderColor::all(BORDER)
            Name::new("QuickGuideLauncher")
            Children [
                Text::new("Quick Guide")
                TextFont { font_size: FontSize::Px(11.0) }
                TextColor(TEXT_MAIN)
            ]
        })
        .insert(GuideButton::Toggle);
}

pub(crate) fn spawn_panel(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn_scene(bsn! {
            Node {
                display: Display::None,
                position_type: PositionType::Absolute,
                left: px(12.0),
                right: px(12.0),
                top: px(12.0),
                max_width: px(280.0),
                min_width: px(0.0),
                flex_direction: FlexDirection::Column,
                row_gap: px(8.0),
                padding: UiRect::all(px(12.0)),
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(px(6.0)),
            }
            BackgroundColor(Color::srgba(0.07, 0.10, 0.13, 0.97))
            BorderColor::all(BORDER)
            Name::new("QuickGuidePanel")
        })
        .insert((GuidePanel, UiInputCapture))
        .with_children(|panel| {
            panel
                .spawn_scene(bsn! {
                    Text::new("Quick Guide")
                    TextColor(TEXT_MAIN)
                })
                .insert(crate::ui_font::heading_font(13.0));

            for (title, help) in [
                ("Camera", "Right-drag to orbit, middle-drag to pan, and use the wheel to zoom."),
                ("Select a face", "In Model, choose Face in the viewport toolbar and click a surface."),
                (
                    "Try a fixed constraint",
                    "With a face selected, choose Set Fixed BC… in the right pane. Review the target and DOFs, then click Apply Constraints.",
                ),
            ] {
                panel
                    .spawn_scene(bsn! {
                        Node { flex_direction: FlexDirection::Column, row_gap: px(2.0) }
                        Children [
                            Text::new(title)
                            TextFont { font_size: FontSize::Px(11.0) }
                            TextColor(TEXT_MAIN)
                            --
                            Text::new(help)
                            TextFont { font_size: FontSize::Px(10.5) }
                            TextColor(TEXT_MUTED)
                            TextLayout { linebreak: LineBreak::WordOrCharacter }
                        ]
                    });
            }

            panel
                .spawn_scene(bsn! {
                    InteractionButton
                    Node {
                        align_self: AlignSelf::End,
                        padding: UiRect::axes(px(12.0), px(5.0)),
                        border: UiRect::all(px(1.0)),
                        border_radius: BorderRadius::all(px(5.0)),
                    }
                    BackgroundColor(NORMAL)
                    BorderColor::all(BORDER)
                    Name::new("QuickGuideDismiss")
                    Children [
                        Text::new("Got it")
                        TextFont { font_size: FontSize::Px(10.5) }
                        TextColor(TEXT_MAIN)
                    ]
                })
                .insert(GuideButton::Dismiss);
        });
}

pub(crate) fn update(
    mut guide: ResMut<QuickGuide>,
    mut settings: ResMut<AppSettings>,
    mut buttons: Query<(&GuideButton, Ref<ButtonInteraction>, &mut BackgroundColor)>,
    mut panels: Query<&mut Node, With<GuidePanel>>,
) {
    if let Some(next) = buttons.iter().find_map(|(button, interaction, _)| {
        if !interaction.is_changed() || *interaction != ButtonInteraction::Pressed {
            return None;
        }
        match button {
            GuideButton::Toggle => Some(!guide.open),
            GuideButton::Dismiss if guide.open => Some(false),
            GuideButton::Dismiss => None,
        }
    }) {
        guide.open = next;
        if !next {
            settings.mark_quick_guide_seen();
        }
    }

    let display = if guide.open {
        Display::Flex
    } else {
        Display::None
    };
    for mut node in &mut panels {
        if node.display != display {
            node.display = display;
        }
    }
    for (button, interaction, mut background) in &mut buttons {
        let color = match (*interaction, button) {
            (ButtonInteraction::Pressed, _) => ACTIVE,
            (ButtonInteraction::Hovered, _) => HOVERED,
            (_, GuideButton::Toggle) if guide.open => ACTIVE,
            _ => NORMAL,
        };
        background.set_if_neq(BackgroundColor(color));
    }
}
