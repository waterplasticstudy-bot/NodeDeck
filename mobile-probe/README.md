# NodeDeck 手机探针

本地开发版。手机直接访问只读查看端。各台常在线主机主动把摘要发到独立上报端，两个 Worker 共用 D1。电脑和伴随 Bot（Companion Bot）都不参与转发。当前没有创建云资源、开放网站、安装定时器或改动 Bot。

## 先看离线预览

在仓库根目录使用 Node 24 和 Python 3.13。预览由 3,600 条合成上报生成，包含日常运行、下载高峰和备入口（Entry B）停报 6 分钟三种场景。双击生成的 HTML 即可切换，页面禁用网络连接，不需要账号。所有时间和读数都是演示值。

```powershell
npm --prefix mobile-probe run preview
# 输出到 target/mobile-probe/preview.html
```

## 手机能判断什么

| 卡片 | 自动读取 | 有效范围 |
| --- | --- | --- |
| Entry A · 日常上网 | 三网握手成功率、P95、失败率、主机资源、重传、收发和服务 | 仅统计同条件定时 TCPing。无有效样本显示空值。没有任何成员明细。 |
| Entry B · 下载与观影 | 与 Entry A 使用相同卡片，可对照收发速率、峰值、资源和三网变化 | 高吞吐本身不告警。播放器是否卡顿需要终端证据。 |
| Companion Bot · 伴随 Bot | Entry B 本机服务是否运行、自动重启累计与窗口起点的差值 | 只有新鲜的服务停止证据才显示已停止。未接入轮询心跳时显示“轮询未核验”。Entry B 停报后状态未知。 |
| Shared Exit · 共用出口 | 低频读取本机资源和服务 | TCP/UDP 监听、来源策略、DoT、DoH、自动切换和完整路径需要各自测量。未接入的项显示未核验或全程未测。 |

### 读卡片

- 顶部彩色标签显示最近 15 分钟的 TCP 握手成功率。V4、V6 仅表示有新鲜握手尝试的采样地址族。没有上报线路等级、资费、续费日和套餐余额，页面不推算这些指标。
- 蓝、紫、橙、粉四色的 20 格资源条依次表示 CPU、内存、磁盘使用率和 TCP 重传率。箭头向上为发送，向下为接收。速率按大小显示 Kbps、Mbps 或 Gbps。窗口峰值只取图中可见的主机样本。服务在运行和全程请求成功需要各自的证据。
- 上报记录以颜色标记各时间段的遥测状态。Shared Exit 每两分钟上报一次，在分钟视图中会有间隔。下方三网左列为 P95 延迟，右列为握手失败率，分母只算已测次数。灰格表示无样本，横线表示读数不可用。点击「采样明细与趋势」查看计划、已测、成功、缺测、抖动、曲线及测量和接收时间。
- 默认显示 15 分钟，可切换 1 小时和 24 小时。切换影响历史色块、曲线、峰值与重启差值，三网当前读数始终使用滚动 15 分钟。前两个窗口按分钟取最后一条，24 小时按 UTC 15 分钟分桶取最后一条。色块从左到右按真实采样时间排列，15 分钟显示 15 格，较长窗口合并为 20 格。每格保留返回样本中较差的状态或较高的数值。已过期的当前读数隐藏，仍在窗口内的历史保留。

前台每分钟更新，后台暂停，恢复前台立即读取。刷新不发起任何测速。登录令牌只在当前标签页的会话存储中保留，退出后清除。网络失败时隐藏旧状态，恢复网络后可点刷新。

## 数据流和权限

1. `agent/collect_v3.py` 每次只读 v3 目录中每个所需 JSONL 文件的末尾 128 KiB，跳过不完整行。入口读取主机和探测历史，出口只读取主机历史。服务只查固定 systemd 单元的加载、运行、子状态和重启次数。只在备入口（`entry_b`）查询伴随 Bot（`companion-bot.service`）。无权限时保留缺测，不查日志、消息、聊天数据库、Bot 配置，不发起外部 Bot API 请求。
2. v3 主机采样按实际间隔和字节增量计算 Mbps，TCP 发送段不足 50 时隐藏重传率。三网按本机、运营商、TCPing 回程、地址族、目标版本、会话和实际周期筛选。计划数按最新周期向窗口投影，版本或周期改变则截断。已测只计握手尝试，预算、权限和本地错误计缺测。P95 用成功样本的最近秩，抖动只配对连续成功轮次。原始版本、接口、会话标识和目标均不离开主机。
3. `agent/report_snapshot.py --source entry_b --collect --dry-run` 可在具备权限的 Linux 主机只做本地投影。也可用 `--input` 指定已脱敏 JSON 文件或从标准输入读取。移除 `--dry-run` 才会请求 HTTPS，拒绝重定向，不使用代理环境变量。定时短任务单次运行，不开监听。全程实测、DNS 和 Bot 心跳只预留外部证据字段，默认采集器不生成这些结论。
4. 上报端 `src/ingest.js` 只接收 `POST /api/v1/report/{entry_a|entry_b|exit}`，逐来源 Bearer 鉴权。查看端 `src/worker.js` 只提供静态页面和带 `X-Probe-Viewer` 的 `GET /api/v1/snapshot`。可带 `?window=15m`、`1h`、`24h`。管理权限留在服务外，两端都没有操作机器的接口。
5. 按 `src/contract.js` 的白名单验证入库和读回。只接受 32 KiB 以内的 JSON。时间用 UTC 的 `Z` 形式。来源由路由决定，Bot 仅限备入口（`entry_b`），出口摘要仅限共用出口（`exit`）。时钟超前上限 5 分钟，补传上限 7 天。最新记录只接受更晚的观测时间，重复或乱序不改接收时间。以观测与接收两者较早时间算过期，超过 5 分钟显示过期。分项使用 `measuredAt` 或三网自己的时间，服务检查不会刷新旧主机读数。
6. 默认保留 7 天。读取时过滤过期记录，收到下一次有效上报时清理历史和最新表，全部来源停报期间不保证物理删除。应用不保存请求来源地址，也不记录请求正文和凭据。托管平台仍可看到连接来源。样例 `tests/cache.json` 同时由 Rust、Python 和 Worker 测试验证，固定日期仅用于测试。

桌面端 `snapshot_from_cache`、`snapshot_from_node` 和 `snapshot_to_worker_payload` 只作可选投影，不触发联网。桌面缓存已是字节每秒，直接换算 Mbps。缓存摘要不能给出 P95 时保持空值，不能拿平均值代替。电脑关机后由 VPS 自己读取 v3 记录。

## 上线前核对

以下是离线模板的接入条件，本次开发没有执行部署。

- 确认手机蜂窝直连、三台主机直连上报端和云端额度。入口每 60 秒、出口每 120 秒，每天约 3,600 次上报，手机读取和数据库索引、清理另计。正式入口需独立于被监测线路。
- 两份 Wrangler 配置绑定同一 D1，数据库 ID 保留占位符。正式启用前应用 `migrations/0001_init.sql`，保持 `workers_dev` 和 `preview_urls` 关闭，核查 [预览网址设置](https://developers.cloudflare.com/workers/versions-and-deployments/version-urls/)。查看端以 [Worker 优先的静态资源绑定](https://developers.cloudflare.com/workers/static-assets/binding/) 统一返回 CSP、禁缓存和防嵌入响应头。
- 查看端由 Cloudflare Access 仅放行本人，另配独立 `VIEWER_TOKEN`。上报端使用 [Access 服务凭据](https://developers.cloudflare.com/cloudflare-one/access-controls/service-credentials/service-tokens/) 和三个互不相同的应用令牌。每台机器只持有自己的 `ENTRY_A_INGEST_TOKEN`、`ENTRY_B_INGEST_TOKEN` 或 `EXIT_INGEST_TOKEN`。使用密码生成器产生足够长的随机值，禁止复用和写入仓库。应用令牌为 16 至 512 个可见 ASCII 字符，不含空白。查看端与上报端分开配置，部署者须跨两端核对互不复用。
- `systemd/` 是未启用的模板。短任务使用无特权账号 `nodedeck-probe`。两个 Python 文件放在模板指定的只读程序目录。每台主机只配置自身实例的受限环境文件，含 `PROBE_ENDPOINT`、本机上报令牌、`CF_ACCESS_CLIENT_ID` 与 `CF_ACCESS_CLIENT_SECRET`。出口实例还需加载 `nodedeck-mobile@exit.timer.d/interval.conf`，核查有效周期为 120 秒。
- v3 目录通常为 0700，历史文件轮转后可能为 0600。上线前必须以实际服务账号验证只读访问和轮转后的读取能力。若受限，应由现有受信采集任务输出独立的脱敏摘要并改用 `--input`，或先审核精确到必要文件的只读授权。不要放宽整个目录权限或让网络上报器以 root 运行。先用目标系统的 `systemd-analyze verify` 核对模板，再验收仅本机试读。Windows 离线测试未验证目标机权限和定时器行为。
- 每项变更先备份，按单个来源试运行。停用时停止对应定时器、撤销其凭据和专用权限，恢复原有部署文件。桌面总览和 Bot 无需配合改动。

## 验收

```powershell
npm --prefix mobile-probe test
py -3 -B -m unittest discover -v -s mobile-probe/agent
cargo test --offline --lib -p nodedeck-domain -p nodedeck-core mobile_probe
# 如已安装 Playwright 与 Chromium，可运行：
node mobile-probe/tests/browser.mjs
```

本地测试使用 Node 内置 SQLite 执行实际迁移和 Worker SQL，浏览器使用独立临时上下文，所有请求在内存中接管。验证权限、超限、乱序、坏记录、陈旧分项、正常与失败判断、断报和恢复。另检查资源条、时间分格、缺测与失败、峰值、分项过期、键盘展开和 320 至 1024 像素宽度下的亮暗主题。浏览器测试需已有 Playwright 和 Chrome。

真实验收需部署后让电脑关机至少 30 分钟，手机使用蜂窝直连，检查这一段的历史和采样时间确实推进。独立暂停一个测试来源 6 分钟，确认其余来源更新、Bot 转为未知、重放旧样本仍过期、新样本恢复。不要停止实际业务。完整路径的独立观测点和额外 Bot 心跳另行确认。
