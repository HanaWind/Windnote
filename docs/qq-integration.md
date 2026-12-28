# QQ 音乐的音质与下载

Windnote v0.4.4 通过应用内的 QQ 音乐网页版播放歌曲，无需填写 API Key。当前接入方式无法实际切换音质或下载歌曲。下文记录了正在探索的方案及模拟页面上的验证结果。播放与下载需要分别确认权限。

## 第三方客户端调研

| 项目 | 可借鉴的做法 | Windnote v0.4.4 |
| --- | --- | --- |
| [QMOpenApiSDK](https://github.com/luoyangrushi/QMOpenApiSDK) | 提供登录、播放和媒资查询，文档要求先注册开发者信息 | 该仓库提供 iOS Framework 和 CocoaPods 接入方式，未找到对应的 Windows 组件。 |
| [simple-music](https://github.com/Yyyangshenghao/simple-music/blob/master/docs/qq-music-api.md) | 区分上游接口、应用路由与验证状态 | 文档标明其接口并未公开，无法据此确认 Windows 客户端会授予播放或下载权限。 |
| [YAQMC](https://github.com/YAQMC/YAQMC) | 播放器临时调节当前歌曲，设置里选择后续歌曲的音质 | 将当前曲目的音质控件与默认偏好分开，暂时只能保存偏好。 |
| [Personal-Kanade](https://github.com/Hollowden/Personal-Kanade/blob/main/docs/qqmusic-api.md#数据缓存) | 将曲目元数据缓存与实时授权分开 | 复用服务端允许缓存的页面和媒体响应。切歌时重新核实曲目与可用音质，不保存播放授权。 |
| [音乐湖](https://github.com/sunzongzheng/music) | 下载功能仍受来源平台的歌曲限制 | 下载前检查该曲目的独立下载选项，不能从播放音质或账号徽标推断下载权限。 |
| [MuoniumPlayer-Next](https://github.com/ChaosSurvivalProject/MuoniumPlayer-Next/blob/main/docs/qq-music.md) | 该项目使用社区维护的非官方接口，文档说明了接口变动风险 | 未把该服务接入 Windnote，也不转交用户的登录会话。 |
| [Qqmusic_download](https://github.com/cjj-yue/Qqmusic_download) | 区分歌曲版本和可选音质，并说明资源与账号限制 | 选中音质后，再按当前曲目和所选档位核对确认按钮。 |

这些项目展示了客户端交互和权限处理方式。没有找到可直接复用现有扫码登录会话、同时提供单曲选质及下载授权的公开接口。本版独立实现上述交互，未引入第三方音乐服务或复制第三方客户端代码。

## Windows 客户端检查

本次在 Windows 上只读检查了 QQ 音乐 22.76（安装目录版本 `QQMusic2276.20.48.21`）的本机注册信息和 COM 类型库。以下结论仅适用于这次检查的版本。

| 文件 | 可见接口 | 核对结果 |
| --- | --- | --- |
| `QQMusicSvr.exe` | `IQQMusicPlayer.Play`、`IQQMusicControl.DownloadList` | 前者控制现有播放器，后者的参数是列表类型和是否强制更新。没有看到同时指定单曲与音质的参数。 |
| `QQMusicApi.dll` | `GetDldConfig`、`GetDldFolderInfo`、`ConfigureDownload`、`WebPerform` | 能看到下载配置、目录和通用命令入口。类型库未给出按曲目发起授权下载的命令约定和完成状态。 |
| `QQMusicPlayer.dll` | `IQQMusicPlayerHost` | 提供播放器宿主及缓存路径等信息，未见可独立验证当前歌曲授权档位的接口。 |

v0.4.4 还检查了安装包中的插件和导出名称。`QQMusicAddin/QMP_WSAPI.dll` 只导出创建和销毁渲染器两个入口。`TVKDownloadProxy.dll` 提供下载代理工厂，`QQMusicApi.dll` 和 `QQMusicPlayer.dll` 也有网络下载类的导出符号。随附文件中没有说明如何用这些入口指定歌曲、查询允许的音质和获得下载授权。仅凭导出名称无法确认它们可供第三方播放器调用。

v0.4.3 另核对了本机可读配置中的音质、比特率和下载设置名称，未找到能验证单曲权限的配置项。没有从 QQ 音乐导入账号或改写其配置。

这次没有确认可直接接入 Windnote 的桌面单曲下载或选质接口。检查过程中未运行客户端命令、改动安装文件、访问账号凭据或读取播放缓存。后续接入桌面端需要确认传入的曲目标识、允许的档位和操作结果，避免把配置更新误报为下载成功。

## 自建歌单与播放缓存

自建歌单先查询当前账号的目录。如果没有数字标识，或返回结果无法确认完整性，使用同一账号的公开标识分页补全。偏移量按实际收到的行数推进，合并时按歌单 ID 去重。系统目录 201 对应的歌单单独显示在「我喜欢」。如果没有目录标识，才会在云端自建列表中按完整标题识别一个候选项。本地同名歌单保留。

WebView2 对媒体请求使用自己的 HTTP 磁盘缓存，是否复用取决于服务器缓存策略与运行时。占用统计仅包括 Windnote 的 QQ 配置中 `Default/Cache` 下的文件。清理前核对配置目录，通过 [WebView2 的 ClearBrowsingData](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2profile2) 仅清理磁盘缓存。磁盘索引可能保留少量占用。

## 页面适配与验证

- 在线播放器可能在第一个状态回报前就开始播放。Windows 下，Windnote 会暂时静音自己新建的播放视图，等音量控制就绪后再淡入。这个过程不调整系统音量。结尾淡出依赖播放器提供的剩余时长，缺少精确进度或播放突然终止时可能不完整。
- 识别音质文字、128 和 320 kbps、128000 和 320000 bps、FLAC 等明确标记，以及按钮、单选菜单、播放和下载的原生下拉框。支持通过 `aria-controls` 或 `aria-owns` 与按钮关联的弹层。控件有相互矛盾的档位、已锁定或归属其他曲目时跳过。
- 对于使用自定义样式的单选框，读取与输入框唯一关联的可见标签。检查曲目、标签、禁用状态与档位是否一致，下载确认前再次检查选中状态。
- 实际播放音质由播放器回报。仅设置偏好时，界面不会将偏好当成已切换成功的档位。
- 下载只使用当前曲目的可用下载控件。对于需要二次确认的菜单，只有在同一曲目、所选档位已选中、只有一个明确的免费下载操作时才提交。播放地址、试听内容和缓存不作为文件来源。
- `tests/provider.test.mjs` 使用合成页面检查控件判定、曲目切换和禁用状态。在独立 Windows 配置中连续两次播放可缓存的静音样本，测试服务只收到一次音频请求。清理缓存后再播放，服务收到第二次请求。模拟结果不能证明真实账号拥有整曲、高音质或下载权限。
