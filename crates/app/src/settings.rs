//! Native settings window (`islet --settings`) rendered with GPUI + GPUI Component.
//!
//! The preview uses the same theme runtimes and wgpu renderer as the wallpaper host:
//! frames are rendered offscreen and handed to GPUI as a `RenderImage`. Changes are
//! persisted to `config.json`, which the running wallpaper host polls and applies live.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::component::{
    button::*,
    scroll::ScrollableElement as _,
    slider::{Slider, SliderEvent, SliderState},
    switch::Switch,
    ActiveTheme as _, Icon, Sizable as _, StyledExt as _, Theme, ThemeMode,
};
use gpui_kit::{
    div, img, prelude::FluentBuilder as _, px, rgb, rgba, size, App, AppContext as _, Bounds,
    ClickEvent, Context, Entity, FontWeight, Hsla, ImageSource, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, Render, RenderImage, SharedString, StatefulInteractiveElement as _,
    Styled, StyledImage as _, Subscription, TitlebarOptions, Window, WindowBounds, WindowOptions,
};
use islet_config::{load_config, normalize_language, Appearance, Config, Paths};
use islet_i18n::{system_languages, Translator};
use islet_platform_api::{BlockedInfo, PlatformKind, PreviewIconState};
use islet_protocol::{
    normalize_seed, param_spec, IconRect, ParamKind, ThemeId, ThemeMeta, ThemeValues,
};
use islet_render::{Gpu, OffscreenTarget, SceneRenderer};
use islet_settings_ui::{
    autostart_banner, param_groups, preview_footer, theme_cards, ParamControl,
};
use islet_share::{
    default_file_name, sample_overlay, SampleGlyphKind, ShareKind, SAMPLE_APPS, SAMPLE_BADGES,
};

use crate::autostart;
use crate::preview_worker::{PreviewCommand, PreviewOutput, PreviewWorker};
use crate::runtime::SceneRuntime;
use crate::sample::{default_anchor_icons, sample_icons};

const PREVIEW_BOX_W: f32 = 306.0;
const RESET_ICON_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/></svg>"#;

#[derive(Clone, Copy)]
struct Palette {
    bg: Hsla,
    panel: Hsla,
    panel2: Hsla,
    line: Hsla,
    text: Hsla,
    muted: Hsla,
    faint: Hsla,
    accent: Hsla,
    accent_ink: Hsla,
    selection: Hsla,
}

fn hsla_hex(hex: u32) -> Hsla {
    rgb(hex).into()
}

fn hsla_rgba(v: u32) -> Hsla {
    rgba(v).into()
}

fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            bg: hsla_hex(0x171717),
            panel: hsla_hex(0x232322),
            panel2: hsla_hex(0x30302e),
            line: hsla_hex(0x42423e),
            text: hsla_hex(0xf5f5f1),
            muted: hsla_hex(0xb7b7b0),
            faint: hsla_hex(0x999991),
            accent: hsla_hex(0xf5f5f1),
            accent_ink: hsla_hex(0x171717),
            selection: hsla_rgba(0xa0a0a073),
        }
    } else {
        Palette {
            bg: hsla_hex(0xffffff),
            panel: hsla_hex(0xf5f5f3),
            panel2: hsla_hex(0xebebe8),
            line: hsla_hex(0xdeded9),
            text: hsla_hex(0x171717),
            muted: hsla_hex(0x646461),
            faint: hsla_hex(0x80807c),
            accent: hsla_hex(0x171717),
            accent_ink: hsla_hex(0xffffff),
            selection: hsla_rgba(0x8080808c),
        }
    }
}

pub fn run() -> Result<(), String> {
    let paths = Paths::current();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let paths = paths.clone();
            let view = cx.new(|cx| SettingsView::new(paths, cx));
            let bounds = Bounds::centered(None, size(px(1180.0), px(780.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                app_id: Some("tech.nexora-studios.islet".into()),
                icon: crate::tray::window_icon(),
                titlebar: Some(TitlebarOptions {
                    title: Some("Islet Settings".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let view_for_window = view.clone();
            gpui_kit::open_window(options, cx, move |window, cx| {
                view_for_window.update(cx, |view, cx| view.attach_window(window, cx));
                view_for_window.clone()
            })
            .detach();
        });
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    Wallpaper,
    General,
}

struct SettingsView {
    paths: Paths,
    config: Config,
    metas: Vec<&'static ThemeMeta>,
    translator: Translator,
    sys_langs: Vec<String>,
    preview_worker: Option<PreviewWorker>,
    preview_error: Option<String>,
    preview_image: Option<Arc<RenderImage>>,
    preview_images: HashMap<ThemeId, Arc<RenderImage>>,
    preview_icons: Vec<IconRect>,
    preview_w: f32,
    preview_h: f32,
    preview_scale: f64,
    preview_state: PreviewIconState,
    preview_time: f64,
    last_layout_poll: Option<Instant>,
    theme_fingerprint: u64,
    last_theme_scan: Option<Instant>,
    dirty_since: Option<Instant>,
    _appearance_sub: Option<Subscription>,
    sliders: HashMap<&'static str, Entity<SliderState>>,
    _slider_subs: Vec<Subscription>,
    tab: SettingsTab,
    share_modal: Option<ShareModal>,
    saved_flash_until: Option<Instant>,
    status_error: Option<String>,
    autostart_warning: Option<BlockedInfo>,
}

#[derive(Clone)]
struct ShareModal {
    title: String,
    body: String,
    path: Option<PathBuf>,
}

fn initial_preview_layout() -> (f32, f32, f64, Vec<IconRect>, PreviewIconState) {
    #[cfg(target_os = "linux")]
    {
        if let Some(layout) = islet_platform_linux::plasma_positions::detect_layout() {
            let w = layout.logical_w as f32;
            let h = layout.logical_h as f32;
            if layout.icons.is_empty() {
                return (
                    w,
                    h,
                    layout.scale,
                    default_anchor_icons(w, h),
                    PreviewIconState::Grid,
                );
            }
            let state = PreviewIconState::Exact(layout.icons.len());
            return (w, h, layout.scale, layout.icons, state);
        }
    }
    let icons = sample_icons(PlatformKind::current(), 1920.0, 1080.0);
    (1920.0, 1080.0, 1.0, icons, PreviewIconState::Grid)
}

impl SettingsView {
    fn new(paths: Paths, cx: &mut Context<Self>) -> Self {
        let metas = crate::theme_registry::metas();
        let loaded = load_config(&paths, &metas);
        let mut config = loaded.config;
        let mut autostart_warning = None;
        if let Some(service) = autostart::current_service() {
            let wanted = config.autostart;
            if let Ok(enabled) = service.is_enabled() {
                if wanted && !enabled {
                    autostart_warning = service.blocked_info();
                }
                config.autostart = enabled;
            }
        }
        crate::theme_registry::ensure_seeds(&mut config);
        let sys_langs = system_languages();
        let translator = Translator::for_setting(&config.language, &sys_langs);
        let appearance = config.appearance;
        apply_appearance(appearance, None, cx);
        let (preview_w, preview_h, preview_scale, preview_icons, preview_state) =
            initial_preview_layout();

        // Create slider entities for every numeric parameter of both themes and subscribe to
        // their change events.
        let mut sliders: HashMap<&'static str, Entity<SliderState>> = HashMap::new();
        let mut slider_subs: Vec<Subscription> = Vec::new();
        for meta in &metas {
            for spec in meta.params() {
                if let ParamKind::Slider {
                    min,
                    max,
                    step,
                    default,
                    ..
                } = &spec.kind
                {
                    let state = cx.new(|_| {
                        SliderState::new()
                            .min(*min as f32)
                            .max(*max as f32)
                            .step(*step as f32)
                            .default_value(*default as f32)
                    });
                    let key = spec.key;
                    let sub =
                        cx.subscribe(&state, move |this: &mut Self, _, ev: &SliderEvent, cx| {
                            let value = match ev {
                                SliderEvent::Change(v) | SliderEvent::Release(v) => v.end() as f64,
                            };
                            this.apply_param(key, value, cx);
                        });
                    sliders.insert(key, state);
                    slider_subs.push(sub);
                }
            }
        }

        let mut app = Self {
            paths,
            config,
            metas,
            translator,
            sys_langs,
            preview_worker: None,
            preview_error: None,
            preview_image: None,
            preview_images: crate::theme_registry::current()
                .packages()
                .iter()
                .filter_map(|package| {
                    package
                        .preview
                        .as_deref()
                        .and_then(decode_render_image)
                        .map(|image| (package.id(), image))
                })
                .collect(),
            preview_icons,
            preview_w,
            preview_h,
            preview_scale,
            preview_state,
            preview_time: 2.6,
            last_layout_poll: None,
            theme_fingerprint: crate::theme_registry::fingerprint(),
            last_theme_scan: None,
            dirty_since: None,
            _appearance_sub: None,
            sliders,
            _slider_subs: slider_subs,
            tab: if std::env::var("ISLET_SETTINGS_TAB").as_deref() == Ok("general") {
                SettingsTab::General
            } else {
                SettingsTab::Wallpaper
            },
            share_modal: None,
            saved_flash_until: None,
            status_error: None,
            autostart_warning,
        };
        let initial_values = app.config.theme_values(app.active_meta());
        let initial_seed = app.config.seed_of(app.config.theme).unwrap_or(42);
        app.preview_worker = Some(PreviewWorker::spawn(
            app.config.theme,
            initial_values,
            initial_seed,
            app.preview_icons.clone(),
            app.preview_w,
            app.preview_h,
            app.preview_scale,
        ));

        // Background ticker: drives the preview animation and polls desktop icon layout.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            if this
                .update(cx, |view, cx| {
                    view.tick(cx);
                })
                .is_err()
            {
                break;
            }
        })
        .detach();

        app
    }

    fn active_meta(&self) -> &'static ThemeMeta {
        crate::theme_registry::meta(self.config.theme)
            .or_else(|| self.metas.first().copied())
            .expect("at least one built-in theme package must load")
    }

    fn active_values(&self) -> (ThemeValues, u32) {
        let meta = self.active_meta();
        let values = self.config.theme_values(meta);
        let seed = self
            .config
            .seed_of(self.config.theme)
            .or_else(|| crate::theme_registry::package(self.config.theme).map(|p| p.default_seed))
            .unwrap_or(42);
        (values, seed)
    }

    fn mark_dirty(&mut self, cx: &mut Context<Self>) {
        self.dirty_since = Some(Instant::now());
        cx.notify();
    }

    fn apply_param(&mut self, key: &str, value: f64, cx: &mut Context<Self>) {
        let meta = self.active_meta();
        let mut values = self.config.theme_values(meta);
        let Ok(valid) = values.set(key, value) else {
            self.status_error = Some(format!("unknown parameter: {key}"));
            cx.notify();
            return;
        };
        self.config.set_theme_values(meta, &values);
        self.status_error = None;
        self.dirty_since = Some(Instant::now());
        if let Some(worker) = &self.preview_worker {
            worker.send(PreviewCommand::Params(vec![(key.to_string(), valid)]));
        }
        cx.notify();
    }

    fn reset_param(&mut self, key: &str, cx: &mut Context<Self>) {
        let meta = self.active_meta();
        let Some(spec) = param_spec(meta, key) else {
            return;
        };
        self.apply_param(key, spec.default_value(), cx);
    }

    fn switch_theme(&mut self, id: ThemeId, cx: &mut Context<Self>) {
        if crate::theme_registry::package(id).is_none() {
            self.status_error = Some(format!("theme package '{id}' is not installed"));
            cx.notify();
            return;
        }
        self.config.theme = id;
        self.status_error = None;
        self.dirty_since = Some(Instant::now());
        self.preview_time = 2.6;
        self.send_preview_theme();
        cx.notify();
    }

    #[allow(dead_code)]
    fn reseed(&mut self, cx: &mut Context<Self>) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as u64 + d.as_secs() * 1_000_000)
            .unwrap_or(12345);
        let seed = normalize_seed(nanos as u32);
        self.config.set_seed(self.config.theme, seed);
        self.dirty_since = Some(Instant::now());
        if let Some(worker) = &self.preview_worker {
            worker.send(PreviewCommand::Seed(seed));
        }
        cx.notify();
    }

    fn set_language(&mut self, setting: &str, cx: &mut Context<Self>) {
        self.config.language = normalize_language(setting);
        self.translator = Translator::for_setting(&self.config.language, &self.sys_langs);
        self.mark_dirty(cx);
    }

    fn set_autostart(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if let Some(service) = autostart::current_service() {
            if let Err(err) = service.set(enabled) {
                self.status_error = Some(err.to_string());
            }
        }
        self.config.autostart = enabled;
        self.mark_dirty(cx);
    }

    fn set_appearance(
        &mut self,
        appearance: Appearance,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self.config.appearance = appearance;
        self.dirty_since = Some(Instant::now());
        apply_appearance(appearance, window, cx);
        cx.notify();
    }

    fn attach_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        apply_appearance(self.config.appearance, Some(window), cx);
        self._appearance_sub = Some(cx.observe_window_appearance(window, |this, window, cx| {
            if this.config.appearance == Appearance::System {
                apply_appearance(Appearance::System, Some(window), cx);
                cx.notify();
            }
        }));
    }

    /// Called from the background ticker every ~100ms.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if let Some(since) = self.dirty_since {
            if since.elapsed() >= Duration::from_millis(220) {
                self.save_config_now(cx);
            }
        }
        self.poll_desktop_icons();
        self.poll_theme_folder(cx);
        if let Some(worker) = &self.preview_worker {
            match worker.try_recv_latest() {
                Ok(Some(PreviewOutput::Frame {
                    pixels,
                    width,
                    height,
                })) => {
                    self.preview_image = Some(pixels_to_render_image(&pixels, width, height));
                }
                Ok(Some(PreviewOutput::Error(err))) | Err(err) => {
                    self.preview_error = Some(err);
                }
                Ok(None) => {}
            }
        }
        self.preview_time += 0.1;
        cx.notify();
    }

    fn poll_theme_folder(&mut self, cx: &mut Context<Self>) {
        let due = self
            .last_theme_scan
            .map(|at| at.elapsed() >= Duration::from_millis(700))
            .unwrap_or(true);
        if !due {
            return;
        }
        self.last_theme_scan = Some(Instant::now());
        let fingerprint = crate::theme_registry::fingerprint();
        if fingerprint == self.theme_fingerprint {
            return;
        }
        self.theme_fingerprint = fingerprint;
        let registry = crate::theme_registry::reload();
        self.refresh_theme_catalog(&registry, cx);
    }

    fn refresh_theme_catalog(
        &mut self,
        registry: &islet_theme_pack::ThemeRegistry,
        cx: &mut Context<Self>,
    ) {
        let old_active = crate::theme_registry::meta(self.config.theme);
        self.metas = registry.metas();
        self.preview_images = registry
            .packages()
            .iter()
            .filter_map(|package| {
                package
                    .preview
                    .as_deref()
                    .and_then(decode_render_image)
                    .map(|image| (package.id(), image))
            })
            .collect();

        // Fall back to the first available theme if the selected package disappeared.
        let mut active_changed = false;
        if !self.metas.iter().any(|meta| meta.id == self.config.theme) {
            if let Some(fallback) = self.metas.first().copied() {
                let missing = self.config.theme;
                self.config.theme = fallback.id;
                self.status_error = Some(format!(
                    "主题包 '{}' 已被移除，已切换到 {}",
                    missing,
                    self.translator.theme_name(fallback)
                ));
                active_changed = true;
            }
        }
        crate::theme_registry::ensure_seeds(&mut self.config);
        if let Some(meta) = self
            .metas
            .iter()
            .copied()
            .find(|meta| meta.id == self.config.theme)
        {
            let values = self.config.theme_values(meta);
            self.config.set_theme_values(meta, &values);
            if old_active
                .map(|old| !std::ptr::eq(old, meta))
                .unwrap_or(true)
            {
                active_changed = true;
            }
        }

        // Rebuild slider entities and subscriptions for the new parameter catalog.
        let mut sliders: HashMap<&'static str, Entity<SliderState>> = HashMap::new();
        let mut slider_subs: Vec<Subscription> = Vec::new();
        for meta in &self.metas {
            for spec in meta.params() {
                if let ParamKind::Slider {
                    min,
                    max,
                    step,
                    default,
                    ..
                } = &spec.kind
                {
                    let state = cx.new(|_| {
                        SliderState::new()
                            .min(*min as f32)
                            .max(*max as f32)
                            .step(*step as f32)
                            .default_value(*default as f32)
                    });
                    let key = spec.key;
                    let sub =
                        cx.subscribe(&state, move |this: &mut Self, _, ev: &SliderEvent, cx| {
                            let value = match ev {
                                SliderEvent::Change(v) | SliderEvent::Release(v) => v.end() as f64,
                            };
                            this.apply_param(key, value, cx);
                        });
                    sliders.insert(key, state);
                    slider_subs.push(sub);
                }
            }
        }
        self.sliders = sliders;
        self._slider_subs = slider_subs;

        if active_changed {
            self.preview_time = 2.6;
            self.preview_error = None;
            self.send_preview_theme();
        }
        self.mark_dirty(cx);
    }

    fn poll_desktop_icons(&mut self) {
        let due = self
            .last_layout_poll
            .map(|at| at.elapsed() >= Duration::from_millis(500))
            .unwrap_or(true);
        if !due {
            return;
        }
        self.last_layout_poll = Some(Instant::now());
        #[cfg(target_os = "linux")]
        if let Some(layout) = islet_platform_linux::plasma_positions::detect_layout() {
            let w = layout.logical_w as f32;
            let h = layout.logical_h as f32;
            let scale = layout.scale;
            let dims_changed = (w - self.preview_w).abs() >= 0.5
                || (h - self.preview_h).abs() >= 0.5
                || (scale - self.preview_scale).abs() > 1e-4;
            if dims_changed {
                self.preview_w = w;
                self.preview_h = h;
                self.preview_scale = scale;
            }
            let (next_icons, next_state) = if layout.icons.is_empty() {
                (
                    default_anchor_icons(self.preview_w, self.preview_h),
                    PreviewIconState::Grid,
                )
            } else {
                (
                    layout.icons.clone(),
                    PreviewIconState::Exact(layout.icons.len()),
                )
            };
            if dims_changed {
                self.preview_icons = next_icons;
                self.preview_state = next_state;
                let (values, seed) = self.active_values();
                self.preview_time = 2.6;
                self.preview_image = None;
                self.preview_error = None;
                self.preview_worker = Some(PreviewWorker::spawn(
                    self.config.theme,
                    values,
                    seed,
                    self.preview_icons.clone(),
                    self.preview_w,
                    self.preview_h,
                    self.preview_scale,
                ));
            } else if next_icons != self.preview_icons {
                self.preview_icons = next_icons;
                self.preview_state = next_state;
                if let Some(worker) = &self.preview_worker {
                    worker.send(PreviewCommand::Icons(self.preview_icons.clone()));
                }
            }
        }
    }

    fn save_config_now(&mut self, cx: &mut Context<Self>) {
        self.dirty_since = None;
        if let Err(err) = self.config.save(&self.paths) {
            self.status_error = Some(err.to_string());
        }
        self.saved_flash_until = Some(Instant::now() + Duration::from_millis(1600));
        cx.notify();
    }

    fn send_preview_theme(&self) {
        let meta = self.active_meta();
        let values = self.config.theme_values(meta);
        let seed = self
            .config
            .seed_of(meta.id)
            .or_else(|| crate::theme_registry::package(meta.id).map(|p| p.default_seed))
            .unwrap_or(42);
        if let Some(worker) = &self.preview_worker {
            worker.send(PreviewCommand::Theme {
                theme: self.config.theme,
                values,
                seed,
            });
        }
    }

    fn build_general_tab(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let tr = self.translator.clone();
        let dark = cx.theme().is_dark();
        let pal = palette(dark);

        // ---------- appearance: description left, options right ----------
        let appearance_now = self.config.appearance;
        let mut appearance_seg = div()
            .h_flex()
            .flex_none()
            .w(px(300.0))
            .gap(px(3.0))
            .p(px(3.0))
            .rounded(px(10.0))
            .bg(pal.panel2);
        for (value, key, id) in [
            (
                Appearance::System,
                "ui.appearance.system",
                "appearance-system",
            ),
            (Appearance::Light, "ui.appearance.light", "appearance-light"),
            (Appearance::Dark, "ui.appearance.dark", "appearance-dark"),
        ] {
            let selected = appearance_now == value;
            appearance_seg = appearance_seg.child(
                div()
                    .id(id)
                    .flex_1()
                    .min_w(px(0.0))
                    .h_flex()
                    .justify_center()
                    .py(px(5.0))
                    .rounded(px(7.0))
                    .cursor_pointer()
                    .bg(if selected {
                        pal.accent
                    } else {
                        hsla_rgba(0x00000000)
                    })
                    .text_color(if selected { pal.accent_ink } else { pal.muted })
                    .text_size(px(11.0))
                    .font_weight(if selected {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .child(tr.t(key, &[]))
                    .on_click(cx.listener(
                        move |this, _ev: &ClickEvent, window: &mut Window, cx| {
                            this.set_appearance(value, Some(window), cx);
                        },
                    )),
            );
        }
        let appearance_section = div()
            .h_flex()
            .items_center()
            .justify_between()
            .gap(px(24.0))
            .py(px(18.0))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr.t("ui.appearance.title", &[])),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(pal.muted)
                            .child(tr.t("ui.appearance.hint", &[])),
                    ),
            )
            .child(appearance_seg);

        // ---------- language ----------
        let lang_setting = self.config.language.clone();
        let mut lang_seg = div()
            .h_flex()
            .flex_none()
            .w(px(340.0))
            .gap(px(3.0))
            .p(px(3.0))
            .rounded(px(10.0))
            .bg(pal.panel2);
        for (value, label) in [
            ("auto", tr.t("ui.lang.auto", &[])),
            ("zh-CN", "简体中文".to_string()),
            ("en", "English".to_string()),
        ] {
            let selected = lang_setting == value;
            lang_seg = lang_seg.child(
                div()
                    .id(SharedString::from(format!("lang-{value}")))
                    .flex_1()
                    .min_w(px(0.0))
                    .h_flex()
                    .justify_center()
                    .py(px(5.0))
                    .rounded(px(7.0))
                    .cursor_pointer()
                    .bg(if selected {
                        pal.accent
                    } else {
                        hsla_rgba(0x00000000)
                    })
                    .text_color(if selected { pal.accent_ink } else { pal.muted })
                    .text_size(px(11.0))
                    .font_weight(if selected {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .child(label)
                    .on_click(cx.listener(move |this, _ev: &ClickEvent, _window, cx| {
                        this.set_language(value, cx);
                    })),
            );
        }
        let language_section = div()
            .h_flex()
            .items_center()
            .justify_between()
            .gap(px(24.0))
            .py(px(18.0))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr.t("ui.language", &[])),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(pal.muted)
                            .child(tr.t("ui.language_hint", &[])),
                    ),
            )
            .child(lang_seg);

        // ---------- autostart ----------
        let autostart_checked = self.config.autostart;
        let warning = self.autostart_warning.clone().and_then(|info| {
            let banner = autostart_banner(Some(&info), &tr)?;
            Some(
                div()
                    .h_flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .p(px(10.0))
                    .rounded(px(10.0))
                    .bg(if dark {
                        pal.panel2
                    } else {
                        hsla_rgba(0xfcf0d6ff)
                    })
                    .text_color(if dark { pal.text } else { hsla_hex(0x3a3220) })
                    .child(
                        div()
                            .v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::BOLD)
                                    .child(banner.title),
                            )
                            .child(div().text_size(px(11.0)).child(banner.text)),
                    )
                    .child(
                        Button::new("dismiss-autostart-warn")
                            .label(banner.button_label)
                            .small()
                            .ghost()
                            .on_click(cx.listener(|this, _ev: &ClickEvent, _window, cx| {
                                this.autostart_warning = None;
                                this.config.autostart_warn_dismissed_version = this
                                    .config
                                    .autostart_warn_dismissed_version
                                    .saturating_add(1);
                                this.mark_dirty(cx);
                            })),
                    ),
            )
        });
        let startup_section = div()
            .v_flex()
            .gap(px(10.0))
            .py(px(18.0))
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(24.0))
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_w(px(0.0))
                            .gap(px(3.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tr.t("ui.autostart", &[])),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(pal.muted)
                                    .child(tr.t("ui.autostart_title", &[])),
                            ),
                    )
                    .child(
                        Switch::new("autostart-switch")
                            .checked(autostart_checked)
                            .label(tr.t("ui.autostart", &[]))
                            .on_click(cx.listener(move |this, checked: &bool, _window, cx| {
                                this.set_autostart(*checked, cx);
                            })),
                    ),
            )
            .when_some(warning, |el, banner| el.child(banner));

        // ---------- help block ----------
        let platform = PlatformKind::current();
        let mut help_card = div()
            .v_flex()
            .w_full()
            .gap(px(8.0))
            .p(px(22.0))
            .rounded(px(18.0))
            .bg(pal.panel)
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr.t("ui.help.faq_title", &[])),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(pal.muted)
                    .child(tr.t("ui.help.faq_cause", &[])),
            );
        match platform {
            PlatformKind::MacOS => {
                help_card = help_card.child(
                    div()
                        .text_size(px(12.0))
                        .text_color(pal.muted)
                        .child(tr.t("ui.help.macos", &[])),
                );
            }
            PlatformKind::Windows => {
                help_card = help_card
                    .child(
                        div()
                            .text_size(px(12.0))
                            .child(format!("1. {}", tr.t("ui.help.step1_win", &[]))),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .child(format!("2. {}", tr.t("ui.help.step2_win", &[]))),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .child(format!("3. {}", tr.t("ui.help.step3_win", &[]))),
                    );
            }
            _ => {
                help_card = help_card.child(
                    div()
                        .text_size(px(12.0))
                        .text_color(pal.muted)
                        .child(tr.t("ui.help.linux", &[])),
                );
            }
        }

        let divider = || div().h(px(1.0)).w_full().bg(pal.line);

        // ---------- info block ----------
        let config_file_text = self.paths.config_file().display().to_string();
        let config_dir = self.paths.config_dir.clone();
        let log_dir = self.paths.log_dir.clone();
        let info_card =
            div()
                .v_flex()
                .w_full()
                .rounded(px(18.0))
                .bg(pal.panel)
                .px(px(28.0))
                .child(
                    div()
                        .h_flex()
                        .items_center()
                        .justify_between()
                        .gap(px(24.0))
                        .py(px(18.0))
                        .child(
                            div()
                                .v_flex()
                                .flex_1()
                                .min_w(px(0.0))
                                .gap(px(3.0))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(tr.product_name()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(pal.muted)
                                        .child(tr.tagline()),
                                ),
                        )
                        .child(div().text_size(px(11.0)).text_color(pal.faint).child(
                            tr.t("ui.info.version", &[("version", env!("CARGO_PKG_VERSION"))]),
                        )),
                )
                .child(divider())
                .child(
                    div()
                        .h_flex()
                        .items_center()
                        .justify_between()
                        .gap(px(24.0))
                        .py(px(18.0))
                        .child(
                            div()
                                .v_flex()
                                .flex_1()
                                .min_w(px(0.0))
                                .gap(px(3.0))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(tr.t("ui.info.config_label", &[])),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(pal.muted)
                                        .child(config_file_text.clone()),
                                ),
                        )
                        .child(
                            div()
                                .h_flex()
                                .flex_none()
                                .gap(px(8.0))
                                .child(
                                    Button::new("open-config-folder")
                                        .label(tr.t("ui.info.config_folder", &[]))
                                        .small()
                                        .ghost()
                                        .on_click(move |_ev: &ClickEvent, _window, _cx| {
                                            reveal_path_fn(&config_dir);
                                        }),
                                )
                                .child(
                                    Button::new("open-log-folder")
                                        .label(tr.t("ui.open_log_folder", &[]))
                                        .small()
                                        .ghost()
                                        .on_click(move |_ev: &ClickEvent, _window, _cx| {
                                            reveal_path_fn(&log_dir);
                                        }),
                                ),
                        ),
                );

        let block_title = |key: &str| {
            div()
                .px(px(4.0))
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(pal.muted)
                .child(tr.t(key, &[]))
        };

        let settings_block = div()
            .v_flex()
            .w_full()
            .gap(px(8.0))
            .child(block_title("ui.section.settings"))
            .child(
                div()
                    .v_flex()
                    .w_full()
                    .rounded(px(18.0))
                    .bg(pal.panel)
                    .px(px(28.0))
                    .child(appearance_section)
                    .child(divider())
                    .child(language_section)
                    .child(divider())
                    .child(startup_section),
            );

        let info_block = div()
            .v_flex()
            .w_full()
            .gap(px(8.0))
            .child(block_title("ui.section.info"))
            .child(info_card);

        let help_block = div()
            .v_flex()
            .w_full()
            .gap(px(8.0))
            .child(block_title("ui.section.help"))
            .child(help_card);

        div()
            .id("general-scroll")
            .v_flex()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .overflow_y_scrollbar()
            .px(px(32.0))
            .pb(px(24.0))
            .child(
                div()
                    .v_flex()
                    .w_full()
                    .gap(px(24.0))
                    .child(settings_block)
                    .child(info_block)
                    .child(help_block),
            )
    }

    fn render_snapshot(&mut self) -> Result<PathBuf, String> {
        let logical_w = self.preview_w;
        let logical_h = self.preview_h;
        let scale = self.preview_scale.max(0.5);
        let frame_w = (logical_w as f64 * scale).round().max(1.0) as u32;
        let frame_h = (logical_h as f64 * scale).round().max(1.0) as u32;
        let gpu = Gpu::headless().map_err(|e| e.to_string())?;
        let mut renderer = SceneRenderer::new(&gpu).map_err(|e| e.to_string())?;
        let meta = self.active_meta();
        let values = self.config.theme_values(meta);
        let seed = self
            .config
            .seed_of(meta.id)
            .or_else(|| crate::theme_registry::package(meta.id).map(|p| p.default_seed))
            .unwrap_or(42);
        let icons = self.preview_icons.clone();
        let target = OffscreenTarget::new(&gpu, frame_w, frame_h, wgpu::TextureFormat::Rgba8Unorm);
        let active = self.preview_time;
        let package = crate::theme_registry::package(meta.id)
            .ok_or_else(|| format!("theme package '{}' is not installed", meta.id))?;
        let mut runtime = SceneRuntime::new(
            package.as_ref(),
            &values,
            seed,
            logical_w,
            logical_h,
            scale,
            active,
        );
        runtime.apply(islet_protocol::ThemeEvent::Icons {
            visible: true,
            rects: icons.clone(),
        });
        for _ in 0..60 {
            runtime.step(1.0 / 30.0, active);
        }
        runtime
            .render(&mut renderer, &gpu, &target, package.as_ref(), active)
            .map_err(|e| e.to_string())?;
        let mut pixels = target.read_rgba(&gpu).map_err(|e| e.to_string())?;
        draw_sample_icons(
            &mut pixels,
            frame_w as usize,
            frame_h as usize,
            &icons,
            scale as f32,
        );
        let dir = &self.paths.pictures_dir;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let base = default_file_name("Islet", ShareKind::Image, now_secs);
        let mut path = dir.join(&base);
        let stem = std::path::Path::new(&base)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Islet")
            .to_string();
        let mut n = 2;
        while path.exists() {
            path = dir.join(format!("{stem}-{n}.png"));
            n += 1;
        }
        image::save_buffer(&path, &pixels, frame_w, frame_h, image::ColorType::Rgba8)
            .map_err(|e| e.to_string())?;
        Ok(path)
    }

    #[allow(dead_code)]
    fn show_share_image_modal(&mut self) {
        let tr = self.translator.clone();
        match self.render_snapshot() {
            Ok(path) => {
                self.share_modal = Some(ShareModal {
                    title: tr.t("ui.share.ready_image", &[]),
                    body: format!(
                        "{} {}",
                        tr.t("ui.share.privacy", &[]),
                        tr.t("ui.share.copied_image", &[])
                    ),
                    path: Some(path),
                });
            }
            Err(err) => {
                self.share_modal = Some(ShareModal {
                    title: tr.t("ui.share.fail_image", &[("msg", &err)]),
                    body: String::new(),
                    path: None,
                });
            }
        }
    }

    #[allow(dead_code)]
    fn show_share_video_modal(&mut self) {
        let tr = self.translator.clone();
        self.share_modal = Some(ShareModal {
            title: tr.t("ui.share.video", &[]),
            body: tr.t("ui.share.video_pending", &[]),
            path: None,
        });
    }

    fn sync_sliders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Slider entities are keyed by parameter key and shared across themes, so always
        // synchronize against the *active* theme's values (not the first theme that happens
        // to define the same key, e.g. sigma/warp shared by several packages).
        let meta = self.active_meta();
        let values = self.config.theme_values(meta);
        let mut updates: Vec<Entity<SliderState>> = Vec::new();
        let mut values_to_set: Vec<f32> = Vec::new();
        for (key, entity) in &self.sliders {
            if let Some(v) = values.get(key) {
                let target = v as f32;
                let current = entity.read(cx).value().end();
                if (current - target).abs() > 1e-3 {
                    updates.push(entity.clone());
                    values_to_set.push(target);
                }
            }
        }
        for (entity, value) in updates.into_iter().zip(values_to_set) {
            entity.update(cx, |state, cx| {
                state.set_value(value, window, cx);
            });
        }
    }
}

fn decode_render_image(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    Some(pixels_to_render_image(
        image.as_raw(),
        image.width(),
        image.height(),
    ))
}

fn pixels_to_render_image(pixels: &[u8], width: u32, height: u32) -> Arc<RenderImage> {
    let mut bgra = pixels.to_vec();
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(width, height, bgra)
        .expect("preview pixel buffer has matching dimensions");
    Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(
        buffer
    )]))
}

fn apply_appearance(appearance: Appearance, window: Option<&mut Window>, cx: &mut App) {
    match appearance {
        Appearance::System => Theme::sync_system_appearance(window, cx),
        Appearance::Light => Theme::change(ThemeMode::Light, window, cx),
        Appearance::Dark => Theme::change(ThemeMode::Dark, window, cx),
    }
}

impl Drop for SettingsView {
    fn drop(&mut self) {
        if self.dirty_since.is_some() {
            let _ = self.config.save(&self.paths);
        }
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_sliders(window, cx);
        let tr = self.translator.clone();
        let dark = cx.theme().is_dark();
        let pal = palette(dark);

        let product = tr.product_name();
        let active_meta = self.active_meta();
        let values = self.active_values().0;
        let cards = theme_cards(&self.metas, self.config.theme, &tr);
        let groups = param_groups(active_meta, &values, &tr);
        let preview_footer_text = preview_footer(self.preview_state, &tr);

        // ---------- header: brand + tabs ----------
        let current_tab = self.tab;
        let mut tab_elems = Vec::new();
        for (tab_value, key, id) in [
            (SettingsTab::Wallpaper, "ui.tab.wallpaper", "tab-wallpaper"),
            (SettingsTab::General, "ui.tab.general", "tab-general"),
        ] {
            let active = current_tab == tab_value;
            tab_elems.push(
                div()
                    .id(id)
                    .h_flex()
                    .items_center()
                    .h(px(28.0))
                    .pb(px(3.0))
                    .border_b_2()
                    .border_color(if active {
                        pal.text
                    } else {
                        hsla_rgba(0x00000000)
                    })
                    .cursor_pointer()
                    .text_size(px(13.0))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if active { pal.text } else { pal.muted })
                    .child(tr.t(key, &[]))
                    .on_click(cx.listener(move |this, _ev: &ClickEvent, _window, cx| {
                        if this.tab != tab_value {
                            this.tab = tab_value;
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
            );
        }
        let top_bar = div()
            .h_flex()
            .items_center()
            .justify_between()
            .px(px(32.0))
            .pt(px(22.0))
            .pb(px(18.0))
            .child(
                div()
                    .h_flex()
                    .items_end()
                    .gap(px(28.0))
                    .child(
                        div()
                            .text_size(px(25.0))
                            .font_weight(FontWeight::BOLD)
                            .child(product),
                    )
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap(px(20.0))
                            .children(tab_elems),
                    ),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(pal.faint)
                    .child(tr.tagline()),
            );

        // ---------- left: collection head + theme cards ----------
        let collection_head = div()
            .v_flex()
            .flex_none()
            .gap(px(8.0))
            .px(px(4.0))
            .pb(px(22.0))
            .child(
                div()
                    .text_size(px(32.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr.t("ui.collection.title", &[])),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(pal.muted)
                    .child(tr.t("ui.collection.subtitle", &[])),
            );

        let mut gallery = div()
            .h_flex()
            .flex_wrap()
            .items_start()
            .gap(px(16.0))
            .pt(px(4.0))
            .pb(px(18.0));
        for card in cards {
            let theme_id = card.id;
            let base = match theme_id.as_str() {
                "sunrise" => hsla_hex(0x40a6be),
                "greenfield" => hsla_hex(0x80a652),
                _ => hsla_hex(0x5a7a6a),
            };
            let selected = card.selected;
            let badge_text = tr.t(card.badge_key, &[]);
            let thumb = self.preview_images.get(&theme_id).cloned();
            let mut thumb_el = div()
                .w_full()
                .h(px(112.0))
                .rounded_bl(px(15.0))
                .rounded_br(px(15.0))
                .overflow_hidden()
                .bg(base);
            if let Some(thumb) = thumb {
                thumb_el = thumb_el.child(
                    img(thumb)
                        .w_full()
                        .h_full()
                        .rounded_bl(px(15.0))
                        .rounded_br(px(15.0))
                        .object_fit(ObjectFit::Cover),
                );
            }
            let card_el = div()
                .id(SharedString::from(format!(
                    "theme-card-{}",
                    theme_id.as_str()
                )))
                .v_flex()
                .w(px(172.0))
                .rounded(px(16.0))
                .bg(pal.panel)
                .border_1()
                .border_color(if selected {
                    pal.selection
                } else {
                    hsla_rgba(0x00000000)
                })
                .cursor_pointer()
                .on_click(cx.listener(move |this, _ev: &ClickEvent, _window, cx| {
                    this.switch_theme(theme_id, cx);
                }))
                .child(
                    div()
                        .v_flex()
                        .gap(px(12.0))
                        .px(px(16.0))
                        .pt(px(16.0))
                        .pb(px(14.0))
                        .child(
                            div()
                                .h_flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .rounded(px(10.0))
                                        .px(px(8.0))
                                        .py(px(2.0))
                                        .bg(if selected { pal.accent } else { pal.panel2 })
                                        .text_color(if selected {
                                            pal.accent_ink
                                        } else {
                                            pal.muted
                                        })
                                        .text_size(px(10.0))
                                        .child(badge_text),
                                )
                                .child(div().text_size(px(14.0)).text_color(pal.muted).child("↗")),
                        )
                        .child(
                            div()
                                .text_size(px(20.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(card.name.clone()),
                        ),
                )
                .child(thumb_el);
            gallery = gallery.child(card_el);
        }

        let left_panel = div()
            .v_flex()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .child(collection_head)
            .child(
                div()
                    .id("themes-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scrollbar()
                    .pr(px(16.0))
                    .child(gallery),
            );

        // ---------- right: unified side panel with preview + controls ----------
        let preview_h = PREVIEW_BOX_W * self.preview_h / self.preview_w.max(1.0);
        let preview_area = if let Some(err) = self.preview_error.clone() {
            div()
                .w(px(PREVIEW_BOX_W))
                .h(px(preview_h))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.0))
                .text_color(pal.muted)
                .child(err)
                .into_any_element()
        } else if let Some(image) = self.preview_image.as_ref() {
            img(image.clone())
                .w(px(PREVIEW_BOX_W))
                .h(px(preview_h))
                .rounded(px(12.0))
                .object_fit(ObjectFit::Fill)
                .into_any_element()
        } else {
            div()
                .w(px(PREVIEW_BOX_W))
                .h(px(preview_h))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.0))
                .text_color(pal.muted)
                .child("Preview unavailable".to_string())
                .into_any_element()
        };

        let mut ghosts = Vec::new();
        let scale = PREVIEW_BOX_W / self.preview_w.max(1.0);
        for ic in &self.preview_icons {
            let gsize = 48.0 * scale;
            let gx = ic.x * scale + (ic.w * scale - gsize) * 0.5;
            let gy = ic.y * scale + 4.0 * scale;
            let label_w = ic.w * scale * 0.72;
            let lx = ic.x * scale + (ic.w * scale - label_w) * 0.5;
            let ly = gy + gsize + 3.0 * scale;
            ghosts.push(
                div()
                    .absolute()
                    .left(px(gx))
                    .top(px(gy))
                    .w(px(gsize))
                    .h(px(gsize))
                    .rounded(px((gsize * 0.18).max(2.0)))
                    .bg(hsla_rgba(0xffffffdc))
                    .into_any_element(),
            );
            ghosts.push(
                div()
                    .absolute()
                    .left(px(lx))
                    .top(px(ly))
                    .w(px(label_w))
                    .h(px((10.0 * scale).max(3.0)))
                    .rounded(px(3.0))
                    .bg(hsla_rgba(0xffffffbd))
                    .into_any_element(),
            );
        }
        let preview_stack = div()
            .relative()
            .w(px(PREVIEW_BOX_W))
            .h(px(preview_h))
            .rounded(px(12.0))
            .overflow_hidden()
            .bg(pal.panel2)
            .child(preview_area)
            .children(ghosts);

        let preview_part = div()
            .v_flex()
            .flex_none()
            .gap(px(12.0))
            .child(
                div().h_flex().items_center().w_full().child(
                    div()
                        .text_size(px(26.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tr.theme_name(active_meta)),
                ),
            )
            .child(div().flex().justify_center().child(preview_stack))
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().w(px(5.0)).h(px(5.0)).rounded(px(2.5)).bg(pal.text))
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(pal.muted)
                            .child(preview_footer_text),
                    ),
            );

        // ---------- parameter controls ----------
        let mut controls = div().v_flex();
        for (gi, group) in groups.iter().enumerate() {
            let mut group_el = div().v_flex().pt(px(14.0)).pb(px(8.0)).child(
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.muted)
                    .pb(px(6.0))
                    .child(group.name.clone()),
            );
            if gi + 1 < groups.len() {
                group_el = group_el.border_b_1().border_color(pal.line);
            }
            for param in &group.params {
                let key = param.key;
                let label = param.label.clone();
                let hint = param.hint.clone();
                let value_text = param.value_text.clone();
                let changed = param.changed;
                let mut right = div()
                    .h_flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .h(px(20.0));
                if changed {
                    right = right.child(
                        div()
                            .id(SharedString::from(format!("reset-{key}")))
                            .size(px(20.0))
                            .rounded(px(6.0))
                            .h_flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .child(
                                Icon::default()
                                    .data(RESET_ICON_SVG)
                                    .text_color(pal.muted)
                                    .with_size(px(13.0)),
                            )
                            .on_click(cx.listener(move |this, _ev: &ClickEvent, _window, cx| {
                                this.reset_param(key, cx);
                            })),
                    );
                }
                right = right.child(
                    div().h_flex().items_center().justify_end().child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(if changed {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if changed { pal.text } else { pal.muted })
                            .child(value_text),
                    ),
                );
                let row = div()
                    .h_flex()
                    .items_start()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(label),
                            )
                            .when_some(hint, |el, hint| {
                                el.child(
                                    div()
                                        .pt(px(3.0))
                                        .text_size(px(11.0))
                                        .text_color(pal.muted)
                                        .child(hint),
                                )
                            }),
                    )
                    .child(right);
                let control = match &param.control {
                    ParamControl::Slider { .. } => {
                        if let Some(state) = self.sliders.get(key) {
                            Slider::new(state).w_full().into_any_element()
                        } else {
                            div().into_any_element()
                        }
                    }
                    ParamControl::Options { options, .. } => {
                        let mut seg = div()
                            .h_flex()
                            .gap(px(3.0))
                            .mt(px(8.0))
                            .mb(px(2.0))
                            .p(px(3.0))
                            .rounded(px(10.0))
                            .bg(pal.panel2);
                        for (i, opt) in options.iter().enumerate() {
                            let selected = opt.selected;
                            seg = seg.child(
                                div()
                                    .id(SharedString::from(format!("opt-{key}-{i}")))
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .h_flex()
                                    .justify_center()
                                    .py(px(5.0))
                                    .rounded(px(7.0))
                                    .cursor_pointer()
                                    .bg(if selected {
                                        pal.accent
                                    } else {
                                        hsla_rgba(0x00000000)
                                    })
                                    .text_color(if selected { pal.accent_ink } else { pal.muted })
                                    .text_size(px(11.0))
                                    .font_weight(if selected {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .child(opt.label.clone())
                                    .on_click(cx.listener(
                                        move |this, _ev: &ClickEvent, _window, cx| {
                                            this.apply_param(key, i as f64, cx);
                                        },
                                    )),
                            );
                        }
                        seg.into_any_element()
                    }
                };
                group_el = group_el.child(
                    div()
                        .v_flex()
                        .gap(px(2.0))
                        .py(px(6.0))
                        .child(row)
                        .child(control),
                );
            }
            if !group.soon.is_empty() {
                let mut soon_row = div()
                    .h_flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.0))
                    .py(px(8.0))
                    .text_size(px(11.0))
                    .text_color(pal.faint)
                    .child(tr.t("ui.param.soon", &[]));
                for chip in &group.soon {
                    soon_row = soon_row.child(
                        div()
                            .px(px(9.0))
                            .py(px(2.0))
                            .rounded(px(10.0))
                            .border_1()
                            .border_color(pal.line)
                            .bg(pal.panel2)
                            .text_color(pal.muted)
                            .child(chip.clone()),
                    );
                }
                group_el = group_el.child(soon_row);
            }
            controls = controls.child(group_el);
        }

        let controls_panel = div()
            .id("controls-scroll")
            .v_flex()
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scrollbar()
            .border_t_1()
            .border_color(pal.line)
            .pt(px(4.0))
            .pr(px(16.0))
            .child(controls);

        let right_panel = div()
            .v_flex()
            .w(px(350.0))
            .flex_none()
            .h_full()
            .gap(px(18.0))
            .p(px(22.0))
            .rounded(px(18.0))
            .bg(pal.panel)
            .child(preview_part)
            .child(controls_panel);

        // ---------- footer ----------
        let flash = self
            .saved_flash_until
            .map(|t| Instant::now() < t)
            .unwrap_or(false);
        let saved_text = if flash {
            tr.t("ui.saved", &[])
        } else {
            tr.t("ui.autosave", &[])
        };
        let error_text = self.status_error.clone();
        let bottom_bar = div()
            .h_flex()
            .items_center()
            .justify_between()
            .px(px(32.0))
            .pt(px(14.0))
            .pb(px(18.0))
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(if flash { pal.text } else { pal.faint })
                            .child(saved_text),
                    )
                    .when_some(error_text, |el, err| {
                        el.child(
                            div()
                                .text_size(px(11.0))
                                .text_color(hsla_hex(0xbe463c))
                                .child(err),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(pal.faint)
                    .child(format!("Islet v{}", env!("CARGO_PKG_VERSION"))),
            );

        // ---------- content by tab ----------
        let wallpaper_area = div()
            .h_flex()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .gap(px(28.0))
            .px(px(32.0))
            .pb(px(8.0))
            .child(left_panel)
            .child(right_panel);

        let main_content = if self.tab == SettingsTab::General {
            self.build_general_tab(cx).into_any_element()
        } else {
            wallpaper_area.into_any_element()
        };

        let mut root = div()
            .id("settings-root")
            .v_flex()
            .size_full()
            .bg(pal.bg)
            .text_color(pal.text)
            .child(top_bar)
            .child(main_content)
            .child(bottom_bar);

        // ---------- share modal ----------
        if let Some(modal) = self.share_modal.clone() {
            let mut card = div()
                .v_flex()
                .gap_3()
                .w(px(560.0))
                .max_h(px(640.0))
                .overflow_y_scrollbar()
                .p(px(24.0))
                .rounded(px(18.0))
                .bg(pal.bg)
                .child(
                    div()
                        .text_size(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(modal.title.clone()),
                );
            if !modal.body.is_empty() {
                card = card.child(
                    div()
                        .text_size(px(12.0))
                        .text_color(pal.muted)
                        .child(modal.body.clone()),
                );
            }
            if let Some(path) = &modal.path {
                card = card.child(
                    img(ImageSource::from(path.clone()))
                        .w_full()
                        .max_h(px(280.0))
                        .rounded(px(10.0))
                        .object_fit(ObjectFit::Contain),
                );
                card = card.child(div().text_size(px(11.0)).text_color(pal.faint).child(tr.t(
                    "ui.share.saved_to",
                    &[("path", &path.display().to_string())],
                )));
                let reveal_path = path.clone();
                card = card.child(
                    Button::new("share-reveal")
                        .label(tr.t("ui.share.open_folder", &[]))
                        .small()
                        .ghost()
                        .on_click(move |_ev: &ClickEvent, _window, _cx| {
                            reveal_path_fn(&reveal_path);
                        }),
                );
            }
            card = card.child(
                Button::new("share-ok")
                    .label(tr.t("ui.ok", &[]))
                    .primary()
                    .on_click(cx.listener(|this, _ev: &ClickEvent, _window, cx| {
                        this.share_modal = None;
                        cx.notify();
                    })),
            );
            let share_overlay = div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(hsla_rgba(0x00000061))
                .occlude()
                .child(card);
            root = root.child(share_overlay);
        }

        root
    }
}

fn reveal_path_fn(path: &std::path::Path) {
    let target = if path.is_file() {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    let target_str = target.display().to_string();
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer")
            .arg(target_str)
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(target_str).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open")
            .arg(target_str)
            .spawn();
    }
}

// Privacy sample icon compositing helpers are appended below.

// ---------------------------------------------------------------------------
// Privacy sample icon compositing for share snapshots
// ---------------------------------------------------------------------------

fn put_pixel(img: &mut [u8], w: usize, h: usize, x: i32, y: i32, color: [u8; 4]) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
        return;
    }
    let a = color[3] as u32;
    if a == 0 {
        return;
    }
    let idx = ((y as usize) * w + x as usize) * 4;
    let inv = 255 - a;
    for c in 0..3 {
        img[idx + c] = ((color[c] as u32 * a + img[idx + c] as u32 * inv) / 255) as u8;
    }
    img[idx + 3] = 255;
}

#[allow(clippy::too_many_arguments)]
fn fill_rect(img: &mut [u8], w: usize, h: usize, x: i32, y: i32, rw: i32, rh: i32, color: [u8; 4]) {
    for yy in y..y + rh {
        for xx in x..x + rw {
            put_pixel(img, w, h, xx, yy, color);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_round_rect(
    img: &mut [u8],
    w: usize,
    h: usize,
    x: i32,
    y: i32,
    rw: i32,
    rh: i32,
    r: f32,
    color: [u8; 4],
) {
    if rw <= 0 || rh <= 0 {
        return;
    }
    let r = r.min(rw as f32 * 0.5).min(rh as f32 * 0.5).max(0.0);
    for yy in 0..rh {
        for xx in 0..rw {
            let fx = xx as f32 + 0.5;
            let fy = yy as f32 + 0.5;
            let cx = fx.clamp(r, rw as f32 - r);
            let cy = fy.clamp(r, rh as f32 - r);
            if r > 0.0 && (fx - cx).hypot(fy - cy) > r + 0.5 {
                continue;
            }
            put_pixel(img, w, h, x + xx, y + yy, color);
        }
    }
}

fn fill_circle(img: &mut [u8], w: usize, h: usize, cx: f32, cy: f32, r: f32, color: [u8; 4]) {
    let x0 = (cx - r - 1.0).floor() as i32;
    let x1 = (cx + r + 1.0).ceil() as i32;
    let y0 = (cy - r - 1.0).floor() as i32;
    let y1 = (cy + r + 1.0).ceil() as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            if (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy) <= r {
                put_pixel(img, w, h, x, y, color);
            }
        }
    }
}

fn draw_sample_icons(img: &mut [u8], w: usize, h: usize, icons: &[IconRect], scale: f32) {
    for ic in icons {
        let px = (ic.x * scale).round() as i32;
        let py = (ic.y * scale).round() as i32;
        let iw = (ic.w * scale).round() as i32;
        let ih = (ic.h * scale).round() as i32;
        let g = ((48.0 * scale).min(iw as f32 - 8.0 * scale)).min(ih as f32 * 0.62) as i32;
        if g <= 2 {
            continue;
        }
        let gx = px + (iw - g) / 2;
        let gy = py + (3.0 * scale) as i32;
        let overlay = sample_overlay(ic.x, ic.y);
        let shadow = [0, 0, 0, 46];
        let shadow_off = (g as f32 * 0.04).max(1.0) as i32;
        fill_round_rect(
            img,
            w,
            h,
            gx + shadow_off,
            gy + shadow_off,
            g,
            g,
            g as f32 * 0.1,
            shadow,
        );
        match overlay.kind {
            SampleGlyphKind::Folder => {
                fill_round_rect(
                    img,
                    w,
                    h,
                    gx + g / 10,
                    gy + g / 5,
                    g * 8 / 10,
                    g * 6 / 10,
                    g as f32 * 0.08,
                    [227, 163, 47, 255],
                );
                fill_round_rect(
                    img,
                    w,
                    h,
                    gx + g / 10,
                    gy + g / 7,
                    g * 4 / 10,
                    g / 5,
                    g as f32 * 0.06,
                    [227, 163, 47, 255],
                );
                fill_round_rect(
                    img,
                    w,
                    h,
                    gx + g / 10,
                    gy + g * 32 / 100,
                    g * 8 / 10,
                    g * 52 / 100,
                    g as f32 * 0.07,
                    [252, 210, 92, 255],
                );
                fill_rect(
                    img,
                    w,
                    h,
                    gx + g / 7,
                    gy + g * 36 / 100,
                    g * 7 / 10,
                    (g as f32 * 0.035).max(1.0) as i32,
                    [255, 255, 255, 90],
                );
            }
            SampleGlyphKind::Document => {
                fill_round_rect(
                    img,
                    w,
                    h,
                    gx + g / 5,
                    gy + g / 16,
                    g * 6 / 10,
                    g * 84 / 100,
                    g as f32 * 0.05,
                    [247, 249, 252, 255],
                );
                fill_rect(
                    img,
                    w,
                    h,
                    gx + g * 6 / 10,
                    gy + g / 16,
                    g * 12 / 100,
                    g * 14 / 100,
                    [217, 223, 231, 255],
                );
                for i in 0..4 {
                    fill_rect(
                        img,
                        w,
                        h,
                        gx + g * 42 / 100,
                        gy + g * (30 + i * 12) / 100,
                        g * 28 / 100,
                        (g as f32 * 0.035).max(1.0) as i32,
                        [207, 214, 223, 255],
                    );
                }
                let badge = SAMPLE_BADGES[overlay.badge];
                fill_round_rect(
                    img,
                    w,
                    h,
                    gx + g / 12,
                    gy + g * 44 / 100,
                    g * 42 / 100,
                    g * 38 / 100,
                    g as f32 * 0.06,
                    [badge[0], badge[1], badge[2], 255],
                );
            }
            SampleGlyphKind::Image => {
                fill_round_rect(
                    img,
                    w,
                    h,
                    gx + g / 10,
                    gy + g * 16 / 100,
                    g * 8 / 10,
                    g * 66 / 100,
                    g as f32 * 0.05,
                    [247, 249, 252, 255],
                );
                let m = g / 18;
                fill_rect(
                    img,
                    w,
                    h,
                    gx + g / 10 + m,
                    gy + g * 16 / 100 + m,
                    g * 8 / 10 - 2 * m,
                    g * 66 / 100 - 2 * m,
                    [143, 208, 242, 255],
                );
                fill_circle(
                    img,
                    w,
                    h,
                    (gx + g * 72 / 100) as f32,
                    (gy + g * 32 / 100) as f32,
                    (g as f32 * 7.0 / 100.0).max(1.0),
                    [255, 211, 77, 255],
                );
                fill_rect(
                    img,
                    w,
                    h,
                    gx + g / 10 + m,
                    gy + g * 56 / 100,
                    g * 8 / 10 - 2 * m,
                    g * 20 / 100,
                    [92, 191, 108, 255],
                );
                fill_rect(
                    img,
                    w,
                    h,
                    gx + g * 45 / 100,
                    gy + g * 42 / 100,
                    g * 35 / 100,
                    g * 36 / 100,
                    [62, 159, 88, 255],
                );
            }
            SampleGlyphKind::App => {
                let c = SAMPLE_APPS[overlay.app_style];
                fill_round_rect(
                    img,
                    w,
                    h,
                    gx + g * 12 / 100,
                    gy + g * 12 / 100,
                    g * 76 / 100,
                    g * 76 / 100,
                    g as f32 * 0.18,
                    [c[0], c[1], c[2], 255],
                );
                fill_round_rect(
                    img,
                    w,
                    h,
                    gx + g * 2 / 10,
                    gy + g * 2 / 10,
                    g * 6 / 10,
                    g * 12 / 100,
                    g as f32 * 0.08,
                    [255, 255, 255, 40],
                );
            }
        }
        // Label blocks: 1-2 lines of rounded white bars with a dark offset shadow.
        let lh = 15.0 * scale;
        let line_h = (lh * 0.56).max(2.0);
        let ly = gy + g + (4.0 * scale) as i32;
        for (i, width_frac) in overlay
            .label_widths
            .iter()
            .take(overlay.label_lines)
            .enumerate()
        {
            let lw = (iw as f32 * width_frac).round() as i32;
            let lx = px + (iw - lw) / 2;
            let yy = ly + (i as f32 * lh).round() as i32;
            let off = (lh * 0.07).max(1.0) as i32;
            fill_round_rect(
                img,
                w,
                h,
                lx + off,
                yy + off,
                lw,
                line_h as i32,
                line_h * 0.5,
                [0, 0, 0, 90],
            );
            fill_round_rect(
                img,
                w,
                h,
                lx,
                yy,
                lw,
                line_h as i32,
                line_h * 0.5,
                [255, 255, 255, 242],
            );
        }
    }
}
