# music-core-py

音乐内核 Python 绑定：`ctypes` 薄封装 C ABI
（`crates/music-core-ffi`），零第三方依赖。

```bash
cargo build -p music-core-ffi   # 先编动态库（仓库根目录）
```

```python
from music_core import MusicCore

with MusicCore() as core:
    result = core.search("jazz piano", limit=5)
    url = core.play_url(result["songs"][0])["url"]
```

找库顺序：`MusicCore(lib_path=...)` > 环境变量 `MUSIC_CORE_LIB` >
仓库 `target/release`、`target/debug` 下的 `libmusic_core_ffi.*`。

调用同步阻塞；失败抛 `MusicCoreError`。真实验证：
`python3 examples/verify.py`。
