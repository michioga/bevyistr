//! Confirm destructive transitions only after a replacement has loaded successfully.
use crate::layout::UndoStack;
use bevy::{
    prelude::*,
    window::{ClosingWindow, PrimaryWindow, WindowCloseRequested},
};
use fem_core::{AnalysisSetup, FemModel};

#[derive(Resource)]
pub(crate) struct DiscardPrompt(pub fn(&str) -> bool);

impl Default for DiscardPrompt {
    fn default() -> Self {
        Self(|action| {
            let discard = format!("Discard and {action}");
            let answer = rfd::MessageDialog::new()
                .set_title("Unsaved changes")
                .set_description("The model or analysis settings have changed. Discard changes? Cancel to keep editing and use Solve > Export to save the project.")
                .set_level(rfd::MessageLevel::Warning)
                .set_buttons(rfd::MessageButtons::OkCancelCustom(discard.clone(), "Keep editing".into()))
                .show();
            answer == rfd::MessageDialogResult::Ok
                || answer == rfd::MessageDialogResult::Custom(discard)
        })
    }
}

pub(crate) fn guard_close(
    requests: Option<ResMut<Messages<WindowCloseRequested>>>,
    primary: Query<Entity, (With<PrimaryWindow>, Without<ClosingWindow>)>,
    stack: Res<UndoStack>,
    model: Option<Res<FemModel>>,
    setup: Res<AnalysisSetup>,
    prompt: Res<DiscardPrompt>,
) {
    let (Some(mut requests), Some(model)) = (requests, model) else {
        return;
    };
    if requests.is_empty() {
        return;
    }
    let Ok(window) = primary.single() else { return };
    if requests
        .get_cursor()
        .read(&requests)
        .any(|r| r.window == window)
        && stack.dirty(model.last_changed(), &setup)
        && !(prompt.0)("Close")
    {
        let others: Vec<_> = requests.drain().filter(|r| r.window != window).collect();
        requests.write_batch(others);
    }
}
