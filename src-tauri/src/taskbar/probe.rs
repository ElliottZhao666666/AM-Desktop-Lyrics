//! 只读探测 Explorer 各显示器任务栏。所有 UIA 对象仅在专用 MTA 线程上创建和释放。
use super::{Align, Config, Side};
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::{CloseHandle, HWND, RECT},
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, MONITORINFOEXW, MONITOR_DEFAULTTONULL,
        },
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_MULTITHREADED,
        },
        System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
        UI::{
            Accessibility::*,
            HiDpi::{
                GetDpiForWindow, SetThreadDpiAwarenessContext,
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            },
            Shell::{SHAppBarMessage, ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA},
            WindowsAndMessaging::*,
        },
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub dpi: i32,
    pub screen: i32,
    pub origin: (i32, i32),
    pub bar: isize,
    pub light: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Dock(Slot),
    Hidden,
    Desktop,
}

#[derive(Default, Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Environment {
    pub supported: bool,
    pub horizontal: bool,
    pub centered: bool,
    pub auto_hide: bool,
    pub displays: Vec<u32>,
    pub multiple: bool,
}

fn fit(left: i32, right: i32, dpi: i32, c: Config) -> Option<(i32, i32)> {
    let margin = 8 * dpi / 96;
    let available = right - left - 2 * margin;
    if available < 120 * dpi / 96 {
        return None;
    }
    let width = if c.width == 0 {
        available
    } else {
        available.min(c.width * dpi / 96)
    };
    let rest = available - width;
    let offset = match c.panel {
        Align::Left => 0,
        Align::Center => rest / 2,
        Align::Right => rest,
    };
    Some((left + margin + offset, width))
}

fn region(spans: &mut [(i32, i32)], start: i32, last: i32, tray: i32, left: bool) -> (i32, i32) {
    if left {
        return (
            spans
                .iter()
                .filter(|(x, _)| *x < start)
                .map(|(_, r)| *r)
                .max()
                .unwrap_or(0),
            start,
        );
    }
    // 右侧还可能有溢出按钮和天气，在应用与通知区之间选最大的连续空位。
    spans.sort_unstable();
    let mut best = (last, last);
    let mut cursor = last;
    for &(x, end) in spans.iter().chain(std::iter::once(&(tray, tray))) {
        if x.min(tray) - cursor > best.1 - best.0 {
            best = (cursor, x.min(tray));
        }
        cursor = cursor.max(end);
    }
    best
}

pub fn auto_hide() -> bool {
    let mut data = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        ..Default::default()
    };
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) & ABS_AUTOHIDE as usize != 0 }
}

fn display(bar: HWND) -> Option<(u32, RECT)> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    unsafe {
        if !GetMonitorInfoW(
            MonitorFromWindow(bar, MONITOR_DEFAULTTONULL),
            &mut info.monitorInfo,
        )
        .as_bool()
        {
            return None;
        }
    }
    let device = String::from_utf16_lossy(&info.szDevice);
    let id = device
        .trim_end_matches('\0')
        .strip_prefix(r"\\.\DISPLAY")?
        .parse()
        .ok()?;
    Some((id, info.monitorInfo.rcMonitor))
}

fn select_bar(target: u32, env: &mut Environment) -> Result<(HWND, RECT, bool)> {
    unsafe {
        let primary = FindWindowW(w!("Shell_TrayWnd"), None)?;
        let (id, rect) = display(primary).ok_or_else(windows::core::Error::from_win32)?;
        env.displays.push(id);
        let mut selected = (primary, rect, true);
        let count = GetSystemMetrics(SM_CMONITORS);
        let settings = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced")
            .ok();
        let enabled = |name: &str| {
            settings
                .as_ref()
                .and_then(|k| k.get_value::<u32, _>(name).ok())
                .unwrap_or(1)
                != 0
        };
        env.centered = enabled("TaskbarAl");
        if count > 1 && enabled("MMTaskbarEnabled") {
            let mut previous = None;
            while let Ok(bar) = FindWindowExW(None, previous, w!("Shell_SecondaryTrayWnd"), None) {
                previous = Some(bar);
                if let Some((id, rect)) = display(bar) {
                    if !env.displays.contains(&id) {
                        env.displays.push(id);
                        if id == target {
                            selected = (bar, rect, false);
                        }
                    }
                }
            }
            env.displays[1..].sort_unstable();
            env.multiple = env.displays.len() == count as usize;
        }
        Ok(if env.multiple {
            selected
        } else {
            (primary, rect, true)
        })
    }
}

pub struct Probe(IUIAutomation);

impl Probe {
    pub fn run(f: impl FnOnce(&Self)) -> Result<()> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let previous = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let result = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                .map(|uia| f(&Self(uia)));
            CoUninitialize();
            if !previous.0.is_null() {
                SetThreadDpiAwarenessContext(previous);
            }
            result
        }
    }

    pub fn measure(&self, config: Config, env: &mut Environment) -> Result<Placement> {
        unsafe {
            env.auto_hide = auto_hide();
            let (bar, monitor, primary) = select_bar(config.monitor, env)?;
            let mut bounds = RECT::default();
            GetWindowRect(bar, &mut bounds)?;
            let screen = monitor.right - monitor.left;
            let dpi = GetDpiForWindow(bar) as i32;
            env.horizontal = bounds.right - bounds.left > bounds.bottom - bounds.top;
            let obscured = !IsWindowVisible(bar).as_bool()
                || bounds.top >= monitor.bottom - 3
                || bounds.bottom <= monitor.top + 3;
            let root = self.0.ElementFromHandle(bar)?;
            let cache = self.0.CreateCacheRequest()?;
            for property in [
                UIA_BoundingRectanglePropertyId,
                UIA_ControlTypePropertyId,
                UIA_ClassNamePropertyId,
                UIA_AutomationIdPropertyId,
            ] {
                cache.AddProperty(property)?;
            }
            let elements = root.FindAllBuildCache(
                TreeScope_Descendants,
                &self.0.CreateTrueCondition()?,
                &cache,
            )?;
            let mut frame = None;
            let mut tray = None;
            let mut start = None;
            let mut apps = None::<i32>;
            let mut spans = Vec::new();
            for i in 0..elements.Length()? {
                let el = elements.GetElement(i)?;
                let class = el.CachedClassName()?.to_string();
                if class == "Taskbar.TaskbarFrameAutomationPeer" {
                    env.supported = true;
                }
                let r = el.CachedBoundingRectangle()?;
                if r.right <= r.left
                    || r.bottom <= r.top
                    || r.bottom <= bounds.top
                    || r.top >= bounds.bottom
                    || r.left < monitor.left - 1
                    || r.right > monitor.right + 1
                    || r.bottom - r.top > bounds.bottom - bounds.top + 2
                {
                    continue;
                }

                let id = el.CachedAutomationId()?.to_string();
                if class == "Taskbar.TaskbarFrameAutomationPeer" {
                    frame = Some(r);
                }
                if class == "TrayNotifyWnd"
                    || (!primary
                        && (class == "ClockButton"
                            || class.starts_with("SystemTray.")
                            || id == "SystemTrayIcon"))
                {
                    tray = Some(tray.unwrap_or(monitor.right).min(r.left));
                }
                if id == "StartButton" {
                    start = Some(r.left);
                }
                if class.starts_with("Taskbar.TaskListButton") {
                    apps = Some(apps.unwrap_or(monitor.left).max(r.right));
                }
                let kind = el.CachedControlType()?;
                if kind == UIA_ButtonControlTypeId
                    || kind == UIA_EditControlTypeId
                    || class.starts_with("Taskbar.TaskListButton")
                    || matches!(
                        id.as_str(),
                        "WidgetsButton" | "StartButton" | "SearchButton" | "TaskViewButton"
                    )
                {
                    spans.push((r.left - monitor.left, r.right - monitor.left));
                }
            }
            if !env.supported || !env.horizontal || dpi <= 0 {
                return Ok(Placement::Desktop);
            }
            if obscured {
                return Ok(Placement::Hidden);
            }
            let (Some(frame), Some(start)) = (frame, start) else {
                return Ok(Placement::Desktop);
            };
            // 副屏可能没有固定应用和主屏的通知区域，给时钟保留安全空间。
            let tray = match tray {
                Some(x) => x,
                None if !primary => monitor.right - 120 * dpi / 96,
                None => return Ok(Placement::Desktop),
            };
            let last = match apps {
                Some(x) => x,
                None if !primary => start,
                None => return Ok(Placement::Desktop),
            };
            let height = frame.bottom - frame.top;
            if frame.bottom > monitor.bottom + 1 || frame.top < monitor.top - 1 {
                return Ok(Placement::Hidden);
            }
            env.horizontal = frame.top <= monitor.top + 1 || frame.bottom >= monitor.bottom - 1;
            if !env.horizontal
                || height < 32 * dpi / 96
                || height > 90 * dpi / 96
                || frame.left != monitor.left
                || tray > monitor.right
                || last > tray
            {
                return Ok(Placement::Desktop);
            }
            let (left, right) = region(
                &mut spans,
                start - monitor.left,
                last - monitor.left,
                tray - monitor.left,
                env.centered && config.side == Side::Left,
            );
            let Some((x, width)) = fit(left, right, dpi, config) else {
                return Ok(Placement::Desktop);
            };
            let light = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
                .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
                .and_then(|k| k.get_value::<u32, _>("SystemUsesLightTheme"))
                .unwrap_or(0)
                != 0;
            Ok(Placement::Dock(Slot {
                x: x + monitor.left,
                origin: (monitor.left, monitor.top),
                bar: bar.0 as isize,
                y: frame.top,
                width,
                height,
                dpi,
                screen,
                light,
            }))
        }
    }
}

pub fn menu_active(slot: Slot) -> bool {
    unsafe {
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        IsWindow(Some(HWND(slot.bar as _))).as_bool()
            && GetGUIThreadInfo(0, &mut info).is_ok()
            && info.flags.0 & (GUI_INMENUMODE.0 | GUI_POPUPMENUMODE.0) != 0
    }
}

// 与窗口同一 UI 线程的进程外事件通知，避免等到下一轮 UIA 探测才恢复层级。
struct LayerWatch {
    hook: HWINEVENTHOOK,
    window: HWND,
    bar: isize,
}
impl Drop for LayerWatch {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWinEvent(self.hook);
        }
    }
}
thread_local! {
    static WATCH: std::cell::RefCell<Option<LayerWatch>> = const {std::cell::RefCell::new(None)};
}
unsafe extern "system" fn on_shell_event(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let _ = WATCH.try_with(|state| {
        if let Ok(watch) = state.try_borrow() {
            if let Some(w) = watch.as_ref() {
                keep_above_bar(w.window, w.bar);
            }
        }
    });
}

pub fn watch_layer(window: Option<HWND>, slot: Option<Slot>) {
    WATCH.with(|state| {
        let mut watch = state.borrow_mut();
        let (Some(hwnd), Some(slot)) = (window, slot) else {
            *watch = None;
            return;
        };
        if let Some(w) = watch.as_mut() {
            w.window = hwnd;
            w.bar = slot.bar;
        } else {
            let hook = unsafe {
                SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_MENUPOPUPSTART,
                    None,
                    Some(on_shell_event),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                )
            };
            if !hook.0.is_null() {
                *watch = Some(LayerWatch {
                    hook,
                    window: hwnd,
                    bar: slot.bar,
                });
            }
        }
    });
}

// 激活任务栏时 Explorer 会重排置顶窗口。仅在它确实盖住歌词时恢复层级。
pub fn keep_above_bar(hwnd: HWND, bar: isize) {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return;
        }
        let foreground = GetForegroundWindow();
        let mut current = hwnd;
        for _ in 0..128 {
            let Ok(prev) = GetWindow(current, GW_HWNDPREV) else {
                break;
            };
            if prev.0 as isize == bar || (prev == foreground && shell_surface(prev)) {
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                );
                break;
            }
            current = prev;
        }
    }
}

// 开始、搜索、快速设置等面板可能使用覆盖整屏的透明宿主。
fn shell_surface(hwnd: HWND) -> bool {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(path.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        result.is_ok()
            && matches!(
                String::from_utf16_lossy(&path[..len as usize])
                    .to_ascii_lowercase()
                    .rsplit('\\')
                    .next(),
                Some(
                    "explorer.exe"
                        | "startmenuexperiencehost.exe"
                        | "searchhost.exe"
                        | "shellexperiencehost.exe"
                        | "shellhost.exe"
                        | "widgets.exe"
                        | "textinputhost.exe"
                )
            )
    }
}

fn covers_screen(client: RECT, monitor: RECT) -> bool {
    client.left <= monitor.left
        && client.top <= monitor.top
        && client.right >= monitor.right
        && client.bottom >= monitor.bottom
}

// 用客户区排除普通最大化窗口的不可见边框，并兼容横跨多块屏幕的截图覆盖层。
pub fn fullscreen(target: isize) -> Option<bool> {
    use windows::Win32::{Foundation::POINT, Graphics::Gdi::ClientToScreen};
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let (_, monitor) = display(HWND(target as _))?;
        let mut name = [0; 128];
        let n = GetClassNameW(hwnd, &mut name) as usize;
        if matches!(
            String::from_utf16_lossy(&name[..n]).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "#32768"
        ) {
            return Some(false);
        }
        let mut client = RECT::default();
        let mut origin = POINT::default();
        GetClientRect(hwnd, &mut client).ok()?;
        if !ClientToScreen(hwnd, &mut origin).as_bool() {
            return None;
        }
        client.left += origin.x;
        client.top += origin.y;
        client.right += origin.x;
        client.bottom += origin.y;
        Some(covers_screen(client, monitor) && !shell_surface(hwnd))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn screenshot_overlay_and_maximized_client_are_distinct() {
        let monitor = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        assert!(covers_screen(monitor, monitor));
        assert!(covers_screen(
            RECT {
                right: 1920,
                ..monitor
            },
            monitor
        ));
        assert!(!covers_screen(
            RECT {
                bottom: 1032,
                ..monitor
            },
            monitor
        ));
        assert!(!covers_screen(
            RECT {
                left: 0,
                right: 1920,
                ..monitor
            },
            monitor
        ));
    }
    #[test]
    fn placement_avoids_widgets_apps_and_notification_area() {
        let mut spans = [(8, 198), (570, 736), (736, 1341)];
        assert_eq!(region(&mut spans, 570, 1341, 1414, true), (198, 570));
        assert_eq!(region(&mut spans, 570, 1341, 1414, false), (1341, 1414));
        assert_eq!(
            region(&mut [(0, 800), (1200, 1370)], 0, 800, 1400, false),
            (800, 1200)
        );
        let mut c = Config::default();
        assert_eq!(fit(198, 570, 120, c), Some((208, 352)));
        c.width = 420;
        assert_eq!(fit(198, 570, 120, c), Some((208, 352)));
        assert_eq!(fit(1341, 1414, 120, c), None);
        c.width = 160;
        assert_eq!(fit(198, 570, 120, c), Some((284, 200)));
        c.panel = Align::Right;
        assert_eq!(fit(198, 570, 120, c), Some((360, 200)));
    }
    #[test]
    #[ignore = "需要交互式 Windows 11 桌面"]
    fn inspect_live_taskbar() {
        Probe::run(|p| {
            for width in [180, 260, 320, 420] {
                let result = p
                    .measure(
                        Config {
                            width,
                            ..Config::default()
                        },
                        &mut Environment::default(),
                    )
                    .unwrap();
                std::println!("{width} DIP: {result:?}");
            }
        })
        .unwrap();
    }
}
