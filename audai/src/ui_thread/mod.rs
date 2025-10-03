use std::sync::atomic::Ordering;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use nih_plug::prelude::*;
use nih_plug_webview::*;
use parking_lot::Mutex;
use rust_dsp::FreqValue;
use serde::Deserialize;
use serde_json::json;

use crate::AudaiParams;
use crate::bg_thread::chain::FilterChain;

#[derive(Deserialize)]
#[serde(tag = "type")]
enum Action {
    Init,
    SetSize { width: u32, height: u32 },
    SetBypass { bypassed: bool },
    SetPause { paused: bool },
}

#[derive(Clone)]
pub(crate) struct Data {
    pub(crate) ui_receiver: Arc<Mutex<Option<mpsc::Receiver<UiCmd>>>>,
    pub(crate) diff: Arc<AtomicF32>,
}

#[allow(clippy::enum_variant_names)]
pub(crate) enum UiCmd {
    NewStf { data: Vec<FreqValue> },
    NewBestChain { chain: FilterChain, score: f32, diff: Vec<FreqValue> },
    NewDiff { data: f32 },
}

pub(crate) fn create_editor(editor_data: Data, params: Arc<AudaiParams>) -> Box<dyn Editor> {
    let editor = WebViewEditor::new(HTMLSource::String(include_str!("../gui.html")), (800, 600))
        .with_background_color((150, 150, 150, 255))
        .with_developer_mode(true)
        .with_keyboard_handler(move |event| {
            println!("keyboard event: {event:#?}");
            event.key == Key::Escape
        })
        .with_mouse_handler(mouse_handler)
        .with_event_loop(move |ctx, setter, window| {
            while let Ok(value) = ctx.next_event() {
                if let Ok(action) = serde_json::from_value(value) {
                    match action {
                        Action::SetSize { width, height } => {
                            ctx.resize(window, width, height);
                        }
                        Action::Init => {
                            ctx.send_json(json!({
                                "type": "set_size",
                                "width": ctx.width.load(Ordering::Relaxed),
                                "height": ctx.height.load(Ordering::Relaxed)
                            }));
                            ctx.send_json(json!({
                                "type": "bypass_state",
                                "bypassed": params.bypass.value()
                            }));
                            ctx.send_json(json!({
                                "type": "pause_state",
                                "paused": params.paused.value()
                            }));
                        }
                        Action::SetBypass { bypassed } => {
                            setter.set_parameter(&params.bypass, bypassed);
                            ctx.send_json(json!({
                                "type": "bypass_state",
                                "bypassed": bypassed
                            }));
                        }
                        Action::SetPause { paused } => {
                            setter.set_parameter(&params.paused, paused);
                            ctx.send_json(json!({
                                "type": "pause_state",
                                "paused": paused
                            }));
                        }
                    }
                } else {
                    panic!("Invalid action received from web UI.")
                }
            }

            if let Some(mut lock) = editor_data.ui_receiver.try_lock_for(Duration::from_millis(50))
                && let Some(ref mut receiver) = *lock
            {
                let mut new_stf = None;
                let mut new_diff = None;
                let mut new_best_chain = None;
                while let Ok(ui_cmd) = receiver.try_recv() {
                    match ui_cmd {
                        UiCmd::NewStf { data } => new_stf = Some(data),
                        UiCmd::NewDiff { data } => new_diff = Some(data),
                        UiCmd::NewBestChain { chain, score, diff } => {
                            new_best_chain = Some((chain, score, diff));
                        }
                    }
                }

                if let Some(stf) = new_stf {
                    let stf_points: Vec<(f32, f32)> =
                        stf.iter().map(|fv| (fv.freq, fv.value)).collect();

                    ctx.send_json(json!({
                        "type": "stf_data",
                        "points": stf_points
                    }));
                }

                if let Some((chain, score, diff)) = new_best_chain {
                    // Get transfer function for visualization (20Hz to 20kHz, 48 points per octave)
                    let transfer_fn = chain.get_transfer_function(20, 20000, 48);
                    let chain_points: Vec<(f32, f32)> =
                        transfer_fn.iter().map(|fv| (fv.freq, fv.value)).collect();

                    // Convert diff data to points
                    let diff_points: Vec<(f32, f32)> =
                        diff.iter().map(|fv| (fv.freq, fv.value)).collect();

                    // Extract filter details for the info panel
                    let filter_details: Vec<_> = chain
                        .filters
                        .iter()
                        .map(|filter| {
                            json!({
                                "freq": filter.freq,
                                "gain": filter.gain,
                                "q": filter.q,
                                "type": format!("{:?}", filter.filter_type)
                            })
                        })
                        .collect();

                    ctx.send_json(json!({
                        "type": "best_chain",
                        "points": chain_points,
                        "diff": diff_points,
                        "score": score,
                        "filters": filter_details
                    }));
                }

                if let Some(data) = new_diff {
                    editor_data.diff.store(data, Ordering::Relaxed);
                }
            }
        });

    Box::new(editor)
}

fn mouse_handler(event: MouseEvent) -> EventStatus {
    match event {
        MouseEvent::DragEntered { .. } => {
            println!("drag entered");
            EventStatus::AcceptDrop(DropEffect::Copy)
        }
        MouseEvent::DragMoved { .. } => {
            println!("drag moved");
            EventStatus::AcceptDrop(DropEffect::Copy)
        }
        MouseEvent::DragLeft => {
            println!("drag left");
            EventStatus::Ignored
        }
        MouseEvent::DragDropped { data, .. } => {
            if let DropData::Files(files) = data {
                println!("drag dropped: {files:?}");
            }
            EventStatus::AcceptDrop(DropEffect::Copy)
        }
        _ => EventStatus::Ignored,
    }
}
