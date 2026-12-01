use std::path::{Path, PathBuf};

use wraith_config::{CursorStyle, Rgb, load, parse_str};

fn p() -> &'static Path {
    Path::new("C:/cfg/config")
}
fn themes() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/themes")
}

#[test]
fn parses_basic_keys() {
    let (c, d) = parse_str("font-size = 14\nfont-family = Iosevka\nfont-family = Segoe UI Emoji\n", p(), &themes());
    assert!(d.is_empty(), "{d:?}");
    assert_eq!(c.font_size, 14.0);
    assert_eq!(c.font_family, vec!["Iosevka", "Segoe UI Emoji"]);
}

#[test]
fn defaults() {
    let (c, _) = parse_str("", p(), &themes());
    assert_eq!(c.font_family, vec!["Cascadia Mono"]);
    assert_eq!(c.font_size, 12.0);
    assert_eq!(c.scrollback_limit, 10_000_000);
    assert_eq!(c.cursor_style, CursorStyle::Block);
    assert_eq!(c.palette[1], Rgb(0xcd, 0, 0)); // xterm default red
    assert_eq!(c.palette[255], Rgb(0xee, 0xee, 0xee));
}

#[test]
fn unknown_key_keeps_default_and_reports_line() {
    let (c, d) = parse_str("font-size = 14\nfont-sise = 99\n", p(), &themes());
    assert_eq!(c.font_size, 14.0);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].line, 2);
}

#[test]
fn invalid_value_keeps_default() {
    let (c, d) = parse_str("font-size = huge\n", p(), &themes());
    assert_eq!(c.font_size, 12.0);
    assert_eq!(d[0].line, 1);
}

#[test]
fn bom_and_crlf_are_ignored() {
    let (c, d) = parse_str("\u{feff}font-size = 15\r\ncopy-on-select = true\r\n", p(), &themes());
    assert!(d.is_empty(), "{d:?}");
    assert_eq!(c.font_size, 15.0);
    assert!(c.copy_on_select);
}

#[test]
fn comments_quotes_and_empty_value_reset() {
    let (c, _) = parse_str("# x\nfont-family = \"Cascadia Code\"\nfont-family =\nfont-family = Iosevka\n", p(), &themes());
    assert_eq!(c.font_family, vec!["Iosevka"]);
}

#[test]
fn theme_then_override() {
    let (c, d) = parse_str("background = #000001\ntheme = Dracula\n", p(), &themes());
    assert!(d.is_empty(), "{d:?}");
    assert_eq!(c.background, Rgb(0, 0, 1)); // explicit beats theme regardless of order
    assert_eq!(c.foreground, Rgb(0xf8, 0xf8, 0xf2));
    assert_eq!(c.palette[1], Rgb(0xff, 0x55, 0x55));
}

#[test]
fn unknown_theme_is_reported() {
    let (_, d) = parse_str("theme = NoSuchTheme\n", p(), &themes());
    assert_eq!(d.len(), 1);
}

#[test]
fn palette_and_enums() {
    let (c, d) = parse_str("palette = 4=#0000ff\ncursor-style = bar\nright-click-action = menu\nbackground-opacity = 0.9\n", p(), &themes());
    assert!(d.is_empty(), "{d:?}");
    assert_eq!(c.palette[4], Rgb(0, 0, 255));
    assert_eq!(c.cursor_style, CursorStyle::Bar);
    assert_eq!(c.background_opacity, 0.9);
}

#[test]
fn close_on_exit_defaults_to_clean_and_keeps_boolean_spellings() {
    use wraith_config::CloseOnExit;
    let at = |v: &str| parse_str(&format!("close-on-exit = {v}\n"), p(), &themes()).0.close_on_exit;
    assert_eq!(parse_str("", p(), &themes()).0.close_on_exit, CloseOnExit::Clean);
    assert_eq!(at("clean"), CloseOnExit::Clean);
    assert_eq!((at("true"), at("always")), (CloseOnExit::Always, CloseOnExit::Always));
    assert_eq!((at("false"), at("never")), (CloseOnExit::Never, CloseOnExit::Never));
    let (_, d) = parse_str("close-on-exit = sometimes\n", p(), &themes());
    assert_eq!(d.len(), 1, "a bad value is reported");
}

#[test]
fn agent_detect_entries_accumulate_and_reset() {
    let (c, d) = parse_str("agent-detect = mybot:(?i)mybot\\.exe\nagent-detect = other:x:y\n", p(), &themes());
    assert!(d.is_empty(), "{d:?}");
    assert_eq!(c.agent_detect, vec![("mybot".to_string(), "(?i)mybot\\.exe".to_string()), ("other".to_string(), "x:y".to_string())]);
    let (c, _) = parse_str("agent-detect = a:b\nagent-detect =\n", p(), &themes());
    assert!(c.agent_detect.is_empty(), "an empty value clears the list");
    let (_, d) = parse_str("agent-detect = nocolon\n", p(), &themes());
    assert_eq!(d.len(), 1);
}

#[test]
fn include_cycle_is_reported_not_infinite() {
    let dir = std::env::temp_dir().join(format!("wraith-cfg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a"), "font-size = 13\nconfig-file = b\n").unwrap();
    std::fs::write(dir.join("b"), "config-file = a\n").unwrap();
    let (c, d) = load(&dir.join("a"), &themes());
    assert_eq!(c.font_size, 13.0);
    assert_eq!(d.len(), 1, "{d:?}");
}

#[test]
fn optional_missing_include_is_silent() {
    let (_, d) = parse_str("config-file = ?C:/nope/missing\n", p(), &themes());
    assert!(d.is_empty(), "{d:?}");
}

#[test]
fn every_bundled_theme_parses() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/themes");
    let mut n = 0;
    for e in std::fs::read_dir(&dir).unwrap() {
        let name = e.unwrap().file_name().into_string().unwrap();
        if name == "LICENSE" || name == "README.md" {
            continue;
        }
        let (c, d) = parse_str(&format!("theme = {name}\n"), p(), &dir);
        assert!(d.is_empty(), "{name}: {d:?}");
        assert_eq!(c.theme.as_deref(), Some(name.as_str()));
        n += 1;
    }
    assert!(n > 800, "only {n} themes");
}

#[test]
fn scrollback_limit_is_bytes_like_ghostty() {
    let (c, d) = parse_str("scrollback-limit = 10000000
", p(), &themes());
    assert!(d.is_empty(), "{d:?}");
    assert_eq!(c.scrollback_limit, 10_000_000);
    // ~12 bytes per cell: 80 columns -> ~10k lines; never zero for tiny limits.
    assert_eq!(c.scrollback_lines(80), 10_416);
    let (c, _) = parse_str("scrollback-limit = 0
", p(), &themes());
    assert_eq!(c.scrollback_lines(80), 0);
}

#[test]
fn scrollback_limit_is_capped() {
    let (c, d) = parse_str("scrollback-limit = 1000000000000
", p(), &themes());
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(c.scrollback_limit, 1 << 30);
}

fn tmp(name: &str, bytes: &[u8]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("wraith-enc-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("config");
    std::fs::write(&f, bytes).unwrap();
    f
}

#[test]
fn utf16_config_from_notepad_parses() {
    let mut bytes = vec![0xFF, 0xFE];
    for u in "font-size = 15
".encode_utf16() {
        bytes.extend(u.to_le_bytes());
    }
    let (c, d) = load(&tmp("utf16", &bytes), &themes());
    assert!(d.is_empty(), "{d:?}");
    assert_eq!(c.font_size, 15.0);
}

#[test]
fn non_utf8_config_keeps_valid_lines_and_reports() {
    // cp1252 "Cafe" with e-acute (0xE9) in a font name: not UTF-8.
    let (c, d) = load(&tmp("cp1252", b"font-size = 15\nfont-family = Caf\xe9\n"), &themes());
    assert_eq!(c.font_size, 15.0);
    assert!(d.iter().any(|d| d.message.contains("UTF-8")), "{d:?}");
}

#[test]
fn unreadable_config_is_an_error_not_defaults() {
    let dir = std::env::temp_dir().join(format!("wraith-dir-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    assert!(wraith_config::load_checked(&dir, &themes()).is_err(), "a directory is not readable as a file");
    assert!(wraith_config::load_checked(&dir.join("missing"), &themes()).is_ok(), "missing file = defaults");
}

#[test]
fn workspace_key_parses_name_dir_layout() {
    let (c, d) = parse_str("workspace = api:C:/src/api:cols\nworkspace = web\nworkspace = lin:/home/x/app\nworkspace = g::grid\n", p(), &themes());
    assert!(d.is_empty(), "{d:?}");
    let w = &c.workspaces;
    assert_eq!((w[0].name.as_str(), w[0].dir.as_deref(), w[0].layout.as_str()), ("api", Some("C:/src/api"), "cols"));
    assert_eq!((w[1].name.as_str(), w[1].dir.as_deref(), w[1].layout.as_str()), ("web", None, "single"));
    assert_eq!((w[2].name.as_str(), w[2].dir.as_deref(), w[2].layout.as_str()), ("lin", Some("/home/x/app"), "single"));
    assert_eq!((w[3].name.as_str(), w[3].dir.as_deref(), w[3].layout.as_str()), ("g", None, "grid"));
    let (c, _) = parse_str("workspace = a\nworkspace =\n", p(), &themes());
    assert!(c.workspaces.is_empty(), "empty value clears");
}

#[test]
fn unknown_layout_is_diagnostic() {
    let (c, d) = parse_str("workspace = api:C:/src:diagonal\n", p(), &themes());
    assert_eq!(d.len(), 1, "{d:?}");
    assert!(c.workspaces.is_empty());
}

#[test]
fn profile_and_default_profile() {
    let (c, d) = parse_str("profile = dev:C:/tools/sh.exe -l\ndefault-profile = dev\nshell-integration = none\n", p(), &themes());
    assert!(d.is_empty(), "{d:?}");
    assert_eq!(c.profiles, vec![("dev".to_string(), "C:/tools/sh.exe -l".to_string())]);
    assert_eq!(c.default_profile.as_deref(), Some("dev"));
    assert!(!c.shell_integration);
    let (c, _) = parse_str("", p(), &themes());
    assert!(c.shell_integration && c.default_profile.is_none() && c.profiles.is_empty());
}

#[test]
fn sidebar_and_split_opacity_clamp() {
    let (c, d) = parse_str("sidebar-visible = false\nsidebar-width = 200\nunfocused-split-opacity = 0.01\n", p(), &themes());
    assert!(d.is_empty(), "{d:?}");
    assert!(!c.sidebar_visible);
    assert_eq!(c.sidebar_width, 60);
    assert_eq!(c.unfocused_split_opacity, 0.15);
    let (c, _) = parse_str("sidebar-width = 2\nunfocused-split-opacity = 7\n", p(), &themes());
    assert_eq!((c.sidebar_width, c.unfocused_split_opacity), (10, 1.0));
    let (c, _) = parse_str("", p(), &themes());
    assert_eq!((c.sidebar_visible, c.sidebar_width, c.unfocused_split_opacity), (true, 24, 0.85));
}

#[test]
fn image_storage_limit_parses_bytes() {
    let (c, d) = parse_str("image-storage-limit = 1048576\n", p(), &themes());
    assert!(d.is_empty(), "{d:?}");
    assert_eq!(c.image_storage_limit, 1_048_576);
    let (c, _) = parse_str("", p(), &themes());
    assert_eq!(c.image_storage_limit, 320 * 1024 * 1024);
}

#[test]
fn agent_notify_keys() {
    use wraith_config::AgentNotify;
    let d = parse_str("", p(), &themes()).0.agent_notify;
    assert_eq!(d, AgentNotify { toast: true, flash: true, badge: true, sound: false, when_always: false, quiet: None });
    let (c, diags) = parse_str("agent-notify = toast,sound\nagent-notify-when = always\nagent-notify-quiet = 22:00-08:30\n", p(), &themes());
    assert!(diags.is_empty(), "{diags:?}");
    assert_eq!(c.agent_notify, AgentNotify { toast: true, flash: false, badge: false, sound: true, when_always: true, quiet: Some((22 * 60, 8 * 60 + 30)) });
    for bad in ["agent-notify = toast,beep", "agent-notify-when = sometimes", "agent-notify-quiet = 25:00-08:00", "agent-notify-quiet = 22:00"] {
        assert_eq!(parse_str(&format!("{bad}\n"), p(), &themes()).1.len(), 1, "{bad}");
    }
}

#[test]
fn agent_tab_pulse_parses() {
    let (d, _) = parse_str("", p(), &themes());
    assert!(!d.agent_tab_pulse);
    let (c, diags) = parse_str("agent-tab-pulse = true\n", p(), &themes());
    assert!(diags.is_empty(), "{diags:?}");
    assert!(c.agent_tab_pulse);
}

#[test]
fn agent_notify_none_turns_all_off() {
    let (c, d) = parse_str("agent-notify = none\n", p(), &themes());
    assert!(d.is_empty(), "{d:?}");
    let n = c.agent_notify;
    assert!(!n.toast && !n.flash && !n.badge && !n.sound);
    let (_, d) = parse_str("agent-notify = none,toast\n", p(), &themes());
    assert_eq!(d.len(), 1, "none mixes with nothing");
}

#[test]
fn windows_terminal_profiles_key() {
    assert!(parse_str("", p(), &themes()).0.windows_terminal_profiles);
    let (c, d) = parse_str("windows-terminal-profiles = false\n", p(), &themes());
    assert!(d.is_empty() && !c.windows_terminal_profiles, "{d:?}");
    assert_eq!(parse_str("windows-terminal-profiles = maybe\n", p(), &themes()).1.len(), 1);
}

#[test]
fn profile_extras_parse() {
    use wraith_config::ProfileExtra;
    let (c, d) = parse_str(
        "profile-dir = Ubuntu:~/src\nprofile-theme = My Shell:Campbell\nprofile-icon = Ubuntu:🐧\nprofile-dir = Ubuntu:~/other\n",
        p(),
        &themes(),
    );
    assert!(d.is_empty(), "{d:?}");
    assert_eq!(
        c.profile_extras,
        vec![
            ("My Shell".to_string(), ProfileExtra::Theme, "Campbell".to_string()),
            ("Ubuntu".to_string(), ProfileExtra::Icon, "🐧".to_string()),
            ("Ubuntu".to_string(), ProfileExtra::Dir, "~/other".to_string()),
        ]
    );
    assert_eq!(parse_str("profile-dir = nocolon\n", p(), &themes()).1.len(), 1);
    assert!(parse_str("profile-dir = Ubuntu:~\nprofile-dir =\n", p(), &themes()).0.profile_extras.is_empty());
}

#[test]
fn profile_detect_key() {
    assert!(parse_str("", p(), &themes()).0.profile_detect);
    assert!(!parse_str("profile-detect = false\n", p(), &themes()).0.profile_detect);
}

#[test]
fn profile_appearance_keys_round_trip() {
    use wraith_config::ProfileExtra as E;
    let (c, d) = parse_str(
        "profile-font = U:JetBrainsMono NF, Cascadia Mono\nprofile-font-size = U:14\nprofile-padding = U:8,4\nprofile-opacity = U:0.85\nprofile-font-size = U:13\n",
        p(),
        &themes(),
    );
    assert!(d.is_empty(), "{d:?}");
    let u = |k, v: &str| ("U".to_string(), k, v.to_string());
    assert_eq!(c.profile_extras, vec![u(E::Font, "JetBrainsMono NF, Cascadia Mono"), u(E::Padding, "8,4"), u(E::Opacity, "0.85"), u(E::FontSize, "13")]);
}

#[test]
fn profile_appearance_bad_values_are_diagnostics() {
    let (c, d) = parse_str("profile-font-size = U:200\nprofile-opacity = U:1.5\nprofile-padding = U:40\nprofile-font = U: , \n", p(), &themes());
    assert_eq!(d.len(), 4, "{d:?}");
    assert!(c.profile_extras.is_empty());
}

// Quick terminal (quick-terminal spec §2).
use wraith_config::{Dim, QuickPosition, QuickScreen, QuickSize, Trigger, TriggerKey};
use wraith_proto::Mods;

fn load_with_diags(src: &str) -> (wraith_config::Config, Vec<wraith_config::Diagnostic>) {
    parse_str(&format!("{src}\n"), p(), &themes())
}
fn load_str(src: &str) -> wraith_config::Config {
    let (c, d) = load_with_diags(src);
    assert!(d.is_empty(), "{src}: {d:?}");
    c
}

#[test]
fn quick_terminal_defaults() {
    let c = wraith_config::Config::default();
    assert_eq!(c.quick_terminal_hotkey, Some(Trigger { mods: Mods(Mods::SUPER), key: TriggerKey::Named("backquote".into()) }));
    assert_eq!(c.quick_terminal_position, QuickPosition::Top);
    assert_eq!(c.quick_terminal_size, QuickSize { primary: Dim::Percent(40.0), secondary: None });
    assert_eq!(c.quick_terminal_screen, QuickScreen::Main);
    assert!(c.quick_terminal_autohide);
    assert_eq!(c.quick_terminal_animation_duration, 0.2);
}

#[test]
fn quick_terminal_keys_parse() {
    let c = load_str("quick-terminal-position = bottom\nquick-terminal-size = 50%,800px\nquick-terminal-screen = mouse\nquick-terminal-autohide = false\nquick-terminal-animation-duration = 0\n");
    assert_eq!(c.quick_terminal_position, QuickPosition::Bottom);
    assert_eq!(c.quick_terminal_size, QuickSize { primary: Dim::Percent(50.0), secondary: Some(Dim::Px(800)) });
    assert_eq!(c.quick_terminal_screen, QuickScreen::Mouse);
    assert!(!c.quick_terminal_autohide);
    assert_eq!(c.quick_terminal_animation_duration, 0.0);
    assert_eq!(load_str("quick-terminal-size = 300px\n").quick_terminal_size.primary, Dim::Px(300));
    assert_eq!(load_str("quick-terminal-screen = macos-menu-bar\n").quick_terminal_screen, QuickScreen::Main);
}

#[test]
fn quick_terminal_bad_values_are_diagnostics() {
    for (line, want) in [
        ("quick-terminal-position = left", "not supported yet; using top"),
        ("quick-terminal-size = 40", "quick-terminal-size"),
        ("quick-terminal-size = 0%", "quick-terminal-size"),
        ("quick-terminal-animation-duration = 2", "quick-terminal-animation-duration"),
    ] {
        let (c, d) = load_with_diags(line);
        assert!(d.iter().any(|d| d.message.contains(want)), "{line}: {d:?}");
        assert_eq!(c.quick_terminal_position, QuickPosition::Top);
    }
}

#[test]
fn global_keybind_sets_the_hotkey() {
    let c = load_str("keybind = global:ctrl+shift+f12=toggle_quick_terminal\n");
    assert_eq!(c.quick_terminal_hotkey, Some(Trigger { mods: Mods(Mods::CTRL | Mods::SHIFT), key: TriggerKey::Named("f12".into()) }));
    assert_eq!(load_str("keybind = global:super+backquote=unbind\n").quick_terminal_hotkey, None);
    assert_eq!(load_str("keybind = clear\n").quick_terminal_hotkey, None);
    assert_eq!(load_str("quick-terminal = false\nkeybind = global:ctrl+shift+f12=toggle_quick_terminal\n").quick_terminal_hotkey, None, "the switch wins over any line order");
    assert!(load_str("quick-terminal = true\n").quick_terminal_hotkey.is_some());
    assert!(load_str("keybind = clear\nkeybind =\n").quick_terminal_hotkey.is_some(), "an empty keybind restores the defaults");
    let (_, d) = load_with_diags("keybind = global:ctrl+a=new_tab");
    assert!(d.iter().any(|d| d.message.contains("toggle_quick_terminal")), "{d:?}");
    let (_, d) = load_with_diags("keybind = ctrl+a=toggle_quick_terminal");
    assert!(d.iter().any(|d| d.message.contains("global:")), "{d:?}");
}

#[test]
fn unbinding_another_global_key_keeps_the_quick_hotkey() {
    let moved = "keybind = global:ctrl+shift+f12=toggle_quick_terminal\n";
    let c = load_str(&format!("{moved}keybind = global:super+backquote=unbind\n"));
    assert!(c.quick_terminal_hotkey.is_some());
    assert_eq!(c.quick_terminal_hotkey, load_str(moved).quick_terminal_hotkey);
    // Unbinding the hotkey itself still turns it off.
    assert_eq!(load_str(&format!("{moved}keybind = global:ctrl+shift+f12=unbind\n")).quick_terminal_hotkey, None);
}
