# 架构设计：Asset 老 appId 数据升级

> 关联需求：`.codespec/changes/20261203184231/proposal.md` / `spec.md`；完整设计（含代码事实基线、时序图、边界表）见 `docs/old_appid_data_upgrade_sdd.md` §6~§12

## 设计元数据

| 字段 | 内容 |
|------|------|
| Design ID | DESIGN-20261203184231 |
| 目标 Feature | Asset 老 appId 数据升级（PACKAGE_CHANGED 主动升级 + not_found 兜底升级） |
| 复杂度 | 复杂 |
| Owner | TBD（待登记） |
| 状态 | Implemented（待门禁编译与真机验证） |

## 总体架构

两条触发链路共用同一升级核心与同一 BMS 匹配接口：

1. **目标一（事件链路，双路径汇聚）**：CES 发布 PACKAGE_CHANGED → ① SA 常驻：C++ `SystemEventHandler::OnReceiveEvent` → `HandlePackageChanged` → FFI 回调 `listener.rs::on_package_changed_ffi`；② SA 被拉起：`sa_profile/8100.json` 注册 → `start_event.rs::handle_package_changed`。两路均调用 `old_appid_upgrade::upgrade_db_data_on_package_changed(user_id, bundle_name, new_app_id, app_index)`。
2. **目标二（接口链路）**：五接口 `Err(NotFound)` → `old_appid_upgrade::try_upgrade_old_data` → probe（去 owner 条件）→ 命中 oldAppIds 的其他 owner 数据存在即全库升级（ADR-12 终版，BMS GetBundleInfoV9 判定；复用目标一 `upgrade_single_db`，命中行一次迁完，后续请求不再进入升级路径；去重规则为升级核心内置、两链路通用，R-10/ADR-12）→ 重试 execute。
3. **目标三（batch 链路，R-12/ADR-16）**：`batch_add/batch_remove/batch_update` 各 local 函数 `Database::build` 之后、业务 db 操作之前**无条件**调用 `try_upgrade_old_data`（首条 attr 为 query，`check_tags_consistency` 保证批内一致），不做报错判断、不重试，升级结果忽略，业务直接在迁移后数据上执行；升级失败照常执行（下次调用按 R-10 删老留新自愈）；build 先行保证 probe 前置条件（库文件已存在，防误建空库）。

## 模块设计

| 层 | 模块 | 职责 | 修改类型 |
|----|------|------|----------|
| C++ 事件 | `os_dependency/system_event_wrapper.h/.cpp` | 订阅/分发 PACKAGE_CHANGED；want 解析（userId/bundleName/appIndex/appId，appId 空传 nullptr） | 修改 |
| C++ BMS | `os_dependency/bms_wrapper.h/.cpp` | `IsDataOwnerInOldAppIds`（bundleName 直传 GetBundleInfoV9，oldAppIds 比对）；`GetBundleAppId`（保留备用，无调用方）；`IsSameAppId`（owner 去 `_appIndex` 尾段比对） | 修改 |
| Rust FFI | `asset_common/old_app_id.rs` | `match_old_app_ids`（备用）/ `get_bundle_app_id`（备用）绑定 | 新增 |
| 升级核心 | `core_service/operations/old_appid_upgrade.rs` | `unwrap_data`（升级函数）/ `update_row_in_db`（落盘，两链路共用）/ `try_upgrade_old_data`（目标二入口，probe 命中即全库升级）/ `upgrade_db_data_on_package_changed`+`upgrade_single_db`（目标一入口）/ `has_other_owner_data` / `bundle_name_from_owner_info` | 新增 |
| 事件接入 | `start_event.rs` + `listener.rs` + `sa_profile/8100.json` | 目标一双路径 | 修改 |
| 接口接入 | `operation_query/pre_query/remove/update/add.rs` | 提取 execute + NotFound 升级重试 | 修改 |
| batch 接入 | `operation_batch_add/remove/update.rs` | build 后、db 业务操作前无条件升级（R-12/ADR-16），无报错判断无重试 | 修改 |
| 常量 | `plugin_interface.rs` | `PARAM_NAME_APP_NEW_AAD: &str = "NewAAD"`（新 key，plugin 侧同版本支持） | 修改 |

## 关键设计决策（ADR，完整版见 docs SDD §10）

| ID | 决策 |
|----|------|
| ADR-1 | `IsDataOwnerInOldAppIds` 以传入 bundleName 直调 GetBundleInfoV9，去掉 uid→GetAssetGroupsInfo 中转 |
| ADR-2 | unwrap_data 传"改 owner 后的 build_aad"（新 owner aad）；常量 `PARAM_NAME_APP_NEW_AAD = "NewAAD"`（新 key，plugin 侧同版本支持）；clone 升级维持 `PARAM_NAME_APP_INDEX` 不动 |
| ADR-3 | 目标二 bundle_name 从 `calling_info.owner_info()` 解析（与 db 命名解析同构） |
| ADR-4 | 目标一拼 `Hap_{bundle}_{index}`/`enc_` 库名 + `get_de/ce_user_dbs` 存在性检查（避免误建空库） |
| ADR-5 | 五接口统一：升级结束后重试本次请求；post_query 不接入 |
| ADR-6 | 迁移失败 fallback 旧 owner calling_info 重试（数据本属调用者） |
| ADR-7 | CE 仅在 db key cipher 文件存在时尝试；未解锁跳过 |
| ADR-8 | EventCallBack ABI 扩展：新回调字段追加结构体末尾，Rust/C++ 同步修改 |
| ADR-9 | 排除非 Hap 调用者与 GroupId 查询 |
| ADR-10 | 新旧密钥均 best-effort `generate_secret_key_if_needed` |
| ADR-11 | 库中存在其他 owner 数据即全库升级（复用 upgrade_single_db），后续请求免逐条迁移；整体失败才 fallback 旧身份 |
| ADR-12（终版） | 触发：probe 命中非当前 owner 且命中 BMS oldAppIds 才触发；迁移/清理：旧行 owner 必须命中 oldAppIds（GetBundleInfoV9，每 distinct owner 查一次）才处理，其余一律不动；去重/软删除语义不变 |
| ADR-15 | 并发 add 竞争：实时复查已删除，由 **`db.migrate_row`（DB 层事务内原子查+删/更）** 覆盖——冲突在事务内检测并删旧行 |
| ADR-14 | 单库升级两阶段：纯分类 + 候选迁移（软删除/去重批量删 `delete_rows_by_ids`）；密钥缓存、plugin **可选**（失败时 AuthType=None 走 HUKS 直连，需认证数据跳过）、per-db 锁 |
| ADR-13 | 软删除数据不复活：旧 owner 软删除行物理删除；alias 在新 owner 名下为软删除（用户已删）时旧行同样物理删除；新 owner 软删除行保留不动（旧行已删则该 alias 恒查不到） |
| ADR-16 | batch 三接口调用前无条件升级（build 后、db 操作前调 `try_upgrade_old_data`，结果忽略不重试）：单接口报错触发是耗时约束，batch 无此约束（OQ-5 终决）；probe 前置（库文件已存在）由插入点在 build 后保证，防误建空库；升级失败业务照常，下次调用 R-10 删老留新自愈 |

## 关键流程（伪代码）

```
upgrade_db_data_on_package_changed(user_id, bundle, new_app_id, app_index):
    new_app_id 为空 → get_bundle_app_id(bundle, user_id) 兜底；仍失败 → 上报返回
    new_owner = "{new_app_id}_{app_index}"
    DE: db = "Hap_{bundle}_{app_index}"（存在性检查）→ upgrade_single_db
    CE: is_db_key_cipher_file_exist && get_db_key OK → "enc_..." → upgrade_single_db

upgrade_single_db(db):
    for row in db.query_datas(全表):
        owner == new_owner → skip；!match_old_app_ids(owner) → skip
        unwrap_data(旧owner钥解密 → 新owner钥重加密) → update_row_in_db(by Id, Secret+Owner)

try_upgrade_old_data(calling_info, query, not_found_err, func_name):
    门槛: Hap 且无 GroupId；bundle_name 解析
    data = has_other_owner_data(去 owner 条件第一条)；无/owner 为当前 owner → None
    上报 fault → upgrade_user_dbs(bundle_name, app_index, 新 owner=当前调用者)  // DE+CE
             （两阶段：owner 分类前置 + 候选迁移，密钥按 owner 缓存复用，ADR-14；
              升级内含去重与软删除语义：新 owner 已有同 alias 活跃行则删老留新；
              软删除=用户已删，旧行物理删除不迁移复活，ADR-13）
                Ok → Some(当前 calling_info)（重试用；库内命中数据已整体迁移）
                Err → Some(旧 owner calling_info)（fallback 重试用）

batch_add/batch_remove/batch_update(calling_info, first_attr, ...):   // R-12/ADR-16
    build db（业务建库先行，保证 probe 前置条件：库文件已存在，防误建空库）
    无条件: try_upgrade_old_data(calling_info, first_attr, 占位NotFound, "batch_*_by_old_app_id")
            // 结果忽略、不重试；门槛与 probe 内置（非 Hap/GroupId 批次/无其他 owner → 跳过）
    执行原 db 批量操作（直接在迁移后数据上：Duplicated/NotFound/删除计数自动正确）
```

## 性能与安全

- 事件触发低频；五接口仅 NotFound 异常路径多一次 probe + 至多一次 BMS IPC + 一次全库升级（升级后后续请求不再进入）；正常路径零开销；不做 BMS 查询缓存（OQ-3 已决）。
- 日志不打密文/secret/authToken；迁移按行独立事务，失败保留原行，幂等可重入。

## 测试要点

单测（bundle_name 解析/门槛排除）、模块测试（五接口 NotFound→迁移→重试链路；batch 三接口调用前无条件升级链路）、真机换签名验证（AC-1~AC-6）、回归（未换签名场景全接口行为不变）。详见 docs SDD §13。
