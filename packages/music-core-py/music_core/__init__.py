"""music_core — 音乐内核 Python 绑定（ctypes 薄封装 C ABI）。

底层是 crates/music-core-ffi 编出的 libmusic_core_ffi 动态库，
JSON 进出。零第三方依赖（只用标准库 ctypes/json）。

找库顺序：构造参数 lib_path > 环境变量 MUSIC_CORE_LIB >
仓库内 target/release、target/debug（相对本包位置推导）。

用法：
    from music_core import MusicCore
    with MusicCore() as core:
        result = core.search("jazz piano", limit=5)
        url = core.play_url(result["songs"][0])["url"]

调用是同步阻塞的（网络搜索会等结果）；需要异步时自己丢线程池。
失败时底层返回 {"error": ...}，本封装统一抛 MusicCoreError。
"""

from __future__ import annotations

import ctypes
import json
import os
from pathlib import Path
from typing import Any, Optional, Union

__all__ = ["MusicCore", "MusicCoreError"]
__version__ = "0.1.0"


class MusicCoreError(RuntimeError):
    """内核返回 {"error": ...} 或动态库加载/句柄创建失败。"""


def _candidate_lib_paths() -> list[Path]:
    names = ["libmusic_core_ffi.so", "libmusic_core_ffi.dylib", "music_core_ffi.dll"]
    # packages/music-core-py/music_core/__init__.py -> 仓库根是上三级
    repo = Path(__file__).resolve().parents[3]
    paths: list[Path] = []
    for profile in ("release", "debug"):
        for name in names:
            paths.append(repo / "target" / profile / name)
    return paths


def _load_lib(lib_path: Optional[Union[str, os.PathLike]] = None) -> ctypes.CDLL:
    explicit = lib_path or os.environ.get("MUSIC_CORE_LIB")
    candidates = [Path(explicit)] if explicit else _candidate_lib_paths()
    errors = []
    for path in candidates:
        if not path.exists():
            errors.append(f"{path}（不存在）")
            continue
        try:
            return ctypes.CDLL(str(path))
        except OSError as e:
            errors.append(f"{path}（{e}）")
    raise MusicCoreError(
        "找不到 libmusic_core_ffi 动态库。先在仓库根 cargo build -p music-core-ffi，"
        "或传 lib_path / 设 MUSIC_CORE_LIB。试过: " + "; ".join(errors)
    )


class MusicCore:
    """音乐内核句柄。默认装 Archive.org 原生源。支持 with 语句。"""

    def __init__(self, lib_path: Optional[Union[str, os.PathLike]] = None):
        self._lib = _load_lib(lib_path)
        lib = self._lib
        lib.music_core_create.restype = ctypes.c_void_p
        lib.music_core_create.argtypes = []
        lib.music_core_destroy.restype = None
        lib.music_core_destroy.argtypes = [ctypes.c_void_p]
        lib.music_core_search.restype = ctypes.c_void_p
        lib.music_core_search.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_uint]
        lib.music_core_play_url.restype = ctypes.c_void_p
        lib.music_core_play_url.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
        lib.music_core_lyric.restype = ctypes.c_void_p
        lib.music_core_lyric.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
        lib.music_core_sources.restype = ctypes.c_void_p
        lib.music_core_sources.argtypes = [ctypes.c_void_p]
        lib.music_core_free_string.restype = None
        lib.music_core_free_string.argtypes = [ctypes.c_void_p]
        lib.music_core_version.restype = ctypes.c_char_p
        lib.music_core_version.argtypes = []

        self._handle = lib.music_core_create()
        if not self._handle:
            raise MusicCoreError("music_core_create 返回 NULL（句柄创建失败）")

    # -- 生命周期 --
    def close(self) -> None:
        if getattr(self, "_handle", None):
            self._lib.music_core_destroy(self._handle)
            self._handle = None

    def __enter__(self) -> "MusicCore":
        return self

    def __exit__(self, *exc: Any) -> None:
        self.close()

    def __del__(self):  # 兜底，正常请用 with / close()
        try:
            self.close()
        except Exception:
            pass

    # -- 内部：调用返回 char* JSON 的函数，解析后释放 --
    def _call_json(self, fn, *args) -> dict:
        if not self._handle:
            raise MusicCoreError("句柄已关闭")
        ptr = fn(self._handle, *args)
        if not ptr:
            raise MusicCoreError("内核返回 NULL")
        try:
            text = ctypes.cast(ptr, ctypes.c_char_p).value.decode("utf-8")
        finally:
            self._lib.music_core_free_string(ptr)
        data = json.loads(text)
        if isinstance(data, dict) and "error" in data and "songs" not in data:
            raise MusicCoreError(str(data["error"]))
        return data

    # -- API --
    @property
    def version(self) -> str:
        return self._lib.music_core_version().decode("utf-8")

    def sources(self) -> dict:
        """已接入音源：{"sources": ["archive.org"]}"""
        return self._call_json(self._lib.music_core_sources)

    def search(self, query: str, limit: int = 10) -> dict:
        """聚合搜索：{"query", "songs": [Song...], "errors": [{"source","error"}]}"""
        return self._call_json(
            self._lib.music_core_search, query.encode("utf-8"), ctypes.c_uint(limit)
        )

    def play_url(self, song: dict) -> dict:
        """取链：{"url": "https://..."}。song 传搜索结果整首（extra 原样透传）。"""
        return self._call_json(
            self._lib.music_core_play_url, json.dumps(song).encode("utf-8")
        )

    def lyric(self, song: dict) -> dict:
        """歌词：{"lyric": {"song_id","lines":[...]} | None}"""
        return self._call_json(
            self._lib.music_core_lyric, json.dumps(song).encode("utf-8")
        )
