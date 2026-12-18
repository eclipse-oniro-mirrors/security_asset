# 执行计划：Asset 老 appId 数据升级

> 关联：`proposal.md` / `spec.md` / `design.md`；完整文件清单见 `docs/old_appid_data_upgrade_sdd.md` §14

## 阶段计划与状态（2026-12-03）

| 阶段 | 内容 | 状态 | 出口准则 |
|------|------|------|----------|
| P1 | C++ os_dependency：system_event_wrapper（订阅/分发/HandlePackageChanged）+ bms_wrapper（IsSameAppId/IsDataOwnerInOldAppIds/GetBundleAppId） | ✅ 已完成 | 代码评审通过；GN 依赖零变更（既有 external_deps 覆盖） |
| P2 | asset_common：old_app_id.rs FFI 绑定 + lib.rs 登记 | ✅ 已完成 | OH 树 cargo 编译通过（本机 Windows 因 ipc unix-only 无法验证） |
| P3 | plugin_interface `PARAM_NAME_APP_NEW_AAD` + `operations/old_appid_upgrade.rs` 升级核心 + operations.rs 登记 | ✅ 已完成 | 单测待补（见遗留） |
| P4 | 目标一接入：sa_profile/8100.json + start_event.rs + listener.rs | ✅ 已完成 | 真机换签名验证（AC-1）待执行 |
| P5 | 目标二接入：五接口（query/pre_query/remove/update/add）提取 execute + NotFound 升级重试 | ✅ 已完成（post_query 按决策不接入） | AC-2~AC-5 用例待执行 |
| P6 | 测试补齐 + .codespec 登记与评审 | 🔶 本工件即登记；测试/评审待执行 | 全量回归通过 |
| P7 | batch 接入：operation_batch_add/remove/update 三接口 build 后、业务 db 操作前无条件升级（R-12/ADR-16，无报错判断无重试） | ✅ 已完成（代码落地，待门禁编译与 AC-6 用例验证） | AC-6 用例通过；回归未换签名/GroupId 批次行为不变 |

## 涉及文件（已实施）

| 文件 | 类型 |
|------|------|
| `services/asset/os_dependency/inc/system_event_wrapper.h` | 修改 |
| `services/asset/os_dependency/src/system_event_wrapper.cpp` | 修改 |
| `services/asset/os_dependency/inc/bms_wrapper.h` | 修改 |
| `services/asset/os_dependency/src/bms_wrapper.cpp` | 修改 |
| `services/asset/common/src/old_app_id.rs` | 新增 |
| `services/asset/common/src/lib.rs` | 修改 |
| `interfaces/inner_kits/plugin_interface/asset/src/plugin_interface.rs` | 修改 |
| `services/asset/core_service/src/operations/old_appid_upgrade.rs` | 新增 |
| `services/asset/core_service/src/operations.rs` | 修改 |
| `services/asset/core_service/src/common_event/start_event.rs` | 修改 |
| `services/asset/core_service/src/common_event/listener.rs` | 修改 |
| `services/asset/core_service/src/operations/operation_query.rs` | 修改 |
| `services/asset/core_service/src/operations/operation_pre_query.rs` | 修改 |
| `services/asset/core_service/src/operations/operation_remove.rs` | 修改 |
| `services/asset/core_service/src/operations/operation_update.rs` | 修改 |
| `services/asset/core_service/src/operations/operation_add.rs` | 修改 |
| `sa_profile/8100.json` | 修改 |

## 涉及文件（P7 已实施，待门禁编译）

| 文件 | 类型 |
|------|------|
| `services/asset/core_service/src/operations/operation_batch_add.rs` | 修改 |
| `services/asset/core_service/src/operations/operation_batch_remove.rs` | 修改 |
| `services/asset/core_service/src/operations/operation_batch_update.rs` | 修改 |

## 遗留事项

1. **门禁编译**：本仓不能独立编译，需 OH 源码树跑多形态编译（重点：C++ `GetBundleInfoV9`/`ERR_OK`/`oldAppIds` 符号、Rust FFI 链接、P7 batch 三文件的 `old_appid_upgrade` 引用）；
2. **单测补充**：`old_appid_upgrade.rs` 的 `#[cfg(test)]`（bundle_name_from_owner_info 解析、门槛排除）；
3. **真机验证**：按 docs SDD §13 与 test-plan 3.12 换签名场景验证 AC-1~AC-6（batch 用例 TC-BA/BR/BU/BC），日志 tag `[OLD_APPID_UPGRADE]`；
4. **提交整理**：工作区另存在约 18 个文件的 rustfmt 格式化差异（counter.rs 等，非本变更引入），提交时须与功能改动分离；
5. **跟进项**：OQ-1 plugin key 统一后同步常量值；OQ-6 on_user_unlocked CE 补偿（backlog）。
