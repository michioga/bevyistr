//! Explicit first/previous/play/next/last controls. Widget activation avoids
//! treating a press passing through a closed popup as a timeline operation.
use crate::{ButtonInteraction, InteractionButton};
use crate::{
    results_ui::{PlaybackState, result_frame_count},
    slider::{SliderId, SliderState, SliderTrack},
    ui_font::{ButtonIcon, button_icon_scene, button_text_scene},
};
use bevy::{
    input_focus::tab_navigation::TabIndex,
    prelude::*,
    scene::Scene,
    ui::InteractionDisabled,
    ui_widgets::{Activate, Button as WidgetButton},
};
use fem_core::FemResultSet;

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Action {
    First,
    Previous,
    PlayPause,
    Next,
    Last,
}

#[derive(Component, Clone, Copy)]
pub(crate) enum PlaybackCaption {
    Icon,
    Label,
}

pub(crate) fn spawn(parent: &mut ChildSpawnerCommands) {
    let panel = parent.target_entity();
    let mut commands = parent.commands();
    commands
        .spawn_scene(bsn! {
            Node { width: percent(100), column_gap: px(4), margin: UiRect::top(px(6)) }
            Children [
                @navigation_button(Action::First, ButtonIcon::First, "First")
                --
                @navigation_button(Action::Previous, ButtonIcon::Previous, "Prev")
                --
                @button_frame(Action::PlayPause)
                Children [
                    @button_icon_scene(ButtonIcon::Run, 10.5, Color::WHITE)
                    ~{PlaybackCaption::Icon}
                    --
                    @button_text_scene("Play", 10.5, Color::WHITE)
                    ~{PlaybackCaption::Label}
                ]
                --
                @navigation_button(Action::Next, ButtonIcon::Next, "Next")
                --
                @navigation_button(Action::Last, ButtonIcon::Last, "Last")
            ]
        })
        .insert(ChildOf(panel));
    commands
        .spawn_scene(button_text_scene(
            "Left / Right: pause and move one frame",
            10.0,
            Color::srgb(0.6, 0.72, 0.78),
        ))
        .insert(ChildOf(panel));
}

fn button_frame(action: Action) -> impl Scene {
    bsn! {
        InteractionButton
        ~{WidgetButton}
        ~{action}
        ~{TabIndex(0)}
        Node {
            flex_basis: px(0),
            flex_grow: 1.0,
            height: px(28),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(5)),
        }
        BackgroundColor(Color::srgb(0.10, 0.12, 0.14))
        BorderColor::all(Color::srgb(0.34, 0.40, 0.44))
        on(activate)
    }
}

fn navigation_button(action: Action, icon: ButtonIcon, label: &'static str) -> impl Scene {
    bsn! {
        @button_frame(action)
        Children [
            @button_icon_scene(icon, 10.5, Color::WHITE)
            --
            @button_text_scene(label, 10.5, Color::WHITE)
        ]
    }
}

fn enabled(action: Action, count: usize, frame: usize, playing: bool) -> bool {
    if count == 0 {
        return false;
    }
    match action {
        Action::PlayPause => count > 1 || playing,
        Action::First | Action::Previous => frame > 0 || playing,
        Action::Last | Action::Next => frame < count - 1 || playing,
    }
}

fn activate(
    event: On<Activate>,
    buttons: Query<&Action>,
    results: Res<FemResultSet>,
    mut playback: ResMut<PlaybackState>,
    mut sliders: Query<&mut SliderState, With<SliderTrack>>,
) {
    let Ok(&action) = buttons.get(event.entity) else {
        return;
    };
    let count = result_frame_count(&results);
    let Some(mut slider) = sliders.iter_mut().find(|s| s.id == SliderId::ResultStep) else {
        return;
    };
    apply_action(action, count, &mut playback, &mut slider);
}

/// Shared by pointer buttons and keyboard stepping. Always use the loaded
/// timeline, not the slider limits left over from the previous result.
pub(crate) fn apply_action(
    action: Action,
    count: usize,
    playback: &mut PlaybackState,
    slider: &mut SliderState,
) {
    let frame = (slider.value.round() as usize).min(count.saturating_sub(1));
    if !enabled(action, count, frame, playback.playing) {
        return;
    }
    playback.elapsed = 0.0;
    if action == Action::PlayPause {
        playback.playing = !playback.playing;
        return;
    }
    playback.playing = false;
    let target = match action {
        Action::First => 0,
        Action::Previous => frame.saturating_sub(1),
        Action::Next => (frame + 1).min(count - 1),
        Action::Last => count - 1,
        Action::PlayPause => unreachable!(),
    };
    // Do not clamp to the initial slider max (1) or a previous result's range.
    slider.min = 0.0;
    slider.max = (count - 1) as f32;
    slider.value = target as f32;
}

pub(crate) fn sync(
    mut commands: Commands,
    playback: Res<PlaybackState>,
    results: Option<Res<FemResultSet>>,
    sliders: Query<&SliderState, With<SliderTrack>>,
    mut buttons: Query<(Entity, &Action, &ButtonInteraction, &mut BackgroundColor)>,
    mut captions: Query<(&PlaybackCaption, &mut Text)>,
) {
    let count = results.as_deref().map_or(0, result_frame_count);
    let frame = sliders
        .iter()
        .find(|s| s.id == SliderId::ResultStep)
        .map_or(0, |s| s.value.round() as usize);
    for (entity, &action, interaction, mut color) in &mut buttons {
        let available = enabled(action, count, frame, playback.playing);
        if available {
            commands.entity(entity).remove::<InteractionDisabled>();
        } else {
            commands.entity(entity).insert(InteractionDisabled);
        }
        color.set_if_neq(BackgroundColor(if !available {
            Color::srgb(0.065, 0.075, 0.085)
        } else if *interaction == ButtonInteraction::Pressed {
            Color::srgb(0.22, 0.55, 0.66)
        } else if action == Action::PlayPause && playback.playing {
            Color::srgb(0.18, 0.45, 0.55)
        } else if *interaction == ButtonInteraction::Hovered {
            Color::srgb(0.18, 0.22, 0.24)
        } else {
            Color::srgb(0.10, 0.12, 0.14)
        }));
    }
    let (icon, label) = if playback.playing {
        (ButtonIcon::Pause, "Pause")
    } else {
        (ButtonIcon::Run, "Play")
    };
    for (caption, mut text) in &mut captions {
        let value = match caption {
            PlaybackCaption::Icon => icon.glyph(),
            PlaybackCaption::Label => label,
        };
        if text.as_str() != value {
            value.clone_into(&mut text.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::results_ui::apply_slider_to_results;
    use bevy::input::{
        ButtonState, InputPlugin,
        keyboard::{Key, KeyboardInput},
    };

    fn setup(count: usize) -> (App, Entity) {
        let mut app = App::new();
        crate::widget_test_input::enable_bsn(&mut app);
        let mut results = FemResultSet::default();
        results.by_mesh = vec![
            (0..count)
                .map(|i| fem_core::StepResult {
                    frequency_hz: None,
                    eigenvalue: None,
                    step: (i * 5000) as u32,
                    time: i as f32 * 0.25,
                    fields: vec![fem_core::ResultField::NodeScalar {
                        name: "S".into(),
                        values: vec![i as f32],
                        min: i as f32,
                        max: i as f32,
                    }],
                })
                .collect(),
        ];
        results.activate_first();
        app.add_plugins(bevy::ui_widgets::ButtonPlugin)
            .insert_resource(results)
            .init_resource::<PlaybackState>()
            .init_resource::<visualization::VisualizationSettings>()
            .add_systems(Startup, |mut commands: Commands| {
                commands.spawn(Node::default()).with_children(spawn);
            })
            .add_systems(Update, (apply_slider_to_results, sync).chain());
        let slider = app
            .world_mut()
            .spawn((
                SliderTrack,
                SliderState {
                    id: SliderId::ResultStep,
                    value: 0.,
                    min: 0.,
                    max: 1.,
                    dragging: false,
                },
            ))
            .id();
        app.update();
        (app, slider)
    }

    fn click(app: &mut App, action: Action) {
        let entity = app
            .world_mut()
            .query::<(Entity, &Action)>()
            .iter(app.world())
            .find(|(_, a)| **a == action)
            .unwrap()
            .0;
        crate::widget_test_input::click(app.world_mut(), entity);
        app.update();
    }

    #[test]
    fn next_previous_walk_all_six_sparse_frames_and_end_reaches_last() {
        let (mut app, slider) = setup(6);
        for expected in 1..6 {
            click(&mut app, Action::Next);
            let results = app.world().resource::<FemResultSet>();
            assert_eq!(results.active.as_ref().unwrap().step_index, expected);
            assert_eq!(results.by_mesh[0][expected].step, expected as u32 * 5000);
        }
        click(&mut app, Action::Next);
        assert_eq!(app.world().get::<SliderState>(slider).unwrap().value, 5.);
        for expected in (0..5).rev() {
            click(&mut app, Action::Previous);
            assert_eq!(
                app.world().get::<SliderState>(slider).unwrap().value,
                expected as f32
            );
        }
        app.world_mut().get_mut::<SliderState>(slider).unwrap().max = 1.;
        click(&mut app, Action::Last);
        assert_eq!(app.world().get::<SliderState>(slider).unwrap().value, 5.);
        click(&mut app, Action::First);
        assert_eq!(app.world().get::<SliderState>(slider).unwrap().value, 0.);
    }

    #[test]
    fn play_uses_the_same_active_timeline_as_manual_navigation() {
        let (mut app, slider) = setup(6);
        // An unrelated longer series must not change this timeline's limits.
        app.world_mut()
            .resource_mut::<FemResultSet>()
            .by_mesh
            .push(vec![fem_core::StepResult::default(); 10]);
        app.init_resource::<Time>().add_systems(
            Update,
            crate::results_ui::playback_advance_system.before(apply_slider_to_results),
        );
        click(&mut app, Action::PlayPause);
        for expected in [1., 2., 3., 4., 5., 0.] {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_millis(500));
            app.update();
            assert_eq!(
                app.world().get::<SliderState>(slider).unwrap().value,
                expected
            );
            assert_eq!(
                app.world()
                    .resource::<FemResultSet>()
                    .active
                    .as_ref()
                    .unwrap()
                    .step_index,
                expected as usize
            );
        }
        click(&mut app, Action::Last);
        assert_eq!(app.world().get::<SliderState>(slider).unwrap().value, 5.);
    }

    fn assert_play_caption(app: &mut App, icon: ButtonIcon, label: &str) {
        let world = app.world_mut();
        let mut captions = world.query::<(&PlaybackCaption, &Text, &Pickable)>();
        assert_eq!(captions.iter(world).count(), 2);
        for (caption, text, picking) in captions.iter(world) {
            assert_eq!(*picking, Pickable::IGNORE);
            assert_eq!(
                text.as_str(),
                match caption {
                    PlaybackCaption::Icon => icon.glyph(),
                    PlaybackCaption::Label => label,
                }
            );
        }
    }

    #[test]
    fn manual_step_stops_playback_and_empty_or_single_frame_cannot_play() {
        let (mut app, slider) = setup(6);
        assert_play_caption(&mut app, ButtonIcon::Run, "Play");
        click(&mut app, Action::PlayPause);
        assert!(app.world().resource::<PlaybackState>().playing);
        assert_play_caption(&mut app, ButtonIcon::Pause, "Pause");
        app.world_mut().resource_mut::<PlaybackState>().elapsed = 0.4;
        click(&mut app, Action::Next);
        assert!(!app.world().resource::<PlaybackState>().playing);
        assert_play_caption(&mut app, ButtonIcon::Run, "Play");
        assert_eq!(app.world().resource::<PlaybackState>().elapsed, 0.);
        assert_eq!(app.world().get::<SliderState>(slider).unwrap().value, 1.);
        for count in [0, 1] {
            let (mut app, slider) = setup(count);
            click(&mut app, Action::PlayPause);
            click(&mut app, Action::Next);
            click(&mut app, Action::Last);
            assert!(!app.world().resource::<PlaybackState>().playing);
            assert_eq!(app.world().get::<SliderState>(slider).unwrap().value, 0.);
        }
    }

    fn keyboard_app(count: usize) -> (App, Entity) {
        let (mut app, slider) = setup(count);
        app.insert_resource(crate::layout::SidebarPage::Results)
            .add_plugins(InputPlugin)
            .init_resource::<fem_core::UiKeyboardState>()
            .init_resource::<Time>()
            .add_systems(
                Update,
                (
                    crate::results_ui::step_keyboard_navigation,
                    crate::results_ui::playback_advance_system,
                )
                    .chain()
                    .before(apply_slider_to_results),
            );
        (app, slider)
    }

    fn press_key(app: &mut App, key_code: KeyCode, logical_key: Key) {
        // Exercise Bevy's conversion into physical and logical button states,
        // including a quick tap received within a single update.
        for state in [ButtonState::Pressed, ButtonState::Released] {
            app.world_mut().write_message(KeyboardInput {
                key_code,
                logical_key: logical_key.clone(),
                state,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        }
        app.update();
    }

    fn arrow(app: &mut App, key: KeyCode) {
        let logical = match key {
            KeyCode::ArrowRight => Key::ArrowRight,
            KeyCode::ArrowLeft => Key::ArrowLeft,
            _ => panic!("expected a horizontal arrow"),
        };
        press_key(app, key, logical);
    }

    #[test]
    fn keypad_arrows_step_and_pause_but_keypad_digits_do_not() {
        let (mut app, slider) = keyboard_app(3);
        app.world_mut().get_mut::<SliderState>(slider).unwrap().value = 1.;
        app.world_mut().resource_mut::<PlaybackState>().playing = true;
        for (code, digit) in [(KeyCode::Numpad6, "6"), (KeyCode::Numpad4, "4")] {
            press_key(&mut app, code, Key::Character(digit.into()));
            assert_eq!(app.world().get::<SliderState>(slider).unwrap().value, 1.);
            assert!(app.world().resource::<PlaybackState>().playing);
        }

        press_key(&mut app, KeyCode::Numpad6, Key::ArrowRight);
        assert_eq!(app.world().get::<SliderState>(slider).unwrap().value, 2.);
        assert!(!app.world().resource::<PlaybackState>().playing);
        press_key(&mut app, KeyCode::Numpad4, Key::ArrowLeft);
        assert_eq!(app.world().get::<SliderState>(slider).unwrap().value, 1.);
        let results = app.world().resource::<FemResultSet>();
        assert_eq!(results.active.as_ref().unwrap().step_index, 1);
    }

    #[test]
    fn arrow_keys_pause_before_the_due_playback_tick_and_use_loaded_frame_limits() {
        let (mut app, slider) = keyboard_app(6);
        // A playback tick is due in the same update as the user's key press.
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs(1));
        {
            let mut playback = app.world_mut().resource_mut::<PlaybackState>();
            playback.playing = true;
            playback.elapsed = 0.4;
        }
        app.world_mut()
            .get_mut::<SliderState>(slider)
            .unwrap()
            .value = 3.;
        app.world_mut().get_mut::<SliderState>(slider).unwrap().max = 1.;
        arrow(&mut app, KeyCode::ArrowRight);
        assert_eq!(app.world().get::<SliderState>(slider).unwrap().value, 4.);
        assert_eq!(app.world().get::<SliderState>(slider).unwrap().max, 5.);
        assert!(!app.world().resource::<PlaybackState>().playing);
        assert_eq!(app.world().resource::<PlaybackState>().elapsed, 0.);
        assert_eq!(
            app.world()
                .resource::<FemResultSet>()
                .active
                .as_ref()
                .unwrap()
                .step_index,
            4
        );
        arrow(&mut app, KeyCode::ArrowLeft);
        assert_eq!(app.world().get::<SliderState>(slider).unwrap().value, 3.);
        app.world_mut()
            .get_mut::<SliderState>(slider)
            .unwrap()
            .value = 5.;
        app.world_mut().resource_mut::<PlaybackState>().playing = true;
        arrow(&mut app, KeyCode::ArrowRight);
        assert_eq!(app.world().get::<SliderState>(slider).unwrap().value, 5.);
        assert!(!app.world().resource::<PlaybackState>().playing);
    }

    #[test]
    fn arrows_do_not_step_hidden_results_or_interfere_with_text_and_popups() {
        let (mut app, slider) = keyboard_app(6);
        app.insert_resource(crate::layout::SidebarPage::Model);
        arrow(&mut app, KeyCode::ArrowRight);
        assert_eq!(app.world().get::<SliderState>(slider).unwrap().value, 0.);
        app.insert_resource(crate::layout::SidebarPage::Results);
        app.world_mut()
            .resource_mut::<fem_core::UiKeyboardState>()
            .text_editing = true;
        arrow(&mut app, KeyCode::ArrowRight);
        assert_eq!(app.world().get::<SliderState>(slider).unwrap().value, 0.);
        app.world_mut()
            .resource_mut::<fem_core::UiKeyboardState>()
            .text_editing = false;
        let popup = app
            .world_mut()
            .spawn(bevy::ui_widgets::MenuPopup::default())
            .id();
        arrow(&mut app, KeyCode::ArrowRight);
        assert_eq!(app.world().get::<SliderState>(slider).unwrap().value, 0.);
        app.world_mut().despawn(popup);
        arrow(&mut app, KeyCode::ArrowRight);
        assert_eq!(app.world().get::<SliderState>(slider).unwrap().value, 1.);
    }

    #[test]
    fn arrow_keys_do_not_wrap_or_activate_empty_and_single_frame_results() {
        for count in [0, 1, 6] {
            let (mut app, slider) = keyboard_app(count);
            arrow(&mut app, KeyCode::ArrowLeft);
            assert_eq!(app.world().get::<SliderState>(slider).unwrap().value, 0.);
            for _ in 0..8 {
                arrow(&mut app, KeyCode::ArrowRight);
            }
            assert_eq!(
                app.world().get::<SliderState>(slider).unwrap().value,
                count.saturating_sub(1) as f32
            );
            assert!(!app.world().resource::<PlaybackState>().playing);
        }
    }
}
