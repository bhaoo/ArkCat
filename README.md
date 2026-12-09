<div align="center">
  <img src="./app-icon.png" width="160" height="160" alt="ArkCat Logo" />

  <h1>ArkCat</h1>

  <p>
    <strong>“博士，欢迎回来。”</strong><br>
    一个《明日方舟》寻访记录统计与分析工具<br>
    支持 Windows / macOS / Linux
  </p>

  <p>
    <img src="https://img.shields.io/github/v/release/bhaoo/ArkCat?style=flat-square&label=Release&color=%23747781&labelColor=%2384B3C7" />
    <img src="https://img.shields.io/github/downloads/bhaoo/ArkCat/total?style=flat-square&label=Downloads&color=%23747781&labelColor=%2384B3C7" />
    <img src="https://img.shields.io/github/last-commit/bhaoo/ArkCat/main?style=flat-square&color=%23747781&labelColor=%2384B3C7" />
    <img src="https://img.shields.io/github/license/bhaoo/ArkCat?style=flat-square&color=%23747781&labelColor=%2384B3C7" />
  </p>
</div>

---

## 功能特性

### 账号与服务器

- **多账号管理**：支持多个账号，并可在顶部快速切换查看。
- **官服 / B服支持**：根据角色绑定渠道自动识别官服与B服。
- **账号信息本地保存**：账号身份凭证（Token）、寻访记录与同步状态均保存在本地，不依赖第三方云服务。

### 寻访记录同步

- **添加账号同步**：支持应用内打开官网登录窗口自动抓取 Token，也支持手动粘贴 Token 添加账号。
- **增量同步**：点击「同步」同时增量拉取干员寻访记录，按寻访类别分页（50 条/页）向前回溯，遇到本地已有记录即停止，只补拉新增部分。
- **全量同步**：右键「同步」按钮进入 **全量同步**，重新拉取全部类别近 90 天的记录并与本地合并，用于补齐本地缺失的记录。
- **重复记录自动去重**：以 `poolId:charId:gachaTs:pos` 作为唯一键，相同记录不会重复写入。
- **同步进度可视化**：同步过程中在顶部显示当前类别与页码，便于了解同步状态。
- **新卡池自动补全**：同步中遇到元数据未收录的卡池时，会在后台自动刷新一次元数据。

### WebDAV 跨设备同步

- **WebDAV 远端同步**：支持将寻访记录同步到自建 WebDAV 服务，用于多设备同步数据。
- **同步全部账号**：设置页可一次同步全部可同步账号，自动判断 上传 / 拉取 / 合并 / 无变化。
- **自动同步**：新增账号信息或同步到新的抽卡记录后，可自动将有变化的账号推送到 WebDAV。
- **静默模式**：仅影响自动同步。开启后成功不提示、失败仍提示；关闭后无论成功或失败均提示。
- **从 WebDAV 恢复**：读取远端已有账号列表，按账号选择恢复到本地（以远端覆盖本地）。
- **冲突保护**：账号身份字段（key / UID / provider / roleId）不一致，或远端文件结构损坏时暂停同步，并把本地与远端快照落盘到 `userData/webdavConflicts/`；双端都有改动时执行并集合并而非直接覆盖。
- **账号凭证不上传**：WebDAV 仅同步寻访记录与账号基础信息，不包含登录凭证（Token）。

### 统计与展示

- **卡池类型分栏**：按 限定寻访 / 标准寻访 / 中坚寻访 / 联动寻访 / 其他寻访 分类查看，每类显示累计抽数与垫抽。
- **总览指标**：总抽数、6★ 出货数、6★ 概率、平均出货抽数。
- **垫抽与概率**：标准 / 中坚寻访的保底在同类卡池间共享，侧栏与详情页均显示当前已垫抽数；垫抽 ≥ 50 时按 `2% + (垫抽 - 49) × 2%` 显示当前 6★ 概率（上限 100%）。
- **稀有度分布图表**：饼图展示 3★–6★ 数量与占比，并给出各星级占比、平均每只抽数。
- **6★ 历史记录**：支持干员头像展示，标注卡池名与卡池内累计抽数 `[N]`，以及 `UP` / “歪” / “新” 标记与该次出货的垫抽进度条（`/99`）。
- **卡池详情页**：按保底分组聚合展示（共享保底 / 独立保底），每组给出总抽数、已垫抽数、6★ 数量与平均出货，横向排列该组全部 6★ 出货卡片。

### 元数据与图片资源

- **启动自动检查**：每次启动静默检查远端元数据更新，增量同步干员表与卡池信息（含各卡池 UP 六星列表），补全本地卡池数据。
- **按需懒加载与本地缓存**：干员头像在展示时按需拉取，校验 SHA-256 后持久化缓存到 `userData/metadata/`，不参与 WebDAV 同步。
- **手动更新**：设置页支持「检查并更新」「强制重新拉取」与「清理图片缓存」，并展示已加载干员数、卡池数、元数据文件大小与缓存统计。

### 导入与导出

- **兼容导入**：支持抽卡记录工具箱旧版 JSON、[ArkRecord](https://github.com/DuskXi/ArkRecord-web) v2.0 以及 ArkCat 自身导出文件，自动按卡池与时间窗口去重合并。
- **导出 JSON**：按 [ArkRecord](https://github.com/DuskXi/ArkRecord-web) v2.0 结构导出当前账号全部记录，便于与其他工具互通或备份。
- **导出 Excel**：生成 `.xlsx`，含时间、干员名称、星级、卡池名称、保底分组、规则类型、是否 New、是否 UP，并按星级与标记着色。

### 使用体验

- **跨平台支持**：支持 Windows / macOS / Linux。
- **主题切换**：支持跟随系统、亮色模式、暗色模式。
- **网络代理**：支持跟随系统代理、自定义代理（HTTP / HTTPS / SOCKS5，可带鉴权）与强制直连。

## 技术栈

- **前端**：Nuxt 4 + Vue 3 + TypeScript
- **UI**：@nuxt/ui + Tailwind CSS
- **图表**：ECharts
- **桌面端**：Tauri 2


## 界面预览

> 预览图可能与当前版本略有差异，以实际界面为准。

<div align="center">
  <table>
    <tr>
      <td align="center" width="50%">
        <img src="./images/index.png" width="100%" alt="卡池总览图">
      </td>
      <td align="center" width="50%">
        <img src="./images/pools.png" width="100%" alt="卡池详情图">
      </td>
    </tr>
  </table>
</div>


## 下载与安装

本工具支持 **Windows / macOS / Linux**

1. 前往 [Releases](https://github.com/bhaoo/ArkCat/releases) 页面。
2. 下载最新版本中与你系统对应的安装包（Windows / macOS / Linux）。
   - Windows 可以直接下载**便携版**（ArkCat_Portable.exe）
   - macOS 请按芯片类型选择 Intel 或 Apple Silicon 版本（`.dmg`）
   - Linux 推荐通过 `deb` 方式安装（通过 `AppImage` 安装可能因 GLib 版本问题导致打开白屏）
3. 运行即可（Windows 请确保应用所在目录具备写入权限，以便创建/写入 `userData/`）。

## 数据存储位置

- **Windows**: `exe` 同级目录下的 `userData/` 目录中。
- **macOS**: `~/Library/Application Support/com.bhao.arkcat/userData/`
- **Linux**: `~/.local/share/com.bhao.arkcat/userData/`

目录结构：

```
userData/
├── config.json                    # 账号、主题、WebDAV、代理等配置（含 Token）
├── gachaData/
│   └── arknights/
│       └── <UID>.json             # 每个角色一份寻访记录
├── metadata/                      # 元数据索引与干员头像缓存
└── webdavConflicts/               # WebDAV 冲突时的本地 / 远端快照
```

## 使用说明

### 添加账号

左上角「添加账号」支持两种方式：

- **打开官网登录并自动获取**（推荐）：在应用内打开鹰角官网登录窗口，登录成功后自动抓取 Token 并识别角色。
- **手动输入 Token**：在鹰角网络[官网](https://user.hypergryph.com/)登录后，通过 [接口](https://web-api.hypergryph.com/account/info/hg) 获取 Token 并粘贴。

添加成功后，可在顶部下拉选择对应角色进行同步与查看。

> [!CAUTION]
> Bilibili 渠道服 ⚠ 注意
>
> 使用「添加账号同步」前，请先前往鹰角网络用户中心 [角色绑定](https://user.hypergryph.com/) 处绑定 Bilibili 服帐号，否则该角色不会出现在绑定列表中。

### 同步寻访数据

1. 先在顶部选择需要查看的角色账号。
2. 点击左侧 **同步**，即可完成近期记录的增量同步（默认拉取近 90 天）。
3. 如果怀疑本地记录缺失，右键 **同步** 按钮选择 **全量同步** 重新拉取全部类别记录（官方已不再保留的过期记录无法找回）。
4. 同步完成后，可在「总览」与「详情」页直接切换查看统计结果。

## WebDAV 相关

> [!NOTE]
>
> WebDAV 同步功能默认不开启，按需使用~

WebDAV 适用于多设备之间同步寻访记录。**同步内容不包含账号 Token**，Token 仍只保存在本地。

1. 打开设置页，找到 **WebDAV 同步**。
2. 填写以下信息：
   - `URL`：你的 WebDAV 服务地址，例如 `https://example.com`
   - `目录`：远端保存目录，例如 `/arkcat`
   - `用户名`
   - `密码`
3. 点击 **保存配置**。
4. 点击 **连接测试**，确认基础目录和 `manifest.json` 可正常读写。
5. 点击 **立即同步全部账号**，将当前全部可同步账号推送到远端或从远端对齐。

以 OpenList 为例：

| 字段 | 值 |
|-------|-------|
| URL   | http[s]://你的域名:端口/dav/        |
| 目录   | /arkcat                            |
| 用户名 | 你在 OpenList 网页端登录使用的用户名 |
| 密码   | 你在 OpenList 网页端登录使用的密码   |

### WebDAV 自动同步

设置页中可选开启 **自动同步**：

- 开启后，在以下场景会自动同步有变化的账号到 WebDAV：
  - 新增账号信息后
  - 同步到新的抽卡记录后
- **静默模式** 仅影响自动同步：
  - 开启：成功不弹提示，失败仍提示
  - 关闭：显示自动同步结果

### 从 WebDAV 恢复

> [!CAUTION]
> 从 WebDAV 恢复更接近将远端数据还原到本地；如果你希望先比较再决定而非从远端覆盖，请使用「立即同步全部账号」。

如果你在另一台设备上已经同步过数据，可以在设置页点击 **从 WebDAV 恢复**：

1. 读取远端已有账号列表。
2. 选择一个或多个账号恢复到本地。
3. 恢复后会写入本地寻访记录，并保留本地已有的登录凭证信息。

## 元数据与网络代理

### 元数据与图片资源

> [!NOTE]
>
> 默认数据源包含 [Kengxxiao/ArknightsGameData](https://github.com/Kengxxiao/ArknightsGameData) 与 [PRTS Wiki](https://prts.wiki/) ，干员头像取自 PRTS / ArknightsGameResource。应用启动时会自动静默检查元数据更新，若网络受限，可配合下方网络代理使用~

在设置页的 **元数据与图片资源** 卡片中可以进行以下管理：

- **检查并更新**：手动检测并增量同步最新干员表与卡池信息。
- **强制重新拉取**：忽略本地缓存校验，重新拉取并清洗远端元数据。
- **清理图片缓存**：清空 `userData/metadata/` 下已缓存的头像文件，保留核心元数据索引，后续浏览页面时再按需拉取。

### 网络代理

如果访问数据源拉取元数据或检查软件更新较慢，可以在设置页的 **网络代理** 卡片中进行配置：

1. 选择代理模式：
   - **跟随系统代理**（默认）：读取操作系统或环境变量中的代理设置。
   - **自定义代理**：填写代理服务器地址（支持 `http://`、`https://`、`socks5://`、`socks5h://`，如 `http://127.0.0.1:7890`；需要鉴权可写为 `http://用户名:密码@host:port`）。
   - **强制直连**：忽略系统代理，直接连接远端服务器。
2. 按需勾选生效模块，默认勾选了 **元数据资源** 和 **软件更新检查**。
3. 可先点击 **连通性测试** 验证代理可用性，确认无误后点击 **保存配置** 立即生效。

## 注意事项

- 为了防止频繁请求触发 API 风控，同步过程中连续的请求之间会设置一定的延迟，因此若所需拉取页数较多，拉取时间会稍长一些，请耐心等待 ❤。
- 官方接口仅保留近 90 天的寻访记录，超出部分无法通过接口拉取，只能依赖本地已有记录或历史导入。

## 免责声明

本项目为非官方工具，与 **鹰角网络 (Hypergryph)** 及其旗下组织/团体/工作室没有任何关联。游戏图片与数据版权归各自权利人所有。

- 本软件按“现状”提供，不保证可用性、稳定性或数据准确性；使用过程中造成的任何数据损失、功能异常或经济损失均由用户自行承担。
- 本软件仅供个人学习与研究使用，禁止商业化使用、再分发或提供任何增值服务；因违反上述限制产生的责任由使用者自行承担。
- 使用本软件需遵守所在地法律法规、游戏/平台服务条款及知识产权要求；如有合规/安全疑虑，请立即停止使用并卸载。
- 本项目不会采集或上传任何个人隐私，所有用户数据与登录凭据仅存储在本地；涉及的游戏数据均由用户自行选择导入/导出。

## 最后

如有建议或者问题，可以在 Issue 提出：https://github.com/bhaoo/ArkCat/issues

感谢 [@DuskXi](https://github.com/DuskXi) 的 [ArkRecord](https://github.com/DuskXi/ArkRecord-web) 项目提供的获取思路和方法，如果各位想使用 Web 端可以试试～

感谢 [ArknightsGameData](https://github.com/Kengxxiao/ArknightsGameData) 、[ArknightsGameResource](https://github.com/yuanyan3060/ArknightsGameResource) 与 [PRTS Wiki](https://prts.wiki/) 提供卡池数据和干员头像资源。

Copyright &copy; 2026-2027 [Bhao](https://dwd.moe/), under MIT License.
