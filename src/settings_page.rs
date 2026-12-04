//! The Settings page, from the Settings mockup: a liquid side nav with the
//! mockup's 16 sections, and cards of rows (title + description on the left,
//! a control on the right). Every section has real settings where Lumox
//! supports them; features that don't exist yet say "Coming soon".

use std::f32::consts::TAU;

use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Id, Layout, Pos2, Rect, RichText,
    Sense, Stroke, StrokeKind, Vec2,
};

use crate::filter_lists::{self, Status};
use crate::newtab::ENGINES;
use crate::pages::{self, PageKind, MUTED, PAGE_TEXT};
use crate::settings::Settings;
use crate::sidebar::Panel as SidePanel;
use crate::ui::{semibold, with_alpha, PALETTES, RIM, TEXT};

/// The mockup's sections, in its order.
const SECTIONS: [&str; 17] = [
    "You and sync",
    "Autofill and passwords",
    "Privacy and security",
    "Performance",
    "Appearance",
    "Built-in extensions",
    "User scripts",
    "Search engine",
    "Default browser",
    "On startup",
    "Languages",
    "Downloads",
    "Accessibility",
    "System",
    "Reset settings",
    "Extensions",
    "About",
];

/// Words that find each section from the search box (besides its name).
const KEYWORDS: [&str; 17] = [
    "profile sync account import name",
    "password autofill vault generator payment address",
    "privacy cookies clear browsing data cleaner shields site data close",
    "performance memory freeze tab ram cpu saver limit",
    "theme colour color rim glow motion glass blur tab layout tab switch transition animation",
    "ad block adblock tracker filter easylist easyprivacy fanboy acceptable custom pop-up popup smooth scroll neon controls miner crypto dark mode cookie banner tracking link cleaner zapper element colour color picker eyedropper",
    "user scripts greasemonkey tampermonkey userscript javascript",
    "search engine duckduckgo google bing brave keyword shortcut custom",
    "default browser",
    "startup start continue session page",
    "language spell translate",
    "download location folder",
    "accessibility zoom motion focus site zoom",
    "system cpu priority proxy hardware acceleration update version app links mailto",
    "reset defaults restore",
    "extensions",
    "about version servo licence license credits welcome error log logging diagnostics bug report",
];

#[derive(Default)]
pub struct SettingsPage {
    section: usize,
    previous: usize,
    search: String,
    /// Open custom-filters editor (with its draft text).
    custom_editor: Option<String>,
    confirm_reset: bool,
    /// The user script being edited.
    script_edit: Option<usize>,
    script_note: Option<String>,
    /// "Install from address": what's typed, and the download in progress.
    script_url: String,
    script_fetch: Option<
        std::sync::Arc<std::sync::Mutex<Option<Result<crate::settings::UserScriptEntry, String>>>>,
    >,
    /// You and sync: the profile list and its dialogs.
    prof: ProfilesUi,
    /// You and sync: the profile PIN and its dialogs.
    pin: PinUi,
    /// New search engine being typed: name, keyword, address.
    engine_draft: [String; 3],
    engine_error: Option<String>,
}

/// Settings › You and sync: profiles.
#[derive(Default)]
struct ProfilesUi {
    book: Option<crate::storage::ProfileBook>,
    loaded_at: f64,
    /// Folder sizes (by profile folder), filled in by a worker thread.
    sizes: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, u64>>>,
    sized_at: f64,
    editor: Option<ProfileEditor>,
    /// The profile (folder) waiting for "Delete profile".
    deleting: Option<String>,
    /// What just happened, or what went wrong.
    note: Option<String>,
    /// Deleting a profile with a PIN: its PIN as typed, and what went wrong.
    delete_pin: String,
    delete_error: Option<String>,
    /// Messages from worker threads (desktop shortcuts).
    worker_note: std::sync::Arc<std::sync::Mutex<Option<String>>>,
}

/// Settings › You and sync › Lock this profile with a PIN.
#[derive(Default)]
struct PinUi {
    lock: Option<crate::profile_lock::LockFile>,
    loaded_at: f64,
    dialog: Option<PinDialog>,
    /// What just happened.
    note: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Default)]
enum PinKind {
    /// Turn the PIN on: the PIN, then a way back in.
    #[default]
    Set,
    Change,
    Ways,
    Off,
}

#[derive(Default)]
struct PinDialog {
    kind: PinKind,
    step: u8,
    old: String,
    p1: String,
    p2: String,
    /// 0: recovery password, 1: authenticator app.
    tab: usize,
    r1: String,
    r2: String,
    /// A new authenticator secret being set up, and the code typed for it.
    secret: Vec<u8>,
    code: String,
    /// Ways dialog: remove the recovery password / the authenticator.
    drop_recovery: bool,
    drop_totp: bool,
    error: Option<String>,
}

impl PinDialog {
    fn new(kind: PinKind) -> Self {
        Self {
            kind,
            secret: crate::profile_lock::new_totp_secret(),
            ..Default::default()
        }
    }
}

struct ProfileEditor {
    /// None: a new profile.
    dir: Option<String>,
    name: String,
    color: u8,
    shortcut: bool,
    copy_bookmarks: bool,
}

pub enum SettingsAction {
    SignOutEverywhere,
    /// Lock this profile now.
    LockNow,
    /// The profile key changed: save both vaults again.
    ResealVaults,
    /// LICENSE, BRAND, THIRD-PARTY-NOTICES or PRIVACY.
    OpenLegal(&'static str),
    OpenProfile(String),
    NewWindow(String),
    OpenPanel(SidePanel),
    ShowWelcome,
    OpenPage(PageKind),
    OpenPasswords,
    CheckUpdates,
}

impl SettingsPage {
    /// The profile locked: forget anything typed into PIN dialogs.
    pub fn forget_secrets(&mut self) {
        self.pin = PinUi::default();
        self.prof.delete_pin.clear();
        self.prof.deleting = None;
    }

    /// Open the "Set a PIN" dialog (the ⋮ menu's Lock, without a PIN).
    pub fn start_pin_setup(&mut self) {
        self.pin.lock = None;
        self.pin.note = None;
        if !crate::profile_lock::LockFile::load().has_pin() {
            self.pin.dialog = Some(PinDialog::new(PinKind::Set));
        }
    }

    pub fn open_section(&mut self, name: &str) {
        if let Some(i) = SECTIONS.iter().position(|s| *s == name) {
            self.go(i);
        }
    }

    fn go(&mut self, i: usize) {
        if i != self.section {
            self.previous = self.section;
            self.section = i;
            self.confirm_reset = false;
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        area: Rect,
        settings: &mut Settings,
    ) -> (bool, Option<SettingsAction>) {
        let mut close = false;
        let mut action = None;
        pages::page(ctx, "lumox_settings_page", area, |ui, page| {
            let painter = ui.painter().clone();
            let pad = 28.0;
            let top = page.top() + 18.0;
            pages::title(
                &painter,
                pos2(page.left() + pad, top + 21.0),
                "Settings",
                20.0,
            );
            let search = Rect::from_min_size(
                pos2(page.left() + pad + 292.0, top),
                vec2((page.width() - 420.0).clamp(220.0, 560.0), 42.0),
            );
            let before = self.search.clone();
            pages::beam_search(
                ui,
                search,
                "lumox_settings_search",
                &mut self.search,
                "Search settings",
            );
            let close_rect = Rect::from_center_size(
                pos2(page.right() - pad - 14.0, top + 21.0),
                Vec2::splat(32.0),
            );
            let close_r = ui
                .interact(close_rect, Id::new("lumox_settings_close"), Sense::click())
                .on_hover_text("Close (Esc)");
            painter.text(
                close_rect.center(),
                Align2::CENTER_CENTER,
                "×",
                FontId::proportional(18.0),
                if close_r.hovered() { TEXT } else { MUTED },
            );
            let editing = self.custom_editor.is_some();
            if close_r.clicked() || (!editing && ui.input(|i| i.key_pressed(egui::Key::Escape))) {
                close = true;
            }

            // Search jumps to the first section whose name or keywords match.
            if self.search != before && !self.search.trim().is_empty() {
                let q = self.search.to_lowercase();
                if let Some(i) = (0..SECTIONS.len()).find(|&i| {
                    SECTIONS[i].to_lowercase().contains(q.trim()) || KEYWORDS[i].contains(q.trim())
                }) {
                    self.go(i);
                }
            }

            let nav_h = (page.bottom() - 16.0 - (top + 72.0)).min(42.0 * SECTIONS.len() as f32);
            let nav = Rect::from_min_size(pos2(page.left() + pad, top + 72.0), vec2(268.0, nav_h));
            let items: Vec<(String, String)> = SECTIONS
                .iter()
                .map(|s| (s.to_string(), String::new()))
                .collect();
            if let Some(i) = pages::side_nav(
                ui,
                "lumox_settings_nav",
                nav,
                &items,
                self.section,
                section_icon,
            ) {
                self.go(i);
            }

            let main = Rect::from_min_max(
                pos2(nav.right() + 32.0, top + 66.0),
                pos2(
                    (nav.right() + 32.0 + 860.0).min(page.right() - pad),
                    page.bottom() - 16.0,
                ),
            );
            // Each section slides in (from below going down the list, from above going up).
            let appear = ui.ctx().animate_value_with_time(
                Id::new("lumox_settings_appear"),
                self.section as f32,
                0.4,
            );
            let dir = if self.section >= self.previous {
                1.0
            } else {
                -1.0
            };
            let progress = 1.0 - ((self.section as f32 - appear).abs()).min(1.0);
            let offset = (1.0 - progress) * 32.0 * dir;
            let main = main.translate(vec2(0.0, offset));
            ui.scope_builder(egui::UiBuilder::new().max_rect(main), |ui| {
                ui.set_opacity(0.35 + 0.65 * progress);
                ui.spacing_mut().item_spacing = vec2(10.0, 16.0);
                ui.label(
                    RichText::new(SECTIONS[self.section])
                        .size(26.0)
                        .family(semibold())
                        .color(PAGE_TEXT),
                );
                crate::pages::neon_scroll(
                    ui,
                    ("lumox_settings_scroll", self.section),
                    None,
                    |ui| {
                        if let Some(a) = self.section_body(ui, settings) {
                            action = Some(a);
                        }
                        ui.add_space(24.0);
                    },
                );
            });

            if self.custom_editor.is_some() {
                self.custom_filters_editor(ui, page, settings);
            }
        });
        (close, action)
    }

    fn section_body(&mut self, ui: &mut egui::Ui, s: &mut Settings) -> Option<SettingsAction> {
        let mut action = None;
        match SECTIONS[self.section] {
            "You and sync" => {
                action = self.profiles_section(ui);
                ui.add_space(14.0);
                if crate::storage::mode() != crate::storage::Mode::Guest {
                    if let Some(a) = self.pin_section(ui) {
                        action = Some(a);
                    }
                    ui.add_space(14.0);
                }
                if crate::storage::mode() == crate::storage::Mode::Normal {
                    let keyed = crate::vault::profile_key().is_some();
                    card(ui, |ui| {
                        toggle_row(
                            ui,
                            "Cookie vault",
                            if s.clear_on_exit {
                                "Off while \"Clear cookies and site data when you close Lumox\" is on (Privacy and security)"
                            } else if keyed {
                                "Keeps you signed in to sites between restarts. Saved encrypted with your PIN and Windows account, every few minutes and when Lumox closes"
                            } else {
                                "Keeps you signed in to sites between restarts. Saved encrypted with your Windows account, every few minutes and when Lumox closes"
                            },
                            "lumox_set_cookie_vault",
                            &mut s.cookie_vault,
                            false,
                        );
                        row(
                            ui,
                            "Sign out everywhere",
                            "Clears this profile's cookies now and deletes the saved ones",
                            true,
                            |ui| {
                                if pill(ui, "Sign out", true) {
                                    action = Some(SettingsAction::SignOutEverywhere);
                                }
                            },
                        );
                    });
                    ui.add_space(14.0);
                }
                card(ui, |ui| {
                    row(
                        ui,
                        "Sync",
                        "Bookmarks, passwords and settings on all your devices",
                        false,
                        soon,
                    );
                    let into = crate::storage::look().0;
                    row(
                        ui,
                        "Import bookmarks",
                        &format!("From Chrome or Edge on this PC, into {into}"),
                        true,
                        |ui| {
                            if pill(ui, "Import…", true) {
                                action = Some(SettingsAction::OpenPage(PageKind::Bookmarks));
                            }
                        },
                    );
                });
            }
            "Autofill and passwords" => {
                card(ui, |ui| {
                    row(
                        ui,
                        "Password manager",
                        "Saved passwords, encrypted with your Windows account",
                        false,
                        |ui| {
                            if pill(ui, "Open", true) {
                                action = Some(SettingsAction::OpenPasswords);
                            }
                        },
                    );
                    toggle_row(
                        ui,
                        "Offer to save passwords",
                        "Asks after you sign in on a site",
                        "lumox_set_offerpw",
                        &mut s.offer_passwords,
                        false,
                    );
                    toggle_row(
                        ui,
                        "Fill in saved passwords",
                        "On https sign-in pages",
                        "lumox_set_autofill",
                        &mut s.autofill,
                        false,
                    );
                    row(
                        ui,
                        "Payment methods",
                        "Saved cards live in the password manager's Cards tab",
                        false,
                        |ui| {
                            ui.label(
                                egui::RichText::new("Password manager › Cards")
                                    .size(12.5)
                                    .color(egui::Color32::from_rgb(196, 181, 253)),
                            );
                        },
                    );
                    row(
                        ui,
                        "Addresses and more",
                        "Fill in forms with saved addresses",
                        true,
                        soon,
                    );
                });
            }
            "Privacy and security" => {
                card(ui, |ui| {
                    row(
                        ui,
                        "Clear browsing data",
                        "Cache, cookies, site storage and history",
                        false,
                        |ui| {
                            if pill(ui, "Open Cleaner", true) {
                                action = Some(SettingsAction::OpenPanel(SidePanel::Cleaner));
                            }
                        },
                    );
                    toggle_row(
                        ui,
                        "Clear cookies and site data when you close Lumox",
                        "Signs you out of most sites",
                        "lumox_set_clearexit",
                        &mut s.clear_on_exit,
                        false,
                    );
                    row(
                        ui,
                        "Shields",
                        "Ad, tracker and crypto-miner blocking counters",
                        false,
                        |ui| {
                            if pill(ui, "Open Shields", true) {
                                action = Some(SettingsAction::OpenPanel(SidePanel::Shields));
                            }
                        },
                    );
                    let remembered = s.site_permissions.len();
                    let sub = if remembered == 0 {
                        "Sites ask before using your camera, microphone, location or notifications"
                            .to_string()
                    } else {
                        format!(
                            "{remembered} remembered choice{}",
                            if remembered == 1 { "" } else { "s" }
                        )
                    };
                    row(ui, "Site permissions", &sub, false, |ui| {
                        if pill(ui, "Reset all", remembered > 0) {
                            s.site_permissions.clear();
                        }
                    });
                    let mut forget = None;
                    for (k, (site, feature, allowed)) in s.site_permissions.iter().enumerate() {
                        let title = format!("{site} · {feature}");
                        row(
                            ui,
                            &title,
                            if *allowed { "Allowed" } else { "Blocked" },
                            false,
                            |ui| {
                                ui.push_id(("lumox_perm", k), |ui| {
                                    if pill(ui, "Forget", true) {
                                        forget = Some(k);
                                    }
                                });
                            },
                        );
                    }
                    if let Some(k) = forget {
                        s.site_permissions.remove(k);
                    }
                    row(
                        ui,
                        "Send a \"Do Not Track\" request",
                        "Ask sites not to track you",
                        true,
                        soon,
                    );
                });
            }
            "Performance" => {
                card(ui, |ui| {
                    toggle_row(
                        ui,
                        "Efficiency mode",
                        "Lightest Lumox: animations off, idle tabs freeze after 5 min, low CPU priority",
                        "lumox_set_efficiency",
                        &mut s.efficiency,
                        false,
                    );
                    let battery_sub = if crate::system::on_battery() && s.battery_saver {
                        "On battery now: Efficiency mode is on"
                    } else {
                        "Turns on Efficiency mode while your laptop is unplugged"
                    };
                    toggle_row(
                        ui,
                        "Battery saver",
                        battery_sub,
                        "lumox_set_battery",
                        &mut s.battery_saver,
                        false,
                    );
                    toggle_row(
                        ui,
                        "Free memory when Windows runs low",
                        "Freezes the least-used background tabs when memory is over 85% full",
                        "lumox_set_mempressure",
                        &mut s.memory_pressure,
                        false,
                    );
                    row(
                        ui,
                        "Never freeze these sites",
                        "Comma-separated, e.g. music.youtube.com, discord.com · pinned tabs never freeze",
                        false,
                        |ui| {
                            text_field(
                                ui,
                                "lumox_set_never_freeze",
                                &mut s.never_freeze,
                                "site.com, other.com",
                                260.0,
                            );
                        },
                    );
                    toggle_row(
                        ui,
                        "Freeze idle tabs",
                        "Unload background tabs to free memory; they reload when opened",
                        "lumox_set_freeze",
                        &mut s.auto_freeze,
                        false,
                    );
                    let on = s.auto_freeze;
                    row(
                        ui,
                        "Freeze after",
                        "Minutes a background tab must sit unused",
                        false,
                        |ui| {
                            ui.add_enabled_ui(on, |ui| {
                                pages::neon_slider_u32(
                                    ui,
                                    "lumox_set_freeze_min",
                                    &mut s.freeze_after_minutes,
                                    1,
                                    60,
                                    220.0,
                                    " min",
                                );
                            });
                        },
                    );
                    toggle_row(
                        ui,
                        "RAM saver",
                        "Keep only a limited number of tabs loaded",
                        "lumox_set_ram",
                        &mut s.tab_limit_enabled,
                        false,
                    );
                    let on = s.tab_limit_enabled;
                    row(
                        ui,
                        "Loaded tab limit",
                        "Least-used tabs beyond this are frozen",
                        false,
                        |ui| {
                            ui.add_enabled_ui(on, |ui| {
                                pages::neon_slider_u32(
                                    ui,
                                    "lumox_set_tablimit",
                                    &mut s.tab_limit,
                                    2,
                                    30,
                                    220.0,
                                    " tabs",
                                );
                            });
                        },
                    );
                    toggle_row(
                        ui,
                        "CPU limiter",
                        "Run Lumox at lower priority so games and apps come first",
                        "lumox_set_cpu",
                        &mut s.low_cpu_priority,
                        true,
                    );
                });
            }
            "Appearance" => {
                card(ui, |ui| {
                    row(
                        ui,
                        "Theme",
                        "Black blends the browser into the page edges",
                        false,
                        |ui| {
                            if let Some(i) = pages::segmented(
                                ui,
                                "lumox_set_theme",
                                &["Black", "Midnight", "Graphite"],
                                s.theme as usize,
                                &[true, true, true],
                            ) {
                                s.theme = i as u8;
                            }
                        },
                    );
                    row(
                        ui,
                        "Rim colours",
                        "Edge light on tabs, address bar and focused controls",
                        false,
                        |ui| {
                            for i in (0..PALETTES.len()).rev() {
                                if swatch(ui, i, s.palette as usize == i).clicked() {
                                    s.palette = i as u8;
                                }
                            }
                        },
                    );
                    row(
                        ui,
                        "Glow intensity",
                        "How far the neon bleeds past each rim",
                        false,
                        |ui| {
                            // 70 on the slider is Lumox's standard glow (as in the mockup).
                            let mut pct = (s.glow * 70.0).round().clamp(0.0, 100.0) as u32;
                            if pages::neon_slider_u32(
                                ui,
                                "lumox_set_glow",
                                &mut pct,
                                0,
                                100,
                                220.0,
                                "",
                            ) {
                                s.glow = pct as f32 / 70.0;
                            }
                        },
                    );
                    row(
                        ui,
                        "Motion",
                        "Fluid uses spring physics; Reduced slows it; Off stops it",
                        false,
                        |ui| {
                            if let Some(i) = pages::segmented(
                                ui,
                                "lumox_set_motion",
                                &["Fluid", "Reduced", "Off"],
                                s.motion as usize,
                                &[true, true, true],
                            ) {
                                s.motion = i as u8;
                            }
                        },
                    );
                    row(
                        ui,
                        "Glass blur",
                        "Frosting on menus and pop-ups",
                        false,
                        |ui| {
                            pages::neon_slider_u32(
                                ui,
                                "lumox_set_glass",
                                &mut s.glass_blur,
                                0,
                                48,
                                220.0,
                                "",
                            );
                        },
                    );
                    row(
                        ui,
                        "Tab layout",
                        "Horizontal strip or a vertical sidebar",
                        true,
                        |ui| {
                            if let Some(i) = pages::segmented(
                                ui,
                                "lumox_set_tabs",
                                &["Horizontal", "Vertical"],
                                s.vertical_tabs as usize,
                                &[true, true],
                            ) {
                                s.vertical_tabs = i == 1;
                            }
                        },
                    );
                });
                ui.add_space(14.0);
                card(ui, |ui| {
                    row(
                        ui,
                        "Tab switch",
                        "How the page changes when you switch tabs (follows Reduce motion)",
                        true,
                        |ui| {
                            if let Some(i) = pages::segmented(
                                ui,
                                "lumox_set_tab_transition",
                                &["Off", "Fade", "Logo"],
                                s.tab_transition.min(2) as usize,
                                &[true, true, true],
                            ) {
                                s.tab_transition = i as u8;
                            }
                        },
                    );
                });
            }
            "Built-in extensions" => {
                card(ui, |ui| {
                    toggle_row(
                        ui,
                        "Ad and tracker blocking",
                        "Uses the same filter lists as Adblock Plus",
                        "lumox_set_ads",
                        &mut s.block_ads,
                        true,
                    );
                    // The list chips belong to the row above: no divider between
                    // them, and even space above and below.
                    ui.add_space(-4.0);
                    let enabled = s.block_ads;
                    ui.add_enabled_ui(enabled, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                            chip(ui, "EasyList", &mut s.list_easylist, None);
                            chip(ui, "EasyPrivacy", &mut s.list_easyprivacy, None);
                            let annoy = s
                                .list_annoyances
                                .then(|| filter_lists::ensure(filter_lists::ANNOYANCES));
                            chip(ui, "Fanboy's Annoyances", &mut s.list_annoyances, annoy);
                            let aa = s
                                .list_acceptable_ads
                                .then(|| filter_lists::ensure(filter_lists::ACCEPTABLE_ADS));
                            chip(ui, "Acceptable Ads", &mut s.list_acceptable_ads, aa);
                            let mut open = false;
                            chip(ui, "+ Custom filters", &mut open, None);
                            if open {
                                self.custom_editor = Some(filter_lists::custom());
                            }
                        });
                    });
                    ui.add_space(16.0);
                    divider(ui);
                    toggle_row(
                        ui,
                        "Crypto-mining protection",
                        "Blocks scripts that use your CPU to mine cryptocurrency",
                        "lumox_set_miners",
                        &mut s.block_miners,
                        true,
                    );
                });
                card(ui, |ui| {
                    toggle_row(
                        ui,
                        "Pop-up blocking",
                        "Stops pop-ups, pop-unders and redirect tabs",
                        "lumox_set_pops",
                        &mut s.block_popups,
                        false,
                    );
                    let on = s.block_popups;
                    row(
                        ui,
                        "Blocking level",
                        "Strict also catches pop-ups opened by clicks on the page",
                        true,
                        |ui| {
                            ui.add_enabled_ui(on, |ui| {
                                if let Some(i) = pages::segmented(
                                    ui,
                                    "lumox_set_poplevel",
                                    &["Standard", "Strict"],
                                    s.popup_level as usize,
                                    &[true, true],
                                ) {
                                    s.popup_level = i as u8;
                                }
                            });
                        },
                    );
                });
                card(ui, |ui| {
                    toggle_row(
                        ui,
                        "Smooth scrolling",
                        "Eased mouse-wheel scrolling, with SmoothScroll-style defaults",
                        "lumox_set_smooth",
                        &mut s.smooth_scroll,
                        false,
                    );
                    let on = s.smooth_scroll;
                    row(ui, "Step size", "", false, |ui| {
                        ui.add_enabled_ui(on, |ui| {
                            pages::neon_slider_u32(
                                ui,
                                "lumox_set_step",
                                &mut s.smooth_step,
                                20,
                                300,
                                220.0,
                                " px",
                            );
                        });
                    });
                    row(ui, "Animation time", "", false, |ui| {
                        ui.add_enabled_ui(on, |ui| {
                            pages::neon_slider_u32(
                                ui,
                                "lumox_set_time",
                                &mut s.smooth_time,
                                100,
                                1000,
                                220.0,
                                " ms",
                            );
                        });
                    });
                    let mut accel = s.smooth_accel;
                    row(ui, "Acceleration on fast scroll", "", true, |ui| {
                        if pill(ui, "Reset to defaults", on) {
                            s.smooth_step = 100;
                            s.smooth_time = 400;
                            s.smooth_accel = true;
                            accel = true;
                        }
                        ui.add_space(8.0);
                        ui.add_enabled_ui(on, |ui| {
                            let r = alloc_toggle(ui);
                            if crate::extensions_page::toggle(ui, r, "lumox_set_accel", accel)
                                .clicked()
                            {
                                accel = !accel;
                            }
                        });
                    });
                    s.smooth_accel = accel;
                });
                card(ui, |ui| {
                    toggle_row(
                        ui,
                        "Neon controls on plain pages",
                        "Restyles unstyled buttons, inputs, checkboxes and sliders with the liquid-glass look. Pages with their own styling are left alone.",
                        "lumox_set_neon",
                        &mut s.neon_controls,
                        true,
                    );
                });
                card(ui, |ui| {
                    toggle_row(
                        ui,
                        "Dark mode for every site",
                        "Gives light sites a dark palette. Sites that are already dark are left alone.",
                        "lumox_set_dark",
                        &mut s.dark_mode,
                        false,
                    );
                    row(
                        ui,
                        "Keep these sites light",
                        "Comma-separated, e.g. maps.example.com, docs.example.com",
                        false,
                        |ui| {
                            text_field(
                                ui,
                                "lumox_set_dark_off",
                                &mut s.dark_off_sites,
                                "site.com, other.com",
                                260.0,
                            );
                        },
                    );
                    toggle_row(
                        ui,
                        "Cookie banner blocker (Shields)",
                        "Clicks \"reject\" or \"only necessary\" where a banner offers it, and hides the rest",
                        "lumox_set_cookies",
                        &mut s.block_cookie_banners,
                        false,
                    );
                    toggle_row(
                        ui,
                        "Tracking link cleaner (Shields)",
                        "Removes utm_, fbclid, gclid and similar from addresses, and skips redirect wrappers",
                        "lumox_set_links",
                        &mut s.clean_links,
                        false,
                    );
                    toggle_row(
                        ui,
                        "Colour picker",
                        "Right-click a page › Pick a colour…, or Ctrl+K › Pick a colour",
                        "lumox_set_picker",
                        &mut s.color_picker,
                        false,
                    );
                    toggle_row(
                        ui,
                        "Element zapper",
                        "Right-click a page › Hide an element… · hidden elements stay hidden on that site",
                        "lumox_set_zapper",
                        &mut s.zapper,
                        s.zapped.is_empty(),
                    );
                    let mut forget = None;
                    let total = s.zapped.len();
                    for (k, (host, sel)) in s.zapped.iter().enumerate() {
                        let title = host.clone();
                        let sub = crate::ui::truncate(sel, 60);
                        ui.push_id(("lumox_zapped", k), |ui| {
                            row(ui, &title, &sub, k + 1 == total, |ui| {
                                if pill(ui, "Show again", true) {
                                    forget = Some(k);
                                }
                            });
                        });
                    }
                    if let Some(k) = forget {
                        s.zapped.remove(k);
                    }
                });
                note(ui, "Pop-up blocking, neon controls, dark mode and the zapper apply to pages you load after changing them.");
            }
            "User scripts" => {
                card(ui, |ui| {
                    toggle_row(
                        ui,
                        "User scripts",
                        "Run your own JavaScript on the sites you choose. GM_addStyle, GM_setValue and GM_getValue work; other GM_ functions don't.",
                        "lumox_set_us",
                        &mut s.user_scripts_on,
                        false,
                    );
                    row(
                        ui,
                        "Add a script",
                        "Write one, or import a .user.js file from Greasy Fork or OpenUserJS",
                        true,
                        |ui| {
                            if pill(ui, "Import .user.js", true) {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("User script", &["js"])
                                    .set_title("Import a user script")
                                    .pick_file()
                                {
                                    match std::fs::read_to_string(&path) {
                                        Ok(text) => {
                                            s.user_scripts.push(crate::userscripts::parse(&text));
                                            self.script_edit = Some(s.user_scripts.len() - 1);
                                            self.script_note = None;
                                        }
                                        Err(e) => {
                                            self.script_note =
                                                Some(format!("Couldn't read it: {e}"))
                                        }
                                    }
                                }
                            }
                            if pill(ui, "New script", true) {
                                s.user_scripts.push(crate::settings::UserScriptEntry {
                                    name: "My script".into(),
                                    matches: "example.com".into(),
                                    code: "// Runs on matching pages.\n".into(),
                                    enabled: true,
                                    run_at_end: true,
                                    ..Default::default()
                                });
                                self.script_edit = Some(s.user_scripts.len() - 1);
                            }
                        },
                    );
                    // Install from an address, like a script manager does.
                    let busy = self.script_fetch.is_some();
                    row(
                        ui,
                        "Install from address",
                        "Paste a .user.js link (Greasy Fork's Install button gives one). Clicking such a link on a page offers to install it too.",
                        true,
                        |ui| {
                            text_field(
                                ui,
                                "lumox_us_url",
                                &mut self.script_url,
                                "https://…/script.user.js",
                                260.0,
                            );
                            let label = if busy { "Installing…" } else { "Install" };
                            let ready = !busy && !self.script_url.trim().is_empty();
                            if pill(ui, label, ready) && ready {
                                let slot = std::sync::Arc::new(std::sync::Mutex::new(None));
                                let out = slot.clone();
                                let address = self.script_url.trim().to_string();
                                let ctx = ui.ctx().clone();
                                std::thread::spawn(move || {
                                    let result = crate::userscripts::fetch(&address);
                                    if let Ok(mut s) = out.lock() {
                                        *s = Some(result);
                                    }
                                    ctx.request_repaint();
                                });
                                self.script_fetch = Some(slot);
                                self.script_note = None;
                            }
                        },
                    );
                });
                let done = self
                    .script_fetch
                    .as_ref()
                    .and_then(|slot| slot.lock().ok().and_then(|mut r| r.take()));
                if let Some(result) = done {
                    self.script_fetch = None;
                    match result {
                        Ok(entry) => {
                            self.script_note = Some(format!("Installed “{}”.", entry.name));
                            crate::userscripts::add(&mut s.user_scripts, entry);
                            self.script_url.clear();
                        }
                        Err(e) => self.script_note = Some(format!("Couldn't install it: {e}")),
                    }
                }
                if let Some(n) = &self.script_note {
                    note(ui, n);
                }
                let mut remove = None;
                let count = s.user_scripts.len();
                for k in 0..count {
                    let editing = self.script_edit == Some(k);
                    ui.push_id(("lumox_us", k), |ui| {
                        card(ui, |ui| {
                            let script = &mut s.user_scripts[k];
                            let title = if script.name.is_empty() { "Untitled script".to_string() } else { script.name.clone() };
                            let mut sub = format!("Runs on: {}", if script.matches.trim().is_empty() { "every site".into() } else { script.matches.replace('\n', ", ") });
                            if let Some(host) = url::Url::parse(&script.source).ok().and_then(|u| u.host_str().map(str::to_string)) {
                                sub.push_str(&format!("  ·  from {host}"));
                            }
                            toggle_row(ui, &title, &sub, &format!("lumox_us_on_{k}"), &mut script.enabled, !editing);
                            if editing {
                                row(ui, "Name", "", false, |ui| {
                                    text_field(ui, "lumox_us_name", &mut script.name, "Script name", 320.0);
                                });
                                row(ui, "Runs on", "Sites or match patterns, comma-separated: example.com, *://*.example.org/*", false, |ui| {
                                    text_field(ui, "lumox_us_match", &mut script.matches, "example.com", 320.0);
                                });
                                toggle_row(ui, "Wait for the page", "Run when the document is ready (Greasemonkey's document-end)", "lumox_us_end", &mut script.run_at_end, false);
                                ui.add_space(12.0);
                                egui::Frame::default()
                                    .fill(egui::Color32::from_black_alpha(90))
                                    .corner_radius(egui::CornerRadius::same(14))
                                    .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgba_unmultiplied(96, 165, 250, 70)))
                                    .inner_margin(egui::Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::TextEdit::multiline(&mut script.code)
                                                .id(Id::new(("lumox_us_code", k)))
                                                .code_editor()
                                                .frame(egui::Frame::NONE)
                                                .desired_rows(14)
                                                .desired_width(f32::INFINITY),
                                        );
                                    });
                                ui.add_space(10.0);
                            }
                            row(ui, "", "", true, |ui| {
                                if pill(ui, "Delete", true) {
                                    remove = Some(k);
                                }
                                if pill(ui, if editing { "Done" } else { "Edit" }, true) {
                                    self.script_edit = if editing { None } else { Some(k) };
                                }
                            });
                        });
                    });
                }
                if let Some(k) = remove {
                    s.user_scripts.remove(k);
                    self.script_edit = None;
                }
                note(ui, "Scripts apply to pages you load after saving. Only add scripts you trust: they can read and change everything on the sites they run on.");
            }
            "Search engine" => {
                card(ui, |ui| {
                    row(
                        ui,
                        "Search engine used in the address bar",
                        "Also used by the new-tab search box",
                        false,
                        |ui| {
                            let names: Vec<&str> = ENGINES.iter().map(|e| e.0).collect();
                            if let Some(i) = pages::segmented(
                                ui,
                                "lumox_set_engine",
                                &names,
                                s.search_engine as usize,
                                &[true; 4],
                            ) {
                                s.search_engine = i as u8;
                            }
                        },
                    );
                    toggle_row(
                        ui,
                        "Search suggestions",
                        "Suggest searches and sites as you type (sends what you type to the search engine)",
                        "lumox_set_suggest",
                        &mut s.search_suggestions,
                        true,
                    );
                });
                ui.add_space(14.0);
                card(ui, |ui| {
                    let builtin: Vec<String> = ENGINES
                        .iter()
                        .zip(crate::newtab::ENGINE_KEYWORDS)
                        .map(|(e, k)| format!("{k} → {}", e.0))
                        .collect();
                    row(
                        ui,
                        "Keywords",
                        &format!(
                            "Type a keyword, a space, then your search. Built in: {}",
                            builtin.join(" · ")
                        ),
                        s.custom_engines.is_empty(),
                        |_| {},
                    );
                    let mut remove = None;
                    let count = s.custom_engines.len();
                    for (k, e) in s.custom_engines.iter().enumerate() {
                        row(
                            ui,
                            &format!("{}  ·  {}", e.keyword, e.name),
                            &e.url,
                            k + 1 == count,
                            |ui| {
                                if pill(ui, "Remove", true) {
                                    remove = Some(k);
                                }
                            },
                        );
                    }
                    if let Some(k) = remove {
                        s.custom_engines.remove(k);
                    }
                });
                ui.add_space(14.0);
                card(ui, |ui| {
                    ui.add_space(15.0);
                    ui.label(
                        RichText::new("Add a search engine")
                            .size(14.0)
                            .color(Color32::from_rgb(244, 244, 245)),
                    );
                    ui.add_space(10.0);
                    let [name, keyword, address] = &mut self.engine_draft;
                    ui.horizontal(|ui| {
                        text_field(ui, "lumox_engine_name", name, "Name (Wikipedia)", 180.0);
                        ui.add_space(8.0);
                        text_field(ui, "lumox_engine_key", keyword, "Keyword (@w)", 110.0);
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let wide = (ui.available_width() - 90.0).max(240.0);
                        text_field(
                            ui,
                            "lumox_engine_url",
                            address,
                            "https://en.wikipedia.org/w/index.php?search=%s",
                            wide,
                        );
                        ui.add_space(8.0);
                        if pill(ui, "Add", true) {
                            let key = keyword.trim().to_lowercase();
                            let url = address.trim().to_string();
                            self.engine_error = if name.trim().is_empty() {
                                Some("Give it a name.".into())
                            } else if key.is_empty() || key.contains(' ') {
                                Some("The keyword must be one word.".into())
                            } else if crate::newtab::ENGINE_KEYWORDS.contains(&key.as_str())
                                || s.custom_engines.iter().any(|e| e.keyword == key)
                            {
                                Some(format!("\"{key}\" is already used."))
                            } else if !(url.starts_with("https://") || url.starts_with("http://"))
                                || !url.contains("%s")
                            {
                                Some("The address must start with https:// and contain %s where the search goes.".into())
                            } else {
                                None
                            };
                            if self.engine_error.is_none() {
                                s.custom_engines.push(crate::settings::SearchEngine {
                                    name: name.trim().to_string(),
                                    keyword: key,
                                    url,
                                });
                                name.clear();
                                keyword.clear();
                                address.clear();
                            }
                        }
                    });
                    if let Some(e) = &self.engine_error {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(e)
                                .size(12.5)
                                .color(Color32::from_rgb(248, 113, 113)),
                        );
                    }
                    ui.add_space(15.0);
                });
            }
            "Default browser" => {
                card(ui, |ui| {
                    row(
                        ui,
                        "Default browser",
                        "Windows chooses which browser opens links from other apps",
                        true,
                        |ui| {
                            if pill(ui, "Make default…", true) {
                                open_external("ms-settings:defaultapps");
                            }
                        },
                    );
                });
                note(ui, "Opens Windows Settings › Default apps, where you can pick Lumox once it's installed.");
            }
            "On startup" => {
                card(ui, |ui| {
                    let options = [
                        "Open the new tab page",
                        "Continue where you left off",
                        "Open a specific page",
                    ];
                    for (i, label) in options.iter().enumerate() {
                        let last = i == options.len() - 1 && s.startup != 2;
                        let selected = s.startup as usize == i;
                        row(ui, label, "", last, |ui| {
                            if radio(ui, ("lumox_set_startup", i), selected) {
                                s.startup = i as u8;
                            }
                        });
                    }
                    if s.startup == 2 {
                        row(ui, "Page", "Opened when Lumox starts", true, |ui| {
                            text_field(
                                ui,
                                "lumox_set_startup_url",
                                &mut s.startup_url,
                                "https://example.com",
                                300.0,
                            );
                        });
                    }
                });
            }
            "Languages" => {
                card(ui, |ui| {
                    row(
                        ui,
                        "Preferred languages",
                        "English (United States)",
                        false,
                        soon,
                    );
                    row(
                        ui,
                        "Spell check",
                        "Check spelling when you type on web pages",
                        false,
                        soon,
                    );
                    row(
                        ui,
                        "Offer to translate",
                        "Pages in languages you don't read",
                        true,
                        soon,
                    );
                });
            }
            "Downloads" => {
                card(ui, |ui| {
                    row(
                        ui,
                        "Location",
                        "Leave empty for your Downloads folder",
                        false,
                        |ui| {
                            text_field(
                                ui,
                                "lumox_set_dldir",
                                &mut s.download_dir,
                                &crate::downloads::default_folder().display().to_string(),
                                300.0,
                            );
                        },
                    );
                    toggle_row(
                        ui,
                        "Ask where to save each file",
                        "",
                        "lumox_set_askdl",
                        &mut s.ask_download,
                        false,
                    );
                    row(
                        ui,
                        "Download manager",
                        "Pause, resume and open your downloads (Ctrl+J)",
                        true,
                        |ui| {
                            if pill(ui, "Open", true) {
                                action = Some(SettingsAction::OpenPage(PageKind::Downloads));
                            }
                        },
                    );
                });
            }
            "Accessibility" => {
                card(ui, |ui| {
                    row(ui, "Page zoom", "Default zoom for new tabs", false, |ui| {
                        let levels = [90u32, 100, 110, 125, 150];
                        let names = ["90%", "100%", "110%", "125%", "150%"];
                        let current = levels
                            .iter()
                            .position(|z| *z == s.default_zoom)
                            .unwrap_or(1);
                        if let Some(i) =
                            pages::segmented(ui, "lumox_set_zoom", &names, current, &[true; 5])
                        {
                            s.default_zoom = levels[i];
                        }
                    });
                    row(
                        ui,
                        "Reduce motion",
                        "Calmer animations everywhere in Lumox",
                        false,
                        |ui| {
                            if let Some(i) = pages::segmented(
                                ui,
                                "lumox_set_motion2",
                                &["Fluid", "Reduced", "Off"],
                                s.motion as usize,
                                &[true, true, true],
                            ) {
                                s.motion = i as u8;
                            }
                        },
                    );
                    row(ui, "Highlight the focused object", "", true, soon);
                });
                if !s.site_zoom.is_empty() {
                    ui.add_space(14.0);
                    card(ui, |ui| {
                        row(
                            ui,
                            "Zoom per site",
                            "Ctrl + / Ctrl − on a site is remembered for that site",
                            false,
                            |ui| {
                                if pill(ui, "Reset all", true) {
                                    s.site_zoom.clear();
                                }
                            },
                        );
                        let mut remove = None;
                        let count = s.site_zoom.len();
                        for (k, (site, pct)) in s.site_zoom.iter().enumerate() {
                            row(ui, site, &format!("{pct}%"), k + 1 == count, |ui| {
                                if pill(ui, "Reset", true) {
                                    remove = Some(k);
                                }
                            });
                        }
                        if let Some(k) = remove {
                            s.site_zoom.remove(k);
                        }
                    });
                }
            }
            "System" => {
                card(ui, |ui| {
                    toggle_row(
                        ui,
                        "Run Lumox at lower priority",
                        "CPU limiter: other apps get the processor first",
                        "lumox_set_cpu2",
                        &mut s.low_cpu_priority,
                        false,
                    );
                    row(
                        ui,
                        "Use graphics acceleration",
                        "Servo always renders on the GPU",
                        false,
                        |ui| {
                            ui.add_enabled_ui(false, |ui| {
                                let r = alloc_toggle(ui);
                                let _ =
                                    crate::extensions_page::toggle(ui, r, "lumox_set_gpu", true);
                            });
                        },
                    );
                    row(
                        ui,
                        "Proxy settings",
                        "Lumox uses your computer's proxy settings",
                        true,
                        |ui| {
                            if pill(ui, "Open…", true) {
                                open_external("ms-settings:network-proxy");
                            }
                        },
                    );
                });
                ui.add_space(14.0);
                card(ui, |ui| {
                    toggle_row(
                        ui,
                        "Check for updates",
                        "Look for a new Lumox release when it starts",
                        "lumox_set_updates",
                        &mut s.check_updates,
                        false,
                    );
                    row(
                        ui,
                        &format!("Lumox {}", env!("CARGO_PKG_VERSION")),
                        "Servo 0.8",
                        true,
                        |ui| {
                            if pill(ui, "Check now", true) {
                                action = Some(SettingsAction::CheckUpdates);
                            }
                        },
                    );
                });
                ui.add_space(14.0);
                card(ui, |ui| {
                    row(
                        ui,
                        "Apps that open links",
                        "Links like mailto: or steam: open their app without asking",
                        s.external_allowed.is_empty(),
                        |_| {},
                    );
                    let mut remove = None;
                    let count = s.external_allowed.len();
                    for (k, scheme) in s.external_allowed.iter().enumerate() {
                        row(ui, &format!("{scheme}:"), "", k + 1 == count, |ui| {
                            if pill(ui, "Ask first", true) {
                                remove = Some(k);
                            }
                        });
                    }
                    if let Some(k) = remove {
                        s.external_allowed.remove(k);
                    }
                });
            }
            "Reset settings" => {
                card(ui, |ui| {
                    row(
                        ui,
                        "Restore settings to their original defaults",
                        "Bookmarks, history and passwords are kept",
                        true,
                        |ui| {
                            if self.confirm_reset {
                                if pill(ui, "Reset", true) {
                                    let keep_welcome = s.welcome_done;
                                    *s = Settings::default();
                                    s.welcome_done = keep_welcome;
                                    self.confirm_reset = false;
                                }
                                ui.add_space(8.0);
                                if pill(ui, "Cancel", true) {
                                    self.confirm_reset = false;
                                }
                            } else if pill(ui, "Reset settings…", true) {
                                self.confirm_reset = true;
                            }
                        },
                    );
                });
            }
            "Extensions" => {
                card(ui, |ui| {
                    row(
                        ui,
                        "Manage extensions",
                        "Built-in extensions and, later, the store",
                        true,
                        |ui| {
                            if pill(ui, "Open", true) {
                                action = Some(SettingsAction::OpenPage(PageKind::Extensions));
                            }
                        },
                    );
                });
            }
            _ => {
                card(ui, |ui| {
                    row(
                        ui,
                        "Lumox",
                        &format!(
                            "Version {} · rendered by Servo 0.8 · built in Rust",
                            env!("CARGO_PKG_VERSION")
                        ),
                        false,
                        |_| {},
                    );
                    row(
                        ui,
                        "Welcome tour",
                        "See the first-run setup again",
                        false,
                        |ui| {
                            if pill(ui, "Show welcome", true) {
                                action = Some(SettingsAction::ShowWelcome);
                            }
                        },
                    );
                    let docs: [(&str, &str, &'static str); 4] = [
                        ("License", "Lumox is open source under the Mozilla Public License 2.0", "LICENSE"),
                        ("Name and artwork", "The Lumox name, logo and artwork aren't covered by the code license", "BRAND"),
                        ("Open-source licenses", "Servo, GStreamer, egui, adblock-rust, the Inter and JetBrains Mono fonts and the other parts Lumox is built with", "THIRD-PARTY-NOTICES"),
                        ("Privacy policy", "Lumox collects nothing: no accounts, analytics or telemetry", "PRIVACY"),
                    ];
                    for (k, (title, sub, doc)) in docs.iter().enumerate() {
                        row(ui, title, sub, k + 1 == docs.len(), |ui| {
                            if pill(ui, "View", true) {
                                action = Some(SettingsAction::OpenLegal(*doc));
                            }
                        });
                    }
                });
                ui.add_space(14.0);
                card(ui, |ui| {
                    toggle_row(
                        ui,
                        "Error logging",
                        if crate::vault::profile_key().is_some() {
                            "Saves lumox.log, servo.log and gst.log (media) for bug reports. The sites you visit are in them, and they aren't encrypted with this profile's PIN: turn it off again once the report is sent"
                        } else {
                            "Saves lumox.log, servo.log and gst.log (media) for bug reports (the sites you visit are in them; private windows never log). Lumox offers to restart when you change it"
                        },
                        "lumox_set_error_log",
                        &mut s.error_log,
                        false,
                    );
                    row(
                        ui,
                        "Log folder",
                        "Send lumox.log, servo.log and gst.log (or the .old.log ones from the run before)",
                        true,
                        |ui| {
                            if pill(ui, "Open folder", true) {
                                if let Some(dir) = crate::storage::data_dir() {
                                    let _ = std::process::Command::new("explorer").arg(dir).spawn();
                                }
                            }
                        },
                    );
                });
            }
        }
        action
    }

    /// A glass sheet for editing custom ad-block filters (Adblock Plus syntax).
    fn custom_filters_editor(&mut self, ui: &mut egui::Ui, page: Rect, s: &mut Settings) {
        let Some(draft) = self.custom_editor.as_mut() else {
            return;
        };
        // Catch clicks on the dimmed page behind the sheet.
        let _ = ui.interact(page, Id::new("lumox_custom_block"), Sense::click());
        let painter = ui.painter().clone();
        painter.rect_filled(page, CornerRadius::ZERO, Color32::from_black_alpha(150));
        let sheet = Rect::from_center_size(
            page.center(),
            vec2(
                620.0_f32.min(page.width() - 40.0),
                460.0_f32.min(page.height() - 40.0),
            ),
        );
        crate::passwords::glass(&painter, sheet, 22.0);
        let inner = sheet.shrink(24.0);
        painter.text(
            inner.left_top(),
            Align2::LEFT_TOP,
            "Custom filters",
            FontId::new(18.0, semibold()),
            PAGE_TEXT,
        );
        painter.text(
            pos2(inner.left(), inner.top() + 28.0),
            Align2::LEFT_TOP,
            "One rule per line, Adblock Plus syntax (e.g. ||ads.example.com^)",
            FontId::proportional(12.5),
            MUTED,
        );
        let field = Rect::from_min_max(
            pos2(inner.left(), inner.top() + 56.0),
            pos2(inner.right(), inner.bottom() - 56.0),
        );
        painter.rect_filled(field, CornerRadius::same(14), Color32::from_rgb(10, 10, 13));
        painter.rect_stroke(
            field,
            CornerRadius::same(14),
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 30)),
            StrokeKind::Inside,
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(field.shrink(10.0)), |ui| {
            let v = ui.visuals_mut();
            v.extreme_bg_color = Color32::TRANSPARENT;
            v.widgets.inactive.bg_stroke = Stroke::NONE;
            v.widgets.hovered.bg_stroke = Stroke::NONE;
            v.widgets.active.bg_stroke = Stroke::NONE;
            v.selection.stroke = Stroke::new(0.0_f32, Color32::WHITE);
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(draft)
                        .font(FontId::monospace(12.5))
                        .desired_width(f32::INFINITY)
                        .desired_rows(14),
                );
            });
        });
        let save = Rect::from_min_size(
            pos2(inner.right() - 100.0, inner.bottom() - 40.0),
            vec2(100.0, 40.0),
        );
        let cancel = Rect::from_min_size(pos2(save.left() - 110.0, save.top()), vec2(100.0, 40.0));
        if pages::white_pill(ui, save, "lumox_custom_save", "Save").clicked() {
            filter_lists::save_custom(draft);
            s.custom_filters_rev = s.custom_filters_rev.wrapping_add(1);
            self.custom_editor = None;
            return;
        }
        if pages::ghost_pill(ui, cancel, "lumox_custom_cancel", "Cancel", true).clicked()
            || ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.custom_editor = None;
        }
    }
}

// ── You and sync: profiles ───────────────────────────────────────────────────

fn color32((r, g, b): (u8, u8, u8)) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn human_size(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else if mb >= 10.0 {
        format!("{mb:.0} MB")
    } else {
        format!("{mb:.1} MB")
    }
}

fn ago(secs: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if secs == 0 {
        return "never".into();
    }
    let d = now.saturating_sub(secs);
    match d {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", d / 60),
        3600..=86_399 => {
            let h = d / 3600;
            format!("{h} hour{} ago", if h == 1 { "" } else { "s" })
        }
        _ => {
            let days = d / 86_400;
            if days < 14 {
                format!("{days} day{} ago", if days == 1 { "" } else { "s" })
            } else {
                format!("{} weeks ago", days / 7)
            }
        }
    }
}

/// A profile's square tile: its initial on a tint of its colour.
fn profile_tile(ui: &mut egui::Ui, info: &crate::storage::ProfileInfo, size: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let c = color32(info.rgb());
    let p = ui.painter();
    let radius = (size * 0.31) as u8;
    p.rect_filled(r, CornerRadius::same(radius), with_alpha(c, 36));
    p.rect_stroke(
        r,
        CornerRadius::same(radius),
        Stroke::new(1.0_f32, with_alpha(c, 140)),
        StrokeKind::Inside,
    );
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        info.label()
            .chars()
            .next()
            .map(|ch| ch.to_uppercase().to_string())
            .unwrap_or_default(),
        FontId::new(size * 0.42, semibold()),
        c,
    );
}

/// A small mono badge ("main", "this window").
fn badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    let font = FontId::monospace(10.5);
    let w = ui
        .painter()
        .layout_no_wrap(text.into(), font.clone(), color)
        .size()
        .x
        + 14.0;
    let (r, _) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
    ui.painter()
        .rect_filled(r, CornerRadius::same(9), with_alpha(color, 22));
    ui.painter().rect_stroke(
        r,
        CornerRadius::same(9),
        Stroke::new(1.0_f32, with_alpha(color, 90)),
        StrokeKind::Inside,
    );
    ui.painter()
        .text(r.center(), Align2::CENTER_CENTER, text, font, color);
}

impl SettingsPage {
    /// Lock this profile with a PIN (mockup ProfilePin): the switch, Lock
    /// now, Change PIN, Lock after, Ways back in, and their dialog.
    fn pin_section(&mut self, ui: &mut egui::Ui) -> Option<SettingsAction> {
        use crate::profile_lock::{self as pl, LockFile};
        let mut action = None;
        let now = ui.input(|i| i.time);
        let st = &mut self.pin;
        if st.lock.is_none() || now - st.loaded_at > 3.0 {
            st.lock = Some(LockFile::load());
            st.loaded_at = now;
        }
        let lock = st.lock.clone().unwrap_or_default();
        let on = lock.has_pin();
        let mut reload = false;
        card(ui, |ui| {
            let mut toggled = on;
            toggle_row(
                ui,
                "Lock this profile with a PIN",
                if on {
                    "On · asked when this profile opens. It also encrypts the profile's passwords, cookies, history, bookmarks, open tabs and downloads list"
                } else {
                    "Ask for a PIN before this profile opens"
                },
                "lumox_set_pin",
                &mut toggled,
                !on,
            );
            if toggled != on {
                st.note = None;
                st.dialog = Some(PinDialog::new(if on { PinKind::Off } else { PinKind::Set }));
            }
            if on {
                row(
                    ui,
                    "Lock now",
                    "Hides this profile behind the lock screen until the PIN is entered (also Ctrl+Shift+L)",
                    false,
                    |ui| {
                        if pill(ui, "Change PIN", true) {
                            st.note = None;
                            st.dialog = Some(PinDialog::new(PinKind::Change));
                        }
                        if pill(ui, "Lock", true) {
                            action = Some(SettingsAction::LockNow);
                        }
                    },
                );
                row(
                    ui,
                    "Lock after",
                    "Lock when Lumox has had no keyboard or mouse input this long",
                    false,
                    |ui| {
                        for (minutes, label) in [
                            (240, "4 hours"),
                            (60, "1 hour"),
                            (15, "15 min"),
                            (0, "Never"),
                        ] {
                            if choice(ui, label, lock.idle_minutes == minutes) {
                                let mut l = LockFile::load();
                                l.idle_minutes = minutes;
                                l.save();
                                reload = true;
                            }
                        }
                    },
                );
                let mut ways = Vec::new();
                if lock.has_recovery() {
                    ways.push("recovery password");
                }
                if lock.has_totp() {
                    ways.push("authenticator app");
                }
                let sub = if ways.is_empty() {
                    "None set up: a forgotten PIN can't be reset".to_string()
                } else {
                    format!("If you forget the PIN: {}", ways.join(" or "))
                };
                row(ui, "Ways back in", &sub, true, |ui| {
                    if pill(ui, "Manage", true) {
                        st.note = None;
                        st.dialog = Some(PinDialog::new(PinKind::Ways));
                    }
                });
            }
            if let Some(n) = &st.note {
                note(ui, n);
                ui.add_space(12.0);
            }
        });

        let Some(d) = st.dialog.as_mut() else {
            if reload {
                st.lock = None;
            }
            return action;
        };
        ui.add_space(14.0);
        let cyan = Color32::from_rgb(34, 211, 238);
        let red = Color32::from_rgb(252, 165, 165);
        let green = Color32::from_rgb(110, 231, 183);
        let amber = Color32::from_rgb(251, 191, 36);
        let name = crate::storage::look().0;
        let pin_step = (d.kind == PinKind::Set && d.step == 0) || d.kind == PinKind::Change;
        let ways_step = (d.kind == PinKind::Set && d.step == 1) || d.kind == PinKind::Ways;
        let need_old = matches!(d.kind, PinKind::Change | PinKind::Ways | PinKind::Off);
        let (title, sub) = match d.kind {
            PinKind::Set if d.step == 0 => ("Set a PIN for this profile".to_string(), name.clone()),
            PinKind::Set => ("A way back in".to_string(), name.clone()),
            PinKind::Change => ("Change PIN".to_string(), name.clone()),
            PinKind::Ways => (
                "Ways back in".to_string(),
                "Used only when the PIN is forgotten".to_string(),
            ),
            PinKind::Off => (
                "Turn the PIN off".to_string(),
                "This profile will open without asking. Passwords and cookies stay encrypted with your Windows account; history, bookmarks and tabs are saved unencrypted".to_string(),
            ),
        };

        for v in [&mut d.old, &mut d.p1, &mut d.p2] {
            v.retain(|c| c.is_ascii_digit());
            v.truncate(8);
        }
        d.code.retain(|c| c.is_ascii_digit());
        d.code.truncate(6);
        let old_ok = !need_old || d.old.len() >= 4;
        let pin_ok = d.p1.len() >= 4 && d.p1 == d.p2;
        let r_ok = d.r1.chars().count() >= 10 && d.r1 == d.r2 && d.r1 != d.p1;
        let code_ok = d.code.len() == 6 && pl::totp_check_now(&d.secret, &d.code);
        let keeps_recovery = d.kind == PinKind::Ways && lock.has_recovery() && !d.drop_recovery;
        let keeps_totp = d.kind == PinKind::Ways && lock.has_totp() && !d.drop_totp;
        let pw_set = r_ok || keeps_recovery;
        let auth_set = code_ok || keeps_totp;
        let ready = old_ok
            && if pin_step {
                pin_ok
            } else if ways_step {
                pw_set || auth_set
            } else {
                true
            };
        let hint: Option<(String, Color32)> = if let Some(e) = &d.error {
            Some((e.clone(), red))
        } else if need_old
            && d.old.len() < 4
            && (d.kind == PinKind::Off || pin_ok || pw_set || auth_set)
        {
            Some(("Enter the current PIN above first".into(), amber))
        } else if pin_step {
            if !d.p1.is_empty() && d.p1.len() < 4 {
                Some(("At least 4 digits".into(), red))
            } else if !d.p2.is_empty() && d.p1 != d.p2 {
                Some(("The two PINs don't match".into(), red))
            } else if pin_ok {
                Some(("Looks good".into(), green))
            } else {
                None
            }
        } else if ways_step {
            if d.tab == 0 && !d.r1.is_empty() && d.r1.chars().count() < 10 {
                Some(("At least 10 characters".into(), red))
            } else if d.tab == 0 && !d.r1.is_empty() && d.r1 == d.p1 {
                Some(("Use something other than the PIN".into(), red))
            } else if d.tab == 0 && !d.r2.is_empty() && d.r1 != d.r2 {
                Some(("The two don't match".into(), red))
            } else if d.tab == 1 && d.code.len() == 6 && !code_ok {
                Some((
                    "That code doesn't match. Check the app shows Lumox, and try the next one"
                        .into(),
                    red,
                ))
            } else if d.tab == 1 && !d.code.is_empty() && d.code.len() < 6 {
                Some(("Enter the 6 digits the app shows".into(), MUTED))
            } else if !pw_set && !auth_set {
                Some(("Set up at least one way back in".into(), amber))
            } else {
                Some(("Ready".into(), green))
            }
        } else {
            None
        };

        let mut close = false;
        let mut save = false;
        let mut back = false;
        let typed = (
            d.old.clone(),
            d.p1.clone(),
            d.p2.clone(),
            d.r1.clone(),
            d.r2.clone(),
            d.code.clone(),
        );
        pages::card_frame()
            .stroke(Stroke::new(1.0_f32, with_alpha(cyan, 110)))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = vec2(0.0, 3.0);
                        ui.label(
                            RichText::new(&title)
                                .size(16.0)
                                .strong()
                                .color(Color32::from_rgb(250, 250, 250)),
                        );
                        ui.label(RichText::new(&sub).size(12.5).color(MUTED));
                    });
                    if d.kind == PinKind::Set {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("Step {} of 2", d.step + 1))
                                    .size(11.5)
                                    .monospace()
                                    .color(MUTED),
                            );
                        });
                    }
                });
                if need_old {
                    row(ui, "Current PIN", "", false, |ui| {
                        secret_field(ui, "lumox_pin_old", &mut d.old, "PIN", 220.0);
                    });
                }
                if pin_step {
                    row(ui, "New PIN", "4 to 8 digits", false, |ui| {
                        secret_field(ui, "lumox_pin_p1", &mut d.p1, "New PIN", 220.0);
                    });
                    row(ui, "Type it again", "", true, |ui| {
                        secret_field(ui, "lumox_pin_p2", &mut d.p2, "Same PIN", 220.0);
                    });
                }
                if ways_step {
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new(
                            "If you forget the PIN, one of these lets you back in to choose a new one. Set up at least one. Nobody can reset the profile from the lock screen.",
                        )
                        .size(12.5)
                        .color(MUTED),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if choice(ui, "Recovery password", d.tab == 0) {
                            d.tab = 0;
                            d.error = None;
                        }
                        if choice(ui, "Authenticator app", d.tab == 1) {
                            d.tab = 1;
                            d.error = None;
                        }
                    });
                    if d.tab == 0 {
                        if d.kind == PinKind::Ways && lock.has_recovery() {
                            row(
                                ui,
                                if d.drop_recovery {
                                    "The recovery password will be removed"
                                } else {
                                    "A recovery password is set"
                                },
                                "Type a new one below to replace it",
                                false,
                                |ui| {
                                    let label = if d.drop_recovery { "Keep it" } else { "Remove" };
                                    if pill(ui, label, true) {
                                        d.drop_recovery = !d.drop_recovery;
                                    }
                                },
                            );
                        }
                        row(ui, "Recovery password", "At least 10 characters", false, |ui| {
                            secret_field(ui, "lumox_pin_r1", &mut d.r1, "Recovery password", 260.0);
                        });
                        row(
                            ui,
                            "Type it again",
                            "Make it different from your PIN and your Windows password, and keep it somewhere safe",
                            true,
                            |ui| {
                                secret_field(ui, "lumox_pin_r2", &mut d.r2, "Same password", 260.0);
                            },
                        );
                    } else {
                        if d.kind == PinKind::Ways && lock.has_totp() {
                            row(
                                ui,
                                if d.drop_totp {
                                    "The authenticator will be removed"
                                } else {
                                    "An authenticator app is set up"
                                },
                                "Scan the code below to replace it",
                                false,
                                |ui| {
                                    let label = if d.drop_totp { "Keep it" } else { "Remove" };
                                    if pill(ui, label, true) {
                                        d.drop_totp = !d.drop_totp;
                                    }
                                },
                            );
                        }
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = vec2(18.0, 0.0);
                            qr_code(ui, &pl::totp_uri(&d.secret, &name), 168.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing = vec2(0.0, 8.0);
                                ui.label(
                                    RichText::new(
                                        "Scan with Google Authenticator, Microsoft Authenticator, 1Password, Bitwarden…, or type the key:",
                                    )
                                    .size(12.5)
                                    .color(MUTED),
                                );
                                let key = grouped_key(&d.secret);
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    ui.set_min_height(32.0);
                                    ui.label(
                                        RichText::new(&key)
                                            .monospace()
                                            .size(13.5)
                                            .color(Color32::from_rgb(196, 181, 253)),
                                    );
                                    if pill(ui, "Copy", true) {
                                        ui.ctx().copy_text(key.replace(' ', ""));
                                    }
                                });
                                text_field(ui, "lumox_pin_code", &mut d.code, "Code from the app", 200.0);
                                ui.label(
                                    RichText::new(
                                        "So a code can unlock it, a copy of the profile key is kept encrypted with your Windows account. The lock screen still guards it, but someone signed in to your Windows account with the right tools could reach it. A recovery password alone doesn't need that copy.",
                                    )
                                    .size(11.5)
                                    .color(MUTED),
                                );
                            });
                        });
                        ui.add_space(8.0);
                    }
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        way_chip(ui, "Recovery password", pw_set);
                        way_chip(ui, "Authenticator app", auth_set);
                    });
                }
                if d.kind == PinKind::Off {
                    ui.add_space(4.0);
                }
                ui.add_space(12.0);
                if let Some((text, color)) = &hint {
                    ui.label(RichText::new(text).size(12.0).color(*color));
                }
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = match d.kind {
                        PinKind::Set if d.step == 0 => "Next",
                        PinKind::Set => "Turn on PIN",
                        PinKind::Off => "Turn off",
                        _ => "Save",
                    };
                    if pill(ui, label, ready) {
                        save = true;
                    }
                    let other = if d.kind == PinKind::Set && d.step == 1 {
                        "Back"
                    } else {
                        "Cancel"
                    };
                    if pill(ui, other, true) {
                        if other == "Back" {
                            back = true;
                        } else {
                            close = true;
                        }
                    }
                });
                ui.add_space(14.0);
            });
        // Something was typed this frame: check it again on the next one, so
        // Save turns on as soon as the last digit is in.
        if typed
            != (
                d.old.clone(),
                d.p1.clone(),
                d.p2.clone(),
                d.r1.clone(),
                d.r2.clone(),
                d.code.clone(),
            )
        {
            d.error = None;
            ui.ctx().request_repaint();
        }
        if back {
            d.step = 0;
            d.error = None;
        }
        if save && ready {
            d.error = None;
            let recovery = r_ok.then(|| d.r1.clone());
            let totp = code_ok.then(|| d.secret.clone());
            match d.kind {
                PinKind::Set if d.step == 0 => d.step = 1,
                PinKind::Set => {
                    let mut l = LockFile::load();
                    match l.enable(&d.p1, recovery.as_deref(), totp.as_deref()) {
                        Some(key) => {
                            crate::vault::set_profile_key(Some(key));
                            action = Some(SettingsAction::ResealVaults);
                            st.note = Some(
                                "PIN on. This profile asks for it when it opens, and its passwords, cookies, history, bookmarks, tabs and site settings are now encrypted with it.".into(),
                            );
                            close = true;
                        }
                        None => d.error = Some("Couldn't save the PIN".into()),
                    }
                }
                kind => {
                    let mut l = LockFile::load();
                    if l.wait_left() > 0 {
                        d.error = Some(format!(
                            "Too many wrong PINs. Wait {} s, then try again",
                            l.wait_left()
                        ));
                    } else {
                        match l.unlock_pin(&d.old) {
                            None => {
                                d.old.clear();
                                d.error = Some(if l.wait_left() > 0 {
                                    format!("Wrong PIN. Wait {} s, then try again", l.wait_left())
                                } else {
                                    "The current PIN is wrong".into()
                                });
                            }
                            Some(key) => match kind {
                                PinKind::Change => {
                                    if l.change_pin(&key, &d.p1) {
                                        st.note = Some("PIN changed.".into());
                                        close = true;
                                    } else {
                                        d.error = Some("Couldn't save the PIN".into());
                                    }
                                }
                                PinKind::Ways => {
                                    let r = if recovery.is_some() {
                                        Some(recovery.as_deref())
                                    } else if d.drop_recovery {
                                        Some(None)
                                    } else {
                                        None
                                    };
                                    let t = if totp.is_some() {
                                        Some(totp.as_deref())
                                    } else if d.drop_totp {
                                        Some(None)
                                    } else {
                                        None
                                    };
                                    if l.set_ways(&key, r, t) {
                                        st.note = Some("Ways back in saved.".into());
                                        close = true;
                                    } else {
                                        d.error = Some("Couldn't save them".into());
                                    }
                                }
                                _ => {
                                    l.disable();
                                    crate::vault::set_profile_key(None);
                                    action = Some(SettingsAction::ResealVaults);
                                    st.note = Some(
                                        "PIN off. This profile opens without asking. Its passwords and cookies use your Windows account only, and its history and bookmarks are saved unencrypted again.".into(),
                                    );
                                    close = true;
                                }
                            },
                        }
                    }
                }
            }
        }
        if close {
            st.dialog = None;
            reload = true;
        }
        if reload {
            st.lock = None;
        }
        action
    }

    fn profiles_section(&mut self, ui: &mut egui::Ui) -> Option<SettingsAction> {
        let mut action = None;
        let now = ui.input(|i| i.time);
        let st = &mut self.prof;
        // Re-read the list now and then (other windows can change it).
        if st.book.is_none() || now - st.loaded_at > 3.0 {
            st.book = Some(crate::storage::profile_book());
            st.loaded_at = now;
        }
        // Folder sizes, on a worker thread, every 30 s while shown.
        if st.sized_at == 0.0 || now - st.sized_at > 30.0 {
            st.sized_at = now;
            let out = st.sizes.clone();
            let dirs: Vec<String> = st
                .book
                .as_ref()
                .map(|b| b.all())
                .unwrap_or_default()
                .into_iter()
                .map(|p| p.dir)
                .collect();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                for dir in dirs {
                    if let Some(path) = crate::storage::profile_folder(&dir) {
                        let size = crate::storage::folder_size(&path, dir.is_empty());
                        if let Ok(mut m) = out.lock() {
                            m.insert(dir, size);
                        }
                    }
                }
                ctx.request_repaint();
            });
        }
        if let Some(n) = st.worker_note.lock().ok().and_then(|mut n| n.take()) {
            st.note = Some(n);
        }
        let book = st.book.clone().unwrap_or_default();
        let sizes = st.sizes.lock().map(|m| m.clone()).unwrap_or_default();
        let size_of = |dir: &str| sizes.get(dir).map(|b| human_size(*b));
        let guest = crate::storage::mode() == crate::storage::Mode::Guest;
        let here = crate::storage::profile().unwrap_or_default();
        let mut reload = false;

        // This window.
        card(ui, |ui| {
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
                let time = ui.input(|i| i.time) as f32;
                crate::ui::conic_rim(ui.painter(), r, 26.0, &RIM, time);
                ui.painter()
                    .circle_filled(r.center(), 23.0, Color32::from_rgb(10, 10, 13));
                let (name, rgb) = crate::storage::look();
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    name.chars()
                        .next()
                        .map(|c| c.to_uppercase().to_string())
                        .unwrap_or_default(),
                    FontId::new(18.0, semibold()),
                    color32(rgb),
                );
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 3.0);
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(&name)
                            .size(15.0)
                            .strong()
                            .color(Color32::from_rgb(250, 250, 250)),
                    );
                    let kind = match crate::storage::mode() {
                        crate::storage::Mode::Guest => "Guest window · nothing is kept".to_string(),
                        crate::storage::Mode::Private => format!(
                            "Private window · {}",
                            if here.is_empty() {
                                "main profile"
                            } else {
                                "profile"
                            }
                        ),
                        crate::storage::Mode::Normal => {
                            let what = if here.is_empty() {
                                "Main profile"
                            } else {
                                "Profile"
                            };
                            match size_of(&here) {
                                Some(sz) => format!("This window · {what} · {sz} on this PC"),
                                None => format!("This window · {what}"),
                            }
                        }
                    };
                    ui.label(RichText::new(kind).size(12.5).color(MUTED));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !guest && pill(ui, "Edit", true) {
                        if let Some(p) = book.get(&here) {
                            st.editor = Some(ProfileEditor {
                                dir: Some(p.dir.clone()),
                                name: p.label(),
                                color: p.color_index() as u8,
                                shortcut: false,
                                copy_bookmarks: false,
                            });
                            st.deleting = None;
                            st.note = None;
                        }
                    }
                });
            });
            ui.add_space(14.0);
        });
        ui.add_space(14.0);

        // Every profile.
        card(ui, |ui| {
            row(
                ui,
                "Profiles",
                "Each keeps its own bookmarks, history, passwords, cookies and settings",
                false,
                |ui| {
                    if pill(ui, "+  Add profile", true) {
                        st.editor = Some(ProfileEditor {
                            dir: None,
                            name: String::new(),
                            color: (book.profiles.len() as u8 + 1)
                                % crate::storage::PROFILE_COLORS.len() as u8,
                            shortcut: true,
                            copy_bookmarks: false,
                        });
                        st.deleting = None;
                        st.note = None;
                    }
                },
            );
            let all = book.all();
            let count = all.len();
            for (k, p) in all.iter().enumerate() {
                let this = !guest && p.dir == here;
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.set_min_height(40.0);
                    profile_tile(ui, p, 36.0);
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = vec2(0.0, 3.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                            ui.label(
                                RichText::new(p.label())
                                    .size(14.0)
                                    .color(Color32::from_rgb(244, 244, 245)),
                            );
                            if p.is_main() {
                                badge(ui, "main", Color32::from_rgb(196, 181, 253));
                            }
                            if this {
                                badge(ui, "this window", Color32::from_rgb(103, 232, 249));
                            }
                        });
                        let used = if this {
                            "In use now".to_string()
                        } else {
                            format!("Last used {}", ago(p.last_used))
                        };
                        let sub = match size_of(&p.dir) {
                            Some(sz) => format!("{used}  ·  {sz}"),
                            None => used,
                        };
                        ui.label(RichText::new(sub).size(12.0).color(MUTED));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let dots = ui.add(
                            egui::Button::new(
                                RichText::new("⋯")
                                    .size(16.0)
                                    .color(Color32::from_rgb(161, 161, 170)),
                            )
                            .frame(false)
                            .min_size(vec2(30.0, 30.0)),
                        );
                        egui::Popup::menu(&dots).show(|ui| {
                            ui.set_min_width(220.0);
                            if crate::tabs::menu_item(ui, "Edit name and colour", "", true) {
                                st.editor = Some(ProfileEditor {
                                    dir: Some(p.dir.clone()),
                                    name: p.label(),
                                    color: p.color_index() as u8,
                                    shortcut: false,
                                    copy_bookmarks: false,
                                });
                                st.deleting = None;
                                st.note = None;
                                ui.close();
                            }
                            if crate::tabs::menu_item(ui, "Desktop shortcut", "", true) {
                                let (dir, name) = (p.dir.clone(), p.label());
                                let out = st.worker_note.clone();
                                let ctx = ui.ctx().clone();
                                std::thread::spawn(move || {
                                    let msg = match crate::storage::desktop_shortcut(&dir, &name) {
                                        Ok(()) => {
                                            format!("Added “Lumox - {name}” to your desktop.")
                                        }
                                        Err(e) => format!("Couldn't add the shortcut: {e}"),
                                    };
                                    if let Ok(mut n) = out.lock() {
                                        *n = Some(msg);
                                    }
                                    ctx.request_repaint();
                                });
                                ui.close();
                            }
                            if crate::tabs::menu_item(ui, "Show its folder", "", true) {
                                if let Some(folder) = crate::storage::profile_folder(&p.dir) {
                                    let _ = std::fs::create_dir_all(&folder);
                                    let _ =
                                        std::process::Command::new("explorer").arg(&folder).spawn();
                                }
                                ui.close();
                            }
                            if !p.is_main() && !this {
                                crate::tabs::separator(ui);
                                if crate::tabs::menu_item(ui, "Delete profile…", "", true) {
                                    st.deleting = Some(p.dir.clone());
                                    st.editor = None;
                                    st.note = None;
                                    ui.close();
                                }
                            }
                            crate::ui::mark_popup(ui);
                        });
                        if !this && pill(ui, "Open window", true) {
                            action = Some(SettingsAction::OpenProfile(p.dir.clone()));
                            st.note = Some(format!("Opening a {} window…", p.label()));
                        }
                    });
                });
                ui.add_space(10.0);
                if k + 1 < count {
                    divider(ui);
                }
            }
        });

        // Add / edit.
        if let Some(ed) = st.editor.as_mut() {
            ui.add_space(14.0);
            let accent = color32(crate::storage::PROFILE_COLORS[ed.color as usize % 8]);
            let trimmed = ed.name.trim().to_string();
            let clean = crate::storage::clean_profile_name(&trimmed);
            let clash = book.all().iter().any(|p| {
                p.label().eq_ignore_ascii_case(&trimmed) && Some(&p.dir) != ed.dir.as_ref()
            });
            let bad = ed.dir.is_none() && !trimmed.is_empty() && clean.is_empty();
            let error = if clash {
                Some("There's already a profile called that")
            } else if bad {
                Some("Use some letters or numbers in the name")
            } else {
                None
            };
            let ok = !trimmed.is_empty() && error.is_none();
            let mut close = false;
            let mut save = false;
            pages::card_frame()
                .stroke(Stroke::new(1.0_f32, with_alpha(accent, 110)))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        let preview = crate::storage::ProfileInfo {
                            dir: ed.dir.clone().unwrap_or_default(),
                            name: if trimmed.is_empty() {
                                "?".into()
                            } else {
                                trimmed.clone()
                            },
                            color: Some(ed.color),
                            last_used: 0,
                        };
                        profile_tile(ui, &preview, 52.0);
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing = vec2(0.0, 3.0);
                            ui.add_space(6.0);
                            let heading = match &ed.dir {
                                None => "Add a profile".to_string(),
                                Some(d) => format!(
                                    "Edit {}",
                                    book.get(d).map(|p| p.label()).unwrap_or_default()
                                ),
                            };
                            ui.label(
                                RichText::new(heading)
                                    .size(16.0)
                                    .strong()
                                    .color(Color32::from_rgb(250, 250, 250)),
                            );
                            ui.label(
                                RichText::new(if ed.dir.is_none() {
                                    "A separate Lumox with its own data, side by side with this one"
                                } else {
                                    "Renaming keeps everything in it"
                                })
                                .size(12.5)
                                .color(MUTED),
                            );
                        });
                    });
                    row(ui, "Name", error.unwrap_or(""), false, |ui| {
                        text_field(
                            ui,
                            "lumox_prof_name",
                            &mut ed.name,
                            "Work, School, Testing…",
                            260.0,
                        );
                    });
                    row(
                        ui,
                        "Colour",
                        "Tints the profile button and its tile",
                        ed.dir.is_some(),
                        |ui| {
                            for i in (0..crate::storage::PROFILE_COLORS.len()).rev() {
                                let c = color32(crate::storage::PROFILE_COLORS[i]);
                                let (r, resp) =
                                    ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                                let on = ed.color as usize == i;
                                let grow = if resp.hovered() { 1.0 } else { 0.0 };
                                if on {
                                    ui.painter()
                                        .circle_filled(r.center(), 15.0, with_alpha(c, 60));
                                    ui.painter().circle_stroke(
                                        r.center(),
                                        13.0,
                                        Stroke::new(2.0_f32, Color32::WHITE),
                                    );
                                }
                                ui.painter().circle_filled(r.center(), 10.5 + grow, c);
                                if resp.clicked() {
                                    ed.color = i as u8;
                                }
                            }
                        },
                    );
                    if ed.dir.is_none() {
                        let mut shortcut = ed.shortcut;
                        toggle_row(
                            ui,
                            "Desktop shortcut",
                            "Opens this profile straight away",
                            "lumox_prof_lnk",
                            &mut shortcut,
                            false,
                        );
                        ed.shortcut = shortcut;
                        let from = crate::storage::look().0;
                        let mut copy = ed.copy_bookmarks;
                        toggle_row(
                            ui,
                            &format!("Copy bookmarks from {from}"),
                            "",
                            "lumox_prof_copy",
                            &mut copy,
                            true,
                        );
                        ed.copy_bookmarks = copy;
                    }
                    ui.add_space(12.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = if ed.dir.is_none() {
                            "Create and open"
                        } else {
                            "Save"
                        };
                        if pill(ui, label, ok) {
                            save = true;
                        }
                        if pill(ui, "Cancel", true) {
                            close = true;
                        }
                    });
                    ui.add_space(14.0);
                });
            if save {
                match ed.dir.clone() {
                    None => {
                        let dir = crate::storage::add_profile_with(&trimmed, Some(ed.color));
                        if ed.copy_bookmarks {
                            if let (Some(from), Some(to)) = (
                                crate::storage::data_dir(),
                                crate::storage::profile_folder(&dir),
                            ) {
                                let _ = std::fs::create_dir_all(&to);
                                let _ = std::fs::copy(
                                    from.join("bookmarks.json"),
                                    to.join("bookmarks.json"),
                                );
                            }
                        }
                        if ed.shortcut {
                            let (d, n) = (dir.clone(), trimmed.clone());
                            let out = st.worker_note.clone();
                            std::thread::spawn(move || {
                                if let Err(e) = crate::storage::desktop_shortcut(&d, &n) {
                                    if let Ok(mut slot) = out.lock() {
                                        *slot = Some(format!(
                                            "Created {n}, but couldn't add the shortcut: {e}"
                                        ));
                                    }
                                }
                            });
                        }
                        action = Some(SettingsAction::OpenProfile(dir));
                        st.note = Some(format!(
                            "Created {trimmed} and opened it in a new window{}",
                            if ed.shortcut {
                                ", with a desktop shortcut."
                            } else {
                                "."
                            }
                        ));
                    }
                    Some(dir) => {
                        let mut b = crate::storage::profile_book();
                        if let Some(p) = b.get_mut(&dir) {
                            p.name = trimmed.clone();
                            p.color = Some(ed.color);
                        } else if !dir.is_empty() {
                            b.profiles.push(crate::storage::ProfileInfo {
                                dir: dir.clone(),
                                name: trimmed.clone(),
                                color: Some(ed.color),
                                last_used: 0,
                            });
                        }
                        crate::storage::save_profile_book(&b);
                        crate::storage::refresh_look();
                        st.note = Some("Saved.".into());
                    }
                }
                close = true;
                reload = true;
            }
            if close {
                st.editor = None;
            }
        }

        // Delete.
        if let Some(dir) = st.deleting.clone() {
            ui.add_space(14.0);
            let red = Color32::from_rgb(248, 113, 113);
            let name = book
                .get(&dir)
                .map(|p| p.label())
                .unwrap_or_else(|| dir.clone());
            let mut close = false;
            // A profile with a PIN can only be deleted with its PIN (nobody
            // else at this PC can wipe it from another profile).
            let folder = crate::storage::profile_folder(&dir);
            let locked = folder
                .as_ref()
                .is_some_and(|f| crate::profile_lock::has_pin_in(f));
            pages::card_frame()
                .stroke(Stroke::new(1.0_f32, with_alpha(red, 110)))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let size = size_of(&dir).map(|s| format!(" ({s})")).unwrap_or_default();
                    if locked {
                        st.delete_pin.retain(|c| c.is_ascii_digit());
                        st.delete_pin.truncate(8);
                        row(
                            ui,
                            &format!("{name}'s PIN"),
                            st.delete_error.as_deref().unwrap_or("This profile is locked with a PIN"),
                            false,
                            |ui| {
                                secret_field(ui, "lumox_prof_del_pin", &mut st.delete_pin, "PIN", 200.0);
                            },
                        );
                    }
                    row(
                        ui,
                        &format!("Delete “{name}”?"),
                        &format!("Its bookmarks, history, saved passwords, cookies and settings{size} are removed from this PC. This can't be undone."),
                        true,
                        |ui| {
                            if pill(ui, "Delete profile", !locked || st.delete_pin.len() >= 4) {
                                if locked {
                                    let mut l = crate::profile_lock::LockFile::load_in(
                                        folder.as_deref().unwrap_or(std::path::Path::new("")),
                                    );
                                    let wait = l.wait_left();
                                    let ok = wait == 0 && l.unlock_pin(&st.delete_pin).is_some();
                                    st.delete_pin.clear();
                                    if !ok {
                                        let wait = l.wait_left().max(wait);
                                        st.delete_error = Some(if wait > 0 {
                                            format!("Wrong PIN. Wait {wait} s, then try again")
                                        } else {
                                            "Wrong PIN".to_string()
                                        });
                                        return;
                                    }
                                }
                                match crate::storage::delete_profile(&dir) {
                                    Ok(()) => st.note = Some(format!("Deleted {name}.")),
                                    Err(e) => st.note = Some(format!("Couldn't delete {name}: {e}")),
                                }
                                close = true;
                                reload = true;
                            }
                            if pill(ui, "Keep it", true) {
                                close = true;
                            }
                        },
                    );
                });
            if close {
                st.deleting = None;
                st.delete_pin.clear();
                st.delete_error = None;
            }
        }
        if let Some(n) = &st.note {
            note(ui, n);
        }
        if reload {
            st.book = None;
            st.sized_at = 0.0;
        }

        // Start-up and other windows.
        ui.add_space(14.0);
        card(ui, |ui| {
            let mut b = book.clone();
            let hints = [
                format!("Opens {}", b.main.label()),
                "Opens the profile you used last".to_string(),
                "Shows a profile picker before the first window".to_string(),
            ];
            row(
                ui,
                "When Lumox starts",
                &hints[(b.start as usize).min(2)],
                false,
                |ui| {
                    if let Some(i) = pages::segmented(
                        ui,
                        "lumox_prof_start",
                        &["Main profile", "Last used", "Ask me"],
                        (b.start as usize).min(2),
                        &[true; 3],
                    ) {
                        // Re-read first, so a change made in another window isn't lost.
                        b = crate::storage::profile_book();
                        b.start = i as u8;
                        crate::storage::save_profile_book(&b);
                        st.book = Some(b.clone());
                    }
                },
            );
            row(
                ui,
                "Guest and private windows",
                "Start empty, and forget everything when they close",
                true,
                |ui| {
                    if pill(ui, "Private", true) {
                        action = Some(SettingsAction::NewWindow("private".into()));
                    }
                    if pill(ui, "Guest", true) {
                        action = Some(SettingsAction::NewWindow("guest".into()));
                    }
                },
            );
        });
        action
    }
}

// ── Building blocks ──────────────────────────────────────────────────────────

/// The mockup's `.card`.
fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    pages::card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = vec2(10.0, 0.0);
        add(ui);
    });
}

/// One `.it` row: title + description on the left, control on the right,
/// a hairline below unless it's the last row of its card.
fn row(ui: &mut egui::Ui, title: &str, sub: &str, last: bool, control: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(15.0);
    ui.horizontal(|ui| {
        ui.set_min_height(if sub.is_empty() { 26.0 } else { 40.0 });
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 3.0);
            ui.set_max_width((ui.available_width() * 0.5).max(260.0));
            ui.label(
                RichText::new(title)
                    .size(14.0)
                    .color(Color32::from_rgb(244, 244, 245)),
            );
            if !sub.is_empty() {
                ui.label(
                    RichText::new(sub)
                        .size(12.5)
                        .color(Color32::from_rgb(139, 139, 149)),
                );
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
    ui.add_space(15.0);
    if !last {
        divider(ui);
    }
}

fn divider(ui: &mut egui::Ui) {
    let r = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [pos2(r.left(), r.top()), pos2(r.right(), r.top())],
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 12)),
    );
}

fn toggle_row(ui: &mut egui::Ui, title: &str, sub: &str, id: &str, value: &mut bool, last: bool) {
    row(ui, title, sub, last, |ui| {
        let rect = alloc_toggle(ui);
        if crate::extensions_page::toggle(ui, rect, id, *value).clicked() {
            *value = !*value;
        }
    });
}

fn alloc_toggle(ui: &mut egui::Ui) -> Rect {
    ui.allocate_exact_size(vec2(44.0, 26.0), Sense::hover()).0
}

/// "COMING SOON" in place of a control that doesn't exist yet.
fn soon(ui: &mut egui::Ui) {
    ui.label(
        RichText::new("COMING SOON")
            .size(11.0)
            .monospace()
            .color(MUTED),
    );
}

fn note(ui: &mut egui::Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).size(12.0).color(MUTED));
}

/// The mockup's `.lk` link button: a 32 px outlined pill.
fn pill(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
    let w = ui
        .painter()
        .layout_no_wrap(label.into(), FontId::proportional(12.5), Color32::WHITE)
        .size()
        .x
        + 28.0;
    let (rect, response) = ui.allocate_exact_size(
        vec2(w, 32.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hover =
        ui.ctx()
            .animate_bool_with_time(response.id.with("h"), response.hovered() && enabled, 0.25);
    let painter = ui.painter();
    if hover > 0.01 {
        let g = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 14,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(139, 92, 246, (60.0 * hover) as u8),
        };
        painter.add(g.as_shape(rect, 16u8));
    }
    painter.rect_filled(
        rect,
        CornerRadius::same(16),
        Color32::from_rgba_unmultiplied(255, 255, 255, (14.0 * hover) as u8),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(16),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 31)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.5),
        if enabled {
            Color32::from_rgb(212, 212, 216)
        } else {
            Color32::from_rgb(82, 82, 91)
        },
    );
    enabled && response.clicked()
}

/// The mockup's filter-list `.chip`; shows when a list is downloading or failed.
fn chip(ui: &mut egui::Ui, label: &str, on: &mut bool, status: Option<Status>) {
    let text = match &status {
        Some(Status::Fetching) => format!("{label} · downloading"),
        Some(Status::Failed(_)) => format!("{label} · couldn't download"),
        _ => label.to_string(),
    };
    let w = ui
        .painter()
        .layout_no_wrap(text.clone(), FontId::proportional(12.5), Color32::WHITE)
        .size()
        .x
        + 28.0;
    let (rect, response) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
    let response = match &status {
        Some(Status::Failed(e)) => response.on_hover_text(e.as_str()),
        _ => response,
    };
    if response.clicked() {
        *on = !*on;
    }
    let t = ui
        .ctx()
        .animate_bool_with_time(response.id.with("on"), *on, 0.35);
    let pop = 1.0 + 0.06 * (t * std::f32::consts::PI).sin();
    let rect = Rect::from_center_size(rect.center(), rect.size() * pop);
    let painter = ui.painter();
    let violet = Color32::from_rgb(139, 92, 246);
    if t > 0.01 {
        let g = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 14,
            spread: 0,
            color: with_alpha(violet, (85.0 * t) as u8),
        };
        painter.add(g.as_shape(rect, 16u8));
    }
    painter.rect_filled(
        rect,
        CornerRadius::same(16),
        with_alpha(violet, (34.0 * t) as u8),
    );
    let border = crate::ui::lerp_color(
        Color32::from_rgba_unmultiplied(255, 255, 255, 38),
        violet,
        t,
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(16),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    let fg = crate::ui::lerp_color(Color32::from_rgb(161, 161, 170), Color32::WHITE, t);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(12.5),
        fg,
    );
}

/// A round option button: violet→cyan dot when chosen.
fn radio(ui: &mut egui::Ui, id: (&str, usize), selected: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    let _ = id;
    let t = ui
        .ctx()
        .animate_bool_with_time(response.id.with("on"), selected, 0.3);
    let painter = ui.painter();
    let c = rect.center();
    painter.circle_stroke(
        c,
        10.0,
        Stroke::new(
            1.5_f32,
            crate::ui::lerp_color(
                Color32::from_rgba_unmultiplied(255, 255, 255, 64),
                Color32::from_rgb(139, 92, 246),
                t,
            ),
        ),
    );
    if t > 0.01 {
        let g = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 12,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(139, 92, 246, (150.0 * t) as u8),
        };
        painter.add(g.as_shape(Rect::from_center_size(c, Vec2::splat(12.0)), 6u8));
        let inner = Rect::from_center_size(c, Vec2::splat(12.0 * t));
        crate::ui::gradient_rect(
            painter,
            inner,
            6.0 * t,
            135.0,
            &[
                Color32::from_rgb(139, 92, 246),
                Color32::from_rgb(34, 211, 238),
            ],
        );
    }
    response.clicked()
}

/// A single-line field in the dark capsule style.
fn text_field(ui: &mut egui::Ui, id: &str, text: &mut String, hint: &str, width: f32) {
    text_field_ex(ui, id, text, hint, width, false);
}

/// A text field that shows dots (PINs, the recovery password).
fn secret_field(ui: &mut egui::Ui, id: &str, text: &mut String, hint: &str, width: f32) {
    text_field_ex(ui, id, text, hint, width, true);
}

fn text_field_ex(
    ui: &mut egui::Ui,
    id: &str,
    text: &mut String,
    hint: &str,
    width: f32,
    password: bool,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
    let id = Id::new(id);
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(18), Color32::from_rgb(10, 10, 13));
    let border = if focused {
        Color32::from_rgb(139, 92, 246)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 38)
    };
    if focused {
        let g = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 14,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(139, 92, 246, 85),
        };
        painter.add(g.as_shape(rect, 18u8));
    }
    painter.rect_stroke(
        rect,
        CornerRadius::same(18),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    let inner = Rect::from_min_max(
        pos2(rect.left() + 14.0, rect.center().y - 9.0),
        pos2(rect.right() - 14.0, rect.center().y + 9.0),
    );
    ui.scope(|ui| {
        let v = ui.visuals_mut();
        v.extreme_bg_color = Color32::TRANSPARENT;
        v.widgets.inactive.bg_stroke = Stroke::NONE;
        v.widgets.hovered.bg_stroke = Stroke::NONE;
        v.widgets.active.bg_stroke = Stroke::NONE;
        v.selection.stroke = Stroke::new(0.0_f32, Color32::WHITE);
        let r = ui.put(
            inner,
            egui::TextEdit::singleline(text)
                .id(id)
                .password(password)
                .font(FontId::monospace(12.5))
                .margin(egui::Margin::ZERO)
                .vertical_align(egui::Align::Center)
                .hint_text(crate::ui::truncate(hint, 40)),
        );
        crate::page_controls::text_menu(&r, id, text, false, password);
    });
}

/// One of several choices, as a chip (true when it was picked just now).
fn choice(ui: &mut egui::Ui, label: &str, selected: bool) -> bool {
    let mut on = selected;
    chip(ui, label, &mut on, None);
    on != selected && !selected
}

/// A QR code, dark on white, about `size` points wide.
fn qr_code(ui: &mut egui::Ui, text: &str, size: f32) {
    let Ok(code) = qrcode::QrCode::new(text.as_bytes()) else {
        return;
    };
    let n = code.width();
    let colors = code.to_colors();
    let quiet = 3;
    let total = (n + 2 * quiet) as f32;
    let m = (size / total).floor().max(2.0);
    let (r, _) = ui.allocate_exact_size(Vec2::splat(m * total), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(r, CornerRadius::same(10), Color32::WHITE);
    for y in 0..n {
        for x in 0..n {
            if matches!(colors[y * n + x], qrcode::Color::Dark) {
                painter.rect_filled(
                    Rect::from_min_size(
                        r.min + vec2((x + quiet) as f32 * m, (y + quiet) as f32 * m),
                        Vec2::splat(m),
                    ),
                    CornerRadius::ZERO,
                    Color32::from_rgb(10, 10, 13),
                );
            }
        }
    }
}

/// "✓ Recovery password" / "Recovery password · not set".
fn way_chip(ui: &mut egui::Ui, label: &str, set: bool) {
    let text = if set {
        format!("✓ {label}")
    } else {
        format!("{label} · not set")
    };
    let w = ui
        .painter()
        .layout_no_wrap(text.clone(), FontId::proportional(12.0), Color32::WHITE)
        .size()
        .x
        + 24.0;
    let (r, _) = ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
    let (border, ink) = if set {
        (
            Color32::from_rgba_unmultiplied(52, 211, 153, 136),
            Color32::from_rgb(110, 231, 183),
        )
    } else {
        (Color32::from_rgba_unmultiplied(255, 255, 255, 36), MUTED)
    };
    ui.painter().rect_stroke(
        r,
        CornerRadius::same(14),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(12.0),
        ink,
    );
}

/// The authenticator key, in groups of four.
fn grouped_key(secret: &[u8]) -> String {
    let b = crate::profile_lock::base32(secret);
    b.as_bytes()
        .chunks(4)
        .map(|c| String::from_utf8_lossy(c).to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The mockup's `.sw` rim swatch: a 40 px conic disc; chosen = coloured ring,
/// glow and a slight grow.
fn swatch(ui: &mut egui::Ui, index: usize, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(46.0), Sense::click());
    let response = response.on_hover_text(PALETTES[index].0);
    let painter = ui.painter();
    let grow = ui
        .ctx()
        .animate_bool_with_time(Id::new(("lumox_swatch", index)), selected, 0.45);
    let c = rect.center();
    let r = 20.0 * (1.0 + 0.08 * grow);
    let tint = [
        Color32::from_rgb(139, 92, 246),
        Color32::from_rgb(34, 211, 238),
        Color32::from_rgb(244, 63, 94),
        Color32::WHITE,
    ][index];
    if grow > 0.01 {
        let glow = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 22,
            spread: 0,
            color: with_alpha(tint, (200.0 * grow) as u8),
        };
        painter.add(glow.as_shape(Rect::from_center_size(c, Vec2::splat(r * 2.0)), r as u8));
    }
    let stops: Vec<Color32> = if index == 0 {
        RIM.to_vec()
    } else {
        PALETTES[index].1.to_vec()
    };
    let steps = 48;
    for k in 0..steps {
        let a0 = TAU * k as f32 / steps as f32 - TAU / 4.0;
        let a1 = TAU * (k + 1) as f32 / steps as f32 - TAU / 4.0;
        let color = crate::ui::gradient_at(&stops, (k as f32 + 0.5) / steps as f32);
        let p = |a: f32| Pos2::new(c.x + r * a.cos(), c.y + r * a.sin());
        painter.add(egui::Shape::convex_polygon(
            vec![c, p(a0), p(a1)],
            color,
            Stroke::NONE,
        ));
    }
    if grow > 0.01 {
        // 2 px black gap, then a 2 px ring in the palette colour.
        painter.circle_stroke(c, r + 1.0, Stroke::new(2.0_f32, Color32::BLACK));
        painter.circle_stroke(
            c,
            r + 3.0,
            Stroke::new(2.0_f32, with_alpha(tint, (255.0 * grow) as u8)),
        );
    }
    response
}

/// Open a Windows Settings page (or any URI) with the system handler.
fn open_external(uri: &str) {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(uri).spawn();
    #[cfg(not(windows))]
    let _ = uri;
}

/// The mockup's nav icons (24-unit SVG paths at 17 px).
fn section_icon(painter: &egui::Painter, i: usize, c: Pos2, color: Color32) {
    let k = 17.0 / 24.0;
    let p = |x: f32, y: f32| pos2(c.x + (x - 12.0) * k, c.y + (y - 12.0) * k);
    let s = Stroke::new(1.6_f32, color);
    let circle = |x: f32, y: f32, r: f32| painter.circle_stroke(p(x, y), r * k, s);
    let line = |pts: &[(f32, f32)]| painter.line(pts.iter().map(|&(x, y)| p(x, y)).collect(), s);
    let arc = |cx: f32, cy: f32, r: f32, a0: f32, a1: f32| {
        let pts: Vec<Pos2> = (0..=16)
            .map(|n| {
                let a = (a0 + (a1 - a0) * n as f32 / 16.0).to_radians();
                p(cx + r * a.cos(), cy + r * a.sin())
            })
            .collect();
        painter.line(pts, s);
    };
    match SECTIONS[i] {
        "You and sync" => {
            circle(12.0, 8.0, 4.0);
            arc(12.0, 21.0, 8.0, 180.0, 360.0);
        }
        "Autofill and passwords" => {
            circle(15.0, 11.0, 4.0);
            line(&[(11.1, 12.0), (3.0, 12.0), (3.0, 15.0)]);
            line(&[(6.0, 12.0), (6.0, 15.0)]);
            line(&[(9.0, 12.0), (9.0, 15.0)]);
        }
        "Privacy and security" => {
            let mut pts = vec![p(12.0, 3.0), p(20.0, 6.0), p(20.0, 12.0)];
            pts.extend(crate::ui::cubic(
                p(20.0, 12.0),
                p(20.0, 16.5),
                p(16.6, 20.2),
                p(12.0, 21.0),
                10,
            ));
            pts.extend(crate::ui::cubic(
                p(12.0, 21.0),
                p(7.4, 20.2),
                p(4.0, 16.5),
                p(4.0, 12.0),
                10,
            ));
            pts.push(p(4.0, 6.0));
            painter.add(egui::Shape::closed_line(pts, s));
        }
        "Performance" => {
            painter.add(egui::Shape::closed_line(
                vec![
                    p(13.0, 2.0),
                    p(4.0, 14.0),
                    p(11.0, 14.0),
                    p(10.0, 22.0),
                    p(19.0, 10.0),
                    p(12.0, 10.0),
                ],
                s,
            ));
        }
        "Appearance" => {
            circle(12.0, 12.0, 9.0);
            painter.circle_filled(p(8.5, 10.0), 1.3, color);
            painter.circle_filled(p(12.0, 7.5), 1.3, color);
            painter.circle_filled(p(15.5, 10.0), 1.3, color);
        }
        "Built-in extensions" => {
            line(&[(9.0, 4.0), (13.0, 4.0), (13.0, 7.0)]);
            arc(15.0, 7.0, 2.0, 180.0, 0.0);
            line(&[
                (17.0, 7.0),
                (17.0, 4.0),
                (20.0, 4.0),
                (20.0, 10.0),
                (17.0, 10.0),
            ]);
            arc(17.0, 12.0, 2.0, 270.0, 90.0);
            line(&[
                (17.0, 14.0),
                (20.0, 14.0),
                (20.0, 20.0),
                (4.0, 20.0),
                (4.0, 14.0),
                (7.0, 14.0),
            ]);
            arc(7.0, 12.0, 2.0, 90.0, -90.0);
            line(&[(7.0, 10.0), (4.0, 10.0), (4.0, 4.0), (9.0, 4.0)]);
        }
        "Search engine" => {
            circle(11.0, 11.0, 7.0);
            line(&[(20.0, 20.0), (16.0, 16.0)]);
        }
        "Default browser" => {
            painter.rect_stroke(
                Rect::from_min_max(p(3.0, 5.0), p(21.0, 19.0)),
                CornerRadius::same(2),
                s,
                StrokeKind::Middle,
            );
            line(&[(3.0, 9.0), (21.0, 9.0)]);
        }
        "On startup" => {
            line(&[(12.0, 3.0), (12.0, 12.0)]);
            arc(12.0, 13.0, 8.0, -45.0, 225.0);
        }
        "Languages" => {
            line(&[(3.0, 5.0), (13.0, 5.0)]);
            line(&[(8.0, 3.0), (8.0, 5.0)]);
            line(&[(5.0, 9.0), (8.5, 13.0), (12.0, 15.0)]);
            line(&[(11.0, 5.0), (9.0, 10.0), (4.0, 14.0)]);
            line(&[(13.0, 21.0), (17.0, 11.0), (21.0, 21.0)]);
            line(&[(14.5, 18.0), (19.5, 18.0)]);
        }
        "Downloads" => {
            line(&[(12.0, 4.0), (12.0, 15.0)]);
            line(&[(7.0, 10.0), (12.0, 15.0), (17.0, 10.0)]);
            line(&[(5.0, 20.0), (19.0, 20.0)]);
        }
        "Accessibility" => {
            circle(12.0, 4.0, 2.0);
            line(&[(4.0, 8.0), (12.0, 10.0), (20.0, 8.0)]);
            line(&[(12.0, 10.0), (12.0, 15.0), (9.0, 21.0)]);
            line(&[(12.0, 15.0), (15.0, 21.0)]);
        }
        "System" => {
            painter.rect_stroke(
                Rect::from_min_max(p(4.0, 4.0), p(20.0, 16.0)),
                CornerRadius::same(1),
                s,
                StrokeKind::Middle,
            );
            line(&[(8.0, 20.0), (16.0, 20.0)]);
            line(&[(12.0, 16.0), (12.0, 20.0)]);
        }
        "Reset settings" => {
            arc(12.0, 12.0, 8.0, 180.0, 495.0);
            line(&[(4.0, 4.0), (4.0, 9.0), (9.0, 9.0)]);
        }
        "Extensions" => {
            painter.add(egui::Shape::closed_line(
                vec![
                    p(12.0, 2.0),
                    p(21.0, 7.0),
                    p(21.0, 17.0),
                    p(12.0, 22.0),
                    p(3.0, 17.0),
                    p(3.0, 7.0),
                ],
                s,
            ));
        }
        _ => {
            circle(12.0, 12.0, 9.0);
            line(&[(12.0, 11.0), (12.0, 16.0)]);
            painter.circle_filled(p(12.0, 8.0), 1.2, color);
        }
    }
}
