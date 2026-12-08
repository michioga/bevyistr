//! Draft-based multi-select popup for project output controls, not contours.
use crate::InteractionButton;
use crate::layout::{ChildSceneExt, SidebarPage, SidebarPageContent, UiInputCapture};
use crate::ui_font::button_text_scene;
use bevy::{
    input_focus::{
        FocusCause, InputFocus,
        tab_navigation::{NavAction, TabIndex},
    },
    picking::hover::Hovered,
    prelude::*,
    ui::InteractionDisabled,
    ui_widgets::{
        Activate, Button as WidgetButton, MenuAction, MenuButton, MenuEvent, MenuFocusState,
        MenuItem, MenuPopup, ScrollArea,
        popover::{Popover, PopoverAlign, PopoverPlacement, PopoverSide},
    },
};
use fem_core::{AnalysisSetup, OUTPUT_QUANTITIES, OutputControl, OutputSettings, OutputTarget};

#[derive(Component, Clone, Copy)]
struct OutputMenu(OutputTarget);
#[derive(Component)]
struct OutputLabel(OutputTarget);
#[derive(Component)]
struct Draft {
    page: SidebarPage,
    target: OutputTarget,
    original: OutputSettings,
    control: OutputControl,
}
#[derive(Component, Clone, Copy)]
struct Choice {
    keyword: &'static str,
    value: Option<bool>,
    popup: Entity,
}
#[derive(Component, Clone, Copy)]
struct Apply(Entity);
#[derive(Component, FromTemplate)]
struct OutputItem;

pub(crate) fn spawn(parent: &mut ChildSpawnerCommands) {
    crate::output_interval::spawn(parent);
    let panel = parent.target_entity();
    parent
        .commands()
        .spawn_scene(button_text_scene(
            "OUTPUT FIELDS | next analysis",
            11.0,
            Color::WHITE,
        ))
        .insert(ChildOf(panel));
    for target in [OutputTarget::Res, OutputTarget::Vis] {
        parent
            .commands()
            .spawn_scene(bsn! {
                ~{OutputMenu(target)}
                Node { flex_direction: FlexDirection::Column }
                on(menu_event)
            })
            .insert(ChildOf(panel))
            .with_children(|menu| {
                let parent = menu.target_entity();
                menu.commands()
                    .spawn_scene(bsn! {
                        InteractionButton
                        ~{WidgetButton}
                        ~{MenuButton}
                        ~{TabIndex(0)}
                        ~{crate::popup_trigger::node()}
                        BackgroundColor(Color::srgb(0.14, 0.30, 0.37))
                    })
                    .insert((ChildOf(parent), crate::popup_trigger::bundle()))
                    .with_children(|button| {
                        crate::popup_trigger::content(
                            button,
                            format!("{} fields...", target.label()),
                            OutputLabel(target),
                            "Click to edit output fields. Apply commits; Esc cancels.",
                        );
                    });
            });
    }
    parent
        .commands()
        .spawn_scene(button_text_scene(
            "DISP + NMISES: basics. Output is separate from Results / Contour.",
            11.0,
            Color::WHITE,
        ))
        .insert(ChildOf(panel));
}

fn menu_event(
    event: On<MenuEvent>,
    menus: Query<(Entity, &OutputMenu, &Children)>,
    parents: Query<&ChildOf>,
    drafts: Query<&Draft>,
    choices: Query<&Choice>,
    buttons: Query<(), With<MenuButton>>,
    setup: Res<AnalysisSetup>,
    page: Res<SidebarPage>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    // A quantity choice must keep the popup and keyboard focus open. Apply,
    // Escape, outside click and focus loss retain native menu dismissal.
    // Propagation retargets `source` to the menu root. Keep the originating
    // item to distinguish a multi-select click from dismissal of the popup.
    if choices.contains(event.original_event_target())
        && matches!(event.action, MenuAction::CloseAll | MenuAction::FocusRoot)
    {
        return;
    }
    let Some((anchor, menu, children)) = std::iter::once(event.source)
        .chain(parents.iter_ancestors(event.source))
        .find_map(|e| menus.get(e).ok())
    else {
        return;
    };
    let existing = children.iter().find(|e| drafts.contains(*e));
    match event.action {
        MenuAction::FocusRoot => {
            if let Some(button) = children.iter().find(|e| buttons.contains(*e)) {
                focus.set(button, FocusCause::Navigated);
            }
        }
        MenuAction::CloseAll => {
            if let Some(e) = existing {
                commands.entity(e).despawn();
            }
        }
        MenuAction::Open(_) | MenuAction::Toggle => {
            if !SidebarPageContent::analysis().contains(*page) {
                return;
            }
            if let Some(e) = existing {
                if matches!(event.action, MenuAction::Toggle) {
                    commands.entity(e).despawn();
                }
                return;
            }
            let nav = if let MenuAction::Open(nav) = event.action {
                nav
            } else {
                NavAction::First
            };
            spawn_popup(&mut commands, anchor, *page, menu.0, &setup.output, nav);
        }
    }
}

fn spawn_popup(
    commands: &mut Commands,
    anchor: Entity,
    page: SidebarPage,
    target: OutputTarget,
    output: &OutputSettings,
    nav: NavAction,
) {
    let control = output.get(target);
    let editable = control.editable(target);
    let popup = commands
        .spawn_scene(bsn! {
            ~{MenuPopup::default()}
            ~{MenuFocusState::Opening(nav)}
            ~{GlobalZIndex(200)}
            ~{OverrideClip}
            ~{ScrollArea}
            Node {
                position_type: PositionType::Absolute,
                width: px(410),
                max_width: Val::Vw(90.0),
                max_height: Val::Vh(55.0),
                flex_direction: FlexDirection::Column,
                overflow: Overflow::scroll_y(),
                padding: UiRect::all(px(6)),
                row_gap: px(4),
            }
            BackgroundColor(Color::srgb(0.07, 0.10, 0.12))
        })
        .insert((
            ChildOf(anchor),
            Draft {
                page,
                target,
                original: output.clone(),
                control: control.clone(),
            },
            UiInputCapture,
            Popover {
                positions: vec![
                    PopoverPlacement {
                        side: PopoverSide::Bottom,
                        align: PopoverAlign::Start,
                        gap: 4.0,
                    },
                    PopoverPlacement {
                        side: PopoverSide::Top,
                        align: PopoverAlign::Start,
                        gap: 4.0,
                    },
                ],
                window_margin: 10.0,
            },
        ))
        .id();
    commands.entity(popup).with_children(|content| {
        let caption = if editable {
            "Choose fields, then Apply. Esc cancels."
        } else {
            "Imported advanced controls: read-only"
        };
        content.spawn_scene(button_text_scene(
            format!("{} | {caption}", output.label(target)),
            11.0,
            Color::WHITE,
        ));
        if editable {
            content.spawn_scene(button_text_scene(
                "Default = solver default, not OFF. Available fields depend on analysis / elements.",
                11.0,
                Color::WHITE,
            ));
            content.commands()
                .spawn_scene(bsn! {
                    ~{MenuItem}
                    OutputItem
                    ~{Apply(popup)}
                    ~{Hovered::default()}
                    ~{TabIndex(0)}
                    Node { min_height: px(28), flex_shrink: 0.0, padding: UiRect::all(px(5)) }
                    BackgroundColor(Color::srgb(0.12, 0.35, 0.23))
                    on(apply)
                    on(crate::popup_keyboard::handle)
                    Children [ @button_text_scene("Apply output fields", 11.0, Color::WHITE) ]
                })
                .insert(ChildOf(popup));
            for &(keyword, label) in OUTPUT_QUANTITIES {
                spawn_quantity_row(content, popup, keyword, label);
            }
        } else {
            content.spawn_scene(button_text_scene(
                "GROUP / ACTION or extended syntax is preserved on export. Edit those cards in the CNT file.",
                11.0,
                Color::WHITE,
            ));
            for card in &control.cards {
                content.spawn_scene(button_text_scene(
                    format!("{}\n{}", card.header, card.lines.join("\n")),
                    11.0,
                    Color::WHITE,
                ));
            }
            content.commands()
                .spawn_scene(bsn! {
                    ~{MenuItem}
                    OutputItem
                    ~{TabIndex(0)}
                    ~{Hovered::default()}
                    BackgroundColor(Color::srgb(0.12, 0.35, 0.23))
                    Node { min_height: px(28), flex_shrink: 0.0 }
                    on(crate::popup_keyboard::handle)
                    Children [ @button_text_scene("Close (unchanged)", 11.0, Color::WHITE) ]
                })
                .insert(ChildOf(popup));
        }
    });
}

fn spawn_quantity_row(
    content: &mut ChildSpawnerCommands,
    popup: Entity,
    keyword: &'static str,
    label: &'static str,
) {
    content
        .commands()
        .spawn_scene(bsn! {
            Node {
                align_items: AlignItems::Center,
                min_height: px(34),
                flex_shrink: 0.0,
                column_gap: px(3),
            }
        })
        .insert(ChildOf(popup))
        .with_children(|row| {
            row.spawn_scene(bsn! {
                @button_text_scene(format!("{keyword}\n{label}"), 11.0, Color::WHITE)
                Node { flex_grow: 1.0, flex_basis: px(180) }
            });
            let row_entity = row.target_entity();
            let mut commands = row.commands();
            for (value, label) in [(None, "Default"), (Some(true), "ON"), (Some(false), "OFF")] {
                let width = if value.is_none() { 52 } else { 34 };
                let mut button = commands.spawn_scene(bsn! {
                    ~{MenuItem}
                    OutputItem
                    ~{Choice { keyword, value, popup }}
                    ~{Hovered::default()}
                    ~{TabIndex(0)}
                    Node {
                        width: px(width),
                        min_height: px(27),
                        flex_shrink: 0.0,
                        padding: UiRect::all(px(4)),
                    }
                    BackgroundColor(Color::srgb(0.1, 0.14, 0.17))
                    on(choose)
                    on(crate::popup_keyboard::handle)
                    Children [ @button_text_scene(label, 11.0, Color::WHITE) ]
                });
                button.insert(ChildOf(row_entity));
                // Preserve imported OFF, but don't author OFF for the two basics.
                if matches!(keyword, "DISP" | "NMISES") && value == Some(false) {
                    button.insert(InteractionDisabled);
                }
            }
        });
}

fn choose(event: On<Activate>, choices: Query<&Choice>, mut drafts: Query<&mut Draft>) {
    let Ok(choice) = choices.get(event.entity) else {
        return;
    };
    if matches!(choice.keyword, "DISP" | "NMISES") && choice.value == Some(false) {
        return;
    }
    if let Ok(mut draft) = drafts.get_mut(choice.popup) {
        let target = draft.target;
        draft.control.set(target, choice.keyword, choice.value);
    }
}

fn apply(
    event: On<Activate>,
    applies: Query<&Apply>,
    drafts: Query<&Draft>,
    mut setup: ResMut<AnalysisSetup>,
) {
    let Ok(button) = applies.get(event.entity) else {
        return;
    };
    let Ok(draft) = drafts.get(button.0) else {
        return;
    };
    // A project load or undo while the menu is open must never be overwritten.
    if setup.output == draft.original && setup.output.get(draft.target) != &draft.control {
        *setup.output.get_mut(draft.target) = draft.control.clone();
    }
}

pub(crate) fn register(app: &mut App) {
    app.add_systems(
        Update,
        sync.after(crate::layout::sidebar_page_button_system).in_set(crate::popup_trigger::MenuSync),
    );
}

fn sync(
    page: Res<SidebarPage>,
    setup: Res<AnalysisSetup>,
    mut commands: Commands,
    drafts: Query<(Entity, &Draft)>,
    mut labels: Query<(&OutputLabel, &mut Text)>,
    mut choices: Query<(Entity, Option<&Choice>, &Hovered, &mut BackgroundColor), With<OutputItem>>,
    mut focus: ResMut<InputFocus>,
    parents: Query<&ChildOf>,
    menus: Query<(), With<OutputMenu>>,
) {
    if !SidebarPageContent::analysis().contains(*page) && focus.get().is_some_and(|e| parents.iter_ancestors(e).any(|p| menus.contains(p))) {
        focus.clear();
    }
    for (entity, draft) in &drafts {
        if *page != draft.page || setup.output != draft.original {
            if focus.get().is_some_and(|e| e == entity || parents.iter_ancestors(e).any(|p| p == entity)) {
                focus.clear();
            }
            commands.entity(entity).despawn();
        }
    }
    for (label, mut text) in &mut labels {
        let control = setup.output.get(label.0);
        let summary = if !control.editable(label.0) {
            "imported / read-only"
        } else if ["DISP", "NMISES"]
            .iter()
            .any(|k| control.value(k) == Some(false))
        {
            "baseline OFF in CNT"
        } else {
            "choose output fields"
        };
        text.set_if_neq(Text::new(format!("{}: {summary}", setup.output.label(label.0))));
    }
    for (entity, choice, hovered, mut background) in &mut choices {
        let selected = choice.is_some_and(|choice| drafts
            .get(choice.popup)
            .is_ok_and(|(_, d)| d.control.value(choice.keyword) == choice.value));
        background.set_if_neq(BackgroundColor(if focus.get() == Some(entity) {
            Color::srgb(0.22, 0.40, 0.47)
        } else if selected {
            Color::srgb(0.16, 0.43, 0.51)
        } else if hovered.get() {
            Color::srgb(0.22, 0.28, 0.32)
        } else if choice.is_none() {
            Color::srgb(0.12, 0.35, 0.23)
        } else {
            Color::srgb(0.1, 0.14, 0.17)
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{asset::AssetPlugin, scene::ScenePlugin};

    #[test]
    fn output_popup_keyboard_edits_stay_draft_and_escape_cancels() {
        let mut app = App::new();
        app.add_plugins((
            TaskPoolPlugin::default(),
            AssetPlugin::default(),
            ScenePlugin,
        ));
        crate::widget_test_input::enable_menu_widgets(&mut app);
        app.init_resource::<AnalysisSetup>().init_resource::<InputFocus>()
            .insert_resource(SidebarPage::Solve)
            .add_systems(Startup, |mut commands: Commands| { commands.spawn(Node::default()).with_children(spawn); })
            .add_systems(Update, sync);
        crate::widget_test_input::enable_keyboard(&mut app);
        app.update();
        let root = app.world_mut().query::<(Entity, &OutputMenu)>().iter(app.world())
            .find(|(_, m)| m.0 == OutputTarget::Res).unwrap().0;
        let button = app.world().get::<Children>(root).unwrap()[0];
        crate::widget_test_input::click(app.world_mut(), button); app.update();
        let popup = app.world_mut().query_filtered::<Entity, With<Draft>>().single(app.world()).unwrap();
        let choice = app.world_mut().query::<(Entity, &Choice)>().iter(app.world())
            .find(|(_, c)| c.keyword == "REACTION" && c.value == Some(true)).unwrap().0;
        app.world_mut().resource_mut::<InputFocus>().set(choice, FocusCause::Navigated);
        crate::widget_test_input::key(&mut app, KeyCode::Enter);
        assert_eq!(app.world().get::<Draft>(popup).unwrap().control.value("REACTION"), Some(true));
        assert_eq!(app.world().resource::<AnalysisSetup>().output.res.value("REACTION"), None);
        crate::widget_test_input::key(&mut app, KeyCode::Escape);
        assert!(app.world().get_entity(popup).is_err(), "Escape must not be suppressed as a multi-select click");
        assert_eq!(app.world().resource::<AnalysisSetup>().output.res.value("REACTION"), None);
        assert_eq!(app.world().resource::<InputFocus>().get(), Some(button));
        // Reopen, edit, Home returns to Apply; Enter commits only then.
        crate::widget_test_input::click(app.world_mut(), button); app.update();
        let choice = app.world_mut().query::<(Entity, &Choice)>().iter(app.world())
            .find(|(_, c)| c.keyword == "REACTION" && c.value == Some(true)).unwrap().0;
        app.world_mut().resource_mut::<InputFocus>().set(choice, FocusCause::Navigated);
        crate::widget_test_input::key(&mut app, KeyCode::Enter);
        crate::widget_test_input::key(&mut app, KeyCode::Home);
        let focused = app.world().resource::<InputFocus>().get().unwrap();
        assert!(app.world().get::<Apply>(focused).is_some());
        crate::widget_test_input::key(&mut app, KeyCode::Enter);
        assert_eq!(app.world().resource::<AnalysisSetup>().output.res.value("REACTION"), Some(true));
        assert_eq!(app.world_mut().query_filtered::<Entity, With<Draft>>().iter(app.world()).count(), 0);
    }

    #[test]
    fn output_popups_open_and_apply_in_materials() {
        for target in [OutputTarget::Res, OutputTarget::Vis] {
            assert_pointer_applies(target);
        }
    }

    fn assert_pointer_applies(target: OutputTarget) {
        let mut app = App::new();
        app.add_plugins((
            TaskPoolPlugin::default(),
            AssetPlugin::default(),
            ScenePlugin,
        ));
        crate::widget_test_input::enable_menu_widgets(&mut app);
        app.init_resource::<AnalysisSetup>()
            .init_resource::<InputFocus>()
            .insert_resource(SidebarPage::Materials)
            .add_systems(Startup, |mut commands: Commands| {
                commands.spawn(Node::default()).with_children(spawn);
            })
            .add_systems(Update, sync);
        app.update();
        let root = app
            .world_mut()
            .query::<(Entity, &OutputMenu)>()
            .iter(app.world())
            .find(|(_, menu)| menu.0 == target)
            .unwrap()
            .0;
        let button = app.world().get::<Children>(root).unwrap()[0];
        let button_text = app.world().get::<Children>(button).unwrap()[0];
        assert_eq!(
            app.world().get::<bevy::picking::Pickable>(button_text),
            Some(&bevy::picking::Pickable::IGNORE)
        );
        crate::widget_test_input::click(app.world_mut(), button);
        app.update();
        let popup = app
            .world_mut()
            .query_filtered::<Entity, With<Draft>>()
            .single(app.world())
            .unwrap();
        let choice = app
            .world_mut()
            .query::<(Entity, &Choice)>()
            .iter(app.world())
            .find(|(_, c)| c.keyword == "REACTION" && c.value == Some(true))
            .unwrap()
            .0;
        let item_text = app.world().get::<Children>(choice).unwrap()[0];
        assert_eq!(
            app.world().get::<bevy::picking::Pickable>(item_text),
            Some(&bevy::picking::Pickable::IGNORE)
        );
        crate::widget_test_input::click(app.world_mut(), choice);
        app.update();
        assert_eq!(
            app.world()
                .get::<Draft>(popup)
                .unwrap()
                .control
                .value("REACTION"),
            Some(true)
        );
        assert_eq!(
            app.world()
                .resource::<AnalysisSetup>()
                .output
                .get(target)
                .value("REACTION"),
            None
        );
        let apply = app
            .world_mut()
            .query_filtered::<Entity, With<Apply>>()
            .single(app.world())
            .unwrap();
        let apply_text = app.world().get::<Children>(apply).unwrap()[0];
        assert_eq!(
            app.world().get::<bevy::picking::Pickable>(apply_text),
            Some(&bevy::picking::Pickable::IGNORE)
        );
        crate::widget_test_input::click(app.world_mut(), apply);
        assert_eq!(
            app.world()
                .resource::<AnalysisSetup>()
                .output
                .get(target)
                .value("REACTION"),
            Some(true)
        );
        assert_eq!(
            app.world()
                .resource::<AnalysisSetup>()
                .output
                .get(if target == OutputTarget::Res { OutputTarget::Vis } else { OutputTarget::Res })
                .value("REACTION"),
            None
        );
        assert!(app.world().get_entity(popup).is_err());
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("output.cnt");
        let setup = app.world().resource::<AnalysisSetup>();
        hecmw::cnt_writer::write_cnt_file(&path, setup).unwrap();
        let reloaded = hecmw::load_cnt_file(&path, &fem_core::FemMesh::demo_hex8(), 0).unwrap();
        assert!(reloaded.import_issues.is_empty());
        assert_eq!(reloaded.output, setup.output);
    }
    #[test]
    fn popup_opens_multiple_choices_stay_open_and_dismissal_discards_draft() {
        let mut app = App::new();
        app.add_plugins((
            TaskPoolPlugin::default(),
            AssetPlugin::default(),
            ScenePlugin,
        ));
        crate::widget_test_input::enable_menu_widgets(&mut app);
        app.init_resource::<AnalysisSetup>()
            .init_resource::<InputFocus>()
            .insert_resource(SidebarPage::Solve);
        let root = app
            .world_mut()
            .spawn((OutputMenu(OutputTarget::Res), Node::default()))
            .observe(menu_event)
            .id();
        let button = app.world_mut().spawn((ChildOf(root), MenuButton)).id();
        app.world_mut().trigger(MenuEvent {
            source: button,
            action: MenuAction::Toggle,
        });
        app.world_mut().flush();
        let popup = app
            .world_mut()
            .query_filtered::<Entity, With<Draft>>()
            .single(app.world())
            .unwrap();
        let choice = app
            .world_mut()
            .query::<(Entity, &Choice)>()
            .iter(app.world())
            .find(|(_, c)| c.keyword == "REACTION" && c.value == Some(true))
            .unwrap()
            .0;
        app.world_mut().trigger(Activate { entity: choice });
        app.world_mut().trigger(MenuEvent {
            source: choice,
            action: MenuAction::FocusRoot,
        });
        app.world_mut().trigger(MenuEvent {
            source: choice,
            action: MenuAction::CloseAll,
        });
        assert!(app.world().get_entity(popup).is_ok());
        assert_eq!(
            app.world()
                .get::<Draft>(popup)
                .unwrap()
                .control
                .value("REACTION"),
            Some(true)
        );
        app.world_mut().trigger(MenuEvent {
            source: popup,
            action: MenuAction::CloseAll,
        });
        app.world_mut().flush();
        assert!(app.world().get_entity(popup).is_err());
        assert_eq!(
            app.world()
                .resource::<AnalysisSetup>()
                .output
                .res
                .value("REACTION"),
            None
        );
    }
    #[test]
    fn choices_are_drafts_until_apply_and_stale_apply_is_rejected() {
        let mut app = App::new();
        crate::widget_test_input::enable_menu_widgets(&mut app);
        app.init_resource::<AnalysisSetup>();
        let original = OutputSettings::default();
        let popup = app
            .world_mut()
            .spawn(Draft {
                page: SidebarPage::Solve,
                target: OutputTarget::Vis,
                control: original.vis.clone(),
                original: original.clone(),
            })
            .id();
        let choice = app
            .world_mut()
            .spawn(Choice {
                keyword: "REACTION",
                value: Some(true),
                popup,
            })
            .observe(choose)
            .id();
        let button = app.world_mut().spawn(Apply(popup)).observe(apply).id();
        app.world_mut().trigger(Activate { entity: choice });
        assert_eq!(app.world().resource::<AnalysisSetup>().output, original);
        assert_eq!(
            app.world()
                .get::<Draft>(popup)
                .unwrap()
                .control
                .value("REACTION"),
            Some(true)
        );
        app.world_mut().trigger(Activate { entity: button });
        assert_eq!(
            app.world()
                .resource::<AnalysisSetup>()
                .output
                .vis
                .value("REACTION"),
            Some(true)
        );
        assert_eq!(
            app.world()
                .resource::<AnalysisSetup>()
                .output
                .res
                .value("REACTION"),
            None
        );
        app.world_mut().resource_mut::<AnalysisSetup>().output = OutputSettings::inherited();
        app.world_mut().trigger(Activate { entity: button });
        assert_eq!(
            app.world().resource::<AnalysisSetup>().output,
            OutputSettings::inherited()
        );
    }
    #[test]
    fn sync_initializes_and_discards_stale_drafts() {
        let mut app = App::new();
        crate::widget_test_input::enable_menu_widgets(&mut app);
        app.init_resource::<AnalysisSetup>()
            .init_resource::<InputFocus>()
            .insert_resource(SidebarPage::Solve)
            .add_systems(Update, sync);
        let original = OutputSettings::default();
        let popup = app
            .world_mut()
            .spawn(Draft {
                page: SidebarPage::Solve,
                target: OutputTarget::Res,
                control: original.res.clone(),
                original,
            })
            .id();
        app.update();
        assert!(app.world().get_entity(popup).is_ok());
        *app.world_mut().resource_mut::<SidebarPage>() = SidebarPage::Materials;
        app.update();
        assert!(app.world().get_entity(popup).is_err());
    }
}
