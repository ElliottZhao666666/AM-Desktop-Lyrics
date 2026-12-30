//! 全局快捷键的配置、实际注册状态与共享操作入口。
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    ToggleVisibility,
    ToggleLock,
    ToggleTaskbar,
    LyricsEarlier,
    LyricsLater,
    ToggleTranslation,
    TogglePronunciation,
    OpenSettings,
    RefetchLyrics,
    PlayPause,
    PrevTrack,
    NextTrack,
}
impl Action {
    pub const ALL: [Self; 12] = [
        Self::ToggleVisibility,
        Self::ToggleLock,
        Self::ToggleTaskbar,
        Self::LyricsEarlier,
        Self::LyricsLater,
        Self::ToggleTranslation,
        Self::TogglePronunciation,
        Self::OpenSettings,
        Self::RefetchLyrics,
        Self::PlayPause,
        Self::PrevTrack,
        Self::NextTrack,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::ToggleVisibility => "显示/隐藏歌词面板",
            Self::ToggleLock => "锁定/解锁面板",
            Self::ToggleTaskbar => "切换任务栏歌词",
            Self::LyricsEarlier => "歌词提前 500ms",
            Self::LyricsLater => "歌词延后 500ms",
            Self::ToggleTranslation => "歌词翻译",
            Self::TogglePronunciation => "歌词注音",
            Self::OpenSettings => "打开设置",
            Self::RefetchLyrics => "重新获取歌词",
            Self::PlayPause => "播放/暂停",
            Self::PrevTrack => "上一曲",
            Self::NextTrack => "下一曲",
        }
    }
    fn default_key(self) -> &'static str {
        match self {
            Self::ToggleVisibility => "Ctrl+Alt+L",
            Self::ToggleLock => "Ctrl+Alt+K",
            Self::ToggleTaskbar => "Ctrl+Alt+T",
            _ => "",
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    pub action: Action,
    pub enabled: bool,
    pub shortcut: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub bindings: Vec<Binding>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: false,
            bindings: Action::ALL
                .into_iter()
                .map(|action| Binding {
                    action,
                    enabled: false,
                    shortcut: action.default_key().into(),
                })
                .collect(),
        }
    }
}
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub config: Config,
    pub active: BTreeMap<Action, String>,
    pub errors: BTreeMap<Action, String>,
    pub revision: u64,
}
#[derive(Default)]
pub struct Runtime {
    status: Mutex<Status>,
    gate: tokio::sync::Mutex<()>,
    changing: AtomicBool,
    stopping: AtomicBool,
    capture: Mutex<Option<Capture>>,
    pressed: Mutex<HashSet<u32>>,
    refetching: AtomicBool,
}
struct Capture {
    session_id: String,
    until: Instant,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CapturedShortcut<'a> {
    session_id: &'a str,
    shortcut: &'a str,
}
#[derive(Clone)]
struct Entry {
    action: Action,
    text: String,
    key: Shortcut,
}
fn normalize(config: Config) -> Result<Config, String> {
    let mut bindings = BTreeMap::new();
    for mut b in config.bindings {
        b.shortcut = b.shortcut.trim().to_string();
        if bindings.insert(b.action, b).is_some() {
            return Err("同一操作不能重复配置".into());
        }
    }
    Ok(Config {
        enabled: config.enabled,
        bindings: Action::ALL
            .into_iter()
            .map(|action| {
                bindings.remove(&action).unwrap_or(Binding {
                    action,
                    enabled: false,
                    shortcut: action.default_key().into(),
                })
            })
            .collect(),
    })
}
fn plan(config: &Config) -> Result<Vec<Entry>, String> {
    let mut result = Vec::new();
    let mut ids = HashSet::new();
    for b in &config.bindings {
        if !config.enabled || !b.enabled {
            continue;
        }
        if b.shortcut.is_empty() {
            return Err(format!("请为“{}”设置组合键", b.action.label()));
        }
        let key: Shortcut = b
            .shortcut
            .parse()
            .map_err(|_| format!("“{}”的组合键无效", b.action.label()))?;
        let parts: Vec<_> = b
            .shortcut
            .split('+')
            .map(|s| s.trim().to_ascii_lowercase())
            .collect();
        if parts.iter().any(|p| {
            matches!(
                p.as_str(),
                "super" | "meta" | "win" | "command" | "cmd" | "f12"
            )
        }) || !parts
            .iter()
            .any(|p| matches!(p.as_str(), "ctrl" | "control" | "alt"))
        {
            return Err(format!(
                "“{}”请使用含 Ctrl 或 Alt 的组合键，避开 Windows 键和 F12",
                b.action.label()
            ));
        }
        if !ids.insert(key.id()) {
            return Err(format!(
                "“{}”的组合键与其他已启用操作重复",
                b.action.label()
            ));
        }
        result.push(Entry {
            action: b.action,
            text: b.shortcut.clone(),
            key,
        });
    }
    Ok(result)
}
trait Registry {
    fn register(&self, key: Shortcut) -> Result<(), String>;
    fn unregister(&self, key: Shortcut) -> Result<(), String>;
}
struct Native<'a>(&'a AppHandle);
impl Registry for Native<'_> {
    fn register(&self, key: Shortcut) -> Result<(), String> {
        self.0
            .global_shortcut()
            .register(key)
            .map_err(|e| e.to_string())
    }
    fn unregister(&self, key: Shortcut) -> Result<(), String> {
        self.0
            .global_shortcut()
            .unregister(key)
            .map_err(|e| e.to_string())
    }
}
// 交换两个操作的键位无需重新注册；新键全部取得后才释放旧键。
fn replace(
    registry: &impl Registry,
    old: &[Entry],
    new: &[Entry],
    persist: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let mut added: Vec<Shortcut> = Vec::new();
    let mut removed: Vec<Shortcut> = Vec::new();
    let attempt = (|| {
        for entry in new
            .iter()
            .filter(|e| !old.iter().any(|o| o.key.id() == e.key.id()))
        {
            registry.register(entry.key).map_err(|e| {
                format!(
                    "{}：{} 注册失败（可能已被占用）：{e}",
                    entry.action.label(),
                    entry.text
                )
            })?;
            added.push(entry.key);
        }
        for entry in old
            .iter()
            .filter(|e| !new.iter().any(|n| n.key.id() == e.key.id()))
        {
            registry.unregister(entry.key)?;
            removed.push(entry.key);
        }
        persist()
    })();
    if let Err(error) = attempt {
        let mut rollback = Vec::new();
        for key in &added {
            if let Err(e) = registry.unregister(*key) {
                rollback.push(e);
            }
        }
        for key in &removed {
            if let Err(e) = registry.register(*key) {
                rollback.push(e);
            }
        }
        return Err(if rollback.is_empty() {
            error
        } else {
            format!("{error}；恢复部分旧快捷键失败：{}", rollback.join("；"))
        });
    }
    Ok(())
}
fn registered_plan(status: &Status) -> Vec<Entry> {
    status
        .active
        .iter()
        .filter_map(|(&action, text)| {
            text.parse().ok().map(|key| Entry {
                action,
                text: text.clone(),
                key,
            })
        })
        .collect()
}

fn actual_bindings(
    preferred: &[Entry],
    fallback: &[Entry],
    registered: impl Fn(Shortcut) -> bool,
) -> BTreeMap<Action, String> {
    let mut keys = HashSet::new();
    let mut actions = BTreeMap::new();
    for entry in preferred.iter().chain(fallback) {
        if registered(entry.key)
            && !actions.contains_key(&entry.action)
            && keys.insert(entry.key.id())
        {
            actions.insert(entry.action, entry.text.clone());
        }
    }
    actions
}
pub fn snapshot(app: &AppHandle) -> Status {
    app.state::<Runtime>()
        .status
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}
fn notify(app: &AppHandle) {
    let status = snapshot(app);
    if let Some(tray) = app.try_state::<TrayItems>() {
        tray.update(&status);
    }
    if let Some(lock) = app.try_state::<crate::WindowLockState>() {
        let text = status
            .active
            .get(&Action::ToggleLock)
            .map(|key| format!("锁定窗口\t{}", display_shortcut(key)))
            .unwrap_or_else(|| "锁定窗口".into());
        let _ = lock.menu_item.set_text(text);
    }
    #[cfg(windows)]
    if let Some(bar) = app.try_state::<crate::taskbar::Menu>() {
        let label = status
            .active
            .get(&Action::ToggleTaskbar)
            .map(|key| format!("任务栏歌词\t{}", display_shortcut(key)))
            .unwrap_or_else(|| "任务栏歌词".into());
        let _ = bar.0.set_text(label);
    }
    let _ = app.emit("shortcuts-changed", &status);
}
pub struct TrayItems {
    pub visibility: tauri::menu::MenuItem<tauri::Wry>,
    pub settings: tauri::menu::MenuItem<tauri::Wry>,
}
impl TrayItems {
    fn update(&self, status: &Status) {
        let text = |base: &str, action| match status.active.get(&action) {
            Some(key) => format!("{base}\t{}", display_shortcut(key)),
            None => base.to_string(),
        };
        // 只绘制菜单右侧提示，不再为菜单额外注册 accelerator。
        let _ = self
            .visibility
            .set_text(text("显示/隐藏歌词面板", Action::ToggleVisibility));
        let _ = self.settings.set_text(text("设置", Action::OpenSettings));
    }
}
fn display_shortcut(value: &str) -> String {
    value
        .split('+')
        .map(|key| {
            let key = key.trim();
            let key = key
                .strip_prefix("Key")
                .or_else(|| key.strip_prefix("Digit"))
                .or_else(|| key.strip_prefix("Arrow"))
                .unwrap_or(key);
            match key {
                "Control" => "Ctrl",
                "Equal" => "=",
                "Minus" => "-",
                "Comma" => ",",
                "Period" => ".",
                "Semicolon" => ";",
                "Slash" => "/",
                "Backquote" => "`",
                "BracketLeft" => "[",
                "BracketRight" => "]",
                "Backslash" => "\\",
                "Quote" => "'",
                other => other,
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}
pub fn initialize(app: &AppHandle) {
    // WebView 首次查询可能早于 setup 完成，版本号隔离迟到的默认快照。
    let mut status = Status {
        revision: 1,
        ..Status::default()
    };
    match crate::settings_store::read()
        .and_then(|root| {
            serde_json::from_value(
                root.get("shortcuts")
                    .cloned()
                    .unwrap_or_else(|| serde_json::to_value(Config::default()).unwrap()),
            )
            .map_err(|e| e.to_string())
        })
        .and_then(normalize)
    {
        Ok(config) => status.config = config,
        Err(error) => {
            eprintln!("[快捷键] 读取配置失败：{error}");
            status.errors.insert(Action::ToggleVisibility, error);
        }
    }
    match plan(&status.config) {
        Ok(entries) => {
            for e in entries {
                match Native(app).register(e.key) {
                    Ok(()) => {
                        status.active.insert(e.action, e.text);
                    }
                    Err(error) => {
                        status
                            .errors
                            .insert(e.action, format!("注册失败（可能已被占用）：{error}"));
                    }
                }
            }
        }
        Err(error) => {
            status.errors.insert(Action::ToggleVisibility, error);
        }
    }
    *app.state::<Runtime>().status.lock().unwrap() = status;
    notify(app);
}
#[tauri::command]
pub fn get_shortcuts(app: AppHandle) -> Status {
    snapshot(&app)
}
#[tauri::command]
pub async fn save_shortcuts(app: AppHandle, config: Config) -> Result<Status, String> {
    let state = app.state::<Runtime>();
    let _gate = state.gate.lock().await;
    let config = normalize(config)?;
    let new = plan(&config)?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let ui = app.clone();
    // 与退出注销排在同一 UI 队列，退出后不再出现迟到的注册。
    app.run_on_main_thread(move || {
        let _ = tx.send(apply_config(&ui, config, new));
    })
    .map_err(|error| error.to_string())?;
    rx.await.map_err(|error| error.to_string())?
}

fn apply_config(app: &AppHandle, config: Config, new: Vec<Entry>) -> Result<Status, String> {
    let state = app.state::<Runtime>();
    if state.stopping.load(Ordering::SeqCst) {
        return Err("软件正在退出，无法应用快捷键".into());
    }
    let old = registered_plan(&snapshot(&app));
    state.changing.store(true, Ordering::SeqCst);
    let result = replace(&Native(&app), &old, &new, || {
        let value = serde_json::to_value(&config).map_err(|e| e.to_string())?;
        crate::settings_store::update(|root| {
            root.insert("shortcuts".into(), value);
        })
    });
    let mut status = snapshot(&app);
    if result.is_ok() {
        status.config = config;
        status.errors.clear();
    }
    // 注册失败或回滚失败都按实际注册结果发布，不能把配置当作已生效状态。
    status.active = if result.is_ok() {
        actual_bindings(&new, &[], |key| app.global_shortcut().is_registered(key))
    } else {
        // 失败时旧键仍属于旧操作；不能让新方案用同一键覆盖旧操作。
        actual_bindings(&old, &new, |key| app.global_shortcut().is_registered(key))
    };
    if let Err(error) = &result {
        eprintln!("[快捷键] 保存失败：{error}");
    }
    status.revision += 1;
    *state.status.lock().unwrap() = status;
    state.pressed.lock().unwrap().clear();
    state.changing.store(false, Ordering::SeqCst);
    notify(&app);
    result.map(|_| snapshot(&app))
}

pub fn shutdown(app: &AppHandle) {
    let Some(state) = app.try_state::<Runtime>() else {
        return;
    };
    if state.stopping.swap(true, Ordering::SeqCst) {
        return;
    }
    state.changing.store(true, Ordering::SeqCst);
    *state.capture.lock().unwrap() = None;
    state.pressed.lock().unwrap().clear();
    // 逐项尝试，某一项注销失败也继续释放其余组合键。
    for entry in registered_plan(&snapshot(app)) {
        if let Err(error) = Native(app).unregister(entry.key) {
            eprintln!("[快捷键] 退出时注销 {} 失败：{error}", entry.text);
        }
    }
    // 同时回收保存失败时可能留下、但未进入活动映射的注册。
    if let Err(error) = app.global_shortcut().unregister_all() {
        eprintln!("[快捷键] 退出时清理剩余注册失败：{error}");
    }
    state.status.lock().unwrap().active.clear();
    println!("[快捷键] 已注销全部全局快捷键");
}
#[tauri::command]
pub fn set_shortcut_capture(
    app: AppHandle,
    window: tauri::WebviewWindow,
    enabled: bool,
    session_id: String,
) -> Result<(), String> {
    if window.label() != "settings" {
        return Err("只允许在设置中录入快捷键".into());
    }
    if app.state::<Runtime>().stopping.load(Ordering::SeqCst) {
        return Err("软件正在退出".into());
    }
    let state = app.state::<Runtime>();
    let mut capture = state.capture.lock().unwrap();
    if enabled {
        *capture = Some(Capture {
            session_id,
            until: Instant::now() + Duration::from_secs(30),
        });
    } else if capture
        .as_ref()
        .is_some_and(|value| value.session_id == session_id)
    {
        *capture = None;
    }
    Ok(())
}
pub fn handle(app: &AppHandle, key: &Shortcut, event: tauri_plugin_global_shortcut::ShortcutEvent) {
    let Some(state) = app.try_state::<Runtime>() else {
        return;
    };
    if state.stopping.load(Ordering::SeqCst) || state.changing.load(Ordering::SeqCst) {
        return;
    }
    // Windows 的 MOD_NOREPEAT 已抑制长按连发。其 Released 由轮询补发，
    // 不能再用它去阻挡快速的第二次独立按下，否则会吞键。
    #[cfg(not(windows))]
    {
        let mut pressed = state.pressed.lock().unwrap();
        if event.state == ShortcutState::Released {
            pressed.remove(&key.id());
            return;
        }
        if !pressed.insert(key.id()) {
            return;
        }
        drop(pressed);
    }
    if event.state != ShortcutState::Pressed {
        return;
    }
    let status = snapshot(app);
    let Some((&action, text)) = status
        .active
        .iter()
        .find(|(_, text)| text.parse::<Shortcut>().is_ok_and(|s| s.id() == key.id()))
    else {
        return;
    };
    let captured_session = state
        .capture
        .lock()
        .unwrap()
        .as_ref()
        .filter(|capture| Instant::now() < capture.until)
        .map(|capture| capture.session_id.clone());
    if let Some(session_id) = captured_session.filter(|_| {
        app.get_webview_window("settings").is_some_and(|window| {
            window.is_visible().unwrap_or(false) && window.is_focused().unwrap_or(false)
        })
    }) {
        let _ = app.emit_to(
            "settings",
            "shortcut-captured",
            CapturedShortcut {
                session_id: &session_id,
                shortcut: text,
            },
        );
        return;
    }
    let app = app.clone();
    println!("[快捷键] 执行：{}", action.label());
    tauri::async_runtime::spawn(async move {
        if let Err(error) = execute_action(app.clone(), action).await {
            eprintln!("[快捷键] {}失败：{error}", action.label());
            let _ = app.emit_to(
                "settings",
                "shortcut-action-error",
                format!("{}失败：{error}", action.label()),
            );
        }
    });
}
#[tauri::command]
pub async fn execute_action(app: AppHandle, action: Action) -> Result<(), String> {
    if app.state::<Runtime>().stopping.load(Ordering::SeqCst) {
        return Err("软件正在退出".into());
    }
    match action {
        // 在主歌词窗口复用控制条的同一切换入口，保留可用性、互斥及会话记忆。
        Action::ToggleTranslation | Action::TogglePronunciation => app
            .emit_to(
                "main",
                "lyrics-auxiliary-toggle",
                if action == Action::ToggleTranslation {
                    "translation"
                } else {
                    "pronunciation"
                },
            )
            .map_err(|error| error.to_string()),
        Action::PlayPause => crate::media::smtc::play_pause().await,
        Action::PrevTrack => crate::media::smtc::prev_track().await,
        Action::NextTrack => crate::media::smtc::next_track().await,
        Action::RefetchLyrics => {
            let state = app.state::<Runtime>();
            if state.refetching.swap(true, Ordering::SeqCst) {
                return Err("正在重新获取歌词，请稍候".into());
            }
            struct Reset<'a>(&'a AtomicBool);
            impl Drop for Reset<'_> {
                fn drop(&mut self) {
                    self.0.store(false, Ordering::SeqCst);
                }
            }
            let _reset = Reset(&state.refetching);
            let track = crate::playback::snapshot()?.media.track;
            crate::lyrics::provider::refetch_lyrics(
                app.clone(),
                track,
                crate::lyrics::provider::LyricsRefetchSource::All,
            )
            .await
            .map(|_| ())
        }
        _ => {
            let (tx, rx) = tokio::sync::oneshot::channel();
            let ui = app.clone();
            app.run_on_main_thread(move || {
                if ui.state::<Runtime>().stopping.load(Ordering::SeqCst) {
                    let _ = tx.send(Err("软件正在退出".into()));
                    return;
                }
                let _ = tx.send(match action {
                    Action::ToggleVisibility => crate::toggle_lyrics_visibility(&ui),
                    #[cfg(windows)]
                    Action::ToggleTaskbar => crate::taskbar::toggle(&ui),
                    Action::ToggleLock => {
                        let s = ui.state::<crate::WindowLockState>();
                        crate::apply_window_lock(&ui, &s, !s.locked.load(Ordering::SeqCst))
                            .map(|_| ())
                    }
                    Action::LyricsEarlier | Action::LyricsLater => {
                        crate::adjust_runtime_lyrics_time_offset(
                            ui.clone(),
                            if action == Action::LyricsEarlier {
                                -500
                            } else {
                                500
                            },
                        )
                        .map(|_| ())
                    }
                    Action::OpenSettings => crate::open_settings(ui),
                    _ => Ok(()),
                });
            })
            .map_err(|e| e.to_string())?;
            rx.await.map_err(|e| e.to_string())?
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    #[derive(Default)]
    struct Fake {
        keys: RefCell<HashSet<u32>>,
        occupied: RefCell<HashSet<u32>>,
    }
    impl Registry for Fake {
        fn register(&self, k: Shortcut) -> Result<(), String> {
            if self.occupied.borrow().contains(&k.id()) {
                return Err("occupied".into());
            }
            self.keys.borrow_mut().insert(k.id());
            Ok(())
        }
        fn unregister(&self, k: Shortcut) -> Result<(), String> {
            self.keys.borrow_mut().remove(&k.id());
            Ok(())
        }
    }
    fn enabled() -> Config {
        let mut c = Config::default();
        c.enabled = true;
        c.bindings[0].enabled = true;
        c
    }
    #[test]
    fn defaults_and_two_switches_control_registration() {
        let c: Config = serde_json::from_str("{}").unwrap();
        assert!(!c.enabled);
        assert!(plan(&normalize(c).unwrap()).unwrap().is_empty());
        let mut c = enabled();
        assert_eq!(plan(&c).unwrap().len(), 1);
        c.enabled = false;
        assert!(plan(&c).unwrap().is_empty());
        assert_eq!(
            serde_json::from_value::<Config>(serde_json::to_value(Config::default()).unwrap())
                .unwrap(),
            Config::default()
        );
    }
    #[test]
    fn legacy_configuration_adds_disabled_auxiliary_actions_before_settings() {
        let mut legacy = Config::default();
        legacy.bindings.retain(|binding| {
            !matches!(
                binding.action,
                Action::ToggleTaskbar | Action::ToggleTranslation | Action::TogglePronunciation
            )
        });
        let normalized = normalize(legacy).unwrap();
        assert_eq!(normalized.bindings.len(), 12);
        assert!(!normalized.bindings[2].enabled);
        assert_eq!(normalized.bindings[2].shortcut, "Ctrl+Alt+T");
        assert_eq!(normalized.bindings[5].action, Action::ToggleTranslation);
        assert_eq!(normalized.bindings[6].action, Action::TogglePronunciation);
        assert_eq!(normalized.bindings[7].action, Action::OpenSettings);
        for binding in &normalized.bindings[5..7] {
            assert!(!binding.enabled);
            assert!(binding.shortcut.is_empty());
        }
        let serialized = serde_json::to_value(&normalized).unwrap();
        assert_eq!(serialized["bindings"][5]["action"], "toggleTranslation");
        assert_eq!(serialized["bindings"][6]["action"], "togglePronunciation");
    }
    #[test]
    fn duplicate_aliases_and_missing_or_reserved_keys_are_rejected() {
        let mut c = enabled();
        c.bindings[1].enabled = true;
        c.bindings[1].shortcut = "Alt+Control+L".into();
        assert!(plan(&c).is_err());
        for key in ["", "F12", "Super+L", "L"] {
            c.bindings[0].shortcut = key.into();
            assert!(plan(&c).is_err());
        }
    }
    #[test]
    fn conflict_and_disk_failure_preserve_old_bindings() {
        let r = Fake::default();
        let old = plan(&enabled()).unwrap();
        r.register(old[0].key).unwrap();
        let mut c = enabled();
        c.bindings[0].shortcut = "Ctrl+Alt+J".into();
        let new = plan(&c).unwrap();
        r.occupied.borrow_mut().insert(new[0].key.id());
        assert!(replace(&r, &old, &new, || Ok(())).is_err());
        assert_eq!(*r.keys.borrow(), HashSet::from([old[0].key.id()]));
        r.occupied.borrow_mut().clear();
        assert!(replace(&r, &old, &new, || Err("disk".into())).is_err());
        assert_eq!(*r.keys.borrow(), HashSet::from([old[0].key.id()]));
        replace(&r, &old, &new, || Ok(())).unwrap();
        assert_eq!(*r.keys.borrow(), HashSet::from([new[0].key.id()]));
    }
    #[test]
    fn exchanging_actions_does_not_release_owned_keys() {
        let r = Fake::default();
        let mut c = enabled();
        c.bindings[1].enabled = true;
        let old = plan(&c).unwrap();
        for e in &old {
            r.register(e.key).unwrap();
        }
        let key = c.bindings[0].shortcut.clone();
        c.bindings[0].shortcut = c.bindings[1].shortcut.clone();
        c.bindings[1].shortcut = key;
        replace(&r, &old, &plan(&c).unwrap(), || Ok(())).unwrap();
        assert_eq!(r.keys.borrow().len(), 2);
    }

    #[test]
    fn failed_reassignment_keeps_old_action_and_one_action_per_key() {
        let registry = Fake::default();
        let mut config = Config::default();
        config.enabled = true;
        config.bindings[1].enabled = true;
        let old = plan(&config).unwrap();
        registry.register(old[0].key).unwrap();
        config.bindings[0].enabled = true;
        config.bindings[0].shortcut = old[0].text.clone();
        config.bindings[1].shortcut = "Ctrl+Alt+J".into();
        let new = plan(&config).unwrap();
        registry.occupied.borrow_mut().insert(new[1].key.id());
        assert!(replace(&registry, &old, &new, || Ok(())).is_err());
        let actual = actual_bindings(&old, &new, |key| registry.keys.borrow().contains(&key.id()));
        assert_eq!(actual.len(), 1);
        assert_eq!(actual.get(&Action::ToggleLock), Some(&old[0].text));
        assert!(!actual.contains_key(&Action::ToggleVisibility));
    }

    #[test]
    fn successful_key_exchange_uses_new_actions_only() {
        let mut config = enabled();
        config.bindings[1].enabled = true;
        let old = plan(&config).unwrap();
        config.bindings.swap(0, 1);
        let key = config.bindings[0].shortcut.clone();
        config.bindings[0].shortcut = config.bindings[1].shortcut.clone();
        config.bindings[1].shortcut = key;
        let new = plan(&config).unwrap();
        let active = actual_bindings(&new, &[], |_| true);
        assert_eq!(active.get(&Action::ToggleLock), Some(&old[0].text));
        assert_eq!(active.get(&Action::ToggleVisibility), Some(&old[1].text));
    }
}
