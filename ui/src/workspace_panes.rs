//! Keep the requested widths separate from the space
//! actually available, so resizing the window never forgets a preference.
use crate::{
    ButtonInteraction, InteractionButton,
    layout::{ChildSceneExt, UiInputCapture},
};
use bevy::{
    prelude::*,
    window::{CursorIcon, SystemCursorIcon, WindowEvent},
};

const RAIL: f32 = 14.;
pub(crate) const MIN: [f32; 2] = [140., 314.];
const CENTER: f32 = 360.;
const BASE: Color = Color::srgb(0.085, 0.12, 0.15);
const HOT: Color = Color::srgb(0.14, 0.43, 0.54);

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Left,
    Right,
}

#[derive(Component)]
pub(crate) struct Handle {
    side: Side,
    toggle: bool,
}

#[derive(Component)]
pub(crate) struct Arrow(Side);

struct Drag {
    side: Side,
    x: f32,
    width: f32,
}

#[derive(Resource)]
pub(crate) struct PaneState {
    pub(crate) preferred: [f32; 2],
    pub(crate) folded: [bool; 2],
    drag: Option<Drag>,
    pub(crate) capturing: bool,
    cursor: Option<SystemCursorIcon>,
}

impl Default for PaneState {
    fn default() -> Self {
        Self {
            preferred: [156., 342.],
            folded: [false; 2],
            drag: None,
            capturing: false,
            cursor: None,
        }
    }
}

impl PaneState {
    fn widths(&self, window: f32) -> [f32; 2] {
        let min = [0, 1].map(|i| if self.folded[i] { 0. } else { MIN[i] });
        let extra = [0, 1].map(|i| {
            if self.folded[i] {
                0.
            } else {
                (self.preferred[i] - min[i]).max(0.)
            }
        });
        let budget = (window - 2. * RAIL - CENTER - min.iter().sum::<f32>()).max(0.);
        let ratio = (budget / extra.iter().sum::<f32>().max(1.)).min(1.);
        [0, 1].map(|i| min[i] + extra[i] * ratio)
    }

    fn drag_to(&mut self, x: f32, window: f32) {
        let Some(drag) = &self.drag else { return };
        let i = drag.side as usize;
        let change = if i == 0 { x - drag.x } else { drag.x - x };
        let other = self.widths(window)[1 - i];
        let limit = (window - 2. * RAIL - CENTER - other).max(MIN[i]);
        self.preferred[i] = (drag.width + change).clamp(MIN[i], limit);
    }
}

pub(crate) fn spawn(parent: &mut ChildSpawnerCommands, side: Side) {
    parent.spawn_scene(bsn! {
        Node { width:px(RAIL), flex_shrink:0., flex_direction:FlexDirection::Column }
        BackgroundColor(BASE)
        Name::new("Pane divider")
    }).insert(UiInputCapture).with_children(|rail|{
        rail.spawn_scene(bsn! {
            InteractionButton
            Node { height:px(36.), flex_shrink:0., justify_content:JustifyContent::Center, align_items:AlignItems::Center }
            BackgroundColor(BASE)
            Name::new("Collapse or restore pane")
        }).insert(Handle{side,toggle:true}).with_children(|button|{
            button.spawn((Text::new(""), TextColor(Color::srgb(0.72,0.90,0.97)),crate::ui_font::heading_font(15.),Pickable::IGNORE,Arrow(side)));
        });
        rail.spawn_scene(bsn! {
            InteractionButton
            Node { flex_grow:1., align_items:AlignItems::Center, justify_content:JustifyContent::Center }
            BackgroundColor(BASE)
            Name::new("Drag to resize pane")
            Children [
                Node {width:px(3.), height:px(40.), border_radius:BorderRadius::all(px(2.))}
                BackgroundColor(Color::srgb(0.38,0.56,0.64))
                Pickable::IGNORE
            ]
        }).insert(Handle{side,toggle:false});
    });
}

pub(crate) fn resize(
    mut commands: Commands,
    mut state: ResMut<PaneState>,
    windows: Query<(Entity, &Window)>,
    mut events: MessageReader<WindowEvent>,
    mut pointer: Local<Option<Vec2>>,
    popups: Query<(), With<bevy::ui_widgets::MenuPopup>>,
    mut handles: Query<
        (
            &Handle,
            Ref<ButtonInteraction>,
            &mut BackgroundColor,
            &mut Node,
            &ComputedNode,
            &UiGlobalTransform,
        ),
        Without<Side>,
    >,
    mut panels: Query<(&Side, &mut Node)>,
    mut arrows: Query<(&Arrow, &mut Text)>,
) {
    let Ok((entity, window)) = windows.single() else {
        return;
    };
    let width = window.width();

    let mut icon = None;
    state.capturing = state.drag.is_some();
    // A complete drag may fit between two updates. Read the cursor and
    // button messages in order, preserving the position at the press.
    for event in events.read() {
        match event {
            WindowEvent::CursorMoved(e) if e.window == entity => {
                *pointer = Some(e.position);
                state.drag_to(e.position.x, width);
            }
            WindowEvent::MouseButtonInput(e)
                if e.window == entity && e.button == MouseButton::Left =>
            {
                if !e.state.is_pressed() {
                    state.drag = None;
                    continue;
                }
                let Some(pos) = *pointer else { continue };
                if !popups.is_empty() {
                    continue;
                }
                for (handle, _, _, _, node, transform) in &handles {
                    if handle.toggle || state.folded[handle.side as usize] {
                        continue;
                    }
                    let center = transform.transform_point2(Vec2::ZERO) * node.inverse_scale_factor;
                    let half = node.size() * (node.inverse_scale_factor * 0.5);
                    if (pos - center).abs().cmple(half).all() {
                        state.drag = Some(Drag {
                            side: handle.side,
                            x: pos.x,
                            width: state.widths(width)[handle.side as usize],
                        });
                        state.capturing = true;
                        break;
                    }
                }
            }
            WindowEvent::WindowFocused(e) if e.window == entity && !e.focused => {
                state.drag = None;
                *pointer = None;
            }
            _ => {}
        }
    }
    for (handle, interaction, mut color, _, _, _) in &mut handles {
        let i = handle.side as usize;
        let hovered = *interaction != ButtonInteraction::None;
        if hovered {
            icon = Some(if handle.toggle {
                SystemCursorIcon::Pointer
            } else {
                SystemCursorIcon::EwResize
            });
        }
        if handle.toggle
            && interaction.is_changed()
            && *interaction == ButtonInteraction::Pressed
            && !state.capturing
        {
            state.folded[i] = !state.folded[i];
            state.capturing = true;
        }
        color.set_if_neq(BackgroundColor(if hovered { HOT } else { BASE }));
    }
    if state.drag.is_some() {
        icon = Some(SystemCursorIcon::EwResize);
    }
    if state.cursor != icon {
        state.cursor = icon;
        commands
            .entity(entity)
            .insert(CursorIcon::System(icon.unwrap_or_default()));
    }
    let widths = state.widths(width);
    for (side, mut node) in &mut panels {
        let i = *side as usize;
        let display = if state.folded[i] {
            Display::None
        } else {
            Display::Flex
        };
        if node.width != px(widths[i]) || node.display != display {
            node.width = px(widths[i]);
            node.display = display;
        }
    }
    for (handle, _, _, mut node, _, _) in &mut handles {
        if !handle.toggle {
            let display = if state.folded[handle.side as usize] {
                Display::None
            } else {
                Display::Flex
            };
            if node.display != display {
                node.display = display;
            }
        }
    }
    for (arrow, mut text) in &mut arrows {
        let left = (arrow.0 == Side::Left) != state.folded[arrow.0 as usize];
        let label = if left { "<" } else { ">" };
        if text.0 != label {
            text.0 = label.into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mirrored_handles_preserve_center_and_restore_requested_widths() {
        let mut state = PaneState::default();
        for side in [Side::Left, Side::Right] {
            let i = side as usize;
            let width = state.widths(1280.)[i];
            state.drag = Some(Drag {
                side,
                x: 500.,
                width,
            });
            state.drag_to(if i == 0 { 560. } else { 440. }, 1280.);
            assert_eq!(state.widths(1280.)[i], width + 60.);
        }
        let previous = state.widths(1280.);
        assert_eq!(state.widths(760.), MIN);
        state.folded = [true, true];
        assert_eq!(state.widths(1280.), [0., 0.]);
        state.folded = [false, false];
        assert_eq!(state.widths(1280.), previous);
        state.drag_to(-1000., 1280.);
        assert_eq!(
            1280. - 2. * RAIL - state.widths(1280.).iter().sum::<f32>(),
            CENTER
        );
    }

    #[test]
    fn fast_drag_keeps_press_position_and_captures_release_frame() {
        use bevy::{
            input::{ButtonState, mouse::MouseButtonInput},
            window::CursorMoved,
        };
        let mut app = App::new();
        app.add_message::<WindowEvent>()
            .init_resource::<PaneState>()
            .add_systems(Update, resize);
        let window = app.world_mut().spawn(Window::default()).id();
        let panel = app.world_mut().spawn((Side::Left, Node::default())).id();
        app.world_mut().spawn((
            Handle {
                side: Side::Left,
                toggle: false,
            },
            InteractionButton,
            BackgroundColor::default(),
            ComputedNode {
                size: Vec2::new(28., 200.),
                inverse_scale_factor: 0.5,
                ..default()
            },
            UiGlobalTransform::default(),
        ));
        let moved = |x| {
            WindowEvent::CursorMoved(CursorMoved {
                window,
                position: Vec2::new(x, 10.),
                delta: None,
            })
        };
        let button = |state| {
            WindowEvent::MouseButtonInput(MouseButtonInput {
                window,
                button: MouseButton::Left,
                state,
            })
        };
        for event in [
            moved(4.),
            button(ButtonState::Pressed),
            moved(92.),
            button(ButtonState::Released),
            moved(130.),
        ] {
            app.world_mut().write_message(event);
        }
        app.update();
        assert_eq!(app.world().get::<Node>(panel).unwrap().width, px(244.));
        assert!(app.world().resource::<PaneState>().capturing);
        app.update();
        assert!(!app.world().resource::<PaneState>().capturing);
    }
}
