# Execution Plan: INSTANT 任务使用周期 authToken，Retrieve 按 IAM token 类型兑换实时 token

- **ID**: 20261210181207
- **Related**: `20261130213735`（修订其 retrieve 分流口径）

## 任务清单

| # | 任务 | 文件 | 类型 | 验收 | 状态 |
|---|------|------|------|------|------|
| T1 | CXX 桥 `IamVerifyResult` 增加 `token_type`，`VerifyAuthToken` 回调读取 `ATTR_TOKEN_TYPE` | `services/.../src/wrapper.rs`、`.../src/cxx/src/iam_verify_wrapper.cpp` | Modify | Rust 侧可拿到 IAM token 类型 | Done |
| T2 | 新增 `TOKEN_TYPE_SCHEDULED_AUTH` 常量（与 IAM `AuthTokenType` Keep-in-sync） | `services/.../src/task_identity/constants.rs` | Modify | 常量值 3 与 IAM 一致 | Done |
| T3 | 新增 `probe_auth_token_type`：以 INFINITE_DURATION 调 `VerifyAuthToken` 探测类型，并打印 `authTokenType` | `services/.../src/task_identity/mod.rs` | Modify | 探测不施加 token-age 策略；日志输出类型值 | Done |
| T4 | Retrieve 按 token 类型分流：scheduled → redeem，其他原样返回 | `services/.../src/task_identity/mod.rs` | Modify | INSTANT 周期 token 返回实时 token，普通 token 返回原文 | Done |
| T5 | 同步注释与 UT | `.../task_identity/mod.rs`、`test/.../saf_agent_fence_retrieve_auth_token_test.cpp` | Modify | `RetrieveAuthTokenByTaskId_028` 描述与实现一致 | Done |
| T6 | 登记变更并更新注册表 | `.codespec/registry.md`、`.codespec/changes/20261210181207/` | Modify/New | 条目与工件齐全 | Done |

## 验证

| 项 | 方式 | 说明 |
|----|------|------|
| 编译 | OH 源码树单目标增量编译 | 本仓不可独立编译；CXX 桥结构体字段变化需重编 core_service |
| UT | `saf_agent_fence_retrieve_auth_token_test`（xdevice） | 覆盖 INSTANT 周期 token 检索链路；真实 token 类型探测/兑换依赖设备 IAM |
| 板侧 | 小艺 INSTANT 周期 token 端到端 | generate → retrieve 返回 redeem 后的实时 token；低危返回空 |
| 板侧 | 普通 authToken 任务检索 | 探测为非 scheduled 类型，返回存储 token 原文 |
| 板侧 | InitialWakeUp 共享 token 多次检索 | 10 分钟兑换窗口内多任务/重复 retrieve 均成功；窗口外兑换失败 |

## 不做

- 不修改签发/执行校验的时间窗语义（INSTANT 仍用调用方 `allowableDuration`）。
- 不修改 IDL / NAPI / Inner API 签名与存储格式。
- 不缓存兑换结果、不限制 Retrieve 调用次数：IAM 在单个 10 分钟兑换窗口内允许多次兑换。