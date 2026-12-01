# Execution Plan: 20261130213735

## 工件清单

| # | 文件 | 改动 |
| --- | --- | --- |
| 1 | `frameworks/secure_access_fence/inner_api/ipc/SecureAccessFenceType.idl` | `allowableDuration` 注释补充 -1/0/正值三段语义 |
| 2 | `frameworks/common/napi/inc/napi_common.h` | 新增 `NO_LIMIT_ALLOWABLE_DURATION = -1`；MAX/DEFAULT 注释改为 asset 策略表述 |
| 3 | `frameworks/common/napi/src/napi_common.cpp` | 解析校验以哨兵等值特判放行 -1（其余负值仍拒绝） |
| 4 | `frameworks/secure_access_fence/definition/src/lib.rs` | `allowable_duration` 文档注释更新 |
| 5 | `services/secure_access_fence/core_service/src/task_identity/constants.rs` | 新增 `NO_LIMIT_ALLOWABLE_DURATION` 与 `IAM_INFINITE_DURATION_MS = u64::MAX`；注释更新 |
| 6 | `services/secure_access_fence/core_service/src/task_identity/validator.rs` | 校验放行 -1，文档行同步 |
| 7 | `services/secure_access_fence/core_service/src/task_identity/mod.rs` | `iam_verify_auth_token` 哨兵映射 `IAM_INFINITE_DURATION_MS`；`generate_task_identity` 对 DELAYED 强制 `allowable_duration = -1` |
| 8 | `services/secure_access_fence/core_service/src/task_identity/mod.rs` | `verify_task_auth_token` 取消 DELAYED 先 redeem，直接校验存储 token（redeem 过严），且 DELAYED 一律按 -1（兼容旧记录）；`iam_verify_auth_token` 对 0 按默认 24h 兜底；retrieve 路径仍保留 redeem 产出实时 token |
| 9 | `services/secure_access_fence/core_service/src/cxx/inc/iam_verify_wrapper.h` | `VerifyAuthToken` 参数注释说明：InnerKit 以 `u64::MAX` 表示无时限，Rust 侧把 JS 的 -1 映射过来 |
| 10 | `test/secure_access_fence/agent_fence/src/saf_agent_fence_retrieve_auth_token_test.cpp` | UT `_021` 反转为 -1 通过；新增 `_026` 覆盖 -2 拒绝、`_027` 覆盖 DELAYED 强制 -1 |

## 不改动项与理由

- `inner_api/ipc/src/sub_modules/task_identity.rs`：i32 透传，-1 无需特判。
- `storage_backend.rs`：JSON i64 解析回 i32，-1 无损。
- IDL 生成的 C++ 结构与 Parcel 编解码：仅注释变更，布局不变。

## 验证步骤

1. OH 树单目标增量编译：SAF napi_common 归属目标 + SAF core_service Rust 目标。
2. 板侧（需真机/模拟器 + user_auth 含 !2201）：
   - DELAYED + `allowableDuration = -1` 创建任务 → 锁屏/亮屏执行取回凭证成功；
   - `allowableDuration = -2` → INVALID_PARAMETER（JS 层 2410000x / SAF 错误码体系）；
   - 不带 allowableDuration（0）仍默认 24h。

## 已知缺口

- Rust validator 无既有 UT 框架（core_service 无 `#[cfg(test)]`），本次不新起；
  校验逻辑与 NAPI 层为同一规则镜像，靠 Keep-in-sync 注释约束。