pub use baseview::{DropData, DropEffect, EventStatus, MouseEvent};
use baseview::{Event, Size, Window, WindowHandle, WindowOpenOptions, WindowScalePolicy};
use crossbeam::channel::{unbounded, Receiver};
pub use keyboard_types::*;
use nih_plug::prelude::{Editor, GuiContext, ParamSetter};
use serde_json::Value;
use std::borrow::Cow;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use wry::dpi::{LogicalPosition, LogicalSize};
pub use wry::http;
use wry::http::{Request, Response};
use wry::{WebContext, WebView, WebViewBuilder};

// Compatibility wrapper for raw-window-handle version mismatch between baseview (0.5) and wry (0.6)
struct WindowWrapper<'a>(&'a Window<'a>);

impl raw_window_handle::HasWindowHandle for WindowWrapper<'_> {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        use raw_window_handle::{RawWindowHandle, WindowHandle};
        use raw_window_handle_05::HasRawWindowHandle;

        // Get the raw handle from baseview using 0.5 API
        let raw_05 = self.0.raw_window_handle();

        // Convert to 0.6 API
        let raw_06 = match raw_05 {
            #[cfg(target_os = "linux")]
            raw_window_handle_05::RawWindowHandle::Xlib(h) => {
                RawWindowHandle::Xlib(raw_window_handle::XlibWindowHandle::new(h.window))
            }
            #[cfg(target_os = "linux")]
            raw_window_handle_05::RawWindowHandle::Wayland(h) => {
                let ptr = std::ptr::NonNull::new(h.surface.cast())
                    .ok_or(raw_window_handle::HandleError::Unavailable)?;
                RawWindowHandle::Wayland(raw_window_handle::WaylandWindowHandle::new(ptr))
            }
            #[cfg(target_os = "macos")]
            raw_window_handle_05::RawWindowHandle::AppKit(h) => {
                let ptr = std::ptr::NonNull::new(h.ns_view.cast())
                    .ok_or(raw_window_handle::HandleError::Unavailable)?;
                RawWindowHandle::AppKit(raw_window_handle::AppKitWindowHandle::new(ptr))
            }
            #[cfg(target_os = "windows")]
            raw_window_handle_05::RawWindowHandle::Win32(h) => {
                let nz = std::num::NonZeroIsize::new(h.hwnd as isize)
                    .ok_or(raw_window_handle::HandleError::Unavailable)?;
                RawWindowHandle::Win32(raw_window_handle::Win32WindowHandle::new(nz))
            }
            _ => return Err(raw_window_handle::HandleError::Unavailable),
        };

        Ok(unsafe { WindowHandle::borrow_raw(raw_06) })
    }
}

impl raw_window_handle::HasDisplayHandle for WindowWrapper<'_> {
    fn display_handle(
        &self,
    ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        use raw_window_handle::{DisplayHandle, RawDisplayHandle};
        use raw_window_handle_05::HasRawDisplayHandle;

        // Get the raw handle from baseview using 0.5 API
        let raw_05 = self.0.raw_display_handle();

        // Convert to 0.6 API
        let raw_06 = match raw_05 {
            #[cfg(target_os = "linux")]
            raw_window_handle_05::RawDisplayHandle::Xlib(h) => {
                let display = if h.display.is_null() {
                    None
                } else {
                    std::ptr::NonNull::new(h.display.cast())
                };
                RawDisplayHandle::Xlib(raw_window_handle::XlibDisplayHandle::new(display, h.screen))
            }
            #[cfg(target_os = "linux")]
            raw_window_handle_05::RawDisplayHandle::Wayland(h) => {
                let ptr = std::ptr::NonNull::new(h.display.cast())
                    .ok_or(raw_window_handle::HandleError::Unavailable)?;
                RawDisplayHandle::Wayland(raw_window_handle::WaylandDisplayHandle::new(ptr))
            }
            #[cfg(target_os = "macos")]
            raw_window_handle_05::RawDisplayHandle::AppKit(_) => {
                RawDisplayHandle::AppKit(raw_window_handle::AppKitDisplayHandle::new())
            }
            #[cfg(target_os = "windows")]
            raw_window_handle_05::RawDisplayHandle::Windows(_) => {
                RawDisplayHandle::Windows(raw_window_handle::WindowsDisplayHandle::new())
            }
            _ => return Err(raw_window_handle::HandleError::Unavailable),
        };

        Ok(unsafe { DisplayHandle::borrow_raw(raw_06) })
    }
}

type EventLoopHandler = dyn Fn(&WindowHandler, ParamSetter, &mut Window) + Send + Sync;
type KeyboardHandler = dyn Fn(KeyboardEvent) -> bool + Send + Sync;
type MouseHandler = dyn Fn(MouseEvent) -> EventStatus + Send + Sync;
type CustomProtocolHandler =
    dyn Fn(&Request<Vec<u8>>) -> wry::Result<Response<Cow<'static, [u8]>>> + Send + Sync;

pub struct WebViewEditor {
    source: Arc<HTMLSource>,
    width: Arc<AtomicU32>,
    height: Arc<AtomicU32>,
    event_loop_handler: Arc<EventLoopHandler>,
    keyboard_handler: Arc<KeyboardHandler>,
    mouse_handler: Arc<MouseHandler>,
    custom_protocol: Option<(String, Arc<CustomProtocolHandler>)>,
    developer_mode: bool,
    background_color: (u8, u8, u8, u8),
}

pub enum HTMLSource {
    String(&'static str),
    URL(&'static str),
}

impl WebViewEditor {
    pub fn new(source: HTMLSource, size: (u32, u32)) -> Self {
        let width = Arc::new(AtomicU32::new(size.0));
        let height = Arc::new(AtomicU32::new(size.1));
        Self {
            source: Arc::new(source),
            width,
            height,
            developer_mode: false,
            background_color: (255, 255, 255, 255),
            event_loop_handler: Arc::new(|_, _, _| {}),
            keyboard_handler: Arc::new(|_| false),
            mouse_handler: Arc::new(|_| EventStatus::Ignored),
            custom_protocol: None,
        }
    }

    #[must_use]
    pub fn with_background_color(mut self, background_color: (u8, u8, u8, u8)) -> Self {
        self.background_color = background_color;
        self
    }

    #[must_use]
    pub fn with_custom_protocol<F>(mut self, name: String, handler: F) -> Self
    where F: Fn(&Request<Vec<u8>>) -> wry::Result<Response<Cow<'static, [u8]>>>
            + 'static
            + Send
            + Sync {
        self.custom_protocol = Some((name, Arc::new(handler)));
        self
    }

    #[must_use]
    pub fn with_event_loop<F>(mut self, handler: F) -> Self
    where F: Fn(&WindowHandler, ParamSetter, &mut baseview::Window) + 'static + Send + Sync {
        self.event_loop_handler = Arc::new(handler);
        self
    }

    #[must_use]
    pub fn with_developer_mode(mut self, mode: bool) -> Self {
        self.developer_mode = mode;
        self
    }

    #[must_use]
    pub fn with_keyboard_handler<F>(mut self, handler: F) -> Self
    where F: Fn(KeyboardEvent) -> bool + Send + Sync + 'static {
        self.keyboard_handler = Arc::new(handler);
        self
    }

    #[must_use]
    pub fn with_mouse_handler<F>(mut self, handler: F) -> Self
    where F: Fn(MouseEvent) -> EventStatus + Send + Sync + 'static {
        self.mouse_handler = Arc::new(handler);
        self
    }
}

pub struct WindowHandler {
    context: Arc<dyn GuiContext>,
    event_loop_handler: Arc<EventLoopHandler>,
    keyboard_handler: Arc<KeyboardHandler>,
    mouse_handler: Arc<MouseHandler>,
    webview: WebView,
    events_receiver: Receiver<Value>,
    pub width: Arc<AtomicU32>,
    pub height: Arc<AtomicU32>,
}

impl WindowHandler {
    pub fn resize(&self, window: &mut baseview::Window, width: u32, height: u32) {
        let _ = self.webview.set_bounds(wry::Rect {
            position: LogicalPosition::new(0, 0).into(),
            size: LogicalSize::new(width, height).into(),
        });
        self.width.store(width, Ordering::Relaxed);
        self.height.store(height, Ordering::Relaxed);
        self.context.request_resize();
        window.resize(Size { width: width as f64, height: height as f64 });
    }

    pub fn send_json(&self, json: &Value) {
        let json_str = json.to_string();
        let json_str_quoted =
            serde_json::to_string(&json_str).expect("Should not fail: the value is always string");
        self.webview
            .evaluate_script(&format!("onPluginMessageInternal({json_str_quoted});"))
            .unwrap();
    }

    pub fn next_event(&self) -> Result<Value, crossbeam::channel::TryRecvError> {
        self.events_receiver.try_recv()
    }
}

impl baseview::WindowHandler for WindowHandler {
    fn on_frame(&mut self, window: &mut baseview::Window) {
        let setter = ParamSetter::new(&*self.context);
        (self.event_loop_handler)(self, setter, window);
    }

    fn on_event(&mut self, _window: &mut baseview::Window, event: Event) -> EventStatus {
        match event {
            Event::Keyboard(event) => {
                if (self.keyboard_handler)(event) {
                    EventStatus::Captured
                } else {
                    EventStatus::Ignored
                }
            }
            Event::Mouse(mouse_event) => (self.mouse_handler)(mouse_event),
            Event::Window(_) => EventStatus::Ignored,
        }
    }
}

struct Instance {
    window_handle: WindowHandle,
}

impl Drop for Instance {
    fn drop(&mut self) {
        self.window_handle.close();
    }
}

unsafe impl Send for Instance {}

impl Editor for WebViewEditor {
    fn spawn(
        &self,
        parent: nih_plug::prelude::ParentWindowHandle,
        context: Arc<dyn GuiContext>,
    ) -> Box<dyn std::any::Any + Send> {
        let options = WindowOpenOptions {
            scale: WindowScalePolicy::SystemScaleFactor,
            size: Size {
                width: self.width.load(Ordering::Relaxed) as f64,
                height: self.height.load(Ordering::Relaxed) as f64,
            },
            title: "Plug-in".to_owned(),
        };

        let width = self.width.clone();
        let height = self.height.clone();
        let developer_mode = self.developer_mode;
        let source = self.source.clone();
        let background_color = self.background_color;
        let custom_protocol = self.custom_protocol.clone();
        let event_loop_handler = self.event_loop_handler.clone();
        let keyboard_handler = self.keyboard_handler.clone();
        let mouse_handler = self.mouse_handler.clone();

        let window_handle = baseview::Window::open_parented(&parent, options, move |window| {
            let (events_sender, events_receiver) = unbounded();

            let mut web_context = WebContext::new(Some(std::env::temp_dir()));

            let mut webview_builder = WebViewBuilder::new_with_web_context(&mut web_context)
                .with_bounds(wry::Rect {
                    position: LogicalPosition::new(0, 0).into(),
                    size: LogicalSize::new(
                        width.load(Ordering::Relaxed),
                        height.load(Ordering::Relaxed),
                    )
                    .into(),
                })
                .with_accept_first_mouse(true)
                .with_devtools(developer_mode)
                .with_initialization_script(include_str!("script.js"))
                .with_ipc_handler(move |request: Request<String>| {
                    let msg = request.body();
                    if let Ok(json_value) = serde_json::from_str(msg) {
                        let _ = events_sender.send(json_value);
                    } else {
                        panic!("Invalid JSON from web view: {msg}.");
                    }
                })
                .with_background_color(background_color);

            if let Some(custom_protocol) = custom_protocol.as_ref() {
                let handler = custom_protocol.1.clone();
                webview_builder = webview_builder.with_custom_protocol(
                    custom_protocol.0.clone(),
                    move |_webview_id, request| handler(&request).unwrap(),
                );
            }

            webview_builder = match source.as_ref() {
                HTMLSource::String(html_str) => webview_builder.with_html(*html_str),
                HTMLSource::URL(url) => webview_builder.with_url(*url),
            };

            let webview = webview_builder.build_as_child(&WindowWrapper(window));

            WindowHandler {
                context,
                event_loop_handler,
                webview: webview.unwrap_or_else(|e| panic!("Failed to construct webview. {e}")),
                events_receiver,
                keyboard_handler,
                mouse_handler,
                width,
                height,
            }
        });
        Box::new(Instance { window_handle })
    }

    fn size(&self) -> (u32, u32) {
        (self.width.load(Ordering::Relaxed), self.height.load(Ordering::Relaxed))
    }

    fn set_scale_factor(&self, _factor: f32) -> bool {
        // TODO: implement for Windows and Linux
        false
    }

    fn param_values_changed(&self) {}

    fn param_value_changed(&self, _id: &str, _normalized_value: f32) {}

    fn param_modulation_changed(&self, _id: &str, _modulation_offset: f32) {}
}
