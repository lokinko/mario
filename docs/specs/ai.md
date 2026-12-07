# AI 域 spec

AI 域负责模型连接与执行、每日自动复盘信息流以及公开红利观察的逐股预生成解读。全局职责及代码映射见[架构](../architecture.md)；财务账本与买点观察归[用户域](user.md)，公共行情与法定公告归[市场域](market.md)。

本文记录已讨论采纳的行为；实现与验证范围在文末说明，文档确认本身不代替运行验收。

## 1. 模型连接与执行

管理个人模型配置、站点提供的模型、本机授权和桥接。模型目标与对应凭据一起确定，不能因配置并发变化把凭据发送到另一个地址。个人原生模型支持从所选接口拉取可用模型列表进行选择，并支持手动添加自定义模型名称；拉取目录不落库且绝不回退使用站点密钥。

在 Mario 设置页生成配对码，并复制使用当前 Mario API 基址的启动命令 `npm run chatgpt:bridge -- --api-url "<API 基址>"`。手动启动时也可运行 `npm run chatgpt:bridge -- "<Mario 网页地址>"`，由本机通道在网页路径后添加 `/api`。地址必须显式提供。配对请求遇到重定向时终止并提示核对地址，配对凭据只发往指定服务。

本机官方 ChatGPT 授权遵循 Sign in with ChatGPT 动态客户端协议：非敏感主机标识保存于本机 `chatgpt-host.json`，OAuth 注册与令牌经本机 OS 加密后端（Windows DPAPI、macOS 钥匙串、Linux Secret Service，无明文回退）写入 `accounts.enc`，并支持对旧版明文 `accounts.json` 执行锁内一次性原地加密迁移。用户可在设置页直接点击“跳转 ChatGPT OAuth 登录”或“切换新 ChatGPT 账号”，由已配对本机通道在 `127.0.0.1` 启动临时回环回调并返回经过校验的 `https://auth.openai.com/api/accounts/authorize` 跳转地址，浏览器完成授权后自动在本机完成令牌交换与模型目录刷新。本机通道仅上报非敏感执行模式（`chatgpt`）、待登录状态、模型目录及可选账号展示标签，仅驻留服务端内存通道，不写入账号数据库或备份。

执行器接收冻结任务，不直接读取账号数据库，也不写入用户账本。模型选择与执行能力不改变资料的业务授权。

本机 Antigravity 原生模型通道（`provider: "antigravity"`、固定地址 `antigravity://local`）无需配置 API Key，也不写入账号 `secret.model`。服务端通过本机 `agy` CLI（按 `MARIO_ANTIGRAVITY_BIN`、`PATH` 与 `$HOME/.local/bin/agy` 解析）拉取可用模型目录并在独立空临时目录中以 `--disable-slash-commands --sandbox --mode plan --output-format stream-json` 执行流式/非流式推理，按平台命令行参数上限校验提示词长度并在取消或超时时立即终止子进程；原生通道始终在本地执行（不转发至独立远程 Agent），暂不支持原生网页搜索且不伪造外部核查。仅在账号未保存 `model.source` 且站点未启用 `OPENAI_API_KEY` 时，可选环境变量 `MARIO_ANTIGRAVITY_DEFAULT_MODEL` 作为默认 Antigravity 模型生效；显式保存的模型选择与站点模型优先级不变。

实现依据：[模型配置用例](../../server/src/application/model_settings.rs)、[Antigravity 提供器](../../server/src/ai/antigravity.rs)、[执行端口](../../server/src/ports/analysis.rs)、[模型管理端口](../../server/src/ports/model.rs)、[供应商适配](../../server/src/ai/native_provider.rs)、[本机授权与加密存储](../../server/src/chatgpt_auth.rs)、[Agent](../../server/src/agent.rs)。

## 2. 每日自动复盘信息流

每日复盘作为独立一级模块运行，默认开启并在账号本地时区每日 `07:30` 自动复盘前一日（可修改开关、触发时间、跟踪范围「当前持仓 + 个人自选 / 仅当前持仓」与联网检索开关，并支持手动立即触发）。

- 后台任务按账号时区检查到期状态，每个复盘日自动执行一次；执行前先通过市场域刷新涉及 A 股的巨潮资讯官方公告缓存。
- 用例通过只读账号端口 `DailyReviewAccount`（见[账号能力端口](../../server/src/ports/ai_account.rs)）冻结昨日组合与单标的变动及买点观察信号（不读取逐笔成交明细，不写入用户账本），并结合市场只读端口的官方公告与分红计划生成确定性事实与法定公告动态。
- 若账号或站点存在可用模型，在通过公共[账号端口](../../server/src/ports/account.rs)释放账号锁的状态下调用 `AnalysisExecutor::daily_review`（可选先执行仅含公开标的代码/名称的联网检索，不携带个人持仓金额或财务档案）生成多条微博式信息流复盘动态；AI 输出经严格 JSON 校验（无效时最多一次格式修复）并强制隔离在非官方公告分类下。若模型未配置、不可用或调用失败，本次运行诚实标为 `degraded` 并说明原因，完整保留昨日持仓事实与官方公告动态。
- 信息流支持按动态类型、复盘日期、标的与未读状态筛选，以及单条/全部标为已读；AI 设置通过[所属设置键](../../server/src/db/settings/ai.rs)管理，模型密钥固定存于账号加密 `model` 槽位。运行记录、动态条目与复盘偏好纳入原生个人备份（当前备份格式 `schemaVersion = 35`、数据库 schema `v24`，升级时移除已退役的问答、研究资料、方法论与长期记忆表及配置键），导入时保留接收账号的模型连接与密钥。

实现依据：[每日复盘契约](../../server/src/models/daily_review.rs)、[每日复盘生成](../../server/src/ai/daily_review.rs)、[每日复盘用例](../../server/src/application/daily_review.rs)、[每日复盘仓储](../../server/src/db/daily_review.rs)、[每日复盘 HTTP](../../server/src/http/daily_review.rs)、[每日复盘页面](../../client/src/features/dailyReview/DailyReviewPage.tsx)。

## 3. 公开红利观察逐股解读

公开红利观察为内置样本提供逐股预生成解读，网页和分享长图共用三段内容：

1. **未来预期**：定性分析市场环境和行业变化对公司的影响，不罗列数字。
2. **影响股息的关键数据**：说明要跟踪哪些经营与财务指标、为什么要看，以及指标变化如何影响派息能力。
3. **分红与近一年股价**：解读归档中的现金分红和近一年前复权股价表现，集中呈现三项摘要指标。数据口径见[市场域 spec](market.md#4-分红与公司行动)。

实现见[公开红利观察](../../client/src/features/watch/dividend-preview/DividendPreview.tsx)与[逐股样本解读](../../client/src/features/watch/dividend-preview/briefs.ts)。

## 4. 验证范围与实现边界

- 回归覆盖：个人/站点模型配置与凭据绑定、动态模型目录拉取、本机 ChatGPT OAuth 桥接配对与取消传播、独立 Agent `POST /daily-review` 隔离执行、每日复盘确定性卡片与官方公告合并、模型未配置/故障降级、非法 JSON 自动修复与防伪装官方公告、同日重跑保留已读状态、数据库 `v23 → v24` 迁移清理及 `schemaVersion = 35` 备份还原。
- 真实模型回复质量、外部联网搜索结果与真实 ChatGPT OAuth 授权仍需单独验收；工程回归通过不代表真实模型内容质量已经验收。
