#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // no console window in release builds

//! Lumox — step 2: tabs and a neon address bar around Servo.
//!
//! Structure (mirrors Servo's servoshell, simplified):
//!   * `WindowRenderingContext`  – the OpenGL surface of the OS window.
//!   * `OffscreenRenderingContext` – where Servo draws web pages.
//!   * `ui::Chrome` (egui)       – draws the Lumox tab strip + toolbar, then blits the
//!                                 active page into the space below it.
//!
//!     cargo run --release -- https://example.com

mod keyutils;
mod newtab;
mod ui;

use std::cell::{Cell, RefCell};
use std::error::Error;
use std::rc::Rc;

use euclid::{Point2D, Rect, Scale};
use servo::{
    CreateNewWebViewRequest, DevicePixel, EventLoopWaker, InputEvent, LoadStatus,
    MouseButton as ServoMouseButton, MouseButtonAction, MouseButtonEvent, MouseLeftViewportEvent,
    MouseMoveEvent, OffscreenRenderingContext, RenderingContext, Servo, ServoBuilder, WebView,
    WebViewBuilder, WebViewDelegate, WheelDelta, WheelEvent, WheelMode, WindowRenderingContext,
};
use tracing::warn;
use url::Url;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{Window, WindowId};

use crate::keyutils::keyboard_event_from_winit;
use crate::ui::{Chrome, Command, TabInfo};

/// Pixels scrolled per mouse-wheel "line" (same as servoshell).
const LINE_HEIGHT: f32 = 76.0;
const LINE_WIDTH: f32 = 76.0;

fn main() -> Result<(), Box<dyn Error>> {
    // Servo's networking needs a TLS crypto provider installed first.
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .expect("Failed to install crypto provider");

    let start_url = std::env::args()
        .nth(1)
        .map(|arg| newtab::resolve_input(&arg))
        .unwrap_or_else(newtab::new_tab_url);

    let event_loop = EventLoop::with_user_event()
        .build()
        .expect("Failed to create event loop");
    let mut app = App::Initial {
        waker: Waker(event_loop.create_proxy()),
        start_url,
    };
    Ok(event_loop.run_app(&mut app)?)
}

// ── The browser ──────────────────────────────────────────────────────────────

struct Lumox {
    window: Window,
    servo: Servo,
    window_context: Rc<WindowRenderingContext>,
    page_context: Rc<OffscreenRenderingContext>,
    chrome: RefCell<Chrome>,
    tabs: RefCell<Vec<WebView>>,
    active: Cell<usize>,
    /// Last mouse position, relative to the top-left of the web page, in device pixels.
    mouse_in_page: Cell<Point2D<f32, DevicePixel>>,
    /// Last mouse y position in logical pixels from the top of the window.
    mouse_y_logical: Cell<Option<f32>>,
    modifiers: Cell<ModifiersState>,
    inner_size: Cell<winit::dpi::PhysicalSize<u32>>,
}

impl Lumox {
    fn active_webview(&self) -> Option<WebView> {
        self.tabs.borrow().get(self.active.get()).cloned()
    }

    fn scale(&self) -> Scale<f32, servo::DeviceIndependentPixel, DevicePixel> {
        Scale::new(self.window.scale_factor() as f32)
    }

    fn open_tab(self: &Rc<Self>, url: Url) {
        let webview = WebViewBuilder::new(&self.servo, self.page_context.clone())
            .url(url)
            .hidpi_scale_factor(self.scale())
            .delegate(self.clone())
            .build();
        self.add_and_activate(webview);
    }

    fn add_and_activate(&self, webview: WebView) {
        let index = {
            let mut tabs = self.tabs.borrow_mut();
            tabs.push(webview);
            tabs.len() - 1
        };
        self.activate(index);
    }

    fn activate(&self, index: usize) {
        let tabs = self.tabs.borrow();
        if tabs.is_empty() {
            return;
        }
        let index = index.min(tabs.len() - 1);
        self.active.set(index);
        for (i, webview) in tabs.iter().enumerate() {
            if i == index {
                webview.show();
                webview.set_focused(true);
            } else {
                webview.set_focused(false);
                webview.hide();
            }
        }
        self.window.request_redraw();
    }

    fn close_tab(self: &Rc<Self>, index: usize) {
        let now_empty = {
            let mut tabs = self.tabs.borrow_mut();
            if index < tabs.len() {
                tabs.remove(index); // dropping the last handle closes the WebView
            }
            tabs.is_empty()
        };
        if now_empty {
            self.open_tab(newtab::new_tab_url());
        } else {
            let active = self.active.get();
            let next = if index < active || active >= self.tabs.borrow().len() {
                active.saturating_sub(1)
            } else {
                active
            };
            self.activate(next);
        }
    }

    /// Lay out the chrome, paint everything, then act on what the user clicked.
    fn redraw(self: &Rc<Self>) {
        let tab_infos: Vec<TabInfo> = self
            .tabs
            .borrow()
            .iter()
            .map(|webview| TabInfo {
                title: tab_title(webview),
                loading: matches!(
                    webview.load_status(),
                    LoadStatus::Started | LoadStatus::HeadParsed
                ),
            })
            .collect();
        let active = self.active_webview();

        let commands = {
            let mut chrome = self.chrome.borrow_mut();
            if let Some(webview) = &active {
                let location = match webview.url() {
                    Some(url) if newtab::is_new_tab(&url) => String::new(),
                    Some(url) => url.to_string(),
                    None => String::new(),
                };
                chrome.set_location(&location);
            }
            let commands = chrome.update(
                &self.window,
                &tab_infos,
                self.active.get(),
                active.as_ref(),
                active.as_ref().is_some_and(|w| w.can_go_back()),
                active.as_ref().is_some_and(|w| w.can_go_forward()),
                active
                    .as_ref()
                    .map(|w| w.load_status())
                    .unwrap_or(LoadStatus::Complete),
            );
            chrome.paint(&self.window);
            if chrome.wants_repaint() {
                self.window.request_redraw();
            }
            commands
        };

        for command in commands {
            self.run(command);
        }
    }

    fn run(self: &Rc<Self>, command: Command) {
        match command {
            Command::NewTab => {
                self.open_tab(newtab::new_tab_url());
                self.chrome.borrow_mut().focus_location();
            }
            Command::CloseTab(index) => self.close_tab(index),
            Command::ActivateTab(index) => self.activate(index),
            Command::Back => {
                if let Some(w) = self.active_webview() {
                    w.go_back(1);
                }
            }
            Command::Forward => {
                if let Some(w) = self.active_webview() {
                    w.go_forward(1);
                }
            }
            Command::Reload => {
                if let Some(w) = self.active_webview() {
                    w.reload();
                }
            }
            Command::Go(text) => {
                if let Some(w) = self.active_webview() {
                    w.load(newtab::resolve_input(&text));
                    w.set_focused(true);
                }
                self.chrome.borrow().surrender_focus();
            }
        }
        self.window.request_redraw();
    }

    /// Browser shortcuts that are never sent to the page. Returns true if handled.
    fn handle_shortcut(self: &Rc<Self>, event: &KeyEvent) -> bool {
        if event.state != ElementState::Pressed || !self.modifiers.get().control_key() {
            return false;
        }
        let Key::Character(ref c) = event.logical_key else {
            return false;
        };
        match c.to_lowercase().as_str() {
            "t" => self.run(Command::NewTab),
            "w" => self.run(Command::CloseTab(self.active.get())),
            "l" => self.chrome.borrow_mut().focus_location(),
            "r" => self.run(Command::Reload),
            _ => return false,
        }
        self.window.request_redraw();
        true
    }

    fn mouse_over_chrome(&self) -> bool {
        let toolbar = self.chrome.borrow().toolbar_height();
        self.mouse_y_logical.get().is_none_or(|y| y < toolbar)
    }

    fn handle_mouse_move(&self, webview: &WebView, position: PhysicalPosition<f64>) {
        let toolbar_px = self.chrome.borrow().toolbar_height() * self.window.scale_factor() as f32;
        let point = Point2D::new(position.x as f32, position.y as f32 - toolbar_px);
        let previous = self.mouse_in_page.replace(point);

        let page: Rect<f32, DevicePixel> = webview.size().into();
        if !page.contains(point) {
            if page.contains(previous) {
                webview.notify_input_event(InputEvent::MouseLeftViewport(
                    MouseLeftViewportEvent::default(),
                ));
            }
            return;
        }
        webview.notify_input_event(InputEvent::MouseMove(MouseMoveEvent::new(point.into())));
    }

    fn handle_mouse_button(&self, webview: &WebView, button: MouseButton, state: ElementState) {
        let point = self.mouse_in_page.get();
        let page: Rect<f32, DevicePixel> = webview.size().into();
        if !page.contains(point) {
            return;
        }
        let button = match button {
            MouseButton::Left => ServoMouseButton::Primary,
            MouseButton::Right => ServoMouseButton::Secondary,
            MouseButton::Middle => ServoMouseButton::Auxiliary,
            MouseButton::Back => ServoMouseButton::Back,
            MouseButton::Forward => ServoMouseButton::Forward,
            MouseButton::Other(value) => ServoMouseButton::Other(value),
        };
        let action = match state {
            ElementState::Pressed => MouseButtonAction::Down,
            ElementState::Released => MouseButtonAction::Up,
        };
        webview.notify_input_event(InputEvent::MouseButton(MouseButtonEvent::new(
            action,
            button,
            point.into(),
        )));
    }

    fn handle_window_event(self: &Rc<Self>, event_loop: &ActiveEventLoop, event: WindowEvent) {
        // Resize the window surface first so the redraw below uses the right size.
        if let WindowEvent::Resized(size) = event {
            if self.inner_size.get() != size {
                self.inner_size.set(size);
                self.window_context.resize(size);
                self.window.request_redraw();
            }
        }

        match &event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
                return;
            }
            WindowEvent::RedrawRequested => {
                self.redraw();
                return;
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers.set(modifiers.state()),
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse_y_logical
                    .set(Some((position.y / self.window.scale_factor()) as f32));
            }
            WindowEvent::KeyboardInput { event, .. } if self.handle_shortcut(event) => return,
            _ => {}
        }

        // Decide whether egui (the chrome) or the web page gets this event.
        let to_page = match &event {
            WindowEvent::MouseWheel { .. } | WindowEvent::MouseInput { .. } => {
                let over_page = !self.mouse_over_chrome();
                if over_page {
                    self.chrome.borrow().surrender_focus();
                }
                over_page
            }
            WindowEvent::KeyboardInput { .. } => !self.chrome.borrow().has_keyboard_focus(),
            _ => {
                let response = self
                    .chrome
                    .borrow_mut()
                    .on_window_event(&self.window, &event);
                if response.repaint {
                    self.window.request_redraw();
                }
                // egui also needs every CursorMoved (for hover effects); the page gets it too
                // when the pointer is over the page.
                matches!(event, WindowEvent::CursorMoved { .. }) && !self.mouse_over_chrome()
                    || !response.consumed && !matches!(event, WindowEvent::CursorMoved { .. })
            }
        };
        if !to_page {
            // Mouse buttons / wheel over the chrome, or typing in the address bar.
            if matches!(
                event,
                WindowEvent::MouseWheel { .. }
                    | WindowEvent::MouseInput { .. }
                    | WindowEvent::KeyboardInput { .. }
            ) {
                let response = self
                    .chrome
                    .borrow_mut()
                    .on_window_event(&self.window, &event);
                if response.repaint {
                    self.window.request_redraw();
                }
            }
            return;
        }

        let Some(webview) = self.active_webview() else {
            return;
        };
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                let keyboard_event = keyboard_event_from_winit(&event, self.modifiers.get());
                webview.notify_input_event(InputEvent::Keyboard(keyboard_event));
            }
            WindowEvent::CursorMoved { position, .. } => self.handle_mouse_move(&webview, position),
            WindowEvent::CursorLeft { .. } => {
                let page: Rect<f32, DevicePixel> = webview.size().into();
                if page.contains(self.mouse_in_page.get()) {
                    webview.notify_input_event(InputEvent::MouseLeftViewport(
                        MouseLeftViewportEvent::default(),
                    ));
                }
            }
            WindowEvent::MouseInput { state, button, .. } => match (button, state) {
                (MouseButton::Back, ElementState::Pressed) => self.run(Command::Back),
                (MouseButton::Forward, ElementState::Pressed) => self.run(Command::Forward),
                _ => self.handle_mouse_button(&webview, button, state),
            },
            WindowEvent::MouseWheel { delta, .. } => {
                let (x, y) = match delta {
                    MouseScrollDelta::LineDelta(dx, dy) => {
                        ((dx * LINE_WIDTH) as f64, (dy * LINE_HEIGHT) as f64)
                    }
                    MouseScrollDelta::PixelDelta(d) => (d.x, d.y),
                };
                webview.notify_input_event(InputEvent::Wheel(WheelEvent::new(
                    WheelDelta {
                        x,
                        y,
                        z: 0.0,
                        mode: WheelMode::DeltaPixel,
                    },
                    self.mouse_in_page.get().into(),
                )));
            }
            _ => {}
        }
    }
}

fn tab_title(webview: &WebView) -> String {
    if let Some(title) = webview.page_title().filter(|t| !t.trim().is_empty()) {
        return title;
    }
    match webview.url() {
        Some(url) if newtab::is_new_tab(&url) => "New Tab".into(),
        Some(url) => url.host_str().unwrap_or(url.as_str()).to_string(),
        None => "New Tab".into(),
    }
}

/// Servo calls these when pages change. We just redraw; `redraw` reads fresh state.
impl WebViewDelegate for Lumox {
    fn notify_new_frame_ready(&self, _: WebView) {
        self.window.request_redraw();
    }
    fn notify_url_changed(&self, _: WebView, _: Url) {
        self.window.request_redraw();
    }
    fn notify_page_title_changed(&self, _: WebView, _: Option<String>) {
        self.window.request_redraw();
    }
    fn notify_load_status_changed(&self, _: WebView, _: LoadStatus) {
        self.window.request_redraw();
    }
    fn notify_history_changed(&self, _: WebView, _: Vec<Url>, _: usize) {
        self.window.request_redraw();
    }
    /// target="_blank" links and window.open(): open in a new tab.
    fn request_create_new(&self, parent: WebView, request: CreateNewWebViewRequest) {
        let webview = request
            .builder(self.page_context.clone())
            .hidpi_scale_factor(self.scale())
            .delegate(parent.delegate())
            .build();
        self.add_and_activate(webview);
    }
    fn notify_crashed(&self, _: WebView, reason: String, _: Option<String>) {
        warn!("A tab crashed: {reason}");
    }
}

// ── winit glue ───────────────────────────────────────────────────────────────

enum App {
    Initial { waker: Waker, start_url: Url },
    Running(Rc<Lumox>),
}

impl ApplicationHandler<WakerEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let App::Initial { waker, start_url } = self else {
            return;
        };

        let attributes = Window::default_attributes()
            .with_title("Lumox")
            .with_inner_size(LogicalSize::new(1280.0, 820.0))
            .with_min_inner_size(LogicalSize::new(560.0, 360.0))
            .with_visible(false); // shown once the chrome is ready
        let window = event_loop
            .create_window(attributes)
            .expect("Failed to create window");

        let display_handle = event_loop.display_handle().expect("No display handle");
        let window_handle = window.window_handle().expect("No window handle");
        let inner_size = window.inner_size();
        let window_context = Rc::new(
            WindowRenderingContext::new(display_handle, window_handle, inner_size)
                .expect("Could not create a rendering context for the window"),
        );
        window_context
            .make_current()
            .expect("Could not make the window rendering context current");
        let page_context = Rc::new(window_context.offscreen_context(inner_size));

        let chrome = Chrome::new(&window, event_loop, page_context.clone());

        let servo = ServoBuilder::default()
            .event_loop_waker(Box::new(waker.clone()))
            .build();
        servo.setup_logging();

        let lumox = Rc::new(Lumox {
            window,
            servo,
            window_context,
            page_context,
            chrome: RefCell::new(chrome),
            tabs: RefCell::new(Vec::new()),
            active: Cell::new(0),
            mouse_in_page: Cell::new(Point2D::zero()),
            mouse_y_logical: Cell::new(None),
            modifiers: Cell::new(ModifiersState::empty()),
            inner_size: Cell::new(inner_size),
        });
        lumox.open_tab(start_url.clone());

        *self = App::Running(lumox);
    }

    fn user_event(&mut self, _: &ActiveEventLoop, _: WakerEvent) {
        if let App::Running(lumox) = self {
            lumox.servo.spin_event_loop();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if let App::Running(lumox) = self {
            lumox.servo.spin_event_loop();
            lumox.handle_window_event(event_loop, event);
        }
    }
}

/// Lets Servo's background threads wake winit's event loop.
#[derive(Clone)]
struct Waker(EventLoopProxy<WakerEvent>);

#[derive(Debug)]
struct WakerEvent;

impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }
    fn wake(&self) {
        if let Err(error) = self.0.send_event(WakerEvent) {
            warn!(?error, "Failed to wake event loop");
        }
    }
}
