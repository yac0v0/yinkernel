# music-core-ffi

音乐内核 C ABI：`cdylib`（+ `staticlib`），JSON 进出，供 C/C++/Python/Go
等语言嵌入。头文件 `include/music_core.h`（手写，与 `src/lib.rs` 同步）。

接口：`music_core_create/destroy`、`music_core_search`、
`music_core_play_url`、`music_core_lyric`、`music_core_sources`、
`music_core_free_string`、`music_core_version`。

约定：返回的 `char*` 是堆分配 UTF-8 JSON，必须用
`music_core_free_string` 释放（不要 `free()`）；失败返回
`{"error": "..."}`；调用同步阻塞；句柄可多线程共用，
`destroy` 须在所有调用结束后单线程执行。

默认音源只有 Archive.org 原生源（合法源）。平台搜索层/插件组装目前
走 Rust 宿主（`examples/host-web`）；FFI 后续可加 `music_core_add_*`
扩展，不破坏现有 ABI。

```bash
cargo build -p music-core-ffi   # target/debug/libmusic_core_ffi.so
cc crates/music-core-ffi/examples/c_demo.c \
   -I crates/music-core-ffi/include \
   -L target/debug -lmusic_core_ffi \
   -Wl,-rpath,"$PWD/target/debug" -o /tmp/music_c_demo
/tmp/music_c_demo "jazz piano"  # 对 Archive.org 真实搜索+取链
```
