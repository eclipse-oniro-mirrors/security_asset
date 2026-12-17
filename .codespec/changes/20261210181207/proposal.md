# Proposal: INSTANT 任务使用周期 authToken，Retrieve 按 IAM token 类型兑换实时 token

- **ID**: 20261210181207
- **Type**: enhancement
- **Release**: OpenHarmony 7.1
- **Status**: implementing

## 背景

小艺对 INSTANT（单次）任务也改为传入周期（scheduled）authToken。当前
`retrieve_auth_token_by_task_id` 按 `executeType` 分流：DELAYED 走
`RedeemScheduledAuthToken` 兑换成短期实时 token，INSTANT 直接返回存储的原始 token。

`executeType` 并不等于 token 类型：INSTANT 任务也可能存普通 authToken，DELAYED/INSTANT
都可能存周期 token。只按 `executeType` 分流会出现两类问题：

- INSTANT + 周期 token：长周期凭证被原样返回给检索方；
- 若改成统一 redeem：INSTANT + 普通 authToken 会被错误地送进 `RedeemScheduledAuthToken`。

## 动机

- 以 IAM 返回的真实 token 类型作为分流依据，而不是任务执行类型，DFX 语义更准确。
- 后续任务类型/token 类型组合变化（例如更多调用方混用）无需再改 retrieve 分支。
- 周期 token 兑换为短期实时 token；其他类型保持原样返回，兼容既有行为。

## 方案

- CXX 桥 `IamVerifyResult` 增加 `token_type` 字段；`VerifyAuthToken` 回调读取 IAM
  `Attributes::ATTR_TOKEN_TYPE`。
- Rust 新增 `probe_auth_token_type`：以 `IAM_INFINITE_DURATION_MS` 调用
  `VerifyAuthToken` 探测 token 类型，只校验完整性/系统有效期，不施加调用方 token-age
  策略（下游按自身策略校验返回的 token）；日志输出 `authTokenType`（仅类型值，不含
  token 内容）便于 DFX 定位。
- `retrieve_auth_token_by_task_id`：存储 token 非空时先探测类型；
  `TOKEN_TYPE_SCHEDULED_AUTH`（3）走 `redeem_scheduled_auth_token` 返回实时 token，
  其他类型直接返回存储 token；空 token（低危任务）仍返回空。
- 新增 `TOKEN_TYPE_SCHEDULED_AUTH` 常量，与 user_auth_framework
  `interfaces/inner_api/iam_common_defines.h` 的 `AuthTokenType` 保持 Keep-in-sync。
- 签发/执行校验语义不变：INSTANT 仍按调用方传入的 `allowableDuration` 校验
  （0 → 24h 默认），周期 token 场景由小艺传 `-1`（IAM INFINITE_DURATION）；
  DELAYED 仍强制 `-1`，与 `20261130213735` 口径一致。
- 注释、UT 与变更文档同步。

## 影响面

- 接口签名、IDL、存储 JSON 格式均不变，无迁移。
- 兼容性：普通 authToken（含升级前 INSTANT 记录）继续原样返回，不会因强制 redeem
  失败；周期 token 不再原样返回。
- 性能：每次 retrieve 多一次 IAM `VerifyAuthToken`（类型探测）；周期 token 检索为
  “探测 + 兑换”两次 IAM 调用。
- 行为收紧：存储 token 已失效或 IAM 校验失败时 retrieve 返回错误
  （此前 INSTANT 会原样返回）。
- 安全面：检索不再向调用方返回长周期 token；挑战绑定、HMAC、ATL 校验不变。

## 关键依赖（InitialWakeUp / 兑换窗口）

- IAM 定时 token 的兑换窗口为**单个 10 分钟窗口**，窗口内**允许多次兑换**。
  因此 InitialWakeUp 复用一个周期 token 服务多个 INSTANT 任务时，各任务在窗口内
  各自 retrieve 均能成功；对同一任务重复 retrieve 也能成功。
- 由此 SAF 侧**不缓存**兑换结果，也不限制 Retrieve 调用方/调用次数；每次 retrieve
  对周期 token 直接兑换，实时 token 的签发时间各自独立。
- 唯一时间约束来自 IAM：超出兑换窗口后兑换失败（`AUTH_TOKEN_NOT_IN_WINDOW`），
  这是周期 token 的固有语义，与 InitialWakeUp 无关。
- `InitialWakeUp` 仍只是可复用挑战的保留 taskId：不产生任务记录，
  generate/revoke/retrieve 均拒绝该 taskId；本次改动未触碰挑战生成与回退校验。

## 与既有变更关系

- 修订 `20261130213735` 中「retrieve 按 `executeType` 分流」的口径；DELAYED 检索
  行为不变。
- 签发侧强制 `-1`、执行侧直接校验存储 token 的口径沿用 `20261130213735`。

## 验证

- 本仓不能独立编译，需 OH 源码树单目标增量编译（SAF core_service，含 CXX 桥字段）。
- UT：`RetrieveAuthTokenByTaskId_028`（INSTANT + 周期 token 生成/检索链路）；低危任务
  仍返回空 token。
- 板侧：小艺 INSTANT 任务携带周期 token → `generateTaskIdentity` 成功 →
  `RetrieveAuthTokenByTaskId` 返回 redeem 后的实时 token；普通 authToken 任务返回原文。
- 板侧：同一周期 token 关联的多个 INSTANT 任务（InitialWakeUp 场景）在 10 分钟
  窗口内连续 retrieve 多次，均应成功；窗口外 retrieve 预期兑换失败。