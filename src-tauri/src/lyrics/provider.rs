use crate::domain::{LyricsDocument, LyricsLoadState, LyricsStatusPayload, TrackIdentity};
use crate::lyrics::qq_music::{QqLyricsPreview, QqSongCandidate};
use crate::lyrics::{cache, custom_pool, qq_music};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};
use tauri::{AppHandle, Emitter};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RequestToken {
    generation: u64,
    track_revision: u64,
}
struct RequestState {
    generation: u64,
    track: Option<TrackIdentity>,
    track_revision: u64,
    duration_ms: u64,
    task: Option<tauri::async_runtime::JoinHandle<()>>,
    retry_at: Option<Instant>,
    retries_started: u8,
    loading: bool,
}
static REQUESTS: Mutex<RequestState> = Mutex::new(RequestState {
    generation: 0,
    track: None,
    track_revision: 0,
    duration_ms: 0,
    task: None,
    retry_at: None,
    retries_started: 0,
    loading: false,
});
const LOCAL_CACHE_LIMIT: usize = 50;
static LOCAL_LYRICS_CACHE: Mutex<Option<Vec<LyricsDocument>>> = Mutex::new(None);
static MAX_RETRIES: AtomicU8 = AtomicU8::new(3);

pub fn apply_retry_limit(limit: u8) {
    MAX_RETRIES.store(limit.min(5), Ordering::Relaxed);
}

#[derive(Debug, Clone, Copy, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LyricsRefetchSource {
    All,
    AppleMusicApi,
    AppleMusicCache,
    QqMusic,
}

impl LyricsRefetchSource {
    fn includes_pools(self) -> bool {
        self == Self::All
    }
    fn channel_id(self) -> Option<&'static str> {
        match self {
            Self::All => None,
            Self::AppleMusicApi => Some("appleMusicApi"),
            Self::AppleMusicCache => Some("appleMusicCache"),
            Self::QqMusic => Some("qqMusic"),
        }
    }
}

fn fetch_channels(config: &crate::config::AppConfig, source: LyricsRefetchSource) -> Vec<&str> {
    // 用户主动点选渠道仅影响本次请求，即使该渠道未启用，也不改写配置。
    if let Some(id) = source.channel_id() {
        return vec![id];
    }
    let mut channels: Vec<_> = config
        .lyrics_sources
        .iter()
        .filter(|source| {
            source.enabled
                && matches!(
                    source.id.as_str(),
                    "appleMusicApi" | "appleMusicCache" | "qqMusic"
                )
        })
        .collect();
    channels.sort_by_key(|source| source.priority);
    channels
        .into_iter()
        .map(|source| source.id.as_str())
        .collect()
}

pub fn enter_waiting_state() {
    if let Ok(mut state) = REQUESTS.lock() {
        state.generation += 1;
        state.track = None;
        state.retry_at = None;
        state.retries_started = 0;
        state.loading = false;
        if let Some(task) = state.task.take() {
            task.abort();
        }
    }
}

fn begin_request(
    track: &TrackIdentity,
    track_revision: u64,
    duration_ms: u64,
    force: bool,
) -> Option<RequestToken> {
    let max_retries = lyrics_max_retries();
    let mut state = REQUESTS.lock().ok()?;
    let snapshot = crate::playback::snapshot().ok()?;
    if snapshot.media.track_revision != track_revision || snapshot.media.track != *track {
        return None;
    }
    admit_request(
        &mut state,
        track,
        track_revision,
        duration_ms,
        force,
        max_retries,
        Instant::now(),
    )
}

fn lyrics_max_retries() -> u8 {
    MAX_RETRIES.load(Ordering::Relaxed)
}

fn admit_request(
    state: &mut RequestState,
    track: &TrackIdentity,
    track_revision: u64,
    duration_ms: u64,
    force: bool,
    max_retries: u8,
    now: Instant,
) -> Option<RequestToken> {
    let same = state.track.as_ref() == Some(track) && state.track_revision == track_revision;
    if same && !force {
        if state.loading {
            // SMTC 首次补齐时长可替换正在进行的初次请求；失败后时长波动不能绕过重试上限。
            if state.duration_ms != 0 || duration_ms == 0 {
                return None;
            }
        } else {
            if state.retries_started >= max_retries.min(5)
                || state.retry_at.is_none_or(|deadline| now < deadline)
            {
                return None;
            }
            state.retries_started += 1;
        }
    } else {
        state.retries_started = 0;
    }
    if let Some(task) = state.task.take() {
        task.abort();
    }
    state.generation += 1;
    state.track = Some(track.clone());
    state.track_revision = track_revision;
    state.duration_ms = duration_ms;
    state.retry_at = None;
    state.loading = true;
    Some(RequestToken {
        generation: state.generation,
        track_revision,
    })
}

pub fn fetch_and_emit_lyrics(
    track: TrackIdentity,
    app: AppHandle,
    duration_ms: u64,
    track_revision: u64,
) {
    start_fetch(track, app, duration_ms, track_revision, false);
}

pub fn refresh_current_lyrics(app: AppHandle) {
    if let Ok(snapshot) = crate::playback::snapshot() {
        if validate_track(&snapshot.media.track).is_ok() {
            start_fetch(
                snapshot.media.track,
                app,
                snapshot.position.duration_ms,
                snapshot.media.track_revision,
                true,
            );
        }
    }
}

fn start_fetch(
    track: TrackIdentity,
    app: AppHandle,
    duration_ms: u64,
    track_revision: u64,
    force: bool,
) {
    let Some(token) = begin_request(&track, track_revision, duration_ms, force) else {
        return;
    };
    println!(
        "[歌词][请求{}] 开始匹配: track={track:?}, duration={duration_ms}ms, 强制刷新={force}",
        token.generation
    );
    publish_status(&app, &track, LyricsLoadState::Loading, None, token);
    let task = tauri::async_runtime::spawn(async move {
        let result = tokio::time::timeout(
            Duration::from_secs(90),
            fetch_document(
                &track,
                duration_ms,
                SystemTime::now(),
                !force,
                token.generation,
                LyricsRefetchSource::All,
            ),
        )
        .await
        .unwrap_or_else(|_| Err("歌词获取超时，请检查网络或手动重试".into()));
        match result {
            Ok(Some(document)) => {
                finish_loaded(&app, &document, token);
            }
            Ok(None) => publish_status(
                &app,
                &track,
                LyricsLoadState::NotFound,
                Some("所有歌词源均未找到可信匹配歌词".into()),
                token,
            ),
            Err(error) => publish_status(&app, &track, LyricsLoadState::Error, Some(error), token),
        }
    });
    if let Ok(mut state) = REQUESTS.lock() {
        if state.generation == token.generation {
            state.task = Some(task);
        } else {
            task.abort();
        }
    }
}

async fn fetch_document(
    track: &TrackIdentity,
    duration_ms: u64,
    requested_at: SystemTime,
    use_automatic_cache: bool,
    request_id: u64,
    source: LyricsRefetchSource,
) -> Result<Option<LyricsDocument>, String> {
    let config = crate::config::read_config()?.normalize();
    let mut legacy_cache = None;
    if source.includes_pools() {
        if config.source_enabled("manual") {
            match custom_pool::get(track) {
                Ok(Some(document)) => {
                    println!("[歌词][请求{request_id}] 命中手动匹配池，使用对应歌词");
                    return Ok(Some(document));
                }
                Ok(None) => {}
                Err(error) => eprintln!("[CustomLyrics] 读取失败，继续自动匹配: {error}"),
            }
        }
        if let Some(document) = use_automatic_cache
            .then(|| local_cache_get(track, &config, duration_ms))
            .flatten()
        {
            // 保存渠道/Token 后重新按优先级获取；手动选择仍作为用户明确的覆盖结果。
            if use_automatic_cache || document.source == crate::domain::LyricsSource::Manual {
                if let Some(upgraded) = cache::upgrade_cached_document(&document, duration_ms).await
                {
                    println!("[歌词][请求{request_id}] 发现同曲目新版缓存，已补全逐字时间或翻译/注音数据");
                    return Ok(Some(upgraded));
                }
                if matches!(
                    document.source,
                    crate::domain::LyricsSource::AppleMusicApi
                        | crate::domain::LyricsSource::AppleMusicCache
                ) && document.storage.localization_version
                    < crate::domain::LYRICS_LOCALIZATION_VERSION
                {
                    println!("[歌词][请求{request_id}] 旧版 Apple 缓存尚未解析辅助内容，尝试更新并保留离线回退");
                    legacy_cache = Some(document);
                } else {
                    println!(
                        "[歌词][请求{request_id}] 命中 AMDL 自身缓存，原始来源={}",
                        source_name(&document.source)
                    );
                    return Ok(Some(document));
                }
            }
        }
    }
    let channels = fetch_channels(&config, source);
    let mut apple_match: Option<Option<cache::ResolvedApple>> = None;
    let mut errors = Vec::new();
    for channel in channels {
        let name = config
            .lyrics_sources
            .iter()
            .find(|item| item.id == channel)
            .map(|item| item.name.as_str())
            .unwrap_or(channel);
        let next_step = if source == LyricsRefetchSource::All {
            "继续下一渠道"
        } else {
            "本次仅尝试此渠道"
        };
        println!("[歌词][请求{request_id}] 尝试渠道: {name}");
        let result = match channel {
            "appleMusicApi" | "appleMusicCache" => {
                if apple_match.is_none() {
                    apple_match = Some(
                        match cache::resolve_identity(track, requested_at, duration_ms, &config)
                            .await
                        {
                            Ok(candidate) => candidate,
                            Err(error) => {
                                eprintln!(
                                    "[歌词][请求{request_id}] Apple 歌曲身份核验失败: {}",
                                    brief_error(&error)
                                );
                                errors.push(error);
                                None
                            }
                        },
                    );
                }
                match apple_match.as_ref().and_then(Option::as_ref) {
                    Some(candidate) if channel == "appleMusicApi" => {
                        fetch_apple_music_api(track, &candidate.song, &config).await
                    }
                    Some(candidate) => Ok(candidate.cached.as_ref().map(|c| c.document.clone())),
                    None => Ok(None),
                }
            }
            "qqMusic" => qq_music::fetch_matched_lyrics(track, duration_ms)
                .await
                .map_err(|error| qq_failure("获取歌词", error)),
            _ => Ok(None),
        };
        match result {
            Ok(Some(document)) => return Ok(Some(document)),
            Ok(None) => println!("[歌词][请求{request_id}] {name} 未取得可信歌词，{next_step}"),
            Err(error) => {
                eprintln!(
                    "[歌词][请求{request_id}] {name} 获取失败，{next_step}: {}",
                    error.replace(['\r', '\n'], " ")
                );
                errors.push(error);
            }
        }
    }
    if let Some(document) = legacy_cache {
        println!("[歌词][请求{request_id}] 更新辅助内容暂未成功，仍采用已有歌词缓存");
        return Ok(Some(document));
    }
    missing_lyrics_result(
        errors,
        apple_match
            .as_ref()
            .and_then(Option::as_ref)
            .is_some_and(|candidate| candidate.used_ambiguous_fallback),
    )
}

fn qq_failure(action: &str, error: impl std::fmt::Display) -> String {
    eprintln!("[歌词][QQ 音乐] {action}失败：{error}");
    format!("QQ 音乐{action}失败，详情请查看日志")
}

fn missing_lyrics_result(
    errors: Vec<String>,
    used_ambiguous_fallback: bool,
) -> Result<Option<LyricsDocument>, String> {
    if used_ambiguous_fallback {
        // 各渠道的失败原因已写入日志，界面只保留恢复操作，避免拼接成长提示。
        return Err("请在 Apple Music 打开歌词后重试，或手动匹配。".into());
    }
    if errors.is_empty() {
        Ok(None)
    } else {
        Err(errors.join("；"))
    }
}

async fn fetch_apple_music_api(
    track: &TrackIdentity,
    candidate: &crate::lyrics::am_api::CatalogSong,
    config: &crate::config::AppConfig,
) -> Result<Option<LyricsDocument>, String> {
    println!(
        "[歌词][Apple Music API] 使用已核验歌曲 id={} 请求逐字歌词",
        candidate.id
    );
    let body = crate::lyrics::am_api::fetch_syllable_lyrics(
        &candidate.id,
        config.auto_chs,
        config.am_api_tokens.clone(),
    )
    .await
    .map_err(|error| error.to_string())?;
    parse_apple_music_api(track, candidate, &body, config.auto_chs)
}

fn parse_apple_music_api(
    track: &TrackIdentity,
    candidate: &crate::lyrics::am_api::CatalogSong,
    body: &str,
    auto_chs: bool,
) -> Result<Option<LyricsDocument>, String> {
    let mut parsed = Vec::new();
    let mut duration_mismatch = false;
    for ttml in extract_ttml_variants(body) {
        if crate::lyrics::cache_scanner::body_duration_ms(&ttml)
            .zip(candidate.duration_ms)
            .is_some_and(|(lyrics, song)| {
                !crate::lyrics::cache_scanner::timeline_fits_track(lyrics, song)
            })
        {
            duration_mismatch = true;
            continue;
        }
        if let Ok(raw) = crate::lyrics::ttml::parse_ttml(
            track.clone(),
            crate::domain::LyricsSource::AppleMusicApi,
            &ttml,
        ) {
            parsed.push((ttml, raw));
        }
    }
    if parsed.is_empty() {
        return if duration_mismatch {
            Err("逐字歌词响应与已核验歌曲时长不符".into())
        } else {
            Ok(None)
        };
    }
    let mut primary = 0;
    for index in 1..parsed.len() {
        if same_main_timeline(&parsed[0].1, &parsed[index].1)
            && parsed[index]
                .1
                .lines
                .iter()
                .any(|line| !line.words.is_empty())
            && parsed[primary]
                .1
                .lines
                .iter()
                .all(|line| line.words.is_empty())
        {
            primary = index;
        }
    }
    let mut document = crate::lyrics::ttml::parse_ttml_with_translation(
        track.clone(),
        crate::domain::LyricsSource::AppleMusicApi,
        &parsed[primary].0,
        auto_chs,
    )
    .map_err(|error| error.to_string())?;
    if document.lines.is_empty() {
        return Ok(None);
    }
    for (_, other) in &parsed {
        // 只能补充同一份主句时间轴的辅助信息，不拼接不同歌曲或不同剪辑版本。
        if !same_main_timeline(&parsed[primary].1, other) {
            continue;
        }
        for (line, extra) in document.lines.iter_mut().zip(&other.lines) {
            merge_localized_text(&mut line.translations, &extra.translations);
            merge_localized_text(&mut line.pronunciations, &extra.pronunciations);
        }
    }
    document.duration_ms = candidate
        .duration_ms
        .filter(|duration| *duration > 0)
        .or(document.duration_ms);
    document.storage.apple_music_id = Some(candidate.id.clone());
    Ok(Some(document))
}

fn same_main_timeline(left: &LyricsDocument, right: &LyricsDocument) -> bool {
    left.lines.len() == right.lines.len()
        && left
            .lines
            .iter()
            .zip(&right.lines)
            .all(|(a, b)| a.begin_ms == b.begin_ms && a.end_ms == b.end_ms && a.text == b.text)
}

fn merge_localized_text(
    target: &mut Vec<crate::domain::LocalizedLyricText>,
    extra: &[crate::domain::LocalizedLyricText],
) {
    for value in extra {
        match target
            .iter_mut()
            .find(|entry| entry.language == value.language)
        {
            Some(existing) if existing.text == value.text && existing.words.is_empty() => {
                existing.words = value.words.clone()
            }
            Some(_) => {}
            None => target.push(value.clone()),
        }
    }
    target.sort_by(|a, b| a.language.cmp(&b.language));
}

fn source_name(source: &crate::domain::LyricsSource) -> &'static str {
    use crate::domain::LyricsSource::*;
    match source {
        AppleMusicApi => "Apple Music 官方逐字歌词",
        AppleMusicCache => "Apple Music 本地缓存",
        QqMusic => "QQ 音乐",
        Manual => "手动匹配",
        AmllDb => "AMLL 歌词库",
        Dummy => "测试歌词",
    }
}

fn brief_error(error: &str) -> String {
    let mut text: String = error.chars().take(180).collect();
    if error.chars().count() > 180 {
        text.push('…');
    }
    text.replace(['\r', '\n'], " ")
}

#[cfg(test)]
fn extract_ttml(body: &str) -> Option<String> {
    extract_ttml_variants(body).into_iter().next()
}

fn extract_ttml_variants(body: &str) -> Vec<String> {
    fn visit<'a>(value: &'a serde_json::Value, priority: u8, candidates: &mut Vec<(u8, &'a str)>) {
        match value {
            serde_json::Value::String(text) if text.contains("<tt") && text.contains("body") => {
                candidates.push((priority, text));
            }
            serde_json::Value::Object(map) => {
                for (key, value) in map {
                    visit(
                        value,
                        match key.as_str() {
                            "ttmlLocalizations" => 2,
                            "ttml" => 1,
                            _ => priority,
                        },
                        candidates,
                    );
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    visit(item, priority, candidates);
                }
            }
            _ => {}
        }
    }
    let Ok(value) = serde_json::from_str(body) else {
        return Vec::new();
    };
    let mut candidates = Vec::new();
    visit(&value, 0, &mut candidates);
    candidates.sort_by_key(|(priority, _)| std::cmp::Reverse(*priority));
    let mut seen = std::collections::BTreeSet::new();
    candidates
        .into_iter()
        .filter_map(|(_, text)| {
            if !seen.insert(text) {
                return None;
            }
            crate::lyrics::ttml::parse_ttml(
                TrackIdentity::default(),
                crate::domain::LyricsSource::AppleMusicApi,
                text,
            )
            .is_ok_and(|document| !document.lines.is_empty())
            .then(|| text.to_owned())
        })
        .collect()
}

fn publish_status(
    app: &AppHandle,
    track: &TrackIdentity,
    status: LyricsLoadState,
    message: Option<String>,
    token: RequestToken,
) {
    let Ok(mut state) = REQUESTS.lock() else {
        return;
    };
    if state.generation != token.generation {
        return;
    }
    if matches!(status, LyricsLoadState::NotFound | LyricsLoadState::Error) {
        state.retry_at = Some(Instant::now() + Duration::from_secs(15));
        state.loading = false;
        let limit = lyrics_max_retries();
        if state.retries_started >= limit {
            println!(
                "[歌词][请求{}] 已用完自动重试次数（{}/{}），停止自动获取；可手动重新获取",
                token.generation, state.retries_started, limit
            );
        } else {
            println!(
                "[歌词][请求{}] 15 秒后允许第 {} 次自动重试（上限 {}）",
                token.generation,
                state.retries_started + 1,
                limit
            );
        }
    }
    let terminal = matches!(status, LyricsLoadState::NotFound | LyricsLoadState::Error);
    if terminal {
        println!(
            "[歌词][请求{}] 匹配结束: {:?}，{}",
            token.generation,
            status,
            message.as_deref().map(brief_error).unwrap_or_default()
        );
    }
    crate::playback::update_lyrics(
        app,
        token.track_revision,
        LyricsStatusPayload {
            track: track.clone(),
            state: status,
            message,
        },
        None,
    );
}

fn finish_loaded(app: &AppHandle, document: &LyricsDocument, token: RequestToken) -> bool {
    let Ok(mut state) = REQUESTS.lock() else {
        return false;
    };
    if state.generation != token.generation {
        return false;
    }
    let displayed = cache::convert_to_simplified(
        document.clone(),
        crate::config::read_config()
            .map(|config| config.auto_chs)
            .unwrap_or(false),
    );
    if crate::playback::update_lyrics(
        app,
        token.track_revision,
        LyricsStatusPayload {
            track: document.track.clone(),
            state: LyricsLoadState::Loaded,
            message: None,
        },
        Some(displayed),
    ) {
        state.retry_at = None;
        state.loading = false;
        println!(
            "[歌词][请求{}] 已采用来源={}，{} 行，时间轴={}，track={:?}",
            token.generation,
            source_name(&document.source),
            document.lines.len(),
            if document.lines.iter().any(|line| !line.words.is_empty()) {
                "逐字"
            } else {
                "逐行"
            },
            document.track
        );
        local_cache_put(document);
        let translations = document
            .lines
            .iter()
            .filter(|line| !line.translations.is_empty())
            .count();
        let pronunciations = document
            .lines
            .iter()
            .filter(|line| !line.pronunciations.is_empty())
            .count();
        if translations + pronunciations > 0 {
            let phonetic_words: usize = document
                .lines
                .iter()
                .flat_map(|line| &line.pronunciations)
                .map(|text| text.words.len())
                .sum();
            println!(
                "[歌词][请求{}] 辅助内容：翻译 {} 行，注音 {} 行，逐字注音 {} 段",
                token.generation, translations, pronunciations, phonetic_words
            );
        }
        let _ = app.emit("lyrics-pools-changed", ());
        true
    } else {
        false
    }
}

fn begin_forced_request(
    track: &TrackIdentity,
    app: &AppHandle,
) -> Result<(RequestToken, u64), String> {
    validate_track(track)?;
    let snapshot = crate::playback::snapshot()?;
    if snapshot.media.track != *track {
        return Err("曲目已改变，请重新匹配当前曲目".into());
    }
    let token = begin_request(
        track,
        snapshot.media.track_revision,
        snapshot.position.duration_ms,
        true,
    )
    .ok_or("歌词请求锁已损坏")?;
    println!(
        "[歌词][请求{}] 开始手动获取: track={track:?}",
        token.generation
    );
    publish_status(app, track, LyricsLoadState::Loading, None, token);
    Ok((token, snapshot.position.duration_ms))
}

fn finish_forced(
    app: &AppHandle,
    track: &TrackIdentity,
    token: RequestToken,
    result: Result<Option<LyricsDocument>, String>,
) -> Result<bool, String> {
    match result {
        Ok(Some(document)) => Ok(finish_loaded(app, &document, token)),
        Ok(None) => {
            publish_status(
                app,
                track,
                LyricsLoadState::NotFound,
                Some("未找到可信匹配歌词".into()),
                token,
            );
            Ok(false)
        }
        Err(error) => {
            publish_status(
                app,
                track,
                LyricsLoadState::Error,
                Some(error.clone()),
                token,
            );
            Err(error)
        }
    }
}

fn validate_track(track: &TrackIdentity) -> Result<(), String> {
    if track.title.trim().is_empty()
        || track.artist.trim().is_empty()
        || track.title.contains("正在连接")
        || track.title.starts_with("等待")
    {
        Err("当前没有可匹配的播放曲目".into())
    } else {
        Ok(())
    }
}

#[tauri::command]
pub async fn search_qq_lyrics(track: TrackIdentity) -> Result<Vec<QqSongCandidate>, String> {
    if track.title.trim().is_empty() {
        return Err("请输入歌曲名".into());
    }
    qq_music::search_songs(&track)
        .await
        .map_err(|error| qq_failure("搜索歌曲", error))
}
#[tauri::command]
pub async fn preview_qq_lyrics(candidate: QqSongCandidate) -> Result<QqLyricsPreview, String> {
    qq_music::preview_lyrics(candidate)
        .await
        .map_err(|error| qq_failure("预览歌词", error))?
        .ok_or_else(|| "此歌曲没有可用的时间轴歌词".into())
}
#[tauri::command]
pub async fn refetch_lyrics(
    app: AppHandle,
    track: TrackIdentity,
    source: LyricsRefetchSource,
) -> Result<bool, String> {
    let (token, duration) = begin_forced_request(&track, &app)?;
    println!(
        "[歌词][请求{}] 手动重新获取，范围={source:?}",
        token.generation
    );
    // 手动重新获取跳过软件缓存池；明确指定的手动匹配池仍按渠道配置生效。
    // 指定渠道时 fetch_document 跳过两个池，只走对应来源及其身份核验。
    let result = tokio::time::timeout(
        Duration::from_secs(90),
        fetch_document(
            &track,
            duration,
            SystemTime::now(),
            false,
            token.generation,
            source,
        ),
    )
    .await
    .unwrap_or_else(|_| Err("歌词获取超时，请检查网络后重试".into()));
    if REQUESTS.lock().map_err(|_| "歌词请求锁已损坏")?.generation != token.generation {
        return Err("歌词请求已被新的获取任务替代".into());
    }
    let finished = finish_forced(&app, &track, token, result);
    if let Ok(mut state) = REQUESTS.lock() {
        clear_single_source_retry(&mut state, source, token);
    }
    finished
}

fn clear_single_source_retry(
    state: &mut RequestState,
    source: LyricsRefetchSource,
    token: RequestToken,
) {
    // 单渠道请求失败后不让后台的 15 秒自动重试换成全渠道；下一次曲目信息变化仍走正常流程。
    if source != LyricsRefetchSource::All && state.generation == token.generation {
        state.retry_at = None;
    }
}
#[tauri::command]
pub async fn apply_manual_lyrics(
    app: AppHandle,
    track: TrackIdentity,
    candidate: QqSongCandidate,
) -> Result<(), String> {
    if !crate::config::read_config()?
        .normalize()
        .source_enabled("manual")
    {
        return Err("手动匹配渠道已禁用".into());
    }
    apply_selected(app, track, candidate, false).await
}
#[tauri::command]
pub async fn apply_custom_lyrics(
    app: AppHandle,
    track: TrackIdentity,
    candidate: QqSongCandidate,
) -> Result<(), String> {
    apply_selected(app, track, candidate, true).await
}
async fn apply_selected(
    app: AppHandle,
    track: TrackIdentity,
    candidate: QqSongCandidate,
    permanent: bool,
) -> Result<(), String> {
    if !crate::config::read_config()?.source_enabled("manual") {
        return Err("手动匹配渠道已禁用".into());
    }
    let (token, _) = begin_forced_request(&track, &app)?;
    let result = qq_music::fetch_lyrics_by_song(&track, &candidate)
        .await
        .map_err(|error| qq_failure("获取歌词", error));
    let result = result.map(|document| {
        document.map(|mut document| {
            document.source = crate::domain::LyricsSource::Manual;
            document
        })
    });
    let result = match result {
        Ok(Some(document)) if permanent => {
            let guard = REQUESTS.lock().map_err(|_| "歌词请求锁已损坏")?;
            if guard.generation != token.generation
                || crate::playback::snapshot()?.media.track_revision != token.track_revision
            {
                return Err("曲目已改变，请重新匹配".into());
            }
            custom_pool::save(&track, candidate, document.clone()).map(|_| Some(document))
        }
        Ok(None) => Err("选定歌曲没有可用的时间轴歌词".into()),
        other => other,
    };
    if finish_forced(&app, &track, token, result)? {
        Ok(())
    } else {
        Err("歌词请求已过期".into())
    }
}
fn local_cache_path() -> Option<std::path::PathBuf> {
    crate::app_paths::lyrics_cache_file().ok()
}

fn local_cache_limit() -> usize {
    crate::settings_store::read()
        .ok()
        .and_then(|value| {
            value
                .get("localCacheLimit")
                .and_then(serde_json::Value::as_u64)
        })
        .map(|value| value.clamp(1, 50) as usize)
        .unwrap_or(10)
}

fn load_local_cache() -> Vec<LyricsDocument> {
    let Some(path) = local_cache_path() else {
        return Vec::new();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| {
            let mut entries = decode_local_cache(&text)?;
            let stored: VerifiedLyricsCache = serde_json::from_str(&text).ok()?;
            let enabled = crate::config::read_config().ok()?.auto_chs;
            if stored.auto_chs != enabled {
                entries.retain(|entry| entry.source != crate::domain::LyricsSource::AppleMusicApi);
            }
            entries.truncate(local_cache_limit());
            Some(entries)
        })
        .unwrap_or_default()
}

#[derive(serde::Serialize, serde::Deserialize)]
struct VerifiedLyricsCache {
    match_version: u8,
    #[serde(default)]
    auto_chs: bool,
    entries: Vec<LyricsDocument>,
}
fn decode_local_cache(text: &str) -> Option<Vec<LyricsDocument>> {
    let cache: VerifiedLyricsCache = serde_json::from_str(text).ok()?;
    (cache.match_version == crate::lyrics::matching::MATCH_VERSION).then_some(cache.entries)
}

fn local_cache_get(
    track: &TrackIdentity,
    config: &crate::config::AppConfig,
    duration_ms: u64,
) -> Option<LyricsDocument> {
    let mut cache = LOCAL_LYRICS_CACHE.lock().ok()?;
    let entries = cache.get_or_insert_with(load_local_cache);
    let index = entries
        .iter()
        .position(|entry| cache_entry_matches(entry, track, config, duration_ms))?;
    let document = entries.remove(index);
    entries.insert(0, document.clone());
    persist_local_cache(entries);
    Some(document)
}

fn cache_entry_matches(
    entry: &LyricsDocument,
    track: &TrackIdentity,
    config: &crate::config::AppConfig,
    duration_ms: u64,
) -> bool {
    entry.track == *track
        && (entry.source == crate::domain::LyricsSource::Manual
            || entry.duration_ms.is_none_or(|duration| {
                duration_ms == 0
                    || duration.abs_diff(duration_ms)
                        <= crate::lyrics::matching::MAX_DURATION_DIFFERENCE_MS
            }))
        && match entry.source {
            crate::domain::LyricsSource::AppleMusicApi => config.source_enabled("appleMusicApi"),
            crate::domain::LyricsSource::AppleMusicCache => {
                config.source_enabled("appleMusicCache")
            }
            crate::domain::LyricsSource::QqMusic => config.source_enabled("qqMusic"),
            crate::domain::LyricsSource::Manual => config.source_enabled("manual"),
            _ => false,
        }
}
fn local_cache_put(document: &LyricsDocument) {
    let mut document = document.clone();
    document.storage.timing = Some(
        if document.lines.iter().any(|line| !line.words.is_empty()) {
            crate::domain::LyricsTiming::Word
        } else {
            crate::domain::LyricsTiming::Line
        },
    );
    if document.storage.apple_music_id.is_none() {
        document.storage.apple_music_id =
            super::am_api::cached_song(&document.track, document.duration_ms.unwrap_or(0))
                .map(|song| song.id);
    }
    let Ok(mut cache) = LOCAL_LYRICS_CACHE.lock() else {
        return;
    };
    let entries = cache.get_or_insert_with(load_local_cache);
    entries.retain(|entry| entry.track != document.track);
    entries.insert(0, document);
    entries.truncate(local_cache_limit().min(LOCAL_CACHE_LIMIT));
    persist_local_cache(entries);
    println!("[LyricsCache] 已写入自身缓存: entries={}", entries.len());
}

pub fn apply_cache_settings(limit: usize, conversion_changed: bool) -> Result<(), String> {
    if conversion_changed {
        enter_waiting_state();
    }
    let mut cache = LOCAL_LYRICS_CACHE.lock().map_err(|_| "缓存池锁已损坏")?;
    let entries = cache.get_or_insert_with(load_local_cache);
    let previous_count = entries.len();
    let mut updated = entries.clone();
    apply_cache_policy(&mut updated, limit, conversion_changed);
    write_local_cache(&updated)?;
    *entries = updated;
    if entries.len() < previous_count {
        println!(
            "[歌词池] 已按最近使用顺序裁剪缓存：{previous_count} → {} 首",
            entries.len()
        );
    }
    Ok(())
}

pub(crate) fn pool_cache_list() -> Result<Vec<LyricsDocument>, String> {
    let mut cache = LOCAL_LYRICS_CACHE.lock().map_err(|_| "缓存池锁已损坏")?;
    Ok(cache.get_or_insert_with(load_local_cache).clone())
}

pub(crate) fn pool_cache_delete(id: &str, revision: &str) -> Result<(), String> {
    let mut cache = LOCAL_LYRICS_CACHE.lock().map_err(|_| "缓存池锁已损坏")?;
    let entries = cache.get_or_insert_with(load_local_cache);
    let index = entries
        .iter()
        .position(|entry| super::pool_management::entry_id(&entry.track) == id)
        .ok_or("该缓存已被滚动淘汰，请刷新列表")?;
    super::pool_management::check_revision(&entries[index], Some(revision))?;
    let mut updated = entries.clone();
    updated.remove(index);
    write_local_cache(&updated)?;
    *entries = updated;
    Ok(())
}

pub(crate) fn invalidate_manual_cache(track: &TrackIdentity) -> Result<(), String> {
    let mut cache = LOCAL_LYRICS_CACHE.lock().map_err(|_| "缓存池锁已损坏")?;
    let entries = cache.get_or_insert_with(load_local_cache);
    let mut updated = entries.clone();
    updated.retain(|entry| {
        entry.source != crate::domain::LyricsSource::Manual
            || !custom_pool::same_track(&entry.track, track)
    });
    write_local_cache(&updated)?;
    *entries = updated;
    Ok(())
}

fn apply_cache_policy(entries: &mut Vec<LyricsDocument>, limit: usize, conversion_changed: bool) {
    if conversion_changed {
        entries.retain(|entry| entry.source != crate::domain::LyricsSource::AppleMusicApi);
    }
    entries.truncate(limit.clamp(1, LOCAL_CACHE_LIMIT));
}
fn persist_local_cache(entries: &[LyricsDocument]) {
    if let Err(error) = write_local_cache(entries) {
        eprintln!("[LyricsCache] 写入自身缓存失败: {error}");
    }
}

fn write_local_cache(entries: &[LyricsDocument]) -> Result<(), String> {
    let path = crate::app_paths::lyrics_cache_file()?;
    let parent = path.parent().ok_or("缓存目录无效")?;
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let text = serde_json::to_string(&VerifiedLyricsCache {
        match_version: crate::lyrics::matching::MATCH_VERSION,
        auto_chs: crate::config::read_config()
            .map(|config| config.auto_chs)
            .unwrap_or(false),
        entries: entries.to_vec(),
    })
    .map_err(|error| error.to_string())?;
    crate::settings_store::atomic_write(&path, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refetch_routes_follow_priority_or_isolate_the_explicit_channel() {
        let mut config = crate::config::AppConfig::default();
        for source in &mut config.lyrics_sources {
            source.enabled = source.id == "qqMusic" || source.id == "appleMusicApi";
            source.priority = if source.id == "qqMusic" { 1 } else { 10 };
        }
        assert_eq!(
            fetch_channels(&config, LyricsRefetchSource::All),
            vec!["qqMusic", "appleMusicApi"]
        );
        assert!(LyricsRefetchSource::All.includes_pools());
        for (json, source, id) in [
            (
                "\"appleMusicApi\"",
                LyricsRefetchSource::AppleMusicApi,
                "appleMusicApi",
            ),
            (
                "\"appleMusicCache\"",
                LyricsRefetchSource::AppleMusicCache,
                "appleMusicCache",
            ),
            ("\"qqMusic\"", LyricsRefetchSource::QqMusic, "qqMusic"),
        ] {
            assert_eq!(
                serde_json::from_str::<LyricsRefetchSource>(json).unwrap(),
                source
            );
            assert!(
                !source.includes_pools(),
                "单渠道不能被手动池或软件缓存提前截获"
            );
            assert_eq!(
                fetch_channels(&config, source),
                vec![id],
                "指定渠道不受其它渠道开关与优先级影响"
            );
        }
        for source in &mut config.lyrics_sources {
            source.enabled = false;
        }
        assert!(fetch_channels(&config, LyricsRefetchSource::All).is_empty());
        assert_eq!(
            fetch_channels(&config, LyricsRefetchSource::AppleMusicCache),
            vec!["appleMusicCache"]
        );
    }

    #[test]
    fn single_channel_failure_does_not_retry_with_other_sources_or_cancel_new_requests() {
        let mut state = RequestState {
            generation: 2,
            track: None,
            track_revision: 1,
            duration_ms: 0,
            task: None,
            retry_at: Some(Instant::now()),
            retries_started: 0,
            loading: false,
        };
        let token = RequestToken {
            generation: 2,
            track_revision: 1,
        };
        clear_single_source_retry(&mut state, LyricsRefetchSource::All, token);
        assert!(state.retry_at.is_some());
        clear_single_source_retry(
            &mut state,
            LyricsRefetchSource::AppleMusicApi,
            RequestToken {
                generation: 1,
                ..token
            },
        );
        assert!(state.retry_at.is_some(), "旧请求不能清理新请求的重试计划");
        clear_single_source_retry(&mut state, LyricsRefetchSource::AppleMusicApi, token);
        assert!(
            state.retry_at.is_none(),
            "指定渠道失败后不能由后台转到其它歌词源"
        );
    }

    #[test]
    fn api_extraction_prefers_full_localizations_and_falls_back_if_damaged() {
        let plain = r#"<tt><body><p begin="1s" end="3s">main</p></body></tt>"#;
        let localized = r#"<tt><head><metadata><translations><translation type="subtitle" xml:lang="zh-Hans"><text for="L1">译文</text></translation></translations></metadata></head><body><p begin="1s" end="3s" xml:id="L1">main</p></body></tt>"#;
        let response = serde_json::json!({"data":[{"attributes":{"ttml":plain,"ttmlLocalizations":localized}}]}).to_string();
        assert_eq!(extract_ttml(&response).as_deref(), Some(localized));
        let damaged = serde_json::json!({"data":[{"attributes":{"ttml":plain,"ttmlLocalizations":"<tt><body><p>broken"}}]}).to_string();
        assert_eq!(extract_ttml(&damaged).as_deref(), Some(plain));
    }

    #[test]
    #[ignore = "只读本地歌词样本并导出解析结果；需 AMDL_LOCALIZATION_INPUT/OUTPUT"]
    fn export_localization_samples() {
        let input = std::path::PathBuf::from(
            std::env::var_os("AMDL_LOCALIZATION_INPUT").expect("input directory"),
        );
        let output = std::path::PathBuf::from(
            std::env::var_os("AMDL_LOCALIZATION_OUTPUT").expect("output directory"),
        );
        std::fs::create_dir_all(&output).unwrap();
        let mut count = 0;
        for entry in std::fs::read_dir(input).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|value| value.to_str()) != Some("json") {
                continue;
            }
            let body = std::fs::read_to_string(&path).unwrap();
            let json: serde_json::Value = serde_json::from_str(&body).unwrap();
            let Some(ttml) = extract_ttml(&body) else {
                continue;
            };
            let id = json
                .pointer("/data/0/id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("unknown");
            let mut document = crate::lyrics::ttml::parse_ttml(
                TrackIdentity {
                    title: format!("sample-{id}"),
                    artist: "Apple Music".into(),
                    album: None,
                },
                crate::domain::LyricsSource::AppleMusicCache,
                &ttml,
            )
            .unwrap();
            document.storage.apple_music_id = Some(id.into());
            let translations = document
                .lines
                .iter()
                .filter(|line| !line.translations.is_empty())
                .count();
            let pronunciations = document
                .lines
                .iter()
                .filter(|line| !line.pronunciations.is_empty())
                .count();
            let phonetic_words: usize = document
                .lines
                .iter()
                .flat_map(|line| &line.pronunciations)
                .map(|text| text.words.len())
                .sum();
            std::fs::write(
                output.join(format!("{id}.json")),
                serde_json::to_vec(&document).unwrap(),
            )
            .unwrap();
            println!("LOCALIZATION_SAMPLE id={id} lines={} translations={translations} pronunciations={pronunciations} pronunciationWords={phonetic_words}", document.lines.len());
            if id == "1833328845" {
                assert_eq!(translations, 59);
            }
            if id == "550974701" {
                assert_eq!(pronunciations, 34);
                assert!(phonetic_words >= 300);
            }
            count += 1;
        }
        assert!(count > 0);
    }

    #[test]
    fn api_localization_variants_merge_only_matching_main_timelines() {
        let track = TrackIdentity {
            title: "test".into(),
            artist: "test".into(),
            album: None,
        };
        let candidate = crate::lyrics::am_api::CatalogSong {
            id: "1".into(),
            track: track.clone(),
            duration_ms: Some(10000),
            search_rank: None,
        };
        let line = "<p itunes:key=\"L1\" begin=\"1s\" end=\"4s\">hello world</p>";
        let words = "<p itunes:key=\"L1\" begin=\"1s\" end=\"4s\"><span begin=\"1s\" end=\"2s\">hello </span><span begin=\"2s\" end=\"4s\">world</span></p>";
        let xml = |head: &str, body: &str| {
            format!("<tt xmlns:itunes=\"urn:itunes\"><head>{head}</head><body dur=\"10s\">{body}</body></tt>")
        };
        let translation = xml("<translation type=\"subtitle\" xml:lang=\"zh-Hans\"><text for=\"L1\">译文</text></translation>", line);
        let pronunciation = xml("<transliteration xml:lang=\"ja-Latn\"><text for=\"L1\">pronunciation</text></transliteration>", words);
        let wrong = xml("<translation type=\"subtitle\" xml:lang=\"en-US\"><text for=\"L1\">unrelated</text></translation>", &line.replace("hello world", "different words"));
        let responses: Vec<_> = [translation, pronunciation, wrong]
            .into_iter()
            .map(|text| serde_json::json!({"data":[{"attributes":{"ttmlLocalizations":text}}]}))
            .collect();
        let document = parse_apple_music_api(
            &track,
            &candidate,
            &serde_json::json!({"amdlResponses":responses}).to_string(),
            false,
        )
        .unwrap()
        .unwrap();
        assert_eq!(document.lines[0].words.len(), 2);
        assert_eq!(document.lines[0].translations.len(), 1);
        assert_eq!(document.lines[0].translations[0].language, "zh-Hans");
        assert_eq!(document.lines[0].pronunciations.len(), 1);
        assert_eq!(
            document.storage.localization_version,
            crate::domain::LYRICS_LOCALIZATION_VERSION
        );
    }

    #[test]
    #[ignore = "只读验证 Mind Brand 样本的 API 语言回退、双辅助标签及存储结果；AMDL_MIND_BRAND_SAMPLES/OUTPUT"]
    fn saved_mind_brand_samples_keep_translation_and_pronunciation_together() {
        let root =
            std::path::PathBuf::from(std::env::var_os("AMDL_MIND_BRAND_SAMPLES").expect("samples"));
        let initial: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.join("api-zh.json")).unwrap()).unwrap();
        let fallback: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.join("api-en.json")).unwrap()).unwrap();
        let track = TrackIdentity {
            title: "マインドブランド".into(),
            artist: "Maretu".into(),
            album: Some("コインロッカーベイビー".into()),
        };
        let candidate = crate::lyrics::am_api::CatalogSong {
            id: "1096588626".into(),
            track: track.clone(),
            duration_ms: Some(259231),
            search_rank: None,
        };
        let document = parse_apple_music_api(
            &track,
            &candidate,
            &serde_json::json!({"amdlResponses":[initial,fallback]}).to_string(),
            false,
        )
        .unwrap()
        .unwrap();
        assert_eq!(document.lines.len(), 44);
        assert_eq!(
            document
                .lines
                .iter()
                .filter(|line| !line.translations.is_empty())
                .count(),
            44
        );
        assert_eq!(
            document
                .lines
                .iter()
                .filter(|line| !line.pronunciations.is_empty())
                .count(),
            44
        );
        let encoded = serde_json::to_vec(&document).unwrap();
        assert_eq!(
            serde_json::from_slice::<LyricsDocument>(&encoded).unwrap(),
            document
        );
        if let Some(output) = std::env::var_os("AMDL_MIND_BRAND_OUTPUT") {
            std::fs::write(output, encoded).unwrap();
        }
        println!("Mind Brand：44 行主句、44 行英文翻译、44 行注音，序列化往返保持完整。");
    }

    #[test]
    fn apple_api_allows_real_outro_lengths_but_rejects_overlong_lyrics() {
        let track = TrackIdentity {
            title: "Song".into(),
            artist: "Artist".into(),
            album: Some("Album".into()),
        };
        for (song_duration, lyric_duration) in [(260440, 242242), (275320, 267732)] {
            let song = crate::lyrics::am_api::CatalogSong {
                id: "1".into(),
                track: track.clone(),
                duration_ms: Some(song_duration),
                search_rank: None,
            };
            let json = serde_json::json!({"data":[{"attributes":{"ttmlLocalizations":format!("<tt><body dur=\"{lyric_duration}ms\"><p begin=\"1s\" end=\"{lyric_duration}ms\">line</p></body></tt>")}}]}).to_string();
            let doc = parse_apple_music_api(&track, &song, &json, false)
                .unwrap()
                .unwrap();
            assert_eq!(doc.duration_ms, Some(song_duration));
            assert_eq!(doc.lines[0].end_ms, Some(lyric_duration));
            let mut shorter_song = song;
            shorter_song.duration_ms = Some(180000);
            assert!(parse_apple_music_api(&track, &shorter_song, &json, false).is_err());
        }
    }
    #[test]
    fn exhausted_ambiguous_fallback_keeps_apple_panel_recovery_hint() {
        assert!(missing_lyrics_result(Vec::new(), false).unwrap().is_none());
        assert_eq!(
            missing_lyrics_result(vec!["API 请求失败".into()], false).unwrap_err(),
            "API 请求失败"
        );
        for errors in [Vec::new(), vec!["API 请求失败".into()]] {
            let message = missing_lyrics_result(errors.clone(), true).unwrap_err();
            assert!(message.contains("Apple Music 打开歌词后重试"));
            assert!(message.contains("手动匹配"));
            assert!(message.chars().count() <= 40);
            assert!(!message.contains("API 请求失败"));
        }
    }
    #[test]
    fn retry_budget_limits_failures_and_resets_only_for_new_or_manual_requests() {
        let now = Instant::now();
        let track = TrackIdentity {
            title: "Song".into(),
            artist: "Artist".into(),
            album: None,
        };
        for limit in 0..=5 {
            let mut state = RequestState {
                generation: 0,
                track: None,
                track_revision: 0,
                duration_ms: 0,
                task: None,
                retry_at: None,
                retries_started: 0,
                loading: false,
            };
            assert!(admit_request(&mut state, &track, 1, 0, false, limit, now).is_some());
            assert!(admit_request(&mut state, &track, 1, 180000, false, limit, now).is_some());
            assert_eq!(state.retries_started, 0, "首次补齐时长不消耗失败重试次数");
            for retry in 0..limit {
                state.loading = false;
                state.retry_at = Some(now + Duration::from_secs(15));
                assert!(admit_request(&mut state, &track, 1, 180000, false, limit, now).is_none());
                assert!(admit_request(
                    &mut state,
                    &track,
                    1,
                    180000,
                    false,
                    limit,
                    now + Duration::from_secs(15)
                )
                .is_some());
                assert_eq!(state.retries_started, retry + 1);
            }
            state.loading = false;
            state.retry_at = Some(now);
            for duration in [0, 180000, 220000] {
                assert!(
                    admit_request(&mut state, &track, 1, duration, false, limit, now).is_none()
                );
            }
            assert!(admit_request(&mut state, &track, 1, 180000, true, limit, now).is_some());
            assert_eq!(state.retries_started, 0);
            state.loading = false;
            state.retry_at = None;
            assert!(
                admit_request(&mut state, &track, 1, 190000, false, limit, now).is_none(),
                "成功后不因时长变化重复获取"
            );
            assert!(admit_request(&mut state, &track, 2, 180000, false, limit, now).is_some());
        }
    }

    #[test]
    #[ignore = "使用隔离 LOCALAPPDATA 和本地缓存样本验证真实 Apple 搜索/API；AMDL_LIVE_SETTINGS_ROOT 只读"]
    fn live_1_0_2_cache_and_search_bypass() {
        let isolated = std::env::var_os("LOCALAPPDATA").expect("isolated data root");
        let live = std::env::var_os("AMDL_LIVE_SETTINGS_ROOT").expect("live settings root");
        assert_ne!(isolated, live, "必须隔离数据目录");
        std::env::set_var("LOCALAPPDATA", live);
        let config = crate::config::read_config().unwrap();
        std::env::set_var("LOCALAPPDATA", &isolated);
        let track = TrackIdentity {
            title: "Opalite".into(),
            artist: "Taylor Swift".into(),
            album: Some("The Life of a Showgirl".into()),
        };
        tauri::async_runtime::block_on(async {
            let cached = fetch_document(
                &track,
                235356,
                SystemTime::now(),
                false,
                102,
                LyricsRefetchSource::AppleMusicCache,
            )
            .await
            .unwrap()
            .expect("真实新版缓存应可获取");
            assert_eq!(cached.source, crate::domain::LyricsSource::AppleMusicCache);
            assert_eq!(cached.storage.apple_music_id.as_deref(), Some("1833328845"));
            assert!(cached.lines.iter().any(|line| !line.words.is_empty()));
            println!(
                "LIVE_CACHE id=1833328845 lines={} words={}",
                cached.lines.len(),
                cached
                    .lines
                    .iter()
                    .map(|line| line.words.len())
                    .sum::<usize>()
            );
            // 下一次请求使用完全没有 Apple 客户端缓存的隔离目录；不移动或删除用户缓存。
            let empty = std::path::PathBuf::from(&isolated).join("without-cache");
            std::env::set_var("LOCALAPPDATA", &empty);
            let resolved =
                cache::resolve_identity(&track, SystemTime::now(), 235356, &config).await;
            let song = match resolved {
                Ok(Some(resolved)) => {
                    assert!(
                        crate::lyrics::matching::score_candidate(
                            &track,
                            235356,
                            &resolved.song.track,
                            resolved.song.duration_ms,
                        )
                        .acceptable
                    );
                    assert!(resolved.cached.is_none());
                    println!("LIVE_SEARCH_WITHOUT_CACHE id={}", resolved.song.id);
                    resolved.song
                }
                other => panic!(
                    "搜索旁路异常: {:?}",
                    other.map(|value| value.map(|resolved| resolved.song.id))
                ),
            };
            if !config.am_api_tokens.media_user_token.trim().is_empty() {
                let doc = fetch_apple_music_api(&track, &song, &config)
                    .await
                    .unwrap()
                    .expect("API 应返回歌词");
                assert_eq!(
                    doc.storage.apple_music_id.as_deref(),
                    Some(song.id.as_str())
                );
                println!(
                    "LIVE_API_WITHOUT_CACHE lines={} words={}",
                    doc.lines.len(),
                    doc.lines.iter().map(|line| line.words.len()).sum::<usize>()
                );
            } else {
                println!("LIVE_API_WITHOUT_CACHE skipped: 当前没有配置用户 Token");
            }
        });
    }

    #[test]
    #[ignore = "需要隔离进程：验证自动缓存命中、手动重新获取跳过缓存及手动池保留，不请求网络"]
    fn refetch_all_restores_manual_then_recent_cache_without_network() {
        let directory =
            std::env::temp_dir().join(format!("amdl-refetch-test-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        std::env::set_var("LOCALAPPDATA", &directory);
        let mut automatic = document(crate::domain::LyricsSource::QqMusic);
        automatic.track.title = "Cached Song".into();
        automatic.lines =
            crate::lyrics::lrc::parse_lrc("[00:01.000]缓存歌词", automatic.duration_ms);
        write_local_cache(&[automatic.clone()]).unwrap();
        let mut manual = automatic.clone();
        manual.track.title = "Permanent Song".into();
        custom_pool::managed_save(None, None, manual.clone()).unwrap();
        tauri::async_runtime::block_on(async {
            let permanent = fetch_document(
                &manual.track,
                180000,
                SystemTime::now(),
                true,
                1,
                LyricsRefetchSource::All,
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(permanent.source, crate::domain::LyricsSource::Manual);
            assert_eq!(permanent.track, manual.track);
            let cached = fetch_document(
                &automatic.track,
                180000,
                SystemTime::now(),
                true,
                2,
                LyricsRefetchSource::All,
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(cached, automatic);
            let mut config = crate::config::AppConfig::default();
            for source in &mut config.lyrics_sources {
                source.enabled = source.id == "manual";
            }
            crate::config::write_config(&config).unwrap();
            automatic.source = crate::domain::LyricsSource::Manual;
            write_local_cache(&[automatic.clone()]).unwrap();
            assert!(fetch_document(
                &automatic.track,
                180000,
                SystemTime::now(),
                false,
                3,
                LyricsRefetchSource::All
            )
            .await
            .unwrap()
            .is_none());
            assert!(fetch_document(
                &manual.track,
                180000,
                SystemTime::now(),
                false,
                4,
                LyricsRefetchSource::All
            )
            .await
            .unwrap()
            .is_some());
            for source in &mut config.lyrics_sources {
                source.enabled = false;
            }
            crate::config::write_config(&config).unwrap();
            assert!(fetch_document(
                &manual.track,
                180000,
                SystemTime::now(),
                false,
                5,
                LyricsRefetchSource::All
            )
            .await
            .unwrap()
            .is_none());
        });
        std::fs::remove_dir_all(directory).unwrap();
    }
    fn document(source: crate::domain::LyricsSource) -> LyricsDocument {
        LyricsDocument {
            storage: Default::default(),
            track: TrackIdentity {
                title: "Song".into(),
                artist: "Artist".into(),
                album: Some("Album".into()),
            },
            source,
            lines: Vec::new(),
            duration_ms: Some(180000),
        }
    }
    #[test]
    fn manual_cache_is_independent_of_qq_and_respects_manual_switch() {
        let manual = document(crate::domain::LyricsSource::Manual);
        let mut config = crate::config::AppConfig::default();
        config
            .lyrics_sources
            .iter_mut()
            .find(|source| source.id == "qqMusic")
            .unwrap()
            .enabled = false;
        assert!(cache_entry_matches(&manual, &manual.track, &config, 220000));
        config
            .lyrics_sources
            .iter_mut()
            .find(|source| source.id == "manual")
            .unwrap()
            .enabled = false;
        assert!(!cache_entry_matches(
            &manual,
            &manual.track,
            &config,
            180000
        ));
        let qq = document(crate::domain::LyricsSource::QqMusic);
        assert!(!cache_entry_matches(&qq, &qq.track, &config, 180000));
    }
    #[test]
    fn conversion_invalidates_localized_api_and_limit_applies_immediately() {
        let mut entries = vec![
            document(crate::domain::LyricsSource::AppleMusicApi),
            document(crate::domain::LyricsSource::Manual),
            document(crate::domain::LyricsSource::QqMusic),
        ];
        apply_cache_policy(&mut entries, 1, true);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].source, crate::domain::LyricsSource::Manual);
    }
    #[test]
    fn legacy_unverified_cache_cannot_reintroduce_wrong_matches() {
        assert!(decode_local_cache("[]").is_none());
        assert_eq!(
            decode_local_cache(r#"{"match_version":2,"entries":[]}"#),
            Some(Vec::new())
        );
        assert!(decode_local_cache(r#"{"match_version":0,"entries":[]}"#).is_none());
    }

    #[test]
    fn shrinking_pool_from_thirty_to_ten_keeps_most_recent_in_order() {
        let mut entries: Vec<_> = (0..30)
            .map(|index| {
                let mut doc = document(crate::domain::LyricsSource::QqMusic);
                doc.track.title = format!("recent-{index}");
                doc
            })
            .collect();
        apply_cache_policy(&mut entries, 10, false);
        assert_eq!(entries.len(), 10);
        assert_eq!(
            entries
                .iter()
                .map(|doc| doc.track.title.clone())
                .collect::<Vec<_>>(),
            (0..10)
                .map(|index| format!("recent-{index}"))
                .collect::<Vec<_>>()
        );
    }
}
