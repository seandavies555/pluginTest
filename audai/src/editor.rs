use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use nih_plug::prelude::*;
use nih_plug_webview::*;
use rust_dsp::FreqValue;
use serde::Deserialize;
use serde_json::json;

use crate::AudaiParams;

#[derive(Deserialize)]
#[serde(tag = "type")]
enum Action {
    Init,
    SetSize { width: u32, height: u32 },
    SetBypass { bypassed: bool },
}

#[derive(Clone)]
pub struct Data {
    pub(crate) spectrum: Arc<Mutex<Option<triple_buffer::Output<Vec<FreqValue>>>>>,
}

pub(crate) fn create_editor(editor_data: Data, params: Arc<AudaiParams>) -> Box<dyn Editor> {
    let editor = WebViewEditor::new(HTMLSource::String(include_str!("gui.html")), (800, 600))
        .with_background_color((150, 150, 150, 255))
        .with_developer_mode(true)
        .with_keyboard_handler(move |event| {
            println!("keyboard event: {event:#?}");
            event.key == Key::Escape
        })
        .with_mouse_handler(mouse_handler)
        .with_event_loop(move |ctx, setter, window| {
            event_loop(ctx, &setter, window, &editor_data, &params);
        });

    Box::new(editor)
}

fn event_loop(
    ctx: &WindowHandler,
    setter: &ParamSetter,
    window: &mut baseview::Window,
    editor_data: &Data,
    params: &Arc<AudaiParams>,
) {
    while let Ok(value) = ctx.next_event() {
        if let Ok(action) = serde_json::from_value(value) {
            match action {
                Action::SetSize { width, height } => {
                    ctx.resize(window, width, height);
                }
                Action::Init => {
                    ctx.send_json(&json!({
                        "type": "set_size",
                        "width": ctx.width.load(Ordering::Relaxed),
                        "height": ctx.height.load(Ordering::Relaxed)
                    }));
                    ctx.send_json(&json!({
                        "type": "bypass_state",
                        "bypassed": params.bypass.value()
                    }));
                }
                Action::SetBypass { bypassed } => {
                    setter.set_parameter(&params.bypass, bypassed);
                    ctx.send_json(&json!({
                        "type": "bypass_state",
                        "bypassed": bypassed
                    }));
                }
            }
        } else {
            panic!("Invalid action received from web UI.")
        }
    }

    // Send STF data to the web view
    if let Ok(mut triple_buffer_output) = editor_data.spectrum.try_lock()
        && let Some(ref mut triple_buffer_output) = *triple_buffer_output
    {
        let stf_data = triple_buffer_output.read();
        if !stf_data.is_empty() {
            let stf_points: Vec<(f32, f32)> =
                stf_data.iter().map(|fv| (fv.freq, fv.value)).collect();

            ctx.send_json(&json!({
                "type": "stf_data",
                "points": stf_points
            }));
        }
    }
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
