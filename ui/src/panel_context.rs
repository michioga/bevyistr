//! Contextual right-pane groups. Visibility never changes the analysis input.
use crate::{
    bc_loads_ui::ActiveLoadEditor,
    layout::ChildSceneExt,
    measurement::{MeasurementBoxState, MeasurementTarget},
    slider::SliderId,
};
use bevy::{input_focus::InputFocus, prelude::*};
use fem_core::{AnalysisSetup, AnalysisType, FemEntityId, SelectionFilter, SelectionLevel};
use selection::SelectionState;

#[derive(Component, Clone, Copy, Debug)]
pub(crate) enum Group {
    Mechanical,
    Constraints,
    Nodal,
    Distributed,
    Draft,
    Existing,
    Heat,
    Frequency,
    Unsupported,
    NodeSet,
    ElementSet,
    Sets,
}

impl Group {
    pub(crate) fn spawn(
        self,
        parent: &mut ChildSpawnerCommands,
        contents: impl FnOnce(&mut ChildSpawnerCommands),
    ) {
        parent
            .spawn_scene(bsn! {
                Node { flex_direction: FlexDirection::Column, row_gap: px(5.) }
                Name::new(format!("Context{self:?}"))
            })
            .insert(self)
            .with_children(contents);
    }
}

pub(crate) fn mechanical_loads(kind: AnalysisType) -> bool {
    matches!(
        kind,
        AnalysisType::Static | AnalysisType::NlStatic | AnalysisType::Dynamic
    )
}

#[derive(Default)]
struct Targets {
    nodes: bool,
    faces: bool,
    elements: bool,
    selected: bool,
}

impl Targets {
    fn from_selection(selection: &SelectionState, filter: SelectionLevel) -> Self {
        let mut t = Self::default();
        for target in &selection.targets {
            match target.entity {
                FemEntityId::Node(_) => t.nodes = true,
                FemEntityId::Face(_) => t.faces = true,
                FemEntityId::Element(_) => t.elements = true,
                FemEntityId::Edge(_) => {}
            }
        }
        t.selected = !selection.targets.is_empty();
        // With no selection, allow drafting for the active picking mode.
        if !t.selected {
            t.nodes = filter == SelectionLevel::Node;
            t.faces = filter == SelectionLevel::Face;
            t.elements = filter == SelectionLevel::Element;
        }
        t
    }

    fn visible(&self, group: Group, setup: &AnalysisSetup) -> bool {
        let kind = setup.solver.analysis_type;
        let constraints =
            kind != AnalysisType::Heat && (self.nodes || (self.faces && !self.elements));
        let nodal = mechanical_loads(kind) && self.nodes;
        let distributed = mechanical_loads(kind) && (self.faces || self.elements);
        match group {
            Group::Mechanical => kind != AnalysisType::Heat || self.visible(Group::Existing, setup),
            Group::Constraints => constraints,
            Group::Nodal => nodal,
            Group::Distributed => distributed,
            Group::Draft => constraints || nodal || distributed,
            Group::Existing => {
                !setup.boundary_conditions.is_empty()
                    || !setup.nodal_loads.is_empty()
                    || !setup.distributed_loads.is_empty()
            }
            Group::Heat => kind == AnalysisType::Heat,
            Group::Frequency => kind == AnalysisType::Frequency,
            Group::Unsupported => !constraints && !distributed && kind != AnalysisType::Heat,
            Group::NodeSet => self.selected && self.nodes,
            Group::ElementSet => self.selected && self.elements,
            Group::Sets => self.selected && (self.nodes || self.elements),
        }
    }
}

pub(crate) fn update(
    setup: Res<AnalysisSetup>,
    selection: Res<SelectionState>,
    filter: Res<SelectionFilter>,
    mut groups: Query<(Entity, &Group, &mut Node)>,
    parents: Query<&ChildOf>,
    mut focus: ResMut<InputFocus>,
    mut active: ResMut<ActiveLoadEditor>,
    mut measurement: ResMut<MeasurementBoxState>,
) {
    if !selection.is_changed()
        && !filter.is_changed()
        && !setup.is_changed()
        && !active.is_changed()
        && !groups.iter_mut().any(|(_, _, node)| node.is_added())
    {
        return;
    }
    let targets = Targets::from_selection(&selection, filter.level);
    for (entity, group, mut node) in &mut groups {
        let display = if targets.visible(*group, &setup) {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
            if display == Display::None
                && focus
                    .get()
                    .is_some_and(|e| e == entity || parents.iter_ancestors(e).any(|p| p == entity))
            {
                focus.clear();
            }
        }
    }
    let hidden = match *active {
        ActiveLoadEditor::Nodal => !targets.visible(Group::Nodal, &setup),
        ActiveLoadEditor::Distributed => !targets.visible(Group::Distributed, &setup),
        ActiveLoadEditor::None => false,
    };
    if hidden {
        *active = ActiveLoadEditor::None;
        if matches!(
            measurement.target,
            Some(MeasurementTarget::SliderValue {
                slider_id: SliderId::LoadMagnitude | SliderId::DloadMagnitude,
                ..
            })
        ) {
            measurement.clear();
        }
    }
}
