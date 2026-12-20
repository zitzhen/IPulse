# IPulse

跨平台（Windows / macOS / Linux）纯 Rust **Cloudflare DDNS** 客户端，支持 **IPv4 & IPv6**、系统网卡事件实时监听、Webhook 通知，以及 **无头 CLI** 与 **Iced 原生桌面端 + 系统托盘**。

Cross-platform (Windows / macOS / Linux) pure-Rust **Cloudflare DDNS** client supporting **IPv4 & IPv6**, native OS network-change watchers, templated Webhooks, a lightweight headless **CLI**, and a native **Iced Desktop GUI + System Tray**.

---

## 核心特性 / Highlights

- **双栈网卡优先 + 公网自动回退 / NIC-First with Public HTTP Fallback**
  - 默认优先从本机网卡直读公网地址：Linux (Netlink)、Windows (`GetAdaptersAddresses`)、macOS (`getifaddrs` + `SIOCGIFAFLAG_IN6`)，精准过滤 IPv6 **RFC 4941 临时隐私地址 (`Temporary`)**、**`Deprecated`** 与 **`Tentative`** 地址。
  - 若网卡仅含私网/NAT 地址（常见于家庭宽带 IPv4），自动回退至双栈隔离、强制禁用代理（`no_proxy`）的公网探测端点（默认 Cloudflare `1.1.1.1/cdn-cgi/trace` 及多源容灾）。
- **事件驱动 + 定时兜底 / Event-Driven Watcher + Polling**
  - 原生监听三端网卡变更（Linux Netlink / Windows `NotifyUnicastIpAddressChange` / macOS `PF_ROUTE`），防抖合并后秒级触发同步；配合可配置定时轮询兜底与指数退避重试。
- **Cloudflare DNS API v4**
  - 最小权限 Scoped API Token（支持系统钥匙串 Keyring / 环境变量 / 内联配置）。
  - 支持多级域名（如 `*.nas.home.example.co.uk`）自动查找并缓存 `zone_id`、`PATCH` 幂等更新、同名多记录安全保护（`managed-by:ipulse`）及独立 API 代理配置。
- **模板化异步 Webhook / Templated Async Webhooks**
  - CLI 与 GUI 通用，支持 `ip_changed` / `sync_failed` 事件过滤、错误冷却防刷屏，内置通用 JSON / 飞书 / 钉钉 / Discord / Slack / Telegram / Bark 预设模板。
- **双视觉主题桌面端 + 三端托盘 / Dual-Theme Iced GUI + System Tray**
  - **浅色模式**：Dieter Rams 精密仪器风（`#F4F2EC` + `#D9541E` 琥珀功能色）
  - **深色模式**：Brutalist Terminal 极客运维终端（`#0B0D0F` + 等宽数据区 + 实时事件流）
  - 基于 `iced::daemon`，关闭窗口零 GPU 渲染退驻托盘；Linux 使用纯 Rust D-Bus `ksni`（零 GTK 依赖），Windows/macOS 使用 `tray-icon` + `muda`；内置中/英双语即时热切换。

---

## Workspace 结构 / Architecture

```text
IPulse/
├── crates/
│   ├── ipulse-core/   # 核心引擎：TOML 配置、三端网卡读取与监听、Cloudflare API、Webhook、JSONL 历史
│   ├── ipulse-cli/    # 轻量无头命令行工具（ipulse）
│   └── ipulse-gui/    # Iced daemon 桌面应用 + 三端系统托盘（ipulse-gui）
├── contrib/           # systemd / launchd 后台服务模板
└── design/            # UI 视觉方向对比画板（Light=A / Dark=C）
```

---

## 快速开始 / Quick Start

### 构建 / Build

```bash
# 仅构建轻量 CLI（服务器部署，无图形库依赖）
cargo build --release -p ipulse-cli

# 构建完整 Workspace（含桌面 GUI 与系统托盘）
cargo build --release --workspace
```

### CLI 使用 / CLI Usage

```bash
# 1. 生成默认配置模板（自动写入系统标准配置目录）
ipulse init

# 2. 查看本机网卡与 IPv4/IPv6 标志位（临时/废弃/公网）
ipulse interfaces

# 3. 诊断双栈 IP 探测、Cloudflare Token 与可用 Zones（可选测试 Webhook）
export CF_API_TOKEN="your_cloudflare_scoped_token"
ipulse check --test-webhook

# 4. 单次检测并同步（适合 cron / systemd timer）
ipulse once

# 5. 前台常驻运行（网卡变动监听 + 定时轮询）
ipulse run
```

### 桌面端 / Desktop GUI

```bash
cargo run --release -p ipulse-gui
```

- 配置文件与 CLI 共享同一路径：
  - Linux: `~/.config/ipulse/config.toml`
  - macOS: `~/Library/Application Support/studio.zit.ipulse/config.toml`
  - Windows: `%APPDATA%\zit\ipulse\config\config.toml`

---

## Webhook 模板变量 / Webhook Placeholders

在 `[[webhooks]]` 的 `body_template`、`url` 或 `headers` 中可使用以下占位符：

`{{event}}` · `{{hostname}}` · `{{domain}}` · `{{record_type}}` · `{{old_ip}}` · `{{new_ip}}` · `{{error}}` · `{{timestamp}}`

不填写 `body_template` 时默认发送完整 JSON payload。

---

## 后台服务模板 / Daemon Templates

- **Linux (`systemd`)**: 参考 [contrib/systemd/ipulse.service](contrib/systemd/ipulse.service)
- **macOS (`launchd`)**: 参考 [contrib/launchd/com.ipulse.ddns.plist](contrib/launchd/com.ipulse.ddns.plist)

---

## License

[MIT](LICENSE)
