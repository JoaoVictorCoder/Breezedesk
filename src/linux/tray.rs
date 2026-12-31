//! Tray icon through StatusNotifierItem (KDE Plasma, COSMIC, Waybar on
//! Hyprland, GNOME with the AppIndicator extension, which Ubuntu has).

use super::{Cmd, Remote};
use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{CheckmarkItem, StandardItem, SubMenu};
use ksni::MenuItem;

/// What the menu shows.
#[derive(Clone, Default)]
pub struct Status {
    pub hidden: bool,
    pub locked: bool,
    pub autostart: bool,
    pub auto_update: bool,
    /// A newer version that can be installed.
    pub update: Option<String>,
    pub widgets: Vec<(String, bool)>,
}

struct Icon {
    remote: Remote,
    status: Status,
}

pub struct Tray {
    handle: Handle<Icon>,
}

impl Tray {
    pub fn spawn(remote: Remote) -> Option<Tray> {
        match (Icon { remote, status: Status::default() }).spawn() {
            Ok(handle) => Some(Tray { handle }),
            Err(e) => {
                crate::log::log(format!("tray: {e}"));
                None
            }
        }
    }

    pub fn set(&self, status: Status) {
        self.handle.update(|t| t.status = status);
    }
}

fn item(label: &str, cmd: fn() -> Cmd) -> MenuItem<Icon> {
    StandardItem { label: label.into(), activate: Box::new(move |t: &mut Icon| t.remote.send(cmd())), ..Default::default() }.into()
}

fn check(label: &str, checked: bool, enabled: bool, cmd: fn() -> Cmd) -> MenuItem<Icon> {
    CheckmarkItem {
        label: label.into(),
        checked,
        enabled,
        activate: Box::new(move |t: &mut Icon| t.remote.send(cmd())),
        ..Default::default()
    }
    .into()
}

impl ksni::Tray for Icon {
    fn id(&self) -> String {
        "breezedesk".into()
    }

    fn title(&self) -> String {
        "Breezedesk".into()
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::ApplicationStatus
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        [22, 32, 48, 64].into_iter().filter_map(icon).collect()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip { title: "Breezedesk".into(), description: "Desktop widgets".into(), ..Default::default() }
    }

    /// Left click shows/hides the widgets.
    fn activate(&mut self, _x: i32, _y: i32) {
        self.remote.send(Cmd::Toggle);
    }

    fn watcher_offline(&self, _reason: ksni::OfflineReason) -> bool {
        crate::log::log(
            "No system tray found. Right-click a widget for the settings, or use `breezedesk --help` (on GNOME, the AppIndicator extension adds a tray).",
        );
        true // keep waiting: the tray may come back (shell restart)
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let s = &self.status;
        let version = crate::update::fmt(crate::update::current());
        let dev = if crate::update::DEV_BUILD { " (dev build)" } else { "" };
        let mut widgets: Vec<MenuItem<Self>> = s
            .widgets
            .iter()
            .map(|(name, shown)| {
                let n = name.clone();
                CheckmarkItem {
                    label: name.clone(),
                    checked: *shown,
                    activate: Box::new(move |t: &mut Icon| t.remote.send(Cmd::ToggleWidget(n.clone()))),
                    ..Default::default()
                }
                .into()
            })
            .collect();
        if widgets.is_empty() {
            widgets.push(StandardItem { label: "(no widgets)".into(), enabled: false, ..Default::default() }.into());
        }
        let update = match &s.update {
            Some(v) => item(&format!("Update to {v}"), || Cmd::Update),
            None => item("Check for updates", || Cmd::CheckUpdate),
        };
        vec![
            StandardItem { label: format!("Breezedesk {version}{dev}"), enabled: false, ..Default::default() }.into(),
            MenuItem::Separator,
            item(if s.hidden { "Show widgets" } else { "Hide widgets" }, || Cmd::Toggle),
            SubMenu { label: "Widgets".into(), submenu: widgets, ..Default::default() }.into(),
            check("Lock positions", s.locked, true, || Cmd::Lock),
            MenuItem::Separator,
            item("Edit widgets...", || Cmd::Editor),
            item("Get more widgets...", || Cmd::Gallery),
            item("Reload widgets", || Cmd::Reload),
            item("Open widgets folder", || Cmd::OpenFolder),
            item("Install example widgets", || Cmd::Examples),
            item("Open log", || Cmd::OpenLog),
            MenuItem::Separator,
            check("Start on login", s.autostart, true, || Cmd::Autostart),
            MenuItem::Separator,
            update,
            check("Automatic updates", s.auto_update, !crate::update::DEV_BUILD, || Cmd::AutoUpdate),
            MenuItem::Separator,
            item("Exit", || Cmd::Quit),
        ]
    }
}

/// The icon (a tiny bar chart), drawn at runtime. ARGB32, network byte order.
fn icon(s: i32) -> Option<ksni::Icon> {
    let pm = super::icon_pixmap(s as u32)?;
    let mut data = Vec::with_capacity((s * s * 4) as usize);
    for p in pm.pixels() {
        let c = p.demultiply();
        data.extend_from_slice(&[c.alpha(), c.red(), c.green(), c.blue()]);
    }
    Some(ksni::Icon { width: s, height: s, data })
}
