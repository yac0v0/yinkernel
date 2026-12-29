# 音核统一音乐 MCP 接入

一个 MCP 入口，统一网易云 / QQ音乐 / 酷狗 / 酷我 / 咪咕五大平台的
**元数据**能力。开发者和 AI Agent 只接这一个，不用为每个平台各接一个
第三方 MCP、各处理一套登录态、字段格式和失效风险。

## 为什么统一

各平台现状（2026-12-29 调研）：

| 平台 | 官方 MCP | 官方给 AI 的形态 | 第三方 MCP |
|---|---|---|---|
| 网易云 | 无 | 官方 CLI + Skill（需开放平台入驻） | 多个，走未公开接口+Cookie |
| QQ音乐 | 无 | 官方 Skill（只读查询） | 多个，走非官方接口 |
| 酷狗 | 无 | 无 | 控客户端型 / 聚合型 |
| 洛雪 | 无（issue 讨论中） | 开放 API（控本地播放器） | 增强分支内置 MCP |

碎片化的问题：每个 MCP 一套工具名、一套歌曲字段、一套登录方式，
Cookie 等同账号密码，接口随时被风控。音核的做法是把五平台收敛到
**同一套工具、同一套歌曲结构**，且只查公开元数据、不碰账号。

## 工具（4 个）

| 工具 | 作用 |
|---|---|
| `list_platforms` | 平台清单与能力声明 |
| `search_music` | 聚合搜索：`query` + `platform`(all/wy/tx/kg/kw/mg) + `limit` |
| `get_lyric` | 回传搜索结果的歌曲对象取歌词 |
| `import_playlist` | 分享链接/ID 自动识别平台导入歌单 |

歌曲结构统一：`id / source(平台码) / title / artist / album /
duration_secs / cover_url / extra`。`extra` 带洛雪 musicInfo，
宿主可直接交给洛雪脚本取链播放。

## 边界（重要）

- **不内置音源、不取播放地址**：本层只给元数据和歌词。播放走用户
  自备的 MusicFree 插件 / 洛雪脚本——这是音核的兼容层路线，不分发
  第三方音源、不绕会员。
- **不保存账号凭据**：不读 Cookie、不登录任何平台，只查公开搜索接口。
- 单平台失败不拖垮聚合：`search_music` 的 `errors` 逐平台摊开。

## 接入

构建：

```bash
cargo build --release -p yinkernel-mcp
# 产物 target/release/yinkernel-mcp（stdio MCP server）
```

MCP 宿主配置（Claude Desktop / Cursor / DSH 等通用形态）：

```json
{
  "mcpServers": {
    "yinkernel": {
      "command": "/path/to/yinkernel-mcp"
    }
  }
}
```

手动验证（stdio 逐行 JSON-RPC）：

```bash
printf '%s\n%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"search_music","arguments":{"query":"夜曲","platform":"all","limit":3}}}' \
  | ./target/release/yinkernel-mcp
```

## 与各平台官方/第三方 MCP 的关系

本层不替代账号级操作（建歌单、红心、日推需要登录态，那是各平台
官方 CLI/Skill 或第三方 MCP 的地盘，风险自担）。本层解决的是
「AI/开发者统一搜歌、拿歌词、导歌单」这一最高频、且不需要账号的
部分，并把播放交给用户自己的音源插件。
