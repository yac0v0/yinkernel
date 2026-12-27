# Tauri 宿主骨架

同一前端包（`frontend/default`）+ 同一内核 crate，桌面宿主形态。

## 运行（需 Tauri 构建环境）

```bash
cargo install tauri-cli --version "^2"
cd examples/host-tauri
cargo tauri dev
```

## 前端桥接说明

Web 宿主里前端调 `fetch('/api/search?...')`；Tauri 里没有 HTTP 服务，
宿主需在页面加载前注入桥，把同样的调用转成 Tauri command：

```js
// 宿主注入（示意）：拦截前端包的 /api/* fetch，转发到 invoke
const { invoke } = window.__TAURI__.core;
window.MusicCore = {
  search: (q, limit) => invoke('search', { q, limit }),
  playUrl: song => invoke('play_url', { song }),
  lyric: song => invoke('lyric', { song }),
  sources: () => invoke('sources'),
};
```

当前前端包直接用 fetch 调 Web 宿主 API；Tauri 接入时二选一：
给前端包加一层 transport 抽象（fetch / invoke 自动切换），或在 Tauri
里起一个本地 HTTP 服务复用 host-web 的路由。前者是正式方案，待做。

## 未验证（如实）

- 本骨架未在本机编译：本机无 webkit2gtk / tauri-cli 环境。
- 代码按 Tauri 2 API 编写（State、command、generate_handler），
  插件路径打包时需改为 resource_dir。
- 内核逻辑与 host-web 完全一致且已实测，风险只在 Tauri 壳层。
