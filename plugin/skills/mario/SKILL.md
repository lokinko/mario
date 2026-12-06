---
name: mario
description: >-
  管理本地 Mario 个人投资分析工作台的生命周期与 Antigravity 原生模型检测。当用户要求启动或打开 Mario 工作台、查看本地服务运行状态、列出本机可用 Antigravity 模型或停止 Mario 服务时使用。
---

# Mario 本地工作台插件

本技能通过内置 MCP 服务（`app`）管理本地 Mario 工作台进程与本机 PostgreSQL 数据实例，不依赖外部云端部署。

## 可用工具

1. `open_mario`: 启动或复用本地 Mario 服务与 PostgreSQL 实例，默认在系统浏览器打开工作台地址（可传 `openBrowser: false` 仅启动不弹浏览器，或指定 `port`）。返回访问地址、API 地址、数据目录以及本机 Antigravity 模型检测结果。
2. `mario_status`: 检查本地 Mario 服务、PostgreSQL 数据库与本机 `agy` CLI 的运行状态及可用模型数量。
3. `list_antigravity_models`: 调用本机 `agy models` 并返回结构化的可用原生模型列表与默认模型。
4. `stop_mario`: 优雅停止由插件拉起的本地 `mario-server` 进程与 PostgreSQL 实例，并清理运行态记录。

## 运行环境与数据边界

- **持久化目录**：所有本地数据（PostgreSQL 集群、加密主密钥 `master-key`、数据库凭据 `password` 与运行态 `runtime.json`）均保存在 `${PLUGIN_DATA}`（未设置时回退到 `~/.mario-plugin`），目录权限为 `0700`，密钥文件权限为 `0600`。
- **原生模型通道**：通过插件启动 Mario 时，会自动探测本机 `agy` CLI 与默认模型，注入 `MARIO_ANTIGRAVITY_BIN` 和 `MARIO_ANTIGRAVITY_DEFAULT_MODEL`，并清理外部 `OPENAI_API_KEY` 与 `MARIO_AGENT_URL`，使 Mario 无需额外 API Key 即可原生调用 Antigravity 模型（也可在 Mario「设置 → 模型连接」切换其他模型）。
- **账号与授权边界**：本插件仅负责本地服务启停与模型目录查询，绝不绕过 Mario 账号登录认证，也不直接读取或修改用户财务账本与个人研究资料。
