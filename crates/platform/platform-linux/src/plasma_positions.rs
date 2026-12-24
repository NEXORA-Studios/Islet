//! Real desktop icon rectangles from KDE Plasma (KConfig positions + KScreen geometry).
//!
//! Plasma's desktop containment (`org.kde.desktopcontainment` / FolderView) stores icon
//! grid positions in `~/.config/plasma-org.kde.plasma.desktop-appletsrc`:
//!
//! ```ini
//! [Containments][2]
//! wallpaperplugin=org.islet.wallpaper
//! [Containments][2][General]
//! lastScreen=1
//! lastResolution=1440x960
//! positions={"1440x960":["4","13","desktop:/foo.desktop","3","6"]}
//! ```
//!
//! `positions` is a JSON object written by Plasma's `Positioner`: per resolution a string
//! array whose first two entries are `(numStripes, perStripe)`, followed by groups of
//! `(desktop-url, stripe, pos)`. Cell dimensions are derived the same way FolderView does
//! (icon size + label lines + Kirigami spacing); `perStripe` lets us derive the cell width
//! from the logical screen width. The result is a list of logical-pixel rectangles in
//! screen-local coordinates, which is exactly what the scene field needs.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use islet_protocol::IconRect;
use serde_json::Value;

pub const ISLET_WALLPAPER_PLUGIN: &str = "org.islet.wallpaper";
const DESKTOP_CONFIG: &str = "plasma-org.kde.plasma.desktop-appletsrc";

/// One physical/ logical screen reported by KScreen.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenInfo {
    pub name: String,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
}

/// Resolved layout for the desktop containment that uses the Islet wallpaper plugin.
#[derive(Clone, Debug, PartialEq)]
pub struct PlasmaDesktopLayout {
    pub containment_id: String,
    pub screen: u32,
    pub logical_w: u32,
    pub logical_h: u32,
    /// Output (physical) frame size in pixels = logical size * scale.
    pub frame_w: u32,
    pub frame_h: u32,
    pub scale: f64,
    /// Real desktop icon rectangles in logical, screen-local coordinates.
    pub icons: Vec<IconRect>,
}

#[derive(Clone, Debug)]
struct Containment {
    id: String,
    wallpaper_plugin: String,
    activity_id: Option<String>,
    last_screen: u32,
    last_resolution: Option<String>,
    positions_raw: Option<String>,
    arrangement: u32,
    alignment: u32,
    icon_size: u32,
    text_lines: u32,
}

type SectionEntries = Vec<(String, String)>;
type Section = (Vec<String>, SectionEntries);

fn parse_sections(text: &str) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    let mut current: Option<Section> = None;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            if let Some(sec) = current.take() {
                sections.push(sec);
            }
            let inner = &line[1..line.len() - 1];
            let parts: Vec<String> = inner.split("][").map(|s| s.to_string()).collect();
            current = Some((parts, Vec::new()));
        } else if let Some((_, entries)) = current.as_mut() {
            if let Some((k, v)) = line.split_once('=') {
                entries.push((k.trim().to_string(), v.trim().to_string()));
            }
        }
    }
    if let Some(sec) = current.take() {
        sections.push(sec);
    }
    sections
}

fn parse_containments(text: &str) -> Vec<Containment> {
    let sections = parse_sections(text);
    let mut out: Vec<Containment> = Vec::new();
    for (path, entries) in sections {
        if path.first().map(String::as_str) != Some("Containments") || path.len() < 2 {
            continue;
        }
        let id = path[1].clone();
        let index = match out.iter().position(|c| c.id == id) {
            Some(i) => i,
            None => {
                out.push(Containment {
                    id: id.clone(),
                    wallpaper_plugin: String::new(),
                    activity_id: None,
                    last_screen: 0,
                    last_resolution: None,
                    positions_raw: None,
                    arrangement: 0,
                    alignment: 0,
                    icon_size: 3,
                    text_lines: 2,
                });
                out.len() - 1
            }
        };
        let c = &mut out[index];
        let sub = path.get(2).map(String::as_str);
        let direct = sub.is_none();
        let general = sub == Some("General");
        for (key, value) in entries {
            match key.as_str() {
                "wallpaperplugin" if direct => c.wallpaper_plugin = value,
                "activityId" if direct => {
                    if !value.is_empty() {
                        c.activity_id = Some(value);
                    }
                }
                "lastScreen" if direct || general => {
                    c.last_screen = value.parse().unwrap_or(0);
                }
                "lastResolution" if direct || general => c.last_resolution = Some(value),
                "positions" if direct || general => c.positions_raw = Some(value),
                "arrangement" if direct || general => {
                    c.arrangement = value.parse().unwrap_or(0);
                }
                "alignment" if direct || general => {
                    c.alignment = value.parse().unwrap_or(0);
                }
                "iconSize" if direct || general => {
                    c.icon_size = value.parse().unwrap_or(3);
                }
                "textLines" if direct || general => {
                    c.text_lines = value.parse().unwrap_or(2);
                }
                _ => {}
            }
        }
    }
    out
}

/// One entry of Plasma's `[ScreenMapping] screenMapping` list: which screen owns an icon.
type ScreenMappingEntry = (String, u32, String);

/// Split a KConfig string list on unescaped commas (`\,` is a literal comma).
fn split_kconfig_list(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                if let Some(next) = chars.next() {
                    cur.push(next);
                }
            }
            ',' => {
                out.push(std::mem::take(&mut cur));
            }
            other => cur.push(other),
        }
    }
    out.push(cur);
    out
}

/// Parse `[ScreenMapping] screenMapping=url,screen,activity,...`.
/// Returns `(present, entries)`: `present` is true when the key exists in the config.
fn parse_screen_mapping(text: &str) -> (bool, Vec<ScreenMappingEntry>) {
    let sections = parse_sections(text);
    for (path, entries) in sections {
        if path.len() == 1 && path[0] == "ScreenMapping" {
            for (key, value) in entries {
                if key == "screenMapping" {
                    let parts = split_kconfig_list(&value);
                    let mut mapping = Vec::new();
                    for chunk in parts.chunks(3) {
                        if chunk.len() < 3 {
                            continue;
                        }
                        let url = chunk[0].trim().to_string();
                        let Ok(screen) = chunk[1].trim().parse::<u32>() else {
                            continue;
                        };
                        let activity = chunk[2].trim().to_string();
                        if !url.is_empty() {
                            mapping.push((url, screen, activity));
                        }
                    }
                    return (true, mapping);
                }
            }
        }
    }
    (false, Vec::new())
}

fn icon_allowed_on_screen(
    url: &str,
    containment: &Containment,
    mapping_present: bool,
    mapping: &[ScreenMappingEntry],
) -> bool {
    if !mapping_present || mapping.is_empty() {
        return true;
    }
    if let Some((_, screen, activity)) = mapping.iter().rev().find(|(u, _, _)| u == url) {
        if let (Some(ca), false) = (&containment.activity_id, activity.is_empty()) {
            if ca != activity {
                return false;
            }
        }
        *screen == containment.last_screen
    } else {
        // Newly created files without a mapping entry default to the primary screen.
        containment.last_screen == 0
    }
}

fn icon_size_px(icon_size: u32) -> f32 {
    match icon_size {
        0 => 22.0,
        1 => 32.0,
        2 => 48.0,
        3 => 64.0,
        4 => 96.0,
        5 => 128.0,
        6 => 256.0,
        _ => 64.0,
    }
}

fn cell_extra(total: f32, cell: f32) -> f32 {
    let count = (total / cell).floor();
    if count <= 0.0 {
        return 0.0;
    }
    ((total - count * cell) / count).floor().max(0.0)
}

/// Compute FolderView cell size (logical pixels) for a screen and icon settings.
fn cell_dimensions(
    logical_w: f32,
    logical_h: f32,
    per_stripe: u32,
    icon_size: u32,
    text_lines: u32,
) -> (f32, f32) {
    // Kirigami Units defaults used by Plasma's FolderView (18 px grid unit, 4 px small spacing).
    const GRID_UNIT: f32 = 18.0;
    const SMALL_SPACING: f32 = 4.0;
    let icon_px = icon_size_px(icon_size);
    let min_width = icon_px + 2.0 * GRID_UNIT + 2.0 * SMALL_SPACING;
    let cell_w = if per_stripe > 0 {
        // FolderView's perStripe = floor(logical_w / cellWidth); derive cell width from it.
        (logical_w / per_stripe as f32).floor()
    } else {
        min_width + cell_extra(logical_w, min_width)
    };
    let icon_height = icon_px + GRID_UNIT * text_lines as f32 + SMALL_SPACING * 3.0;
    let cell_h = icon_height + cell_extra(logical_h, icon_height);
    (cell_w.max(16.0), cell_h.max(16.0))
}

fn parse_resolution(res: &str) -> Option<(u32, u32, f32)> {
    let res = res.trim();
    let (w, h) = res.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?, 1.0))
}

#[allow(clippy::too_many_arguments)]
fn icons_from_positions(
    positions_raw: &str,
    resolution: &str,
    logical_w: f32,
    logical_h: f32,
    containment: &Containment,
    mapping_present: bool,
    mapping: &[ScreenMappingEntry],
) -> Vec<IconRect> {
    let Ok(value) = serde_json::from_str::<Value>(positions_raw) else {
        return Vec::new();
    };
    let Some(map) = value.as_object() else {
        return Vec::new();
    };
    let Some(arr) = map.get(resolution).and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let strings: Vec<&str> = arr.iter().filter_map(|v| v.as_str()).collect();
    if strings.len() < 2 {
        return Vec::new();
    }
    let Ok(per_stripe) = strings[1].parse::<u32>() else {
        return Vec::new();
    };
    let (cell_w, cell_h) = cell_dimensions(
        logical_w,
        logical_h,
        per_stripe,
        containment.icon_size,
        containment.text_lines,
    );
    let mut icons = Vec::new();
    let mut i = 2;
    while i + 2 < strings.len() {
        let url = strings[i];
        let Ok(stripe) = strings[i + 1].parse::<f32>() else {
            i += 3;
            continue;
        };
        let Ok(pos) = strings[i + 2].parse::<f32>() else {
            i += 3;
            continue;
        };
        if !icon_allowed_on_screen(url, containment, mapping_present, mapping) {
            i += 3;
            continue;
        }
        let (mut x, y) = if containment.arrangement == 0 {
            // FlowLeftToRight: stripe = row, pos = column.
            (pos * cell_w, stripe * cell_h)
        } else {
            // FlowTopToBottom: stripe = column, pos = row.
            (stripe * cell_w, pos * cell_h)
        };
        if containment.alignment != 0 {
            x = logical_w - x - cell_w;
        }
        // The clickable icon + label occupies most of the cell; keep a small inner margin
        // so the scene hugs the visible icon rather than the empty cell gutter.
        let pad_x = (cell_w * 0.07).clamp(2.0, 8.0);
        let pad_y = (cell_h * 0.05).clamp(2.0, 8.0);
        let rect = IconRect::new(
            x + pad_x,
            y + pad_y,
            (cell_w - 2.0 * pad_x).max(8.0),
            (cell_h - 2.0 * pad_y).max(8.0),
        );
        if rect.x + rect.w > 0.0
            && rect.y + rect.h > 0.0
            && rect.x < logical_w
            && rect.y < logical_h
        {
            icons.push(rect);
        }
        i += 3;
    }
    icons
}

/// Resolve the Islet containment from Plasma config text and screen metadata.
pub fn resolve_layout(
    config_text: &str,
    screens: &[ScreenInfo],
    plugin_id: &str,
) -> Option<PlasmaDesktopLayout> {
    let containments = parse_containments(config_text);
    let (mapping_present, screen_mapping) = parse_screen_mapping(config_text);
    // Prefer a desktop containment whose wallpaper is the Islet plugin.
    let mut candidates: Vec<&Containment> = containments
        .iter()
        .filter(|c| c.wallpaper_plugin == plugin_id)
        .collect();
    if candidates.is_empty() {
        return None;
    }
    candidates.sort_by_key(|c| c.last_screen);
    for c in candidates {
        let positions_raw = c.positions_raw.as_deref().unwrap_or("");
        let parsed = serde_json::from_str::<Value>(positions_raw).ok();
        let map = parsed.as_ref().and_then(|v| v.as_object());
        let screen_by_index = screens
            .get(c.last_screen as usize)
            .or_else(|| screens.first());
        let resolution = c
            .last_resolution
            .clone()
            .filter(|r| map.map(|m| m.contains_key(r)).unwrap_or(false))
            .or_else(|| map.and_then(|m| m.keys().next().cloned()))
            .or_else(|| screen_by_index.map(|s| format!("{}x{}", s.logical_w, s.logical_h)));
        let Some(resolution) = resolution else {
            continue;
        };
        let Some((logical_w, logical_h, _)) = parse_resolution(&resolution) else {
            continue;
        };
        // Find the matching output: prefer resolution match, otherwise screen index.
        let screen = screens
            .iter()
            .find(|s| s.logical_w == logical_w && s.logical_h == logical_h)
            .or_else(|| screens.get(c.last_screen as usize))
            .or_else(|| screens.first());
        let scale = screen.map(|s| s.scale).unwrap_or(1.0);
        let frame_w = (logical_w as f64 * scale).round().max(1.0) as u32;
        let frame_h = (logical_h as f64 * scale).round().max(1.0) as u32;
        // No positions entry (for example all icons were moved to another display) is a
        // valid empty layout, not a detection failure.
        let has_positions = map
            .map(|m| m.get(&resolution).and_then(|v| v.as_array()).is_some())
            .unwrap_or(false);
        let icons = if has_positions {
            icons_from_positions(
                positions_raw,
                &resolution,
                logical_w as f32,
                logical_h as f32,
                c,
                mapping_present,
                &screen_mapping,
            )
        } else {
            Vec::new()
        };
        return Some(PlasmaDesktopLayout {
            containment_id: c.id.clone(),
            screen: c.last_screen,
            logical_w,
            logical_h,
            frame_w,
            frame_h,
            scale,
            icons,
        });
    }
    None
}

/// Parse `kscreen-doctor -j` output into logical screen sizes and scales.
pub fn parse_kscreen_json(json: &str) -> Vec<ScreenInfo> {
    let Ok(value) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    let Some(outputs) = value.get("outputs").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut screens = Vec::new();
    for out in outputs {
        if out.get("enabled").and_then(|v| v.as_bool()) == Some(false) {
            continue;
        }
        let name = out
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("output")
            .to_string();
        let scale = out.get("scale").and_then(|v| v.as_f64()).unwrap_or(1.0);
        let current_id = out.get("currentModeId").and_then(|v| v.as_str());
        let mut phys = None;
        if let Some(modes) = out.get("modes").and_then(|v| v.as_array()) {
            for mode in modes {
                let id_matches = match (current_id, mode.get("id").and_then(|v| v.as_str())) {
                    (Some(a), Some(b)) => a == b,
                    _ => false,
                };
                if id_matches {
                    let w = mode.pointer("/size/width").and_then(|v| v.as_u64());
                    let h = mode.pointer("/size/height").and_then(|v| v.as_u64());
                    if let (Some(w), Some(h)) = (w, h) {
                        phys = Some((w as f64, h as f64));
                    }
                    break;
                }
            }
        }
        let Some((pw, ph)) = phys else { continue };
        let logical_w = (pw / scale).round().max(1.0) as u32;
        let logical_h = (ph / scale).round().max(1.0) as u32;
        screens.push(ScreenInfo {
            name,
            logical_w,
            logical_h,
            scale,
        });
    }
    screens
}

fn desktop_config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    base.join(DESKTOP_CONFIG)
}

fn query_kscreen() -> Vec<ScreenInfo> {
    // Spawning `kscreen-doctor -j` on every layout poll is expensive on Wayland and
    // causes visible UI hitches. Screen geometry changes rarely, so cache it briefly.
    type ScreenCache = Mutex<Option<(Instant, Vec<ScreenInfo>)>>;
    static CACHE: OnceLock<ScreenCache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock() {
        if let Some((at, screens)) = guard.as_ref() {
            if at.elapsed() < Duration::from_secs(5) {
                return screens.clone();
            }
        }
    }
    let screens = {
        let Ok(output) = Command::new("kscreen-doctor").arg("-j").output() else {
            return Vec::new();
        };
        if !output.status.success() {
            return Vec::new();
        }
        parse_kscreen_json(&String::from_utf8_lossy(&output.stdout))
    };
    if let Ok(mut guard) = cache.lock() {
        *guard = Some((Instant::now(), screens.clone()));
    }
    screens
}

/// Read the current Plasma desktop config file text.
pub fn read_desktop_config() -> Option<String> {
    fs::read_to_string(desktop_config_path()).ok()
}

/// Query KScreen once (spawns `kscreen-doctor -j`).
pub fn query_screens() -> Vec<ScreenInfo> {
    query_kscreen()
}

/// Resolve the Islet layout from the current config using pre-queried screens.
pub fn detect_layout_with_screens(screens: &[ScreenInfo]) -> Option<PlasmaDesktopLayout> {
    let text = read_desktop_config()?;
    resolve_layout(&text, screens, ISLET_WALLPAPER_PLUGIN)
}

/// Detect the real Plasma desktop layout using the current user's config and KScreen.
pub fn detect_layout() -> Option<PlasmaDesktopLayout> {
    let screens = query_kscreen();
    detect_layout_with_screens(&screens)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_CONFIG: &str = r#"
[Containments][1]
plugin=org.kde.plasma.folder
wallpaperplugin=org.waywallen.kde

[Containments][1][General]
lastResolution=1920x1080
lastScreen=0
positions={"1920x1080":["1","17","desktop:/chrome-a.desktop","0","1","desktop:/chrome-b.desktop","0","2","desktop:/steam.desktop","0","0"]}

[Containments][2]
plugin=org.kde.plasma.folder
wallpaperplugin=org.islet.wallpaper

[Containments][2][General]
lastResolution=1440x960
lastScreen=1
positions={"1440x960":["4","13","desktop:/chrome-bgdbmehlmdmddlgneophbcddadgknlpm-Default.desktop","3","6"]}

[Containments][3]
plugin=org.kde.panel
"#;

    const SAMPLE_KSCREEN: &str = r#"{
      "outputs": [
        {"name":"HDMI-A-1","enabled":true,"scale":1,"currentModeId":"2",
         "modes":[{"id":"2","size":{"width":1920,"height":1080}}]},
        {"name":"eDP-1","enabled":true,"scale":1.5,"currentModeId":"29",
         "modes":[{"id":"29","size":{"width":2160,"height":1440}}]}
      ]
    }"#;

    #[test]
    fn parses_kscreen_outputs() {
        let screens = parse_kscreen_json(SAMPLE_KSCREEN);
        assert_eq!(screens.len(), 2);
        assert_eq!(screens[0].name, "HDMI-A-1");
        assert_eq!((screens[0].logical_w, screens[0].logical_h), (1920, 1080));
        assert_eq!(screens[0].scale, 1.0);
        assert_eq!(screens[1].name, "eDP-1");
        assert_eq!((screens[1].logical_w, screens[1].logical_h), (1440, 960));
        assert_eq!(screens[1].scale, 1.5);
    }

    #[test]
    fn resolves_islet_containment_and_real_icon_rect() {
        let screens = parse_kscreen_json(SAMPLE_KSCREEN);
        let layout = resolve_layout(SAMPLE_CONFIG, &screens, ISLET_WALLPAPER_PLUGIN).unwrap();
        assert_eq!(layout.containment_id, "2");
        assert_eq!(layout.screen, 1);
        assert_eq!((layout.logical_w, layout.logical_h), (1440, 960));
        assert_eq!((layout.frame_w, layout.frame_h), (2160, 1440));
        assert_eq!(layout.scale, 1.5);
        assert_eq!(layout.icons.len(), 1);
        let icon = layout.icons[0];
        // perStripe=13 on 1440px -> cell width 110; icon at stripe 3, pos 6 -> cell (660, 360).
        // cell height 120; padding = 7% width (7.7) / 5% height (6).
        assert!((icon.x - 667.7).abs() < 1.0, "icon.x={}", icon.x);
        assert!((icon.y - 366.0).abs() < 1.0, "icon.y={}", icon.y);
        assert!((icon.w - 94.6).abs() < 1.0, "icon.w={}", icon.w);
        assert!((icon.h - 108.0).abs() < 1.0, "icon.h={}", icon.h);
    }

    #[test]
    fn containment_without_islet_plugin_is_ignored() {
        // Only containment 1 exists, using a different wallpaper plugin.
        let config = r#"
[Containments][1]
wallpaperplugin=org.kde.image
[Containments][1][General]
lastResolution=1920x1080
positions={"1920x1080":["1","17","desktop:/a.desktop","0","0"]}
"#;
        assert!(resolve_layout(config, &[], ISLET_WALLPAPER_PLUGIN).is_none());
    }

    #[test]
    fn parses_multiple_icons_and_rows_mode() {
        let screens = vec![ScreenInfo {
            name: "HDMI-A-1".into(),
            logical_w: 1920,
            logical_h: 1080,
            scale: 1.0,
        }];
        let layout = resolve_layout(SAMPLE_CONFIG, &screens, "org.waywallen.kde").unwrap();
        assert_eq!(layout.containment_id, "1");
        assert_eq!(layout.icons.len(), 3);
        // cell width = floor(1920/17) = 112, cell height = 120; padding = 7.84 / 6.
        // Array order: chrome-a (pos 1), chrome-b (pos 2), steam (pos 0).
        let chrome_a = layout.icons[0];
        assert!(
            (chrome_a.x - 119.84).abs() < 1.0,
            "chrome_a.x={}",
            chrome_a.x
        );
        assert!((chrome_a.y - 6.0).abs() < 1.0, "chrome_a.y={}", chrome_a.y);
        let steam = layout.icons[2];
        assert!((steam.x - 7.84).abs() < 1.0, "steam.x={}", steam.x);
        assert!((steam.y - 6.0).abs() < 1.0, "steam.y={}", steam.y);
    }

    #[test]
    fn empty_positions_resolution_yields_no_icons() {
        let config = r#"
[Containments][2]
wallpaperplugin=org.islet.wallpaper
[Containments][2][General]
lastResolution=1440x960
positions={"1440x960":["1","13"],"1920x1080":["1","17","desktop:/x.desktop","0","0"]}
"#;
        let screens = vec![ScreenInfo {
            name: "eDP-1".into(),
            logical_w: 1440,
            logical_h: 960,
            scale: 1.5,
        }];
        let layout = resolve_layout(config, &screens, ISLET_WALLPAPER_PLUGIN).unwrap();
        assert!(layout.icons.is_empty());
    }

    #[test]
    fn missing_positions_is_an_empty_layout_not_none() {
        let config = r#"
[Containments][2]
wallpaperplugin=org.islet.wallpaper
lastScreen=1
[Containments][2][General]
lastResolution=1440x960
"#;
        let screens = vec![ScreenInfo {
            name: "eDP-1".into(),
            logical_w: 1440,
            logical_h: 960,
            scale: 1.5,
        }];
        let layout = resolve_layout(config, &screens, ISLET_WALLPAPER_PLUGIN).unwrap();
        assert_eq!((layout.logical_w, layout.logical_h), (1440, 960));
        assert_eq!((layout.frame_w, layout.frame_h), (2160, 1440));
        assert!(layout.icons.is_empty());
    }

    #[test]
    fn screen_mapping_filters_icons_for_the_current_screen() {
        let base = r#"
[Containments][2]
wallpaperplugin=org.islet.wallpaper
activityId=act1
lastScreen=1
[Containments][2][General]
lastResolution=1440x960
positions={"1440x960":["2","13","desktop:/a.desktop","0","0","desktop:/b.desktop","1","0","desktop:/c.desktop","2","0"]}
"#;
        let screens = vec![ScreenInfo {
            name: "eDP-1".into(),
            logical_w: 1440,
            logical_h: 960,
            scale: 1.5,
        }];
        // All icons mapped to screen 0 -> screen 1 sees none.
        let all_zero = format!(
            "{base}\n[ScreenMapping]\nscreenMapping=desktop:/a.desktop,0,act1,desktop:/b.desktop,0,act1,desktop:/c.desktop,0,act1\n"
        );
        let layout = resolve_layout(&all_zero, &screens, ISLET_WALLPAPER_PLUGIN).unwrap();
        assert!(layout.icons.is_empty());

        // Move b.desktop to screen 1 -> only b is visible on this screen.
        let moved = format!(
            "{base}\n[ScreenMapping]\nscreenMapping=desktop:/a.desktop,0,act1,desktop:/b.desktop,1,act1,desktop:/c.desktop,0,act1\n"
        );
        let layout = resolve_layout(&moved, &screens, ISLET_WALLPAPER_PLUGIN).unwrap();
        assert_eq!(layout.icons.len(), 1);
        let icon = layout.icons[0];
        // b is at stripe 1, pos 0 -> cell x=0, y=120; pad = 7.7 / 6.
        assert!((icon.x - 7.7).abs() < 1.0, "icon.x={}", icon.x);
        assert!((icon.y - 126.0).abs() < 1.0, "icon.y={}", icon.y);
    }

    #[test]
    fn split_kconfig_list_handles_escaped_commas() {
        let parts = split_kconfig_list("desktop:/a\\,b.desktop,0,act,desktop:/c.desktop,1,act");
        assert_eq!(parts.len(), 6);
        assert_eq!(parts[0], "desktop:/a,b.desktop");
        assert_eq!(parts[1], "0");
    }
}
