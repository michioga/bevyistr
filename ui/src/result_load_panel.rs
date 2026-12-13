//! Fixed progress and cancellation controls shared by Solve and Open Results.
use crate::{
    ButtonInteraction, InteractionButton, layout::ChildSceneExt, result_open::ResultOpenState,
    result_requests::ResultRequestId, solve_results_ui::SolveResultsState,
    ui_font::button_text_scene,
};
use bevy::prelude::*;
use hecmw::result_series::FrameProgress;

#[derive(Component, FromTemplate)]
pub(crate) struct ResultLoadPanel;
#[derive(Component, FromTemplate)]
pub(crate) struct ResultLoadText;
#[derive(Component, Default, Clone)]
pub(crate) struct CancelResultLoad(Option<ResultRequestId>);

pub(crate) fn spawn(parent: &mut ChildSpawnerCommands) {
    parent.spawn_scene(bsn! {
        ResultLoadPanel
        Node {
            display: Display::None,
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Column,
            padding: UiRect::axes(px(12.0), px(8.0)),
            row_gap: px(6.0),
        }
        BackgroundColor(Color::srgb(0.07, 0.13, 0.16))
        Children [
            ResultLoadText
            Text::new("")
            TextFont { font_size: FontSize::Px(11.0) }
            TextColor(Color::srgb(0.80, 0.92, 0.97))
            --
            InteractionButton
            ~{CancelResultLoad::default()}
            Node {
                height: px(26.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(px(4.0)),
            }
            BackgroundColor(Color::srgb(0.10, 0.12, 0.14))
            BorderColor::all(Color::srgb(0.34, 0.40, 0.44))
            Children [
                @button_text_scene("Cancel Result Load", 11.0, Color::WHITE)
            ]
        ]
    });
}

fn progress_label(analysis: bool, progress: Option<FrameProgress>) -> String {
    let source = if analysis {
        "Analysis results"
    } else {
        "External results"
    };
    let Some(FrameProgress {
        completed,
        total,
        reading_step,
    }) = progress
    else {
        return format!("{source}\nPreparing files...");
    };
    let phase = match reading_step {
        Some(step) => format!("Reading step {step}"),
        None if analysis => "Checking result files...".into(),
        None => "Finalizing results...".into(),
    };
    let percent = completed.saturating_mul(100) / total;
    format!("{source}: {completed} / {total} frames ({percent}%)\n{phase}")
}

#[test]
fn progress_distinguishes_frame_count_from_step_number_and_final_check() {
    let mut frame = FrameProgress {
        completed: 1,
        total: 2,
        reading_step: Some(10),
    };
    let reading = progress_label(true, Some(frame));
    assert!(reading.contains("1 / 2 frames (50%)"));
    assert!(reading.contains("Reading step 10"));
    frame.completed = 2;
    frame.reading_step = None;
    let checking = progress_label(true, Some(frame));
    assert!(checking.contains("2 / 2 frames (100%)"));
    assert!(checking.contains("Checking result files"));
}

/// A click belongs to the request shown on the preceding frame. It must
/// never cancel a newer request, even if its worker has already replied.
pub(crate) fn cancel(
    buttons: Query<(&CancelResultLoad, &ButtonInteraction), Changed<ButtonInteraction>>,
    mut analysis: ResMut<SolveResultsState>,
    mut external: ResMut<ResultOpenState>,
) {
    for (button, interaction) in &buttons {
        if *interaction == ButtonInteraction::Pressed {
            if let Some(request) = button.0 {
                analysis.cancel_load(request);
                external.cancel_load(request);
            }
        }
    }
}

pub(crate) fn sync(
    analysis: Res<SolveResultsState>,
    external: Res<ResultOpenState>,
    mut panels: Query<&mut Node, With<ResultLoadPanel>>,
    mut labels: Query<&mut Text, With<ResultLoadText>>,
    mut buttons: Query<(
        &mut CancelResultLoad,
        &ButtonInteraction,
        &mut BackgroundColor,
    )>,
) {
    // Both polls have already discarded superseded tasks.
    let run = analysis.pending_load();
    let active = run.or_else(|| external.pending_load());
    let display = if active.is_some() {
        Display::Flex
    } else {
        Display::None
    };
    for mut node in &mut panels {
        if node.display != display {
            node.display = display;
        }
    }
    let request = active.map(|(id, _)| id);
    for (mut button, interaction, mut background) in &mut buttons {
        if button.0 != request {
            button.0 = request;
        }
        background.set_if_neq(BackgroundColor(
            if *interaction == ButtonInteraction::Hovered {
                Color::srgb(0.18, 0.26, 0.30)
            } else {
                Color::srgb(0.10, 0.12, 0.14)
            },
        ));
    }
    if let Some((_, progress)) = active {
        let frame = progress.current();
        for mut text in &mut labels {
            text.set_if_neq(Text::new(progress_label(run.is_some(), frame)));
        }
    }
}
