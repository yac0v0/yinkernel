# 统一音乐 MCP 实测证据（2026-12-29）

新增 `crates/mcp-server`（yinkernel-mcp，stdio MCP，5.8MB release）：
一个入口统一 wy/tx/kg/kw/mg 五平台元数据，4 工具
list_platforms / search_music / get_lyric / import_playlist。
不内置音源、不取播放地址、不保存账号凭据。

## 社会实践（真实 stdio 往返，非 mock）

- initialize → serverInfo yinkernel-mcp 0.1.0；tools/list 4 工具。
- 聚合搜「夜曲 周杰伦」limit=3：返回 3 首（wy），tx HTTP 500、kw 请求
  失败逐平台摊开在 errors，未拖垮聚合。
- get_lyric 回传歌曲对象：wy 夜曲 66 行歌词真返回。
- 单平台「晴天 周杰伦」：wy 3 / kg 3 / kw 3 / mg 3 真返回；
  **tx 当前接口 HTTP 500**（既有搜索层问题，非 MCP 层；12-27 复验时
  五平台全通，QQ 接口疑似又变，需单独修搜索层 tx 路径）。
- 未知平台 zz → isError=true 明确报错；进程正常退出 exit 0。

## 单元测试

cargo test -p yinkernel-mcp：2/2（协议分发、工具错误路径；
假音源只测逻辑，真实平台以上面 stdio 实测为准）。

## 未做/边界

- 账号级操作（建歌单/红心/日推）不在本层：需登录态，属各平台
  官方 CLI/Skill 或第三方 MCP 地盘。
- 播放取链不在本层：走用户自备 MusicFree/洛雪插件。
- tx 搜索接口修复是独立尾巴。
