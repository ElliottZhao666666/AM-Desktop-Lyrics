<template>
  <main class="settings-shell" @contextmenu="handleContextMenu">
    <aside class="settings-sidebar">
      <div class="brand-mark"><img :src="appIcon" alt="AMDL" /><span>AMDL</span></div>
      <nav aria-label="设置分类">
        <button v-for="item in sections" :key="item.id" class="nav-item" :class="{ active: activeSection === item.id }" @click="activeSection = item.id">
          <component :is="item.icon" :size="17" /><span>{{ item.label }}</span>
        </button>
      </nav>
    </aside>

    <section class="settings-content">
      <header class="settings-header"><div><p class="eyebrow">AMDL</p><h1>{{ activeSection === 'shortcuts' ? '快捷键管理' : currentSection.label }}</h1></div></header>

      <div v-if="activeSection === 'general'" class="settings-list">
        <div class="setting-row"><div><strong>歌词时间偏移 (ms)</strong><p>调整后即时生效；点击“应用”后写入配置，并在下次运行时读取。</p></div><input :value="lyricsOffsetInput" class="offset-input" type="text" inputmode="numeric" @input="updateLyricsOffsetInput" /></div>
        <div class="setting-row"><div><strong>自动转换繁体歌词到简体</strong><p>显示歌词时自动转换为简体。</p></div><button class="switch" :class="{ on: settings.autoConvertTraditionalToSimplified }" role="switch" :aria-checked="settings.autoConvertTraditionalToSimplified" @click="settings.autoConvertTraditionalToSimplified = !settings.autoConvertTraditionalToSimplified"><span /></button></div>
        <div class="setting-row"><div><strong>保持歌词面板置顶</strong><p>让歌词面板保持在最前，锁定时解锁按钮显示在歌词上方。</p></div><button class="switch" :class="{ on: settings.lyricsWindowAlwaysOnTop }" role="switch" aria-label="保持歌词面板置顶" :aria-checked="settings.lyricsWindowAlwaysOnTop" @click="settings.lyricsWindowAlwaysOnTop = !settings.lyricsWindowAlwaysOnTop"><span /></button></div>
        <div class="setting-row">
          <div><strong>歌词自动折行</strong><p>长句自动换行居中显示。关闭后，超出面板宽度的歌词会随播放进度横向滚动。</p></div>
          <button class="switch" :class="{ on: settings.lyricsAutoWrap }" role="switch" aria-label="歌词自动折行" :aria-checked="settings.lyricsAutoWrap" @click="toggleLayout('wrap')"><span /></button>
        </div>
        <div class="setting-row" :class="{ 'layout-disabled': settings.lyricsAutoWrap }">
          <div><strong>使用双行歌词</strong><p>关闭自动折行后可上下交替显示当前句和下一句。显示翻译或注音时暂停预览下一句。</p></div>
          <button class="switch" :class="{ on: settings.lyricsDoubleLine }" role="switch" aria-label="使用双行歌词" :aria-checked="settings.lyricsDoubleLine" :disabled="settings.lyricsAutoWrap" @click="toggleLayout('double')"><span /></button>
        </div>
        <div class="setting-row">
          <div><strong>鼠标指针自动跟随上次点击的控制条按钮</strong><p>控制条重新排列时，指针跟随刚点击的按钮。主动移开鼠标即可停止跟随。</p></div>
          <button type="button" class="switch" :class="{ on: settings.followToolbarPointer }" role="switch" aria-label="鼠标指针自动跟随上次点击的控制条按钮" :aria-checked="!!settings.followToolbarPointer" @click="settings.followToolbarPointer = !settings.followToolbarPointer"><span /></button>
        </div>
        <div class="setting-row"><div><strong>记忆歌词面板位置和大小</strong><p>保存拖动和缩放后的歌词面板状态。</p></div><button class="switch" :class="{ on: settings.rememberLyricsWindowBounds }" role="switch" :aria-checked="settings.rememberLyricsWindowBounds" @click="settings.rememberLyricsWindowBounds = !settings.rememberLyricsWindowBounds"><span /></button></div>
        <div class="setting-row"><div><strong>缓存池歌曲数</strong><p>保存最近使用的歌词；减少数量并应用后，会立即移除超出数量的旧缓存。</p></div><input v-model.number="settings.localCacheLimit" class="number-input" type="number" min="1" max="50" step="1" /></div>
        <div class="setting-row"><div><strong>获取失败时最大重试次数</strong><p>首次获取失败后，最多自动重试指定次数；0 表示不自动重试。手动重新获取可重新开始。</p></div><select v-model.number="settings.lyricsMaxRetries" class="number-input" aria-label="获取失败时最大重试次数"><option v-for="count in [0, 1, 2, 3, 4, 5]" :key="count" :value="count">{{ count }}</option></select></div>
        <div class="setting-row"><div><strong>当有歌词翻译/注音时</strong><p>启动后使用此偏好；手动开关在本次运行中持续生效。</p></div><select v-model="settings.lyricsAuxiliaryPreference" class="preference-select" aria-label="当有歌词翻译/注音时"><option value="off">默认都不打开</option><option value="translation">默认打开，且优先打开翻译</option><option value="pronunciation">默认打开，且优先打开注音</option></select></div>
      </div>

      <div v-else-if="activeSection === 'appearance'" class="appearance-workspace">
        <div class="appearance-toolbar">
          <label>预设主题<select v-model="selectedPreset" @change="applyPreset"><option value="custom">自定义</option><option v-for="preset in PRESETS" :key="preset.id" :value="preset.id">{{ preset.name }}</option></select></label>
          <label>主题名称<input v-model="settings.themeName" class="theme-name" /></label>
          <div class="file-actions"><button class="icon-command" title="加载 .amdlcss" @click="importTheme"><FolderOpen :size="16" />加载</button><button class="icon-command" title="保存为 .amdlcss" @click="exportTheme"><Save :size="16" />导出</button></div>
        </div>

        <div class="appearance-grid">
          <div class="editor-pane">
            <section class="editor-section">
              <h2>整体文字</h2>
              <div class="control-grid">
                <label class="wide">字体<select v-model="fontChoice" @change="syncFontChoice"><option v-for="font in systemFonts" :key="font" :value="font">{{ font }}</option><option value="custom">自定义字体…</option></select></label>
                <label v-if="fontChoice === 'custom'" class="wide">自定义字体<input v-model="customFontFamily" placeholder="例如：霞鹜文楷" @input="syncCustomFont" /></label>
                <label>字号<input v-model.number="editor.fontSize" type="number" min="12" max="72" @input="syncCss" /></label>
                <label>字重<select v-model.number="editor.fontWeight" @change="syncCss"><option :value="400">常规</option><option :value="600">半粗</option><option :value="700">粗体</option><option :value="800">特粗</option><option :value="900">黑体</option></select></label>
                <label>对齐<select v-model="editor.align" @change="syncCss"><option value="left">左对齐</option><option value="center">居中</option><option value="right">右对齐</option></select></label>
                <label>透明度<input v-model.number="editor.opacity" type="range" min="10" max="100" @input="syncCss" /><span class="range-value">{{ editor.opacity }}%</span></label>
                <label class="check-label"><input v-model="editor.italic" type="checkbox" @change="syncCss" />倾斜</label>
              </div>
            </section>

            <TextStyleEditor title="普通歌词" :paint="editor.normal" @change="syncCss" />
            <TextStyleEditor title="高亮歌词" :paint="editor.active" @change="syncCss" />

            <section class="editor-section">
              <h2>进度条</h2>
              <div class="control-grid paint-controls">
                <label>填充<select v-model="editor.progress.mode" @change="syncCss"><option value="solid">纯色</option><option value="gradient">线性渐变</option></select></label>
                <label>颜色<input v-model="editor.progress.color" type="color" @input="syncCss" /></label>
                <label v-if="editor.progress.mode === 'gradient'">结束色<input v-model="editor.progress.colorEnd" type="color" @input="syncCss" /></label>
                <label v-if="editor.progress.mode === 'gradient'">角度<input v-model.number="editor.progress.angle" type="number" min="0" max="360" @input="syncCss" /></label>
              </div>
            </section>
          </div>

          <div class="preview-pane">
            <div class="preview-title">预览</div>
            <div class="theme-preview">
              <div class="amdl-lyrics"><div class="amdl-lyrics-stack"><div class="amdl-lyric-line">昨日的风停在窗外</div><div class="amdl-lyric-line is-active">此刻听见你在 Say Hi</div></div></div>
              <div class="preview-progress"><div class="amdl-progress-fill" style="width: 62%" /></div>
            </div>
            <div class="source-header"><span>CSS 源码</span><button class="text-command" @click="resetDefault">恢复默认</button></div>
            <textarea v-model="settings.themeCss" class="css-editor" spellcheck="false" @input="onCssInput" />
          </div>
        </div>
        <component :is="'style'">{{ settings.themeCss }}</component>
      </div>

      <fieldset v-else-if="activeSection === 'taskbar'" class="settings-list bar-settings" :disabled="!available || savingBar">
        <div class="setting-row">
          <div><strong>启用任务栏歌词</strong><p>{{ barHint }}</p></div>
          <button class="switch" role="switch" aria-label="启用任务栏歌词" :aria-checked="bar.enabled" :class="{ on: bar.enabled }" @click="changeBar({ enabled: !bar.enabled })"><span /></button>
        </div>
        <div class="setting-row">
          <div><strong>显示器</strong><p>连接多台显示器并在 Windows 中开启“在所有显示器上显示任务栏”后可选，否则使用主显示器。</p></div>
          <select class="preference-select" aria-label="显示器" :disabled="!environment.multiple" :value="selectedMonitor" @change="changeBar({ monitor: Number(($event.target as HTMLSelectElement).value) })">
            <option :value="0">主显示器{{ environment.displays?.length ? '（' + environment.displays[0] + '）' : '' }}</option>
            <option v-for="id in environment.displays?.slice(1)" :key="id" :value="id">显示器 {{ id }}</option>
          </select>
        </div>
        <div class="setting-row">
          <div><strong>歌词位置</strong><p>任务图标居中时可选择左右两侧。图标靠左时，歌词固定在右侧。</p></div>
          <select class="preference-select" aria-label="歌词位置" :disabled="!environment.centered" :value="environment.centered ? bar.side : 'right'" @change="changeBar({ side: ($event.target as HTMLSelectElement).value as TaskbarConfig['side'] })">
            <option value="left">任务栏左侧</option><option value="right">任务栏右侧</option>
          </select>
        </div>
        <div class="setting-row">
          <div><strong>歌词面板最大宽度</strong><p>自适应填满所选空位。空位不够时自动缩窄，低于 120 像素时暂用桌面歌词。</p></div>
          <select class="preference-select" aria-label="歌词面板最大宽度" :value="bar.width" @change="changeBar({ width: Number(($event.target as HTMLSelectElement).value) })">
            <option :value="0">自适应</option><option v-for="w in [160,200,230,260,300,360,420]" :key="w" :value="w">{{ w }} px</option>
          </select>
        </div>
        <div class="setting-row">
          <div><strong>歌词样式</strong><p>根据任务栏底色选择文字颜色。跟随系统时使用 Windows 的系统主题。</p></div>
          <select class="preference-select" aria-label="歌词样式" :value="bar.style" @change="changeBar({ style: ($event.target as HTMLSelectElement).value as TaskbarConfig['style'] })">
            <option value="system">跟随系统主题</option><option value="dark">深色文字（浅色背景）</option><option value="light">浅色文字（深色背景）</option>
          </select>
        </div>
        <div class="setting-row">
          <div><strong>使用双行歌词</strong><p>交替预览下一句。关闭后只显示当前句。长句只横向滚动，翻译或注音占第二行。</p></div>
          <button class="switch" role="switch" aria-label="任务栏使用双行歌词" :aria-checked="bar.doubleLine" :class="{ on: bar.doubleLine }" @click="changeBar({ doubleLine: !bar.doubleLine })"><span /></button>
        </div>
        <div v-for="row in alignments" :key="row.key" class="setting-row">
          <div><strong>{{ row.title }}</strong><p>{{ row.description }}</p></div>
          <select class="preference-select" :aria-label="row.title" :value="bar[row.key]" :disabled="row.key === 'panel' && !bar.width" @change="changeBar({ [row.key]: ($event.target as HTMLSelectElement).value })">
            <option value="left">靠左</option><option value="center">居中</option><option value="right">靠右</option>
          </select>
        </div>
      </fieldset>

      <ShortcutManager v-else-if="activeSection === 'shortcuts'" />

      <div v-else-if="activeSection === 'logs'" class="logs-workspace">
        <div class="logs-toolbar">
          <button class="icon-command" title="重新读取当前日志" @click="refreshLog"><RefreshCw :size="16" />刷新日志</button>
          <button class="icon-command" title="在资源管理器中打开日志目录" @click="openLogDirectory"><FolderOpen :size="16" />打开日志目录</button>
        </div>
        <textarea :value="logText" class="log-viewer" readonly spellcheck="false" aria-label="当前运行日志" />
      </div>

      <div v-else-if="activeSection === 'lyricsMatch'" class="match-workspace">
        <div class="now-playing-strip">
          <div class="track-summary">
            <strong>{{ currentTrack.title || '等待播放...' }}</strong>
            <span>{{ currentTrack.artist || '暂无艺人信息' }}</span>
            <small>{{ currentTrack.album || '暂无专辑信息' }}</small>
          </div>
          <div class="match-quick-actions">
            <LyricsRefreshButton :disabled="!canMatch || matchBusy" :busy="actionBusy" @refresh="refetchLyrics" />
          </div>
        </div>

        <form class="match-search-form" @submit.prevent="searchLyrics">
          <label>歌名<input v-model="matchQuery.title" autocomplete="off" /></label>
          <label>艺人<input v-model="matchQuery.artist" autocomplete="off" /></label>
          <label>专辑<input v-model="matchQuery.album" autocomplete="off" /></label>
          <button class="button primary search-button" type="submit" :disabled="matchBusy || !matchQuery.title.trim()"><Search :size="16" />搜索</button>
        </form>

        <div class="match-grid">
          <section class="match-results" aria-label="QQ 音乐搜索结果">
            <div class="pane-heading"><span>搜索结果</span><small>{{ matchCandidates.length }} 首</small></div>
            <div v-if="searchBusy && !matchCandidates.length" class="match-placeholder">正在搜索 QQ 音乐…</div>
            <div v-else-if="!matchCandidates.length" class="match-placeholder">输入曲目信息后开始搜索</div>
            <button
              v-for="candidate in matchCandidates"
              :key="candidate.songMid"
              type="button"
              class="candidate-row"
              :class="{ selected: selectedCandidate?.songMid === candidate.songMid }"
              @click="selectCandidate(candidate)"
            >
              <span class="candidate-title">{{ candidate.track.title }}</span>
              <span>{{ candidate.track.artist || '未知艺人' }}</span>
              <span>{{ candidate.track.album || '未知专辑' }}</span>
              <time>{{ formatDuration(candidate.durationMs) }}</time>
            </button>
          </section>

          <section class="lyrics-preview-pane">
            <div class="pane-heading"><span>歌词全文预览</span><small>{{ selectedCandidate?.track.title || '未选择' }}</small></div>
            <textarea :value="previewText" class="lyrics-preview" readonly spellcheck="false" aria-label="选中歌曲歌词全文" />
            <div class="apply-lyrics-actions"><button class="button secondary apply-lyrics-button" :disabled="!selectedCandidate || !previewText || matchBusy || !canMatch" @click="applySelectedLyrics"><Check :size="16" />应用此歌词</button><button class="button primary apply-lyrics-button" :disabled="!selectedCandidate || !previewText || matchBusy || !canMatch" @click="applyAndAlwaysUseSelectedLyrics"><Check :size="16" />应用并加入手动匹配池</button></div>
          </section>
        </div>
      </div>

      <div v-else-if="activeSection === 'lyricsSources'" class="sources-workspace">
        <div class="sources-intro"><strong>歌词获取渠道</strong><p>按优先级依次尝试启用的歌词获取渠道。</p></div>
        <div class="source-list">
          <div v-for="source in sortedLyricsSources" :key="source.id" class="source-card" :class="{ disabled: source.id === 'neteaseMusic' }">
            <div class="source-order">{{ source.priority }}</div>
            <div class="source-info"><strong>{{ source.name }}</strong><p>{{ source.id === 'appleMusicApi' ? '使用 Apple Music API 获取逐字或逐行歌词，需要配置 Token。' : source.id === 'appleMusicCache' ? '扫描 Apple Music Windows 客户端的本地缓存，与 AMDL 缓存池相互独立。' : source.id === 'qqMusic' ? '在线搜索并匹配 QQ 音乐歌词。' : source.id === 'neteaseMusic' ? '暂未开放。' : '使用手动匹配池中的对应歌词。' }}</p></div>
            <button v-if="source.id === 'appleMusicApi'" class="text-command" @click="tokensExpanded = !tokensExpanded">{{ tokensExpanded ? '收起 Token' : '配置 Token' }}</button>
            <button class="switch" :class="{ on: source.enabled }" :disabled="source.id === 'neteaseMusic'" role="switch" :aria-checked="source.enabled" @click="source.enabled = !source.enabled"><span /></button>
          </div>
        </div>
        <div v-if="tokensExpanded" class="token-panel">
          <label>Authorization Token<input v-model="config.amApiTokens.authToken" type="password" autocomplete="off" @input="tokenExpiryMessage = ''" /></label>
          <div class="token-expiry-row"><button class="text-command" :disabled="tokenExpiryChecking || !config.amApiTokens.authToken.trim()" @click="inspectDeveloperToken">{{ tokenExpiryChecking ? '检测中…' : '检测有效期' }}</button><span class="token-expiry-result" :class="{ error: tokenExpiryError }" role="status">{{ tokenExpiryMessage }}</span></div>
          <p v-if="tokenExpiryMessage">读取 Token 声明的到期时间；实际可用性以 Apple Music 接口响应为准。</p>
          <label>Media User Token<input v-model="config.amApiTokens.mediaUserToken" type="password" autocomplete="off" /></label>
          <button class="text-command" @click="openExternal('https://amdl.ybjun.com/help/get-token')">Token 获取教程</button>
          <p>Token 仅保存在本机配置中，点击底部“保存并生效”后才会写入。</p>
        </div>
      </div>

      <LyricsPoolManager v-else-if="activeSection === 'lyricsPool'" />

      <div v-else class="about-panel">
        <div class="about-content">
          <!-- 核心标志与版本信息 -->
          <img class="about-logo" :src="appIcon" alt="AMDL 软件图标" />
          <h1 class="about-app-name">Apple Music Desktop Lyrics</h1>
          <p class="about-version">版本 {{ appVersion }}</p>

          <div class="about-divider"></div>

          <!-- 版权与作者信息 -->
          <p class="about-copyright">
            Designed & Developed by 
            <a href="https://www.ybjun.com" @click.prevent="openExternal('https://www.ybjun.com')">月半菌</a>
          </p>
          
          <p class="about-license">© 2026-2027 月半菌. All rights reserved.</p>
          <p class="about-license">本软件遵循 MIT 开源协议发布，详见 <a href="https://opensource.org/licenses/MIT" @click.prevent="openExternal('https://opensource.org/licenses/MIT')">LICENSE</a>。</p>
          <!-- 外部链接与操作区 -->
          <div class="about-links">
            <button class="link-button" @click.prevent="openExternal('https://amdl.ybjun.com')">
              <Globe :size="15" /> 官方网站
            </button>
            <button class="link-button" @click.prevent="openExternal('https://github.com/ElliottZhao666666/AM-Desktop-Lyrics')">
              <GitBranch :size="15" /> GitHub 仓库
            </button>
            <button class="link-button" type="button" :disabled="isCheckingUpdate" @click="checkForUpdates">
              <RefreshCw :size="15" :class="{ spin: isCheckingUpdate }" /> 检查更新
            </button>
          </div>
        </div>
      </div>

      <footer v-if="activeSection !== 'shortcuts'" class="settings-footer"><span class="save-message">{{ message }}</span><div v-if="activeSection === 'general' || activeSection === 'appearance' || activeSection === 'lyricsSources'" class="footer-actions"><button class="button secondary" @click="closeWindow">取消</button><button class="button primary" @click="saveAll">{{ activeSection === 'lyricsSources' ? '保存并生效' : '应用' }}</button></div></footer>
    </section>
  </main>
</template>

<script setup lang="ts">
import { computed, customRef, onMounted, onUnmounted, ref, watch } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { emitTo, listen, type UnlistenFn } from '@tauri-apps/api/event';
import { message as showMessage, open, save } from '@tauri-apps/plugin-dialog';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { ask } from '@tauri-apps/plugin-dialog';
import { openUrl } from '@tauri-apps/plugin-opener';
import { relaunch } from '@tauri-apps/plugin-process';
import { check, type Update } from '@tauri-apps/plugin-updater';
import { PanelBottom, Keyboard, Check, CloudDownload, Database, FileText, FolderOpen, Info, Palette, RefreshCw, Save, Search, Settings2, Globe, GitBranch } from '@lucide/vue';
import type { AppConfig, AppSettings, DeveloperTokenExpiry, LyricsRefetchSource, MediaSnapshotPayload, MediaStatePayload, QqLyricsPreview, QqSongCandidate, RuntimeLyricsTimeOffset, ThemeFile, TrackIdentity } from '../types';
import { buildThemeCss, cloneEditor, mergeThemeCss, restoreThemeEditor, DEFAULT_EDITOR, DEFAULT_THEME_CSS, PRESETS, type ThemeEditor } from '../theme';
import TextStyleEditor from './TextStyleEditor.vue';
import LyricsPoolManager from './LyricsPoolManager.vue';
import LyricsRefreshButton from './LyricsRefreshButton.vue';
import ShortcutManager from './ShortcutManager.vue';
import appIcon from '../../app-icon.png';

import { defaultTaskbar, type TaskbarConfig } from '../taskbar';
const bar = ref(defaultTaskbar());
const savingBar = ref(false);
const environment = ref({ supported: false, horizontal: true, centered: true, auto_hide: false, multiple: false, displays: [] as number[] });
const selectedMonitor = computed(() => environment.value.multiple && environment.value.displays.slice(1).includes(bar.value.monitor) ? bar.value.monitor : 0);
const available = computed(() => environment.value.supported && environment.value.horizontal && !environment.value.auto_hide);
const barHint = computed(() => environment.value.auto_hide
  ? '任务栏歌词已停用。请先在 Windows 任务栏行为中关闭“自动隐藏任务栏”。'
  : !environment.value.supported
  ? '仅支持 Windows 11 新版资源管理器的顶部或底部任务栏。当前未识别到兼容的任务栏。'
  : !environment.value.horizontal ? '请先在 Windows 任务栏设置中将任务栏移至屏幕顶部或底部。'
  : '仅支持 Windows 11 新版任务栏的顶部或底部。更改自动保存，悬停歌词可打开控制条。');
const alignments = [
  { key: 'panel', title: '面板在空位中的位置', description: '固定宽度小于任务栏空位时，选择将整个面板放在哪里。' },
  { key: 'block', title: '整组歌词在面板中的位置', description: '以最长的一行为准，将歌词和翻译作为一个整体在面板内移动。' },
  { key: 'lines', title: '多行文字对齐方式', description: '两行长度不同时，选择较短的一行与较长的一行如何对齐。' },
] as const;
async function changeBar(patch: Partial<TaskbarConfig>) {
  savingBar.value = true;
  try { await invoke('save_taskbar', { config: { ...bar.value, ...patch } }); }
  catch (error) { message.value = String(error); }
  finally { savingBar.value = false; }
}
const barEvents: UnlistenFn[] = [];
onMounted(async () => {
  barEvents.push(await listen<TaskbarConfig>('taskbar-config', e => { bar.value = e.payload; }));
  barEvents.push(await listen<typeof environment.value>('taskbar-environment', e => { environment.value = e.payload; }));
  const status = await invoke<[TaskbarConfig, typeof environment.value]>('taskbar_status').catch(() => null);
  if (status) [bar.value, environment.value] = status;
});
onUnmounted(() => barEvents.forEach(stop => stop()));

const appVersion = __APP_VERSION__;

const sections = [{ id: 'general', label: '通用', icon: Settings2 }, { id: 'appearance', label: '外观', icon: Palette }, { id: 'taskbar', label: '任务栏歌词', icon: PanelBottom }, { id: 'lyricsMatch', label: '匹配歌词', icon: Search }, { id: 'lyricsSources', label: '歌词渠道', icon: CloudDownload }, { id: 'lyricsPool', label: '歌词池管理', icon: Database }, { id: 'shortcuts', label: '快捷键', icon: Keyboard }, { id: 'logs', label: '日志', icon: FileText }, { id: 'about', label: '关于', icon: Info }] as const;
const activeSection = ref<typeof sections[number]['id']>('general');
const settings = ref<AppSettings>({
  autoConvertTraditionalToSimplified: true,
  localCacheLimit: 10,
  lyricsMaxRetries: 3,
  lyricsAuxiliaryPreference: 'off',
  themeName: 'AMDL 默认',
  themeCss: DEFAULT_THEME_CSS,
  lyricsTimeOffsetMs: 0,
  rememberLyricsWindowBounds: false,
  lyricsWindowAlwaysOnTop: true,
  lyricsAutoWrap: true,
  lyricsDoubleLine: false,
  followToolbarPointer: true,
  lyricsWindowBounds: null,
});
const editor = ref<ThemeEditor>(cloneEditor(DEFAULT_EDITOR));
const selectedPreset = ref('default');
const customFontFamily = ref('');
const fontChoice = ref('Microsoft YaHei UI');
let previousEditor = cloneEditor(DEFAULT_EDITOR);
let savedSettings: AppSettings | null = null;
let savedConfig: AppConfig | null = null;
let offsetBeforeEdit: number | null = null;
let lastOwnOffsetRevision = -1;
const systemFonts = ref<string[]>(['Microsoft YaHei UI']);
let messageTimer: ReturnType<typeof setTimeout> | undefined;
const message = customRef<string>((track, trigger) => {
  let text = '';
  return {
    get() { track(); return text; },
    set(value) {
      clearTimeout(messageTimer);
      text = value;
      trigger();
      if (value) messageTimer = setTimeout(() => { text = ''; trigger(); }, 5000);
    },
  };
});
onUnmounted(() => clearTimeout(messageTimer));
const logText = ref('');
const currentTrack = ref<TrackIdentity>({ title: '等待播放...', artist: '', album: null });
const matchQuery = ref({ title: '', artist: '', album: '' });
const matchCandidates = ref<QqSongCandidate[]>([]);
const selectedCandidate = ref<QqSongCandidate | null>(null);
const previewText = ref('');
const searchBusy = ref(false);
const previewBusy = ref(false);
const actionBusy = ref(false);
const matchBusy = computed(() => searchBusy.value || previewBusy.value || actionBusy.value);
let searchGeneration = 0;
let previewGeneration = 0;
let actionGeneration = 0;
const isCheckingUpdate = ref(false);
const currentSection = computed(() => sections.find((item) => item.id === activeSection.value) ?? sections[0]);
const canMatch = computed(() => Boolean(currentTrack.value.title.trim() && currentTrack.value.artist.trim() && currentTrack.value.title !== '等待播放...'));
let unlistenLyricsTimeOffset: UnlistenFn | null = null;
let unlistenMediaState: UnlistenFn | null = null;
let unlistenOpened: UnlistenFn | null = null;
let unlistenClosed: UnlistenFn | null = null;
let unlistenTopmost: UnlistenFn | null = null;
let topmostEventVersion = 0;
let windowLifecycle = Promise.resolve();
let mediaStateRevision = -1;
let mediaTrackRevision = -1;
let lyricsTimeOffsetRevision = -1;
let latestLyricsTimeOffset: RuntimeLyricsTimeOffset = { offsetMs: 0, revision: -1 };
let pendingLyricsOffsetUpdate: Promise<void> = Promise.resolve();
const lyricsOffsetInput = ref('0');
const config = ref<AppConfig>({ lyricsSources: [], amApiTokens: { authToken: '', mediaUserToken: '' }, autoChs: true });
const tokensExpanded = ref(false);
const tokenExpiryMessage = ref('');
const tokenExpiryError = ref(false);
const tokenExpiryChecking = ref(false);
async function inspectDeveloperToken() {
  const token = config.value.amApiTokens.authToken;
  tokenExpiryChecking.value = true;
  tokenExpiryMessage.value = '';
  try {
    const result = await invoke<DeveloperTokenExpiry>('inspect_apple_developer_token', { token });
    if (token !== config.value.amApiTokens.authToken) return;
    const date = new Intl.DateTimeFormat('zh-CN', { year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false, timeZoneName: 'short' }).format(new Date(result.expiresAt));
    tokenExpiryError.value = result.expired;
    tokenExpiryMessage.value = result.expired ? `已过期，到期时间：${date}` : `到期时间：${date}（剩余 ${Math.ceil(result.remainingSeconds / 86400)} 天）`;
  } catch (error) {
    if (token !== config.value.amApiTokens.authToken) return;
    tokenExpiryError.value = true;
    tokenExpiryMessage.value = String(error);
  } finally { tokenExpiryChecking.value = false; }
}
const sortedLyricsSources = computed(() => [...config.value.lyricsSources].sort((a, b) => a.priority - b.priority));

watch(activeSection, (section) => {
  if (section === 'logs') void refreshLog();
});

function applyLyricsTimeOffset(payload: RuntimeLyricsTimeOffset) {
  if (payload.revision < lyricsTimeOffsetRevision) return;
  lyricsTimeOffsetRevision = payload.revision;
  latestLyricsTimeOffset = payload;
  settings.value.lyricsTimeOffsetMs = payload.offsetMs;
  lyricsOffsetInput.value = String(payload.offsetMs);
}

onMounted(async () => {
  try {
    unlistenTopmost = await listen<boolean>('lyrics-window-topmost-changed', (event) => {
      topmostEventVersion++;
      settings.value.lyricsWindowAlwaysOnTop = event.payload;
      if (savedSettings) savedSettings.lyricsWindowAlwaysOnTop = event.payload;
    });
    unlistenLyricsTimeOffset = await listen<RuntimeLyricsTimeOffset>('lyrics-time-offset-changed', (event) => {
      applyLyricsTimeOffset(event.payload);
    });
    unlistenMediaState = await listen<MediaStatePayload>('media-state-changed', (event) => applyMediaState(event.payload));
    unlistenOpened = await listen('settings-opened', () => { windowLifecycle = windowLifecycle.then(reloadSettings).catch((error) => { message.value = String(error); }); });
    unlistenClosed = await listen('settings-closed', () => { windowLifecycle = windowLifecycle.then(discardEdits).catch((error) => { message.value = String(error); }); });
    await reloadSettings();
  } catch (error) { message.value = String(error); }
});

async function reloadSettings() {
    const initialTopmostVersion = topmostEventVersion;
    const [loadedSettings, loadedConfig, runtimeOffset, fonts, mediaSnapshot] = await Promise.allSettled([
      invoke<AppSettings>('get_settings'),
      invoke<AppConfig>('get_config'),
      invoke<RuntimeLyricsTimeOffset>('get_runtime_lyrics_time_offset'),
      invoke<string[]>('get_system_fonts'),
      invoke<MediaSnapshotPayload>('get_media_snapshot'),
    ]);
    if (loadedSettings.status === 'fulfilled') {
      const latestTopmost = settings.value.lyricsWindowAlwaysOnTop;
      settings.value = loadedSettings.value;
      settings.value.lyricsAutoWrap ??= true;
      settings.value.lyricsDoubleLine = !settings.value.lyricsAutoWrap && !!settings.value.lyricsDoubleLine;
      if (topmostEventVersion !== initialTopmostVersion) settings.value.lyricsWindowAlwaysOnTop = latestTopmost;
      lyricsOffsetInput.value = String(loadedSettings.value.lyricsTimeOffsetMs);
    } else message.value = String(loadedSettings.reason);
    if (loadedConfig.status === 'fulfilled') config.value = loadedConfig.value;
    else message.value = String(loadedConfig.reason);
    if (runtimeOffset.status === 'fulfilled') applyLyricsTimeOffset(runtimeOffset.value);
    if (latestLyricsTimeOffset.revision >= 0) applyLyricsTimeOffset(latestLyricsTimeOffset);
    if (fonts.status === 'fulfilled' && fonts.value.length > 0) systemFonts.value = fonts.value;
    if (mediaSnapshot.status === 'fulfilled') applyMediaState(mediaSnapshot.value.media);
    hydrateTheme();
    savedSettings = JSON.parse(JSON.stringify(settings.value));
    savedConfig = JSON.parse(JSON.stringify(config.value));
}

onUnmounted(() => { unlistenLyricsTimeOffset?.(); unlistenMediaState?.(); unlistenOpened?.(); unlistenClosed?.(); unlistenTopmost?.(); });

function applyMediaState(payload: MediaStatePayload) {
  if (payload.revision < mediaStateRevision) return;
  mediaStateRevision = payload.revision;
  const changed = payload.track_revision !== mediaTrackRevision;
  mediaTrackRevision = payload.track_revision;
  updateCurrentTrack(payload.track, changed);
}

function updateCurrentTrack(track: TrackIdentity, changedRevision = false) {
  const changed = changedRevision || track.title !== currentTrack.value.title || track.artist !== currentTrack.value.artist || track.album !== currentTrack.value.album;
  currentTrack.value = track;
  if (!changed) return;
  searchGeneration++; previewGeneration++; actionGeneration++;
  searchBusy.value = false; previewBusy.value = false; actionBusy.value = false;
  if (activeSection.value === 'lyricsMatch') message.value = '';
  matchQuery.value = { title: track.title === '等待播放...' ? '' : track.title, artist: track.artist, album: track.album ?? '' };
  matchCandidates.value = [];
  selectedCandidate.value = null;
  previewText.value = '';
}

function queryTrack(): TrackIdentity {
  return { title: matchQuery.value.title.trim(), artist: matchQuery.value.artist.trim(), album: matchQuery.value.album.trim() || null };
}

function formatDuration(durationMs: number | null) {
  if (durationMs === null) return '--:--';
  const seconds = Math.round(durationMs / 1000);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}

async function refetchLyrics(source: LyricsRefetchSource) {
  if (!canMatch.value || matchBusy.value) return;
  const generation = ++actionGeneration;
  actionBusy.value = true;
  message.value = '正在重新获取歌词…';
  try {
    const found = await invoke<boolean>('refetch_lyrics', { track: { ...currentTrack.value }, source });
    if (generation === actionGeneration) message.value = found ? '歌词已重新获取并显示' : '未找到可信匹配歌词';
  } catch (error) { if (generation === actionGeneration) message.value = `重新获取失败：${String(error)}`; }
  finally { if (generation === actionGeneration) actionBusy.value = false; }
}

async function searchLyrics() {
  const generation = ++searchGeneration;
  previewGeneration++; previewBusy.value = false;
  searchBusy.value = true;
  matchCandidates.value = [];
  selectedCandidate.value = null;
  previewText.value = '';
  try {
    const candidates = await invoke<QqSongCandidate[]>('search_qq_lyrics', { track: queryTrack() });
    if (generation !== searchGeneration) return;
    matchCandidates.value = candidates;
    if (!matchCandidates.value.length) await showMessage('没有找到候选歌曲', { title: 'AMDL', kind: 'info' });
  } catch (error) { if (generation === searchGeneration) await showMessage(String(error), { title: '搜索失败', kind: 'error' }); }
  finally { if (generation === searchGeneration) searchBusy.value = false; }
}

async function selectCandidate(candidate: QqSongCandidate) {
  const generation = ++previewGeneration;
  selectedCandidate.value = candidate;
  previewText.value = '';
  previewBusy.value = true;
  try {
    const preview = await invoke<QqLyricsPreview>('preview_qq_lyrics', { candidate });
    if (generation === previewGeneration) previewText.value = preview.lyricsText;
  } catch (error) { if (generation === previewGeneration) await showMessage(String(error), { title: '预览失败', kind: 'error' }); }
  finally { if (generation === previewGeneration) previewBusy.value = false; }
}

async function applySelectedLyrics() {
  if (!selectedCandidate.value) return;
  const generation = ++actionGeneration;
  actionBusy.value = true;
  try {
    await invoke('apply_manual_lyrics', { track: currentTrack.value, candidate: selectedCandidate.value });
    if (generation === actionGeneration) await showMessage('歌词已应用并保存到缓存池', { title: 'AMDL', kind: 'info' });
  } catch (error) { if (generation === actionGeneration) await showMessage(String(error), { title: '应用失败', kind: 'error' }); }
  finally { if (generation === actionGeneration) actionBusy.value = false; }
}

async function applyAndAlwaysUseSelectedLyrics() {
  if (!selectedCandidate.value) return;
  const generation = ++actionGeneration;
  actionBusy.value = true;
  try { await invoke('apply_custom_lyrics', { track: currentTrack.value, candidate: selectedCandidate.value }); if (generation === actionGeneration) await showMessage('歌词已应用并加入手动匹配池', { title: 'AMDL', kind: 'info' }); }
  catch (error) { if (generation === actionGeneration) await showMessage(String(error), { title: '应用失败', kind: 'error' }); }
  finally { if (generation === actionGeneration) actionBusy.value = false; }
}

function hydrateTheme() {
  editor.value = restoreThemeEditor(settings.value.themeCss, settings.value.themeEditor);
  previousEditor = cloneEditor(editor.value);
  fontChoice.value = systemFonts.value.includes(editor.value.fontFamily) ? editor.value.fontFamily : 'custom';
  customFontFamily.value = editor.value.fontFamily;
  selectedPreset.value = PRESETS.find((preset) => preset.name === settings.value.themeName && buildThemeCss(preset.editor) === settings.value.themeCss)?.id ?? 'custom';
}
function syncCss() {
  settings.value.themeCss = mergeThemeCss(settings.value.themeCss, previousEditor, editor.value);
  settings.value.themeEditor = cloneEditor(editor.value);
  previousEditor = cloneEditor(editor.value);
  selectedPreset.value = 'custom';
}
function syncFontChoice() {
  editor.value.fontFamily = fontChoice.value === 'custom' ? customFontFamily.value || 'Microsoft YaHei UI' : fontChoice.value;
  syncCss();
}
function syncCustomFont() { editor.value.fontFamily = customFontFamily.value || 'Microsoft YaHei UI'; syncCss(); }
function onCssInput() { settings.value.themeEditor = null; hydrateTheme(); selectedPreset.value = 'custom'; }
function applyPreset() { const preset = PRESETS.find((item) => item.id === selectedPreset.value); if (!preset) return; editor.value = cloneEditor(preset.editor); settings.value.themeName = preset.name; settings.value.themeCss = buildThemeCss(editor.value); settings.value.themeEditor = cloneEditor(editor.value); previousEditor = cloneEditor(editor.value); fontChoice.value = systemFonts.value.includes(editor.value.fontFamily) ? editor.value.fontFamily : 'custom'; customFontFamily.value = editor.value.fontFamily; }
function resetDefault() { selectedPreset.value = 'default'; applyPreset(); }

function applyRuntimeLyricsOffset() {
  const rawValue: unknown = settings.value.lyricsTimeOffsetMs;
  if (rawValue === '') return;
  const value = Number(rawValue);
  if (!Number.isFinite(value)) return;
  settings.value.lyricsTimeOffsetMs = Math.trunc(value);
  const offsetMs = settings.value.lyricsTimeOffsetMs;
  if (offsetBeforeEdit === null) offsetBeforeEdit = latestLyricsTimeOffset.offsetMs;
  pendingLyricsOffsetUpdate = pendingLyricsOffsetUpdate.then(async () => {
    try {
      const payload = await invoke<RuntimeLyricsTimeOffset>('set_runtime_lyrics_time_offset', { offsetMs });
      lastOwnOffsetRevision = payload.revision;
      applyLyricsTimeOffset(payload);
    } catch (error) {
      message.value = String(error);
    }
  });
}

function updateLyricsOffsetInput(event: Event) {
  const value = (event.target as HTMLInputElement).value;
  lyricsOffsetInput.value = value;
  if (value === '' || value === '-') return;
  if (!Number.isFinite(Number(value))) return;
  settings.value.lyricsTimeOffsetMs = Math.trunc(Number(value));
  applyRuntimeLyricsOffset();
}

function handleContextMenu(event: MouseEvent) {
  const target = event.target as HTMLElement | null;
  if (target?.closest('input, textarea, [contenteditable="true"]')) return;
  event.preventDefault();
}

async function importTheme() {
  const path = await open({ multiple: false, filters: [{ name: 'AMDL 主题', extensions: ['amdlcss'] }] });
  if (!path) return;
  try { const theme = await invoke<ThemeFile>('import_theme_file', { path }); settings.value.themeName = theme.name; settings.value.themeCss = theme.css; settings.value.themeEditor = theme.editor; hydrateTheme(); selectedPreset.value = 'custom'; message.value = `已加载 ${theme.name}`; } catch (error) { message.value = String(error); }
}
async function exportTheme() {
  const path = await save({ defaultPath: `${settings.value.themeName || 'AMDL主题'}.amdlcss`, filters: [{ name: 'AMDL 主题', extensions: ['amdlcss'] }] });
  if (!path) return;
  try { await invoke('export_theme_file', { path, name: settings.value.themeName, css: settings.value.themeCss, editor: settings.value.themeEditor ?? cloneEditor(editor.value) }); message.value = '主题已导出'; } catch (error) { message.value = String(error); }
}
async function refreshLog() {
  try {
    logText.value = await invoke<string>('read_current_log');
    message.value = '';
  } catch (error) {
    message.value = String(error);
  }
}
async function openLogDirectory() {
  try {
    await invoke('open_log_dir');
    message.value = '';
  } catch (error) {
    message.value = String(error);
  }
}
function previewLayout() {
  const { lyricsAutoWrap, lyricsDoubleLine } = settings.value;
  void emitTo('main', 'lyrics-layout-preview', { lyricsAutoWrap, lyricsDoubleLine })
    .catch(error => { message.value = String(error); });
}

function toggleLayout(option: 'wrap' | 'double') {
  const current = settings.value;
  if (option === 'wrap') {
    current.lyricsAutoWrap = !current.lyricsAutoWrap;
    current.lyricsDoubleLine = false;
  } else if (!current.lyricsAutoWrap) {
    current.lyricsDoubleLine = !current.lyricsDoubleLine;
  }
  previewLayout();
}

async function saveSettings() {
  settings.value.localCacheLimit = Math.max(1, Math.min(50, Math.round(settings.value.localCacheLimit || 10)));
  const rawLyricsTimeOffset: unknown = settings.value.lyricsTimeOffsetMs;
  if (rawLyricsTimeOffset === '' || !Number.isFinite(Number(rawLyricsTimeOffset))) {
    settings.value.lyricsTimeOffsetMs = latestLyricsTimeOffset.offsetMs;
  }
  await pendingLyricsOffsetUpdate;
  settings.value.lyricsTimeOffsetMs = latestLyricsTimeOffset.offsetMs;
  try { await invoke('save_settings', { settings: settings.value }); config.value.autoChs = settings.value.autoConvertTraditionalToSimplified; savedSettings = JSON.parse(JSON.stringify(settings.value)); if (savedConfig) savedConfig.autoChs = config.value.autoChs; offsetBeforeEdit = null; message.value = '已应用'; } catch (error) { message.value = String(error); }
}
async function saveAll() {
  if (activeSection.value === 'lyricsSources') {
    try { await invoke('save_config', { config: config.value }); settings.value.autoConvertTraditionalToSimplified = config.value.autoChs; if (savedSettings) savedSettings.autoConvertTraditionalToSimplified = config.value.autoChs; savedConfig = JSON.parse(JSON.stringify(config.value)); message.value = '配置已保存并生效'; } catch (error) { message.value = String(error); }
    return;
  }
  await saveSettings();
}
async function discardEdits() {
  await pendingLyricsOffsetUpdate;
  if (offsetBeforeEdit !== null && latestLyricsTimeOffset.revision === lastOwnOffsetRevision) {
    applyLyricsTimeOffset(await invoke<RuntimeLyricsTimeOffset>('set_runtime_lyrics_time_offset', { offsetMs: offsetBeforeEdit, expectedRevision: lastOwnOffsetRevision }));
  }
  offsetBeforeEdit = null;
  if (savedSettings) {
    settings.value = JSON.parse(JSON.stringify(savedSettings));
    previewLayout();
  }
  if (savedConfig) config.value = JSON.parse(JSON.stringify(savedConfig));
  if (latestLyricsTimeOffset.revision >= 0) applyLyricsTimeOffset(latestLyricsTimeOffset);
  hydrateTheme();
}
async function closeWindow() { try { await discardEdits(); await getCurrentWindow().hide(); } catch (error) { message.value = String(error); } }
async function openExternal(url: string) {
  try { await openUrl(url); } catch (error) { message.value = String(error); }
}

async function checkForUpdates() {
  if (isCheckingUpdate.value) return;
  isCheckingUpdate.value = true;
  let update: Update | null = null;
  message.value = '正在检查更新…';
  try {
    update = await check({ timeout: 15000 });
    if (!update) {
      message.value = '当前已是最新版本';
      await showMessage('当前已是最新版本', { title: 'AMDL', kind: 'info' });
      return;
    }
    const releaseNotes = update.body?.trim() || '暂无更新日志';
    const confirmed = await ask(
      `发现新版本 ${update.version}\n\n${releaseNotes}\n\n是否立即下载并安装？`,
      { title: 'AMDL 更新', kind: 'info' },
    );
    if (!confirmed) { message.value = '已取消更新'; return; }
    message.value = '正在下载并安装更新…';
    let received = 0;
    let total = 0;
    await update.downloadAndInstall((event) => {
      if (event.event === 'Started') { received = 0; total = event.data.contentLength ?? 0; }
      else if (event.event === 'Progress') {
        received += event.data.chunkLength;
        message.value = total > 0 ? `正在下载更新… ${Math.min(100, Math.floor(received / total * 100))}%` : '正在下载更新…';
      } else message.value = '下载完成，正在验证并安装…';
    });
    await relaunch();
  } catch (error) {
    message.value = `更新失败：${String(error)}`;
    await showMessage(message.value, { title: 'AMDL', kind: 'error' });
  } finally {
    await update?.close().catch(() => {});
    isCheckingUpdate.value = false;
  }
}
</script>

<style scoped>
.bar-settings { min-width: 0; margin: 0; border: 0; }
.bar-settings:disabled .setting-row { opacity: .6; }
.bar-settings select:disabled { opacity: .55; cursor: not-allowed; }
.bar-settings .setting-row p { max-width: 540px; }

.settings-shell { width: 100vw; height: 100vh; display: flex; overflow: hidden; color: #24242a; background: #f4f4f6; font-family: "Segoe UI", "Microsoft YaHei", sans-serif; }
.settings-sidebar { width: 176px; flex: 0 0 176px; padding: 28px 14px; box-sizing: border-box; background: #e9e9ed; border-right: 1px solid #d8d8dd; }.brand-mark { display: flex; align-items: center; gap: 9px; margin: 0 14px 30px; font-size: 18px; font-weight: 750; color: #d9428b; }.brand-mark img { width: 28px; height: 28px; border-radius: 7px; }.nav-item { width: 100%; height: 42px; display: flex; align-items: center; gap: 11px; border: 0; border-radius: 7px; padding: 0 13px; color: #55555e; background: transparent; font-size: 14px; cursor: pointer; }.nav-item:hover { background: #dedee4; }.nav-item.active { color: #bd2c76; background: #fff; box-shadow: 0 1px 3px #00000012; font-weight: 650; }
.settings-content { min-width: 0; flex: 1; padding: 28px 34px 22px; box-sizing: border-box; display: flex; flex-direction: column; }.settings-header { padding-bottom: 18px; border-bottom: 1px solid #dedee3; }.eyebrow { margin: 0 0 5px; color: #c13a7c; font-size: 11px; font-weight: 700; }.settings-header h1 { margin: 0; font-size: 22px; }.settings-list { padding-top: 8px; }.setting-row { min-height: 76px; display: flex; align-items: center; justify-content: space-between; gap: 20px; border-bottom: 1px solid #e1e1e5; }.setting-row strong { font-size: 14px; }.setting-row p { margin: 6px 0 0; color: #85858e; font-size: 12px; }.switch { width: 38px; height: 22px; padding: 2px; border: 0; border-radius: 12px; background: #c6c6cc; cursor: pointer; }.switch span { display: block; width: 18px; height: 18px; border-radius: 50%; background: white; transition: transform .18s; }.switch.on { background: #d53e8b; }.switch.on span { transform: translateX(16px); }
.sources-workspace { flex: 1; min-height: 0; overflow-y: auto; padding-top: 14px; }.sources-intro strong { font-size: 15px; }.sources-intro p, .token-panel p { margin: 6px 0 14px; color: #85858e; font-size: 12px; }.source-list { display: grid; gap: 8px; }.source-card { min-height: 62px; display: flex; align-items: center; gap: 13px; padding: 0 14px; background: #fff; border: 1px solid #e0e0e5; border-radius: 8px; }.source-card.disabled { opacity: .55; }.source-order { width: 25px; height: 25px; display: grid; place-items: center; border-radius: 50%; color: #bd2c76; background: #f9e5f0; font-size: 12px; font-weight: 700; }.source-info { flex: 1; min-width: 0; }.source-info strong { font-size: 13px; }.source-info p { margin: 4px 0 0; color: #85858e; font-size: 11px; }.source-card .text-command { margin-right: 8px; }.token-panel { display: grid; gap: 10px; margin-top: 14px; padding: 16px; background: #fff; border: 1px solid #dedee3; border-radius: 8px; }.token-panel label { display: grid; gap: 5px; color: #777780; font-size: 11px; }.token-panel input { height: 32px; box-sizing: border-box; padding: 0 8px; border: 1px solid #cfcfd5; border-radius: 4px; }.token-panel .text-command { justify-self: start; padding: 0; }.token-panel p { margin: 0; }
.settings-list { flex: 1; min-height: 0; overflow-y: auto; }
.layout-disabled > div, .switch:disabled { opacity: .55; }
.switch:disabled { cursor: not-allowed; }
.preference-select { width: 250px; max-width: 48%; padding: 8px; border: 1px solid #cfcfd5; border-radius: 5px; background: #fff; color: #55555e; font-size: 12px; }
.settings-header, .settings-footer { flex-shrink: 0; }
.token-expiry-row { display: flex; align-items: center; flex-wrap: wrap; gap: 8px 14px; }
.token-expiry-result { color: #59636d; font-size: 12px; overflow-wrap: anywhere; }
.token-expiry-result.error { color: #b52d58; }
/* --- 经典“关于”页面 (Standard About Interface) --- */
.about-panel {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  padding: 20px;
  overflow-y: auto;
}

.about-content {
  display: flex;
  flex-direction: column;
  align-items: center;
  width: 100%;
  max-width: 460px;
  text-align: center;
}

.about-logo {
  width: 96px;
  height: 96px;
  border-radius: 22px;
  box-shadow: 0 10px 28px rgba(189, 44, 118, 0.22);
  margin-bottom: 22px;
  user-select: none;
  -webkit-user-drag: none;
}

.about-app-name {
  font-size: 24px;
  font-weight: 700;
  color: #24242a;
  margin: 0 0 6px 0;
  letter-spacing: -0.3px;
}

.about-version {
  font-size: 13px;
  color: #85858e;
  margin: 0 0 28px 0;
  font-family: Consolas, "Cascadia Mono", monospace;
}

/* 优雅的视觉分割线 */
.about-divider {
  width: 48px;
  height: 3px;
  background: #dedee3;
  margin: 0 0 28px 0;
  border-radius: 3px;
}

.about-copyright {
  font-size: 13px;
  color: #55555e;
  margin: 0 0 18px 0;
}

.about-copyright a {
  color: #bd2c76;
  text-decoration: none;
  font-weight: 600;
  transition: color 0.2s;
}

.about-copyright a:hover {
  color: #d13c86;
  text-decoration: underline;
}

/* 居中的按钮式链接 */
.about-links {
  display: flex;
  gap: 12px;
  margin-bottom: 36px;
}

.about-license {
  font-size: 12px;
  color: #777780;
  margin: 0 0 6px 0;
}

.link-button {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 7px 16px;
  background: #fff;
  border: 1px solid #d8d8dd;
  border-radius: 8px;
  color: #414149;
  font-size: 12px;
  cursor: pointer;
  transition: all 0.2s ease;
  box-shadow: 0 2px 6px rgba(36, 36, 42, 0.03);
}

.link-button:hover {
  background: #fafafc;
  border-color: #cfcfd5;
  box-shadow: 0 4px 10px rgba(36, 36, 42, 0.06);
  transform: translateY(-1px);
}

/* 微信公众号横幅专门适配 */
.about-wechat-banner {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 12px;
  margin-bottom: 40px;
  padding: 16px 20px;
  background: #fff;
  border: 1px solid #dedee3;
  border-radius: 12px;
  box-shadow: 0 4px 16px rgba(0, 0, 0, 0.02);
  width: 100%;
  box-sizing: border-box;
}

.about-wechat-banner p {
  margin: 0;
  font-size: 12px;
  color: #777780;
  letter-spacing: 0.5px;
}

.about-wechat-banner img {
  width: 100%;
  height: auto;
  border-radius: 6px;
  display: block;
  /* 确保 1280x468 的图像清晰且不越界 */
  object-fit: contain; 
}

/* 底部操作按钮 */
.update-button {
  padding: 0 48px;
  height: 34px;
  font-size: 13px;
}
@keyframes spin { from { transform: rotate(0deg); } to { transform: rotate(360deg); } }
.spin { animation: spin 1s linear infinite; }
.appearance-workspace { min-height: 0; flex: 1; display: flex; flex-direction: column; }.appearance-toolbar { display: flex; align-items: end; gap: 14px; padding: 14px 0; border-bottom: 1px solid #dedee3; }.appearance-toolbar label { display: grid; gap: 5px; font-size: 11px; color: #777780; }.appearance-toolbar select { width: 150px; }.theme-name { width: 180px; }.file-actions { margin-left: auto; display: flex; gap: 6px; }.icon-command { height: 31px; display: flex; align-items: center; gap: 6px; border: 1px solid #ceced4; border-radius: 5px; padding: 0 10px; background: #fff; color: #55555e; cursor: pointer; }
.appearance-grid { min-height: 0; flex: 1; display: grid; grid-template-columns: minmax(470px, 1.08fr) minmax(360px, .92fr); gap: 24px; padding-top: 14px; }.editor-pane { min-height: 0; overflow-y: auto; padding: 0 10px 8px 0; }.editor-section { padding: 0 0 16px; margin-bottom: 16px; border-bottom: 1px solid #dfdfe4; }.editor-section h2 { margin: 0 0 11px; font-size: 13px; color: #4d4d55; }.control-grid { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 10px 12px; }.control-grid label { min-width: 0; display: grid; gap: 5px; color: #7b7b84; font-size: 11px; }.control-grid label.wide { grid-column: span 2; }.control-grid input:not([type="checkbox"]):not([type="range"]), .control-grid select, .appearance-toolbar input, .appearance-toolbar select { box-sizing: border-box; width: 100%; height: 31px; border: 1px solid #cfcfd5; border-radius: 4px; padding: 0 7px; background: white; color: #33333a; }.control-grid input[type="color"] { padding: 3px; }.control-grid input[type="range"] { width: 100%; }.check-label { display: flex !important; align-items: center; gap: 7px !important; min-height: 31px; color: #55555e !important; }.check-label input { accent-color: #d13c86; }.range-value { color: #55555e; }.paint-controls { grid-template-columns: repeat(3, minmax(0, 1fr)); }
.preview-pane { position: sticky; top: 0; align-self: start; min-height: 0; display: flex; flex-direction: column; }.preview-title, .source-header { height: 28px; display: flex; align-items: center; justify-content: space-between; color: #686871; font-size: 12px; font-weight: 650; }.theme-preview { position: relative; height: 176px; display: flex; align-items: center; overflow: hidden; background: #15151a; border: 1px solid #2e2e35; }.theme-preview::before { content: ''; position: absolute; inset: 0; background: linear-gradient(135deg, #23232b, #0d0d11 60%, #2b1823); }.theme-preview .amdl-lyrics { position: relative; width: 100%; padding: 20px; box-sizing: border-box; }.preview-progress { position: absolute; right: 0; bottom: 0; left: 0; height: 3px; background: #ffffff20; }.preview-progress > div { height: 100%; }.source-header { margin-top: 10px; }.text-command { border: 0; background: transparent; color: #bd2c76; cursor: pointer; }.css-editor { min-height: 110px; flex: 1; resize: none; border: 1px solid #cfcfd5; border-radius: 5px; padding: 10px; background: #fff; color: #33333a; font: 11px/1.5 Consolas, monospace; user-select: text; }
.logs-workspace { min-height: 0; flex: 1; display: flex; flex-direction: column; padding-top: 14px; }.logs-toolbar { display: flex; gap: 8px; padding-bottom: 12px; }.log-viewer { min-height: 0; flex: 1; resize: none; box-sizing: border-box; width: 100%; border: 1px solid #cfcfd5; border-radius: 5px; padding: 12px; background: #fff; color: #33333a; font: 12px/1.55 Consolas, "Cascadia Mono", monospace; user-select: text; white-space: pre; }
.match-workspace { min-height: 0; flex: 1; display: flex; flex-direction: column; padding-top: 14px; }.now-playing-strip { min-height: 62px; display: flex; align-items: center; justify-content: space-between; gap: 20px; padding-bottom: 12px; border-bottom: 1px solid #dedee3; }.track-summary { min-width: 0; display: grid; gap: 3px; }.track-summary strong, .track-summary span, .track-summary small { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }.track-summary strong { font-size: 15px; color: #33333a; }.track-summary span { font-size: 12px; color: #676770; }.track-summary small { font-size: 11px; color: #92929a; }.match-quick-actions { display: flex; flex: 0 0 auto; gap: 7px; }.icon-command:disabled, .button:disabled { opacity: .45; cursor: default; }.match-search-form { display: grid; grid-template-columns: 1fr 1fr 1fr auto; align-items: end; gap: 10px; padding: 12px 0; }.match-search-form label { min-width: 0; display: grid; gap: 5px; color: #777780; font-size: 11px; }.match-search-form input { width: 100%; height: 31px; box-sizing: border-box; border: 1px solid #cfcfd5; border-radius: 4px; padding: 0 8px; background: white; color: #33333a; }.search-button, .apply-lyrics-button { display: flex; align-items: center; justify-content: center; gap: 6px; }.search-button { height: 31px; }.match-grid { min-height: 0; flex: 1; display: grid; grid-template-columns: minmax(0, 1.1fr) minmax(0, .9fr); gap: 16px; }.match-results, .lyrics-preview-pane { min-height: 0; display: flex; flex-direction: column; border-top: 1px solid #d8d8dd; }.pane-heading { height: 34px; flex: 0 0 34px; display: flex; align-items: center; justify-content: space-between; color: #55555e; font-size: 12px; font-weight: 650; }.pane-heading small { min-width: 0; max-width: 70%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: #92929a; font-weight: 400; }.match-results { overflow-y: auto; }.candidate-row { min-height: 48px; display: grid; grid-template-columns: minmax(120px, 1.25fr) minmax(90px, .9fr) minmax(90px, 1fr) 42px; align-items: center; gap: 8px; border: 0; border-bottom: 1px solid #e1e1e5; padding: 6px 8px; background: transparent; color: #73737c; text-align: left; cursor: pointer; font-size: 11px; }.candidate-row:hover { background: #ececf0; }.candidate-row.selected { background: #fff; box-shadow: inset 3px 0 #d13c86; color: #4d4d55; }.candidate-row > span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }.candidate-title { color: #33333a; font-size: 12px; font-weight: 650; }.candidate-row time { text-align: right; color: #92929a; }.match-placeholder { flex: 1; display: grid; place-items: center; color: #96969e; font-size: 12px; }.lyrics-preview { min-height: 0; flex: 1; resize: none; box-sizing: border-box; width: 100%; border: 1px solid #cfcfd5; border-radius: 4px; padding: 10px; background: #fff; color: #33333a; font: 12px/1.6 "Microsoft YaHei UI", sans-serif; user-select: text; white-space: pre-wrap; }.apply-lyrics-button { min-height: 32px; margin-top: 9px; align-self: flex-end; }
.number-input { width: 58px; padding: 7px 8px; border: 1px solid #cfcfd5; border-radius: 5px; text-align: center; }.offset-input { width: 108px; padding: 7px 8px; border: 1px solid #cfcfd5; border-radius: 5px; text-align: right; }.about-panel { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; color: #55555e; }.about-logo { width: 76px; height: 76px; border-radius: 18px; object-fit: cover; }.settings-footer { padding-top: 14px; display: flex; justify-content: space-between; align-items: center; }.save-message { color: #bf357c; font-size: 12px; }.footer-actions { display: flex; gap: 9px; }.button { min-width: 70px; height: 32px; border-radius: 5px; padding: 0 14px; font-size: 13px; cursor: pointer; }.button.secondary { border: 1px solid #d0d0d5; background: white; color: #5d5d65; }.button.primary { border: 0; background: #d13c86; color: white; }
</style>
