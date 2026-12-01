//! Wraith config: Ghostty `key = value` syntax and key names (spec §7).
pub mod edit;
pub mod settings;
pub mod wt;
mod keybind;
mod keys;
mod parse;
mod theme;

use std::path::{Path, PathBuf};

pub use wt::Scheme;
pub use keybind::{Action, Keybind, SplitTarget, Trigger, TriggerKey, all_actions, parse_global, parse_keybind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorStyle {
    Block,
    Bar,
    Underline,
    BlockHollow,
}

/// How an agent that needs the user is announced (spec §5.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AgentNotify {
    pub toast: bool,
    pub flash: bool,
    pub badge: bool,
    pub sound: bool,
    /// `agent-notify-when = always`: also while the window is in front and the pane in view.
    pub when_always: bool,
    /// Quiet hours as (start, end) minutes after midnight; may cross midnight.
    pub quiet: Option<(u32, u32)>,
}

impl Default for AgentNotify {
    fn default() -> AgentNotify {
        AgentNotify { toast: true, flash: true, badge: true, sound: false, when_always: false, quiet: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseOnExit {
    /// Keep every exited pane, showing its exit code.
    Never,
    /// Close a pane whose shell exited 0; keep failures visible.
    Clean,
    /// Close whatever the exit code.
    Always,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RightClick {
    Paste,
    Menu,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub font_family: Vec<String>,
    font_family_set: bool,
    pub font_size: f32,
    pub font_feature: Vec<String>,
    pub theme: Option<String>,
    pub background: Rgb,
    pub foreground: Rgb,
    pub cursor_color: Option<Rgb>,
    pub cursor_text: Option<Rgb>,
    pub selection_background: Option<Rgb>,
    pub selection_foreground: Option<Rgb>,
    pub palette: [Rgb; 256],
    pub background_opacity: f32,
    pub cursor_style: CursorStyle,
    pub cursor_style_blink: bool,
    pub window_padding_x: u16,
    pub window_padding_y: u16,
    /// Bytes, as in Ghostty. See `scrollback_lines` for what the terminal is given.
    pub scrollback_limit: usize,
    pub copy_on_select: bool,
    pub right_click_action: RightClick,
    pub command: Option<String>,
    pub close_on_exit: CloseOnExit,
    /// `agent-detect = name:regex`, extra agent process matchers.
    pub agent_detect: Vec<(String, String)>,
    pub agent_notify: AgentNotify,
    pub keybinds: Vec<Keybind>,
    pub workspaces: Vec<WorkspaceDef>,
    /// `(name, command)` from `profile = name:command`.
    pub profiles: Vec<(String, String)>,
    pub default_profile: Option<String>,
    /// `windows-terminal-profiles`: list Windows Terminal's profiles (wt-profiles spec §3).
    pub windows_terminal_profiles: bool,
    /// `profile-detect`: add the shells found on this machine when WT's profiles are not used.
    pub profile_detect: bool,
    /// `profile-dir`, `profile-theme`, `profile-icon` = `name:value`, one per (name, kind).
    pub profile_extras: Vec<(String, ProfileExtra, String)>,
    pub shell_integration: bool,
    pub sidebar_visible: bool,
    /// Tabs whose agent needs attention pulse slowly (spec §5.4).
    pub agent_tab_pulse: bool,
    /// Cells.
    pub sidebar_width: u16,
    pub unfocused_split_opacity: f32,
    /// Bytes per pane.
    pub image_storage_limit: u64,
    /// `keybind = global:<trigger>=toggle_quick_terminal` (quick-terminal spec §2); `None` turns it off.
    pub quick_terminal_hotkey: Option<Trigger>,
    /// `quick-terminal = false` turns the quick terminal off whatever the hotkey lines say.
    pub quick_terminal: bool,
    pub quick_terminal_position: QuickPosition,
    pub quick_terminal_size: QuickSize,
    pub quick_terminal_screen: QuickScreen,
    pub quick_terminal_autohide: bool,
    /// Seconds; 0 means no slide.
    pub quick_terminal_animation_duration: f32,
}

/// `quick-terminal-position`. Ghostty's `left`, `right` and `center` are not supported yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickPosition {
    Top,
    Bottom,
}

/// `quick-terminal-screen`: the primary monitor, or the one under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickScreen {
    Main,
    Mouse,
}

/// One `quick-terminal-size` value: a percentage of the work area, or pixels at 96 DPI.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dim {
    Percent(f32),
    Px(u32),
}

/// `quick-terminal-size`: the primary axis (height for top and bottom), then optionally the width.
#[derive(Clone, Debug, PartialEq)]
pub struct QuickSize {
    pub primary: Dim,
    pub secondary: Option<Dim>,
}

/// `40%`, `300px` or `50%,800px`.
pub fn quick_size(v: &str) -> Result<QuickSize, String> {
    let bad = || format!("invalid quick-terminal-size `{v}`: use 40% or 300px");
    let dim = |s: &str| -> Option<Dim> {
        let s = s.trim();
        if let Some(n) = s.strip_suffix('%') {
            n.trim().parse::<f32>().ok().filter(|n| *n > 0.0 && *n <= 100.0).map(Dim::Percent)
        } else {
            s.strip_suffix("px")?.trim().parse::<u32>().ok().filter(|n| *n >= 1).map(Dim::Px)
        }
    };
    let parts: Vec<&str> = v.split(',').collect();
    match parts[..] {
        [a] => Ok(QuickSize { primary: dim(a).ok_or_else(bad)?, secondary: None }),
        [a, b] => Ok(QuickSize { primary: dim(a).ok_or_else(bad)?, secondary: Some(dim(b).ok_or_else(bad)?) }),
        _ => Err(bad()),
    }
}

/// Which `profile-*` key a profile extra came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileExtra {
    Dir,
    Theme,
    Icon,
    Font,
    FontSize,
    Padding,
    Opacity,
}

/// A `profile-font` list: comma-separated family names, trimmed, empties dropped; `None` if none are left.
pub fn font_list(v: &str) -> Option<Vec<String>> {
    let l: Vec<String> = v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect();
    (!l.is_empty()).then_some(l)
}

/// A `profile-font-size`: a number from 4 to 72.
pub fn font_size(v: &str) -> Option<f32> {
    v.trim().parse::<f32>().ok().filter(|n| (4.0..=72.0).contains(n))
}

/// A `profile-padding`: `n`, `x,y` or `l,t,r,b` (only the left and top are used), each from 0 to 32.
pub fn padding(v: &str) -> Option<(u16, u16)> {
    let p: Vec<u16> = v.split(',').map(|s| s.trim().parse::<u16>().ok().filter(|n| *n <= 32)).collect::<Option<_>>()?;
    match p[..] {
        [n] => Some((n, n)),
        [x, y] | [x, y, _, _] => Some((x, y)),
        _ => None,
    }
}

/// A `profile-opacity`: a number from 0 to 1.
pub fn opacity(v: &str) -> Option<f32> {
    v.trim().parse::<f32>().ok().filter(|n| (0.0..=1.0).contains(n))
}

/// `workspace = name:dir[:layout]`
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceDef {
    pub name: String,
    pub dir: Option<String>,
    /// `single`, `cols`, `rows` or `grid`.
    pub layout: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            font_family: vec!["Cascadia Mono".into()],
            font_family_set: false,
            font_size: 12.0,
            font_feature: Vec::new(),
            theme: None,
            background: Rgb(0x28, 0x2c, 0x34),
            foreground: Rgb(0xff, 0xff, 0xff),
            cursor_color: None,
            cursor_text: None,
            selection_background: None,
            selection_foreground: None,
            palette: xterm_palette(),
            background_opacity: 1.0,
            cursor_style: CursorStyle::Block,
            cursor_style_blink: true,
            window_padding_x: 2,
            window_padding_y: 2,
            scrollback_limit: 10_000_000,
            copy_on_select: false,
            right_click_action: RightClick::Paste,
            command: None,
            close_on_exit: CloseOnExit::Clean,
            agent_detect: Vec::new(),
            agent_notify: AgentNotify::default(),
            keybinds: keybind::defaults(),
            workspaces: Vec::new(),
            profiles: Vec::new(),
            default_profile: None,
            windows_terminal_profiles: true,
            profile_detect: true,
            profile_extras: Vec::new(),
            shell_integration: true,
            sidebar_visible: true,
            agent_tab_pulse: false,
            sidebar_width: 24,
            unfocused_split_opacity: 0.85,
            image_storage_limit: 320 * 1024 * 1024,
            quick_terminal_hotkey: Some(keybind::parse_global("super+backquote=toggle_quick_terminal").expect("default hotkey").0),
            quick_terminal: true,
            quick_terminal_position: QuickPosition::Top,
            quick_terminal_size: QuickSize { primary: Dim::Percent(40.0), secondary: None },
            quick_terminal_screen: QuickScreen::Main,
            quick_terminal_autohide: true,
            quick_terminal_animation_duration: 0.2,
        }
    }
}

/// Upper bound for `scrollback-limit`.
pub const MAX_SCROLLBACK_BYTES: usize = 1 << 30;

/// Rough memory per scrollback cell, used to turn Ghostty's byte limit into libghostty-vt's line limit.
const BYTES_PER_CELL: usize = 12;

impl Config {
    /// Scrollback lines for a terminal `cols` wide (libghostty-vt counts lines; the Ghostty key counts bytes).
    pub fn scrollback_lines(&self, cols: u16) -> usize {
        self.scrollback_limit / (usize::from(cols.max(1)) * BYTES_PER_CELL)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Diagnostic {
    pub file: PathBuf,
    pub line: usize,
    pub message: String,
}

/// `%APPDATA%\wraith\config`.
pub fn default_path() -> PathBuf {
    let base = std::env::var_os("APPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from);
    base.join("wraith").join("config")
}

/// Load `path` (a missing file means defaults, no diagnostics), following `config-file` includes.
/// An unreadable file gives defaults plus a diagnostic.
pub fn load(path: &Path, themes_dir: &Path) -> (Config, Vec<Diagnostic>) {
    load_checked(path, themes_dir).unwrap_or_else(|d| (Config::default(), vec![d]))
}

/// Like `load`, but an existing file that cannot be read is an `Err`, so a hot reload can keep the
/// running config instead of silently falling back to defaults.
pub fn load_checked(path: &Path, themes_dir: &Path) -> Result<(Config, Vec<Diagnostic>), Diagnostic> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Config::default(), Vec::new())),
        Err(e) => return Err(Diagnostic { file: path.into(), line: 0, message: format!("cannot read config: {e}") }),
    };
    let (src, warning) = decode(&bytes);
    let (c, mut d) = parse_str(&src, path, themes_dir);
    if let Some((line, message)) = warning {
        d.insert(0, Diagnostic { file: path.into(), line, message });
    }
    Ok((c, d))
}

/// UTF-8, or UTF-16 with a BOM (Notepad's "Unicode"). Invalid UTF-8 is decoded lossily with a warning.
fn decode(bytes: &[u8]) -> (String, Option<(usize, String)>) {
    let utf16 = |be: bool| {
        let units = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| if be { u16::from_be_bytes(c) } else { u16::from_le_bytes(c) });
        char::decode_utf16(units).map(|r| r.unwrap_or('\u{fffd}')).collect()
    };
    match bytes {
        [0xFF, 0xFE, ..] => (utf16(false), None),
        [0xFE, 0xFF, ..] => (utf16(true), None),
        _ => match std::str::from_utf8(bytes) {
            Ok(s) => (s.to_string(), None),
            Err(e) => {
                let line = bytes[..e.valid_up_to()].iter().filter(|&&b| b == b'\n').count() + 1;
                let msg = "file is not valid UTF-8 (save it as UTF-8); invalid bytes replaced".to_string();
                (String::from_utf8_lossy(bytes).into_owned(), Some((line, msg)))
            }
        },
    }
}

/// Parse `src` as if read from `file`. Bad lines keep their defaults and produce a diagnostic.
pub fn parse_str(src: &str, file: &Path, themes_dir: &Path) -> (Config, Vec<Diagnostic>) {
    let mut entries = Vec::new();
    let mut diags = Vec::new();
    let mut stack = vec![canon(file)];
    collect(src, file, &mut stack, &mut entries, &mut diags);

    let mut c = Config::default();
    // Theme first, so explicit color keys win regardless of line order.
    if let Some(e) = entries.iter().rev().find(|e| e.key == "theme")
        && !e.value.is_empty()
    {
        match theme::apply(&mut c, themes_dir, &e.value) {
            Ok(()) => c.theme = Some(e.value.clone()),
            Err(message) => diags.push(Diagnostic { file: e.file.clone(), line: e.line, message }),
        }
    }
    for e in entries.iter().filter(|e| e.key != "theme") {
        if let Err(message) = keys::apply(&mut c, &e.key, &e.value) {
            diags.push(Diagnostic { file: e.file.clone(), line: e.line, message });
        }
    }
    // After every line, so `quick-terminal = false` wins over a later `keybind = global:...`.
    if !c.quick_terminal {
        c.quick_terminal_hotkey = None;
    }
    (c, diags)
}

pub(crate) struct Entry {
    pub(crate) file: PathBuf,
    pub(crate) line: usize,
    pub(crate) key: String,
    value: String,
}

const MAX_INCLUDE_DEPTH: usize = 8;

pub(crate) fn collect(src: &str, file: &Path, stack: &mut Vec<PathBuf>, out: &mut Vec<Entry>, diags: &mut Vec<Diagnostic>) {
    for line in parse::lines(src) {
        let line = match line {
            Ok(l) => l,
            Err((no, message)) => {
                diags.push(Diagnostic { file: file.into(), line: no, message });
                continue;
            }
        };
        if line.key != "config-file" {
            out.push(Entry { file: file.into(), line: line.no, key: line.key.into(), value: line.value.into() });
            continue;
        }
        let (optional, rel) = match line.value.strip_prefix('?') {
            Some(r) => (true, r),
            None => (false, line.value),
        };
        let inc = file.parent().unwrap_or(Path::new(".")).join(rel);
        let mut report = |message: String| diags.push(Diagnostic { file: file.into(), line: line.no, message });
        if stack.contains(&canon(&inc)) {
            report(format!("config-file cycle: {}", inc.display()));
        } else if stack.len() > MAX_INCLUDE_DEPTH {
            report("config-file nesting too deep".into());
        } else {
            match std::fs::read_to_string(&inc) {
                Ok(s) => {
                    stack.push(canon(&inc));
                    collect(&s, &inc, stack, out, diags);
                    stack.pop();
                }
                Err(_) if optional => {}
                Err(e) => report(format!("config-file {}: {e}", inc.display())),
            }
        }
    }
}

pub(crate) fn canon(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// xterm's default 256-color palette.
fn xterm_palette() -> [Rgb; 256] {
    const BASE: [Rgb; 16] = [
        Rgb(0x00, 0x00, 0x00),
        Rgb(0xcd, 0x00, 0x00),
        Rgb(0x00, 0xcd, 0x00),
        Rgb(0xcd, 0xcd, 0x00),
        Rgb(0x00, 0x00, 0xee),
        Rgb(0xcd, 0x00, 0xcd),
        Rgb(0x00, 0xcd, 0xcd),
        Rgb(0xe5, 0xe5, 0xe5),
        Rgb(0x7f, 0x7f, 0x7f),
        Rgb(0xff, 0x00, 0x00),
        Rgb(0x00, 0xff, 0x00),
        Rgb(0xff, 0xff, 0x00),
        Rgb(0x5c, 0x5c, 0xff),
        Rgb(0xff, 0x00, 0xff),
        Rgb(0x00, 0xff, 0xff),
        Rgb(0xff, 0xff, 0xff),
    ];
    let mut p = [Rgb(0, 0, 0); 256];
    p[..16].copy_from_slice(&BASE);
    let lvl = |v: usize| if v == 0 { 0 } else { (55 + v * 40) as u8 };
    for i in 0..216 {
        p[16 + i] = Rgb(lvl(i / 36), lvl(i / 6 % 6), lvl(i % 6));
    }
    for i in 0..24 {
        let v = (8 + i * 10) as u8;
        p[232 + i] = Rgb(v, v, v);
    }
    p
}
