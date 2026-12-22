//! The window view: snapshot mirror, pane rectangles, subscriptions and actions → protocol messages.
//! No window or GPU involved.
use std::path::PathBuf;
use std::time::Duration;

use wraith_client::chrome::Hit;
use wraith_client::view::{Geometry, SpawnCtx, Ui, WindowView};
use wraith_config::{Action, Config, SplitTarget};
use wraith_proto::model::*;
use wraith_proto::pane::PaneCmd;
use wraith_proto::wire::{ClientMsg, PaneId};
use wraith_proto::{KeyAction, KeyCode, KeyEvent, Mods};
use wraith_server::profile::{Profile, ShellKind};

fn geom() -> Geometry {
    Geometry { client: (1000, 600), cell: (8, 16), pad: (2, 2), bar_h: 26, sidebar_cols: None, caption_w: 0 }
}

fn ctx() -> SpawnCtx {
    SpawnCtx {
        config: Config::default(),
        profiles: vec![
            Profile { name: "pwsh".into(), kind: ShellKind::Pwsh, command: "pwsh.exe".into(), ..Profile::default() },
            Profile { name: "cmd".into(), kind: ShellKind::Cmd, command: "cmd.exe".into(), ..Profile::default() },
        ],
        schemes: Default::default(),
        scripts: PathBuf::from(r"C:\s"),
        env: vec![],
    }
}

fn split(axis: Axis, a: PaneNode, b: PaneNode) -> PaneNode {
    PaneNode::Split { axis, ratio: 0.5, a: Box::new(a), b: Box::new(b) }
}

fn leaf(id: PaneId) -> PaneNode {
    PaneNode::Leaf(id)
}

fn meta(id: PaneId, cwd: Option<&str>, profile: &str, exit: Option<u32>) -> PaneMeta {
    PaneMeta { id, title: format!("t{id}"), cwd: cwd.map(Into::into), exit, profile: profile.into(), cmdline: "x".into(), agent: None }
}

fn tab(id: TabId, root: PaneNode, focused: PaneId) -> Tab {
    Tab { id, workspace: 1, title_override: None, root, focused, zoomed: None }
}

/// Workspace 1 with tab 10 = [1|2] (focus 2, pane 2 in C:\work under cmd) and tab 11 = [3].
fn snap(active: TabId) -> ModelSnapshot {
    ModelSnapshot {
        rev: 1,
        workspaces: vec![Workspace {
            id: 1,
            name: "w".into(),
            root_dir: None,
            color: 0,
            tabs: vec![10, 11],
            active_tab: Some(active),
            profile: "pwsh".into(),
            attached: true,
            last_used: 1,
            quick: false,
        }],
        tabs: vec![tab(10, split(Axis::Horizontal, leaf(1), leaf(2)), 2), tab(11, leaf(3), 3)],
        panes: vec![meta(1, None, "pwsh", None), meta(2, Some(r"C:\work"), "cmd", None), meta(3, None, "pwsh", None)],
    }
}

fn view() -> WindowView {
    let mut v = WindowView::new(geom(), Duration::from_millis(500));
    v.set_workspace(1);
    v
}

fn cmd(pane: PaneId, c: PaneCmd) -> ClientMsg {
    ClientMsg::Cmd { pane, cmd: c }
}

fn resizes(msgs: &[ClientMsg]) -> Vec<(PaneId, u16, u16)> {
    msgs.iter()
        .filter_map(|m| match m {
            ClientMsg::Cmd { pane, cmd: PaneCmd::Resize { cols, rows, .. } } => Some((*pane, *cols, *rows)),
            _ => None,
        })
        .collect()
}

fn subscribes(msgs: &[ClientMsg]) -> Vec<Vec<PaneId>> {
    msgs.iter().filter_map(|m| if let ClientMsg::Subscribe { panes } = m { Some(panes.clone()) } else { None }).collect()
}

#[test]
fn snapshot_creates_views_and_subscribes_only_visible_tab() {
    let mut v = view();
    let msgs = v.on_snapshot(snap(10), &ctx());
    assert_eq!(subscribes(&msgs), vec![vec![1, 2]]);
    // 1000x574 content, one 1 px divider: panes 500 and 499 px wide, minus 2 px padding a side.
    assert_eq!(resizes(&msgs), vec![(1, 62, 35), (2, 61, 35)]);
    let colors: Vec<PaneId> = msgs
        .iter()
        .filter_map(|m| match m {
            ClientMsg::Cmd { pane, cmd: PaneCmd::SetColors { .. } } => Some(*pane),
            _ => None,
        })
        .collect();
    assert_eq!(colors, vec![1, 2]);
    assert!(matches!(msgs.last(), Some(ClientMsg::Subscribe { .. })), "subscribe last, so the first frame has the right size and colors");
    let ids: Vec<PaneId> = v.visible().iter().map(|(p, _)| *p).collect();
    assert_eq!(ids, vec![1, 2]);
}

#[test]
fn tab_switch_subscribes_new_and_leaves_old_size_untouched() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    let msgs = v.on_snapshot(snap(11), &ctx());
    assert_eq!(subscribes(&msgs), vec![vec![3]]);
    assert_eq!(resizes(&msgs), vec![(3, 124, 35)], "only the newly visible pane is sized (full width: 1000/8 - 1)");
    let back = v.on_snapshot(snap(10), &ctx());
    assert_eq!(subscribes(&back), vec![vec![1, 2]]);
    assert!(resizes(&back).is_empty(), "hidden panes kept their size");
    assert!(!back.iter().any(|m| matches!(m, ClientMsg::Cmd { cmd: PaneCmd::SetColors { .. }, .. })), "colors are sent once");
}

#[test]
fn relayout_sends_resize_only_on_cell_change() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    let mut g = geom();
    g.client.1 += 5; // not enough for another row
    assert!(resizes(&v.set_geometry(g)).is_empty());
    g.client.0 += 16;
    assert_eq!(resizes(&v.set_geometry(g)), vec![(1, 63, 35), (2, 62, 35)]);
    let mut tiny = geom();
    tiny.client = (0, 0);
    assert!(v.set_geometry(tiny).is_empty(), "a minimized window must not resize shells");
}

#[test]
fn zoomed_tab_shows_only_the_zoomed_pane() {
    let mut v = view();
    let mut s = snap(10);
    s.tabs[0].zoomed = Some(1);
    let msgs = v.on_snapshot(s, &ctx());
    assert_eq!(subscribes(&msgs), vec![vec![1]]);
    assert_eq!(v.visible(), vec![(1, Rect { x: 0, y: 26, w: 1000, h: 574 })]);
    assert!(v.dividers().is_empty());
}

#[test]
fn new_workspace_snapshot_without_tabs_requests_new_tab() {
    let mut v = view();
    let mut s = snap(10);
    s.workspaces[0].tabs.clear();
    s.workspaces[0].active_tab = None;
    s.tabs.clear();
    s.panes.clear();
    let msgs = v.on_snapshot(s.clone(), &ctx());
    let ClientMsg::Model(ModelCmd::NewTab { workspace, profile, spawn }) = &msgs[0] else { panic!("{msgs:?}") };
    assert_eq!((*workspace, profile.as_str()), (1, "pwsh"));
    assert!(spawn.cmdline.starts_with("pwsh.exe -NoExit"), "shell integration is on by default: {}", spawn.cmdline);
    assert!(v.on_snapshot(s, &ctx()).is_empty(), "asked once, not on every snapshot");
}

#[test]
fn new_tab_starts_in_root_dir_else_focused_cwd() {
    let mut v = view();
    let mut s = snap(10);
    v.on_snapshot(s.clone(), &ctx());
    let out = v.action(Action::NewTab, &ctx());
    let ClientMsg::Model(ModelCmd::NewTab { spawn, .. }) = &out.msgs[0] else { panic!("{out:?}") };
    assert_eq!(spawn.cwd.as_deref(), Some(r"C:\work"), "the focused pane's directory");
    s.workspaces[0].root_dir = Some(r"C:\proj".into());
    v.on_snapshot(s, &ctx());
    let out = v.action(Action::NewTab, &ctx());
    let ClientMsg::Model(ModelCmd::NewTab { spawn, .. }) = &out.msgs[0] else { panic!("{out:?}") };
    assert_eq!(spawn.cwd.as_deref(), Some(r"C:\proj"), "the workspace root wins");
}

#[test]
fn new_split_action_uses_focused_pane_cwd_and_profile() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    for (dir, axis, first) in [(Dir::Right, Axis::Horizontal, false), (Dir::Left, Axis::Horizontal, true), (Dir::Down, Axis::Vertical, false), (Dir::Up, Axis::Vertical, true)] {
        let out = v.action(Action::NewSplit(dir), &ctx());
        let [ClientMsg::Model(ModelCmd::Split { pane, axis: a, new_first, profile, spawn })] = out.msgs.as_slice() else { panic!("{out:?}") };
        assert_eq!((*pane, *a, *new_first, profile.as_str()), (2, axis, first, "cmd"));
        assert_eq!((spawn.cmdline.as_str(), spawn.cwd.as_deref()), ("cmd.exe", Some(r"C:\work")));
    }
}

#[test]
fn goto_split_uses_geometry() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    // Focus is on pane 2 (right): left reaches pane 1, right is the edge.
    assert_eq!(v.action(Action::GotoSplit(SplitTarget::Dir(Dir::Left)), &ctx()).msgs, vec![ClientMsg::Model(ModelCmd::FocusPane(1))]);
    assert!(v.action(Action::GotoSplit(SplitTarget::Dir(Dir::Right)), &ctx()).msgs.is_empty());
    assert_eq!(v.action(Action::GotoSplit(SplitTarget::Next), &ctx()).msgs, vec![ClientMsg::Model(ModelCmd::FocusPane(1))], "next wraps");
    assert_eq!(v.action(Action::GotoSplit(SplitTarget::Previous), &ctx()).msgs, vec![ClientMsg::Model(ModelCmd::FocusPane(1))]);
}

#[test]
fn tab_navigation_actions() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    assert_eq!(v.action(Action::GotoTab(2), &ctx()).msgs, vec![ClientMsg::Model(ModelCmd::SelectTab(11))]);
    assert!(v.action(Action::GotoTab(5), &ctx()).msgs.is_empty(), "out of range is a no-op");
    assert_eq!(v.action(Action::NextTab, &ctx()).msgs, vec![ClientMsg::Model(ModelCmd::SelectTab(11))]);
    assert_eq!(v.action(Action::PreviousTab, &ctx()).msgs, vec![ClientMsg::Model(ModelCmd::SelectTab(11))], "previous wraps");
    assert_eq!(v.action(Action::CloseTab, &ctx()).msgs, vec![ClientMsg::Model(ModelCmd::CloseTab(10))]);
}

#[test]
fn close_surface_on_running_shell_asks_confirm() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    let out = v.action(Action::CloseSurface, &ctx());
    assert!(out.msgs.is_empty());
    assert_eq!(out.confirm_close, Some(2));
    assert_eq!(v.close_pane(2), vec![ClientMsg::Model(ModelCmd::ClosePane(2))]);
    let mut s = snap(10);
    s.panes[1].exit = Some(0);
    v.on_snapshot(s, &ctx());
    let out = v.action(Action::CloseSurface, &ctx());
    assert_eq!((out.msgs, out.confirm_close), (vec![ClientMsg::Model(ModelCmd::ClosePane(2))], None), "an exited shell closes without asking");
}

#[test]
fn exited_pane_restarts_on_enter() {
    let mut v = view();
    let mut s = snap(10);
    s.panes[1].exit = Some(3);
    v.on_snapshot(s, &ctx());
    let key = |code, action| KeyEvent { code, mods: Mods(0), text: None, action, composing: false, unshifted: None };
    assert_eq!(v.pane_exit(2), Some(3));
    assert_eq!(v.restart_key(&key(KeyCode::Enter, KeyAction::Press)), Some(cmd(2, PaneCmd::Restart)));
    assert_eq!(v.restart_key(&key(KeyCode::Enter, KeyAction::Release)), None);
    assert_eq!(v.restart_key(&key(KeyCode::KeyA, KeyAction::Press)), None);
    let mut running = view();
    running.on_snapshot(snap(10), &ctx());
    assert_eq!(running.restart_key(&key(KeyCode::Enter, KeyAction::Press)), None);
}

#[test]
fn unfocused_panes_get_dim_only_when_split() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    v.set_dim_opacity(0.85);
    assert_eq!(v.dim_alpha(2), 0.0);
    assert!((v.dim_alpha(1) - 0.15).abs() < 1e-6);
    v.on_snapshot(snap(11), &ctx());
    assert_eq!(v.dim_alpha(3), 0.0, "a lone pane is never dimmed");
}

#[test]
fn keys_route_to_focused_pane_only() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    assert_eq!(v.input(PaneCmd::Text("a".into())), Some(cmd(2, PaneCmd::Text("a".into()))));
    v.action(Action::GotoSplit(SplitTarget::Dir(Dir::Left)), &ctx());
    let mut s = snap(10);
    s.tabs[0].focused = 1;
    v.on_snapshot(s, &ctx());
    assert_eq!(v.input(PaneCmd::Text("b".into())), Some(cmd(1, PaneCmd::Text("b".into()))));
    assert_eq!(view().input(PaneCmd::Text("c".into())), None, "no pane, no input");
}

#[test]
fn clicking_and_dragging() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    assert_eq!(v.hit(100, 300), Hit::Pane(1));
    assert_eq!(v.hit(700, 300), Hit::Pane(2));
    assert_eq!(v.pane_click(1), vec![ClientMsg::Model(ModelCmd::FocusPane(1))]);
    assert!(v.pane_click(2).is_empty(), "already focused");
    let Hit::Divider(i) = v.hit(500, 300) else { panic!("{:?}", v.hit(500, 300)) };
    v.start_divider_drag(i);
    let msgs = v.drag_divider(250, 300);
    assert!(matches!(&msgs[0], ClientMsg::Model(ModelCmd::SetRatio { tab: 10, path, ratio }) if path.is_empty() && (*ratio - 0.25).abs() < 0.01), "{msgs:?}");
    assert!(!resizes(&msgs).is_empty(), "the panes are resized as the divider moves");
    let rects = v.visible();
    assert!(rects[0].1.w < 300 && rects[1].1.w > 600, "{rects:?}");
}

#[test]
fn clean_exit_closes_the_pane_failed_exit_stays() {
    use wraith_client::view::ExitOut;
    use wraith_config::CloseOnExit;
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    let close = |p| ExitOut::ClosePane(vec![ClientMsg::Model(ModelCmd::ClosePane(p))]);
    assert_eq!(v.on_exit(1, 0, CloseOnExit::Clean), close(1));
    assert_eq!(v.on_exit(1, 1, CloseOnExit::Clean), ExitOut::Keep, "a failure stays visible");
    assert_eq!(v.on_exit(1, 1, CloseOnExit::Always), close(1));
    assert_eq!(v.on_exit(1, 0, CloseOnExit::Never), ExitOut::Keep);
}

#[test]
fn clean_exit_of_the_windows_last_pane_closes_the_window() {
    use wraith_client::view::ExitOut;
    use wraith_config::CloseOnExit;
    let mut v = view();
    let mut s = snap(11);
    s.workspaces[0].tabs = vec![11];
    s.tabs.retain(|t| t.id == 11);
    v.on_snapshot(s, &ctx());
    assert_eq!(v.on_exit(3, 0, CloseOnExit::Clean), ExitOut::CloseWindow(vec![ClientMsg::Model(ModelCmd::ClosePane(3))]));
}

#[test]
fn a_free_workspace_has_no_window_and_is_not_ours_or_the_quick_one() {
    let mut v = view(); // shows workspace 1
    let mut s = three_workspaces(); // 1 (ours), web (2), infra (3), both detached
    v.on_snapshot(s.clone(), &ctx());
    assert!(v.has_free_workspace());
    s.workspaces[1].attached = true;
    s.workspaces[2].quick = true;
    v.on_snapshot(s, &ctx());
    assert!(!v.has_free_workspace(), "web has a window, infra is the quick workspace");
}

#[test]
fn dragging_a_tab_over_another_reorders_once() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    let (tabs, _) = v.tab_layout();
    let over_second = tabs[1].1.x + tabs[1].1.w / 2;
    let y = tabs[0].1.y + 3;
    v.start_tab_drag(10);
    assert!(v.drag_tab(tabs[0].1.x + 3, y).is_empty(), "still over its own slot");
    assert_eq!(v.drag_tab(over_second, y), vec![ClientMsg::Model(ModelCmd::MoveTab { tab: 10, to: 1, index: Some(1) })]);
    assert!(v.drag_tab(over_second + 2, y).is_empty(), "the move is shown at once, so it is not sent again");
    assert_eq!(v.tab_layout().0.iter().map(|(t, _)| *t).collect::<Vec<_>>(), vec![11, 10]);
    assert!(v.drop_tab().is_empty(), "a reorder is already sent; release adds nothing");
    assert!(v.drag_tab(0, y).is_empty(), "no drag after release");
}

#[test]
fn tabs_leave_room_for_caption_buttons() {
    // The reserve comes with the geometry the window is created with, not a later resize.
    let mut v = WindowView::new(Geometry { caption_w: 138, ..geom() }, Duration::from_millis(500));
    v.set_workspace(1);
    v.on_snapshot(snap(10), &ctx());
    let (tabs, plus) = v.tab_layout();
    assert!(plus.x + plus.w <= 1000 - 138, "{plus:?}");
    assert!(tabs.iter().all(|(_, r)| r.x + r.w <= 1000 - 138));
    assert_ne!(v.hit(1000 - 10, 5), Hit::NewTab, "the caption area is not a tab target");
}

#[test]
fn palette_and_window_actions_are_ui_requests() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    assert_eq!(v.action(Action::CommandPalette, &ctx()).ui, Some(Ui::Palette));
    assert_eq!(v.action(Action::WorkspacePicker, &ctx()).ui, Some(Ui::Picker));
    assert_eq!(v.action(Action::NewWindow, &ctx()).ui, Some(Ui::NewWindow));
}

// ---- Task 9: sidebar and workspace switching ----

use std::time::Instant;
use wraith_config::WorkspaceDef;

fn ws(id: WorkspaceId, name: &str, attached: bool) -> Workspace {
    Workspace { id, name: name.into(), root_dir: None, color: 0x3366cc, tabs: vec![], active_tab: None, profile: "pwsh".into(), attached, last_used: id, quick: false }
}

/// `snap(10)` plus workspaces 2 and 3 (both empty, detached).
fn three_workspaces() -> ModelSnapshot {
    let mut s = snap(10);
    s.workspaces.push(ws(2, "web", false));
    s.workspaces.push(ws(3, "infra", false));
    s
}

fn with_sidebar() -> WindowView {
    let mut v = view();
    v.set_sidebar(true, 24);
    v
}

#[test]
fn toggle_sidebar_changes_regions() {
    let mut v = with_sidebar();
    v.on_snapshot(three_workspaces(), &ctx());
    assert_eq!(v.regions().sidebar, Some(Rect { x: 0, y: 0, w: 192, h: 600 }));
    assert_eq!(v.regions().content.x, 192);
    let docked_cols = v.visible()[0].1.w;
    let out = v.action(Action::ToggleSidebar, &ctx());
    assert_eq!(v.regions().sidebar, None);
    assert_eq!(v.regions().content.x, 0);
    assert!(v.visible()[0].1.w > docked_cols);
    assert!(!resizes(&out.msgs).is_empty(), "panes grow into the freed space");
    v.action(Action::ToggleSidebar, &ctx());
    assert!(v.regions().sidebar.is_some());
}

#[test]
fn hover_strip_reveals_after_grace_and_hides_after_300ms() {
    let mut v = with_sidebar();
    v.on_snapshot(three_workspaces(), &ctx());
    v.action(Action::ToggleSidebar, &ctx());
    let t0 = Instant::now();
    assert!(v.floating_sidebar().is_none());
    v.pointer_moved(3, 100, t0);
    assert_eq!(v.floating_sidebar(), Some(Rect { x: 0, y: 0, w: 192, h: 600 }));
    assert_eq!(v.regions().content.x, 0, "revealing floats over the panes, it does not resize them");
    v.pointer_moved(100, 100, t0 + Duration::from_millis(100));
    assert!(v.floating_sidebar().is_some(), "inside the sidebar it stays");
    v.pointer_moved(600, 100, t0 + Duration::from_millis(200));
    assert!(!v.tick(t0 + Duration::from_millis(300)), "300 ms grace not over yet");
    assert!(v.floating_sidebar().is_some());
    assert!(v.next_deadline().is_some());
    assert!(v.tick(t0 + Duration::from_millis(520)));
    assert!(v.floating_sidebar().is_none());
    v.pointer_moved(3, 100, t0 + Duration::from_secs(1));
    v.pointer_left(t0 + Duration::from_secs(1));
    assert!(v.tick(t0 + Duration::from_millis(1400)), "leaving the window starts the grace too");
    assert!(v.floating_sidebar().is_none());
}

#[test]
fn clicking_workspace_sends_attach_window() {
    let mut v = with_sidebar();
    v.on_snapshot(three_workspaces(), &ctx());
    let (rows, _) = v.workspace_rects();
    assert_eq!(rows.iter().map(|(id, _)| *id).collect::<Vec<_>>(), vec![1, 2, 3]);
    let r2 = rows[1].1;
    assert_eq!(v.hit(r2.x + 5, r2.y + 5), Hit::Workspace(2));
    assert_eq!(v.workspace_click(2), vec![ClientMsg::AttachWindow { workspace: Some(2) }]);
    assert!(v.workspace_click(1).is_empty(), "already showing it");
}

#[test]
fn next_previous_workspace_wrap() {
    let mut v = view();
    v.on_snapshot(three_workspaces(), &ctx());
    let attach = |id| vec![ClientMsg::AttachWindow { workspace: Some(id) }];
    assert_eq!(v.action(Action::NextWorkspace, &ctx()).msgs, attach(2));
    assert_eq!(v.action(Action::PreviousWorkspace, &ctx()).msgs, attach(3));
}

#[test]
fn workspace_taken_attaches_another_without_closing_window() {
    let mut v = view();
    v.on_snapshot(three_workspaces(), &ctx());
    assert!(v.on_workspace_taken(9).is_empty(), "not our workspace");
    assert_eq!(v.workspace(), Some(1));
    assert_eq!(v.on_workspace_taken(1), vec![ClientMsg::AttachWindow { workspace: None }]);
    assert_eq!(v.workspace(), None);
    assert!(v.visible().is_empty(), "nothing is drawn for a workspace we no longer hold");
}

#[test]
fn new_workspace_is_attached_when_it_appears() {
    let mut v = view();
    v.on_snapshot(three_workspaces(), &ctx());
    let out = v.action(Action::NewWorkspace, &ctx());
    let [ClientMsg::Model(ModelCmd::NewWorkspace { name, root_dir, profile, layout, .. })] = out.msgs.as_slice() else { panic!("{out:?}") };
    assert_eq!((name.as_deref(), root_dir.as_deref(), profile.as_str(), layout.as_str()), (None, None, "pwsh", "single"));
    let mut s = three_workspaces();
    s.workspaces.push(ws(4, "Workspace 4", false));
    let msgs = v.on_snapshot(s.clone(), &ctx());
    assert!(msgs.contains(&ClientMsg::AttachWindow { workspace: Some(4) }), "{msgs:?}");
    s.workspaces.push(ws(5, "someone else's", false));
    assert!(!v.on_snapshot(s, &ctx()).iter().any(|m| matches!(m, ClientMsg::AttachWindow { .. })), "only the workspace we asked for");
}

#[test]
fn configured_workspaces_missing_from_snapshot_are_created_once() {
    let mut c = ctx();
    c.config.workspaces = vec![
        WorkspaceDef { name: "api".into(), dir: Some("C:/src".into()), layout: "cols".into() },
        WorkspaceDef { name: "web".into(), dir: None, layout: "single".into() },
    ];
    let mut v = view();
    let msgs = v.on_snapshot(three_workspaces(), &c); // "web" exists already
    let made: Vec<_> = msgs
        .iter()
        .filter_map(|m| match m {
            ClientMsg::Model(ModelCmd::NewWorkspace { name, root_dir, layout, spawn, .. }) => Some((name.clone(), root_dir.clone(), layout.clone(), spawn.cwd.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(made, vec![(Some("api".to_string()), Some("C:/src".to_string()), "cols".to_string(), Some("C:/src".to_string()))]);
    let again = v.on_snapshot(three_workspaces(), &c);
    assert!(!again.iter().any(|m| matches!(m, ClientMsg::Model(ModelCmd::NewWorkspace { .. }))), "created once per window");
}

#[test]
fn close_workspace_asks_when_shells_run() {
    let mut v = view();
    v.on_snapshot(three_workspaces(), &ctx());
    let out = v.action(Action::CloseWorkspace, &ctx());
    assert!(out.msgs.is_empty());
    assert_eq!(out.confirm_close_workspace, Some(1));
    assert_eq!(v.close_workspace(1), vec![ClientMsg::Model(ModelCmd::CloseWorkspace(1))]);
}

#[test]
fn sidebar_rows_list_workspaces() {
    let mut v = with_sidebar();
    v.on_snapshot(three_workspaces(), &ctx());
    let rows = v.sidebar_rows();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|r| !r.attention), "no agents, no dots");
    assert!(rows[0].current && !rows[1].current);
    assert_eq!(rows[1].name, "web");
}

// ---- Move tab by drag (into the sidebar) ----

use wraith_client::view::TabDrop;

fn mv(tab: TabId, to: WorkspaceId, index: Option<usize>) -> Vec<ClientMsg> {
    vec![ClientMsg::Model(ModelCmd::MoveTab { tab, to, index })]
}

fn mid(r: Rect) -> (i32, i32) {
    (r.x + r.w / 2, r.y + r.h / 2)
}

fn row(v: &WindowView, id: WorkspaceId) -> (i32, i32) {
    mid(v.workspace_rects().0.into_iter().find(|(w, _)| *w == id).unwrap().1)
}

fn tab_row(v: &WindowView, id: TabId) -> (i32, i32) {
    mid(v.sidebar_tab_rects().into_iter().find(|(t, _)| *t == id).unwrap().1)
}

/// `three_workspaces` with tab 12 = [4] in workspace 2.
fn with_tab_in_web() -> ModelSnapshot {
    let mut s = three_workspaces();
    s.workspaces[1].tabs = vec![12];
    s.workspaces[1].active_tab = Some(12);
    s.tabs.push(Tab { workspace: 2, ..tab(12, leaf(4), 4) });
    s.panes.push(meta(4, None, "pwsh", None));
    s
}

#[test]
fn dragging_a_tab_onto_a_workspace_row_moves_it_there() {
    let mut v = with_sidebar();
    v.on_snapshot(three_workspaces(), &ctx());
    let (tabs, _) = v.tab_layout();
    let bar_y = tabs[0].1.y + 3;
    v.start_tab_drag(10);
    assert_eq!(v.drag_tab(tabs[1].1.x + tabs[1].1.w / 2, bar_y), mv(10, 1, Some(1)), "over the bar it reorders");
    let (x, y) = row(&v, 2);
    assert_eq!(v.drag_tab(x, y), mv(10, 1, Some(0)), "over the sidebar the reorder is undone");
    assert_eq!(v.tab_drop(), Some((TabDrop::Workspace(2), true)));
    assert_eq!(v.drop_tab(), mv(10, 2, None), "a workspace row takes it at the end");
    assert!(!v.dragging_tab());
}

#[test]
fn dropping_on_a_sidebar_tab_row_inserts_before_that_tab() {
    let mut v = with_sidebar();
    v.on_snapshot(with_tab_in_web(), &ctx());
    v.start_tab_drag(10);
    let (x, y) = tab_row(&v, 12);
    assert!(v.drag_tab(x, y).is_empty());
    assert_eq!(v.tab_drop(), Some((TabDrop::Before(12), true)));
    assert_eq!(v.drop_tab(), mv(10, 2, Some(0)));
}

#[test]
fn a_sidebar_tab_of_this_workspace_can_be_dragged_and_reordered() {
    let mut v = with_sidebar();
    v.on_snapshot(with_tab_in_web(), &ctx());
    v.start_sidebar_tab_drag(12);
    assert!(!v.dragging_tab(), "another workspace's tab is not this window's to move");
    v.start_sidebar_tab_drag(11);
    let (x, y) = tab_row(&v, 10);
    v.drag_tab(x, y);
    assert_eq!(v.drop_tab(), mv(11, 1, Some(0)));
}

#[test]
fn refused_rows_take_no_drop() {
    let mut v = with_sidebar();
    let mut s = with_tab_in_web();
    s.workspaces[1].attached = true; // another window shows "web"
    s.workspaces[2].quick = true;
    v.on_snapshot(s, &ctx());
    v.start_tab_drag(10);
    for (target, (x, y)) in [(TabDrop::Workspace(2), row(&v, 2)), (TabDrop::Before(12), tab_row(&v, 12)), (TabDrop::Workspace(3), row(&v, 3))] {
        v.drag_tab(x, y);
        assert_eq!(v.tab_drop(), Some((target, false)));
    }
    assert!(v.drop_tab().is_empty());

    // The source's own row, when the dragged tab is its only one.
    let mut s = three_workspaces();
    s.workspaces[0].tabs = vec![11];
    s.tabs.retain(|t| t.id == 11);
    v.on_snapshot(s, &ctx());
    v.start_tab_drag(11);
    let (x, y) = row(&v, 1);
    v.drag_tab(x, y);
    assert_eq!(v.tab_drop(), Some((TabDrop::Workspace(1), false)));
    let (x, y) = row(&v, 2);
    v.drag_tab(x, y);
    assert_eq!(v.tab_drop(), Some((TabDrop::Workspace(2), true)), "its last tab may still go elsewhere");
}

#[test]
fn escape_cancels_a_tab_drag_and_restores_the_order() {
    let mut v = with_sidebar();
    v.on_snapshot(three_workspaces(), &ctx());
    let (tabs, _) = v.tab_layout();
    v.start_tab_drag(10);
    v.drag_tab(tabs[1].1.x + tabs[1].1.w / 2, tabs[1].1.y + 3);
    assert_eq!(v.cancel_tab_drag(), mv(10, 1, Some(0)));
    assert!(!v.dragging_tab());
    assert!(v.drop_tab().is_empty());
}

#[test]
fn releasing_off_any_target_moves_nothing() {
    let mut v = with_sidebar();
    v.on_snapshot(three_workspaces(), &ctx());
    v.start_tab_drag(10);
    let (_, new_ws) = v.workspace_rects();
    v.drag_tab(new_ws.x + 4, new_ws.y + new_ws.h + 40);
    assert_eq!(v.tab_drop(), None);
    assert!(v.drop_tab().is_empty());
}

// ---- Task 10: command palette and workspace picker in the view ----

use wraith_client::palette::Mode;

fn key_text(code: KeyCode, text: &str) -> KeyEvent {
    KeyEvent { code, mods: Mods(0), text: Some(text.into()), action: KeyAction::Press, composing: false, unshifted: None }
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent { code, mods: Mods(0), text: None, action: KeyAction::Press, composing: false, unshifted: None }
}

fn type_all(v: &mut WindowView, s: &str) {
    for ch in s.chars() {
        let out = v.palette_key(&key_text(KeyCode::KeyA, &ch.to_string()), &ctx());
        assert!(out.is_some(), "the open palette takes every key");
    }
}

#[test]
fn palette_opens_filters_and_runs_an_action() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    assert!(v.palette().is_none() && v.palette_key(&key(KeyCode::Enter), &ctx()).is_none(), "closed: keys are not consumed");
    v.open_palette(Mode::Palette, &ctx());
    type_all(&mut v, "new tab");
    let out = v.palette_key(&key(KeyCode::Enter), &ctx()).unwrap();
    assert!(v.palette().is_none(), "accepting closes it");
    assert_eq!(out, wraith_client::view::Out { app: Some(Action::NewTab), ..Default::default() });
}

#[test]
fn rename_starts_from_the_current_name_and_sends_the_new_one() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    v.action(Action::RenameWorkspace, &ctx());
    assert_eq!(v.palette().unwrap().query, "w");
    v.palette_key(&key(KeyCode::Backspace), &ctx());
    type_all(&mut v, " api ");
    let out = v.palette_key(&key(KeyCode::Enter), &ctx()).unwrap();
    assert!(v.palette().is_none());
    assert_eq!(out.msgs, vec![ClientMsg::Model(ModelCmd::RenameWorkspace(1, "api".into()))], "trimmed");
    for typed in ["", "   "] {
        v.open_rename(1);
        v.palette_key(&key(KeyCode::Backspace), &ctx());
        type_all(&mut v, typed);
        assert!(v.palette_key(&key(KeyCode::Enter), &ctx()).unwrap().msgs.is_empty(), "blank {typed:?} keeps the name");
    }
    v.open_rename(1);
    assert!(v.palette_key(&key(KeyCode::Enter), &ctx()).unwrap().msgs.is_empty(), "unchanged sends nothing");
}

#[test]
fn a_double_click_on_one_workspace_row_is_a_double_click() {
    use std::time::Instant;
    let mut v = view();
    let t = Instant::now();
    assert!(!v.workspace_double_click(2, t));
    assert!(v.workspace_double_click(2, t + Duration::from_millis(100)));
    assert!(!v.workspace_double_click(2, t + Duration::from_millis(200)), "a third press starts over");
    assert!(!v.workspace_double_click(3, t + Duration::from_millis(250)), "another row");
    assert!(!v.workspace_double_click(3, t + Duration::from_secs(2)), "too slow");
}

#[test]
fn palette_hands_every_action_to_the_app() {
    // The app runs the ones that need its fonts, clipboard and config, and passes the rest to the view,
    // so no list of app-level actions has to be kept in step here.
    for (query, action) in [("reset font", Action::ResetFontSize), ("copy", Action::Copy), ("reload config", Action::ReloadConfig), ("equalize", Action::EqualizeSplits)] {
        let mut v = view();
        v.on_snapshot(snap(10), &ctx());
        v.open_palette(Mode::Palette, &ctx());
        type_all(&mut v, query);
        let out = v.palette_key(&key(KeyCode::Enter), &ctx()).unwrap();
        assert_eq!((out.app, out.msgs), (Some(action), vec![]), "{query}");
    }
}

#[test]
fn escape_closes_and_returns_focus() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    v.open_palette(Mode::Palette, &ctx());
    type_all(&mut v, "sp");
    let out = v.palette_key(&key(KeyCode::Escape), &ctx()).unwrap();
    assert!(out.msgs.is_empty() && v.palette().is_none());
    assert!(v.palette_key(&key_text(KeyCode::KeyA, "a"), &ctx()).is_none(), "keys reach the pane again");
    assert_eq!(v.input(PaneCmd::Text("a".into())), Some(cmd(2, PaneCmd::Text("a".into()))));
}

#[test]
fn palette_arrows_and_backspace() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    v.open_palette(Mode::Palette, &ctx());
    v.palette_key(&key(KeyCode::ArrowDown), &ctx());
    v.palette_key(&key(KeyCode::ArrowDown), &ctx());
    assert_eq!(v.palette().unwrap().selected, 2);
    v.palette_key(&key(KeyCode::ArrowUp), &ctx());
    assert_eq!(v.palette().unwrap().selected, 1);
    type_all(&mut v, "xy");
    v.palette_key(&key(KeyCode::Backspace), &ctx());
    assert_eq!(v.palette().unwrap().query, "x");
    let ctrl_a = KeyEvent { mods: Mods(Mods::CTRL), ..key_text(KeyCode::KeyA, "a") };
    v.palette_key(&ctrl_a, &ctx());
    assert_eq!(v.palette().unwrap().query, "x", "chords are not typed into the query");
}

#[test]
fn picker_attaches_a_workspace_or_creates_one_for_a_directory() {
    let mut v = view();
    v.on_snapshot(three_workspaces(), &ctx());
    v.open_palette(Mode::Picker, &ctx());
    type_all(&mut v, "web");
    let out = v.palette_key(&key(KeyCode::Enter), &ctx()).unwrap();
    assert_eq!(out.msgs, vec![ClientMsg::AttachWindow { workspace: Some(2) }]);

    let mut s = three_workspaces();
    s.panes[0].cwd = Some(r"C:\src\newproj".into());
    v.on_snapshot(s, &ctx());
    v.open_palette(Mode::Picker, &ctx());
    type_all(&mut v, "newproj");
    let out = v.palette_key(&key(KeyCode::Enter), &ctx()).unwrap();
    let [ClientMsg::Model(ModelCmd::NewWorkspace { name, root_dir, spawn, .. })] = out.msgs.as_slice() else { panic!("{out:?}") };
    assert_eq!((name.as_deref(), root_dir.as_deref(), spawn.cwd.as_deref()), (Some("newproj"), Some(r"C:\src\newproj"), Some(r"C:\src\newproj")));
}

#[test]
fn move_tab_mode_moves_the_active_tab() {
    let mut v = view();
    v.on_snapshot(three_workspaces(), &ctx());
    let out = v.action(Action::MoveTabToWorkspace, &ctx());
    assert_eq!(out.ui, Some(Ui::MoveTab));
    v.open_palette(Mode::MoveTab, &ctx());
    assert_eq!(v.palette().unwrap().visible().len(), 2, "every workspace but this one");
    type_all(&mut v, "infra");
    let out = v.palette_key(&key(KeyCode::Enter), &ctx()).unwrap();
    assert_eq!(out.msgs, vec![ClientMsg::Model(ModelCmd::MoveTab { tab: 10, to: 3, index: None })]);
}

// ---- M4 Task 5: agents in the window ----

fn agent(state: AgentState, attention: bool, since: u64) -> Option<AgentInfo> {
    Some(AgentInfo { harness: "claude".into(), name: "Claude Code".into(), icon: '*', state, attention, message: format!("m{since}"), since })
}

/// Workspace 1 (tabs 10 = [1|2], 11 = [3]) plus workspace 2 with tab 20 = [4], panes carrying agents.
fn agents_snap(a: [Option<AgentInfo>; 4]) -> ModelSnapshot {
    let mut s = snap(10);
    s.workspaces.push(Workspace { tabs: vec![20], active_tab: Some(20), ..ws(2, "web", false) });
    s.tabs.push(Tab { id: 20, workspace: 2, title_override: None, root: leaf(4), focused: 4, zoomed: None });
    s.panes.push(meta(4, None, "pwsh", None));
    for (p, info) in s.panes.iter_mut().zip(a) {
        p.agent = info;
    }
    s
}

#[test]
fn agent_rows_sorted_waiting_oldest_first_then_working_then_idle() {
    let mut v = with_sidebar();
    v.on_snapshot(
        agents_snap([agent(AgentState::Idle, false, 1), agent(AgentState::Working, false, 2), agent(AgentState::Asking, true, 9), agent(AgentState::Done, true, 5)]),
        &ctx(),
    );
    let order: Vec<PaneId> = v.agent_rows().iter().map(|r| r.pane).collect();
    assert_eq!(order, vec![4, 3, 2, 1], "waiting (oldest first), working, idle");
    let row = v.agent_rows().into_iter().find(|r| r.pane == 4).unwrap();
    assert_eq!((row.workspace, row.tab), (2, 20));
}

#[test]
fn workspace_attention_rolls_up() {
    let mut v = with_sidebar();
    v.on_snapshot(agents_snap([None, None, agent(AgentState::Working, false, 1), agent(AgentState::Asking, true, 2)]), &ctx());
    let dots: Vec<bool> = v.sidebar_rows().iter().map(|r| r.attention).collect();
    assert_eq!(dots, vec![false, true], "only workspace 2 has an agent needing the user");
}

#[test]
fn agent_row_click_focuses_pane_across_workspace() {
    let mut v = with_sidebar();
    v.on_snapshot(agents_snap([None, None, None, agent(AgentState::Asking, true, 1)]), &ctx());
    assert_eq!(
        v.focus_pane(4),
        vec![
            ClientMsg::AttachWindow { workspace: Some(2) },
            ClientMsg::Model(ModelCmd::SelectTab(20)),
            ClientMsg::Model(ModelCmd::FocusPane(4)),
        ]
    );
    assert_eq!(v.focus_pane(1), vec![ClientMsg::Model(ModelCmd::FocusPane(1))], "same workspace, active tab: just focus");
    assert_eq!(v.focus_pane(3), vec![ClientMsg::Model(ModelCmd::SelectTab(11)), ClientMsg::Model(ModelCmd::FocusPane(3))]);
    assert!(v.focus_pane(999).is_empty());
}

#[test]
fn agent_rows_are_clickable_in_the_sidebar() {
    let mut v = with_sidebar();
    v.on_snapshot(agents_snap([None, None, None, agent(AgentState::Asking, true, 1)]), &ctx());
    let rects = v.agent_rects();
    assert_eq!(rects.len(), 1);
    let (pane, r) = rects[0];
    let (_, new_ws) = v.workspace_rects();
    assert!(r.y > new_ws.y, "below the workspace list");
    assert_eq!(v.hit(r.x + 5, r.y + 2), Hit::Agent(pane));
}

#[test]
fn tab_badge_picks_the_most_urgent_agent() {
    let mut v = view();
    v.on_snapshot(agents_snap([agent(AgentState::Working, false, 1), agent(AgentState::Asking, true, 2), None, None]), &ctx());
    assert_eq!(v.tab_agent(10).map(|a| a.state), Some(AgentState::Asking));
    assert_eq!(v.tab_agent(11), None);
}

// ---- Sidebar: each workspace's tabs as a tree under it ----

#[test]
fn sidebar_lists_each_workspace_tabs_under_it() {
    let mut v = with_sidebar();
    v.on_snapshot(agents_snap([None, None, None, None]), &ctx());
    let (ws, new_ws) = v.workspace_rects();
    let tabs = v.sidebar_tab_rects();
    let y = |id: TabId| tabs.iter().find(|(t, _)| *t == id).unwrap().1.y;
    assert_eq!(tabs.iter().map(|(t, _)| *t).collect::<Vec<_>>(), vec![10, 11, 20], "workspace order, then tab order");
    assert!(ws[0].1.y < y(10) && y(10) < y(11) && y(11) < ws[1].1.y, "workspace 1's tabs sit under it");
    assert!(ws[1].1.y < y(20) && y(20) < new_ws.y, "workspace 2's tab under workspace 2");
    assert!(tabs.iter().all(|(_, r)| r.x > ws[0].1.x), "indented");
    assert!(v.agent_rects().is_empty());
}

#[test]
fn clicking_a_sidebar_tab_shows_it() {
    let mut v = with_sidebar();
    v.on_snapshot(agents_snap([None, None, None, None]), &ctx());
    let r = v.sidebar_tab_rects().into_iter().find(|(t, _)| *t == 20).unwrap().1;
    assert_eq!(v.hit(r.x + 4, r.y + 2), Hit::SidebarTab(20));
    assert_eq!(v.tab_click(20), vec![ClientMsg::AttachWindow { workspace: Some(2) }, ClientMsg::Model(ModelCmd::SelectTab(20))]);
    assert_eq!(v.tab_click(11), vec![ClientMsg::Model(ModelCmd::SelectTab(11))]);
    assert!(v.tab_click(10).is_empty(), "already showing");
}

// ---- M5: scrollback search ----

use wraith_proto::pane::SearchCmd;

fn search_cmd(msgs: &[ClientMsg]) -> Vec<(PaneId, SearchCmd)> {
    msgs.iter().filter_map(|m| if let ClientMsg::Cmd { pane, cmd: PaneCmd::Search(c) } = m { Some((*pane, c.clone())) } else { None }).collect()
}

#[test]
fn find_keys_drive_search_cmds() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    assert!(v.find().is_none());
    v.action(Action::Find, &ctx());
    assert_eq!(v.find().map(|f| (f.pane, f.query.as_str())), Some((2, "")), "find opens on the focused pane");
    let t = |v: &mut WindowView, s: &str| v.find_key(&key_text(KeyCode::KeyA, s)).unwrap().msgs;
    assert_eq!(search_cmd(&t(&mut v, "a")), vec![(2, SearchCmd::Set("a".into()))], "search as you type");
    assert_eq!(search_cmd(&t(&mut v, "b")), vec![(2, SearchCmd::Set("ab".into()))]);
    let k = |code| KeyEvent { code, mods: Mods(0), text: None, action: KeyAction::Press, composing: false, unshifted: None };
    assert_eq!(search_cmd(&v.find_key(&k(KeyCode::Backspace)).unwrap().msgs), vec![(2, SearchCmd::Set("a".into()))]);
    assert_eq!(search_cmd(&v.find_key(&k(KeyCode::Enter)).unwrap().msgs), vec![(2, SearchCmd::Next)], "Enter: older");
    let shift_enter = KeyEvent { mods: Mods(Mods::SHIFT), ..k(KeyCode::Enter) };
    assert_eq!(search_cmd(&v.find_key(&shift_enter).unwrap().msgs), vec![(2, SearchCmd::Prev)], "Shift+Enter: newer");
}

#[test]
fn esc_closes_find_and_clears() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    assert!(v.find_key(&key_text(KeyCode::KeyA, "a")).is_none(), "closed: keys go to the pane");
    v.action(Action::Find, &ctx());
    let esc = KeyEvent { code: KeyCode::Escape, mods: Mods(0), text: None, action: KeyAction::Press, composing: false, unshifted: None };
    assert_eq!(search_cmd(&v.find_key(&esc).unwrap().msgs), vec![(2, SearchCmd::Close)]);
    assert!(v.find().is_none());
}

#[test]
fn find_has_a_default_keybinding() {
    assert!(Config::default().keybinds.iter().any(|k| k.action == Action::Find), "ctrl+shift+f");
}

#[test]
fn hover_reports_only_target_changes() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    v.hover_at(100, 300);
    assert_eq!(v.hovered(), Some(&Hit::Pane(1)));
    assert!(!v.hover_at(120, 310), "moving within the same pane changes nothing to draw");
    assert!(v.hover_at(50, 10), "onto a tab");
    assert_eq!(v.hovered(), Some(&Hit::Tab(10)));
    assert!(!v.hover_at(60, 12));
}

#[test]
fn hover_drops_target_that_disappears() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    v.hover_at(250, 10);
    assert_eq!(v.hovered(), Some(&Hit::Tab(11)));
    let mut s = snap(10);
    s.workspaces[0].tabs = vec![10];
    s.tabs.retain(|t| t.id == 10);
    s.panes.retain(|p| p.id != 3);
    v.on_snapshot(s, &ctx());
    assert_ne!(v.hovered(), Some(&Hit::Tab(11)), "tab 11 is gone");
}

#[test]
fn pointer_left_clears_hover() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    v.hover_at(50, 10);
    v.pointer_left(std::time::Instant::now());
    assert_eq!(v.hovered(), None);
}

#[test]
fn capture_lost_clears_press() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    v.press(Hit::Tab(10));
    assert_eq!(v.pressed(), Some(&Hit::Tab(10)));
    v.release();
    assert_eq!(v.pressed(), None);
}

#[test]
fn palette_hit_takes_precedence_over_panes() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    let (_, r) = v.palette_layout().map(|l| l.rows[0]).unwrap_or_default();
    assert_eq!(r.w, 0, "closed: no layout");
    v.open_palette(Mode::Palette, &ctx());
    let l = v.palette_layout().unwrap();
    let (i, r) = l.rows[1];
    assert_eq!(v.hit(r.x + 20, r.y + 2), Hit::PaletteRow(i), "over pane 1, but the palette is on top");
    assert_eq!(v.hit(l.panel.x + 5, l.panel.y + 2), Hit::Palette, "the query line");
    assert!(matches!(v.hit(5, 300), Hit::Pane(_)), "outside the panel");
}

#[test]
fn hover_on_palette_row_selects_it() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    v.open_palette(Mode::Palette, &ctx());
    let (i, r) = v.palette_layout().unwrap().rows[4];
    v.hover_at(r.x + 20, r.y + 2);
    assert_eq!(v.palette().unwrap().selected, i);
}

#[test]
fn click_on_palette_row_runs_it() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    v.open_palette(Mode::Palette, &ctx());
    type_all(&mut v, "new tab");
    v.palette_key(&key(KeyCode::ArrowDown), &ctx());
    let (i, r) = v.palette_layout().unwrap().rows[0];
    let hit = v.hit(r.x + 20, r.y + 2);
    assert_eq!(hit, Hit::PaletteRow(i));
    let out = v.palette_click(&hit, &ctx()).unwrap();
    assert!(v.palette().is_none(), "running a row closes the palette");
    assert_eq!(out.app, Some(Action::NewTab), "the clicked row, not the selected one: {out:?}");
}

#[test]
fn click_outside_palette_closes_it() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    assert!(v.palette_click(&Hit::Pane(1), &ctx()).is_none(), "closed: the click is not consumed");
    v.open_palette(Mode::Palette, &ctx());
    assert_eq!(v.palette_click(&Hit::Palette, &ctx()), Some(Default::default()), "inside the panel: stays open");
    assert!(v.palette().is_some());
    assert_eq!(v.palette_click(&Hit::Pane(1), &ctx()), Some(Default::default()), "consumed: the pane gets no click");
    assert!(v.palette().is_none());
}

#[test]
fn tooltip_due_after_rest_and_resets_on_move() {
    use std::time::Instant;
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    v.hover_at(390, 10); // the new-tab button, after tabs 10 and 11
    assert_eq!(v.hovered(), Some(&Hit::NewTab));
    assert!(!v.tooltip_due(Instant::now()), "not at once");
    assert!(v.tooltip_due(Instant::now() + Duration::from_millis(600)), "after resting 500 ms");
    assert!(v.next_deadline().is_some(), "the loop wakes to show it");
    assert!(v.tick(Instant::now() + Duration::from_millis(600)), "showing it needs one redraw");
    assert!(!v.tick(Instant::now() + Duration::from_millis(700)), "only one");
    v.hover_at(50, 10);
    assert!(!v.tooltip_due(Instant::now() + Duration::from_millis(100)), "a new target starts the wait again");
}

#[test]
fn snapshot_under_still_pointer_keeps_palette_selection() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    v.open_palette(Mode::Palette, &ctx());
    let (_, r) = v.palette_layout().unwrap().rows[4];
    v.palette_key(&key(KeyCode::Escape), &ctx());
    v.hover_at(r.x + 20, r.y + 2); // resting where the panel will be
    v.open_palette(Mode::Palette, &ctx());
    v.on_snapshot(snap(10), &ctx()); // a title change, say
    assert_eq!(v.palette().unwrap().selected, 0, "only a pointer that moves selects");
}

#[test]
fn pointer_leaving_clears_press() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    v.press(Hit::NewTab);
    v.pointer_left(std::time::Instant::now());
    assert_eq!(v.pressed(), None, "released outside the window: no stuck highlight");
}

#[test]
fn focus_local_targets_actions_before_the_server_answers() {
    // A right-click menu runs its action at once: it must act on the clicked pane, not the old focus.
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    assert_eq!(v.focused(), Some(2));
    v.focus_local(1);
    assert_eq!(v.focused(), Some(1));
    assert!(v.pane_click(1).is_empty(), "already focused locally");
}

#[test]
fn open_settings_asks_for_the_panel() {
    let mut v = WindowView::new(geom(), Duration::from_millis(500));
    assert_eq!(v.action(Action::OpenSettings, &ctx()).ui, Some(Ui::Settings));
}

#[test]
fn open_settings_panel_takes_hits() {
    use wraith_client::settings::{RowState, SettingsView, Sources};
    let mut v = WindowView::new(geom(), Duration::from_millis(500));
    let rows = wraith_config::settings::all().iter().map(|_| RowState { origin: wraith_config::edit::Origin::Default, warning: None }).collect();
    v.open_settings(SettingsView::new(Sources { themes: vec![], fonts: vec![], profiles: vec![] }, rows));
    let l = v.settings_layout().unwrap();
    assert!(matches!(v.hit(l.panel.x + 1, l.panel.y + 1), Hit::Settings(_)));
    v.close_settings();
    assert!(v.settings().is_none() && v.settings_layout().is_none());
}

/// `ctx()` with cmd starting in C:\cmdhome under a scheme with background (4, 5, 6).
fn ctx_profiles() -> SpawnCtx {
    let mut c = ctx();
    c.profiles[1].dir = Some(r"C:\cmdhome".into());
    c.profiles[1].scheme = Some("Mine".into());
    let rgb = wraith_config::Rgb;
    c.schemes.insert("Mine".into(), wraith_config::Scheme { fg: rgb(1, 2, 3), bg: rgb(4, 5, 6), cursor: None, palette: [rgb(9, 9, 9); 16] });
    c
}

#[test]
fn new_tab_profile_spawns_nth_with_its_dir() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx_profiles());
    let out = v.action(Action::NewTabProfile(2), &ctx_profiles());
    let [ClientMsg::Model(ModelCmd::NewTab { profile, spawn, .. })] = out.msgs.as_slice() else { panic!("{out:?}") };
    assert_eq!((profile.as_str(), spawn.cwd.as_deref()), ("cmd", Some(r"C:\cmdhome")));
    assert_eq!(spawn.default_bg, (4, 5, 6), "the profile's scheme");
    assert!(v.action(Action::NewTabProfile(9), &ctx_profiles()).msgs.is_empty());
}

#[test]
fn split_keeps_focused_cwd_not_profile_dir() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx_profiles());
    let out = v.action(Action::NewSplit(Dir::Right), &ctx_profiles());
    let [ClientMsg::Model(ModelCmd::Split { profile, spawn, .. })] = out.msgs.as_slice() else { panic!("{out:?}") };
    assert_eq!((profile.as_str(), spawn.cwd.as_deref()), ("cmd", Some(r"C:\work")));
}

#[test]
fn subscription_colors_follow_each_panes_profile() {
    let mut v = view();
    let msgs = v.on_snapshot(snap(10), &ctx_profiles());
    let bg = |pane: PaneId| {
        msgs.iter()
            .find_map(|m| match m {
                ClientMsg::Cmd { pane: p, cmd: PaneCmd::SetColors { bg, .. } } if *p == pane => Some(*bg),
                _ => None,
            })
            .unwrap()
    };
    let g = Config::default().background;
    assert_eq!(bg(1), (g.0, g.1, g.2), "pane 1 runs pwsh, which has no scheme");
    assert_eq!(bg(2), (4, 5, 6), "pane 2 runs cmd");
}

#[test]
fn open_menu_closes_palette_and_settings() {
    use wraith_client::palette::Mode;
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    assert_eq!(v.action(Action::OpenNewTabMenu, &ctx()).ui, Some(Ui::NewTabMenu));
    v.open_palette(Mode::Palette, &ctx());
    v.open_menu(&ctx());
    assert!(v.menu().is_some() && v.palette().is_none());
    v.open_palette(Mode::Palette, &ctx());
    assert!(v.menu().is_none(), "the palette closes the menu");
    v.open_menu(&ctx());
    let s = wraith_client::settings::SettingsView::new(
        wraith_client::settings::Sources { themes: vec![], fonts: vec![], profiles: vec![] },
        wraith_config::settings::all().iter().map(|_| wraith_client::settings::RowState { origin: wraith_config::edit::Origin::Default, warning: None }).collect(),
    );
    v.open_settings(s);
    assert!(v.menu().is_none(), "settings close the menu");
    v.open_menu(&ctx());
    assert!(v.settings().is_none(), "the menu closes settings");
}

#[test]
fn hit_prefers_menu_over_tabs() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    let (_, plus) = v.tab_layout();
    assert_eq!(v.hit(plus.x + plus.w + 2, 5), Hit::NewTabMenu);
    v.open_menu(&ctx());
    let l = v.menu_layout().unwrap();
    let (i, r) = l.rows[0];
    assert_eq!(v.hit(r.x + 2, r.y + 2), Hit::Menu(wraith_client::new_tab_menu::MenuHit::Row(i)));
    assert_eq!(v.menu().unwrap().rows.len(), 5, "pwsh, cmd, separator, Settings, Command palette");
}

#[test]
fn split_profile_uses_chosen_profile_along_longer_side() {
    let mut v = view();
    v.on_snapshot(snap(11), &ctx());
    let out = v.split_profile(1, &ctx());
    let [ClientMsg::Model(ModelCmd::Split { pane, axis, new_first, profile, .. })] = out.msgs.as_slice() else { panic!("{out:?}") };
    assert_eq!((*pane, *axis, *new_first, profile.as_str()), (3, Axis::Horizontal, false, "cmd"), "pane 3 is wider than tall: split right");
    assert!(v.split_profile(7, &ctx()).msgs.is_empty());
}

#[test]
fn hovering_a_menu_row_selects_it() {
    let mut v = view();
    v.on_snapshot(snap(10), &ctx());
    v.open_menu(&ctx());
    let (i, r) = v.menu_layout().unwrap().rows[1];
    v.hover_at(r.x + 3, r.y + 3);
    assert_eq!(v.menu().unwrap().selected, i);
}

// Per-pane looks (spec §3.3, §3.4).
use std::collections::{HashMap, HashSet};
use wraith_client::view::Look;

fn look(font: u16, cell: (u32, u32), pad: i32) -> Look {
    Look { font, cell, pad: (pad, pad), opacity: 1.0 }
}

/// Window 8x16 pad 2 (as `geom()`), cmd 10x20 pad 4 in font 1.
fn looked_view() -> WindowView {
    let mut v = view();
    v.set_looks(look(0, (8, 16), 2), HashMap::from([("cmd".to_string(), look(1, (10, 20), 4))]));
    v
}

/// (pane, cols, rows, cell_w, cell_h) of every Resize.
fn resizes_px(msgs: &[ClientMsg]) -> Vec<(PaneId, u16, u16, u32, u32)> {
    msgs.iter()
        .filter_map(|m| match m {
            ClientMsg::Cmd { pane, cmd: PaneCmd::Resize { cols, rows, cell_w_px, cell_h_px } } => Some((*pane, *cols, *rows, *cell_w_px, *cell_h_px)),
            _ => None,
        })
        .collect()
}

#[test]
fn panes_resize_with_their_own_cell() {
    let mut v = looked_view();
    let msgs = v.on_snapshot(snap(10), &ctx());
    let r2 = v.visible()[1].1;
    let got = resizes_px(&msgs);
    assert_eq!(got[0], (1, 62, 35, 8, 16), "pwsh keeps the window look");
    assert_eq!(got[1], (2, ((r2.w - 8) / 10) as u16, ((r2.h - 8) / 20) as u16, 10, 20));
}

#[test]
fn split_spawns_with_new_profiles_cell() {
    let mut v = looked_view();
    let mut s = snap(10);
    s.tabs[0].focused = 1;
    v.on_snapshot(s, &ctx());
    let r1 = v.visible()[0].1;
    let out = v.split_profile(1, &ctx());
    let [ClientMsg::Model(ModelCmd::Split { profile, spawn, .. })] = out.msgs.as_slice() else { panic!("{out:?}") };
    assert_eq!(profile, "cmd");
    assert_eq!((spawn.cell_w_px, spawn.cell_h_px), (10, 20));
    // Pane 1 is taller than wide, so it splits down: half its height, in cmd cells.
    assert_eq!((spawn.cols, spawn.rows), (((r1.w - 8) / 10) as u16, ((r1.h / 2 - 8) / 20) as u16));
}

#[test]
fn zoom_changes_only_that_pane() {
    let mut v = looked_view();
    v.on_snapshot(snap(10), &ctx());
    let msgs = v.set_zoom(2, 2.0, look(1, (12, 24), 4));
    let got = resizes_px(&msgs);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!((got[0].0, got[0].3, got[0].4), (2, 12, 24));
    assert_eq!((v.zoom(2), v.zoom(1)), (2.0, 0.0));
    assert_eq!(v.zoomed_panes(), vec![(2, "cmd".to_string(), 2.0)]);
    let back = resizes_px(&v.set_zoom(2, 0.0, look(9, (1, 1), 0)));
    assert_eq!(back.iter().map(|r| (r.0, r.3, r.4)).collect::<Vec<_>>(), vec![(2, 10, 20)]);
    assert_eq!(v.look(2), look(1, (10, 20), 4));
    assert!(v.zoomed_panes().is_empty());
}

#[test]
fn fractional_zoom_steps_return_to_zero() {
    let mut v = looked_view();
    v.on_snapshot(snap(10), &ctx());
    for _ in 0..10 {
        v.set_zoom(2, v.zoom(2) + 0.1, look(1, (12, 24), 4));
    }
    assert_eq!(v.zoom(2), 1.0);
    for _ in 0..10 {
        v.set_zoom(2, v.zoom(2) - 0.1, look(1, (12, 24), 4));
    }
    assert_eq!(v.zoom(2), 0.0);
    assert!(v.zoomed_panes().is_empty(), "{:?}", v.zoomed_panes());
}

#[test]
fn zoom_past_min_size_keeps_at_least_2x1() {
    let mut v = looked_view();
    v.on_snapshot(snap(10), &ctx());
    let got = resizes_px(&v.set_zoom(2, 60.0, look(1, (400, 400), 2)));
    let r = got.iter().find(|r| r.0 == 2).expect("pane 2 resized");
    assert!(r.1 >= 2 && r.2 >= 1, "{r:?}");
}

#[test]
fn tab_min_size_uses_largest_pane_look() {
    let mut v = view();
    v.set_looks(look(0, (8, 16), 2), HashMap::from([("cmd".to_string(), look(1, (20, 40), 2))]));
    let mut s = snap(10);
    s.tabs[0].root = PaneNode::Split { axis: Axis::Horizontal, ratio: 0.01, a: Box::new(leaf(1)), b: Box::new(leaf(2)) };
    v.on_snapshot(s, &ctx());
    for (p, r) in v.visible() {
        assert!(r.w >= 2 * 20 + 2 * 2, "pane {p} is {r:?}");
    }
}

#[test]
fn used_fonts_covers_profiles_and_zooms() {
    let mut v = looked_view();
    v.on_snapshot(snap(10), &ctx());
    v.set_zoom(1, 1.0, look(2, (9, 18), 2));
    assert_eq!(v.used_fonts(), HashSet::from([0, 1, 2]));
    v.set_zoom(1, 0.0, look(2, (9, 18), 2));
    assert_eq!(v.used_fonts(), HashSet::from([0, 1]));
}

#[test]
fn zoom_cleared_on_set_workspace() {
    let mut v = looked_view();
    v.on_snapshot(snap(10), &ctx());
    v.set_zoom(2, 2.0, look(1, (12, 24), 4));
    v.set_workspace(7);
    assert!(v.zoomed_panes().is_empty());
    assert_eq!(v.zoom(2), 0.0);
}

#[test]
fn next_workspace_skips_the_quick_workspace() {
    let mut v = view();
    let mut s = three_workspaces();
    s.workspaces[1].quick = true; // 2 is the quick terminal's
    v.on_snapshot(s, &ctx());
    assert_eq!(v.action(Action::NextWorkspace, &ctx()).msgs, vec![ClientMsg::AttachWindow { workspace: Some(3) }]);
    assert_eq!(v.action(Action::PreviousWorkspace, &ctx()).msgs, vec![ClientMsg::AttachWindow { workspace: Some(3) }]);
}
