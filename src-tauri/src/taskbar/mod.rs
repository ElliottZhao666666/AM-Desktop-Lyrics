mod probe;
#[cfg(test)]
mod tests;

use crate::{settings_store, window_stack, WindowLockState, EXIT_REQUESTED};
use probe::{Placement, Probe, Slot};
use std::sync::{
    atomic::{AtomicBool, AtomicI32, Ordering::SeqCst},
    Mutex, Once,
};
use std::time::Duration;
use tauri::menu::{CheckMenuItem, Submenu};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, Wry,
};

static ENABLED: AtomicBool = AtomicBool::new(false);
static HIDDEN: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);
static RECHECK: AtomicBool = AtomicBool::new(false);
static POPUP: AtomicBool = AtomicBool::new(false);
static WIDTH: AtomicI32 = AtomicI32::new(260);
static LAST: Mutex<Placement> = Mutex::new(Placement::Desktop);
static WORKER: Once = Once::new();

pub struct Menu {
    pub toggle: CheckMenuItem<Wry>,
    pub widths: Submenu<Wry>,
    choices: Vec<(i32, CheckMenuItem<Wry>)>,
}

impl Menu {
    pub fn new(app: &AppHandle) -> tauri::Result<Self> {
        let widths = Submenu::new(app, "任务栏歌词宽度", true)?;
        let saved = settings_store::read()
            .ok()
            .and_then(|v| v["taskbarWidth"].as_i64());
        let mut choices = Vec::new();
        for width in [160, 200, 230, 260, 300, 360, 420] {
            if saved == Some(width as i64) {
                WIDTH.store(width, SeqCst);
            }
            let item = CheckMenuItem::with_id(
                app,
                format!("bar-width-{width}"),
                format!("{width} px"),
                true,
                false,
                None::<&str>,
            )?;
            widths.append(&item)?;
            choices.push((width, item));
        }
        let toggle = CheckMenuItem::with_id(
            app,
            "taskbar-demo",
            "任务栏歌词（实验）",
            true,
            false,
            None::<&str>,
        )?;
        let menu = Self {
            toggle,
            widths,
            choices,
        };
        menu.refresh();
        Ok(menu)
    }
    fn refresh(&self) {
        for (width, item) in &self.choices {
            let _ = item.set_checked(*width == WIDTH.load(SeqCst));
        }
    }
    pub fn handle(&self, app: &AppHandle, id: &str) {
        if let Some((width, _)) = self
            .choices
            .iter()
            .find(|(_, item)| item.id().as_ref() == id)
        {
            WIDTH.store(*width, SeqCst);
            self.refresh();
            if let Err(e) = settings_store::update(|v| {
                v.insert("taskbarWidth".into(), (*width).into());
            }) {
                eprintln!("[任务栏] 保存宽度失败: {e}");
            }
            return;
        }
        if id != "taskbar-demo" {
            return;
        }
        let enabled = self.toggle.is_checked().unwrap_or(false);
        ENABLED.store(enabled, SeqCst);
        POPUP.store(false, SeqCst);
        if !enabled {
            let ui = app.clone();
            let _ = app.run_on_main_thread(move || {
                if ENABLED.load(SeqCst) {
                    return;
                }
                if let Some(w) = ui.get_webview_window("taskbar") {
                    let _ = w.hide();
                }
                if !HIDDEN.load(SeqCst) {
                    restore(&ui);
                }
            });
            return;
        }
        HIDDEN.store(false, SeqCst);
        RECHECK.store(true, SeqCst);
        WORKER.call_once(|| {
            let app = app.clone();
            std::thread::spawn(move || monitor(app));
        });
    }
}

// UIA 调用留在后台，窗口操作回主线程。每次重新查找 Shell_TrayWnd，兼容 Explorer 重启。
fn monitor(app: AppHandle) {
    while !EXIT_REQUESTED.load(SeqCst) {
        if !ENABLED.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(400));
            continue;
        }
        let result = Probe::run(|probe| {
            while ENABLED.load(SeqCst) && !EXIT_REQUESTED.load(SeqCst) {
                let place = probe
                    .measure(WIDTH.load(SeqCst))
                    .unwrap_or(Placement::Desktop);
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
                } else if matches!(place, Placement::Dock(_))
                    && !HIDDEN.load(SeqCst)
                    && !POPUP.load(SeqCst)
                {
                    if let Some(w) = app.get_webview_window("taskbar") {
                        probe::keep_above_bar(&w);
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
    if !ENABLED.load(SeqCst) {
        return false;
    }
    match visible {
        Some(show) => HIDDEN.store(!show, SeqCst),
        None => {
            HIDDEN.fetch_xor(true, SeqCst);
        }
    }
    POPUP.store(false, SeqCst);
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
    if let Err(e) = crate::show_lyrics_window_on_main_thread(app, false) {
        eprintln!("[任务栏] 恢复桌面歌词失败: {e}");
    }
}

fn render(app: &AppHandle) -> Result<(), String> {
    let place = if HIDDEN.load(SeqCst) {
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
        POPUP.store(false, SeqCst);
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
            tauri::WindowEvent::Focused(false) if POPUP.swap(false, SeqCst) => refresh(&ui),
            tauri::WindowEvent::CloseRequested { api, .. } if !EXIT_REQUESTED.load(SeqCst) => {
                api.prevent_close();
                set_visible(&ui, Some(false));
            }
            _ => {}
        });
        return Ok(());
    };
    if !READY.load(SeqCst) {
        return Ok(());
    }
    let locked = app.state::<WindowLockState>().locked.load(SeqCst);
    if locked {
        POPUP.store(false, SeqCst);
    }
    let popup = POPUP.load(SeqCst);
    let (x, y, width, height) = geometry(slot, popup);
    w.set_size(PhysicalSize::new(width as u32, height as u32))
        .map_err(|e| e.to_string())?;
    w.set_position(PhysicalPosition::new(x, y))
        .map_err(|e| e.to_string())?;
    w.emit_to("taskbar", "taskbar-layout", (popup, slot.light))
        .map_err(|e| e.to_string())?;
    window_stack::set_cursor_passthrough(&w, locked)?;
    window_stack::show_without_activation(&w)?;
    if popup {
        let _ = w.set_focus();
    }
    hide_main()
}

fn geometry(s: Slot, popup: bool) -> (i32, i32, i32, i32) {
    if !popup {
        return (s.x, s.y, s.width, s.height);
    }
    let width = (640 * s.dpi / 96).min(s.screen);
    let height = 44 * s.dpi / 96;
    let gap = 6 * s.dpi / 96;
    let x = (s.x + (s.width - width) / 2).clamp(0, s.screen - width);
    let y = if s.y >= height + gap {
        s.y - height - gap
    } else {
        s.y + s.height + gap
    };
    (x, y, width, height)
}

#[tauri::command]
pub fn taskbar_view(window: WebviewWindow, popup: bool) {
    if window.label() != "taskbar" {
        return;
    }
    READY.store(true, SeqCst);
    POPUP.store(popup, SeqCst);
    refresh(window.app_handle());
}
