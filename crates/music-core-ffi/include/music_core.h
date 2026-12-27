/*
 * music_core.h — 音乐内核 C ABI（手写，与 crates/music-core-ffi/src/lib.rs 同步）
 *
 * 约定：
 * - 句柄由 music_core_create 创建、music_core_destroy 销毁；
 * - 所有返回的 char* 都是堆分配的 UTF-8 JSON 字符串，调用方必须用
 *   music_core_free_string 释放（不要用 free()，分配器可能不同）；
 * - 失败返回 {"error": "..."} JSON（句柄创建失败返回 NULL）；
 * - 调用是同步阻塞的（网络搜索会等结果）。同一句柄可多线程共用，
 *   但 destroy 必须在所有调用结束后由单线程执行。
 *
 * Song JSON 形态（搜索返回、取链/歌词入参整首原样传回）：
 *   {"id":"...","source":"archive.org","title":"...","artist":"...",
 *    "album":null,"duration_secs":null,"cover_url":null,"extra":null}
 * extra 是不透明扩展袋子，不要改、不要丢。
 */
#ifndef MUSIC_CORE_H
#define MUSIC_CORE_H

#ifdef __cplusplus
extern "C" {
#endif

typedef struct MusicCoreHandle MusicCoreHandle;

/* 创建内核句柄（默认装 Archive.org 原生源）。失败返回 NULL。 */
MusicCoreHandle *music_core_create(void);

/* 销毁句柄。传 NULL 安全。 */
void music_core_destroy(MusicCoreHandle *handle);

/*
 * 聚合搜索。limit 传 0 按 10 处理。
 * 返回 JSON: {"query":"...","songs":[Song...],
 *             "errors":[{"source":"...","error":"..."}]}
 * 用 music_core_free_string 释放。
 */
char *music_core_search(MusicCoreHandle *handle, const char *query, unsigned int limit);

/*
 * 取链。song_json 是搜索结果里整首 Song 的 JSON。
 * 返回 JSON: {"url":"https://..."} 或 {"error":"..."}
 */
char *music_core_play_url(MusicCoreHandle *handle, const char *song_json);

/*
 * 歌词。
 * 返回 JSON: {"lyric":{"song_id":"...","lines":[
 *              {"time_ms":0,"text":"...","translation":null}]}} 
 *         或 {"lyric":null}（无歌词）或 {"error":"..."}
 */
char *music_core_lyric(MusicCoreHandle *handle, const char *song_json);

/* 已接入音源列表。返回 JSON: {"sources":["archive.org"]} */
char *music_core_sources(MusicCoreHandle *handle);

/* 释放本库返回的字符串。传 NULL 安全。不要用 free()。 */
void music_core_free_string(char *ptr);

/* 版本字符串（静态存储，不要释放）。 */
const char *music_core_version(void);

#ifdef __cplusplus
}
#endif

#endif /* MUSIC_CORE_H */
