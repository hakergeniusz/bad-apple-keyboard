//! Native GTK4 / libadwaita interface for the SPC Gear GK630K.
//!
//! Uses AdwApplication, AdwToolbarView, AdwNavigationSplitView, AdwSidebar,
//! AdwPreferencesGroup, AdwActionRow, AdwSwitchRow and AdwToastOverlay. The
//! keyboard matrix is a Cairo-drawn GtkDrawingArea so lighting colors map
//! directly onto the physical ANSI key positions.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gtk4 as gtk;
use gtk4::cairo::{Context, FontSlant, FontWeight};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{gdk, gio};
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::device::{DeviceCommand, DeviceEvent, DeviceHandle, ToastLevel};
use crate::effects::{hsv_to_rgb, EffectKind};
use crate::layout::{key_caps, KeyCap};
use crate::palette::Palette;
use crate::protocol::*;

const EDITOR_UNIT: f64 = 38.0;
const PREVIEW_UNIT: f64 = 28.0;

const SWATCHES: &[[u8; 3]] = &[
    [255, 255, 255], [255, 48, 48], [255, 140, 0], [255, 205, 0],
    [255, 245, 60], [150, 235, 60], [40, 220, 70], [0, 225, 175],
    [40, 210, 255], [110, 165, 255], [55, 110, 255], [165, 95, 255],
    [230, 90, 255], [255, 110, 175], [255, 155, 140], [120, 120, 130],
];

pub const BAD_APPLE_DEFAULT: &str =
    "/home/hakergeniusz/Projects/bad-apple-keyboard/data/badapple.kbd";
const BACKUP_CONFIG: &str = "/home/hakergeniusz/Projects/bad-apple-keyboard/backup_config.bin";
const BACKUP_CUSTOM: &str = "/home/hakergeniusz/Projects/bad-apple-keyboard/backup_custom.bin";

struct ProfileRow {
    row: adw::ActionRow,
    color: gtk::Label,
    badge: gtk::Label,
}

pub struct App {
    device: Option<DeviceHandle>,
    connected: bool,
    is_mock: bool,
    device_path: String,
    config: [u8; CONFIG_SIZE],
    custom_leds: [u8; FRAME_SIZE],
    preview_frame: Option<[u8; FRAME_SIZE]>,
    running_effect: Option<EffectKind>,
    frames_sent: u64,
    effect_total: Option<usize>,
    active_profile: usize,
    paint_color: [u8; 3],
    hsv: (f32, f32, f32),
    live_edits: bool,
    profile_dirty: bool,
    restore_confirm: bool,
    badapple_path: String,
    palette: Palette,
    poll_source: Option<glib::SourceId>,

    key_draw: gtk::DrawingArea,
    preview_draw: gtk::DrawingArea,
    page_stack: gtk::Stack,
    content_page: adw::NavigationPage,
    sidebar: adw::Sidebar,
    status_pill: gtk::Label,
    toasts: adw::ToastOverlay,

    profile_rows: Vec<ProfileRow>,
    mode_buttons: Vec<gtk::ToggleButton>,
    brightness_buttons: Vec<gtk::ToggleButton>,
    speed_buttons: Vec<gtk::ToggleButton>,
    direction_buttons: Vec<gtk::ToggleButton>,
    rainbow_switch: adw::SwitchRow,
    color_button: gtk::ColorDialogButton,
    apply_button: gtk::Button,
    dirty_label: gtk::Label,

    effect_status: adw::ActionRow,
    effect_buttons: Vec<(EffectKind, gtk::Button)>,
    ba_button: gtk::Button,
    ba_status: adw::ActionRow,

    swatch_buttons: Vec<gtk::ToggleButton>,
    custom_swatch: gtk::ToggleButton,
    custom_color_button: gtk::ColorDialogButton,
    h_scale: gtk::Scale,
    s_scale: gtk::Scale,
    v_scale: gtk::Scale,

    connection_status: gtk::Label,
    backup_config_label: gtk::Label,
    backup_custom_label: gtk::Label,
    restore_button: gtk::Button,
}

type Shared = Rc<RefCell<App>>;

pub fn run(force_mock: bool) {
    let app = adw::Application::builder()
        .application_id("io.github.hakergeniusz.GK630KRGB")
        .flags(gio::ApplicationFlags::empty())
        .build();

    app.connect_activate(move |app| {
        let display = gdk::Display::default().expect("no display");
        let provider = gtk::CssProvider::new();
        provider.load_from_string(&css_string());
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );

        let shared = App::new(app, force_mock);
        let window = build_window(app, &shared);
        window.present();
    });

    // Our own CLI flags (--mock) are handled in main; don't let GApplication parse them.
    app.run_with_args::<&str>(&["gk630k-rgb"]);
}

fn css_string() -> String {
    let mut s = String::from(
        "
        .status-pill {
            padding: 3px 11px;
            border-radius: 999px;
            font-size: 11px;
            font-weight: 600;
        }
        .status-ok { background-color: rgba(51, 209, 122, 0.18); color: #33d17a; }
        .status-off { background-color: rgba(224, 27, 36, 0.18); color: #e01b24; }
        .mode-chip { min-width: 44px; }
        .num-chip { min-width: 30px; }
        .swatch {
            min-width: 44px;
            min-height: 30px;
            border-radius: 6px;
            border: 1px solid rgba(127, 127, 127, 0.35);
            padding: 0;
        }
        .swatch:checked { outline: 2px solid @accent_color; outline-offset: 1px; }
        .mono { font-family: 'Adwaita Mono'; font-size: 11px; }
        .small { font-size: 11px; }
        .key-canvas { background: transparent; }
        ",
    );
    for (i, c) in SWATCHES.iter().enumerate() {
        s.push_str(&format!(
            ".swatch-{i} {{ background-color: #{:02x}{:02x}{:02x}; }}\n",
            c[0], c[1], c[2]
        ));
    }
    s
}

fn build_window(app: &adw::Application, shared: &Shared) -> adw::ApplicationWindow {
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("GK630K RGB")
        .default_width(1180)
        .default_height(860)
        .build();

    // Header bar
    let header = adw::HeaderBar::new();
    let title_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .valign(gtk::Align::Center)
        .build();
    let title = gtk::Label::builder()
        .label("GK630K RGB")
        .css_classes(["title"])
        .halign(gtk::Align::Start)
        .build();
    let subtitle = gtk::Label::builder()
        .label("SPC Gear GK630K · Evision 3299:4E5A")
        .css_classes(["subtitle"])
        .halign(gtk::Align::Start)
        .build();
    title_box.append(&title);
    title_box.append(&subtitle);
    header.set_title_widget(Some(&title_box));

    let status_pill = gtk::Label::builder()
        .css_classes(["status-pill", "status-off"])
        .label("Connecting…")
        .build();
    header.pack_end(&status_pill);
    shared.borrow_mut().status_pill = status_pill.clone();

    let menu = gio::Menu::new();
    menu.append(Some("Reload from keyboard"), Some("app.reload"));
    menu.append(Some("About GK630K RGB"), Some("app.about"));
    let menu_button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .menu_model(&menu)
        .tooltip_text("Main menu")
        .build();
    header.pack_end(&menu_button);

    let split = adw::NavigationSplitView::builder()
        .min_sidebar_width(210.0)
        .max_sidebar_width(240.0)
        .sidebar_width_fraction(0.21)
        .build();

    let sidebar = shared.borrow().sidebar.clone();
    let content_page = shared.borrow().content_page.clone();
    split.set_sidebar(Some(&adw::NavigationPage::new(&sidebar, "GK630K RGB")));
    split.set_content(Some(&content_page));

    let breakpoint = adw::Breakpoint::new(
        adw::BreakpointCondition::parse("max-width: 760px").expect("valid breakpoint"),
    );
    breakpoint.add_setter(&split, "collapsed", Some(&true.to_value()));
    window.add_breakpoint(breakpoint);

    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&split));
    shared.borrow_mut().toasts = toasts.clone();

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&toasts));
    window.set_content(Some(&toolbar));

    // Window actions
    let s = shared.clone();
    let reload_action = gio::ActionEntry::builder("reload")
        .activate(move |_, _, _| {
            s.borrow().send(DeviceCommand::ReadConfig);
            s.borrow().send(DeviceCommand::ReadCustomLeds);
        })
        .build();
    let about_action = gio::ActionEntry::builder("about")
        .activate(move |_, _, _| {
            let dialog = adw::AboutDialog::builder()
                .application_name("GK630K RGB")
                .application_icon("io.github.hakergeniusz.GK630KRGB")
                .developer_name("hakergeniusz")
                .version("0.1.0")
                .comments("Native libadwaita controller for SPC Gear GK630K (Evision 3299:4E5A)")
                .license_type(gtk::License::MitX11)
                .build();
            dialog.present(None::<&gtk::Window>);
        })
        .build();
    app.add_action_entries([reload_action, about_action]);

    let s = shared.clone();
    window.connect_close_request(move |_| {
        let mut a = s.borrow_mut();
        if let Some(id) = a.poll_source.take() {
            id.remove();
        }
        a.device.take();
        glib::Propagation::Proceed
    });

    window
}

impl App {
    fn new(app: &adw::Application, force_mock: bool) -> Shared {
        let style = adw::StyleManager::default();
        let palette = Palette::detect(style.is_dark());
        let device = DeviceHandle::spawn(force_mock);
        let badapple_path =
            std::env::var("GK630K_BAD_APPLE").unwrap_or_else(|_| BAD_APPLE_DEFAULT.into());

        let key_draw = gtk::DrawingArea::builder()
            .content_width((18.5 * EDITOR_UNIT) as i32)
            .content_height((6.0 * EDITOR_UNIT) as i32)
            .css_classes(["key-canvas"])
            .build();
        let preview_draw = gtk::DrawingArea::builder()
            .content_width((18.5 * PREVIEW_UNIT) as i32)
            .content_height((6.0 * PREVIEW_UNIT) as i32)
            .css_classes(["key-canvas"])
            .build();

        let sidebar = adw::Sidebar::new();
        let content_page = adw::NavigationPage::new(&gtk::Box::new(gtk::Orientation::Vertical, 0), "Lighting");
        let page_stack = gtk::Stack::new();

        let a = App {
            device: Some(device),
            connected: false,
            is_mock: force_mock,
            device_path: String::new(),
            config: [0u8; CONFIG_SIZE],
            custom_leds: [0u8; FRAME_SIZE],
            preview_frame: None,
            running_effect: None,
            frames_sent: 0,
            effect_total: None,
            active_profile: 0,
            paint_color: [40, 220, 70],
            hsv: (0.35, 0.85, 0.9),
            live_edits: true,
            profile_dirty: false,
            restore_confirm: false,
            badapple_path,
            palette,
            poll_source: None,

            key_draw: key_draw.clone(),
            preview_draw: preview_draw.clone(),
            page_stack,
            content_page,
            sidebar,
            status_pill: gtk::Label::new(None),
            toasts: adw::ToastOverlay::new(),

            profile_rows: Vec::new(),
            mode_buttons: Vec::new(),
            brightness_buttons: Vec::new(),
            speed_buttons: Vec::new(),
            direction_buttons: Vec::new(),
            rainbow_switch: adw::SwitchRow::new(),
            color_button: adw_color_button([255, 255, 255]),
            apply_button: gtk::Button::with_label("Apply"),
            dirty_label: gtk::Label::new(None),

            effect_status: adw::ActionRow::new(),
            effect_buttons: Vec::new(),
            ba_button: gtk::Button::with_label("Play Bad Apple"),
            ba_status: adw::ActionRow::new(),

            swatch_buttons: Vec::new(),
            custom_swatch: gtk::ToggleButton::new(),
            custom_color_button: adw_color_button([40, 220, 70]),
            h_scale: gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 360.0, 1.0),
            s_scale: gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0),
            v_scale: gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0),

            connection_status: gtk::Label::new(None),
            backup_config_label: gtk::Label::new(None),
            backup_custom_label: gtk::Label::new(None),
            restore_button: gtk::Button::with_label("Restore"),
        };

        let shared = Rc::new(RefCell::new(a));
        build_pages(&shared, app);

        // Style manager follows system dark/light changes automatically.
        let s = shared.clone();
        style.connect_dark_notify(move |sm| {
            s.borrow_mut().palette = Palette::detect(sm.is_dark());
            s.borrow().redraw_keyboards();
        });

        // Poll device events on the GTK main thread.
        let s = shared.clone();
        let source = glib::timeout_add_local(Duration::from_millis(25), move || {
            s.borrow_mut().drain_events();
            glib::ControlFlow::Continue
        });
        shared.borrow_mut().poll_source = Some(source);
        shared
    }

    fn send(&self, cmd: DeviceCommand) {
        if let Some(d) = &self.device {
            d.send(cmd);
        }
    }

    fn toast(&self, msg: &str, level: ToastLevel) {
        let t = adw::Toast::new(msg);
        t.set_timeout(3);
        if level == ToastLevel::Error {
            t.set_priority(adw::ToastPriority::High);
        }
        self.toasts.add_toast(t);
    }

    fn redraw_keyboards(&self) {
        self.key_draw.queue_draw();
        self.preview_draw.queue_draw();
    }

    fn show_page(&mut self, idx: u32) {
        let name = match idx {
            0 => "lighting",
            1 => "perkey",
            2 => "effects",
            _ => "settings",
        };
        let title = match idx {
            0 => "Lighting",
            1 => "Per-Key Editor",
            2 => "Live Effects",
            _ => "Settings",
        };
        self.page_stack.set_visible_child_name(name);
        self.content_page.set_title(title);
        self.sidebar.set_selected(idx);
    }

    fn drain_events(&mut self) {
        let mut events = Vec::new();
        let had_events;
        if let Some(d) = &self.device {
            if let Ok(mut q) = d.events.lock() {
                while let Some(e) = q.pop_front() {
                    events.push(e);
                }
            }
        }
        had_events = !events.is_empty();
        for ev in events {
            match ev {
                DeviceEvent::Connected { path, is_mock, config, custom_leds } => {
                    self.connected = true;
                    self.is_mock = is_mock;
                    self.device_path = path;
                    self.config = *config;
                    self.custom_leds = *custom_leds;
                    self.active_profile = (self.config[0].min(2)) as usize;
                    self.profile_dirty = false;
                    self.preview_frame = None;
                    self.toast(
                        if is_mock { "Mock keyboard connected" } else { "GK630K connected" },
                        ToastLevel::Success,
                    );
                }
                DeviceEvent::Disconnected(msg) => {
                    self.connected = false;
                    self.running_effect = None;
                    self.preview_frame = None;
                    if !msg.eq_ignore_ascii_case("disconnected") {
                        self.toast(&msg, ToastLevel::Error);
                    }
                }
                DeviceEvent::Config(c) => {
                    self.config = *c;
                    self.active_profile = (self.config[0].min(2)) as usize;
                }
                DeviceEvent::CustomLeds(leds) => {
                    self.custom_leds = *leds;
                }
                DeviceEvent::ProfileWritten { index, activated } => {
                    self.profile_dirty = false;
                    self.toast(
                        &format!("Profile {} written{}", index + 1, if activated { " and activated" } else { "" }),
                        ToastLevel::Success,
                    );
                }
                DeviceEvent::EffectFrame { frame } => {
                    self.frames_sent += 1;
                    self.preview_frame = Some(*frame);
                    self.preview_draw.queue_draw();
                }
                DeviceEvent::EffectStarted { kind, total_frames } => {
                    self.running_effect = Some(kind);
                    self.frames_sent = 0;
                    self.effect_total = total_frames;
                    self.preview_frame = None;
                }
                DeviceEvent::EffectStopped => {
                    self.running_effect = None;
                    self.preview_frame = None;
                    self.effect_total = None;
                    self.preview_draw.queue_draw();
                }
                DeviceEvent::Toast(msg, level) => self.toast(&msg, level),
            }
        }
        if had_events {
            self.refresh_all();
        }
    }

    fn refresh_all(&mut self) {
        self.refresh_status();
        self.refresh_profile_cards();
        self.refresh_controls();
        self.refresh_effects_ui();
        self.refresh_settings();
        self.redraw_keyboards();
    }

    fn refresh_status(&mut self) {
        if self.connected {
            let text = if self.is_mock { "Mock keyboard" } else { "Connected" };
            self.status_pill.set_label(text);
            self.status_pill.set_css_classes(&["status-pill", "status-ok"]);
        } else {
            self.status_pill.set_label("Disconnected");
            self.status_pill.set_css_classes(&["status-pill", "status-off"]);
        }
    }

    fn profile(&self, idx: usize) -> Profile {
        Profile::from_bytes(&self.config[PROFILE_OFFSETS[idx]..PROFILE_OFFSETS[idx] + LIGHTING_FIELDS])
    }

    fn refresh_profile_cards(&mut self) {
        let active = self.active_profile;
        for (i, pr) in self.profile_rows.iter().enumerate() {
            let p = self.profile(i);
            pr.row.set_title(&format!("Profile {}", i + 1));
            pr.row.set_subtitle(&mode_name(p.mode));
            pr.color.set_label(&format!("#{:02X}{:02X}{:02X}", p.color[0], p.color[1], p.color[2]));
            pr.color.set_css_classes(&["mono", "dim-label"]);
            pr.badge.set_visible(i == active);
            pr.row.remove_css_class("profile-active");
            if i == active {
                pr.row.add_css_class("profile-active");
            }
        }
    }

    fn refresh_controls(&mut self) {
        let p = self.profile(self.active_profile);
        for (id, btn) in self.mode_buttons.iter().enumerate() {
            let mode_id = LIGHTING_MODES[id].0;
            btn.set_active(mode_id == p.mode);
        }
        for (i, btn) in self.brightness_buttons.iter().enumerate() {
            btn.set_active(i as u8 == p.brightness);
        }
        for (i, btn) in self.speed_buttons.iter().enumerate() {
            btn.set_active((i + 1) as u8 == p.speed);
        }
        for (i, btn) in self.direction_buttons.iter().enumerate() {
            btn.set_active(i as u8 == p.direction);
        }
        self.rainbow_switch.set_active(p.rainbow);
        self.color_button
            .set_rgba(&gdk::RGBA::new(p.color[0] as f32 / 255.0, p.color[1] as f32 / 255.0, p.color[2] as f32 / 255.0, 1.0));
        self.apply_button.set_label(&format!("Apply to Profile {}", self.active_profile + 1));
        self.dirty_label.set_label(if self.profile_dirty { "Unsaved changes" } else { "" });
        self.apply_button.set_sensitive(self.connected && self.running_effect.is_none());
    }

    fn edited_profile(&self) -> Profile {
        let mode = self
            .mode_buttons
            .iter()
            .position(|b| b.is_active())
            .map(|i| LIGHTING_MODES[i].0)
            .unwrap_or(LIGHTING_MODES[0].0);
        let brightness = self.brightness_buttons.iter().position(|b| b.is_active()).unwrap_or(0) as u8;
        let speed = self.speed_buttons.iter().position(|b| b.is_active()).map(|i| (i + 1) as u8).unwrap_or(1);
        let direction = self.direction_buttons.iter().position(|b| b.is_active()).unwrap_or(0) as u8;
        let rgba = self.color_button.rgba();
        Profile {
            mode,
            brightness,
            speed,
            direction,
            rainbow: self.rainbow_switch.is_active(),
            color: [
                (rgba.red() * 255.0) as u8,
                (rgba.green() * 255.0) as u8,
                (rgba.blue() * 255.0) as u8,
            ],
        }
    }

    fn apply_profile(&mut self) {
        let index = self.active_profile as u8;
        let profile = self.edited_profile();
        self.send(DeviceCommand::WriteProfileAndActivate { index, profile });
    }

    fn mark_dirty(&mut self) {
        self.profile_dirty = true;
        self.dirty_label.set_label("Unsaved changes");
    }

    fn set_paint_color(&mut self, c: [u8; 3]) {
        self.paint_color = c;
        let (h, s, v) = rgb_to_hsv(c);
        self.hsv = (h, s, v);
        self.h_scale.set_value(h as f64 * 360.0);
        self.s_scale.set_value(s as f64 * 100.0);
        self.v_scale.set_value(v as f64 * 100.0);
        self.custom_color_button.set_rgba(&gdk::RGBA::new(
            c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0,
        ));
        let mut css = String::from(".swatch-custom { background-color: #");
        css.push_str(&format!("{:02x}{:02x}{:02x}", c[0], c[1], c[2]));
        css.push_str("; }\n");
        let provider = gtk::CssProvider::new();
        provider.load_from_string(&css);
        if let Some(d) = gdk::Display::default() {
            gtk::style_context_add_provider_for_display(&d, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
        }
    }

    fn update_color_from_hsv(&mut self) {
        let h = self.h_scale.value() as f32 / 360.0;
        let s = self.s_scale.value() as f32 / 100.0;
        let v = self.v_scale.value() as f32 / 100.0;
        self.hsv = (h, s, v);
        self.set_paint_color(hsv_to_rgb(h, s, v));
    }

    fn send_live(&self) {
        if self.live_edits && self.connected && self.running_effect.is_none() {
            self.send(DeviceCommand::LiveCustomLeds {
                leds: Box::new(self.custom_leds),
            });
        }
    }

    fn paint_at(&mut self, x: f64, y: f64, erase: bool) {
        let Some(slot) = key_at(x, y, EDITOR_UNIT) else { return };
        let o = slot * 3;
        let new = if erase { [0u8; 3] } else { self.paint_color };
        if self.custom_leds[o..o + 3] == new {
            return;
        }
        self.custom_leds[o..o + 3].copy_from_slice(&new);
        self.key_draw.queue_draw();
        self.send_live();
    }

    fn apply_pattern(&mut self, pattern: fn(&KeyCap) -> [u8; 3]) {
        for cap in key_caps() {
            if let Some(slot) = cap.slot {
                let o = slot * 3;
                self.custom_leds[o..o + 3].copy_from_slice(&pattern(cap));
            }
        }
        self.key_draw.queue_draw();
        self.send_live();
    }

    fn refresh_effects_ui(&mut self) {
        let running = self.running_effect;
        for (kind, btn) in &self.effect_buttons {
            let active = running == Some(*kind);
            let label = if active {
                format!("Stop {}", kind.label())
            } else {
                kind.label().to_string()
            };
            btn.set_label(&label);
            btn.remove_css_class("destructive-action");
            btn.remove_css_class("suggested-action");
            if active {
                btn.add_css_class("destructive-action");
            } else if running.is_none() && self.connected {
                btn.add_css_class("suggested-action");
            }
            btn.set_sensitive(self.connected && (running.is_none() || active));
        }

        let ba_exists = PathBuf::from(&self.badapple_path).is_file();
        let ba_running = running == Some(EffectKind::BadApple);
        self.ba_button.set_label(if ba_running { "Stop Bad Apple" } else { "Play Bad Apple" });
        self.ba_button.remove_css_class("destructive-action");
        self.ba_button.remove_css_class("suggested-action");
        if ba_running {
            self.ba_button.add_css_class("destructive-action");
        } else if ba_exists && running.is_none() && self.connected {
            self.ba_button.add_css_class("suggested-action");
        }
        self.ba_button.set_sensitive(self.connected && (running.is_none() || ba_running) && ba_exists);

        self.effect_status.set_subtitle(if self.connected {
            "Click an effect to stream; click Stop to return to stored lighting"
        } else {
            "Connect a keyboard (or the mock) to stream effects"
        });
        let ba_label = if let (Some(total), Some(EffectKind::BadApple)) = (self.effect_total, running) {
            let pct = if total > 0 { (self.frames_sent as f32 / total as f32 * 100.0) as u32 } else { 0 };
            format!("{} / {} frames ({}%)", self.frames_sent.min(total as u64), total, pct.min(100))
        } else if ba_exists {
            "File found - plays once (~30 fps), RAM only".to_string()
        } else {
            "badapple.kbd not found - set GK630K_BAD_APPLE".to_string()
        };
        self.ba_status.set_subtitle(&ba_label);
    }

    fn refresh_settings(&mut self) {
        let conn_label = if self.connected {
            if self.is_mock {
                "Connected · mock://gk630k".to_string()
            } else {
                format!("Connected · {}", self.device_path)
            }
        } else {
            "Disconnected".to_string()
        };
        self.connection_status.set_label(&conn_label);
        let cfg = PathBuf::from(BACKUP_CONFIG);
        let cus = PathBuf::from(BACKUP_CUSTOM);
        self.backup_config_label.set_label(&backup_status(&cfg));
        self.backup_custom_label.set_label(&backup_status(&cus));
        if !self.restore_confirm {
            self.restore_button.set_label("Restore");
            self.restore_button.remove_css_class("destructive-action");
        } else {
            self.restore_button.set_label("Confirm restore?");
            self.restore_button.add_css_class("destructive-action");
        }
        self.restore_button.set_sensitive(self.connected);
    }

    fn draw_keyboard(&self, cr: &Context, colors: &[u8; FRAME_SIZE], interactive: bool, unit: f64) {
        let p = self.palette;
        let gap = (unit * 0.07).max(2.0);
        let font_px = (unit * 0.26).clamp(8.0, 12.0);
        for key in key_caps() {
            let KeyCap { slot, label, x, y, w } = *key;
            let kx = x as f64 * unit + gap / 2.0;
            let ky = y as f64 * unit + gap / 2.0;
            let kw = w as f64 * unit - gap;
            let kh = unit - gap;
            let radius = (unit * 0.11).max(3.0);

            let (r, g, b) = match slot {
                Some(s) => {
                    let o = s * 3;
                    (colors[o] as f64, colors[o + 1] as f64, colors[o + 2] as f64)
                }
                None => (0.0, 0.0, 0.0),
            };
            let lum = 0.299 * r + 0.587 * g + 0.114 * b;
            let lit = r + g + b > 18.0;
            let tint = if interactive { 0.55 } else { 0.85 };
            let bg = if slot.is_none() {
                p.unmapped_bg
            } else if lit {
                let base = if interactive { 38.0 } else { 26.0 };
                (
                    r * tint + base * (1.0 - tint),
                    g * tint + base * (1.0 - tint),
                    b * tint + base * (1.0 - tint),
                )
            } else {
                p.key_off_bg
            };
            let fg = if slot.is_none() {
                p.fg_dim
            } else if lit {
                if lum * tint > 120.0 { (0.07, 0.07, 0.07) } else { (0.96, 0.96, 0.96) }
            } else {
                p.fg_dim
            };
            let border = if slot.is_none() {
                p.unmapped_bg
            } else if interactive {
                p.border
            } else {
                p.key_off_border
            };

            rounded_rect(cr, kx, ky, kw, kh, radius);
            cr.set_source_rgb(bg.0 / 255.0, bg.1 / 255.0, bg.2 / 255.0);
            cr.fill_preserve().ok();
            cr.set_source_rgb(border.0 / 255.0, border.1 / 255.0, border.2 / 255.0);
            cr.set_line_width(1.0);
            cr.stroke().ok();

            if !label.is_empty() {
                cr.select_font_face("Adwaita Sans", FontSlant::Normal, if label.len() <= 2 { FontWeight::Bold } else { FontWeight::Normal });
                cr.set_font_size(font_px);
                if let Ok(ext) = cr.text_extents(label) {
                    cr.set_source_rgb(fg.0 / 255.0, fg.1 / 255.0, fg.2 / 255.0);
                    cr.move_to(
                        kx + kw / 2.0 - (ext.x_bearing() + ext.width() / 2.0),
                        ky + kh / 2.0 - (ext.y_bearing() + ext.height() / 2.0),
                    );
                    let _ = cr.show_text(label);
                }
            }
        }
    }
}

fn adw_color_button(c: [u8; 3]) -> gtk::ColorDialogButton {
    gtk::ColorDialogButton::builder()
        .dialog(&gtk::ColorDialog::new())
        .rgba(&gdk::RGBA::new(c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0))
        .build()
}

fn backup_status(path: &std::path::Path) -> String {
    match std::fs::metadata(path) {
        Ok(m) => format!("Found ({} bytes)", m.len()),
        Err(_) => "Not found".into(),
    }
}

fn rounded_rect(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0);
    let p = std::f64::consts::PI;
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -p / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, p / 2.0);
    cr.arc(x + r, y + h - r, r, p / 2.0, p);
    cr.arc(x + r, y + r, r, p, 3.0 * p / 2.0);
    cr.close_path();
}

fn pat_rainbow(k: &KeyCap) -> [u8; 3] {
    hsv_to_rgb((k.x + k.w / 2.0) / 18.5, 1.0, 1.0)
}

fn pat_blue_purple(k: &KeyCap) -> [u8; 3] {
    let t = (k.x + k.w / 2.0) / 18.5;
    [(53.0 + 130.0 * t) as u8, (132.0 - 80.0 * t) as u8, 228]
}

fn pat_white(_: &KeyCap) -> [u8; 3] {
    [255, 255, 255]
}

fn key_at(x: f64, y: f64, unit: f64) -> Option<usize> {
    for cap in key_caps() {
        if x >= cap.x as f64 * unit
            && x <= (cap.x + cap.w) as f64 * unit
            && y >= cap.y as f64 * unit
            && y <= (cap.y + 1.0) as f64 * unit
        {
            return cap.slot;
        }
    }
    None
}

fn rgb_to_hsv(c: [u8; 3]) -> (f32, f32, f32) {
    let r = c[0] as f32 / 255.0;
    let g = c[1] as f32 / 255.0;
    let b = c[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if max == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    (h, if max == 0.0 { 0.0 } else { d / max }, max)
}

fn group(title: &str, desc: &str) -> adw::PreferencesGroup {
    adw::PreferencesGroup::builder()
        .title(title)
        .description(desc)
        .build()
}

fn build_pages(shared: &Shared, _app: &adw::Application) {
    // Sidebar
    let sidebar = shared.borrow().sidebar.clone();
    let section = adw::SidebarSection::new();
    for (i, (title, icon)) in [
        ("Lighting", "lightbulb-symbolic"),
        ("Per-Key Editor", "input-keyboard-symbolic"),
        ("Live Effects", "applications-graphics-symbolic"),
        ("Settings", "preferences-system-symbolic"),
    ]
    .iter()
    .enumerate()
    {
        section.append(adw::SidebarItem::builder().title(*title).icon_name(*icon).build());
        let _ = i;
    }
    sidebar.append(section);
    let s = shared.clone();
    sidebar.connect_activated(move |_, idx| s.borrow_mut().show_page(idx));

    let stack = shared.borrow().page_stack.clone();
    stack.add_named(&page_lighting(shared), Some("lighting"));
    stack.add_named(&page_per_key(shared), Some("perkey"));
    stack.add_named(&page_effects(shared), Some("effects"));
    stack.add_named(&page_settings(shared), Some("settings"));

    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .vexpand(true)
        .child(&stack)
        .build();
    shared.borrow().content_page.set_child(Some(&scroll));
    shared.borrow_mut().set_paint_color([40, 220, 70]);
    shared.borrow_mut().show_page(0);
    shared.borrow_mut().refresh_all();
}

fn page_header(title: &str, subtitle: &str) -> gtk::Box {
    let b = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .build();
    b.append(&gtk::Label::builder().label(title).css_classes(["title-1"]).halign(gtk::Align::Start).build());
    b.append(&gtk::Label::builder().label(subtitle).css_classes(["dim-label"]).halign(gtk::Align::Start).wrap(true).build());
    b
}

fn page_shell(title: &str, subtitle: &str, groups: &[adw::PreferencesGroup]) -> gtk::Widget {
    let b = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(18)
        .margin_top(24)
        .margin_bottom(24)
        .margin_start(24)
        .margin_end(24)
        .build();
    b.append(&page_header(title, subtitle));
    for g in groups {
        b.append(g);
    }
    b.upcast()
}

fn page_lighting(shared: &Shared) -> gtk::Widget {
    let mut groups: Vec<adw::PreferencesGroup> = Vec::new();

    // Profile cards
    let profiles = group("Onboard profiles", "Stored in keyboard memory");
    let mut rows = Vec::new();
    for i in 0..3 {
        let row = adw::ActionRow::builder().title(format!("Profile {}", i + 1)).build();
        let suffix = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).valign(gtk::Align::Center).build();
        let color = gtk::Label::builder().css_classes(["mono", "dim-label"]).label("#FF0000").build();
        let badge = gtk::Label::builder().css_classes(["status-pill", "status-ok"]).label("Active").build();
        suffix.append(&color);
        suffix.append(&badge);
        row.add_suffix(&suffix);
        row.set_activatable(true);
        let s = shared.clone();
        row.connect_activated(move |_| {
            if let Ok(mut a) = s.try_borrow_mut() {
                a.active_profile = i;
                a.profile_dirty = false;
                a.refresh_profile_cards();
                a.refresh_controls();
            }
        });
        profiles.add(&row);
        rows.push(ProfileRow { row, color, badge });
    }
    shared.borrow_mut().profile_rows = rows;
    groups.push(profiles);

    // Mode chips
    let modes = group("Lighting mode", "Hardware effects run on the keyboard itself (no CPU usage)");
    let flow = gtk::FlowBox::builder()
        .row_spacing(8)
        .column_spacing(8)
        .selection_mode(gtk::SelectionMode::None)
        .homogeneous(false)
        .build();
    let mut mode_buttons = Vec::new();
    for (_id, name) in LIGHTING_MODES.iter() {
        let btn = gtk::ToggleButton::builder().label(*name).css_classes(["mode-chip"]).build();
        flow.append(&btn);
        mode_buttons.push(btn);
    }
    for btn in &mode_buttons {
        let s = shared.clone();
        let all = mode_buttons.clone();
        btn.connect_toggled(move |b| {
            if !b.is_active() { return; }
            for other in &all {
                if other != b && other.is_active() { other.set_active(false); }
            }
            if let Ok(mut a) = s.try_borrow_mut() { a.mark_dirty(); }
        });
    }
    shared.borrow_mut().mode_buttons = mode_buttons;
    let mode_row = adw::ActionRow::new();
    mode_row.set_child(Some(&flow));
    modes.add(&mode_row);
    groups.push(modes);

    // Parameters
    let params = group("Effect parameters", "Applies to the selected profile");

    let bright_row = adw::ActionRow::builder().title("Brightness").build();
    let bright_box = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(4).valign(gtk::Align::Center).build();
    let mut bright_buttons = Vec::new();
    for i in 0..=MAX_BRIGHTNESS as usize {
        let btn = gtk::ToggleButton::builder().label(format!("{i}")).css_classes(["num-chip"]).build();
        bright_box.append(&btn);
        bright_buttons.push(btn);
    }
    for btn in &bright_buttons {
        let s = shared.clone();
        let all = bright_buttons.clone();
        btn.connect_toggled(move |b| {
            if !b.is_active() { return; }
            for other in &all {
                if other != b && other.is_active() { other.set_active(false); }
            }
            if let Ok(mut a) = s.try_borrow_mut() { a.mark_dirty(); }
        });
    }
    bright_row.add_suffix(&bright_box);
    params.add(&bright_row);
    shared.borrow_mut().brightness_buttons = bright_buttons;

    let speed_row = adw::ActionRow::builder().title("Speed").build();
    let speed_box = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(4).valign(gtk::Align::Center).build();
    let mut speed_buttons = Vec::new();
    for i in 1..=MAX_SPEED as usize {
        let btn = gtk::ToggleButton::builder().label(format!("{i}")).css_classes(["num-chip"]).build();
        speed_box.append(&btn);
        speed_buttons.push(btn);
    }
    for btn in &speed_buttons {
        let s = shared.clone();
        let all = speed_buttons.clone();
        btn.connect_toggled(move |b| {
            if !b.is_active() { return; }
            for other in &all {
                if other != b && other.is_active() { other.set_active(false); }
            }
            if let Ok(mut a) = s.try_borrow_mut() { a.mark_dirty(); }
        });
    }
    speed_row.add_suffix(&speed_box);
    params.add(&speed_row);
    shared.borrow_mut().speed_buttons = speed_buttons;

    let dir_row = adw::ActionRow::builder().title("Direction").build();
    let dir_box = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(4).valign(gtk::Align::Center).build();
    let mut dir_buttons = Vec::new();
    for name in ["Forward", "Reverse"] {
        let btn = gtk::ToggleButton::builder().label(name).build();
        dir_box.append(&btn);
        dir_buttons.push(btn);
    }
    for btn in &dir_buttons {
        let s = shared.clone();
        let all = dir_buttons.clone();
        btn.connect_toggled(move |b| {
            if !b.is_active() { return; }
            for other in &all {
                if other != b && other.is_active() { other.set_active(false); }
            }
            if let Ok(mut a) = s.try_borrow_mut() { a.mark_dirty(); }
        });
    }
    dir_row.add_suffix(&dir_box);
    params.add(&dir_row);
    shared.borrow_mut().direction_buttons = dir_buttons;

    let rainbow = adw::SwitchRow::builder()
        .title("Rainbow")
        .subtitle("Cycle hues automatically")
        .build();
    let s = shared.clone();
    rainbow.connect_active_notify(move |_| { if let Ok(mut a) = s.try_borrow_mut() { a.mark_dirty(); } });
    params.add(&rainbow);
    shared.borrow_mut().rainbow_switch = rainbow;

    let color_row = adw::ActionRow::builder().title("Effect color").subtitle("Used by solid-color modes").build();
    let color_btn = adw_color_button([255, 0, 0]);
    color_row.add_suffix(&color_btn);
    let s = shared.clone();
    color_btn.connect_rgba_notify(move |_| { if let Ok(mut a) = s.try_borrow_mut() { a.mark_dirty(); } });
    params.add(&color_row);
    shared.borrow_mut().color_button = color_btn;
    groups.push(params);

    // Apply row
    let apply_group = group("Write to keyboard", "Saves the edited profile into onboard memory");
    let apply_row = adw::ActionRow::new();
    let apply_box = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).valign(gtk::Align::Center).build();
    let apply_btn = gtk::Button::builder().label("Apply").css_classes(["suggested-action"]).build();
    let s = shared.clone();
    apply_btn.connect_clicked(move |_| s.borrow_mut().apply_profile());
    let dirty = gtk::Label::builder().css_classes(["dim-label", "small"]).build();
    let revert_btn = gtk::Button::with_label("Revert");
    let s = shared.clone();
    revert_btn.connect_clicked(move |_| {
        if let Ok(mut a) = s.try_borrow_mut() {
            a.profile_dirty = false;
            a.refresh_controls();
        }
    });
    apply_box.append(&apply_btn);
    apply_box.append(&revert_btn);
    apply_box.append(&dirty);
    apply_row.add_suffix(&apply_box);
    apply_group.add(&apply_row);
    shared.borrow_mut().apply_button = apply_btn;
    shared.borrow_mut().dirty_label = dirty;
    groups.push(apply_group);

    page_shell("Lighting", "Onboard lighting profiles stored in keyboard memory", &groups)
}

fn page_per_key(shared: &Shared) -> gtk::Widget {
    let mut groups: Vec<adw::PreferencesGroup> = Vec::new();

    // Keyboard canvas
    let kb_group = group("Keyboard matrix", "ANSI layout · click or drag to paint · right-click erases · dim keys are unmapped");
    let kb_row = adw::ActionRow::new();
    let key_draw = shared.borrow().key_draw.clone();
    let canvas_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .halign(gtk::Align::Center)
        .margin_top(12)
        .margin_bottom(12)
        .build();
    canvas_box.append(&key_draw);
    kb_row.set_child(Some(&canvas_box));
    kb_group.add(&kb_row);
    groups.push(kb_group);

    // Live toggle
    let live_group = group("Live editing", "Changes can be sent to the keyboard as you paint");
    let live_switch = adw::SwitchRow::builder()
        .title("Live keyboard updates")
        .subtitle("Send each change to the keyboard immediately")
        .active(true)
        .build();
    let s = shared.clone();
    live_switch.connect_active_notify(move |sw| { if let Ok(mut a) = s.try_borrow_mut() { a.live_edits = sw.is_active(); } });
    live_group.add(&live_switch);
    groups.push(live_group);

    // Apply group
    let apply = group("Apply to keyboard", "Writes the per-key LED table (command 0x0B)");
    let row = adw::ActionRow::new();
    let box_btns = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).valign(gtk::Align::Center).build();
    let write = gtk::Button::builder().label("Write to keyboard").css_classes(["suggested-action"]).build();
    let s = shared.clone();
    write.connect_clicked(move |_| {
        let a = s.borrow();
        a.send(DeviceCommand::WriteCustomLeds {
            leds: Box::new(a.custom_leds),
            switch_active: true,
        });
    });
    let read = gtk::Button::with_label("Read from keyboard");
    let s = shared.clone();
    read.connect_clicked(move |_| s.borrow().send(DeviceCommand::ReadCustomLeds));
    let fill = gtk::Button::with_label("Fill with color");
    let s = shared.clone();
    fill.connect_clicked(move |_| {
        let mut a = s.borrow_mut();
        let c = a.paint_color;
        a.custom_leds.fill(0);
        for slot in 0..NUM_SLOTS {
            a.custom_leds[slot * 3..slot * 3 + 3].copy_from_slice(&c);
        }
        a.redraw_keyboards();
        a.send_live();
    });
    let clear = gtk::Button::with_label("Clear all");
    let s = shared.clone();
    clear.connect_clicked(move |_| {
        let mut a = s.borrow_mut();
        a.custom_leds.fill(0);
        a.redraw_keyboards();
        a.send_live();
    });
    box_btns.append(&write);
    box_btns.append(&read);
    box_btns.append(&fill);
    box_btns.append(&clear);
    row.add_suffix(&box_btns);
    apply.add(&row);

    let switch_active = adw::SwitchRow::builder()
        .title("Also switch the active profile to Custom mode")
        .subtitle("Shows your colors immediately when writing")
        .active(true)
        .build();
    apply.add(&switch_active);

    let pat_row = adw::ActionRow::builder().title("Quick patterns").build();
    let pat_box = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).valign(gtk::Align::Center).build();
    let patterns: [(&str, fn(&KeyCap) -> [u8; 3]); 3] = [
        ("Rainbow by column", pat_rainbow),
        ("Blue-to-purple", pat_blue_purple),
        ("All white", pat_white),
    ];
    for (name, pat) in patterns {
        let btn = gtk::Button::with_label(name);
        let s = shared.clone();
        btn.connect_clicked(move |_| s.borrow_mut().apply_pattern(pat));
        pat_box.append(&btn);
    }
    pat_row.add_suffix(&pat_box);
    apply.add(&pat_row);
    groups.push(apply);

    // Paint color
    let color = group("Paint color", "Click a swatch or pick a custom color");
    let swatch_row = adw::ActionRow::new();
    let flow = gtk::FlowBox::builder().row_spacing(8).column_spacing(8).selection_mode(gtk::SelectionMode::None).build();
    let mut swatches = Vec::new();
    for (i, c) in SWATCHES.iter().enumerate() {
        let btn = gtk::ToggleButton::builder()
            .css_classes(["swatch", &format!("swatch-{i}")])
            .tooltip_text(&format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]))
            .build();
        let s = shared.clone();
        let color = *c;
        btn.connect_clicked(move |_| {
            if let Ok(mut a) = s.try_borrow_mut() {
                a.set_paint_color(color);
                for other in &a.swatch_buttons {
                    if other.is_active() { other.set_active(false); }
                }
                a.custom_swatch.set_active(false);
            }
        });
        flow.append(&btn);
        swatches.push(btn);
    }
    let custom_swatch = gtk::ToggleButton::builder().css_classes(["swatch", "swatch-custom"]).tooltip_text("Custom color").build();
    let custom_picker = adw_color_button([40, 220, 70]);
    let s = shared.clone();
    custom_picker.connect_rgba_notify(move |btn| {
        let rgba = btn.rgba();
        let c = [(rgba.red() * 255.0) as u8, (rgba.green() * 255.0) as u8, (rgba.blue() * 255.0) as u8];
        if let Ok(mut a) = s.try_borrow_mut() {
            a.set_paint_color(c);
            for other in &a.swatch_buttons {
                if other.is_active() { other.set_active(false); }
            }
        }
    });
    let custom_box = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(6).valign(gtk::Align::Center).build();
    custom_box.append(&custom_swatch);
    custom_box.append(&custom_picker);
    flow.append(&custom_box);
    swatch_row.set_child(Some(&flow));
    color.add(&swatch_row);

    for (title, scale) in [("Hue", &shared.borrow().h_scale), ("Saturation", &shared.borrow().s_scale), ("Value", &shared.borrow().v_scale)] {
        let row = adw::ActionRow::builder().title(title).build();
        scale.set_draw_value(true);
        scale.set_hexpand(true);
        row.add_suffix(scale);
        let s = shared.clone();
        scale.connect_value_changed(move |_| { if let Ok(mut a) = s.try_borrow_mut() { a.update_color_from_hsv(); } });
        color.add(&row);
    }
    {
        let mut a = shared.borrow_mut();
        a.swatch_buttons = swatches;
        a.custom_swatch = custom_swatch;
        a.custom_color_button = custom_picker;
    }
    groups.push(color);

    let w = page_shell("Per-Key Editor", "Paint individual keys and store them in the Custom mode table", &groups);

    // Wire keyboard drawing and pointer gestures
    let s = shared.clone();
    let preview = shared.borrow().preview_draw.clone();
    key_draw.set_draw_func(move |_, cr, _, _| {
        let a = s.borrow();
        a.draw_keyboard(cr, &a.custom_leds, true, EDITOR_UNIT);
    });
    let s = shared.clone();
    preview.set_draw_func(move |_, cr, _, _| {
        let a = s.borrow();
        let frame = a.preview_frame.clone().unwrap_or(a.custom_leds);
        a.draw_keyboard(cr, &frame, false, PREVIEW_UNIT);
    });

    for (button, erase) in [(1u32, false), (3u32, true)] {
        let drag = gtk::GestureDrag::new();
        drag.set_button(button);
        let s = shared.clone();
        drag.connect_drag_begin(move |_, x, y| {
            if let Ok(mut a) = s.try_borrow_mut() {
                a.paint_at(x, y, erase);
            }
        });
        let s = shared.clone();
        drag.connect_drag_update(move |g, ox, oy| {
            let Some((sx, sy)) = g.start_point() else { return };
            if let Ok(mut a) = s.try_borrow_mut() {
                a.paint_at(sx + ox, sy + oy, erase);
            }
        });
        key_draw.add_controller(drag);
    }

    w
}

fn page_effects(shared: &Shared) -> gtk::Widget {
    let mut groups: Vec<adw::PreferencesGroup> = Vec::new();

    let fx = group("Live effects", "RAM-only frame streaming (command 0x12); stored lighting untouched");
    let row = adw::ActionRow::new();
    let box_btns = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).valign(gtk::Align::Center).build();
    let mut effect_buttons = Vec::new();
    for kind in [EffectKind::Plasma, EffectKind::Fire, EffectKind::RainbowWave, EffectKind::Breathe] {
        let btn = gtk::Button::with_label(kind.label());
        let s = shared.clone();
        btn.connect_clicked(move |_| {
            let a = s.borrow();
            if a.running_effect == Some(kind) {
                a.send(DeviceCommand::StopEffect);
            } else {
                a.send(DeviceCommand::StartEffect {
                    kind,
                    color: a.paint_color,
                    path: None,
                });
            }
        });
        box_btns.append(&btn);
        effect_buttons.push((kind, btn));
    }
    let ba = gtk::Button::with_label("Play Bad Apple");
    let s = shared.clone();
    ba.connect_clicked(move |_| {
        let a = s.borrow();
        if a.running_effect == Some(EffectKind::BadApple) {
            a.send(DeviceCommand::StopEffect);
        } else {
            let path = PathBuf::from(&a.badapple_path);
            a.send(DeviceCommand::StartEffect {
                kind: EffectKind::BadApple,
                color: [255, 255, 255],
                path: Some(path),
            });
        }
    });
    box_btns.append(&ba);
    row.add_suffix(&box_btns);
    fx.add(&row);

    let status_row = adw::ActionRow::builder().title("Streaming").build();
    fx.add(&status_row);
    let status = status_row.clone();

    let ba_row = adw::ActionRow::builder().title("Bad Apple").build();
    fx.add(&ba_row);
    let ba_status = ba_row.clone();

    let path_row = adw::ActionRow::builder()
        .title("Bad Apple data")
        .subtitle(shared.borrow().badapple_path.clone())
        .build();
    fx.add(&path_row);
    groups.push(fx);

    let prev = group("Keyboard preview", "Live frames as sent to the keyboard");
    let prev_row = adw::ActionRow::new();
    let canvas_box = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).halign(gtk::Align::Center).margin_top(12).margin_bottom(12).build();
    canvas_box.append(&shared.borrow().preview_draw);
    prev_row.set_child(Some(&canvas_box));
    prev.add(&prev_row);
    groups.push(prev);

    {
        let mut a = shared.borrow_mut();
        a.effect_buttons = effect_buttons;
        a.ba_button = ba;
        a.effect_status = status;
        a.ba_status = ba_status;
    }

    page_shell("Live Effects", "Live frame streaming to RAM (command 0x12). Stored lighting is left untouched.", &groups)
}

fn page_settings(shared: &Shared) -> gtk::Widget {
    let mut groups: Vec<adw::PreferencesGroup> = Vec::new();

    // Connection
    let conn = group("Connection", "Evision vendor HID over hidraw");
    let status_row = adw::ActionRow::builder().title("Status").build();
    let status_lbl = gtk::Label::builder().css_classes(["dim-label"]).halign(gtk::Align::End).wrap(true).build();
    status_row.add_suffix(&status_lbl);
    conn.add(&status_row);
    let proto_row = adw::ActionRow::builder().title("Protocol").subtitle("Evision vendor HID · USB 3299:4E5A · HID interface 1 · report 0x04").build();
    conn.add(&proto_row);
    let btn_row = adw::ActionRow::new();
    let btns = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).valign(gtk::Align::Center).build();
    for (label, cmd) in [
        ("Connect hardware", Some(DeviceCommand::ConnectHardware)),
        ("Use mock keyboard", Some(DeviceCommand::ConnectMock)),
        ("Reload from keyboard", Some(DeviceCommand::ReadConfig)),
        ("Disconnect", Some(DeviceCommand::Disconnect)),
    ] {
        let btn = gtk::Button::with_label(label);
        if let Some(cmd) = cmd {
            let s = shared.clone();
            btn.connect_clicked(move |_| s.borrow().send(cmd.clone()));
        }
        btns.append(&btn);
    }
    btn_row.add_suffix(&btns);
    conn.add(&btn_row);
    groups.push(conn);

    // Backup restore
    let backup = group("Restore saved lighting", "Writes backup files from bad-apple-keyboard back to the keyboard; files are never modified");
    let cfg_row = adw::ActionRow::builder().title("backup_config.bin").build();
    let cfg_lbl = gtk::Label::builder().css_classes(["dim-label"]).halign(gtk::Align::End).build();
    cfg_row.add_suffix(&cfg_lbl);
    backup.add(&cfg_row);
    let cus_row = adw::ActionRow::builder().title("backup_custom.bin").build();
    let cus_lbl = gtk::Label::builder().css_classes(["dim-label"]).halign(gtk::Align::End).build();
    cus_row.add_suffix(&cus_lbl);
    backup.add(&cus_row);
    let restore_row = adw::ActionRow::new();
    let restore_btn = gtk::Button::with_label("Restore");
    let s = shared.clone();
    restore_btn.connect_clicked(move |_| {
        let mut a = s.borrow_mut();
        if !a.restore_confirm {
            a.restore_confirm = true;
            a.refresh_settings();
            return;
        }
        a.restore_confirm = false;
        a.send(DeviceCommand::RestoreBackup {
            config: Some(PathBuf::from(BACKUP_CONFIG)),
            custom: Some(PathBuf::from(BACKUP_CUSTOM)),
        });
        a.refresh_settings();
    });
    restore_row.add_suffix(&restore_btn);
    backup.add(&restore_row);
    groups.push(backup);

    // Appearance
    let appearance = group("Appearance", "Follows GNOME color-scheme and accent-color via libadwaita");
    let row = adw::ActionRow::builder().title("Color scheme").build();
    let box_btns = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).valign(gtk::Align::Center).build();
    for (label, scheme) in [
        ("System", adw::ColorScheme::Default),
        ("Light", adw::ColorScheme::ForceLight),
        ("Dark", adw::ColorScheme::ForceDark),
    ] {
        let btn = gtk::Button::with_label(label);
        btn.connect_clicked(move |_| adw::StyleManager::default().set_color_scheme(scheme));
        box_btns.append(&btn);
    }
    row.add_suffix(&box_btns);
    appearance.add(&row);
    groups.push(appearance);

    // About / safety
    let about = group("About", "Protocol and safety notes");
    for (k, v) in [
        ("Application", "GK630K RGB Control 0.1.0 (GTK4 / libadwaita)"),
        ("Protocol source", "bad-apple-keyboard research (Evision V2 over hidraw)"),
        ("Fonts", "Adwaita Sans · Adwaita Mono"),
    ] {
        let r = adw::ActionRow::builder().title(k).build();
        let l = gtk::Label::builder().label(v).css_classes(["dim-label"]).halign(gtk::Align::End).wrap(true).build();
        r.add_suffix(&l);
        about.add(&r);
    }
    let safety = adw::ActionRow::builder()
        .title("Safety")
        .subtitle("Only one process may write to the keyboard at a time. Stop mpv's rgb-keyboard VO and the pause daemon before live effects or profile edits. Streaming uses RAM only and restores stored lighting on stop.")
        .subtitle_lines(4)
        .build();
    about.add(&safety);
    groups.push(about);

    {
        let mut a = shared.borrow_mut();
        a.connection_status = status_lbl;
        a.backup_config_label = cfg_lbl;
        a.backup_custom_label = cus_lbl;
        a.restore_button = restore_btn;
    }

    page_shell("Settings", "Device connection, saved lighting backups and appearance", &groups)
}
