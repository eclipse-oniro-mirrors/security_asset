# 提案：Asset 老 appId 数据升级

> 关联完整方案：`docs/old_appid_data_upgrade_sdd.md`（合并版 SDD，含全部细节）

## 背景

应用更新换签名后 `appId` 变化，Asset 的数据密文与 HUKS 密钥均以 `owner_info`（`appId_appIndex`）绑定：
- 数据行 `Owner` 列仍是旧 appId 派生的 owner；
- 密文用旧 owner 的密钥加密，AAD 亦包含 `Owner` 列。

后果：新身份调用 `query/remove/update/pre_query` 等接口返回 `NotFound`；即使绕过 owner 过滤也无法解密。

`IBundleMgr::GetBundleInfoV9` 已返回该 bundleName 历史全部 appId 累积列表 `BundleInfo.oldAppIds`（含当前值，rdb 持久化，不受 flags 门控，见 `docs/package_changed_old_appids_solution.md`）。本提案利用该能力把旧 owner 数据解密重加密迁移到当前 owner。

## 目标

- **目标一**：监听 `usual.event.PACKAGE_CHANGED`，按 `bundleName+appIndex` 索引 DE/CE 库，对库内 owner 命中 `oldAppIds` 的数据行逐行升级。
- **目标二**：`add/query/pre_query/remove/update` 五接口返回 `NotFound` 时，去掉 owner 条件 probe，命中 oldAppIds 的数据升级后**重试本次请求**。
- **目标三**：`batch_add/batch_remove/batch_update` 三批量接口调用前无条件升级（batch 无耗时约束，不做报错判断与重试，R-12；OQ-5 终决）。

## 参考实现

`security_asset_2775` 仓 `services/asset/core_service/src/operations/old_appid_query.rs`（probe_data_owner / unwrap_data / update_migrated_data / find_old_calling_info）与 `bms_wrapper.cpp` 的 `IsDataOwnerInOldAppIds`（uid 链路替换为 bundle_name 直传 GetBundleInfoV9）。

## 非目标

- 群组（HapGroup/GroupId 查询）与 Native 调用者不参与；
- `on_user_unlocked` 的 CE 补偿升级本期不做（OQ-6，backlog）；
- 不改 db schema / 密钥派生规则；
- post_query 不接入（不在接口清单且经查证不可能返回 NotFound）。

## 收益

换签名应用的用户数据无缝迁移，业务侧对 `NotFound` 场景无感知；升级失败保留原数据，无数据丢失风险（按行事务、幂等可重入）。
