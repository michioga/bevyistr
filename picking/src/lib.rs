mod hover;

use bevy::prelude::*;
use interaction::InteractionSystems;

use hover::hover_system;
pub use hover::{RenderedLinePicker, pick_mesh_boundary_face, pick_part, pick_rendered_part};

pub struct PickingPlugin;

impl Plugin for PickingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<fem_core::SelectionFilter>();
        app.init_resource::<fem_core::UiPointerState>();
        app.init_resource::<fem_core::ViewportTool>();

        app.add_systems(Update, hover_system.in_set(InteractionSystems::Picking));
    }
}
