# 老 AppId 数据升级 —— 测试计划

> 变更 ID: 20261203184231
> 覆盖代码：`old_appid_upgrade.rs` + 五接口（query/add/pre_query/remove/update）+ batch 三接口（batch_add/batch_remove/batch_update，R-12）+ 事件链路
> 测试类型：模块级功能测试 + 真机集成验证
> 前提：应用换签名（appId 变化）场景，BundleManager `GetBundleInfoV9` 返回 `oldAppIds`

---

## 一、数据分类矩阵

Asset 数据按密钥属性维度分类，升级时每种组合的密钥派生和迁移路径不同：

### 密钥维度（12 种组合）

| Accessibility (ACD)     | AuthType | RequirePasswordSet | 密钥特征               | 升级约束                     |
| ----------------------- | -------- | ------------------ | ---------------------- | ---------------------------- |
| DevicePowerOn (0)       | None (0) | false              | 设备开机即可用         | 任何时候可升级               |
| DevicePowerOn (0)       | None (0) | true               | 开机+已设密码          | 任何时候可升级               |
| DevicePowerOn (0)       | Any (1)  | false              | 开机+任意认证          | 需 plugin                    |
| DevicePowerOn (0)       | Any (1)  | true               | 开机+已设密码+任意认证 | 需 plugin                    |
| DeviceFirstUnlocked (1) | None (0) | false              | 首次解锁后可用         | 需设备首次解锁后             |
| DeviceFirstUnlocked (1) | None (0) | true               | 首次解锁+已设密码      | 需设备首次解锁后             |
| DeviceFirstUnlocked (1) | Any (1)  | false              | 首次解锁+任意认证      | 需设备首次解锁后+plugin      |
| DeviceFirstUnlocked (1) | Any (1)  | true               | 首次解锁+已设密码+认证 | 需设备首次解锁后+plugin      |
| DeviceUnlocked (2)      | None (0) | false              | 仅屏幕解锁时可用       | **仅屏幕解锁时可升级** |
| DeviceUnlocked (2)      | None (0) | true               | 仅解锁+已设密码        | **仅屏幕解锁时可升级** |
| DeviceUnlocked (2)      | Any (1)  | false              | 仅解锁+任意认证        | **仅解锁时+plugin**    |
| DeviceUnlocked (2)      | Any (1)  | true               | 仅解锁+已设密码+认证   | **仅解锁时+plugin**    |

### 存储维度

| 存储类型 | db 文件                            | 说明                                    |
| -------- | ---------------------------------- | --------------------------------------- |
| DE 数据  | `Hap_{bundle}_{appIndex}.db`     | 设备加密存储                            |
| CE 数据  | `enc_Hap_{bundle}_{appIndex}.db` | 用户凭据加密存储（IsPersistent=true）   |
| 群组数据 | `Group_xxx.db`                   | 群组密钥绑定，**不随 appId 变化** |

### 调用者维度

| 类型                      | owner_info 格式 | 升级适用          |
| ------------------------- | --------------- | ----------------- |
| 主应用 (appIndex=0)       | `appId_0`     | ✅                |
| 分身应用 (appIndex=1~100) | `appId_N`     | ✅（独立库）      |
| 群组                      | `groupId`     | ❌ 群组数据不升级 |
| Native 进程               | 进程名          | ❌ 不升级         |

### 多用户维度

| 用户   | userId | 说明                     |
| ------ | ------ | ------------------------ |
| 主用户 | 100    | 默认用户                 |
| 子用户 | 101    | 多用户模式下创建的子用户 |

多用户关键行为：**BMS 的 PACKAGE_CHANGED 公共事件只发给当前活跃用户**（事件中 userId 是当前用户的），非活跃用户的数据无法通过事件触发升级，只能走接口调用时（NotFound 兜底）的路径。

---

## 二、测试数据准备

### 应用版本

| 版本 | 签名               | 用途                       |
| ---- | ------------------ | -------------------------- |
| V1   | 证书 A             | 基础版本，写入全量分类数据 |
| V2   | 证书 B（换签名）   | 覆盖安装，触发升级         |
| V3   | 证书 C（再换签名） | 多次换签场景               |

### 主用户（userId=100）DE 数据（V1 写入，appIndex=0）

| 编号 | alias      | ACD                 | AuthType | ReqPwd | 说明                         |
| ---- | ---------- | ------------------- | -------- | ------ | ---------------------------- |
| D01  | pow_none_n | DevicePowerOn       | None     | false  | 开机可用，最宽松             |
| D02  | pow_none_y | DevicePowerOn       | None     | true   | 开机+已设密码                |
| D03  | pow_any_n  | DevicePowerOn       | Any      | false  | 开机+认证                    |
| D04  | pow_any_y  | DevicePowerOn       | Any      | true   | 开机+认证+密码               |
| D05  | ful_none_n | DeviceFirstUnlocked | None     | false  | 首次解锁后                   |
| D06  | ful_none_y | DeviceFirstUnlocked | None     | true   | 首次解锁+密码                |
| D07  | ful_any_n  | DeviceFirstUnlocked | Any      | false  | 首次解锁+认证                |
| D08  | ful_any_y  | DeviceFirstUnlocked | Any      | true   | 首次解锁+认证+密码           |
| D09  | unl_none_n | DeviceUnlocked      | None     | false  | **仅解锁时**           |
| D10  | unl_none_y | DeviceUnlocked      | None     | true   | **仅解锁时+密码**      |
| D11  | unl_any_n  | DeviceUnlocked      | Any      | false  | **仅解锁时+认证**      |
| D12  | unl_any_y  | DeviceUnlocked      | Any      | true   | **仅解锁时+认证+密码** |

### 主用户 CE 数据（IsPersistent=true，解锁状态写入）

| 编号 | alias       | ACD                 | AuthType |
| ---- | ----------- | ------------------- | -------- |
| C01  | ce_pow_none | DevicePowerOn       | None     |
| C02  | ce_ful_none | DeviceFirstUnlocked | None     |
| C03  | ce_unl_none | DeviceUnlocked      | None     |

### 分身数据（V1 写入，appIndex=1，userId=100）

| 编号 | alias          | ACD                 | AuthType |
| ---- | -------------- | ------------------- | -------- |
| S01  | clone_pow_none | DevicePowerOn       | None     |
| S02  | clone_ful_any  | DeviceFirstUnlocked | Any      |
| S03  | clone_unl_none | DeviceUnlocked      | None     |

### 群组数据（V1 创建）

| 编号 | alias        | 说明     |
| ---- | ------------ | -------- |
| G01  | group_item_1 | 群组数据 |

### 子用户数据（userId=101，V1 在子用户下安装并写入）

| 编号 | alias        | ACD                 | 说明                                |
| ---- | ------------ | ------------------- | ----------------------------------- |
| U01  | sub_pow_none | DevicePowerOn       | 子用户 DE 数据                      |
| U02  | sub_unl_none | DeviceUnlocked      | 子用户 A 类数据（锁屏问题核心用例） |
| U03  | sub_ful_any  | DeviceFirstUnlocked | 子用户需认证数据                    |

---

## 三、测试用例

### 3.1 事件触发 —— 基础升级（主用户，userId=100）

| ID     | 场景                    | 操作                                          | 预期                                               |
| ------ | ----------------------- | --------------------------------------------- | -------------------------------------------------- |
| TC-E01 | DE 全量升级（解锁状态） | V1 写 D01~D12 → 覆盖 V2（屏幕解锁）          | `upgraded rows:[12]`；V2 query D01~D12 全返回    |
| TC-E02 | CE 升级                 | V1 写 C01~C03 → 覆盖 V2（解锁）              | CE 库迁移；V2 query C01~C03 返回                   |
| TC-E03 | CE 未解锁               | 锁屏覆盖 V2                                   | CE 跳过（`skip upgrading the CE db`）；DE 正常升 |
| TC-E04 | 分身升级                | V1 写 S01~S03 (appIndex=1) → 覆盖 V2 → 触发 | 分身库独立升级；主应用库不受影响                   |
| TC-E05 | 事件无 appId            | 正常覆盖 V2                                   | BMS 反查 appId，升级正常执行                       |
| TC-E06 | BMS 不可用              | mock BMS 异常                                 | 不升级，数据不动，打点 BmsError                    |
| TC-E07 | 重复触发                | 事件投递两次                                  | 第二次 `upgraded rows:[0]`，幂等                 |
| TC-E08 | DE/CE 独立              | DE 失败（mock）CE 正常                        | CE 升级执行，最终返回 Err                          |

### 3.2 ACD 维度 —— 屏幕解锁约束

| ID       | 场景                            | 操作                                 | 预期                                 |
| -------- | ------------------------------- | ------------------------------------ | ------------------------------------ |
| TC-ACD01 | DevicePowerOn（锁屏可升）       | 锁屏覆盖 V2 → 触发升级              | D01~D04 升级成功                     |
| TC-ACD02 | DeviceFirstUnlocked（锁屏可升） | 同上                                 | D05~D08 升级成功                     |
| TC-ACD03 | DeviceUnlocked（锁屏不可升）    | 锁屏覆盖 V2 → 触发升级              | D09~D12 升级失败或跳过（密钥不可用） |
| TC-ACD04 | DeviceUnlocked（解锁后补升）    | TC-ACD03 后解锁 → 再触发/query 兜底 | D09~D12 补升成功                     |

### 3.3 Plugin 与 AuthType 维度

| ID      | 场景                                      | 操作                                                   | 预期                                                                                                            |
| ------- | ----------------------------------------- | ------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------- |
| TC-AT01 | None + Plugin 正常                        | 正常环境升级                                           | 通过 `WrapData` 升级                                                                                          |
| TC-AT02 | None + Plugin 不可用                      | 删 so → 触发                                          | 走 HUKS 直连（`Crypto::decrypt/encrypt`）升级成功                                                             |
| TC-AT03 | Any + Plugin 不可用                       | 同上                                                   | Any 数据跳过（`Skip: plugin not loaded`），保留原行                                                           |
| TC-AT04 | Plugin 恢复后补升                         | TC-AT03 后恢复 → 再触发                               | 跳过的数据补升成功                                                                                              |
| TC-AT05 | 混合数据 + 无 Plugin = **部分升级** | D01~D12（6 条 None + 6 条 Any）同库，删 so → 触发升级 | None 6 条升级成功、Any 6 条跳过；日志 `upgraded rows:[6]`；Any 行保留原数据                                   |
| TC-AT06 | 事件路径 + 无 Plugin                      | 删 so → 覆盖 V2 → 等 PACKAGE_CHANGED 事件            | 事件触发升级时 plugin 加载失败 → 日志 `Load the plugin failed`；None 走 HUKS、Any 跳过（与兜底路径行为一致） |
| TC-AT07 | Plugin 加载成功但 WrapData 运行时失败     | plugin 存在，mock `process_event` 返回错误           | 对应行 `unwrap_data` 失败 → loge → 保留原行 → 继续下一行；其他行正常升级                                   |
| TC-AT08 | 无 Plugin + CE 数据                       | 删 so → V1 写 C01~C03 → 覆盖 V2                      | CE 库同样走 HUKS 直连（None）/跳过（Any）；CE 路径与 DE 行为一致                                                |

### 3.4 query / add / remove / update / pre_query 兜底

| ID     | 接口                   | 操作                       | 预期                                         |
| ------ | ---------------------- | -------------------------- | -------------------------------------------- |
| TC-Q01 | query 基础兜底         | V2 query D01（事件未触发） | NotFound → 升级 → 重试 → 返回数据（透明） |
| TC-Q02 | query 升级后二次查     | TC-Q01 后 query D02        | 直接返回，无升级日志                         |
| TC-Q03 | query 无旧数据         | 全新 V2 query              | NotFound，不触发升级                         |
| TC-Q04 | query 非 Hap / GroupId | Native 或 GroupId 查询     | 不触发升级                                   |
| TC-A01 | add 同 alias 旧数据    | V2 add D01 的 alias        | 升级 → 冲突 → **返回 Duplicated**    |
| TC-A02 | add 不同 alias         | V2 add new_alias           | 升级触发但无冲突 → 正常插入                 |
| TC-A03 | add 无旧数据           | 全新 V2 add                | 正常插入，零额外开销                         |
| TC-R01 | remove                 | V2 remove D05 的 alias     | NotFound → 升级 → 重试 → 删除成功         |
| TC-U01 | update                 | V2 update D06 (新 secret)  | NotFound → 升级 → 重试 → 更新成功         |
| TC-P01 | pre_query              | V2 pre_query D07 (Any)     | NotFound → 升级 → 重试 → 返回 challenge   |

### 3.5 多用户场景（核心：事件只发给活跃用户）

| ID      | 场景                          | 操作                                                                  | 预期                                                                                                              |
| ------- | ----------------------------- | --------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| TC-MU01 | 主用户事件升级                | userId=100 活跃，覆盖 V2 → 事件触发                                  | 主用户数据（D01~D12）升级成功                                                                                     |
| TC-MU02 | 子用户无事件                  | userId=101 非活跃（后台），覆盖 V2（事件只发给 100）                  | 子用户数据（U01~U03）**不通过事件升级**；日志无子用户升级记录                                               |
| TC-MU03 | 子用户 query 兜底升级         | TC-MU02 后切换到 userId=101，V2 query U01                             | NotFound → 兜底触发升级 → 重试 → 返回数据                                                                      |
| TC-MU04 | 子用户 A 类数据（锁屏时兜底） | TC-MU02 后切到 userId=101（锁屏状态），V2 query U02（DeviceUnlocked） | NotFound → 兜底触发升级 → DeviceUnlocked 密钥锁屏不可用 → **该行升级失败**（保留原行）→ 重试仍 NotFound |
| TC-MU05 | 子用户 A 类数据（解锁后兜底） | TC-MU04 后解锁 userId=101，再次 query U02                             | 兜底再次触发 → DeviceUnlocked 密钥可用 → U02 补升成功 → 返回数据                                               |
| TC-MU06 | 子用户需认证数据              | userId=101 解锁，V2 query U03（Any）                                  | 兜底触发 → Any 走 plugin 升级 → 返回 challenge                                                                  |
| TC-MU07 | 子用户无 plugin + Any 数据    | userId=101，删 so，query U03                                          | 兜底触发 → Any 跳过 → 重试仍 NotFound（数据保留，下次 plugin 恢复后自愈）                                       |
| TC-MU07 | 切换回主用户                  | TC-MU03 后切回 userId=100                                             | 主用户数据已升级（TC-MU01 已完成），query 正常返回                                                                |
| TC-MU08 | 两个用户数据互不干扰          | userId=100 升级后，切到 userId=101 查询                               | userId=100 的升级不影响 userId=101 的数据（独立目录 `/data/service/el1/public/asset_service/{userId}/`）        |
| TC-MU09 | 子用户 CE 数据                | userId=101 写 CE 数据 → 覆盖 V2 → 锁屏 → query 兜底                | CE 密钥锁屏不可用 → CE 库升级跳过 → 解锁后 query 再触发补升                                                     |

### 3.6 分身数据

| ID     | 场景                | 操作                                       | 预期                                       |
| ------ | ------------------- | ------------------------------------------ | ------------------------------------------ |
| TC-S01 | 分身独立升级        | V1 写 S01~S03 (appIndex=1) → 覆盖 V2 分身 | 分身库（`Hap_x_1`）独立升级              |
| TC-S02 | 分身 query 兜底     | V2 分身 query S01                          | NotFound → 升级分身库 → 重试 → 返回数据 |
| TC-S03 | 主+分身同时升级     | V1 主应用和分身都有旧数据 → 覆盖 V2       | 两库并行（per-db 锁不互斥）                |
| TC-S04 | 分身 oldAppIds 一致 | 覆盖 V2 后检查                             | BMS 返回的 oldAppIds 对主应用和分身一致    |

### 3.7 群组数据（不升级）

| ID     | 场景               | 操作                               | 预期                          |
| ------ | ------------------ | ---------------------------------- | ----------------------------- |
| TC-G01 | 群组不受影响       | V1 群组 G01 → 覆盖 V2 → 触发升级 | G01 不迁移；V2 query G01 正常 |
| TC-G02 | 群组查询不触发升级 | V2 query 群组数据                  | 门槛检查拦截（GroupId tag）   |

### 3.8 去重与软删除（冲突处理全景）

代码中 `migrate_candidates` 的冲突判定流程：

```
旧行（命中 oldAppIds 的候选行）
  ├─ 旧行自身是软删除（SyncStatus=SyncDel）→ 物理清理，不迁移     ← TC-DD02
  ├─ (alias, owner_type) 已在新 owner 活跃集合中 → 删老留新       ← TC-DD01/05
  ├─ (alias, owner_type) 已在新 owner 软删除集合中 → 删旧行不复活  ← TC-DD03
  ├─ 上述检查通过 → unwrap_data → db.migrate_row 原子落盘
  │    └─ 事务内检测唯一键冲突 → 删旧行（并发 add 胜）             ← TC-DD06/C03
  └─ alias 读取失败（数据损坏）→ 跳过保留原行                      ← TC-DD07
```

| ID      | 场景                                                           | 操作                                                                                                                   | 预期                                                                                                                       |
| ------- | -------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| TC-DD01 | **删老留新**：新 owner 已有同 (alias, owner_type) 活跃行 | V1 写 alias_005 → 覆盖 V2 → V2 add alias_005（新 owner 活跃行存在）→ 触发升级                                       | V1 旧行物理删除（`duplicated rows:[1]`）；V2 新数据保留；库中只有一行 alias_005（V2 add 的内容）                         |
| TC-DD02 | **软删除旧行**：V1 时代已删除的数据                      | V1 写 alias_006 → V1 remove alias_006（SyncStatus=SyncDel）→ 覆盖 V2 → 触发升级                                     | 软删行物理清理（`removed deleted rows:[1]`）；不迁移不复活；V2 query alias_006 返回 NotFound                             |
| TC-DD03 | **新 owner 已软删除**：用户换签名后删过同 alias          | V1 写 alias_007 → 覆盖 V2 → V2 add alias_007 → V2 remove alias_007（新 owner 软删行）→ 触发升级                    | V1 旧行删除（用户已删过该 alias，不复活）；V2 软删行保留；V2 query alias_007 返回 NotFound                                 |
| TC-DD04 | **多旧 appId 同 alias**：三个版本都有同 alias            | V1 写 alias_008 → 覆盖 V2（不升）→ 覆盖 V3 → 触发升级                                                               | 只保留一行（首次迁移的）；其余去重删除（动态 alias 集合拦截）                                                              |
| TC-DD05 | **软删旧行 + 新 owner 同 alias 活跃**（组合场景）        | V1 写 alias_009 → V1 remove（软删）→ 覆盖 V2 → V2 add alias_009（活跃）→ 触发升级                                  | 软删旧行被清理（`is_sync_deleted` 优先命中）；V2 活跃行保留；库中只有 V2 的 alias_009                                    |
| TC-DD06 | **快照未命中但事务命中**：收集后才插入的同 alias         | V1 写 alias_010 → 覆盖 V2（快照收集时无冲突）→ 升级执行中另一线程 add alias_010 → `db.migrate_row` 事务内检测冲突 | 事务内发现唯一键被占 → 删旧行（`Ok(false)` → `duplicated += 1`）；并发 add 的行保留                                  |
| TC-DD07 | **alias 列损坏**（防御性）                               | 数据库中某行 alias 列为空或异常 → 触发升级                                                                            | 该行跳过（`Read the alias failed, skip`）；其他行正常升级；原数据保留                                                    |
| TC-DD08 | **不同 owner_type 同 alias**（唯一键三元组）             | V1 写 (alias_011, Hap) → V2 有 (alias_011, 不同 owner_type) → 触发升级                                               | 唯一键 (Owner, OwnerType, Alias) 三元组比对——不同 owner_type 不算冲突 → V1 行正常迁移（两行共存，各自 owner_type 不同） |

### 3.9 BMS oldAppIds 过滤

| ID     | 场景           | 操作               | 预期                     |
| ------ | -------------- | ------------------ | ------------------------ |
| TC-B01 | 命中 oldAppIds | 正常换签           | 数据全部迁移             |
| TC-B02 | 不在 oldAppIds | 库中混入异常 owner | 该行不迁移               |
| TC-B03 | BMS 匹配失败   | BMS 不可用         | 所有行保守跳过，数据无损 |

### 3.10 并发与锁

| ID     | 场景           | 操作                                  | 预期                                        |
| ------ | -------------- | ------------------------------------- | ------------------------------------------- |
| TC-C01 | 同库并发       | 事件 + query 兜底同时                 | per-db 锁串行；第二个 `upgraded rows:[0]` |
| TC-C02 | 不同库并行     | 主应用+分身同时升级                   | 两库并行                                    |
| TC-C03 | 升级中并发 add | 升级中 add 同 alias                   | `db.migrate_row` 事务检测冲突 → 删旧行   |
| TC-C04 | 不同用户并发   | userId=100 和 userId=101 同时触发兜底 | 各自独立库，互不干扰                        |

### 3.11 打点验证

| ID     | 验证点                     | 预期                                                                         |
| ------ | -------------------------- | ---------------------------------------------------------------------------- |
| TC-T01 | fault 事件（触发时）       | `has data of another owner` + NotFound 错误码                              |
| TC-T02 | report_op_result（完成时） | 事件路径 `on_package_changed_upgrade`；兜底路径 `{func}_upgrade`；含耗时 |
| TC-T03 | BMS 失败上报               | ErrCode::BmsError                                                            |

### 3.12 batch 接口（R-12：调用前无条件升级，无报错判断无重试）

| ID     | 场景                     | 操作                                                           | 预期                                                                                          |
| ------ | ------------------------ | -------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| TC-BA01 | batch_add 同 alias 旧数据 | V1 写 D01~D03 → 覆盖 V2 → V2 batch_add 含同 alias（事件未触发） | 调用即升级（无需 NotFound 前置）→ 同 alias 项按 Duplicated/Overwrite 返回，新 alias 项插入成功，无新旧行并存 |
| TC-BA02 | batch_add 无旧数据       | 全新 V2 batch_add                                              | probe 跳过（无其他 owner 数据），行为不变                                                    |
| TC-BR01 | batch_remove 旧数据      | V2 batch_remove D05~D07（事件未触发）                          | 调用即升级 → 删除成功（count 覆盖全部 alias，对调用者透明）                                  |
| TC-BU01 | batch_update 旧数据      | V2 batch_update D06/D08 新 secret（事件未触发）                | 调用即升级 → 无 NotFound 项，更新成功                                                         |
| TC-BU02 | batch_update 混入真不存在项 | V2 batch_update [D06, 不存在 alias]                        | 调用即升级 → D06 项成功，不存在项仍 NotFound（保持原语义）                                   |
| TC-BC01 | GroupId 批次不触发       | V2 batch_* 带 GroupId                                          | 门槛拦截（Hap 且无 GroupId 条件不满足），不升级                                              |
| TC-BC02 | 升级失败自愈             | mock BMS 失败 → V2 batch_add 同 alias → 恢复 BMS → 再次调用    | 首次业务照常执行（可能新旧行并存）→ 再次调用 probe 命中旧行 → R-10 删老留新，库内仅保留新行   |

---

## 四、回归项

| 场景                    | 验证点                           |
| ----------------------- | -------------------------------- |
| 未换签名应用            | 全接口行为不变，不触发升级       |
| 群组数据                | 群组读写不受升级影响             |
| Native 调用者           | 不触发升级                       |
| batch_add/remove/update | 接入（R-12 调用前无条件升级）；未换签名场景行为不变，仅 probe 一次 distinct Owner 查询开销 |
| post_query              | 不接入                           |
| 多用户                  | 各用户数据目录独立，升级互不影响 |

---

## 五、通过标准

1. 所有 TC 标记 PASS
2. **12 种密钥组合全覆盖**：D01~D12 在对应可用状态下全部升级成功且可解密
3. CE / DE / 分身三库独立升级，互不影响
4. **多用户**：主用户走事件升级，子用户走 query 兜底升级；A 类数据（DeviceUnlocked）在锁屏时升级失败，解锁后自愈
5. 群组数据不受升级影响
6. 升级失败场景（BMS / Plugin 加载失败 / WrapData 运行时失败 / ACD 锁屏 / 行级失败）：原数据无损，下次触发自愈
7. 打点完整：每次升级均有 fault + report_op_result
