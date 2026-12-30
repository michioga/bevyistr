//! File output scheduling, separate from quantity menus and result playback.
use crate::InteractionButton;
use crate::{
    layout::{SidebarPage, UiInputCapture},
    measurement::editable_value,
    ui_font::button_text_scene,
};
use bevy::{
    input_focus::{InputFocus, tab_navigation::TabIndex},
    prelude::*,
    scene::Scene,
    text::{EditableText, EditableTextFilter},
    ui_widgets::{Activate, Button as WidgetButton, SelectAllOnFocus, TextInput},
};
use fem_core::{AnalysisSetup, AnalysisType, OutputTarget, UiKeyboardState};

#[derive(Component, Clone, Copy)]
struct Toggle(OutputTarget);
#[derive(Component, Clone, Copy)]
pub(crate) struct Label(OutputTarget);
#[derive(Component, Clone, Copy)]
#[require(UiInputCapture = UiInputCapture)]
pub(crate) struct Interval(OutputTarget);
#[derive(Component, Clone, Copy)]
pub(crate) struct Schedule(OutputTarget);
#[derive(Component)]
pub(crate) struct Hint;

pub(crate) fn spawn(parent: &mut ChildSpawnerCommands) {
    let panel = parent.target_entity();
    let mut commands = parent.commands();
    commands
        .spawn_scene(interval_label("SAVE RESULTS | next analysis"))
        .insert(ChildOf(panel));
    for target in [OutputTarget::Res, OutputTarget::Vis] {
        commands
            .spawn_scene(interval_row(target))
            .insert(ChildOf(panel));
    }
    commands
        .spawn_scene(interval_label(""))
        .insert((ChildOf(panel), Hint));
}

fn interval_row(target: OutputTarget) -> impl Scene {
    let editable = EditableText {
        max_characters: Some(10),
        ..EditableText::new("1")
    };
    bsn! {
        Node {
            align_items: AlignItems::Center,
            column_gap: px(5),
            min_height: px(28),
        }
        Children [
            InteractionButton
            ~{WidgetButton}
            ~{TabIndex(0)}
            ~{Toggle(target)}
            Node {
                width: px(90),
                height: px(26),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
            }
            BackgroundColor(Color::srgb(0.14, 0.30, 0.37))
            on(toggle)
            Children [
                @interval_label("")
                ~{Label(target)}
            ]
            --
            @interval_label("Every")
            ~{Schedule(target)}
            --
            ~{Interval(target)}
            ~{Schedule(target)}
            ~{SelectAllOnFocus}
            Node {
                flex_grow: 1.0,
                min_width: px(40),
                height: px(26),
                padding: UiRect::all(px(4)),
                border: UiRect::all(px(1)),
            }
            ~{TextInput}
            ~{editable}
            ~{EditableTextFilter::new(|c| c.is_ascii_digit())}
            TextFont { font_size: FontSize::Px(10.0) }
            TextColor(Color::WHITE)
            BorderColor::all(Color::srgb(0.34, 0.40, 0.44))
            BackgroundColor(Color::srgb(0.075, 0.09, 0.10))
            --
            @interval_label("steps")
            ~{Schedule(target)}
        ]
    }
}

fn interval_label(value: &'static str) -> impl Scene {
    button_text_scene(value, 10.0, Color::WHITE)
}

fn toggle(
    event: On<Activate>,
    buttons: Query<&Toggle>,
    page: Res<SidebarPage>,
    mut setup: ResMut<AnalysisSetup>,
) {
    if *page != SidebarPage::Solve {
        return;
    }
    if let Ok(button) = buttons.get(event.entity) {
        let control = setup.output.write_mut(button.0);
        control.enabled = !control.enabled;
    }
}

fn parse(value: &str) -> Option<u32> {
    value
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|v| *v > 0 && *v <= i32::MAX as u32)
}

pub(crate) fn update(
    keys: Res<ButtonInput<KeyCode>>,
    page: Res<SidebarPage>,
    mut focus: ResMut<InputFocus>,
    mut keyboard: ResMut<UiKeyboardState>,
    mut setup: ResMut<AnalysisSetup>,
    mut schedules: Query<(&Schedule, &mut Node)>,
    mut inputs: Query<(
        Entity,
        &Interval,
        &mut EditableText,
        &mut BorderColor,
        &mut TextColor,
    )>,
    mut labels: Query<(&Label, &mut Text), Without<Hint>>,
    mut hints: Query<&mut Text, (With<Hint>, Without<Label>)>,
) {
    let eigen = setup.solver.analysis_type == AnalysisType::Eigen;
    for (target, mut node) in &mut schedules {
        let display = if !eigen && setup.output.write(target.0).enabled { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
    let mut error = false;
    for (entity, target, mut input, mut border, mut color) in &mut inputs {
        let control = *setup.output.write(target.0);
        // FrontISTR's eigen output loop does not consult WRITE FREQUENCY.
        let active = *page == SidebarPage::Solve && control.enabled && !eigen;
        color.0 = if active {
            Color::WHITE
        } else {
            Color::srgb(0.45, 0.50, 0.53)
        };
        if !active && focus.get() == Some(entity) {
            focus.clear();
        }
        let focused = focus.get() == Some(entity);
        let value = editable_value(&input);
        let mut invalid = false;
        if focused && !keys.just_pressed(KeyCode::Escape) {
            let parsed = parse(&value);
            invalid = parsed.is_none();
            if keys.just_pressed(KeyCode::Enter) && !input.is_composing() {
                if let Some(value) = parsed {
                    setup.output.write_mut(target.0).frequency = value;
                    focus.clear();
                    keyboard.text_editing = true;
                }
            }
        } else {
            let desired = control.frequency.to_string();
            if value != desired {
                input.editor_mut().set_text(&desired);
            }
            if focused {
                focus.clear();
                keyboard.text_editing = true;
            }
        }
        error |= invalid;
        *border = BorderColor::all(if invalid {
            Color::srgb(0.98, 0.36, 0.30)
        } else if focused {
            Color::srgb(0.57, 0.86, 0.92)
        } else {
            Color::srgb(0.34, 0.40, 0.44)
        });
    }
    for (target, mut text) in &mut labels {
        text.0 = format!(
            "{}: {}",
            setup.output.label(target.0),
            if setup.output.write(target.0).enabled {
                "ON"
            } else {
                "OFF"
            }
        );
    }
    for mut hint in &mut hints {
        hint.0 = if error { "Interval: 1..2147483647. Enter applies; Esc restores." }
            else if eigen { "Eigen: all requested modes; intervals are not used. ON/OFF still applies." }
            else { "Solver steps, not seconds or playback speed. Enter applies; Esc restores. OFF: no file requested." }.into();
    }
}

#[cfg(test)]
#[path = "output_interval_tests.rs"]
mod tests;
