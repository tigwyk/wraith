//! Typed key table: key name → setter on `Config`.
use crate::{AgentNotify, CloseOnExit, Config, CursorStyle, QuickPosition, QuickScreen, Rgb, RightClick, WorkspaceDef};

/// Set `key` from `value`. An empty value resets the key to its default.
pub fn apply(c: &mut Config, key: &str, value: &str) -> Result<(), String> {
    let d = Config::default();
    macro_rules! set {
        ($field:ident, $parse:expr) => {{
            c.$field = if value.is_empty() { d.$field } else { $parse(value)? };
        }};
    }
    match key {
        "font-family" => {
            if value.is_empty() {
                c.font_family.clear();
                c.font_family_set = true;
            } else {
                // The first explicit family replaces the default list.
                if !c.font_family_set {
                    c.font_family.clear();
                    c.font_family_set = true;
                }
                c.font_family.push(value.to_string());
            }
        }
        "font-feature" => {
            if value.is_empty() {
                c.font_feature.clear();
            } else {
                c.font_feature.push(value.to_string());
            }
        }
        "font-size" => set!(font_size, |v: &str| num(v).filter(|n| *n > 0.0).ok_or_else(|| bad(v))),
        "background" => set!(background, rgb),
        "foreground" => set!(foreground, rgb),
        "cursor-color" => set!(cursor_color, |v| rgb(v).map(Some)),
        "cursor-text" => set!(cursor_text, |v| rgb(v).map(Some)),
        "selection-background" => set!(selection_background, |v| rgb(v).map(Some)),
        "selection-foreground" => set!(selection_foreground, |v| rgb(v).map(Some)),
        "palette" => {
            if value.is_empty() {
                c.palette = d.palette;
            } else {
                let (i, col) = value.split_once('=').ok_or_else(|| bad(value))?;
                let i: u8 = i.trim().parse().map_err(|_| bad(value))?;
                c.palette[i as usize] = rgb(col.trim())?;
            }
        }
        "background-opacity" => set!(background_opacity, |v: &str| num(v)
            .filter(|n| (0.0..=1.0).contains(n))
            .ok_or_else(|| bad(v))),
        "cursor-style" => set!(cursor_style, |v| match v {
            "block" => Ok(CursorStyle::Block),
            "bar" => Ok(CursorStyle::Bar),
            "underline" => Ok(CursorStyle::Underline),
            "block_hollow" => Ok(CursorStyle::BlockHollow),
            _ => Err(bad(v)),
        }),
        "cursor-style-blink" => set!(cursor_style_blink, boolean),
        "window-padding-x" => set!(window_padding_x, |v: &str| v.parse().map_err(|_| bad(v))),
        "window-padding-y" => set!(window_padding_y, |v: &str| v.parse().map_err(|_| bad(v))),
        "scrollback-limit" => {
            // Bytes, like Ghostty. Capped so a typo cannot make memory unbounded (spec 6.3).
            let n: u64 = if value.is_empty() { d.scrollback_limit as u64 } else { value.parse().map_err(|_| bad(value))? };
            c.scrollback_limit = n.min(crate::MAX_SCROLLBACK_BYTES as u64) as usize;
            if n > crate::MAX_SCROLLBACK_BYTES as u64 {
                return Err(format!("scrollback-limit {n} exceeds 1 GiB; using 1 GiB"));
            }
        }
        "copy-on-select" => set!(copy_on_select, boolean),
        "right-click-action" => set!(right_click_action, |v| match v {
            "paste" => Ok(RightClick::Paste),
            "context-menu" | "menu" => Ok(RightClick::Menu),
            _ => Err(bad(v)),
        }),
        "command" => set!(command, |v: &str| Ok::<_, String>(Some(v.to_string()))),
        "close-on-exit" => set!(close_on_exit, |v| match v {
            "clean" => Ok(CloseOnExit::Clean),
            "true" | "always" => Ok(CloseOnExit::Always),
            "false" | "never" => Ok(CloseOnExit::Never),
            _ => Err(bad(v)),
        }),
        "agent-notify" => {
            let mut n = AgentNotify { toast: false, flash: false, badge: false, sound: false, ..c.agent_notify };
            if value.is_empty() {
                n = AgentNotify { when_always: n.when_always, quiet: n.quiet, ..AgentNotify::default() };
            }
            // `none`, alone, turns every way off (an empty value means the default instead).
            for w in value.split(',').map(str::trim).filter(|w| !w.is_empty() && value.trim() != "none") {
                match w {
                    "toast" => n.toast = true,
                    "flash" => n.flash = true,
                    "badge" => n.badge = true,
                    "sound" => n.sound = true,
                    _ => return Err(bad(value)),
                }
            }
            c.agent_notify = n;
        }
        "agent-notify-when" => {
            c.agent_notify.when_always = match value {
                "" | "unfocused" => false,
                "always" => true,
                _ => return Err(bad(value)),
            }
        }
        "agent-notify-quiet" => {
            c.agent_notify.quiet = if value.is_empty() {
                None
            } else {
                let hm = |s: &str| -> Option<u32> {
                    let (h, m) = s.trim().split_once(':')?;
                    let (h, m) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?);
                    (h < 24 && m < 60).then_some(h * 60 + m)
                };
                let (a, b) = value.split_once('-').ok_or_else(|| bad(value))?;
                Some((hm(a).ok_or_else(|| bad(value))?, hm(b).ok_or_else(|| bad(value))?))
            }
        }
        "agent-detect" => {
            if value.is_empty() {
                c.agent_detect.clear();
            } else {
                let (name, re) = value.split_once(':').filter(|(n, r)| !n.trim().is_empty() && !r.is_empty()).ok_or_else(|| bad(value))?;
                c.agent_detect.push((name.trim().to_string(), re.to_string()));
            }
        }
        "workspace" => {
            if value.is_empty() {
                c.workspaces.clear();
            } else {
                c.workspaces.push(workspace(value)?);
            }
        }
        "profile" => {
            if value.is_empty() {
                c.profiles.clear();
            } else {
                let (n, cmd) = value.split_once(':').filter(|(n, cmd)| !n.is_empty() && !cmd.is_empty()).ok_or_else(|| bad(value))?;
                c.profiles.retain(|(p, _)| p != n);
                c.profiles.push((n.to_string(), cmd.to_string()));
            }
        }
        "profile-dir" | "profile-theme" | "profile-icon" | "profile-font" | "profile-font-size" | "profile-padding" | "profile-opacity" => {
            use crate::ProfileExtra as E;
            let kind = match key {
                "profile-dir" => E::Dir,
                "profile-theme" => E::Theme,
                "profile-icon" => E::Icon,
                "profile-font" => E::Font,
                "profile-font-size" => E::FontSize,
                "profile-padding" => E::Padding,
                _ => E::Opacity,
            };
            if value.is_empty() {
                c.profile_extras.retain(|(_, k, _)| *k != kind);
            } else {
                let (n, v) = value.split_once(':').filter(|(n, v)| !n.is_empty() && !v.is_empty()).ok_or_else(|| bad(value))?;
                let ok = match kind {
                    E::Font => crate::font_list(v).is_some(),
                    E::FontSize => crate::font_size(v).is_some(),
                    E::Padding => crate::padding(v).is_some(),
                    E::Opacity => crate::opacity(v).is_some(),
                    _ => true,
                };
                if !ok {
                    return Err(bad(v));
                }
                c.profile_extras.retain(|(p, k, _)| !(p == n && *k == kind));
                c.profile_extras.push((n.to_string(), kind, v.to_string()));
            }
        }
        "windows-terminal-profiles" => set!(windows_terminal_profiles, boolean),
        "profile-detect" => set!(profile_detect, boolean),
        "default-profile" => set!(default_profile, |v: &str| Ok::<_, String>(Some(v.to_string()))),
        "shell-integration" => set!(shell_integration, |v: &str| match v {
            "none" => Ok(false),
            "detect" | "pwsh" | "bash" | "zsh" => Ok(true),
            _ => Err(bad(v)),
        }),
        "sidebar-visible" => set!(sidebar_visible, boolean),
        "agent-tab-pulse" => set!(agent_tab_pulse, boolean),
        "sidebar-width" => set!(sidebar_width, |v: &str| v.parse::<u16>().map(|n| n.clamp(10, 60)).map_err(|_| bad(v))),
        "unfocused-split-opacity" => set!(unfocused_split_opacity, |v: &str| num(v).map(|n| n.clamp(0.15, 1.0)).ok_or_else(|| bad(v))),
        "image-storage-limit" => set!(image_storage_limit, |v: &str| v.parse::<u64>().map_err(|_| bad(v))),
        "keybind" => {
            if let Some(global) = value.strip_prefix("global:") {
                match crate::keybind::parse_global(global)? {
                    (t, true) => c.quick_terminal_hotkey = Some(t),
                    // Unbinding another key leaves the quick terminal's hotkey alone.
                    (t, false) if c.quick_terminal_hotkey.as_ref() == Some(&t) => c.quick_terminal_hotkey = None,
                    (_, false) => {}
                }
            } else {
                if value.rsplit_once('=').is_some_and(|(_, a)| a.trim() == "toggle_quick_terminal") {
                    return Err("toggle_quick_terminal needs `global:`".into());
                }
                crate::keybind::apply(&mut c.keybinds, value)?;
                if value.is_empty() {
                    c.quick_terminal_hotkey = d.quick_terminal_hotkey.clone();
                } else if value == "clear" {
                    c.quick_terminal_hotkey = None;
                }
            }
        }
        "quick-terminal-position" => set!(quick_terminal_position, |v| match v {
            "top" => Ok(QuickPosition::Top),
            "bottom" => Ok(QuickPosition::Bottom),
            "left" | "right" | "center" => Err(format!("`{v}` is not supported yet; using top")),
            _ => Err(bad(v)),
        }),
        "quick-terminal-size" => set!(quick_terminal_size, crate::quick_size),
        "quick-terminal-screen" => set!(quick_terminal_screen, |v| match v {
            "main" | "macos-menu-bar" => Ok(QuickScreen::Main),
            "mouse" => Ok(QuickScreen::Mouse),
            _ => Err(bad(v)),
        }),
        "quick-terminal" => set!(quick_terminal, boolean),
        "quick-terminal-autohide" => set!(quick_terminal_autohide, boolean),
        "quick-terminal-animation-duration" => set!(quick_terminal_animation_duration, |v: &str| num(v)
            .filter(|n| (0.0..=1.0).contains(n))
            .ok_or_else(|| format!("invalid quick-terminal-animation-duration `{v}`: use 0 to 1 seconds"))),
        _ => return Err(format!("unknown key `{key}`")),
    }
    Ok(())
}

const LAYOUTS: [&str; 4] = ["single", "cols", "rows", "grid"];

/// `name[:dir[:layout]]`. The directory may hold a drive colon, so the layout is the last segment
/// only when it has no path separator.
fn workspace(v: &str) -> Result<WorkspaceDef, String> {
    let (name, rest) = v.split_once(':').unwrap_or((v, ""));
    let name = name.trim();
    if name.is_empty() {
        return Err(bad(v));
    }
    let (dir, layout) = match rest.rsplit_once(':') {
        Some((d, l)) if !l.is_empty() && !l.contains(['\\', '/']) => {
            if !LAYOUTS.contains(&l) {
                return Err(format!("unknown workspace layout `{l}` (single, cols, rows, grid)"));
            }
            (d, l)
        }
        _ => (rest, "single"),
    };
    Ok(WorkspaceDef { name: name.to_string(), dir: (!dir.is_empty()).then(|| dir.to_string()), layout: layout.to_string() })
}

fn bad(v: &str) -> String {
    format!("invalid value `{v}`")
}

fn num(v: &str) -> Option<f32> {
    v.parse::<f32>().ok().filter(|n| n.is_finite())
}

fn boolean(v: &str) -> Result<bool, String> {
    match v {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(bad(v)),
    }
}

pub fn rgb(v: &str) -> Result<Rgb, String> {
    let h = v.strip_prefix('#').unwrap_or(v);
    if h.len() != 6 || !h.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(bad(v));
    }
    let b = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap();
    Ok(Rgb(b(0), b(2), b(4)))
}
