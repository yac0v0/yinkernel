"""真实验证：ctypes 调 libmusic_core_ffi，对 Archive.org 真实搜索+取链。

先 cargo build -p music-core-ffi，再 python3 examples/verify.py [关键词]
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from music_core import MusicCore  # noqa: E402

query = sys.argv[1] if len(sys.argv) > 1 else "jazz piano"

with MusicCore() as core:
    print("version:", core.version)
    print("sources:", core.sources())
    result = core.search(query, limit=5)
    print(f'search "{query}" -> {len(result["songs"])} songs, errors={result["errors"]}')
    for s in result["songs"]:
        print(f'  [{s["source"]}] {s["title"]} — {s["artist"]} (id={s["id"]})')
    if not result["songs"]:
        print("FAIL: 搜索无结果")
        sys.exit(1)
    # 个别 Archive.org 条目无音频文件，逐首试到能播的
    from music_core import MusicCoreError

    play = first = None
    for song in result["songs"]:
        try:
            play, first = core.play_url(song), song
            break
        except MusicCoreError as e:
            print(f"play_url 失败（换下一首）: {e}")
    if not play or not play["url"].startswith("http"):
        print("FAIL: 全部取链失败")
        sys.exit(1)
    print("play_url:", play["url"])
    lyric = core.lyric(first)
    print("lyric:", lyric["lyric"] and f'{len(lyric["lyric"]["lines"])} lines')
print("OK")
