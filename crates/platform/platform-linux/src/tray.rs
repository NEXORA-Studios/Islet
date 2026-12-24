//! StatusNotifierItem tray icon for KDE Plasma (and other SNI hosts) on Linux.
//!
//! The tray runs on its own thread with a private D-Bus connection. Menu clicks are
//! forwarded to the host via a channel; the icon is supplied as pre-rendered ARGB32
//! pixmaps so this crate does not depend on an SVG renderer.

use std::collections::HashMap;
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender};
use std::thread;
use std::time::Duration;

use zbus::zvariant::{OwnedObjectPath, OwnedValue, Str, Value};

pub const ITEM_PATH: &str = "/StatusNotifierItem";
pub const MENU_PATH: &str = "/MenuBar";

type Pixmap = (i32, i32, Vec<u8>);
type MenuItemLayout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

/// ARGB32 pixmap in D-Bus network byte order (A, R, G, B).
#[derive(Clone, Debug)]
pub struct TrayPixmap {
    pub width: i32,
    pub height: i32,
    pub argb: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    OpenSettings,
    Quit,
}

pub struct TrayHandle {
    pub events: Receiver<TrayAction>,
    _thread: thread::JoinHandle<()>,
}

struct StatusNotifierItem {
    tx: Sender<TrayAction>,
    title: String,
    pixmaps: Vec<TrayPixmap>,
    menu: OwnedObjectPath,
}

fn argb_pixmap(pixmaps: &[TrayPixmap]) -> Vec<Pixmap> {
    pixmaps
        .iter()
        .map(|p| (p.width, p.height, p.argb.clone()))
        .collect()
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl StatusNotifierItem {
    #[zbus(property)]
    fn category(&self) -> String {
        "ApplicationStatus".to_string()
    }

    #[zbus(property)]
    fn id(&self) -> String {
        "islet".to_string()
    }

    #[zbus(property)]
    fn title(&self) -> String {
        self.title.clone()
    }

    #[zbus(property)]
    fn status(&self) -> String {
        "Active".to_string()
    }

    #[zbus(property)]
    fn window_id(&self) -> u32 {
        0
    }

    #[zbus(property)]
    fn icon_name(&self) -> String {
        String::new()
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<Pixmap> {
        argb_pixmap(&self.pixmaps)
    }

    #[zbus(property)]
    fn attention_icon_name(&self) -> String {
        String::new()
    }

    #[zbus(property)]
    fn attention_icon_pixmap(&self) -> Vec<Pixmap> {
        Vec::new()
    }

    #[zbus(property)]
    fn overlay_icon_name(&self) -> String {
        String::new()
    }

    #[zbus(property)]
    fn overlay_icon_pixmap(&self) -> Vec<Pixmap> {
        Vec::new()
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> OwnedObjectPath {
        self.menu.clone()
    }

    #[zbus(property)]
    fn tool_tip(&self) -> (String, Vec<Pixmap>, String, String) {
        (
            self.title.clone(),
            argb_pixmap(&self.pixmaps),
            self.title.clone(),
            String::new(),
        )
    }

    fn activate(&self, _x: i32, _y: i32) {
        let _ = self.tx.send(TrayAction::OpenSettings);
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {
        let _ = self.tx.send(TrayAction::OpenSettings);
    }

    fn context_menu(&self, _x: i32, _y: i32) {}

    fn scroll(&self, _delta: i32, _orientation: String) {}
}

struct TrayMenu {
    tx: Sender<TrayAction>,
    revision: u32,
    open_label: String,
    quit_label: String,
}

fn item_props(label: &str) -> HashMap<String, OwnedValue> {
    let mut props = HashMap::new();
    props.insert("label".to_string(), OwnedValue::from(Str::from(label)));
    props.insert("enabled".to_string(), OwnedValue::from(true));
    props.insert("visible".to_string(), OwnedValue::from(true));
    props.insert("type".to_string(), OwnedValue::from(Str::from("standard")));
    props
}

fn layout_value(
    id: i32,
    props: HashMap<String, OwnedValue>,
    children: Vec<OwnedValue>,
) -> OwnedValue {
    OwnedValue::try_from(Value::new((id, props, children)))
        .expect("DBusMenu layout value is serializable")
}

impl TrayMenu {
    fn layout(&self, parent_id: i32) -> MenuItemLayout {
        if parent_id == 1 {
            return (1, item_props(&self.open_label), Vec::new());
        }
        if parent_id == 2 {
            return (2, item_props(&self.quit_label), Vec::new());
        }
        if parent_id != 0 {
            return (parent_id, HashMap::new(), Vec::new());
        }
        let open = layout_value(1, item_props(&self.open_label), Vec::new());
        let quit = layout_value(2, item_props(&self.quit_label), Vec::new());
        (0, HashMap::new(), vec![open, quit])
    }

    fn props_for(&self, id: i32) -> HashMap<String, OwnedValue> {
        match id {
            1 => item_props(&self.open_label),
            2 => item_props(&self.quit_label),
            _ => HashMap::new(),
        }
    }
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl TrayMenu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn status(&self) -> String {
        "normal".to_string()
    }

    #[zbus(property)]
    fn text_direction(&self) -> String {
        "ltr".to_string()
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    fn get_layout(
        &self,
        parent_id: i32,
        _recursion_depth: i32,
        _property_names: Vec<String>,
    ) -> (u32, MenuItemLayout) {
        (self.revision, self.layout(parent_id))
    }

    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        _property_names: Vec<String>,
    ) -> Vec<(i32, HashMap<String, OwnedValue>)> {
        ids.into_iter().map(|id| (id, self.props_for(id))).collect()
    }

    fn get_property(&self, id: i32, name: String) -> OwnedValue {
        self.props_for(id)
            .remove(&name)
            .unwrap_or_else(|| OwnedValue::from(Str::from("")))
    }

    fn event(&self, id: i32, event_id: String, _data: OwnedValue, _timestamp: u32) {
        if event_id != "clicked" {
            return;
        }
        match id {
            1 => {
                let _ = self.tx.send(TrayAction::OpenSettings);
            }
            2 => {
                let _ = self.tx.send(TrayAction::Quit);
            }
            _ => {}
        }
    }

    fn about_to_show(&self, id: i32) -> bool {
        id == 0
    }

    fn about_to_show_group(&self, ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), ids)
    }
}

/// Start the tray icon. Returns once the SNI item is registered with the watcher.
pub fn start(
    title: &str,
    open_label: &str,
    quit_label: &str,
    pixmaps: Vec<TrayPixmap>,
) -> Result<TrayHandle, String> {
    if pixmaps.is_empty() {
        return Err("tray icon has no pixmaps".to_string());
    }
    let (tx, rx) = channel::<TrayAction>();
    let (ready_tx, ready_rx) = sync_channel::<Result<(), String>>(1);
    let title = title.to_string();
    let open_label = open_label.to_string();
    let quit_label = quit_label.to_string();
    let thread = thread::Builder::new()
        .name("islet-tray".to_string())
        .spawn(move || {
            match register_tray(&tx, &title, &open_label, &quit_label, &pixmaps) {
                Ok(connection) => {
                    let _ = ready_tx.send(Ok(()));
                    // D-Bus method dispatch runs on the connection's internal executor.
                    // Keep this connection (and therefore the tray item) alive.
                    let _ = &connection;
                    loop {
                        thread::sleep(Duration::from_secs(3600));
                    }
                }
                Err(err) => {
                    let _ = ready_tx.send(Err(err));
                }
            }
        })
        .map_err(|e| format!("spawn tray thread: {e}"))?;

    match ready_rx.recv() {
        Ok(Ok(())) => Ok(TrayHandle {
            events: rx,
            _thread: thread,
        }),
        Ok(Err(err)) => Err(err),
        Err(_) => Err("tray thread stopped during startup".to_string()),
    }
}

fn register_tray(
    tx: &Sender<TrayAction>,
    title: &str,
    open_label: &str,
    quit_label: &str,
    pixmaps: &[TrayPixmap],
) -> Result<zbus::blocking::Connection, String> {
    let connection =
        zbus::blocking::Connection::session().map_err(|e| format!("connect session bus: {e}"))?;

    let bus_name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
    connection
        .request_name(bus_name.as_str())
        .map_err(|e| format!("request tray bus name: {e}"))?;

    let menu_path = OwnedObjectPath::try_from(MENU_PATH).expect("valid menu path");
    let item = StatusNotifierItem {
        tx: tx.clone(),
        title: title.to_string(),
        pixmaps: pixmaps.to_vec(),
        menu: menu_path,
    };
    let menu = TrayMenu {
        tx: tx.clone(),
        revision: 1,
        open_label: open_label.to_string(),
        quit_label: quit_label.to_string(),
    };

    let object_server = connection.object_server();
    object_server
        .at(ITEM_PATH, item)
        .map_err(|e| format!("register status notifier item: {e}"))?;
    object_server
        .at(MENU_PATH, menu)
        .map_err(|e| format!("register tray menu: {e}"))?;
    drop(object_server);

    let watcher = zbus::blocking::Proxy::new(
        &connection,
        "org.kde.StatusNotifierWatcher",
        "/StatusNotifierWatcher",
        "org.kde.StatusNotifierWatcher",
    )
    .map_err(|e| format!("create StatusNotifierWatcher proxy: {e}"))?;

    let _: () = watcher
        .call("RegisterStatusNotifierItem", &(ITEM_PATH,))
        .map_err(|e| format!("register tray item with watcher: {e}"))?;
    drop(watcher);

    Ok(connection)
}
