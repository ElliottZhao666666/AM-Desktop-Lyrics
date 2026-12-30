//! 只读探测 Explorer 主任务栏。所有 UIA 对象仅在专用 MTA 线程上创建和释放。
use super::{Align, Config, Side};
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::RECT,
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_MULTITHREADED,
        },
        UI::{
            Accessibility::*,
            HiDpi::{
                GetDpiForWindow, SetThreadDpiAwarenessContext,
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            },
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
    pub light: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Dock(Slot),
    Hidden,
    Desktop,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Environment {
    pub supported: bool,
    pub horizontal: bool,
    pub centered: bool,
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
            let bar = FindWindowW(w!("Shell_TrayWnd"), None)?;
            let mut bounds = RECT::default();
            GetWindowRect(bar, &mut bounds)?;
            let screen = GetSystemMetrics(SM_CXSCREEN);
            let bottom = GetSystemMetrics(SM_CYSCREEN);
            let dpi = GetDpiForWindow(bar) as i32;
            env.horizontal = bounds.right - bounds.left > bounds.bottom - bounds.top;
            env.centered = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
                .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced")
                .and_then(|k| k.get_value::<u32, _>("TaskbarAl"))
                .unwrap_or(1)
                != 0;
            let obscured = !IsWindowVisible(bar).as_bool()
                || bounds.top >= bottom - 3
                || bounds.bottom <= 3
                || fullscreen(screen, bottom);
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
                {
                    continue;
                }

                let id = el.CachedAutomationId()?.to_string();
                if class == "Taskbar.TaskbarFrameAutomationPeer" {
                    frame = Some(r);
                }
                if class == "TrayNotifyWnd" {
                    tray = Some(r.left);
                }
                if id == "StartButton" {
                    start = Some(r.left);
                }
                if class.starts_with("Taskbar.TaskListButton") {
                    apps = Some(apps.unwrap_or(0).max(r.right));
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
                    spans.push((r.left, r.right));
                }
            }
            if !env.supported || !env.horizontal || dpi <= 0 {
                return Ok(Placement::Desktop);
            }
            if obscured {
                return Ok(Placement::Hidden);
            }
            let (Some(frame), Some(tray), Some(start), Some(last)) = (frame, tray, start, apps)
            else {
                return Ok(Placement::Desktop);
            };
            let height = frame.bottom - frame.top;
            if frame.bottom > bottom + 1 || frame.top < -1 {
                return Ok(Placement::Hidden);
            }
            env.horizontal = frame.top <= 1 || frame.bottom >= bottom - 1;
            if !env.horizontal
                || height < 32 * dpi / 96
                || height > 90 * dpi / 96
                || frame.left != 0
                || tray > screen
                || last > tray
            {
                return Ok(Placement::Desktop);
            }
            let (left, right) = region(
                &mut spans,
                start,
                last,
                tray,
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
                x,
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

// 激活任务栏时 Explorer 会重排置顶窗口。仅在它确实盖住歌词时恢复层级。
pub fn keep_above_bar(window: &tauri::WebviewWindow) {
    unsafe {
        let (Ok(hwnd), Ok(bar)) = (window.hwnd(), FindWindowW(w!("Shell_TrayWnd"), None)) else {
            return;
        };
        if !IsWindowVisible(hwnd).as_bool() {
            return;
        }
        let mut current = hwnd;
        for _ in 0..128 {
            let Ok(prev) = GetWindow(current, GW_HWNDPREV) else {
                break;
            };
            if prev == bar {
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

fn fullscreen(width: i32, height: i32) -> bool {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut r = RECT::default();
        let mut name = [0; 128];
        let n = GetClassNameW(hwnd, &mut name) as usize;
        !matches!(
            String::from_utf16_lossy(&name[..n]).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd"
        ) && !IsZoomed(hwnd).as_bool()
            && GetWindowRect(hwnd, &mut r).is_ok()
            && r.left <= 0
            && r.top <= 0
            && r.right >= width
            && r.bottom >= height
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
