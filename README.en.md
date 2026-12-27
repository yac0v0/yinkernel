# YinKernel — An Embeddable Music Kernel SDK (MusicFree / LX Music Compatible · Rust)

[简体中文](README.md) · **English** · [日本語](README.ja.md) · [한국어](README.ko.md)

[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-2021-orange.svg)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/platform-Linux%20%7C%20Windows%20%7C%20macOS-blue.svg)](#quick-start)
[![MusicFree Compatible](https://img.shields.io/badge/MusicFree-Compatible-purple.svg)](docs/SOURCE-FORMATS.md)
[![LX Music Compatible](https://img.shields.io/badge/LX%20Music-Compatible-teal.svg)](docs/SOURCE-FORMATS.md)

**YinKernel is an embeddable music kernel SDK**: a Rust kernel that handles music sources, aggregate search, playback queues, playlist import, lyrics, and automatic source failover. It is compatible with multiple plugin ecosystems — MusicFree plugins, LX Music （洛雪） source scripts, Baka, Ceru, and MyGO. Developers embed the kernel into their own app and only write or swap the frontend to change the look. It is not another player; it is the foundation you build a player on.

Typical scenario: a tavern-style / social app wants a music module so users can listen to songs — and later listen together with friends or an AI. Embed YinKernel and you don't have to integrate each platform yourself, write a playback queue, or parse lyrics. The frontend style can even be generated as a new package by an AI following the convention.

## Screenshots

The official frontend package (TTPlayer layout + Win7 Aero style) running on the host example, with search results returned live by the kernel's aggregate search (desktop 1280px / mobile 390px, captured 2026-12-27):

| Desktop | Mobile |
|---|---|
| ![Desktop](docs/assets/screenshot-desktop.svg) | ![Mobile](docs/assets/screenshot-mobile.svg) |

The platform row in the screenshots is the kernel's own search layer (NetEase Cloud Music / QQ Music / Kugou / Kuwo / Migu — metadata and lyrics only) plus the legal Archive.org source. Play URLs for platform songs are resolved by plugins the user imports; the kernel bundles no third-party sources (see the compliance statement).

## Feature Overview

| Capability | Description |
|---|---|
| 🎵 Aggregate search | Five-platform metadata + plugin sources searched concurrently, deduplicated, with failure isolation |
| 🔌 Multi-ecosystem compatibility | MusicFree / LX Music / Baka / Ceru / MyGO plugins and subscription manifests auto-detected |
| 🔁 Automatic failover | When resolving a play URL fails, the next candidate is tried and the audio stream is probed |
| 📋 Playlist import | Public playlist links from NetEase / QQ / Kugou / Kuwo, plus local file round-trip |
| 🎤 Synced lyrics | Multi-timestamp, translation alignment, scrolling highlight |
| 🧩 Multi-language bindings | Rust / JS-TS / C ABI / Python |
| 🎨 Frontend package | TTPlayer layout, Win7 Aero style, desktop/mobile variants — swap the package, swap the look |
| 🔒 Compliance boundary | No bundled or distributed third-party sources; plugins are user-imported and run in a sandbox |

## Feature Details

- **MusicFree plugin compatibility**: loads the existing MusicFree plugin ecosystem in a QuickJS sandbox (shims for 8 built-in packages, Promise bridge, cookie/storage isolation), with subscription manifest import, preflight checks, and version updates
- **LX Music resolution compatibility**: loads LX Music source scripts to resolve play URLs (event bus, `lx.request`, crypto/buffer/zlib host APIs)
- **Multi-format manifest detection**: subscription manifests and plugin code from MusicFree / LX Music / Baka / Ceru / MyGO are auto-detected; supported formats install directly, unsupported ones report the ecosystem name explicitly — no silent failures (see the compatibility matrix)
- **Five-platform metadata search**: Kuwo / Kugou / QQ / NetEase / Migu metadata and lyrics only, producing LX `musicInfo` fields; playback goes through user-imported plugins
- **Playlist import**: public playlist share links (including share text and short links) / raw IDs from NetEase Cloud Music / QQ Music / Kugou / Kuwo, public metadata only, tracks carry `musicInfo` for plugin resolution; MusicFree plugin `importPlaylist`/`importMusicSheet` supported; local playlist JSON import/export round-trips losslessly (Migu's public API is currently unavailable — import fails with an explicit error, see reports)
- **Aggregate search and automatic failover**: multi-source concurrency, deduplication, single-source failure isolation; failed resolution automatically tries the next candidate and probes the audio stream
- **Playback queue**: sequential / repeat-all / repeat-one / shuffle / play-next; synced lyric parsing (multi-timestamp, translation alignment)
- **Multi-language bindings**: Rust crate, JS/TS package (zero runtime dependencies), C ABI (cdylib + header), Python ctypes wrapper
- **Frontend package**: the official package uses a TTPlayer layout + Win7 Aero style, desktop/mobile variants, values locked in `frontend/default/tokens.json`; swap the package to swap the look, no host changes needed

## Compatibility Matrix

Whatever format of source link a user has, pasting it in should at least be recognized. Status matches [docs/SOURCE-FORMATS.md](docs/SOURCE-FORMATS.md); unfinished items are marked honestly:

| Ecosystem | Manifest parsing / subscription import | Plugin runtime | Play URL resolution | Notes |
|---|---|---|---|---|
| MusicFree | ✅ Parse + import + preflight + update check | ✅ Full-featured QuickJS sandbox | ✅ getMediaSource | Main channel; the webdav built-in is a placeholder |
| LX Music （洛雪） | ✅ Manifest parsing | ✅ Resolution loader (plugin-lx) | ✅ Resolution only | No search; search comes from the kernel's five-platform layer producing musicInfo |
| Baka V1 (legacy) | ✅ Parsing | ⚠️ Same family as MusicFree; detected, then trial-installed as MusicFree | ⚠️ Depends on trial install | Upstream archived |
| Baka V2 Provider | ✅ Parsing (baka-list/catalog) | ✅ Wrapped runtime | ✅ search/media.resolve/lyrics.get | Declarative capabilities contract; resolver binding etc. not wired |
| Ceru/澜音 v1 | ✅ Parsing | ✅ Auto-wrapped as resolution-only source | ✅ musicUrl contract | Includes getLyric wrapping |
| Ceru v2/v3 | ✅ Parsing (ceru-sub/ceru-list, incl. manifestVersion) | ✅ Wrapped runtime | ✅ tracks.search/resolve/lyrics | definePlugin/ctx.providers; pages/accounts etc. not wired |
| MyGO Music | ✅ Protocol link + plugin.json parsing | ✅ Wrapped runtime | ✅ search/stream/lyrics | Folder form, fetch allowlist enforced; remote/spawn not wired |
| YesPlayMusic 3.x plugins | ⚠️ GitHub repo/zip form detected | ❌ Not adapted | ❌ | plugin.json+JS, QuickJS |
| Listen1 | — No plugin ecosystem | — | — | Platform providers are built into the app; no third-party format to support |
| AlgerMusicPlayer | — No proprietary format | — | — | Built-in NetEase + LX script import; LX compatibility covers it |
| SPlayer | — No plugin format | — | — | NetEase API + Subsonic; covered via Subsonic |
| Subsonic/Navidrome | Native protocol | 🔜 Native adapter planned, not done | 🔜 | Legal self-hosted library; one protocol covers Navidrome/Gonic/Airsonic/Ampache |
| Jellyfin/Emby | Native protocol | 🔜 Native adapter planned, not done | 🔜 | Legal self-hosted library |
| WebDAV | Native protocol | 🔜 Native adapter planned, not done | 🔜 | Legal self-hosted library; MusicFree's webdav package also waits on this layer |
| Archive.org / local folders | Built-in native adapters | ✅ | ✅ | Legal sources, searchable and playable out of the box |

## Quick Start

Requires a Rust toolchain (`cargo`). All commands below were actually run and verified (2026-12-27).

```bash
# 1. Clone
git clone https://github.com/ya-chang/yinkernel.git
cd yinkernel

# 2. Start the host example (kernel + official frontend package),
#    then open http://127.0.0.1:8765 in a browser
cargo run -p music-host-web

# Or just aggregate-search in the terminal
cargo run -p music-cli -- "jazz piano"

# Run tests
cargo test
```

The host starts with 8 sources assembled: the Archive.org native source, the five-platform metadata search layer, an example MusicFree plugin, and an example LX resolution script (the latter two are this project's own Archive.org legal-source examples, for format demonstration only). The page aggregate-searches on load; click a platform button to filter, click a song to play (failed resolution fails over automatically and probes the audio stream).

Custom port / different frontend package / disable the platform search layer:

```bash
cargo run -p music-host-web -- 9000
MUSIC_FRONTEND_DIR=/path/to/my-frontend cargo run -p music-host-web
MUSIC_PLATFORM_SEARCH=0 cargo run -p music-host-web
```

### Adding Sources

The kernel bundles no third-party sources; users import their own. The host example provides a subscription import API: POST a subscription manifest URL (MusicFree or other ecosystems) and the kernel auto-detects the format, preflights and installs each plugin, and installed plugins join the source list immediately:

```bash
# Import a subscription manifest (use your own manifest URL;
# a local manifest file path also works)
curl -X POST http://127.0.0.1:8765/api/plugins/subscribe \
  -H 'Content-Type: application/json' \
  -d '{"name":"My subscription","url":"https://example.com/plugins.json"}'

# List installed plugins / check for updates
curl http://127.0.0.1:8765/api/plugins
curl -X POST http://127.0.0.1:8765/api/plugins/check-updates
```

The returned `outcomes` report each plugin's detected format (`format`), whether it installed (`ok`), and the failure reason if not. Formats that can't run yet fail with an explicit error instead of being forced through the wrong loader; Baka V2, Ceru v2/v3, and MyGO install via their wrapped runtime contracts. For subscription persistence, set `MUSIC_SUBSCRIPTIONS_FILE=/path/to/state.json` when starting the host; installed plugins are reassembled after restart.

LX scripts are resolution-only: the `musicInfo` produced by the kernel's search layer feeds directly into the script to resolve a play URL. See `examples/host-web/src/main.rs` for how the host assembles this.

## Demo

The quick start above is the working demo: host example + official frontend package, real search and real playback. Features:

- Aggregate search (all sources concurrent; single-source failures are isolated and shown honestly in the status line) and five-platform filtering
- Click to play: failed resolution fails over automatically + audio stream probing, with the failover result shown in the status line
- Synced lyric scrolling/highlight, cover art, seek bar, volume, and four playback modes (sequential / repeat-all / repeat-one / shuffle)
- Playlist import: paste a share link/ID to import a public playlist; tracks play via resolution/failover; local playlist file import/export
- Desktop/mobile layouts (≤640px switches to mobile values automatically, locked in `frontend/default/tokens.json`)

For adding sources, see the subscription import API above (the official frontend package currently has no add-source panel; hosts wire their own panel against the API — that's the honest state, not a hidden feature). The demo bundles no third-party sources: out of the box it plays legal sources such as Archive.org; platform songs require the user to import their own plugins/scripts. See the compliance statement.

## Architecture

```
Host app (tavern / social / anything)
  └─ Frontend package (web; swap package, swap look; AI can restyle)
       └─ JS SDK / HTTP API / Tauri command / C ABI
            └─ Rust kernel music-core
                 ├─ Aggregate search / playback queue / lyrics / failover
                 └─ Unified source interface: Source
                      ├─ Five-platform metadata search (search only, no resolution)
                      ├─ Native adapters: Archive.org, local folders (legal sources)
                      ├─ MusicFree plugins (QuickJS sandbox, user-imported)
                      └─ LX Music source scripts (resolution only, user-imported)
```

## Integration in Three Steps

1. **Embed the kernel**: Rust hosts depend on the `music-core` crate directly (Tauri: `examples/host-tauri`; web service: `examples/host-web`) and assemble source adapters plus user-imported plugins as needed
2. **Expose the API to the frontend**: `/api/search`, `/api/play-url`, `/api/lyric`, `/api/sources`, `/api/plugins/subscribe`, `/api/playlist/import` (playlist link/ID import), `/api/playlist/import-file`, `/api/playlist/export` (the Song `extra` bag passes through untouched, so plugin-embedded hash/mid values are never lost)
3. **Ship a frontend package**: serve `frontend/default` statically or bundle it into the app; changing the look means changing only the package

See [docs/HOST-INTEGRATION.md](docs/HOST-INTEGRATION.md) for details.

## Directory Layout

| Path | Description |
|---|---|
| `crates/music-core` | Kernel: unified interface, aggregate search, queue, lyrics, failover |
| `crates/plugin-musicfree` | MusicFree plugin loader (sandbox) + multi-format manifest detection / subscription import |
| `crates/plugin-lx` | LX Music resolution loader |
| `crates/search-platforms` | Five-platform metadata search layer |
| `crates/source-archive` / `source-local` | Legal-source native adapters |
| `crates/music-core-ffi` | C ABI binding |
| `packages/music-core-js` / `music-core-py` | JS/TS and Python bindings |
| `frontend/default` | Official frontend package |
| `examples/host-web` / `host-tauri` / `cli` | Host examples |
| `docs/SOURCE-FORMATS.md` | Source-format compatibility matrix and per-format details |
| `docs/reports/` | Per-stage verification reports (real test records) |

The example plugins (`crates/plugin-musicfree/examples/`, `crates/plugin-lx/examples/`) are this project's own legal-source examples against the Archive.org free library, for format demonstration only.

## Compliance Statement

This project **does not bundle, distribute, or recommend** any commercial music platform's sources or resolution scripts. Built-in adapters only connect to legal sources (local music, Archive.org and other free libraries); the platform search layer only queries public metadata, lyrics, and public playlist track lists, and never resolves play URLs. Third-party plugins/scripts are imported by the user; their behavior and content are the responsibility of the plugin authors and the users. Please obtain music through legitimate channels.

## Status

Verified for real: host search + playback, real-format MusicFree plugin compatibility, LX resolution, automatic failover, subscription import, multi-format manifest parsing (MusicFree/Baka/Ceru/MyGO), Ceru v1 wrapped runtime, Baka V2 / Ceru v2/v3 / MyGO runtime contracts (self-written plugins, real search + resolution), five-platform search, playlist import (real public playlists from NetEase/QQ/Kugou/Kuwo + local file round-trip + plugin importPlaylist; Migu's API tested unavailable and reported as such), and the JS/C/Python bindings. Not done: YesPlayMusic runtime contract, Subsonic/Jellyfin/WebDAV native adapters (see the compatibility matrix); listen-together sync is planned for v2. Verification records are in `docs/reports/`.

## License and Sponsorship

MIT, see [LICENSE](LICENSE). Fully open source, maintained via sponsorship (sponsorship channels TBD).
