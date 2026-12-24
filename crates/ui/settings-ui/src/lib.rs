//! Settings window view-model (framework-agnostic).
//!
//! The egui layer is intentionally kept separate: this crate turns theme metadata,
//! validated values, language packs, platform state and update status into ready-to-render
//! view structures so the behavior is unit-testable without a window.

use islet_i18n::Translator;
use islet_platform_api::{BlockedInfo, PreviewIconState};
use islet_protocol::{
    ParamKind, ParamSpec, ThemeId, ThemeMeta, ThemeValues, UpdateErrorCode, UpdateStatus,
};

/// Localized card for the theme gallery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeCard {
    pub id: ThemeId,
    pub name: String,
    pub desc: String,
    pub badge_key: &'static str,
    pub selected: bool,
    pub thumb_asset: Option<&'static str>,
}

pub fn theme_cards(
    metas: &[&'static ThemeMeta],
    active: ThemeId,
    tr: &Translator,
) -> Vec<ThemeCard> {
    metas
        .iter()
        .map(|meta| ThemeCard {
            id: meta.id,
            name: tr.theme_name(meta),
            desc: tr.theme_desc(meta),
            badge_key: match meta.source {
                islet_protocol::ThemeSource::Builtin => "ui.badge.builtin",
                islet_protocol::ThemeSource::Community => "ui.badge.community",
                islet_protocol::ThemeSource::Custom => "ui.badge.custom",
            },
            selected: meta.id == active,
            thumb_asset: thumb_asset(meta.id),
        })
        .collect()
}

pub fn thumb_asset(id: ThemeId) -> Option<&'static str> {
    match id.as_str() {
        "sunrise" => Some("themes/sunrise/preview.png"),
        "greenfield" => Some("themes/greenfield/preview.png"),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AdaptiveView {
    pub visible: bool,
    pub checked: bool,
    pub label: String,
    pub hint: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptionView {
    pub label: String,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ParamControl {
    Slider {
        value: f64,
        min: f64,
        max: f64,
        step: f64,
        default: f64,
        /// Fraction of the track filled: `(value - min) / (max - min)`.
        fraction: f64,
    },
    Options {
        selected: usize,
        options: Vec<OptionView>,
    },
}

/// One rendered parameter row.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamView {
    pub key: &'static str,
    pub label: String,
    pub hint: Option<String>,
    pub value_text: String,
    pub changed: bool,
    pub reset_title: String,
    pub reset_aria: String,
    pub dblclick_reset: String,
    pub control: ParamControl,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParamGroupView {
    pub name: String,
    pub params: Vec<ParamView>,
    pub soon: Vec<String>,
}

fn param_view(spec: &'static ParamSpec, values: &ThemeValues, tr: &Translator) -> ParamView {
    let value = values.get(spec.key).unwrap_or_else(|| spec.default_value());
    let default = spec.default_value();
    let changed = (value - default).abs() > 1e-9;
    let value_text = tr.format_param(spec, value);
    let default_text = tr.format_param(spec, default);
    let label = tr.param_label(spec);
    let reset_title = tr.t("ui.param.reset", &[("v", &default_text)]);
    let reset_aria = tr.t("ui.param.reset_aria", &[("label", &label)]);
    let dblclick_reset = tr.t("ui.param.dblclick_reset", &[("v", &default_text)]);
    let control = match &spec.kind {
        ParamKind::Slider {
            min,
            max,
            step,
            default,
            ..
        } => ParamControl::Slider {
            value,
            min: *min,
            max: *max,
            step: *step,
            default: *default,
            fraction: if *max > *min {
                ((value - *min) / (*max - *min)).clamp(0.0, 1.0)
            } else {
                0.0
            },
        },
        ParamKind::Options { options, .. } => {
            let selected = value.round().max(0.0) as usize;
            ParamControl::Options {
                selected,
                options: options
                    .iter()
                    .enumerate()
                    .map(|(i, key)| OptionView {
                        label: tr.t(key, &[]),
                        selected: i == selected,
                    })
                    .collect(),
            }
        }
    };
    ParamView {
        key: spec.key,
        label,
        hint: tr.param_hint(spec),
        value_text,
        changed,
        reset_title,
        reset_aria,
        dblclick_reset,
        control,
    }
}

/// Build parameter groups for a theme from its validated values.
pub fn param_groups(
    meta: &'static ThemeMeta,
    values: &ThemeValues,
    tr: &Translator,
) -> Vec<ParamGroupView> {
    meta.groups
        .iter()
        .map(|group| ParamGroupView {
            name: tr.group_name(group),
            params: group
                .params
                .iter()
                .map(|spec| param_view(spec, values, tr))
                .collect(),
            soon: group.soon_keys.iter().map(|key| tr.t(key, &[])).collect(),
        })
        .collect()
}

/// Adaptive ("fit to icons") switch in the preview header.
pub fn adaptive_view(
    meta: &'static ThemeMeta,
    values: &ThemeValues,
    tr: &Translator,
) -> AdaptiveView {
    let checked = values.get("adaptive").unwrap_or(1.0) >= 0.5;
    AdaptiveView {
        visible: meta.adaptive,
        checked,
        label: tr.t("ui.adaptive", &[]),
        hint: tr.try_t("ui.adaptive_hint"),
    }
}

/// Header title shown above the preview.
pub fn settings_title(tr: &Translator) -> String {
    tr.t("ui.settings_title", &[("product", &tr.product_name())])
}

pub fn demo_title(meta: &ThemeMeta, tr: &Translator) -> String {
    tr.t("ui.demo.title", &[("theme", &tr.theme_name(meta))])
}

/// Preview footer text for the current icon source state.
pub fn preview_footer(state: PreviewIconState, tr: &Translator) -> String {
    match state {
        PreviewIconState::Exact(n) => tr.t("ui.preview.icons", &[("n", &n.to_string())]),
        PreviewIconState::Hidden => tr.t("ui.preview.icons_hidden", &[]),
        PreviewIconState::Grid => tr.t("ui.preview.grid", &[]),
        PreviewIconState::None => tr.t("ui.preview.grid", &[]),
    }
}

/// Autostart-blocked warning banner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutostartBanner {
    pub title: String,
    pub text: String,
    pub button_label: String,
}

pub fn autostart_banner(blocked: Option<&BlockedInfo>, tr: &Translator) -> Option<AutostartBanner> {
    let blocked = blocked?;
    let text = match &blocked.software {
        Some(sw) if !sw.is_empty() => tr.t("ui.autostart_warn_sw", &[("sw", sw)]),
        _ => tr.t("ui.autostart_warn_generic", &[]),
    };
    Some(AutostartBanner {
        title: tr.t("ui.autostart_blocked", &[]),
        text,
        button_label: tr.t("ui.got_it", &[]),
    })
}

/// Action triggered by the update banner's primary button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateAction {
    None,
    Check,
    Install(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateBanner {
    pub visible: bool,
    pub title: String,
    pub detail: String,
    pub button_label: String,
    pub button_enabled: bool,
    pub action: UpdateAction,
}

fn error_message(code: UpdateErrorCode, tr: &Translator) -> String {
    tr.t(code.message_key(), &[])
}

/// Build the update notice bar from the latest [`UpdateStatus`].
pub fn update_banner(status: &UpdateStatus, tr: &Translator, product: &str) -> UpdateBanner {
    let title_key;
    let detail;
    let button_key;
    let enabled;
    let action;
    let percent = |p: f32| {
        if p.is_finite() && (0.0..=1.0).contains(&p) {
            format!("{}%", (p * 100.0).round() as i64)
        } else {
            String::new()
        }
    };
    match status {
        UpdateStatus::Idle => {
            return UpdateBanner {
                visible: false,
                title: String::new(),
                detail: String::new(),
                button_label: String::new(),
                button_enabled: false,
                action: UpdateAction::None,
            }
        }
        UpdateStatus::Checking => {
            title_key = "ui.update.checking_title";
            detail = tr.t("ui.update.checking", &[]);
            button_key = "ui.update.working";
            enabled = false;
            action = UpdateAction::None;
        }
        UpdateStatus::Available { version } => {
            title_key = "ui.update.available";
            detail = tr.t(
                "ui.update.version",
                &[("product", product), ("version", version)],
            );
            button_key = "ui.update.now";
            enabled = true;
            action = UpdateAction::Install(version.clone());
        }
        UpdateStatus::Downloading {
            version: _,
            progress,
        } => {
            title_key = "ui.update.available";
            detail = tr.t(
                "ui.update.downloading",
                &[("progress", &percent(*progress))],
            );
            button_key = "ui.update.working";
            enabled = false;
            action = UpdateAction::None;
        }
        UpdateStatus::Installing {
            version: _,
            progress,
        } => {
            title_key = "ui.update.available";
            detail = tr.t("ui.update.installing", &[("progress", &percent(*progress))]);
            button_key = "ui.update.working";
            enabled = false;
            action = UpdateAction::None;
        }
        UpdateStatus::Completed { version: _ } => {
            title_key = "ui.update.completed_title";
            detail = tr.t("ui.update.completed", &[]);
            button_key = "ui.update.done";
            enabled = false;
            action = UpdateAction::None;
        }
        UpdateStatus::Error { version, error } => {
            detail = error_message(*error, tr);
            enabled = true;
            match version {
                Some(v) => {
                    title_key = "ui.update.failed_title";
                    button_key = "ui.update.retry";
                    action = UpdateAction::Install(v.clone());
                }
                None => {
                    title_key = "ui.update.check_failed_title";
                    button_key = "ui.update.retry";
                    action = UpdateAction::Check;
                }
            }
        }
    }
    UpdateBanner {
        visible: true,
        title: tr.t(title_key, &[]),
        detail,
        button_label: tr.t(button_key, &[]),
        button_enabled: enabled,
        action,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use islet_protocol::ThemeId;

    fn builtin_metas() -> [&'static ThemeMeta; 2] {
        let registry = islet_theme_pack::ThemeRegistry::builtins();
        [
            registry.get(ThemeId::SUNRISE).unwrap().meta,
            registry.get(ThemeId::GREENFIELD).unwrap().meta,
        ]
    }

    fn sunrise_meta() -> &'static ThemeMeta {
        builtin_metas()[0]
    }

    fn greenfield_meta() -> &'static ThemeMeta {
        builtin_metas()[1]
    }

    fn metas() -> [&'static ThemeMeta; 2] {
        builtin_metas()
    }

    #[test]
    fn theme_cards_show_localized_names_and_badges() {
        let zh = Translator::new("zh-CN");
        let cards = theme_cards(&metas(), ThemeId::SUNRISE, &zh);
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].name, "晨湾");
        assert_eq!(cards[1].name, "青野");
        assert!(cards[0].selected);
        assert_eq!(cards[0].badge_key, "ui.badge.builtin");
        assert_eq!(cards[1].badge_key, "ui.badge.builtin");
        assert_eq!(cards[0].thumb_asset, Some("themes/sunrise/preview.png"));
        assert_eq!(cards[1].thumb_asset, Some("themes/greenfield/preview.png"));

        let en = Translator::new("en");
        let cards = theme_cards(&metas(), ThemeId::GREENFIELD, &en);
        assert_eq!(cards[1].name, "Greenfield");
        assert!(cards[1].selected);
        assert_eq!(cards[1].badge_key, "ui.badge.builtin");
        assert_eq!(
            cards[0].desc,
            "The tide winds around your desktop icons while waves roll layer by layer up the sand."
        );
    }

    #[test]
    fn parameter_groups_match_metadata() {
        let zh = Translator::new("zh-CN");
        let sunrise = sunrise_meta();
        let values = ThemeValues::new(sunrise);
        let groups = param_groups(sunrise, &values, &zh);
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].name, "海岸线");
        assert_eq!(groups[0].params.len(), 2);
        assert_eq!(groups[1].params.len(), 2);
        assert_eq!(groups[2].params.len(), 2);
        let sigma = &groups[0].params[0];
        assert_eq!(sigma.key, "sigma");
        assert_eq!(sigma.label, "岸线离图标");
        assert_eq!(sigma.value_text, "128 px");
        assert!(!sigma.changed);
        assert_eq!(sigma.reset_title, "恢复默认：128 px");
        assert_eq!(sigma.reset_aria, "把“岸线离图标”恢复为默认值");
        assert_eq!(sigma.dblclick_reset, "双击恢复默认值（128 px）");
        match &sigma.control {
            ParamControl::Slider {
                value,
                min,
                max,
                step,
                default,
                fraction,
            } => {
                assert_eq!(*value, 128.0);
                assert_eq!(*min, 40.0);
                assert_eq!(*max, 200.0);
                assert_eq!(*step, 1.0);
                assert_eq!(*default, 128.0);
                assert!((fraction - 88.0 / 160.0).abs() < 1e-9);
            }
            other => panic!("unexpected control: {other:?}"),
        }
        let kayaks = &groups[2].params[0];
        assert_eq!(kayaks.key, "kayaks");
        assert_eq!(kayaks.value_text, "2 艘");
    }

    #[test]
    fn changed_parameters_flag_and_options_view() {
        let zh = Translator::new("zh-CN");
        let greenfield = greenfield_meta();
        let mut values = ThemeValues::new(greenfield);
        values.set("cover", 0.62).unwrap();
        values.set("showCat", 0.0).unwrap();
        let groups = param_groups(greenfield, &values, &zh);
        let cover = &groups[1].params[0];
        assert!(cover.changed);
        assert_eq!(cover.value_text, "62%");
        let flow = &groups[1].params[1];
        assert!(!flow.changed);
        assert_eq!(flow.value_text, "×1.00");
        let show_cat = &groups[2].params[1];
        assert!(show_cat.changed);
        assert_eq!(show_cat.value_text, "隐藏");
        match &show_cat.control {
            ParamControl::Options { selected, options } => {
                assert_eq!(*selected, 0);
                assert_eq!(options.len(), 2);
                assert_eq!(options[0].label, "隐藏");
                assert!(options[0].selected);
                assert!(!options[1].selected);
            }
            other => panic!("unexpected control: {other:?}"),
        }
        // Default values are not marked as changed.
        let default_values = ThemeValues::new(greenfield);
        let default_groups = param_groups(greenfield, &default_values, &zh);
        assert!(!default_groups[2].params[1].changed);
    }

    #[test]
    fn adaptive_view_only_for_adaptive_themes() {
        let en = Translator::new("en");
        let sunrise = sunrise_meta();
        let sunrise_values = ThemeValues::new(sunrise);
        let view = adaptive_view(sunrise, &sunrise_values, &en);
        assert!(!view.visible);
        let greenfield = greenfield_meta();
        let mut greenfield_values = ThemeValues::new(greenfield);
        let view = adaptive_view(greenfield, &greenfield_values, &en);
        assert!(view.visible && view.checked);
        assert_eq!(view.label, "Fit to icons");
        greenfield_values.set("adaptive", 0.0).unwrap();
        assert!(!adaptive_view(greenfield, &greenfield_values, &en).checked);
    }

    #[test]
    fn preview_footer_texts() {
        let zh = Translator::new("zh-CN");
        let en = Translator::new("en");
        assert_eq!(
            preview_footer(PreviewIconState::Exact(12), &zh),
            "实时预览 · 使用你桌面上的 12 个图标"
        );
        assert_eq!(
            preview_footer(PreviewIconState::Hidden, &zh),
            "实时预览 · 桌面图标已隐藏"
        );
        assert_eq!(
            preview_footer(PreviewIconState::Grid, &zh),
            "实时预览 · 采用标准网格位置"
        );
        assert_eq!(
            preview_footer(PreviewIconState::Exact(3), &en),
            "Live preview · using the 3 icons on your desktop"
        );
        assert_eq!(
            preview_footer(PreviewIconState::None, &zh),
            "实时预览 · 采用标准网格位置"
        );
    }

    #[test]
    fn autostart_banner_uses_software_name_or_generic() {
        let zh = Translator::new("zh-CN");
        assert!(autostart_banner(None, &zh).is_none());
        let banner = autostart_banner(
            Some(&BlockedInfo {
                software: Some("SomeAV".into()),
            }),
            &zh,
        )
        .unwrap();
        assert_eq!(banner.title, "这次登录时没有自动启动");
        assert!(banner.text.contains("SomeAV"));
        assert_eq!(banner.button_label, "知道了");
        let generic = autostart_banner(Some(&BlockedInfo { software: None }), &zh).unwrap();
        assert_eq!(
            generic.text,
            "可能是安全软件或系统的启动应用设置阻止了启动。请检查系统的启动项设置并允许本应用。"
        );
        let en = Translator::new("en");
        assert_eq!(
            autostart_banner(
                Some(&BlockedInfo {
                    software: Some("AV".into())
                }),
                &en
            )
            .unwrap()
            .title,
            "Didn't start automatically this time"
        );
    }

    #[test]
    fn update_banner_state_machine() {
        let zh = Translator::new("zh-CN");
        let hidden = update_banner(&UpdateStatus::Idle, &zh, "栖屿");
        assert!(!hidden.visible);
        assert_eq!(hidden.action, UpdateAction::None);

        let checking = update_banner(&UpdateStatus::Checking, &zh, "栖屿");
        assert!(checking.visible && !checking.button_enabled);
        assert_eq!(checking.title, "正在检查更新");
        assert_eq!(checking.button_label, "更新中…");

        let available = update_banner(
            &UpdateStatus::Available {
                version: "1.2.0".into(),
            },
            &zh,
            "栖屿",
        );
        assert!(available.visible && available.button_enabled);
        assert_eq!(available.title, "发现新版本");
        assert_eq!(
            available.detail,
            "栖屿 1.2.0 可以更新；当前主题和设置会保留。"
        );
        assert_eq!(available.button_label, "现在更新");
        assert_eq!(available.action, UpdateAction::Install("1.2.0".into()));

        let downloading = update_banner(
            &UpdateStatus::Downloading {
                version: "1.2.0".into(),
                progress: 0.45,
            },
            &zh,
            "栖屿",
        );
        assert!(!downloading.button_enabled);
        assert_eq!(downloading.detail, "正在下载并安装… 45%");
        let installing = update_banner(
            &UpdateStatus::Installing {
                version: "1.2.0".into(),
                progress: 1.0,
            },
            &zh,
            "栖屿",
        );
        assert_eq!(installing.detail, "正在安装更新… 100%");

        let completed = update_banner(
            &UpdateStatus::Completed {
                version: "1.2.0".into(),
            },
            &zh,
            "栖屿",
        );
        assert_eq!(completed.title, "更新完成");
        assert!(!completed.button_enabled);
        assert_eq!(completed.button_label, "完成");

        let error_check = update_banner(
            &UpdateStatus::Error {
                version: None,
                error: UpdateErrorCode::NetworkTimeout,
            },
            &zh,
            "栖屿",
        );
        assert!(error_check.button_enabled);
        assert_eq!(error_check.title, "暂时无法检查更新");
        assert_eq!(error_check.detail, zh.t("ui.net.timeout", &[]));
        assert_eq!(error_check.button_label, "重试更新");
        assert_eq!(error_check.action, UpdateAction::Check);

        let error_update = update_banner(
            &UpdateStatus::Error {
                version: Some("1.2.0".into()),
                error: UpdateErrorCode::LowBattery,
            },
            &zh,
            "栖屿",
        );
        assert_eq!(error_update.title, "更新未完成");
        assert_eq!(error_update.button_label, "重试更新");
        assert_eq!(error_update.action, UpdateAction::Install("1.2.0".into()));
        let en = Translator::new("en");
        let error_unknown = update_banner(
            &UpdateStatus::Error {
                version: None,
                error: UpdateErrorCode::DownloadInvalid,
            },
            &en,
            "Islet",
        );
        assert!(error_unknown.detail.contains("verification"));
    }

    #[test]
    fn titles_are_localized() {
        let zh = Translator::new("zh-CN");
        let en = Translator::new("en");
        assert_eq!(settings_title(&zh), "栖屿 设置");
        assert_eq!(settings_title(&en), "Islet Settings");
        assert_eq!(demo_title(greenfield_meta(), &zh), "演示模式 · 青野");
        assert_eq!(demo_title(greenfield_meta(), &en), "Demo mode · Greenfield");
    }
}
