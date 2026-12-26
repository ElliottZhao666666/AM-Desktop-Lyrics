//! 只读探测 Explorer 主任务栏。所有 UIA 对象仅在专用 MTA 线程上创建和释放。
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

// 只允许完整宽度落在连续空隙中。包含天气、搜索框和溢出按钮的所有区间均不可用。
fn gap(right: i32, spans: &mut [(i32, i32)], width: i32, margin: i32) -> Option<i32> {
    spans.sort_unstable();
    let mut left = 0;
    for &(start, end) in spans.iter().chain(std::iter::once(&(right, right))) {
        let start = start.min(right);
        if start - left >= width + 2 * margin {
            return Some(left + (start - left - width) / 2);
        }
        left = left.max(end);
    }
    None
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

    pub fn measure(&self, logical_width: i32) -> Result<Placement> {
        unsafe {
            let bar = FindWindowW(w!("Shell_TrayWnd"), None)?;
            let mut bounds = RECT::default();
            GetWindowRect(bar, &mut bounds)?;
            let screen = GetSystemMetrics(SM_CXSCREEN);
            let bottom = GetSystemMetrics(SM_CYSCREEN);
            let dpi = GetDpiForWindow(bar) as i32;
            if dpi <= 0 || bounds.right - bounds.left < bounds.bottom - bounds.top {
                return Ok(Placement::Desktop);
            }
            if !IsWindowVisible(bar).as_bool()
                || bounds.top >= bottom - 3
                || bounds.bottom <= 3
                || fullscreen(screen, bottom)
            {
                return Ok(Placement::Hidden);
            }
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
            let mut start = false;
            let mut apps = false;
            let mut spans = Vec::new();
            for i in 0..elements.Length()? {
                let el = elements.GetElement(i)?;
                let r = el.CachedBoundingRectangle()?;
                if r.right <= r.left
                    || r.bottom <= r.top
                    || r.bottom <= bounds.top
                    || r.top >= bounds.bottom
                {
                    continue;
                }
                let class = el.CachedClassName()?.to_string();
                let id = el.CachedAutomationId()?.to_string();
                if class == "Taskbar.TaskbarFrameAutomationPeer" {
                    frame = Some(r);
                }
                if class == "TrayNotifyWnd" {
                    tray = Some(r.left);
                }
                start |= id == "StartButton";
                apps |= class.starts_with("Taskbar.TaskListButton");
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
            let (Some(frame), Some(right), true) = (frame, tray, start && apps) else {
                return Ok(Placement::Desktop);
            };
            let height = frame.bottom - frame.top;
            if frame.bottom > bottom + 1 || frame.top < -1 {
                return Ok(Placement::Hidden);
            }
            if height < 32 * dpi / 96 || height > 90 * dpi / 96 || frame.left != 0 || right > screen
            {
                return Ok(Placement::Desktop);
            }
            let width = logical_width * dpi / 96;
            let Some(x) = gap(right, &mut spans, width, 10 * dpi / 96) else {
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
        let mut centered = [(570, 736), (736, 1341), (8, 198)];
        assert_eq!(gap(1414, &mut centered, 325, 12), Some(221));
        assert_eq!(gap(1414, &mut centered, 400, 12), None);
        assert_eq!(
            gap(1400, &mut [(0, 600), (500, 880), (1200, 1300)], 260, 10),
            Some(910)
        );
        assert_eq!(gap(1400, &mut [(0, 1100), (1200, 1400)], 260, 10), None);
        assert_eq!(gap(1400, &mut [(210, 900)], 260, 10), Some(1020));
    }
    #[test]
    #[ignore = "需要交互式 Windows 11 桌面"]
    fn inspect_live_taskbar() {
        Probe::run(|p| {
            for width in [180, 260, 320, 420] {
                let result = p.measure(width).unwrap();
                std::println!("{width} DIP: {result:?}");
            }
        })
        .unwrap();
    }
}
