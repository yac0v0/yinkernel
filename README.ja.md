# 音核 YinKernel — 組み込み可能な音楽カーネル SDK（MusicFree / 洛雪 LX Music 互換 · Rust）

[简体中文](README.md) · [English](README.en.md) · **日本語** · [한국어](README.ko.md)

[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-2021-orange.svg)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/platform-Linux%20%7C%20Windows%20%7C%20macOS-blue.svg)](#クイックスタート)
[![MusicFree 互換](https://img.shields.io/badge/MusicFree-互換-purple.svg)](docs/SOURCE-FORMATS.md)
[![洛雪 LX 互換](https://img.shields.io/badge/洛雪%20LX-互換-teal.svg)](docs/SOURCE-FORMATS.md)

**音核 YinKernel は組み込み可能な音楽カーネル SDK です**：Rust カーネルが音源、集約検索、再生キュー、プレイリスト取り込み、歌詞、自動音源切り替えを担い、MusicFree プラグイン、洛雪（LX Music）音源スクリプト、Baka、Ceru、MyGO など複数エコシステムの形式に互換します。開発者はカーネルを自分のアプリに組み込み、フロントエンドを書く／差し替えるだけで見た目を変えられます。もう一つのプレーヤーではなく、プレーヤーの土台です。

典型的な場面：酒場系／ソーシャル系アプリに音楽モジュールを単独で開き、ユーザーに曲を聴かせ、将来的には友人や AI と一緒に聴けるようにしたい——音核を組み込めば、各プラットフォームへの個別対応も、再生キューや歌詞パースの実装も不要で、フロントエンドのスタイルは規約に沿って AI に新パッケージを生成させることもできます。

## スクリーンショット

公式フロントエンドパッケージ（千千静聴レイアウト + Win7 Aero スタイル）をホストサンプル上で動かした実画面。検索結果はカーネルがリアルタイムに集約したもの（デスクトップ 1280px / モバイル 390px、2026-12-27 撮影）：

| デスクトップ版 | モバイル版 |
|---|---|
| ![デスクトップ版](docs/assets/screenshot-desktop.svg) | ![モバイル版](docs/assets/screenshot-mobile.svg) |

スクリーンショットのプラットフォーム行はカーネル自前の検索層（网易云/QQ音乐/酷狗/酷我/咪咕はメタデータと歌詞のみ）＋ Archive.org の合法音源です。プラットフォーム曲の再生 URL はユーザーが取り込んだプラグインが解決し、カーネルは第三者音源を一切同梱しません（コンプライアンス声明を参照）。

## 機能概要

| 能力 | 説明 |
|---|---|
| 🎵 集約検索 | 5 プラットフォームのメタデータ＋プラグイン音源を並行検索、重複排除、失敗分離 |
| 🔌 マルチエコシステム互換 | MusicFree / 洛雪 / Baka / Ceru / MyGO のプラグインと購読マニフェストを自動判別 |
| 🔁 自動音源切り替え | 再生 URL の取得失敗時に次の候補を試し、音声ストリームをプローブ |
| 📋 プレイリスト取り込み | 网易云/QQ/酷狗/酷我の公開プレイリストリンク取り込み、ローカルファイルの往復 |
| 🎤 同期歌詞 | 複数タイムスタンプ、翻訳アラインメント、スクロールハイライト |
| 🧩 多言語バインディング | Rust / JS-TS / C ABI / Python |
| 🎨 フロントエンドパッケージ | 千千静聴レイアウト Win7 Aero スタイル、デスクトップ／モバイル両版、パッケージ差し替えで見た目変更 |
| 🔒 コンプライアンス境界 | 第三者音源を同梱・配布せず、プラグインはユーザー取り込み・サンドボックス実行 |

## 機能詳細

- **MusicFree プラグイン互換**：QuickJS サンドボックスで既存の MusicFree プラグインエコシステムを読み込み（組み込み 8 パッケージのシム、Promise ブリッジ、cookie/storage 分離）、購読マニフェストの取り込み・事前検査・バージョン更新に対応
- **洛雪の再生 URL 解決互換**：洛雪音源スクリプトを読み込んで再生 URL を取得（イベントバス、lx.request、crypto/buffer/zlib ホスト API）
- **多形式マニフェスト判別**：MusicFree / 洛雪 / Baka / Ceru / MyGO など各エコシステムの購読マニフェストとプラグインコードの形式を自動判別。対応形式はそのままインストール、未対応はエコシステム名を明示してエラー（互換マトリクス参照）
- **5 プラットフォームのメタデータ検索**：酷我/酷狗/QQ/网易/咪咕はメタデータと歌詞のみを検索し、洛雪の musicInfo フィールドを生成。再生はユーザー取り込みプラグイン経由
- **プレイリスト取り込み**：网易云/QQ音乐/酷狗/酷我の公開プレイリスト共有リンク（共有文・短縮リンク含む）／純 ID の取り込み。公開メタデータのみを検索し、曲にはプラグイン解決用の musicInfo が付く。MusicFree プラグインの `importPlaylist`/`importMusicSheet` に対応。ローカルプレイリストファイル JSON の取り込み／書き出しは往復一致（咪咕の公開 API は現在利用不可で、取り込みは明示的にエラー。レポート参照）
- **集約検索と自動音源切り替え**：複数音源の並行検索、重複排除、単一音源の失敗分離。取得失敗時は次の候補を自動で試し音声ストリームをプローブ
- **再生キュー**：順次／全曲リピート／1 曲リピート／シャッフル／次に再生。歌詞の同期パース（複数タイムスタンプ、翻訳アラインメント）
- **多言語バインディング**：Rust crate、JS/TS パッケージ（ランタイム依存ゼロ）、C ABI（cdylib + ヘッダ）、Python ctypes ラッパー
- **フロントエンドパッケージ**：公式パッケージは千千静聴レイアウト + Win7 Aero スタイル、デスクトップ／モバイル両版。数値は `frontend/default/tokens.json` に確定。パッケージを替えれば見た目が変わり、ホスト側の変更は不要

## 互換マトリクス

ユーザーがどんな形式の音源リンクを持っていても、貼れば判別できるべきです。状態は [docs/SOURCE-FORMATS.md](docs/SOURCE-FORMATS.md) と一致し、未実装は正直に表記します：

| エコシステム | マニフェスト解析／購読取り込み | プラグイン実行 | 再生 URL 解決 | 説明 |
|---|---|---|---|---|
| MusicFree | ✅ 解析＋取り込み＋事前検査＋更新確認 | ✅ QuickJS サンドボックス全機能 | ✅ getMediaSource | 主経路。webdav 組み込みパッケージはプレースホルダ |
| 洛雪 LX | ✅ マニフェスト解析 | ✅ 解決ローダー（plugin-lx） | ✅ 解決のみ | 検索はしない。検索はカーネルの 5 プラットフォーム検索層が musicInfo を生成 |
| Baka V1（旧） | ✅ 解析 | ⚠️ MusicFree と同族。判別後 MusicFree として試行インストール | ⚠️ 試行結果次第 | 上流はアーカイブ済み |
| Baka V2 Provider | ✅ 解析（baka-list/catalog） | ✅ ラップ実行 | ✅ search/media.resolve/lyrics.get | capabilities 宣言型契約。resolver バインド等は未接続 |
| Ceru/澜音 v1 | ✅ 解析 | ✅ 解決専用音源へ自動ラップ | ✅ musicUrl 契約 | getLyric ラップ含む |
| Ceru v2/v3 | ✅ 解析（ceru-sub/ceru-list、manifestVersion 含む） | ✅ ラップ実行 | ✅ tracks.search/resolve/lyrics | definePlugin/ctx.providers。ページ／アカウント等は未接続 |
| MyGO Music | ✅ プロトコルリンク＋plugin.json 解析 | ✅ ラップ実行 | ✅ search/stream/lyrics | フォルダ形式、fetch 許可リストを強制。remote/spawn は未接続 |
| YesPlayMusic 3.x プラグイン | ⚠️ GitHub リポジトリ/zip 形式を判別 | ❌ 未対応 | ❌ | plugin.json+JS、QuickJS |
| Listen1 | — プラグインエコシステムなし | — | — | プラットフォーム provider はアプリ内蔵。互換すべき第三者形式なし |
| AlgerMusicPlayer | — 独自形式なし | — | — | 网易云内蔵＋LX スクリプト取り込み。LX 互換でカバー |
| SPlayer | — プラグイン形式なし | — | — | 网易云 API+Subsonic。Subsonic でカバー |
| Subsonic/Navidrome | ネイティブプロトコル | 🔜 ネイティブアダプタ計画中、未実装 | 🔜 | 合法な自前ライブラリ。1 プロトコルで Navidrome/Gonic/Airsonic/Ampache 対応 |
| Jellyfin/Emby | ネイティブプロトコル | 🔜 ネイティブアダプタ計画中、未実装 | 🔜 | 合法な自前ライブラリ |
| WebDAV | ネイティブプロトコル | 🔜 ネイティブアダプタ計画中、未実装 | 🔜 | 合法な自前ライブラリ。MusicFree の webdav パッケージもこの層待ち |
| Archive.org / ローカルフォルダ | 内蔵ネイティブアダプタ | ✅ | ✅ | 合法音源。開いてすぐ検索・再生可能 |

## クイックスタート

Rust ツールチェーン（`cargo`）が必要です。以下のコマンドはすべて実走検証済み（2026-12-27）。

```bash
# 1. クローン
git clone https://github.com/ya-chang/yinkernel.git
cd yinkernel

# 2. ホストサンプルを起動（カーネル + 公式フロントエンドパッケージ）
#    ブラウザで http://127.0.0.1:8765 を開く
cargo run -p music-host-web

# またはターミナルだけで集約検索
cargo run -p music-cli -- "jazz piano"

# テスト実行
cargo test
```

ホスト起動時は 8 音源が組み立てられます：Archive.org ネイティブ音源、5 プラットフォームのメタデータ検索層、サンプル MusicFree プラグイン、サンプル洛雪解決スクリプト（後者 2 つは本プロジェクト自作の Archive.org 合法音源サンプルで、形式デモ専用）。ページを開くと自動で集約検索し、プラットフォームボタンで絞り込み、曲をクリックで再生します（取得失敗時は自動切り替え＋音声ストリームプローブ）。

ポート指定／フロントエンドパッケージ変更／プラットフォーム検索層オフ：

```bash
cargo run -p music-host-web -- 9000
MUSIC_FRONTEND_DIR=/path/to/my-frontend cargo run -p music-host-web
MUSIC_PLATFORM_SEARCH=0 cargo run -p music-host-web
```

### 音源の追加

カーネルは第三者音源を同梱せず、音源はユーザーが自分で取り込みます。ホストサンプルには購読取り込み API があり、MusicFree など各エコシステムの購読マニフェスト URL を送ると、カーネルが形式を自動判別し、1 つずつ事前検査してインストールします。インストール済みプラグインは即座に音源リストに入ります：

```bash
# 購読マニフェストを取り込む（自分のマニフェスト URL に置き換え。
# ローカルのマニフェストファイルパスも可）
curl -X POST http://127.0.0.1:8765/api/plugins/subscribe \
  -H 'Content-Type: application/json' \
  -d '{"name":"マイ購読","url":"https://example.com/plugins.json"}'

# インストール済みプラグイン確認 / 更新確認
curl http://127.0.0.1:8765/api/plugins
curl -X POST http://127.0.0.1:8765/api/plugins/check-updates
```

返却される `outcomes` には各プラグインの判別形式（`format`）、インストール成否（`ok`）、失敗理由が 1 件ずつ入ります。実行未対応の形式は明示的にエラーになり、間違ったローダーで無理に動かすことはありません。Baka V2、Ceru v2/v3、MyGO は実行契約でラップしてインストールされます。購読の永続化：ホスト起動時に `MUSIC_SUBSCRIPTIONS_FILE=/path/to/state.json` を設定すると、再起動後にインストール済みプラグインが自動で組み立て直されます。

洛雪スクリプトは解決専用です：カーネル検索層が生成した `musicInfo` をそのままスクリプトに渡して再生 URL を取得します。ホスト側の組み立て方は `examples/host-web/src/main.rs` を参照してください。

## Demo 説明

上のクイックスタートで起動するのがそのまま使える demo です：ホストサンプル＋公式フロントエンドパッケージ、実検索・実再生。機能：

- 集約検索（全音源並行、単一音源の失敗は分離してステータス行に正直に表示）と 5 プラットフォーム絞り込み
- クリック再生：取得失敗時は自動音源切り替え＋音声ストリームプローブ、切り替え結果をステータス行に表示
- 同期歌詞のスクロールハイライト、カバー、シークバー、音量、順次／全曲リピート／1 曲リピート／シャッフルの 4 再生モード
- プレイリスト取り込み：共有リンク/ID を貼って公開プレイリストを取り込み、曲は解決／自動切り替えで再生。ローカルプレイリストファイルの取り込み／書き出し
- デスクトップ／モバイル両レイアウト（≤640px で自動的にモバイル数値へ切替、`frontend/default/tokens.json` に確定）

音源の追加方法は前節の購読取り込み API を参照してください（公式フロントエンドパッケージには現時点で音源追加パネルがなく、パネルはホスト側で API に合わせて自前で接続します。これは正直な現状で、隠し機能ではありません）。Demo は第三者音源を一切同梱しません：開いてすぐ再生できるのは Archive.org などの合法音源で、プラットフォーム曲の再生にはユーザーが自分のプラグイン／スクリプトを取り込む必要があります。コンプライアンス声明を参照してください。

## アーキテクチャ

```
ホストアプリ（酒場／ソーシャル／任意）
  └─ フロントエンドパッケージ（Web、差し替えで見た目変更、AI がスタイル変更可）
       └─ JS SDK / HTTP API / Tauri command / C ABI
            └─ Rust カーネル music-core
                 ├─ 集約検索 / 再生キュー / 歌詞 / 自動音源切り替え
                 └─ 統一音源インターフェース Source
                      ├─ 5 プラットフォームのメタデータ検索（検索のみ、解決なし）
                      ├─ ネイティブアダプタ：Archive.org、ローカルフォルダ（合法音源）
                      ├─ MusicFree プラグイン（QuickJS サンドボックス、ユーザー取り込み）
                      └─ 洛雪音源スクリプト（解決専用、ユーザー取り込み）
```

## 組み込み 3 ステップ

1. **カーネルを組み込む**：Rust ホストは `music-core` crate に直接依存（Tauri は `examples/host-tauri`、Web サービスは `examples/host-web`）。必要に応じて音源アダプタとユーザー取り込みプラグインを組み立てる
2. **フロントエンドへ API を公開**：`/api/search`、`/api/play-url`、`/api/lyric`、`/api/sources`、`/api/plugins/subscribe`、`/api/playlist/import`（プレイリストリンク/ID 取り込み）、`/api/playlist/import-file`、`/api/playlist/export`（Song の `extra` 拡張バッグはそのまま透過し、プラグインが埋めた hash/mid は失われない）
3. **フロントエンドパッケージを置く**：`frontend/default` を静的配信するかアプリに同梱。見た目を変えるならパッケージだけ替える

詳細は [docs/HOST-INTEGRATION.md](docs/HOST-INTEGRATION.md) を参照してください。

## ディレクトリ

| パス | 説明 |
|---|---|
| `crates/music-core` | カーネル：統一インターフェース、集約検索、キュー、歌詞、自動音源切り替え |
| `crates/plugin-musicfree` | MusicFree プラグインローダー（サンドボックス）＋多形式マニフェスト判別／購読取り込み |
| `crates/plugin-lx` | 洛雪解決ローダー |
| `crates/search-platforms` | 5 プラットフォームのメタデータ検索層 |
| `crates/source-archive` / `source-local` | 合法音源ネイティブアダプタ |
| `crates/music-core-ffi` | C ABI バインディング |
| `packages/music-core-js` / `music-core-py` | JS/TS、Python バインディング |
| `frontend/default` | 公式フロントエンドパッケージ |
| `examples/host-web` / `host-tauri` / `cli` | ホストサンプル |
| `docs/SOURCE-FORMATS.md` | 音源形式の互換マトリクスと各形式の詳細 |
| `docs/reports/` | 各段階の実測レポート（実検証記録） |

サンプルプラグイン（`crates/plugin-musicfree/examples/`、`crates/plugin-lx/examples/`）は本プロジェクト自作の合法音源サンプルで、Archive.org の無料ライブラリに接続する形式デモ専用です。

## コンプライアンス声明

本プロジェクトは商業音楽プラットフォームの音源や解決スクリプトを**同梱・配布・推奨しません**。内蔵アダプタは合法な音源（ローカル音楽、Archive.org などの無料ライブラリ）にのみ接続します。プラットフォーム検索層は公開メタデータ、歌詞、公開プレイリストの曲リストのみを検索し、再生 URL は取得しません。第三者プラグイン／スクリプトはユーザーが自分で取り込むもので、その挙動と内容はプラグイン作者と使用者の責任です。音楽コンテンツは正規の経路で入手してください。

## 状態

実検証済み：ホストの実検索・実再生、実形式 MusicFree プラグイン互換、洛雪解決、自動音源切り替え、購読取り込み、多形式マニフェスト解析（MusicFree/Baka/Ceru/MyGO）、Ceru v1 ラップ実行、Baka V2 / Ceru v2/v3 / MyGO 実行契約（自作プラグインで実検索・実解決）、5 プラットフォーム検索、プレイリスト取り込み（网易/QQ/酷狗/酷我の実公開プレイリスト取り込み＋ローカルファイル往復＋プラグイン importPlaylist。咪咕 API は実測で不通と明示）、JS/C/Python 3 バインディング。未実装：YesPlayMusic 実行契約、Subsonic/Jellyfin/WebDAV ネイティブアダプタ（互換マトリクス参照）。一緒に聴く同期は第 2 版。実測記録は `docs/reports/` にあります。

## ライセンスとスポンサー

MIT、[LICENSE](LICENSE) を参照。完全オープンソースで、スポンサーにより維持します（スポンサー方法は追って補足）。
