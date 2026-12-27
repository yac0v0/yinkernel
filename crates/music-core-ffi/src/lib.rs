//! 音乐内核 C ABI：最小接口，JSON 进出。
//!
//! 约定（头文件 include/music_core.h 同步维护）：
//! - 句柄由 music_core_create 创建、music_core_destroy 销毁；
//! - 所有返回的 char* 都是堆分配的 UTF-8 JSON 字符串，调用方必须用
//!   music_core_free_string 释放（不要用 free()，分配器可能不同）；
//! - 失败不返回 NULL（除句柄创建失败/入参非法外），而是返回
//!   {"error": "..."}，调用方解析 JSON 即可；
//! - 句柄内部自带 tokio runtime，调用是同步阻塞的（网络搜索会等结果）；
//!   同一时间多线程共用同一句柄是安全的（内部只读共享音源列表），
//!   但 destroy 必须在所有调用结束后由单线程执行。
//!
//! 默认音源只有 Archive.org 原生源（合法源）。平台搜索层/插件的组装
//! 目前走 Rust 宿主（examples/host-web）；FFI 侧后续可加
//! music_core_add_* 系列函数扩展，不破坏现有 ABI。

use music_core::{aggregate_search, Song, Source};
use source_archive::ArchiveSource;
use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

pub struct MusicCoreHandle {
    runtime: tokio::runtime::Runtime,
    sources: Vec<Arc<dyn Source>>,
}

fn json_string(value: serde_json::Value) -> *mut c_char {
    let text = value.to_string();
    match CString::new(text) {
        Ok(c) => c.into_raw(),
        // JSON 里不可能有裸 NUL（serde 会转义），兜底返回错误 JSON
        Err(_) => CString::new(r#"{"error":"内部错误：JSON 含 NUL"}"#)
            .unwrap()
            .into_raw(),
    }
}

fn error_json(msg: impl std::fmt::Display) -> *mut c_char {
    json_string(serde_json::json!({ "error": msg.to_string() }))
}

/// 把 C 字符串入参读成 Rust &str；NULL/非法 UTF-8 返回 Err 说明。
unsafe fn read_cstr<'a>(ptr: *const c_char, what: &str) -> Result<&'a str, String> {
    if ptr.is_null() {
        return Err(format!("{what} 不能为 NULL"));
    }
    CStr::from_ptr(ptr)
        .to_str()
        .map_err(|_| format!("{what} 不是合法 UTF-8"))
}

unsafe fn handle_ref<'a>(ptr: *mut MusicCoreHandle) -> Result<&'a MusicCoreHandle, String> {
    ptr.as_ref().ok_or_else(|| "句柄为 NULL".to_string())
}

/// 创建内核句柄（默认装 Archive.org 源）。失败返回 NULL。
#[no_mangle]
pub extern "C" fn music_core_create() -> *mut MusicCoreHandle {
    let result = catch_unwind(|| -> anyhow::Result<MusicCoreHandle> {
        let runtime = tokio::runtime::Runtime::new()?;
        let sources: Vec<Arc<dyn Source>> = vec![Arc::new(ArchiveSource::new()?)];
        Ok(MusicCoreHandle { runtime, sources })
    });
    match result {
        Ok(Ok(handle)) => Box::into_raw(Box::new(handle)),
        _ => std::ptr::null_mut(),
    }
}

/// 销毁句柄。传 NULL 安全（无操作）。
#[no_mangle]
pub extern "C" fn music_core_destroy(handle: *mut MusicCoreHandle) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        drop(Box::from_raw(handle));
    }));
}

/// 聚合搜索。返回 JSON: {"query":..., "songs":[Song...], "errors":[{"source","error"}]}
/// limit 传 0 按 10 处理。返回字符串用 music_core_free_string 释放。
#[no_mangle]
pub extern "C" fn music_core_search(
    handle: *mut MusicCoreHandle,
    query: *const c_char,
    limit: u32,
) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| unsafe {
        let handle = match handle_ref(handle) {
            Ok(h) => h,
            Err(e) => return error_json(e),
        };
        let query = match read_cstr(query, "query") {
            Ok(q) => q.to_string(),
            Err(e) => return error_json(e),
        };
        let limit = if limit == 0 { 10 } else { limit as usize };
        let (songs, errors) = handle
            .runtime
            .block_on(aggregate_search(&handle.sources, &query, limit));
        json_string(serde_json::json!({
            "query": query,
            "songs": songs,
            "errors": errors.iter()
                .map(|(n, e)| serde_json::json!({"source": n, "error": e}))
                .collect::<Vec<_>>(),
        }))
    }));
    result.unwrap_or_else(|_| error_json("内部 panic（已捕获）"))
}

/// 取链。song_json 是搜索结果里整首 Song 的 JSON（extra 原样透传）。
/// 返回 JSON: {"url": "..."} 或 {"error": "..."}。
#[no_mangle]
pub extern "C" fn music_core_play_url(
    handle: *mut MusicCoreHandle,
    song_json: *const c_char,
) -> *mut c_char {
    song_call(handle, song_json, |handle, song| {
        let Some(src) = handle.sources.iter().find(|s| s.name() == song.source) else {
            return error_json(format!("未知音源: {}", song.source));
        };
        match handle.runtime.block_on(src.play_url(song)) {
            Ok(url) => json_string(serde_json::json!({ "url": url })),
            Err(e) => error_json(format!("{e:#}")),
        }
    })
}

/// 歌词。返回 JSON: {"lyric": {"song_id","lines":[{time_ms,text,translation}]} | null}
#[no_mangle]
pub extern "C" fn music_core_lyric(
    handle: *mut MusicCoreHandle,
    song_json: *const c_char,
) -> *mut c_char {
    song_call(handle, song_json, |handle, song| {
        let Some(src) = handle.sources.iter().find(|s| s.name() == song.source) else {
            return error_json(format!("未知音源: {}", song.source));
        };
        match handle.runtime.block_on(src.lyric(song)) {
            Ok(lyric) => json_string(serde_json::json!({ "lyric": lyric })),
            Err(e) => error_json(format!("{e:#}")),
        }
    })
}

fn song_call<F>(handle: *mut MusicCoreHandle, song_json: *const c_char, f: F) -> *mut c_char
where
    F: FnOnce(&MusicCoreHandle, &Song) -> *mut c_char,
{
    let result = catch_unwind(AssertUnwindSafe(|| unsafe {
        let handle = match handle_ref(handle) {
            Ok(h) => h,
            Err(e) => return error_json(e),
        };
        let raw = match read_cstr(song_json, "song_json") {
            Ok(s) => s,
            Err(e) => return error_json(e),
        };
        let song: Song = match serde_json::from_str(raw) {
            Ok(s) => s,
            Err(e) => return error_json(format!("song_json 不是合法 Song JSON: {e}")),
        };
        f(handle, &song)
    }));
    result.unwrap_or_else(|_| error_json("内部 panic（已捕获）"))
}

/// 已接入音源列表。返回 JSON: {"sources": ["archive.org", ...]}
#[no_mangle]
pub extern "C" fn music_core_sources(handle: *mut MusicCoreHandle) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| unsafe {
        match handle_ref(handle) {
            Ok(h) => json_string(serde_json::json!({
                "sources": h.sources.iter().map(|s| s.name()).collect::<Vec<_>>()
            })),
            Err(e) => error_json(e),
        }
    }));
    result.unwrap_or_else(|_| error_json("内部 panic（已捕获）"))
}

/// 释放本库返回的字符串。传 NULL 安全。不要用 free() 释放。
#[no_mangle]
pub extern "C" fn music_core_free_string(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        drop(CString::from_raw(ptr));
    }));
}

/// 版本字符串（静态存储，不要释放）。
#[no_mangle]
pub extern "C" fn music_core_version() -> *const c_char {
    static VERSION: &[u8] = b"0.1.0\0";
    VERSION.as_ptr() as *const c_char
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe fn take_json(ptr: *mut c_char) -> serde_json::Value {
        assert!(!ptr.is_null());
        let text = CStr::from_ptr(ptr).to_str().unwrap().to_string();
        music_core_free_string(ptr);
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn create_sources_destroy() {
        let handle = music_core_create();
        assert!(!handle.is_null());
        let v = unsafe { take_json(music_core_sources(handle)) };
        assert_eq!(v["sources"][0], "archive.org");
        music_core_destroy(handle);
        music_core_destroy(std::ptr::null_mut()); // NULL 安全
        music_core_free_string(std::ptr::null_mut());
    }

    #[test]
    fn null_and_bad_input_return_error_json() {
        let q = CString::new("jazz").unwrap();
        let v = unsafe { take_json(music_core_search(std::ptr::null_mut(), q.as_ptr(), 5)) };
        assert!(v["error"].as_str().unwrap().contains("NULL"));

        let handle = music_core_create();
        let bad = CString::new("not json").unwrap();
        let v = unsafe { take_json(music_core_play_url(handle, bad.as_ptr())) };
        assert!(v["error"].as_str().unwrap().contains("Song JSON"));

        let unknown = CString::new(
            r#"{"id":"1","source":"ghost","title":"t","artist":"a","album":null,"duration_secs":null,"cover_url":null,"extra":null}"#,
        )
        .unwrap();
        let v = unsafe { take_json(music_core_play_url(handle, unknown.as_ptr())) };
        assert!(v["error"].as_str().unwrap().contains("未知音源"));
        music_core_destroy(handle);
    }

    #[test]
    fn version_is_static() {
        let v = unsafe { CStr::from_ptr(music_core_version()) }.to_str().unwrap();
        assert_eq!(v, "0.1.0");
    }
}
