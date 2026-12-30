mod probe;
#[cfg(test)]
mod tests;

use crate::{settings_store, window_stack, WindowLockState, EXIT_REQUESTED};
use probe::{Environment, Placement, Probe, Slot};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
    Mutex,
};
use std::time::Duration;
use tauri::menu::CheckMenuItem;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, Wry,
};

static ENABLED: AtomicBool = AtomicBool::new(false);
static FULLSCREEN: AtomicBool = AtomicBool::new(false);
static HIDDEN: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);
static RECHECK: AtomicBool = AtomicBool::new(false);
static POPUP: AtomicBool = AtomicBool::new(false);
static LAST: Mutex<Placement> = Mutex::new(Placement::Desktop);
static CONFIG: std::sync::LazyLock<Mutex<Config>> =
    std::sync::LazyLock::new(|| Mutex::new(Config::default()));
static ENV: std::sync::LazyLock<Mutex<Environment>> =
    std::sync::LazyLock::new(|| Mutex::new(Environment::default()));
// 指针跨越两个独立窗口时，用更新的进入事件取消旧窗口的延迟收起。
static HOVER: AtomicU64 = AtomicU64::new(0);
static CONTROLS_READY: AtomicBool = AtomicBool::new(false);

use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Side {
    #[default]
    Left,
    Right,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Align {
    Left,
    #[default]
    Center,
    Right,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Ink {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    enabled: bool,
    side: Side,
    monitor: u32,
    width: i32,
    style: Ink,
    panel: Align,
    block: Align,
    lines: Align,
    double_line: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: false,
            side: Side::Left,
            monitor: 0,
            width: 0,
            style: Ink::System,
            panel: Align::Center,
            block: Align::Center,
            lines: Align::Center,
            double_line: true,
        }
    }
}
pub struct Menu(pub CheckMenuItem<Wry>);
pub fn initialize(app: &AppHandle) -> tauri::Result<CheckMenuItem<Wry>> {
    let mut config = settings_store::read()
        .ok()
        .and_then(|v| serde_json::from_value::<Config>(v["taskbar"].clone()).ok())
        .unwrap_or_default();
    if !valid_width(config.width) {
        config.width = 0;
    }
    *CONFIG.lock().unwrap() = config;
    ENABLED.store(config.enabled, SeqCst);
    let toggle = CheckMenuItem::with_id(
        app,
        "taskbar",
        "任务栏歌词",
        false,
        config.enabled,
        None::<&str>,
    )?;
    app.manage(Menu(toggle.clone()));
    Ok(toggle)
}
pub fn start(app: &AppHandle) {
    let handle = app.clone();
    std::thread::spawn(move || monitor(handle));
    if let Some(main) = app.get_webview_window("main").and_then(|w| w.hwnd().ok()) {
        let desktop = main.0 as isize;
        let ui = app.clone();
        std::thread::spawn(move || {
            // 独立于 Explorer UIA 轮询，桌面模式和任务栏模式共用临时隐藏状态。
            while !EXIT_REQUESTED.load(SeqCst) {
                let target = match *LAST.lock().unwrap() {
                    Placement::Dock(slot) if ENABLED.load(SeqCst) => slot.bar,
                    _ => desktop,
                };
                if let Some(active) = probe::fullscreen(target) {
                    if FULLSCREEN.swap(active, SeqCst) != active {
                        let app = ui.clone();
                        let _ = ui.run_on_main_thread(move || {
                            if ENABLED.load(SeqCst) {
                                refresh(&app);
                            } else if FULLSCREEN.load(SeqCst) {
                                let _ = window_stack::hide_unlock(&app);
                                if let Some(w) = app.get_webview_window("main") {
                                    let _ = w.hide();
                                }
                            } else if !HIDDEN.load(SeqCst) {
                                restore(&app);
                            }
                        });
                    }
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
    }
}
fn valid_width(w: i32) -> bool {
    matches!(w, 0 | 160 | 200 | 230 | 260 | 300 | 360 | 420)
}
#[tauri::command]
pub fn taskbar_status() -> (Config, Environment) {
    let c = *CONFIG.lock().unwrap();
    let env = ENV.lock().unwrap().clone();
    (c, env)
}

#[tauri::command]
pub async fn save_taskbar(app: AppHandle, config: Config) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let ui = app.clone();
    app.run_on_main_thread(move || {
        let _ = tx.send(apply(&ui, config));
    })
    .map_err(|e| e.to_string())?;
    rx.await.map_err(|e| e.to_string())?
}
pub fn toggle(app: &AppHandle) -> Result<(), String> {
    let mut c = *CONFIG.lock().unwrap();
    c.enabled = !c.enabled;
    let result = apply(app, c);
    if result.is_err() {
        let _ = app.state::<Menu>().0.set_checked(!c.enabled);
    }
    result
}
fn apply(app: &AppHandle, c: Config) -> Result<(), String> {
    let env = ENV.lock().unwrap().clone();
    if c.enabled && (env.auto_hide || probe::auto_hide()) {
        return Err("请先关闭 Windows 的自动隐藏任务栏".into());
    }
    if c.enabled && !(env.supported && env.horizontal) {
        return Err("需要新版 Windows 11 的顶部或底部任务栏".into());
    }
    if !valid_width(c.width) {
        return Err("任务栏宽度无效".into());
    }
    let value = serde_json::to_value(c).map_err(|e| e.to_string())?;
    settings_store::update(|v| {
        v.insert("taskbar".into(), value);
        v.remove("taskbarWidth");
    })?;
    *CONFIG.lock().unwrap() = c;
    let previous = ENABLED.swap(c.enabled, SeqCst);
    let _ = app.state::<Menu>().0.set_checked(c.enabled);
    let _ = app.emit("taskbar-config", c);
    if c.enabled {
        RECHECK.store(true, SeqCst);
    } else if previous {
        probe::watch_layer(None, None);
        *LAST.lock().unwrap() = Placement::Desktop;
        dismiss(app);
        if let Some(w) = app.get_webview_window("taskbar") {
            let _ = w.hide();
        }
        if !HIDDEN.load(SeqCst) {
            restore(app);
        }
    }
    Ok(())
}
// UIA 调用留在后台，窗口操作回主线程。每次重新查找 Shell_TrayWnd，兼容 Explorer 重启。
fn monitor(app: AppHandle) {
    while !EXIT_REQUESTED.load(SeqCst) {
        let result = Probe::run(|probe| {
            let mut misses = 0;
            while !EXIT_REQUESTED.load(SeqCst) {
                let c = *CONFIG.lock().unwrap();
                let mut env = Environment::default();
                let measured = probe.measure(c, &mut env);
                let mut place = measured.unwrap_or(Placement::Desktop);
                // Explorer 打开浮层时，UIA 可能短暂返回不完整的树。保留上一帧，连续失败才回退。
                if c.enabled && !env.auto_hide && place == Placement::Desktop {
                    if let Placement::Dock(slot) = *LAST.lock().unwrap() {
                        if misses < 2 || probe::menu_active(slot) {
                            misses += 1;
                            place = Placement::Dock(slot);
                            env = ENV.lock().unwrap().clone();
                        }
                    }
                } else {
                    misses = 0;
                }
                if c != *CONFIG.lock().unwrap() {
                    continue;
                }
                if env != *ENV.lock().unwrap() {
                    *ENV.lock().unwrap() = env.clone();
                    let _ = app
                        .state::<Menu>()
                        .0
                        .set_enabled(env.supported && env.horizontal && !env.auto_hide);
                    let _ = app.emit_to("settings", "taskbar-environment", &env);
                }
                if env.auto_hide && c.enabled {
                    let ui = app.clone();
                    let _ = app.run_on_main_thread(move || {
                        let mut current = *CONFIG.lock().unwrap();
                        if current.enabled {
                            current.enabled = false;
                            if let Err(e) = apply(&ui, current) {
                                eprintln!("[任务栏] 关闭任务栏歌词失败: {e}");
                                *LAST.lock().unwrap() = Placement::Desktop;
                                refresh(&ui);
                            }
                        }
                    });
                    std::thread::sleep(Duration::from_millis(250));
                    continue;
                }
                if !c.enabled {
                    // 未启用时降低检测频率，打开设置后及时重新检查。
                    for _ in 0..30 {
                        std::thread::sleep(Duration::from_millis(250));
                        if ENABLED.load(SeqCst) || EXIT_REQUESTED.load(SeqCst) {
                            break;
                        }
                        if app
                            .get_webview_window("settings")
                            .is_some_and(|w| w.is_visible().unwrap_or(false))
                        {
                            std::thread::sleep(Duration::from_millis(750));
                            break;
                        }
                    }
                    continue;
                }
                let changed = {
                    let mut last = LAST.lock().unwrap();
                    let changed = *last != place;
                    *last = place;
                    changed
                };
                let recheck = RECHECK.swap(false, SeqCst);
                if changed || recheck {
                    println!("[任务栏] 布局 {place:?}");
                    refresh(&app);
                }
                if let Placement::Dock(slot) = place {
                    if !HIDDEN.load(SeqCst) {
                        if let Some(hwnd) = app
                            .get_webview_window("taskbar")
                            .and_then(|w| w.hwnd().ok())
                        {
                            probe::keep_above_bar(hwnd, slot.bar);
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(700));
            }
        });
        if let Err(e) = result {
            eprintln!("[任务栏] UI Automation 不可用: {e}");
            *LAST.lock().unwrap() = Placement::Desktop;
            refresh(&app);
            std::thread::sleep(Duration::from_secs(5));
        }
    }
}

pub fn set_visible(app: &AppHandle, visible: Option<bool>) -> bool {
    match visible {
        Some(show) => HIDDEN.store(!show, SeqCst),
        None => {
            HIDDEN.fetch_xor(true, SeqCst);
        }
    }
    if FULLSCREEN.load(SeqCst) {
        return true;
    }
    if !ENABLED.load(SeqCst) {
        return false;
    }
    refresh(app);
    true
}

pub fn refresh(app: &AppHandle) {
    if !ENABLED.load(SeqCst) {
        return;
    }
    let ui = app.clone();
    let _ = app.run_on_main_thread(move || {
        if !ENABLED.load(SeqCst) || EXIT_REQUESTED.load(SeqCst) {
            return;
        }
        if let Err(e) = render(&ui) {
            probe::watch_layer(None, None);
            eprintln!("[任务栏] 无法显示，恢复桌面歌词: {e}");
            if let Some(w) = ui.get_webview_window("taskbar") {
                let _ = w.hide();
            }
            if !HIDDEN.load(SeqCst) {
                restore(&ui);
            }
        }
    });
}

fn restore(app: &AppHandle) {
    if FULLSCREEN.load(SeqCst) || HIDDEN.load(SeqCst) {
        return;
    }
    if let Err(e) = crate::show_lyrics_window_on_main_thread(app, false) {
        eprintln!("[任务栏] 恢复桌面歌词失败: {e}");
    }
}

fn render(app: &AppHandle) -> Result<(), String> {
    dismiss(app);
    let place = if HIDDEN.load(SeqCst) || FULLSCREEN.load(SeqCst) {
        Placement::Hidden
    } else {
        *LAST.lock().unwrap()
    };
    let main = app.get_webview_window("main").ok_or("找不到桌面歌词")?;
    let hide_main = || -> Result<(), String> {
        window_stack::hide_unlock(app)?;
        main.hide().map_err(|e| e.to_string())
    };
    let Placement::Dock(slot) = place else {
        probe::watch_layer(None, None);
        if let Some(w) = app.get_webview_window("taskbar") {
            let _ = w.hide();
        }
        if place == Placement::Desktop {
            restore(app);
        } else {
            hide_main()?;
        }
        return Ok(());
    };
    let Some(w) = app.get_webview_window("taskbar") else {
        let w = WebviewWindowBuilder::new(app, "taskbar", WebviewUrl::App("index.html".into()))
            .title("AMDL 任务栏歌词")
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .visible(false)
            .focused(false)
            .inner_size(260., 48.)
            .build()
            .map_err(|e| e.to_string())?;
        let ui = app.clone();
        w.on_window_event(move |event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } if !EXIT_REQUESTED.load(SeqCst) => {
                api.prevent_close();
                set_visible(&ui, Some(false));
            }
            _ => {}
        });
        restore(app);
        return Ok(());
    };
    if !READY.load(SeqCst) {
        restore(app);
        return Ok(());
    }
    let locked = app.state::<WindowLockState>().locked.load(SeqCst);
    let (x, y, width, height) = geometry(slot, false);
    w.set_position(PhysicalPosition::new(x, y))
        .map_err(|e| e.to_string())?;
    w.set_size(PhysicalSize::new(width as u32, height as u32))
        .map_err(|e| e.to_string())?;
    w.emit_to("taskbar", "taskbar-layout", slot.light)
        .map_err(|e| e.to_string())?;
    window_stack::set_cursor_passthrough(&w, locked)?;
    hide_main()?;
    probe::watch_layer(w.hwnd().ok(), Some(slot));
    window_stack::show_without_activation(&w)
}

fn geometry(s: Slot, popup: bool) -> (i32, i32, i32, i32) {
    if !popup {
        return (s.x, s.y, s.width, s.height);
    }
    let width = (640 * s.dpi / 96).min(s.screen);
    let height = 44 * s.dpi / 96;
    let x = (s.x + (s.width - width) / 2).clamp(s.origin.0, s.origin.0 + s.screen - width);
    let y = if s.y - s.origin.1 >= height {
        s.y - height
    } else {
        s.y + s.height
    };
    (x, y, width, height)
}

fn dismiss(app: &AppHandle) {
    POPUP.store(false, SeqCst);
    if let Some(w) = app.get_webview_window("taskbar-controls") {
        let _ = w.hide();
    }
}
fn controls(app: &AppHandle) -> Result<(), String> {
    if !POPUP.load(SeqCst)
        || !ENABLED.load(SeqCst)
        || HIDDEN.load(SeqCst)
        || FULLSCREEN.load(SeqCst)
        || app.state::<WindowLockState>().locked.load(SeqCst)
    {
        return Ok(());
    }
    let Placement::Dock(slot) = *LAST.lock().unwrap() else {
        return Ok(());
    };
    let Some(w) = app.get_webview_window("taskbar-controls") else {
        let window = WebviewWindowBuilder::new(
            app,
            "taskbar-controls",
            WebviewUrl::App("index.html".into()),
        )
        .title("AMDL 播放控制")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .visible(false)
        .focused(false)
        .inner_size(640., 44.)
        .build()
        .map_err(|e| e.to_string())?;
        let ui = app.clone();
        window.on_window_event(move |e| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                if !EXIT_REQUESTED.load(SeqCst) {
                    api.prevent_close();
                    dismiss(&ui);
                }
            }
        });
        return Ok(());
    };
    if !CONTROLS_READY.load(SeqCst) {
        return Ok(());
    }
    let (x, y, width, height) = geometry(slot, true);
    w.set_position(PhysicalPosition::new(x, y))
        .map_err(|e| e.to_string())?;
    w.set_size(PhysicalSize::new(width as u32, height as u32))
        .map_err(|e| e.to_string())?;
    window_stack::show_without_activation(&w)
}

#[tauri::command]
pub async fn taskbar_view(window: WebviewWindow, action: String) -> Result<(), String> {
    let is_controls = window.label() == "taskbar-controls";
    if window.label() != "taskbar" && !is_controls {
        return Ok(());
    }
    let app = window.app_handle().clone();
    let ui = app.clone();
    let version = if action == "ready" {
        0
    } else {
        HOVER.fetch_add(1, SeqCst) + 1
    };
    if action == "leave" {
        tokio::time::sleep(Duration::from_millis(220)).await;
    }
    app.run_on_main_thread(move || {
        match action.as_str() {
            "ready" if !is_controls => {
                READY.store(true, SeqCst);
                refresh(&ui);
                return;
            }
            "ready" => {
                CONTROLS_READY.store(true, SeqCst);
            }
            "leave" if version != HOVER.load(SeqCst) => return,
            "enter" => {
                POPUP.store(true, SeqCst);
            }
            _ => {
                dismiss(&ui);
                return;
            }
        }
        if let Err(e) = controls(&ui) {
            eprintln!("[任务栏] 控制条打开失败: {e}");
        }
    })
    .map_err(|e| e.to_string())
}
