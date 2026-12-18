# 需求规格：Asset 老 appId 数据升级

> spec_schema: ohos-sdd/v1；完整需求上下文见 `docs/old_appid_data_upgrade_sdd.md` §3/§5

## 功能需求

| ID | 需求 |
|----|------|
| R-1 | SA 订阅 `usual.event.PACKAGE_CHANGED`，含**运行时订阅**（C++ system_event_wrapper）与 **sa_profile 按需拉起**（8100.json + start_event.rs）两条路径，SA idle 卸载后事件不丢 |
| R-2 | 事件回调解析 `userId` / `bundleName` / `appIndex` / `appId`（新值）四要素，**appId 必填 `&str`**（BMS 事件统一构造必带，源码确认，OQ-2 终决） |
| R-3 | 按 `bundleName+appIndex` 定位 DE（`Hap_{bundle}_{index}.db`）与 CE（`enc_...`）库，遍历库内全部数据行，对 owner ≠ 当前 owner 的行执行升级（不查 oldAppIds，ADR-12），含去重（R-10） |
| R-4 | 升级失败不得丢数据：单行失败记日志继续，保留原行；迁移幂等（owner==new_owner 跳过），重复触发安全 |
| R-5 | `query/pre_query/remove/update` 四接口返回 `NotFound` 时（add 在 `is_data_exists=false` 分支**插入前**触发），去掉 owner 条件 probe；probe 命中**非本次调用 owner 且命中 BMS oldAppIds**的数据即全库升级（仅处理命中行，后续请求不再进入升级路径），**升级结束后重试本次请求** |
| R-6 | 五接口统一重试语义：迁移成功 → 用当前 calling_info 重试一次原操作；迁移失败但 owner 匹配 → fallback 用旧 owner calling_info 重试；probe 无数据/不匹配 → 返回原错误 |
| R-7 | 迁移/清理判定**必须命中 oldAppIds**（BMS `GetBundleInfoV9`，`match_old_app_ids` 在用）：旧行 owner 命中才迁移/清理，其余不动（ADR-12 终版） |
| R-8 | 升级函数参照 2775 `unwrap_data`；落盘统一为按行更新 `update_row_in_db`（语义同 2775 `update_migrated_data`，两链路共用）；新 aad 参数以 `PARAM_NAME_APP_NEW_AAD`（值 `"NewAAD"`，plugin 侧同版本支持该新 key）承载（OQ-1 已决） |
| R-9 | post_query 不在目标接口清单内且经查证不可能返回 `NotFound`（`CryptoManager::remove` 返回 `()`），**不接入**，代码零改动 |
| R-11 | 单库升级遍历结构（ADR-14）：owner 分类一次完成（不满足条件的行不进入迁移循环），迁移行仅做 alias 级判断；密钥对按 owner-属性组缓存、plugin 单次加载；快照未命中后实时复查 `(new_owner, alias)` 占用（防并发 add 同键双行，ADR-15） |
| R-12 | `batch_add/batch_remove/batch_update` 三批量接口统一接入（OQ-5 终决：单接口仅报错触发是出于耗时约束，batch 无此约束）：各 local 函数 `Database::build` 之后、业务 db 操作之前**无条件**调用 `try_upgrade_old_data`（query 取首条 attr，`check_tags_consistency` 保证批内一致；func_name `batch_{add/remove/update}_by_old_app_id`），**不做报错判断、不重试**，升级结果忽略、业务直接在迁移后数据上执行（add 的 Duplicated/Overwrite、update 的逐项 NotFound、remove 的删除计数均自动正确）；升级失败照常执行业务（batch_add 可能新旧行并存，下次调用 probe 命中旧行 → 按 R-10 删老留新自愈）；内部门槛（非 Hap/GroupId 批次/probe 无其他 owner）不满足则静默跳过；probe 前置条件（库文件已存在，防误建空库）由插入点位于 build 之后保证 |
| R-10 | **通用去重与软删除规则（升级核心内置，两链路共用，不区分触发形式）**：全库升级中若新 owner 下已存在同 (alias, owner_type) 的旧行，删除旧行（**删老留新**，收集 ID 后 `delete_rows_by_ids` 批量删）；多个历史 appId 共享同 (alias, owner_type) 时仅保留首个迁移行；**软删除 = 用户已删，不得迁移复活**：旧 owner 软删除行物理删除；alias 在新 owner 名下为软删除时旧行同样物理删除；**新 owner 的软删除行保留不动**（升级不清理不迁移，旧行已删则该 alias 恒查不到，ADR-13） |

## 验收标准（AC）

- AC-1：换签名更新应用 → 触发 PACKAGE_CHANGED → `Hap_{bundle}_{index}.db` 中旧 owner 行的 `Owner` 列变为新 owner、密文可被新 owner 密钥解密；
- AC-2：新身份 `query` 旧 alias：首次 NotFound → 自动迁移 → 升级后重试 → 返回数据（对调用者透明）；
- AC-3：`remove/update/pre_query/add` 旧数据：首次 NotFound → 自动迁移 → 升级后重试本次请求（remove/update 本次即成功；pre_query 返回 challenge；add 插入成功）；
- AC-4：库内非当前 owner 数据均被升级（含多个历史 appId 的数据）；新 owner 下已存在同 alias 的旧行按重复处理删除（删老留新），新数据保留；
- AC-5：升级中途失败（plugin/HUKS 失败）：数据保持原状，接口按 ADR-6 用旧 owner 身份重试一次，仍失败则返回原错误，无半写状态（按行事务）。
- AC-6：换签名后新身份调 `batch_remove/batch_update` 旧 alias：无需先 NotFound，调用即升级 → 删除/更新成功（对调用者透明）；`batch_add` 含同 alias 旧数据：调用即升级 → 按既有 Duplicated/Overwrite 冲突语义处理，无新旧行并存；无旧数据时 probe 跳过、行为与开销不变；升级失败时业务照常执行返回原语义，数据无损，下次调用自愈。

## 边界与约束

| 场景 | 约束 |
|------|------|
| 群组（HapGroup / `Tag::GroupId` 查询） | 不参与升级（群组数据密钥随群组不随 appId） |
| Native 调用者 | 不参与（无 appId 变化语义） |
| 克隆应用（appIndex 1~100） | GetBundleInfoV9 按 bundleName 查主记录，oldAppIds 一致；库按 appIndex 独立处理 |
| CE 设备未解锁 | `get_db_key` 失败跳过 CE 仅记日志（本期不做解锁后补偿，OQ-6 backlog） |
| batch_* 批量接口 | 已接入（R-12）：`Database::build` 后、业务 db 操作前无条件升级，三接口统一，不做报错判断与重试（OQ-5 终决） |
| 敏感信息 | 日志不打 secret/authToken/密文内容，仅打 owner（appId 形态）、长度、错误码 |
