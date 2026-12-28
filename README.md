<p align="center">
  <img src="src-tauri/icons/windnote.svg" width="140" height="140" alt="Windnote 标志">
</p>

<h1 align="center">Windnote · 桌面音乐播放器</h1>

<p align="center">
  <img alt="版本 0.4.4" src="https://img.shields.io/badge/version-v0.4.4-5365b7">
  <a href="LICENSE"><img alt="MIT 许可证" src="https://img.shields.io/badge/license-MIT-438c35"></a>
  <img alt="Windows 桌面端" src="https://img.shields.io/badge/platform-Windows-24669c">
</p>

---

Windnote 把本地音乐和 QQ 音乐放在同一个窗口里。你可以把硬盘上的专辑和云端收藏排进同一支播放队列，点开封面看歌词，也可以收起窗口，从托盘切歌。

<p align="center">
  <img src="docs/images/discover.png" width="900" alt="Windnote v0.4.4 音乐馆，左侧是歌单，底部是播放栏">
</p>

*以下截图来自 v0.4.4，曲目和歌单均为演示数据。*

**使用 Windows 便携版**　解压后运行 `Windnote.exe`。应用依赖 [WebView2 运行时](https://developer.microsoft.com/microsoft-edge/webview2/)。本地听歌无需登录，连接 QQ 音乐无需填写 API Key。

## 已知局限与反馈

> [!IMPORTANT]
> **QQ 音乐暂时无法切换音质或下载歌曲。** Windnote 目前接入 QQ 音乐网页版，现有接口无法完成这两项操作。设置中的「默认音质」只记录偏好，会员标识也不代表这些功能可用。我们正在研究其他接入方案，进展见[音质与下载调查](docs/qq-integration.md)。

**部分界面的玻璃材质仍有显示问题。** 在普通与玻璃材质之间切换，或最大化、还原窗口时，背景可能短暂变暗或失去模糊效果。我们正在排查触发条件和解决办法。遇到问题时，可以暂时在「设置 → 外观与语言 → 窗口材质」中选择「普通」。

欢迎[提交 Issue](https://github.com/HanaWind/Windnote/issues/new) 或向 `dev` 分支[提交 Pull Request](https://github.com/HanaWind/Windnote/pulls)。反馈显示问题时，请附上 Windows 版本、显示缩放比例、所用主题和复现步骤。截图或录屏请遮住二维码和个人资料。

## 从第一首歌开始

1. **导入本地音乐**　进入「本地音乐」，点击右上方带加号的文件夹图标，也可以把文件夹拖进窗口。Windnote 会递归扫描子目录。想过滤提示音，可以先将最低时长设为 60 秒，恰好一分钟的歌曲仍会保留。
2. **同步收藏**　点击左下角「登录 QQ 音乐」，使用手机 QQ 扫码确认。喜欢的歌曲出现在「我喜欢」，在「我的歌单」下切换「自建」和「收藏」查看各自的列表。将指针移到左下角头像上可查看会员状态与曲库数量，移出卡片即可收起。可在个人卡片或设置页重新同步歌单。
3. **找歌**　将鼠标移到放大镜上，或按 `Ctrl + K` 搜索歌曲、歌手、专辑或歌单。「我的歌单」旁的链接按钮可打开 QQ 音乐歌单链接或数字 ID。
4. **排队播放**　单击曲目或「播放全部」。右键点击歌曲，或选择行尾的「…」，可以让它下一首播放、追加到队尾或加入本地歌单。空队列时播放与切歌按钮会禁用。
5. **收起窗口**　点击右上角关闭按钮后音乐继续播放。再次启动应用或左键单击托盘图标可恢复已有窗口，右键打开播放控制。选择托盘菜单底部的「退出 Windnote」退出。下次启动会恢复上次曲目和进度，等待你按下播放。

<p align="center">
  <img src="docs/images/playing.png" width="900" alt="Cold Front 深色主题，唱片封面、逐行歌词与悬停进度条">
</p>

## 曲库与播放

| 功能 | 本地音乐 | QQ 音乐 |
| --- | --- | --- |
| 音源 | MP3、FLAC、WAV、Ogg Vorbis 和可解码的 M4A / MP4 | 在应用内使用 QQ 音乐播放器 |
| 歌词 | 同目录、同名、UTF-8 编码的 `.lrc` | 读取当前播放器提供的歌词与高亮位置 |
| 音质 | 使用原文件音质 | 由 QQ 音乐网页版决定，暂不支持手动切换 |
| 收藏 | 修改本机曲库 | 云端只读，手动添加的收藏和歌单保存在本机 |
| 文件管理 | 移出曲库会保留原文件 | 暂不支持下载歌曲 |

**播放控制**　点击播放栏左侧的心形图标收藏歌曲，点击下一首右侧的图标切换播放模式。随机模式下，上一首按实际播放历史回退，下一首重新随机。开始、暂停、继续和结束播放时会短暂淡入或淡出。曲名和歌手名超过可用宽度时会分别往返滚动，在两端各停顿 1.5 秒。

**音频信息**　右键单击本地歌曲，选择「音频信息」查看文件名、标签曲名、歌手、专辑、时长、比特率、采样率和位深度。缺少的字段显示为「—」。选择「打开文件位置」可在 Windows 资源管理器中选中原文件。

**搜索与同步**　搜索优先直接请求分页结果。搜索结果接近末尾时自动加载下一页。在歌单末尾继续向下滚动可追加曲目，曲目数和总时长也会随之更新。若完整搜索不可用，已登录的账号会尝试通过应用内 QQ 音乐页面继续查询。无法获取完整结果时可能只显示搜索建议。

**缓存**　在「设置 → 存储」查看和清除 QQ 音乐磁盘缓存。缓存包含允许复用的页面和音频片段，不生成独立音乐文件。请在停止在线播放、同步或登录后再清理。

**在线权限**　Windnote 是独立的第三方客户端。绿钻和超级会员标识来自登录账号，整曲播放权限由 QQ 音乐按曲目决定。

**本地排序与筛选**　点击排序图标可按曲名字母顺序或添加时间正序、倒序排列。中文按拼音排列，数字按数值排列。下次启动会沿用你的选择。重复扫描会更新索引，保留首次添加的顺序。在「设置 → 播放 → 最短时长」选择不过滤、30 秒或 60 秒。此项仅影响接下来的扫描。升级时，旧的自定义值会向下匹配最近的可选档位。

**歌词**　纯音乐或没有匹配歌词时，播放页只显示「暂无歌词」。

## 外观与快捷操作

点击左上角的标志或 Windnote 标题可收窄侧栏，再次点击标志可展开。收窄后可滚动查看当前分组的歌单封面。

点击左下角头像旁的齿轮打开设置。Soft Space、Under Glow、North Glow 和 Cold Front 都支持浅色、深色和跟随系统。普通与玻璃材质可单独切换，在支持 Windows 合成效果的设备上，玻璃模式的模糊滑块实时调节主窗口与迷你窗口的高斯模糊强度。界面支持简体中文和 English。

点击底部封面展开全窗口播放页，可直接在此页唤出播放队列。悬停在扬声器图标上可向左展开音量条，滚动鼠标滚轮调节音量。当前曲目滚出列表时，右下角会出现定位按钮。圆角方形封面保持静止，旋转唱片只在播放时转动。收起再打开播放页会保留同一首歌的旋转角度，切歌或完全退出应用后重置。开启系统的减少动态效果选项或关闭应用动效后，唱片也会静止。

<p align="center">
  <img src="docs/images/appearance.png" width="900" alt="Under Glow 主题的外观、语言与玻璃材质设置">
</p>

### 迷你模式与托盘

点击最小化按钮左边的分栏图标，窗口会缩成置顶的迷你播放条。点击右侧的展开图标或按 `Esc` 即可回到原来的大小。只想在后台听歌时，直接关闭主窗口。右键单击托盘图标可查看当前曲目、切歌、暂停、拖动音量条或退出。点击曲名可回到主窗口。

<p align="center">
  <img src="docs/images/mini.png" width="460" alt="迷你播放条">
  &nbsp;
  <img src="docs/images/tray.png" width="216" alt="托盘播放控制和退出按钮">
</p>

### 快捷键

| 操作 | 快捷键 |
| --- | --- |
| 聚焦搜索 | Ctrl + K |
| 播放或暂停 | 空格，焦点在按钮时执行该按钮 |
| 上一首 / 下一首 | Ctrl + ← / → |
| 静音或恢复 | Ctrl + M |
| 后退 / 前进 | Alt + ← / → |
| 收起面板或退出迷你模式 | Esc |

## 文件与会话

数据目录为 `%LOCALAPPDATA%\io.github.hanawind.windnote`。本机曲库、歌单、侧栏固定链接、设置与播放进度存入 `library.sqlite3`。首次升级会为 M0 曲库增加专辑标识，并导入旧界面固定的歌单链接。

QQ 音乐在 `TencentWeb` 的独立配置中处理授权。Windnote 不读取账号密码、登录 Cookie 或音频地址，也不导入系统浏览器和官方客户端的会话。退出账号会清理应用内 QQ 音乐会话和本次同步数据，保留本地音乐、手动保存的收藏和歌单。

升级完成后，支持多配置的 WebView2 运行时会让本地界面和 QQ 音乐共用浏览器进程，两者的存储仍然隔离。首次升级会先使用原界面转存固定链接，重启后生效。同步时先显示首批可用收藏，同时读取歌单，完成后关闭个人页。在线歌曲暂停一分钟后会释放播放器，继续播放时重新连接并定位。

曲库查询会合并重复请求，成功的结果最多缓存 16 页、45 秒。缓存到期后主动释放。只有打开「我喜欢」或播放队列时，才会组装对应的完整曲目列表。封面共用一个按需加载的缓存，图片数据预算为 3.5 MiB，最多同时解码两张封面，超出后先释放最近最少使用的图片。隐藏的播放页跳过装饰图和字体。

在线曲目开始缓冲、前台 30 秒没有操作、切换到其他窗口 6 秒后或收起到托盘时，Windnote 会请求 WebView2 降低界面内存占用。重新聚焦或开始操作时恢复正常模式。前台空闲时音频和进度更新继续运行。实际内存回收量取决于运行时和系统状态。

进度条、封面旋转、呼吸光晕等持续动效共用约 30 帧每秒的刷新节奏。窗口隐藏时停止刷新这些动效，滚动与页面切换仍跟随屏幕刷新。窗口最小化、还原和最大化跟随 Windows 系统动画。玻璃模式在窗口尺寸改变时复用原有的模糊效果，切回普通模式时等扩散动画结束再释放。

排查连接问题时，可在启动参数中加 `--connection-check`，从标准错误查看页面是否就绪、登录状态、是否找到列表以及播放器是否提供音质选项等布尔标记。默认关闭。此检查不会输出昵称、搜索词、歌曲、链接或凭据。

## 从源码启动

建议使用 Windows x64、Node.js 24、Rust MSVC 稳定版、WebView2 和 [Tauri 开发环境](https://v2.tauri.app/start/prerequisites/)。首次构建需要下载依赖。

```powershell
npm ci
npm run desktop
```

`npm run dev` 仅启动前端。文件选择、播放、联网和数据库等功能需要桌面进程。正式构建输出 `src-tauri/target/release/windnote.exe`。

```powershell
npm test
npm run release
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --locked
```

<details>
<summary>查看 Windnote 和 QQ 音乐的进程内存</summary>

运行正式版并等待同步结束，在项目根目录执行 `./scripts/Measure-Windnote.ps1 -Samples 3 -IntervalSeconds 10`。默认只统计 Windnote 和它启动的 WebView2 子进程。对比时先打开两个播放器，让两边保持相同的登录、播放和窗口状态，再执行下面的命令。

```powershell
./scripts/Measure-Windnote.ps1 -CompareQQMusic -Samples 3 -IntervalSeconds 10
```

脚本按进程树汇总 `Windnote.exe` 和 `QQMusic.exe` 的各实例与子进程，不会启动或控制播放器。独立运行的服务不计入。`PrivateWorkingSetMiB` 表示当前驻留在物理内存中的专用页面，`PrivateCommitMiB` 表示私有提交量。系统回收页面时两者会有差异。

</details>

## 许可证与字体

Windnote 源码采用 [MIT 许可证](LICENSE)。第三方字体适用各自的许可。

- 英文使用 [Onest](https://github.com/simpals/onest)，随应用分发拉丁字符可变字体。见 [Onest 的 SIL Open Font License 1.1](src/assets/fonts/onest-OFL.txt)。
- 中文使用 [Noto Sans SC](https://github.com/google/fonts/tree/main/ofl/notosanssc)，内置常用汉字和界面字形子集，其余字符由系统字体补齐。见 [Noto Sans SC 的 SIL Open Font License 1.1](src/assets/fonts/noto-sans-sc-OFL.txt)。
