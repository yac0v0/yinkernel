# 音源格式兼容性调研+实现报告（2026-12-27）

用户要求：去网上找音源格式，主打兼容性好。只读公开文档/仓库/清单，
未下载运行第三方音源，未内置任何音源，未 push。

## 调研结论

详见 docs/SOURCE-FORMATS.md（支持状态矩阵+各格式细节）。要点：

- 生态分三类：单文件 JS 插件（MusicFree/LX/Ceru v1/Baka）、
  文件夹+plugin.json 导出函数（MyGO/YesPlayMusic 3.x）、
  无插件格式（Listen1/Alger/SPlayer，靠 LX/Subsonic 覆盖）。
- 分发站 hebijunge 一站五格式：MusicFree 58 / Ceru v2+v3 55×2 / Baka V2 58 /
  LX 六源合一，清单结构各异但同族（plugins 数组）。
- Ceru 清单 file 相对 ceru-plugins/ 目录（实测 404→200 定位），
  v3 带 manifestVersion；Baka catalog 带 capabilities；MyGO plugin.json
  入口字段是 main 不是 entry（实测真实仓库修正）。

## 内核实现（crates/plugin-musicfree/src/manifest.rs 新增）

1. 多格式清单解析+自动识别：MusicFree/Baka/Ceru/通用
   （plugins/data/list/items、url/download/file/path/srcUrl、相对地址解析、
   Ceru ceru-plugins/ 子目录规则、id/qualities/sha256/manifestVersion 保留）。
2. MyGO 协议解析：mygo-music://install-plugin?repo=、github.com/owner/repo，
   拉 plugin.json（main/master 候选）解析元信息，入口文件尝试安装。
3. 插件代码格式识别：LX/Ceru v1/Ceru v2+/Baka V2/MyGO/MusicFree/未知，
   安装前识别，不支持的明确报生态名，不静默失败。
4. Ceru v1 自动包装运行：pluginInfo/sources/musicUrl/getLyric 转
   MusicFree 形态仅取链源，cerumusic.request 用 axios 垫片顶，
   音质名映射 low/standard/high/super→128k/320k/flac/flac24bit。
5. subscription 导入结果逐条带 format；新增 preview_subscription
   只解析不安装（前端预览用）；InstalledPlugin 记录 format（旧存档兼容）。

## 真实验证

- 公开清单真实解析（ignored 测试实跑，只解析结构不运行插件）：
  padao/main.json → MusicFree 7 条；baka-list-common.json → Baka 7 条；
  ceru-sub-v2-common.json → Ceru 7 条，file 正确解析到 ceru-plugins/ 下。
- MyGO 真实仓库 plugin.json 拉取解析（master 分支，main 字段修正来源）。
- 自写 Ceru v1 插件真实安装+取链+歌词测试通过；
  不支持格式（Ceru v2+/LX 走错通道）明确报错测试通过。
- cargo test --workspace：42 passed / 0 failed / 5 ignored。

## 未做/缺口

- Baka V2 Provider、Ceru v2/v3、MyGO/YesPlayMusic 运行契约未适配
  （识别+清单已通，运行待下一批；MyGO 与 YesPlayMusic 形态相近可共用一层）。
- Subsonic/Jellyfin/WebDAV 原生适配器未做（合法自建曲库，规划中）。
- MusicFree webdav 包仍占位。

## 前端 demo 改动清单（交回，未动 demo）

1. 添加音源面板识别五种输入：订阅清单 URL（任意生态）、单插件 URL、
   粘贴代码、MyGO 协议链接、GitHub 仓库地址；识别结果显示生态名。
2. 订阅导入先 preview 列出插件（名称/版本/格式），逐个显示安装结果与失败原因。
3. Ceru v1 插件浏览器内同样可包装运行（musicUrl 契约+cerumusic.request 垫片）；
   Baka V2/Ceru v2+/MyGO 显示「清单可解析，运行待适配」。
4. 浏览器 CORS 限制如实标注在每个失败条目上，不笼统报错。

## 状态

改动在本地工作区（manifest.rs 新增、subscription.rs/lib.rs/Cargo.toml 修改、
docs/SOURCE-FORMATS.md、本报告），未 commit 未 push，等用户同意。
