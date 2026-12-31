import type { ThemeEditor } from './theme';
export type PlaybackState = 'Playing' | 'Paused' | 'Stopped' | 'Unknown';

export interface TrackIdentity {
  title: string;
  artist: string;
  album: string | null;
}

export type LyricsSource = 'appleMusicApi' | 'appleMusicCache' | 'qqMusic' | 'manual' | 'amllDb' | 'dummy';

export interface LyricWord {
  text: string;
  begin_ms: number;
  end_ms: number;
}

export interface LyricLine {
  begin_ms: number;
  end_ms: number | null;
  words: LyricWord[];
  text: string;
  translations?: LocalizedLyricText[];
  pronunciations?: LocalizedLyricText[];
}

export interface LocalizedLyricText { language: string; text: string; words?: LyricWord[] }
export type LyricsAuxiliaryMode = 'off' | 'translation' | 'pronunciation';

export interface LyricsDocument {
  track: TrackIdentity;
  source: LyricsSource;
  lines: LyricLine[];
  duration_ms: number | null;
  storage?: { apple_music_id: string | null; timing: LyricsTiming | null; localization_version?: number };
}

export type LyricsTiming = 'word' | 'line';
export type LyricsRefetchSource = 'all' | 'appleMusicApi' | 'appleMusicCache' | 'qqMusic';
export type LyricsPoolKind = 'cache' | 'manual';
export interface LyricsPoolEntry {
  id: string;
  revision: string;
  track: TrackIdentity;
  appleMusicId: string | null;
  timing: LyricsTiming;
  hasTranslation?: boolean;
  hasPronunciation?: boolean;
}
export interface LyricsPoolDetail {
  entry: LyricsPoolEntry;
  lyricsText: string;
}
export interface LyricsPoolValidation { timing: LyricsTiming; lineCount: number }

export interface MediaStatePayload {
  track: TrackIdentity;
  playback_state: PlaybackState;
  track_revision: number;
  revision: number;
}

export interface MediaPositionPayload {
  position_ms: number;
  duration_ms: number;
  playback_rate: number;
  track_revision: number;
  revision: number;
  sampled_at_ms?: number;
  discontinuity?: boolean;
  timeline_revision?: number;
}

export interface MediaSnapshotPayload {
  media: MediaStatePayload;
  position: MediaPositionPayload;
  lyrics: LyricsSnapshotPayload;
}

export interface LyricsSnapshotPayload {
  document: LyricsDocument | null;
  status: LyricsStatusPayload | null;
  track_revision: number;
  revision: number;
}

export type LyricsLoadState = 'loading' | 'loaded' | 'notFound' | 'error';

export interface LyricsStatusPayload {
  track: TrackIdentity;
  state: LyricsLoadState;
  message: string | null;
}

export interface LyricsWindowBounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface RuntimeLyricsTimeOffset {
  offsetMs: number;
  revision: number;
}

export interface LyricsLayout {
  lyricsAutoWrap: boolean;
  lyricsDoubleLine: boolean;
}

export interface AppSettings extends LyricsLayout {
  autoConvertTraditionalToSimplified: boolean;
  localCacheLimit: number;
  lyricsMaxRetries: number;
  lyricsAuxiliaryPreference: LyricsAuxiliaryMode;
  themeName: string;
  themeCss: string;
  themeEditor?: ThemeEditor | null;
  lyricsTimeOffsetMs: number;
  rememberLyricsWindowBounds: boolean;
  lyricsWindowAlwaysOnTop: boolean;
  followToolbarPointer: boolean;
  lyricsWindowBounds: LyricsWindowBounds | null;
}

export interface ThemeFile {
  name: string;
  css: string;
  editor?: ThemeEditor | null;
}

export interface QqSongCandidate {
  songId: number;
  songMid: string;
  track: TrackIdentity;
  durationMs: number | null;
}

export interface QqLyricsPreview {
  candidate: QqSongCandidate;
  lyricsText: string;
}

export interface LyricsSourceConfig {
  id: string;
  name: string;
  enabled: boolean;
  priority: number;
}

export interface AmApiTokens {
  authToken: string;
  mediaUserToken: string;
}

export interface DeveloperTokenExpiry {
  expiresAt: string;
  expired: boolean;
  remainingSeconds: number;
}

export interface AppConfig {
  lyricsSources: LyricsSourceConfig[];
  amApiTokens: AmApiTokens;
  autoChs: boolean;
}
