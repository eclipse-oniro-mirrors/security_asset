# Proposal: 任务身份凭证 allowableDuration 支持 -1 无时限

- **ID**: 20261130213735
- **Type**: enhancement
- **Release**: OpenHarmony 7.1
- **Status**: implementing

## 背景

user_auth_framework !2201（9447813a，2026-11-30 合入）为 `verifyAuthToken` 新增
`INFINITE_DURATION`（UINT64_MAX，inner 边界）/ `-1`（JS 约定）语义，表示不对
authToken 做时限校验。此前 IAM 上限即 24h，asset 侧把 (0, 86400000] 当作 IAM 约束
原样限制，`-1` 在 NAPI 与 Rust 校验两处均被拒绝。

## 动机

- SAF DELAYED 任务允许调用方声明"不限时长"的凭证有效期（对齐 IAM 新能力），
  覆盖离线久置后的任务补验场景。
- 24h 上限由 IAM 约束降级为 asset 自身策略，注释与常量语义需修正。

## 方案

- `-1` 为无时限哨兵：NAPI 解析与 Rust `validate_task_id_info` 放行；
  `iam_verify_auth_token` 在 FFI 边界映射为 `u64::MAX`（IAM INFINITE_DURATION）。
- `0` 语义不变（缺省 → 86400000）；`< -1` 与 `> 86400000` 仍拒绝；
  `iam_verify_auth_token` 对 0 同样按默认 24h 兜底（兼容绕过归一化/旧记录）。
- 执行校验链 `verify_task_auth_token` 不再对 DELAYED 先 redeem（redeem 窗口过严），
  直接校验存储 token；DELAYED 一律按 -1 校验（含升级前存 24h 的旧记录）；
  retrieve 链仍保留 redeem 以产出实时 token。
- `generate_task_identity` 对 DELAYED 强制 `allowableDuration = -1`（定时 token 有效期由
  自身 schedule/window 决定，不再受调用方传入值/24h 默认影响）；INSTANT 保持原语义。
- IDL / Rust SDK 结构的文档注释同步更新；常量双侧（napi_common.h 与
  constants.rs）保持 Keep-in-sync。

## 影响面

- 接口签名不变（IDL 仅注释），存储 JSON 中 `allowableDuration` 为 i64 序列化，
  -1 可无损落盘回读，无迁移。
- 安全面：无时限仅放宽 verifyAuthToken 的时长校验；任务创建时的 challenge
  绑定、ATL 校验、HMAC 完整性均不受影响。

## 与既有变更关系

本变更取代 `20260905541319` 中「DELAYED 签发/执行校验前先 RedeemScheduledAuthToken
再 VerifyAuthToken」的实现口径：DELAYED 改为直接校验存储的定时 token 并强制 -1；
`RetrieveAuthTokenByTaskId` 仍保留 redeem 以产出实时 token。

## 验证

- 本仓不能独立编译，需 OH 源码树单目标增量编译（napi_common 与 SAF core_service）。
- 板侧：DELAYED 任务以 -1 创建 → 锁屏执行取回凭证成功；`-2` 仍回
  INVALID_PARAMETER。