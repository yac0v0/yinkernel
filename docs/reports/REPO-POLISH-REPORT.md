# 仓库美化 + SEO + 敏感信息检查报告（2026-12-27）

## 1. 敏感信息检查（结论在前）

**发现 1 项需用户知情，其余干净。**

### ⚠️ 远端 commit 作者邮箱为个人 QQ 邮箱
- 本地 git 历史 9 个 commit 作者均为 `ya-chang@users.noreply.github.com`，干净。
- 但远端 snapshot push 生成的 commit，作者邮箱是用户的个人 QQ 邮箱（连接器以账号身份提交时带上的），在 GitHub commit 页公开可见。网页端提交的 release workflow commit 同样如此。
- 影响：邮箱公开，可能收到垃圾邮件/被关联身份；不是密钥泄露，不影响账号安全。
- 清理方案（需用户同意，未擅自执行）：① 接受公开（很多开源作者如此）；② GitHub 设置里开启「Keep my email addresses private」防后续，历史 commit 邮箱仍在；③ 历史重写（filter-repo 改作者邮箱 + force push）可彻底清除，但会改变全部 commit 哈希、需重新同步，且已公开期间可能已被抓取。建议先做 ②，是否做 ③ 用户定。

### 扫描范围与干净项
- 范围：本地 107 个跟踪文件全文 + git 全部历史（9 commit / 257 对象）+ 远端代码搜索 + 远端 commit 列表。
- 密钥/token/私钥/AWS/GitHub token/sk- 密钥/Bearer：**0 命中**（一处 `password: "[type=password]"` 是 cheerio 选择器，一处 mask-image 是 CSS，均为误报）。
- 密码赋值、URL 内嵌凭据、私有 IP：0 命中。127.0.0.1 均为本地宿主示例地址，正常。
- 个人路径（/home/、/Users/、盘符）：0 命中。邮箱仅 crypto-js 上游作者署名一处（开源许可要求保留）。
- 第三方插件代码：**未内置**。示例插件均为自写 Archive.org 合法源；shims 为开源 npm 包打包（许可证清单在 SHIMS-LICENSES.md）。
- 一处可选优化：`crates/plugin-musicfree/src/manifest.rs` 的 ignored 真实清单测试里写了第三方订阅站的三个清单 URL（只解析结构、不运行插件），报告文档也提及该站名。属格式兼容测试引用，非分发音源；若想更干净可改为环境变量注入 URL，用户定。

## 2. 仓库美化（本地已 commit，未 push）
- README：徽章（MIT/Rust/三平台/MusicFree 兼容/洛雪兼容）、特性总览表、标题与首段 SEO 化（见下）
- 新增 CONTRIBUTING.md、SECURITY.md、Issue 模板（bug/功能）、PR 模板
- 截图与目录结构图此前已有（桌面/移动截图、架构图、目录表），本轮保留

## 3. SEO
- README 标题改为「音核 YinKernel — 可嵌入的音乐内核 SDK（MusicFree / 洛雪兼容 · Rust）」，首段含关键词：音乐内核 SDK、Rust、MusicFree 插件、洛雪 LX Music、Baka、Ceru、MyGO、聚合搜索、歌单导入、自动换源
- 仓库描述建议（网页端 About 改）：`音核 YinKernel — 可嵌入的音乐内核 SDK（Rust），兼容 MusicFree 插件与洛雪音源，聚合搜索/歌单导入/自动换源，开发者只写前端`
- topics 已有：music、sdk、rust、musicfree、lx-music。建议补充（网页端加）：`music-player`、`tauri`、`quickjs`、`plugin-system`、`lyrics`、`playlist`、`audio`、`chinese`（GitHub topics 上限 20 个）
- 待网页端手动：仓库描述、补充 topics、（可选）开启邮箱隐私、Social preview 图（可用 docs/assets 截图）
