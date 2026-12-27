/*
 * C 小程序真实验证：链接 libmusic_core_ffi，对 Archive.org 真实搜索+取链。
 *
 * 编译运行（在仓库根目录）：
 *   cargo build -p music-core-ffi
 *   cc crates/music-core-ffi/examples/c_demo.c \
 *      -I crates/music-core-ffi/include \
 *      -L target/debug -lmusic_core_ffi \
 *      -Wl,-rpath,"$PWD/target/debug" -o /tmp/music_c_demo
 *   /tmp/music_c_demo "jazz piano"
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "music_core.h"

/* 从搜索 JSON 里截出 songs 数组的第一个对象（括号配平，跳过字符串内括号）。
 * 演示用极简提取，真实项目请用 JSON 库。返回 malloc 的字符串或 NULL。 */
static char *extract_song(const char *json, int index) {
    const char *p = strstr(json, "\"songs\":[");
    if (!p) return NULL;
    p = strchr(p, '{');
    if (!p) return NULL;
    /* 跳过前 index 个对象 */
    for (int skipped = 0; skipped < index; skipped++) {
        int d = 0, ins = 0, e2 = 0;
        const char *q = p;
        for (; *q; q++) {
            if (e2) { e2 = 0; continue; }
            if (*q == '\\' && ins) { e2 = 1; continue; }
            if (*q == '"') ins = !ins;
            if (ins) continue;
            if (*q == '{') d++;
            if (*q == '}' && --d == 0) { q++; break; }
        }
        p = strchr(q, '{');
        if (!p) return NULL;
    }
    int depth = 0, in_str = 0, esc = 0;
    for (const char *q = p; *q; q++) {
        if (esc) { esc = 0; continue; }
        if (*q == '\\' && in_str) { esc = 1; continue; }
        if (*q == '"') in_str = !in_str;
        if (in_str) continue;
        if (*q == '{') depth++;
        if (*q == '}' && --depth == 0) {
            size_t n = (size_t)(q - p + 1);
            char *out = malloc(n + 1);
            memcpy(out, p, n);
            out[n] = '\0';
            return out;
        }
    }
    return NULL;
}

int main(int argc, char **argv) {
    const char *query = argc > 1 ? argv[1] : "jazz piano";
    printf("music-core-ffi version: %s\n", music_core_version());

    MusicCoreHandle *h = music_core_create();
    if (!h) { fprintf(stderr, "FAIL: music_core_create 返回 NULL\n"); return 1; }

    char *sources = music_core_sources(h);
    printf("sources: %s\n", sources);
    music_core_free_string(sources);

    char *result = music_core_search(h, query, 5);
    printf("search \"%s\": %.600s%s\n", query, result,
           strlen(result) > 600 ? " ...(截断显示)" : "");
    if (strstr(result, "\"error\"") && !strstr(result, "\"songs\"")) {
        fprintf(stderr, "FAIL: 搜索返回错误\n");
        music_core_free_string(result);
        music_core_destroy(h);
        return 1;
    }

    /* 个别 Archive.org 条目无音频文件，逐首试到能播的 */
    char *song = NULL, *play = NULL;
    int ok = 0;
    for (int i = 0; i < 5 && (song = extract_song(result, i)) != NULL; i++) {
        printf("song[%d]: %.300s%s\n", i, song, strlen(song) > 300 ? "..." : "");
        play = music_core_play_url(h, song);
        printf("play_url: %s\n", play);
        if (strstr(play, "\"url\":\"http") != NULL) { ok = 1; break; }
        music_core_free_string(play); play = NULL;
        free(song); song = NULL;
    }
    if (!song) {
        fprintf(stderr, "FAIL: 搜索无结果或全部取链失败\n");
        music_core_free_string(result);
        music_core_destroy(h);
        return 1;
    }

    char *lyric = music_core_lyric(h, song);
    printf("lyric: %.200s\n", lyric);

    free(song);
    music_core_free_string(result);
    music_core_free_string(play);
    music_core_free_string(lyric);
    music_core_destroy(h);

    if (!ok) { fprintf(stderr, "FAIL: 取链不是 http 地址\n"); return 1; }
    printf("OK\n");
    return 0;
}
