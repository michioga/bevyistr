//! Axis presets and numeric controls for the Results section.
use crate::{
    InteractionButton,
    slider::{SliderConfig, SliderId, SliderState, SliderTrack, spawn_slider},
    ui_font::button_text_scene,
};
use bevy::{
    input_focus::tab_navigation::TabIndex,
    prelude::*,
    scene::Scene,
    ui_widgets::{Activate, Button as WidgetButton},
};
use fem_core::FemResultSet;
use visualization::{ResultSectionDisplay, ResultSectionSettings, SectionStatus};

#[derive(Component, Clone, Copy)]
enum SectionPanel {
    Root,
    Options,
}
#[derive(Component, Clone, Copy)]
enum SectionButton {
    Toggle,
    Exterior,
    Axis(f32, f32),
}
#[derive(Component)]
struct SectionStatusText;

pub(crate) fn register(app: &mut App) {
    app.init_resource::<ResultSectionSettings>()
        .init_resource::<ResultSectionDisplay>()
        .add_systems(Update, sync);
}

pub(crate) fn spawn(parent: &mut ChildSpawnerCommands) {
    let section = parent.target_entity();
    parent
        .commands()
        .spawn_scene(bsn! {
            @section_panel(SectionPanel::Root)
            Children [ @section_button(SectionButton::Toggle, "Section view") ]
        })
        .insert(ChildOf(section))
        .with_children(|panel| {
            let root = panel.target_entity();
            panel
                .commands()
                .spawn_scene(bsn! {
                    @section_panel(SectionPanel::Options)
                    Children [
                        Node { width: percent(100), column_gap: px(4) }
                        Children [
                            @section_button(SectionButton::Axis(0.0, 0.0), "X")
                            --
                            @section_button(SectionButton::Axis(90.0, 0.0), "Y")
                            --
                            @section_button(SectionButton::Axis(0.0, 90.0), "Z")
                        ]
                    ]
                })
                .insert(ChildOf(root))
                .with_children(|content| {
                    for (id, label, min, max, value) in [
                        (SliderId::SectionPosition, "Position (%)", 0.0, 100.0, 50.0),
                        (
                            SliderId::SectionAzimuth,
                            "Azimuth (deg)",
                            -180.0,
                            180.0,
                            0.0,
                        ),
                        (
                            SliderId::SectionElevation,
                            "Elevation (deg)",
                            -90.0,
                            90.0,
                            90.0,
                        ),
                    ] {
                        spawn_slider(
                            content,
                            SliderConfig {
                                width: 270.0,
                                min,
                                max,
                                value,
                                label,
                                id,
                            },
                        );
                    }
                    let options = content.target_entity();
                    let mut commands = content.commands();
                    commands
                        .spawn_scene(section_button(
                            SectionButton::Exterior,
                            "Show exterior edges",
                        ))
                        .insert(ChildOf(options));
                    commands
                        .spawn_scene(button_text_scene("", 11.0, Color::WHITE))
                        .insert((ChildOf(options), SectionStatusText));
                });
        });
}

fn section_panel(layer: SectionPanel) -> impl Scene {
    bsn! {
        ~{layer}
        Node {
            width: percent(100),
            display: Display::None,
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
        }
    }
}

fn section_button(action: SectionButton, label: &'static str) -> impl Scene {
    bsn! {
        InteractionButton
        ~{WidgetButton}
        ~{TabIndex(0)}
        ~{action}
        Node {
            min_height: px(26),
            flex_grow: 1.0,
            flex_basis: px(0),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(4)),
        }
        BorderColor::all(Color::srgb(0.35, 0.55, 0.62))
        BackgroundColor(Color::srgb(0.10, 0.14, 0.17))
        on(activate)
        Children [ @button_text_scene(label, 11.0, Color::WHITE) ]
    }
}

fn activate(
    event: On<Activate>,
    actions: Query<&SectionButton>,
    results: Res<FemResultSet>,
    mut setup: ResMut<ResultSectionSettings>,
    mut sliders: Query<&mut SliderState, With<SliderTrack>>,
) {
    if results.active_field().is_none() {
        return;
    }
    let Ok(action) = actions.get(event.entity) else {
        return;
    };
    match *action {
        SectionButton::Toggle => setup.enabled = !setup.enabled,
        SectionButton::Exterior => setup.exterior = !setup.exterior,
        SectionButton::Axis(azimuth, elevation) => {
            for mut slider in &mut sliders {
                match slider.id {
                    SliderId::SectionAzimuth => slider.value = azimuth,
                    SliderId::SectionElevation => slider.value = elevation,
                    _ => {}
                }
            }
        }
    }
}

fn normal_from_angles(azimuth: f32, elevation: f32) -> Vec3 {
    let (az_sin, az_cos) = azimuth.to_radians().sin_cos();
    let (el_sin, el_cos) = elevation.to_radians().sin_cos();
    Vec3::from_array([el_cos * az_cos, el_cos * az_sin, el_sin].map(|component| {
        if component.abs() < 1e-7 {
            0.0
        } else {
            component
        }
    }))
}

fn sync(
    results: Res<FemResultSet>,
    mut setup: ResMut<ResultSectionSettings>,
    display: Res<ResultSectionDisplay>,
    sliders: Query<&SliderState, With<SliderTrack>>,
    mut panels: Query<(&SectionPanel, &mut Node)>,
    mut buttons: Query<(&SectionButton, &mut BackgroundColor)>,
    mut status: Query<&mut Text, With<SectionStatusText>>,
) {
    let has_result = results.active_field().is_some();
    if setup.enabled && has_result {
        let (mut fraction, mut azimuth, mut elevation) = (0.5, 0.0, 90.0);
        for slider in &sliders {
            match slider.id {
                SliderId::SectionPosition => fraction = slider.value / 100.0,
                SliderId::SectionAzimuth => azimuth = slider.value,
                SliderId::SectionElevation => elevation = slider.value,
                _ => {}
            }
        }
        let normal = normal_from_angles(azimuth, elevation);
        let next = ResultSectionSettings {
            normal,
            fraction,
            ..*setup
        };
        setup.set_if_neq(next);
    }
    for (layer, mut node) in &mut panels {
        let visible = has_result && (matches!(layer, SectionPanel::Root) || setup.enabled);
        let style = if visible {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != style {
            node.display = style;
        }
    }
    for (button, mut background) in &mut buttons {
        let selected = match *button {
            SectionButton::Toggle => setup.enabled,
            SectionButton::Exterior => setup.exterior,
            SectionButton::Axis(azimuth, elevation) => {
                setup.normal == normal_from_angles(azimuth, elevation)
            }
        };
        background.set_if_neq(BackgroundColor(if selected {
            Color::srgb(0.18, 0.45, 0.55)
        } else {
            Color::srgb(0.10, 0.14, 0.17)
        }));
    }
    for mut text in &mut status {
        text.set_if_neq(Text::new(match display.status {
            SectionStatus::Inactive => "",
            SectionStatus::NeedsSupportedMesh => "No supported element geometry for a section.",
            SectionStatus::Empty => "No section values at this position and frame.",
            SectionStatus::Visible => "Reference geometry | surface probe paused",
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{
        asset::{AssetApp, AssetPlugin},
        feathers::{controls::UnitsRegistry, theme::UiTheme},
        input_focus::InputFocus,
        scene::ScenePlugin,
        ui_widgets::ValueChange,
    };
    use fem_core::{ResultField, StepResult};

    #[test]
    fn section_controls_apply_axis_presets_numeric_plane_and_exterior() {
        let mut app = App::new();
        app.add_plugins((
            TaskPoolPlugin::default(),
            AssetPlugin::default(),
            ScenePlugin,
            bevy::ui_widgets::ButtonPlugin,
        ))
        .init_asset::<Font>()
        .init_asset::<Image>()
        .init_resource::<UnitsRegistry>()
        .init_resource::<UiTheme>()
        .init_resource::<InputFocus>()
        .init_resource::<FemResultSet>()
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn(Node::default()).with_children(spawn);
        });
        register(&mut app);
        app.update();

        let world = app.world_mut();
        let root = world
            .query::<(Entity, &SectionPanel)>()
            .iter(world)
            .find_map(|(entity, layer)| matches!(layer, SectionPanel::Root).then_some(entity))
            .unwrap();
        let root_children = world.get::<Children>(root).unwrap();
        let (toggle, options) = (root_children[0], root_children[1]);
        let option_children = world.get::<Children>(options).unwrap();
        let axes = world.get::<Children>(option_children[0]).unwrap().to_vec();
        assert_eq!(axes.len(), 3);
        let exterior = option_children[option_children.len() - 2];
        assert_eq!(world.get::<Node>(root).unwrap().display, Display::None);

        let mut results = world.resource_mut::<FemResultSet>();
        results.by_mesh = vec![vec![StepResult {
            fields: vec![ResultField::NodeScalar {
                name: "PRESSURE".into(),
                values: vec![1.0],
                min: 1.0,
                max: 1.0,
            }],
            ..default()
        }]];
        results.activate_first();
        app.update();
        assert_eq!(
            app.world().get::<Node>(root).unwrap().display,
            Display::Flex
        );
        assert_eq!(
            app.world().get::<Node>(options).unwrap().display,
            Display::None
        );

        crate::widget_test_input::click(app.world_mut(), toggle);
        app.update();
        assert_eq!(
            app.world().get::<Node>(options).unwrap().display,
            Display::Flex
        );

        for (axis_button, normal) in axes.into_iter().zip([Vec3::X, Vec3::Y, Vec3::Z]) {
            crate::widget_test_input::click(app.world_mut(), axis_button);
            app.update();
            assert_eq!(
                app.world().resource::<ResultSectionSettings>().normal,
                normal
            );
        }

        let world = app.world_mut();
        for (label, value) in [
            ("Position (%)", 75.0_f32),
            ("Azimuth (deg)", 45.0_f32),
            ("Elevation (deg)", 30.0_f32),
        ] {
            let input = world
                .query::<(Entity, &Name)>()
                .iter(world)
                .find_map(|(entity, name)| (name.as_str() == label).then_some(entity))
                .unwrap();
            world.trigger(ValueChange {
                source: input,
                value,
                is_final: true,
            });
        }
        crate::widget_test_input::click(app.world_mut(), exterior);
        app.update();

        let settings = app.world().resource::<ResultSectionSettings>();
        let xy = (3.0_f32 / 8.0).sqrt();
        assert!(settings.normal.distance(Vec3::new(xy, xy, 0.5)) < 1.0e-6);
        assert_eq!(settings.fraction, 0.75);
        assert!(settings.exterior);
        crate::widget_test_input::click(app.world_mut(), toggle);
        app.update();
        assert_eq!(
            app.world().get::<Node>(options).unwrap().display,
            Display::None
        );
    }
}
