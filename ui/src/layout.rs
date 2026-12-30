use crate::workspace_panes::{self, Side};
use crate::assembly_ui::spawn_assembly_ui;
use crate::bc_loads_ui::{BoundaryLoadsListContainer, spawn_boundary_load_editor};
use crate::contact_ui::{
    spawn_contact_definition_ui, spawn_contact_detection_ui, spawn_contact_review_ui,
};
use crate::materials_ui::{spawn_material_color_controls, spawn_materials_ui};
use crate::measurement::{MeasurementBoxRoot, MeasurementBoxState};
use crate::mpc_ui::spawn_mpc_ui;
use crate::project_io::spawn_model_file_ui;
use crate::results_ui::ResultSliderSection;
use crate::selection_ui::{
    DEFAULT_SMOOTH_ANGLE_DEG, SelectionContextText, SelectionLevelButton, SelectionOperationHint,
    SelectionToolbar, SurfaceAngleControls, SurfaceSelectionControls, SurfaceSelectionHint,
    SurfaceSelectionMode, SurfaceSelectionModeButton, SurfaceSelectionUnavailableHint,
    spawn_model_selection_ui, spawn_model_sets_ui, spawn_selection_summary,
};
use crate::slider::{SliderConfig, SliderId, spawn_slider};
use crate::solve_ui::spawn_solve_ui;
use crate::step_import::StepImport;
use crate::{ButtonInteraction, InteractionButton};
use bevy::{
    camera::Viewport,
    prelude::*,
    scene::Scene,
    ui::ScrollPosition,
    ui_widgets::{ControlOrientation, ScrollArea, Scrollbar, ScrollbarThumb},
};
use fem_core::{MainViewportCamera, SelectionLevel, UiPointerState, ViewportTool};
use visualization::{VisualizationMode, VisualizationSettings};

const PANEL_BG: Color = Color::srgb(0.055, 0.075, 0.098);
const CHROME_BG: Color = Color::srgb(0.075, 0.105, 0.136);
pub(crate) const PANEL_BORDER: Color = Color::srgba(0.34, 0.40, 0.44, 0.72);
pub(crate) const TEXT_MAIN: Color = Color::srgb(0.88, 0.92, 0.94);
pub(crate) const TEXT_MUTED: Color = Color::srgb(0.58, 0.66, 0.70);
pub(crate) const BUTTON_NORMAL: Color = Color::srgba(0.10, 0.12, 0.14, 0.94);
const BUTTON_HOVERED: Color = Color::srgba(0.18, 0.22, 0.24, 0.96);
const BUTTON_ACTIVE: Color = Color::srgb(0.18, 0.45, 0.55);
const BUTTON_PRESSED: Color = Color::srgb(0.22, 0.55, 0.66);
const ACTIVE_BORDER: Color = Color::srgb(0.57, 0.86, 0.92);
#[derive(Component)]
pub(crate) struct RenderModeButton {
    mode: VisualizationMode,
}

#[path = "setup_delta.rs"]
mod setup_delta;
use setup_delta::SetupDelta;

/// Skip only our own change. A new edit before the next update still counts.
#[derive(Resource, Default)]
pub(crate) struct UndoInProgress(Option<bevy::ecs::change_detection::Tick>);

/// History and change-detection baseline belong to the same model.
/// Dropping only the two stacks would reinsert the old baseline on the next update.
#[derive(Resource, Debug, Clone, Default)]
pub(crate) struct UndoStack {
    pub undo: Vec<SetupDelta>,
    pub redo: Vec<SetupDelta>,
    previous: Option<fem_core::AnalysisSetup>,
    // Position of the last successful export. MAX means evicted or branched away.
    saved_depth: usize,
    saved_model: Option<bevy::ecs::change_detection::Tick>,
}

impl UndoStack {
    const MAX_DEPTH: usize = 20;

    pub(crate) fn reset_for_new_model(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn mark_exported(&mut self, model: &Res<fem_core::FemModel>, setup: &fem_core::AnalysisSetup) {
        // An edit and Export may run before the ordinary end-of-frame capture.
        if let Some(previous) = self.previous.as_mut() {
            let delta = SetupDelta::capture(previous, setup);
            self.push(delta);
        }
        self.saved_depth = self.undo.len();
        self.saved_model = Some(model.last_changed());
    }

    pub(crate) fn dirty(&self, model: bevy::ecs::change_detection::Tick, setup: &fem_core::AnalysisSetup) -> bool {
        self.saved_depth != self.undo.len()
            || self.saved_model.is_some_and(|saved| saved != model)
            || self.previous.as_ref().is_some_and(|baseline| baseline != setup)
    }

    fn push(&mut self, delta: SetupDelta) {
        if delta.is_empty() {
            return;
        }
        if self.saved_depth > self.undo.len() {
            self.saved_depth = usize::MAX;
        }
        self.undo.push(delta);
        if self.undo.len() > Self::MAX_DEPTH {
            self.undo.remove(0);
            if self.saved_depth != usize::MAX {
                self.saved_depth = self.saved_depth.checked_sub(1).unwrap_or(usize::MAX);
            }
        }
        self.redo.clear();
    }
}

/// On a delete ("✕") button spawned next to a list entry, identifies which
/// entry to remove and from which list — used by
/// [`delete_setup_entry_button_system`] for boundary conditions, loads,
/// materials, and sections alike, so creating something by accident (a
/// near-certainty when iterating on a model) is always one click to undo.
#[derive(Component, Debug, Clone, Copy)]
pub(crate) enum DeleteSetupEntry {
    BoundaryCondition(usize),
    LoadGroup(usize),
    DistributedLoad(usize),
    Material(usize),
    Section(usize),
}

/// Identifies the sidebar scroll position to reset on page changes.
#[derive(Component)]
pub(crate) struct PanelScrollArea;

/// Marks a UI region that blocks pointer gestures from reaching the 3-D
/// viewport. This covers the whole sidebar, including non-button areas.
#[derive(Component)]
pub(crate) struct UiInputCapture;

#[derive(Component)]
pub(crate) struct WorkspaceViewport;

/// Image supplied by the application from its packaged icon asset.
#[derive(Resource)]
pub struct WorkspaceIcon(pub Handle<Image>);

/// The task currently shown in the left sidebar.
///
/// Keeping one task visible at a time prevents the sidebar from becoming a
/// single, ever-growing form as FrontISTR features are added.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SidebarPage {
    #[default]
    Model,
    Contact,
    Loads,
    Materials,
    Solve,
    Results,
}

#[derive(Component, Clone, Copy)]
pub(crate) enum SidebarPageButton {
    Page(SidebarPage),
    Setup,
}

/// Visibility mask for a sidebar section or subsection.
#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct SidebarPageContent(u8);

impl SidebarPageContent {
    const MODEL: u8 = 1 << 0;
    const CONTACT: u8 = 1 << 1;
    const LOADS: u8 = 1 << 2;
    const MATERIALS: u8 = 1 << 3;
    const SOLVE: u8 = 1 << 4;
    const RESULTS: u8 = 1 << 5;
    const HIDE_DURING_STEP_PREVIEW: u8 = 1 << 6;

    pub(crate) const fn page(page: SidebarPage) -> Self {
        Self(match page {
            SidebarPage::Model => Self::MODEL,
            SidebarPage::Contact => Self::CONTACT,
            SidebarPage::Loads => Self::LOADS,
            SidebarPage::Materials => Self::MATERIALS,
            SidebarPage::Solve => Self::SOLVE,
            SidebarPage::Results => Self::RESULTS,
        })
    }

    const fn setup() -> Self {
        Self(Self::CONTACT | Self::LOADS | Self::MATERIALS)
    }

    pub(crate) const fn analysis() -> Self {
        Self(Self::LOADS | Self::MATERIALS | Self::SOLVE)
    }

    pub(crate) const fn selection_summary() -> Self {
        Self(Self::MODEL | Self::CONTACT | Self::LOADS)
    }

    const fn pre_analysis() -> Self {
        Self(Self::MODEL | Self::CONTACT | Self::LOADS | Self::MATERIALS | Self::SOLVE)
    }

    const fn part_position() -> Self {
        Self(Self::MODEL | Self::CONTACT)
    }

    const fn hide_during_step_preview(self) -> Self {
        Self(self.0 | Self::HIDE_DURING_STEP_PREVIEW)
    }

    pub(crate) const fn contains(self, page: SidebarPage) -> bool {
        self.0 & Self::page(page).0 != 0
    }
}

/// Spawns an inline scene as a child when the enclosing command queue is applied.
pub(crate) trait ChildSceneExt {
    fn spawn_scene(&mut self, scene: impl Scene) -> EntityCommands<'_>;
}

impl ChildSceneExt for ChildSpawnerCommands<'_> {
    fn spawn_scene(&mut self, scene: impl Scene) -> EntityCommands<'_> {
        let mut child = self.spawn_empty();
        child.apply_scene(scene);
        child
    }
}

pub(crate) fn spawn_ui(mut commands: Commands, icon: Option<Res<WorkspaceIcon>>) {
    commands
        .spawn_scene(bsn! {
            Node {
                width: Val::Vw(100.0),
                height: Val::Vh(100.0),
                flex_direction: FlexDirection::Column,
            }
            Pickable::IGNORE
            Name::new("Workspace")
        })
        .with_children(|workspace| {
            workspace
                .spawn_scene(bsn! {
                    Node {
                        height: px(44.0),
                        flex_shrink: 0.0,
                        align_items: AlignItems::Center,
                        column_gap: px(8.0),
                        padding: UiRect::horizontal(px(12.0)),
                        border: UiRect::bottom(px(1.0)),
                    }
                    BackgroundColor(CHROME_BG)
                    BorderColor::all(PANEL_BORDER)
                    Name::new("WorkspaceHeader")
                })
                .insert(UiInputCapture)
                .with_children(|bar| {
                    if let Some(icon) = icon.as_deref() {
                        bar.spawn((
                            ImageNode::new(icon.0.clone()),
                            Node { width: px(30.0), height: px(30.0), ..default() },
                            Pickable::IGNORE,
                        ));
                    }
                    bar.spawn_scene(bsn! {
                        Text::new(concat!("bevyistr v", env!("CARGO_PKG_VERSION")))
                        TextColor(TEXT_MAIN)
                        Pickable::IGNORE
                    })
                    .insert(crate::ui_font::heading_font(16.0));
                    crate::quick_guide::spawn_launcher(bar);
                });

            workspace
                .spawn_scene(bsn! {
                    Node {
                        flex_grow: 1.0,
                        flex_basis: px(0.0),
                        min_height: px(0.0),
                    }
                    Pickable::IGNORE
                    Name::new("WorkspacePanes")
                })
                .with_children(|panes| {
                    panes
                        .spawn_scene(bsn! {
                            Node {
                                width: px(156.0),
                                min_width: px(0.0),
                                min_height: px(0.0),
                                flex_shrink: 0.0,
                                border: UiRect::right(px(1.0)),
                            }
                            BackgroundColor(PANEL_BG)
                            BorderColor::all(PANEL_BORDER)
                            Name::new("WorkflowPane")
                        })
                        .insert((UiInputCapture, Side::Left))
                        .with_children(spawn_sidebar_navigation);
                    workspace_panes::spawn(panes, Side::Left);

                    panes
                        .spawn_scene(bsn! {
                            Node {
                                flex_direction: FlexDirection::Column,
                                flex_grow: 1.0,
                                flex_basis: px(0.0),
                                min_width: px(0.0),
                            }
                            Pickable::IGNORE
                            Name::new("ModelPane")
                        })
                        .with_children(|pane| {
                            pane.spawn_scene(bsn! {
                                Node {
                                    flex_wrap: FlexWrap::Wrap,
                                    align_items: AlignItems::FlexStart,
                                    border: UiRect::bottom(px(1.0)),
                                }
                                BackgroundColor(CHROME_BG)
                                BorderColor::all(PANEL_BORDER)
                                Name::new("ModelToolbar")
                            })
                            .insert(UiInputCapture)
                            .with_children(|toolbar| {
                                spawn_view_toolbar(toolbar);
                                spawn_selection_level_bar(toolbar);
                            });
                            pane.spawn_scene(bsn! {
                                Node {
                                    flex_grow: 1.0,
                                    min_height: px(0.0),
                                }
                                Pickable::IGNORE
                                Name::new("ModelViewport")
                            })
                            .insert(WorkspaceViewport)
                            .with_children(crate::quick_guide::spawn_panel);
                        });

                    workspace_panes::spawn(panes, Side::Right);
                    panes
                        .spawn_scene(bsn! {
                            Node {
                                width: px(342.0),
                                min_width: px(0.0),
                                min_height: px(0.0),
                                flex_shrink: 0.0,
                                flex_direction: FlexDirection::Column,
                                border: UiRect::left(px(1.0)),
                            }
                            BackgroundColor(PANEL_BG)
                            BorderColor::all(PANEL_BORDER)
                            Name::new("InspectorPane")
                        })
                        .insert((UiInputCapture, Side::Right))
                        .with_children(|inspector| {
                            crate::solve_ui::spawn_import_warning(inspector);
                            crate::result_load_panel::spawn(inspector);
                            inspector.spawn_scene(bsn! {
                                Node {
                                    flex_grow: 1.0,
                                    min_height: px(0.0),
                                }
                            })
                            .with_children(spawn_sidebar_content);
                        });
                });
        });
}

/// Attach only window-corner overlays. Cursor-positioned labels use whole-window coordinates.
pub(crate) fn attach_workspace_overlays(
    mut commands: Commands,
    viewport: Single<Entity, With<WorkspaceViewport>>,
    overlays: Query<
        (Entity, Has<camera::NavigationCubeHitArea>),
        (
            Without<ChildOf>,
            Or<(
                With<camera::NavigationCubeHitArea>,
                With<visualization::ColorbagRoot>,
                With<MeasurementBoxRoot>,
            )>,
        ),
    >,
) {
    for (entity, is_cube) in &overlays {
        let mut overlay = commands.entity(entity);
        overlay.insert(ChildOf(*viewport));
        if is_cube {
            overlay.insert(UiInputCapture);
        }
    }
}

pub(crate) fn update_workspace_viewport(
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    viewport: Single<(&ComputedNode, &UiGlobalTransform), With<WorkspaceViewport>>,
    mut camera: Single<&mut Camera, With<MainViewportCamera>>,
    mut camera_fit: ResMut<crate::project_io::CameraFitRequest>,
) {
    let (node, transform) = viewport.into_inner();
    let window_size = UVec2::new(window.physical_width(), window.physical_height());
    let center = transform.transform_point2(Vec2::ZERO);
    let Some(next) = viewport_from_node(node.size(), center, window_size) else {
        return;
    };
    if camera.viewport.as_ref().is_none_or(|current| {
        current.physical_position != next.physical_position || current.physical_size != next.physical_size
    }) {
        if camera.viewport.is_none() {
            camera_fit.request();
        }
        camera.viewport = Some(next);
    }
}

fn viewport_from_node(size: Vec2, center: Vec2, window_size: UVec2) -> Option<Viewport> {
    let half = size * 0.5;
    let limit = window_size.as_vec2();
    let min = (center - half).round().clamp(Vec2::ZERO, limit).as_uvec2();
    let max = (center + half).round().clamp(Vec2::ZERO, limit).as_uvec2();
    let size = max - min;
    (size.x > 0 && size.y > 0).then_some(Viewport {
        physical_position: min,
        physical_size: size,
        ..default()
    })
}

fn spawn_sidebar_content(panel: &mut ChildSpawnerCommands) {
    let scroll_area = panel
        .spawn_scene(bsn! {
            Node {
                flex_direction: FlexDirection::Column,
                overflow: Overflow::scroll_y(),
                flex_grow: 1.0,
                flex_basis: px(0.0),
                min_width: px(0.0),
                min_height: px(0.0),
            }
            ~{ScrollArea}
            Name::new("PanelScrollArea")
        })
        .insert((ScrollPosition::default(), PanelScrollArea))
        .with_children(|panel| {
            sidebar_page_group(
                panel,
                SidebarPageContent::selection_summary().hide_during_step_preview(),
                "SelectionSummary",
                |panel| section(panel, "SELECTION", spawn_selection_summary),
            );
            sidebar_page_group(
                panel,
                SidebarPageContent::page(SidebarPage::Model),
                "ModelFilePage",
                |panel| {
                    // ── § File ──────────────────────────────────────────────────
                    section(panel, "FILE", |sec| {
                        spawn_model_file_ui(sec);
                    });
                    divider(panel);
                },
            ); // end ModelFilePage

            sidebar_page_group(
                panel,
                SidebarPageContent::part_position().hide_during_step_preview(),
                "PartPositionPage",
                |panel| {
                    // ── § Assembly ──────────────────────────────────────────────
                    section(panel, "PART POSITION", |sec| {
                        spawn_assembly_ui(sec);
                    });
                    divider(panel);
                },
            ); // end PartPositionPage

            sidebar_page_group(
                panel,
                SidebarPageContent::page(SidebarPage::Model).hide_during_step_preview(),
                "ModelSelectionPage",
                |panel| crate::panel_context::Group::Sets.spawn(panel, |panel| {
                    // ── § Selection ─────────────────────────────────────────────
                    section(panel, "SELECTION", |sec| {
                        spawn_model_selection_ui(sec);
                    });
                    divider(panel);
                }),
            ); // end ModelSelectionPage

            sidebar_page_group(
                panel,
                SidebarPageContent::page(SidebarPage::Model).hide_during_step_preview(),
                "ModelSetsPage",
                |panel| {
                    // ── § Sets / Groups ──────────────────────────────────────────
                    section(panel, "SETS", |sec| {
                        spawn_model_sets_ui(sec);
                    });
                    divider(panel);
                },
            ); // end ModelSetsPage

            sidebar_page_group(
                panel,
                SidebarPageContent::page(SidebarPage::Contact),
                "ContactPage",
                |panel| {
                    // ── § Contact definition ─────────────────────────────────────
                    section(panel, "CONTACT DEFINITION", spawn_contact_definition_ui);
                    divider(panel);

                    // ── § Contact detection ──────────────────────────────────────
                    section(panel, "CONTACT DETECTION", spawn_contact_detection_ui);
                    divider(panel);

                    // ── § Contact review ─────────────────────────────────────────
                    section(panel, "CONTACT REVIEW", spawn_contact_review_ui);
                    divider(panel);

                    // ── § MPC / rigid spider ─────────────────────────────────────
                    section(panel, "MPC / RIGID SPIDER", spawn_mpc_ui);
                    divider(panel);
                },
            ); // end ContactPage

            sidebar_page_group(
                panel,
                SidebarPageContent::analysis(),
                "AnalysisPages",
                |panel| {
                    // ── § Analysis Setup (boundary conditions / loads / materials) ──
                    section(panel, "ANALYSIS SETUP", |sec| {
                        // Export row: Open Setup + Export to FrontISTR on the same row
                        spawn_solve_ui(sec);
                        spawn_boundary_load_editor(sec);

                        spawn_materials_ui(sec);

                        sec.spawn_scene(bsn! {
                            Node { flex_direction: FlexDirection::Column }
                        }).insert(SidebarPageContent::page(SidebarPage::Loads))
                          .with_children(|row| crate::panel_context::Group::Existing.spawn(row, |sec| {
                                sec.spawn_scene(bsn! {
                                    Text::new("Boundary conditions & loads:")
                                    TextFont { font_size: FontSize::Px(9.5) }
                                    TextColor(Color::srgba(0.44, 0.60, 0.72, 0.90))
                                    Node {
                                        margin: UiRect::top(px(4.0)),
                                    }
                                });
                                sec.spawn_scene(bsn! {
                                    Node {
                                        flex_direction: FlexDirection::Column,
                                        row_gap: px(3.0),
                                        max_height: px(90.0),
                                        overflow: Overflow::scroll_y(),
                                    }
                                    ~{ScrollArea}
                                    Name::new("BoundaryLoadsListContainer")
                                })
                                .insert((
                                    ScrollPosition::default(),
                                    BoundaryLoadsListContainer,
                                ));

                          }));

                        // ── Solver settings ──────────────────────────────────────
                    });
                },
            ); // end AnalysisPages

            // ── POST-PROCESS group ──────────────────────────────────────────
            sidebar_page_group(
                panel,
                SidebarPageContent::page(SidebarPage::Results),
                "ResultsPage",
                |panel| {
                    // ── § Post-process ───────────────────────────────────────────
                    section(panel, "POST-PROCESS", |sec| {
                        crate::result_open::spawn(sec);
                        crate::result_menu::spawn(sec);
                        crate::result_section_ui::spawn(sec);
                        sec.spawn_scene(bsn! {
                            Node {
                                flex_direction: FlexDirection::Column,
                                row_gap: px(8.0),
                                margin: UiRect::top(px(4.0)),
                            }
                            ~{Visibility::Hidden}
                            Name::new("ResultSliderSection")
                        })
                        .insert(ResultSliderSection)
                        .with_children(|sliders| {
                            spawn_slider(
                                sliders,
                                SliderConfig {
                                    width: 270.0,
                                    min: 0.0,
                                    max: 0.0,
                                    value: 0.0,
                                    label: "Frame",
                                    id: SliderId::ResultStep,
                                },
                            );
                            crate::playback_controls::spawn(sliders);
                            crate::result_seek::spawn_details(sliders);
                            spawn_slider(
                                sliders,
                                SliderConfig {
                                    width: 270.0,
                                    min: 0.5,
                                    max: 10.0,
                                    value: 2.0,
                                    label: "Speed (frames/sec)",
                                    id: SliderId::PlaybackSpeed,
                                },
                            );
                            crate::result_seek::spawn_speed_hint(sliders);
                            sliders
                                .spawn_scene(bsn! {
                                    Node { flex_direction: FlexDirection::Column, }
                                })
                                .insert(crate::result_menu::DeformationScaleSection)
                                .with_children(|scale| {
                                    spawn_slider(
                                        scale,
                                        SliderConfig {
                                            width: 270.0,
                                            min: 0.0,
                                            max: 20.0,
                                            value: 1.0,
                                            label: "Deform scale",
                                            id: SliderId::DeformScale,
                                        },
                                    );
                                });
                        });
                    });
                },
            ); // end ResultsPage
        })
        .id();
    spawn_vertical_scrollbar(panel, scroll_area);
}

// ── Layout helpers ────────────────────────────────────────────────────────────

fn spawn_sidebar_navigation(parent: &mut ChildSpawnerCommands) {
    let navigation = parent
        .spawn_scene(bsn! {
            Node {
                flex_direction: FlexDirection::Column,
                flex_basis: px(0.0),
                flex_grow: 1.0,
                min_width: px(0.0),
                min_height: px(0.0),
                overflow: Overflow::scroll_y(),
                row_gap: px(4.0),
                padding: UiRect::axes(px(8.0), px(7.0)),
            }
            ~{ScrollArea}
            Name::new("SidebarNavigation")
        })
        .with_children(|nav| {
            nav.spawn_scene(bsn! {
                Text::new("WORKFLOW")
                TextColor(TEXT_MUTED)
            })
            .insert(crate::ui_font::heading_font(10.0));
            sidebar_page_button(nav, SidebarPageButton::Page(SidebarPage::Model), "Model");
            sidebar_page_button(nav, SidebarPageButton::Setup, "Setup");
            nav.spawn_scene(bsn! {
                Node {
                    display: Display::None,
                    flex_direction: FlexDirection::Column,
                    flex_shrink: 0.0,
                    row_gap: px(4.0),
                    margin: UiRect::left(px(12.0)),
                }
                Name::new("SetupNavigation")
            })
            .insert(SidebarPageContent::setup())
            .with_children(|row| {
                sidebar_page_button(
                    row,
                    SidebarPageButton::Page(SidebarPage::Materials),
                    "Materials",
                );
                sidebar_page_button(
                    row,
                    SidebarPageButton::Page(SidebarPage::Loads),
                    "BC / Loads",
                );
                sidebar_page_button(
                    row,
                    SidebarPageButton::Page(SidebarPage::Contact),
                    "Contact",
                );
            });
            sidebar_page_button(nav, SidebarPageButton::Page(SidebarPage::Solve), "Solve");
            sidebar_page_button(nav, SidebarPageButton::Page(SidebarPage::Results), "Results");
            crate::workflow::spawn(nav);
            sidebar_page_group(
                nav,
                SidebarPageContent::pre_analysis().hide_during_step_preview(),
                "SetupChecklist",
                crate::setup_checklist::spawn,
            );
        })
        .id();
    spawn_vertical_scrollbar(parent, navigation);
}

/// Persistent render controls shared by every workflow page. View style is
/// a viewport concern, not a Model-page setting, so it stays available while
/// defining contacts, loads, materials, solver settings, or reviewing results.
fn spawn_view_toolbar(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn_scene(bsn! {
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(3.0),
                padding: UiRect::axes(px(10.0), px(4.0)),
            }
            Name::new("ViewToolbar")
        })
        .with_children(|toolbar| {
            toolbar.spawn_scene(bsn! {
                Text::new("VIEW")
                TextFont { font_size: FontSize::Px(9.2) }
                TextColor(TEXT_MUTED)
            });
            toolbar
                .spawn_scene(bsn! {
                    Node {
                        flex_direction: FlexDirection::Row,
                    }
                })
                .with_children(|row| {
                    let count = VisualizationMode::ALL.len();
                    for (index, mode) in VisualizationMode::ALL.iter().enumerate() {
                        let (radius, border) = segment_style(index == 0, index + 1 == count);
                        row.spawn_scene(bsn! {
                            InteractionButton
                            Node {
                                flex_grow: 1.0,
                                height: px(26.0),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                border,
                                border_radius: radius,
                            }
                            BackgroundColor(BUTTON_NORMAL)
                            BorderColor::all(PANEL_BORDER)
                            Name::new(format!("RenderMode_{}", mode.label()))
                            Children [
                                Text::new(mode.label())
                                TextFont { font_size: FontSize::Px(10.5) }
                                TextColor(TEXT_MAIN)
                            ]
                        })
                        .insert(RenderModeButton { mode: *mode });
                    }
                });
            spawn_material_color_controls(toolbar);
            toolbar.spawn_scene(bsn! {
                Text::new("Right drag: orbit | Middle drag: pan\nWheel: zoom | Shift + right/middle drag: snap")
                TextFont { font_size: FontSize::Px(9.5) }
                TextColor(TEXT_MUTED)
            });
        });
}

fn spawn_selection_level_bar(parent: &mut ChildSpawnerCommands) {
    let levels = [
        (SelectionLevel::Node, "Node"),
        (SelectionLevel::Edge, "Edge"),
        (SelectionLevel::Face, "Face"),
        (SelectionLevel::Element, "Element"),
    ];

    parent
        .spawn_scene(bsn! {
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(4.0),
                padding: UiRect::axes(px(10.0), px(4.0)),
            }
            Name::new("SelectionToolbar")
        })
        .insert(SelectionToolbar)
        .with_children(|toolbar| {
            toolbar.spawn_scene(bsn! {
                Text::new("SELECT TARGET — MODEL")
                TextFont { font_size: FontSize::Px(9.2) }
                TextColor(TEXT_MUTED)
            })
            .insert(SelectionContextText);
            toolbar
                .spawn_scene(bsn! {
                    Node {
                        flex_direction: FlexDirection::Row,
                    }
                })
                .with_children(|row| {
                    let count = levels.len();
                    for (index, (level, label)) in levels.into_iter().enumerate() {
                        let (radius, border) = segment_style(index == 0, index == count - 1);
                        row.spawn_scene(bsn! {
                            InteractionButton
                            Node {
                                flex_grow: 1.0,
                                height: px(26.0),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                border,
                                border_radius: radius,
                            }
                            BackgroundColor(BUTTON_NORMAL)
                            BorderColor::all(PANEL_BORDER)
                            Name::new(format!("SelectionLevel_{label}"))
                            Children [
                                Text::new(label)
                                TextFont { font_size: FontSize::Px(10.5) }
                                TextColor(TEXT_MAIN)
                            ]
                        })
                        .insert(SelectionLevelButton { level });
                    }
                });

            toolbar
                .spawn_scene(bsn! {
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: px(4.0),
                        width: percent(100.0),
                    }
                    ~{Visibility::Visible}
                    Name::new("SurfaceSelectionControls")
                })
                .insert(SurfaceSelectionControls)
                .with_children(|surface| {
                    surface.spawn_scene(bsn! {
                        Text::new("SURFACE GROWTH — FACE / ELEMENT")
                        TextFont { font_size: FontSize::Px(9.2) }
                        TextColor(TEXT_MUTED)
                    });
                    surface
                        .spawn_scene(bsn! {
                            Node {
                                flex_direction: FlexDirection::Row,
                                column_gap: px(4.0),
                                width: percent(100.0),
                            }
                        })
                        .with_children(|row| {
                            for mode in [
                                SurfaceSelectionMode::Single,
                                SurfaceSelectionMode::Coplanar,
                                SurfaceSelectionMode::Smooth,
                            ] {
                                row.spawn_scene(bsn! {
                                    InteractionButton
                                    Node {
                                        flex_grow: 1.0,
                                        padding: UiRect::axes(px(6.0), px(4.0)),
                                        border: UiRect::all(px(1.0)),
                                        border_radius: BorderRadius::all(px(5.0)),
                                        justify_content: JustifyContent::Center,
                                        align_items: AlignItems::Center,
                                    }
                                    BackgroundColor(BUTTON_NORMAL)
                                    BorderColor::all(PANEL_BORDER)
                                    Name::new(format!("SurfaceSelection_{}", mode.label()))
                                    Children [
                                        Text::new(mode.label())
                                        TextFont { font_size: FontSize::Px(10.5) }
                                        TextColor(TEXT_MAIN)
                                    ]
                                })
                                .insert(SurfaceSelectionModeButton { mode });
                            }
                        });
                    surface
                        .spawn_scene(bsn! {
                            Node {
                                flex_direction: FlexDirection::Column,
                                display: Display::None,
                            }
                        })
                        .insert(SurfaceAngleControls)
                        .with_children(|controls| {
                            spawn_slider(
                                controls,
                                SliderConfig {
                                    width: 272.0,
                                    min: 0.0,
                                    max: 90.0,
                                    value: DEFAULT_SMOOTH_ANGLE_DEG,
                                    label: "Smooth angle threshold (deg)",
                                    id: SliderId::SurfaceAngle,
                                },
                            );
                        });
                    surface.spawn_scene(bsn! {
                        Text::new(
                                                    "Element keeps volume targets; growth follows the visible surface",
                                                )
                        TextFont { font_size: FontSize::Px(9.4) }
                        TextColor(Color::srgba(0.45, 0.54, 0.60, 0.80))
                    })
                    .insert(SurfaceSelectionHint);
                });

            toolbar.spawn_scene(bsn! {
                Text::new("Node / Edge use Single; double/triple click expands connectivity")
                TextFont { font_size: FontSize::Px(9.4) }
                TextColor(Color::srgba(0.58, 0.70, 0.76, 0.88))
                Node {
                    display: Display::None,
                }
            })
            .insert(SurfaceSelectionUnavailableHint);

            toolbar.spawn_scene(bsn! {
                Text::new("Action: REPLACE — click or drag starts a new selection")
                TextFont { font_size: FontSize::Px(10.2) }
                TextColor(Color::srgba(0.50, 0.78, 0.95, 0.95))
            })
            .insert(SelectionOperationHint);
        });
}

fn sidebar_page_button(
    parent: &mut ChildSpawnerCommands,
    target: SidebarPageButton,
    label: &'static str,
) {
    use crate::ui_font::ButtonIcon;
    use SidebarPageButton::Page;
    let icon = match target {
        Page(SidebarPage::Model) => ButtonIcon::Cube,
        Page(SidebarPage::Contact) => ButtonIcon::Link,
        Page(SidebarPage::Loads) => ButtonIcon::Anchor,
        Page(SidebarPage::Materials) => ButtonIcon::Flask,
        Page(SidebarPage::Results) => ButtonIcon::Chart,
        Page(SidebarPage::Solve) => ButtonIcon::Run,
        SidebarPageButton::Setup => ButtonIcon::Gears,
    };
    parent
        .spawn_scene(bsn! {
            InteractionButton
            Node {
                height: px(32.0),
                flex_shrink: 0.0,
                justify_content: JustifyContent::FlexStart,
                align_items: AlignItems::Center,
                padding: UiRect::horizontal(px(6.0)),
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(px(4.0)),
            }
            BackgroundColor(BUTTON_NORMAL)
            BorderColor::all(PANEL_BORDER)
            Name::new(format!("SidebarPage_{label}"))
        })
        .insert(target)
        .with_children(|button| {
            crate::ui_font::button_label(button, icon, label, 10.5, TEXT_MAIN);
        });
}

fn sidebar_page_group(
    parent: &mut ChildSpawnerCommands,
    pages: SidebarPageContent,
    name: &'static str,
    children_fn: impl FnOnce(&mut ChildSpawnerCommands),
) {
    parent
        .spawn_scene(bsn! {
            Node {
                flex_direction: FlexDirection::Column,
                // The inspector must scroll full-height page contents.
                flex_shrink: 0.0,
                display: sidebar_page_display(pages, SidebarPage::Model),
            }
            Name::new(name)
        })
        .insert(pages)
        .with_children(children_fn);
}

fn sidebar_page_display(pages: SidebarPageContent, page: SidebarPage) -> Display {
    if pages.contains(page) {
        Display::Flex
    } else {
        Display::None
    }
}

fn divider(parent: &mut ChildSpawnerCommands) {
    parent.spawn_scene(bsn! {
        Node {
            width: Val::Percent(100.0),
            height: px(1.0),
        }
        BackgroundColor(Color::srgba(0.28, 0.34, 0.38, 0.60))
    });
}

fn section(
    parent: &mut ChildSpawnerCommands,
    title: &'static str,
    children_fn: impl FnOnce(&mut ChildSpawnerCommands),
) {
    parent
        .spawn_scene(bsn! {
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(7.0),
                padding: UiRect::axes(px(12.0), px(10.0)),
            }
            Name::new(format!("Section_{title}"))
        })
        .with_children(|sec| {
            sec.spawn_scene(bsn! {
                Text::new(title)
                TextColor(Color::srgba(0.44, 0.60, 0.72, 0.90))
            })
            .insert(crate::ui_font::heading_font(9.5));
            children_fn(sec);
        });
}

fn segment_style(is_first: bool, is_last: bool) -> (BorderRadius, UiRect) {
    let r = 5.0f32;
    let border = UiRect {
        top: px(1.0),
        bottom: px(1.0),
        left: if is_first { px(1.0) } else { px(0.0) },
        right: px(1.0),
    };
    let (tl, bl) = if is_first { (r, r) } else { (0.0, 0.0) };
    let (tr, br) = if is_last { (r, r) } else { (0.0, 0.0) };
    (BorderRadius::new(px(tl), px(tr), px(br), px(bl)), border)
}

/// Handles sidebar page selection, paints the active page button, and resets
/// the content scroll position whenever the task changes.
pub(crate) fn sidebar_page_button_system(
    face_editor: Res<crate::face_editor::FaceEditorRequest>,
    mut page: ResMut<SidebarPage>,
    mut tool: ResMut<ViewportTool>,
    mut measurement: ResMut<MeasurementBoxState>,
    mut last_setup_page: Local<Option<SidebarPage>>,
    mut panes: Option<ResMut<crate::workspace_panes::PaneState>>,
    mut buttons: Query<
        (
            Ref<ButtonInteraction>,
            &mut BackgroundColor,
            &mut BorderColor,
            &SidebarPageButton,
            Has<crate::setup_checklist::ChecklistItem>,
            Has<crate::workflow::SetupAdvice>,
        ),
        With<SidebarPageButton>,
    >,
    mut scroll_areas: Query<&mut ScrollPosition, With<PanelScrollArea>>,
) {
    let setup_pages = SidebarPageContent::setup();
    let page_button = buttons.iter().find_map(|(interaction, _, _, button, _, link)| {
        if *interaction != ButtonInteraction::Pressed || !interaction.is_changed() {
            return None;
        }
        if link && let Some(panes) = panes.as_deref_mut() {
            panes.folded[crate::workspace_panes::Side::Right as usize] = false;
        }
        Some(match *button {
            SidebarPageButton::Page(target) => target,
            SidebarPageButton::Setup => last_setup_page.unwrap_or(SidebarPage::Materials),
        })
    });
    let requested_page = face_editor.0.map(crate::face_editor::FaceEditor::page);
    if let Some(next_page) = requested_page.or(page_button) {
        if *page != next_page || requested_page.is_some() {
            measurement.clear();
        }
        page.set_if_neq(next_page);
        if setup_pages.contains(next_page) {
            *last_setup_page = Some(next_page);
        }
        if requested_page.is_some() || !page_supports_tool(next_page, *tool) {
            tool.set_if_neq(ViewportTool::Selection);
        }
        for mut scroll in &mut scroll_areas {
            scroll.0.y = 0.0;
        }
    }

    for (interaction, mut background, mut border, button, checklist_link, guidance) in &mut buttons {
        let active = !checklist_link && !guidance
            && match *button {
                SidebarPageButton::Page(target) => target == *page,
                SidebarPageButton::Setup => setup_pages.contains(*page),
            };

        let color = match (*interaction, active) {
            (ButtonInteraction::Pressed, _) => BUTTON_PRESSED,
            (ButtonInteraction::Hovered, true) => BUTTON_ACTIVE,
            (ButtonInteraction::Hovered, false) => BUTTON_HOVERED,
            (ButtonInteraction::None, true) => BUTTON_ACTIVE,
            (ButtonInteraction::None, false) => BUTTON_NORMAL,
        };

        background.set_if_neq(BackgroundColor(color));
        let outline = if active { ACTIVE_BORDER } else { PANEL_BORDER };
        border.set_if_neq(BorderColor::all(outline));
    }
}

fn page_supports_part_position(page: SidebarPage) -> bool {
    matches!(page, SidebarPage::Model | SidebarPage::Contact)
}

fn page_supports_tool(page: SidebarPage, tool: ViewportTool) -> bool {
    match tool {
        ViewportTool::Selection => true,
        ViewportTool::Assembly => page_supports_part_position(page),
        ViewportTool::LoadDirection => page == SidebarPage::Loads,
        ViewportTool::MaterialAssignment => page == SidebarPage::Materials,
    }
}

/// Shows only content associated with the current sidebar task. Inactive
/// content uses `display: none` rather than [`Visibility::Hidden`]: hidden UI
/// nodes still participate in layout and would otherwise push the active
/// page below a large blank area. Nested masks are supported: the analysis
/// shell is displayed for Loads, Materials, and Solve while its children
/// select one of those pages.
pub(crate) fn update_sidebar_page_visibility(
    page: Res<SidebarPage>,
    step: Res<StepImport>,
    mut was_preview: Local<bool>,
    mut content: Query<(&SidebarPageContent, &mut Node)>,
) {
    let preview = *page == SidebarPage::Model && step.is_active();
    if !page.is_changed() && *was_preview == preview {
        return;
    }
    *was_preview = preview;
    for (pages, mut node) in &mut content {
        let hidden = preview && pages.0 & SidebarPageContent::HIDE_DURING_STEP_PREVIEW != 0;
        node.display = if hidden { Display::None } else { sidebar_page_display(*pages, *page) };
    }
}

/// Adds a narrow scrollbar along the right edge of a scroll area's parent.
pub(crate) fn spawn_vertical_scrollbar(parent: &mut ChildSpawnerCommands, target: Entity) {
    parent
        .spawn_scene(bsn! {
            Node {
                width: px(7.0),
                flex_shrink: 0.0,
            }
            BackgroundColor(Color::srgb(0.10, 0.14, 0.17))
        })
        .insert(Scrollbar {
            orientation: ControlOrientation::Vertical,
            target,
            min_thumb_length: 16.0,
        })
        .with_child((
            ScrollbarThumb {
                border_radius: BorderRadius::all(px(3.0)),
                ..default()
            },
            BackgroundColor(Color::srgb(0.31, 0.48, 0.56)),
        ));
}

pub(crate) fn update_ui_pointer_state(
    mut state: ResMut<UiPointerState>,
    panes: Res<workspace_panes::PaneState>,
    page: Res<SidebarPage>,
    step: Res<StepImport>,
    windows: Query<&Window>,
    capture_regions: Query<
        (&ComputedNode, &UiGlobalTransform, &InheritedVisibility),
        With<UiInputCapture>,
    >,
    interactions: Query<&ButtonInteraction, With<InteractionButton>>,
) {
    let over_capture_region = windows
        .single()
        .ok()
        .and_then(Window::cursor_position)
        .is_some_and(|cursor| {
            capture_regions.iter().any(|(node, transform, visibility)| {
                if !visibility.get() {
                    return false;
                }
                let scale = node.inverse_scale_factor;
                let size = node.size() * scale;
                let origin = transform.transform_point2(Vec2::ZERO) * scale - size * 0.5;

                cursor.x >= origin.x
                    && cursor.x <= origin.x + size.x
                    && cursor.y >= origin.y
                    && cursor.y <= origin.y + size.y
            })
        });

    let over_interactive_widget = interactions
        .iter()
        .any(|interaction| *interaction != ButtonInteraction::None);

    state.over_ui = panes.capturing || over_capture_region || over_interactive_widget;
    state.mesh_preview = *page == SidebarPage::Model && step.is_active();
}

pub(crate) fn render_mode_button_system(
    mut settings: ResMut<VisualizationSettings>,
    mut buttons: Query<
        (
            &ButtonInteraction,
            &RenderModeButton,
            &mut BackgroundColor,
            &mut BorderColor,
            &mut InteractionButton,
        ),
        Without<SelectionLevelButton>,
    >,
) {
    for (interaction, button, mut background, mut border, mut bevy_button) in &mut buttons {
        if *interaction == ButtonInteraction::Pressed && settings.mode != button.mode {
            settings.mode = button.mode;
        }

        let active = settings.mode == button.mode;
        let color = match (*interaction, active) {
            (ButtonInteraction::Pressed, _) => BUTTON_PRESSED,
            (ButtonInteraction::Hovered, true) => BUTTON_ACTIVE,
            (ButtonInteraction::Hovered, false) => BUTTON_HOVERED,
            (ButtonInteraction::None, true) => BUTTON_ACTIVE,
            (ButtonInteraction::None, false) => BUTTON_NORMAL,
        };

        *background = BackgroundColor(color);
        *border = if active {
            BorderColor::all(ACTIVE_BORDER)
        } else {
            BorderColor::all(PANEL_BORDER)
        };

        bevy_button.set_changed();
    }
}

/// Rebuilds the BC/load list whenever [`fem_core::AnalysisSetup`] changes.
pub(crate) fn delete_setup_entry_button_system(
    mut setup: ResMut<fem_core::AnalysisSetup>,
    mut buttons: Query<
        (Ref<ButtonInteraction>, &mut BackgroundColor, &DeleteSetupEntry),
        With<DeleteSetupEntry>,
    >,
) {
    for (interaction, mut bg, entry) in &mut buttons {
        if *interaction == ButtonInteraction::Pressed && interaction.is_changed() {
            match *entry {
                DeleteSetupEntry::BoundaryCondition(i) => setup.remove_boundary_condition(i),
                DeleteSetupEntry::LoadGroup(i) => setup.remove_load_group(i),
                DeleteSetupEntry::DistributedLoad(i) => setup.remove_distributed_load(i),
                DeleteSetupEntry::Material(i) => setup.remove_material(i),
                DeleteSetupEntry::Section(i) => setup.remove_section(i),
            }
        }

        *bg = BackgroundColor(match *interaction {
            ButtonInteraction::Pressed | ButtonInteraction::Hovered => Color::srgba(0.75, 0.22, 0.22, 0.95),
            ButtonInteraction::None => Color::srgba(0.55, 0.18, 0.18, 0.85),
        });
    }
}

// ── undo / redo ───────────────────────────────────────────────────────────────

/// Watches for Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z and applies undo/redo.
pub(crate) fn undo_redo_system(
    keys: Res<ButtonInput<KeyCode>>,
    mut events: Option<MessageReader<bevy::input::keyboard::KeyboardInput>>,
    mut modifiers: Local<[bool; 4]>,
    keyboard_state: Res<fem_core::UiKeyboardState>,
    mut setup: ResMut<fem_core::AnalysisSetup>,
    mut stack: ResMut<UndoStack>,
    mut in_progress: ResMut<UndoInProgress>,
) {
    use KeyCode::{ControlLeft, ControlRight, KeyY, KeyZ, ShiftLeft, ShiftRight};
    // Ctrl and Shift can already be released by the end of the frame.
    // Sample them at the actual Z/Y press, even for a single-frame chord.
    let modifier_keys = [ControlLeft, ControlRight, ShiftLeft, ShiftRight];
    let mut chord = None;
    if let Some(events) = events.as_mut() {
        for event in events.read() {
            if let Some(i) = modifier_keys.iter().position(|key| *key == event.key_code) {
                modifiers[i] = event.state.is_pressed();
            } else if matches!(event.key_code, KeyZ | KeyY)
                && event.state.is_pressed()
                && !event.repeat
            {
                chord = Some((event.key_code, *modifiers));
            }
        }
    }
    // Resync after focus changes and allow ButtonInput-only sources.
    *modifiers = modifier_keys.map(|key| keys.pressed(key));
    if keyboard_state.text_editing {
        return;
    }
    let Some((key, [left_ctrl, right_ctrl, left_shift, right_shift])) = chord.or_else(|| {
        [KeyZ, KeyY]
            .into_iter()
            .find(|key| keys.just_pressed(*key))
            .map(|key| (key, *modifiers))
    }) else {
        return;
    };
    if !left_ctrl && !right_ctrl || !keys.just_pressed(key) {
        return;
    }

    let UndoStack {
        undo,
        redo,
        previous,
        ..
    } = &mut *stack;
    let Some(baseline) = previous else {
        return;
    };
    let (from, to) = if key == KeyZ && !left_shift && !right_shift {
        (undo, redo)
    } else {
        (redo, undo)
    };
    if let Some(mut delta) = from.pop() {
        delta.flip(&mut setup, baseline);
        to.push(delta);
        in_progress.0 = Some(setup.last_changed());
    }
}

/// Group edits in the same update into one reversible operation.
pub(crate) fn push_undo_before_setup_change(
    model: Option<Res<fem_core::FemModel>>,
    setup: Res<fem_core::AnalysisSetup>,
    mut stack: ResMut<UndoStack>,
    mut in_progress: ResMut<UndoInProgress>,
) {
    if !setup.is_changed() && stack.previous.is_some() {
        return;
    }
    let replay = in_progress.0.take();
    if let Some(previous) = stack.previous.as_mut() {
        if replay != Some(setup.last_changed()) {
            let delta = SetupDelta::capture(previous, &setup);
            stack.push(delta);
        }
    } else {
        stack.previous = Some((*setup).clone());
        stack.saved_model = model.map(|m| m.last_changed());
    }
}

#[cfg(test)]
#[path = "layout_tests.rs"]
mod sidebar_page_tests;

#[cfg(test)]
#[path = "undo_tests.rs"]
mod undo_tests;
