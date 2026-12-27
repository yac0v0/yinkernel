/**
 * music-core-js — 音乐内核宿主 HTTP API 的 TypeScript 客户端。
 *
 * 零运行时依赖：用全局 fetch（Node 18+ / 浏览器 / Deno / Bun 均可）。
 * 对接 examples/host-web 暴露的端点；Tauri 等宿主只要暴露同样的
 * HTTP 形态即可复用。Song.extra 是不透明扩展袋子，整首原样传回，
 * 插件埋的 hash/mid/lxMusicInfo 等字段不会丢。
 */

// ---------- 数据模型（与 crates/music-core 的 serde 形态一致） ----------

export interface Song {
  /** 音源内唯一 id */
  id: string;
  /** 来源音源名，如 "archive.org" / "kw" / 插件名 */
  source: string;
  title: string;
  artist: string;
  album: string | null;
  duration_secs: number | null;
  cover_url: string | null;
  /** 不透明扩展袋子：原样透传，不要改、不要丢 */
  extra: unknown;
}

export interface Playlist {
  id: string;
  source: string;
  title: string;
  cover_url: string | null;
  description: string | null;
  creator: string | null;
  songs: Song[];
}

export interface PlaylistImportResult {
  playlist: Playlist;
  /** 导入通道，如 "网易云公开歌单" / "插件 xxx" / "本地歌单文件" */
  via: string;
}

export interface PlaylistExportResult {
  filename: string;
  /** 本地歌单文件内容（yinkernel-playlist JSON），存盘后可 importPlaylistFile 导回 */
  content: string;
}

export interface LyricLine {
  time_ms: number;
  text: string;
  translation: string | null;
}

export interface Lyric {
  song_id: string;
  lines: LyricLine[];
}

// ---------- 各端点返回形态（以 host-web 实际为准） ----------

export interface SearchError {
  source: string;
  error: string;
}

export interface SearchResult {
  query: string;
  songs: Song[];
  /** 单个音源失败不拖垮整体，错误收集在这里 */
  errors: SearchError[];
}

export interface PlayAttempt {
  source: string;
  song_id: string;
  title: string;
  /** "play_url"（取链）或 "probe"（音频流可用性探测） */
  stage: "play_url" | "probe" | string;
  ok: boolean;
  error: string | null;
}

export interface PlayUrlResult {
  url: string;
  /** 仅 fallback=true 时返回：最终成功的那首（可能已换源） */
  song?: Song;
  /** 仅 fallback=true 时返回：是否换了源 */
  switched?: boolean;
  /** 仅 fallback=true 时返回：每一次尝试的记录 */
  attempts?: PlayAttempt[];
}

export interface LyricResult {
  lyric: Lyric | null;
}

export interface SourceInfo {
  name: string;
  label: string | null;
  search: boolean;
  playUrl: boolean;
  lyric: boolean;
}

export interface PlatformInfo {
  code: string;
  label: string;
}

export interface SourcesResult {
  sources: string[];
  detail: SourceInfo[];
  platforms: PlatformInfo[];
}

export interface SubscriptionSource {
  name: string;
  url: string;
}

export interface InstalledPluginInfo {
  platform: string;
  version: string;
  author: string | null;
  srcUrl: string | null;
  subscriptionUrl: string | null;
}

export interface PluginsResult {
  subscriptions: SubscriptionSource[];
  installed: InstalledPluginInfo[];
}

export interface ImportOutcome {
  url: string;
  ok: boolean;
  platform: string | null;
  version: string | null;
  error: string | null;
}

export interface SubscribeResult {
  outcomes: ImportOutcome[];
}

export interface UpdateInfo {
  platform: string;
  current_version: string;
  latest_version: string;
  has_update: boolean;
  error: string | null;
}

export interface CheckUpdatesResult {
  updates: UpdateInfo[];
}

// ---------- 客户端 ----------

export class MusicCoreError extends Error {
  readonly status: number;
  constructor(status: number, message: string) {
    super(message);
    this.name = "MusicCoreError";
    this.status = status;
  }
}

export interface SearchOptions {
  /** 每个音源最多返回几首，宿主默认 10 */
  limit?: number;
  /** 只查某个音源/平台（如 "kw"、"archive.org"）；缺省聚合全部 */
  platform?: string;
  signal?: AbortSignal;
}

export interface PlayUrlOptions {
  /** true 时启用自动换源（同名候选逐个取链+探测，含洛雪取链候选） */
  fallback?: boolean;
  signal?: AbortSignal;
}

export interface MusicCoreClientOptions {
  /** 自定义 fetch（测试注入、带鉴权的宿主等）；缺省用全局 fetch */
  fetch?: typeof fetch;
  /** 附加请求头 */
  headers?: Record<string, string>;
}

export class MusicCoreClient {
  readonly baseUrl: string;
  private readonly fetchFn: typeof fetch;
  private readonly headers: Record<string, string>;

  constructor(baseUrl = "http://127.0.0.1:8765", options: MusicCoreClientOptions = {}) {
    this.baseUrl = baseUrl.replace(/\/+$/, "");
    const f = options.fetch ?? globalThis.fetch;
    if (typeof f !== "function") {
      throw new Error("music-core-js 需要全局 fetch（Node 18+ / 浏览器），或通过 options.fetch 注入");
    }
    this.fetchFn = f;
    this.headers = options.headers ?? {};
  }

  /** GET /api/search — 聚合搜索（platform 指定时只查该源） */
  async search(query: string, options: SearchOptions = {}): Promise<SearchResult> {
    const params = new URLSearchParams({ q: query });
    if (options.limit !== undefined) params.set("limit", String(options.limit));
    if (options.platform) params.set("platform", options.platform);
    return this.get<SearchResult>(`/api/search?${params}`, options.signal);
  }

  /** GET /api/play-url — 解析可直接播放的地址；fallback=true 自动换源 */
  async playUrl(song: Song, options: PlayUrlOptions = {}): Promise<PlayUrlResult> {
    const params = new URLSearchParams({ song: JSON.stringify(song) });
    if (options.fallback) params.set("fallback", "1");
    return this.get<PlayUrlResult>(`/api/play-url?${params}`, options.signal);
  }

  /** GET /api/lyric — 同步歌词，无歌词时 lyric 为 null */
  async lyric(song: Song, signal?: AbortSignal): Promise<LyricResult> {
    const params = new URLSearchParams({ song: JSON.stringify(song) });
    return this.get<LyricResult>(`/api/lyric?${params}`, signal);
  }

  /** GET /api/sources — 已接入音源与平台列表 */
  async sources(signal?: AbortSignal): Promise<SourcesResult> {
    return this.get<SourcesResult>("/api/sources", signal);
  }

  /** GET /api/plugins — 订阅源与已安装插件 */
  async plugins(signal?: AbortSignal): Promise<PluginsResult> {
    return this.get<PluginsResult>("/api/plugins", signal);
  }

  /** POST /api/plugins/subscribe — 导入订阅（预检+安装，立即组装进音源） */
  async subscribePlugin(url: string, name?: string, signal?: AbortSignal): Promise<SubscribeResult> {
    return this.post<SubscribeResult>("/api/plugins/subscribe", { url, name }, signal);
  }

  /**
   * POST /api/playlist/import — 歌单链接/ID 导入。
   * 平台分享链接（含分享文案、短链）走内核公开元数据；纯 ID 需传 platform；
   * 识别不了的链接交给已装 MusicFree 插件 importPlaylist/importMusicSheet。
   */
  async importPlaylist(
    input: string,
    options: { platform?: string; signal?: AbortSignal } = {},
  ): Promise<PlaylistImportResult> {
    return this.post<PlaylistImportResult>(
      "/api/playlist/import",
      { input, platform: options.platform },
      options.signal,
    );
  }

  /** POST /api/playlist/import-file — 导入本地歌单文件内容（exportPlaylist 的 content） */
  async importPlaylistFile(content: string, signal?: AbortSignal): Promise<PlaylistImportResult> {
    return this.post<PlaylistImportResult>("/api/playlist/import-file", { content }, signal);
  }

  /** POST /api/playlist/export — 导出本地歌单文件（往返一致） */
  async exportPlaylist(playlist: Playlist, signal?: AbortSignal): Promise<PlaylistExportResult> {
    return this.post<PlaylistExportResult>("/api/playlist/export", { playlist }, signal);
  }

  /** POST /api/plugins/check-updates — 检查已安装插件更新 */
  async checkPluginUpdates(signal?: AbortSignal): Promise<CheckUpdatesResult> {
    return this.post<CheckUpdatesResult>("/api/plugins/check-updates", {}, signal);
  }

  private async get<T>(path: string, signal?: AbortSignal): Promise<T> {
    const resp = await this.fetchFn(`${this.baseUrl}${path}`, {
      headers: { ...this.headers },
      signal,
    });
    return this.unwrap<T>(resp);
  }

  private async post<T>(path: string, body: unknown, signal?: AbortSignal): Promise<T> {
    const resp = await this.fetchFn(`${this.baseUrl}${path}`, {
      method: "POST",
      headers: { "Content-Type": "application/json", ...this.headers },
      body: JSON.stringify(body),
      signal,
    });
    return this.unwrap<T>(resp);
  }

  private async unwrap<T>(resp: Response): Promise<T> {
    const text = await resp.text();
    let data: unknown = null;
    try {
      data = text ? JSON.parse(text) : null;
    } catch {
      /* 非 JSON 响应按错误处理 */
    }
    if (!resp.ok) {
      const msg =
        data && typeof data === "object" && "error" in data
          ? String((data as { error: unknown }).error)
          : text || `HTTP ${resp.status}`;
      throw new MusicCoreError(resp.status, msg);
    }
    return data as T;
  }
}

export default MusicCoreClient;
