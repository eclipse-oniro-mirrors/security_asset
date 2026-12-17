# 执行计划

> 将 Approved Spec 拆成可独立执行、可验证、可审查的 Task。

## Plan 元数据

| 字段 | 内容 |
|------|------|
| Plan ID | PLAN-20261128203313 |
| 关联 Feature | FEAT-20261128203313 |
| 关联文档 | proposal.md / design.md / spec.md |
| 状态 | Approved（yin yaode，2026-11-24） |
| Owner | yin yaode |

## 输入状态

| 输入 | 路径 | 要求状态 |
|------|------|----------|
| Requirement | `.codespec/changes/20261128203313/proposal.md` | Approved（2026-11-24） |
| Spec | `.codespec/changes/20261128203313/spec.md` | Approved（2026-11-24） |
| Design | `.codespec/changes/20261128203313/design.md` | Approved（2026-11-24） |

## 受影响文件全量清单

| 仓 | 层 | 文件路径 | 修改类型 | 说明 |
|----|-----|----------|----------|------|
| security_asset | db schema | `services/asset/db_operator/src/types.rs` | 修改 | 新增 APP_IDENTIFIER 列 + DB_UPGRADE_VERSION_V5 + UPGRADE_COLUMN_INFO_V5 |
| security_asset | AAD 构建 | `services/asset/db_operator/src/common.rs` | 修改 | build_aad 条件追加 appIdentifier |
| security_asset | CallingInfo | `services/asset/common/src/calling_info.rs` | 修改 | 新增 app_identifier Option 字段 |
| security_asset | BMS FFI | `services/asset/os_dependency/src/bms_wrapper.cpp` | 修改 | GetHapProcessInfo 提取 appIdentifier 到 ProcessInfo |
| security_asset | 卸载事件 | `services/asset/core_service/src/common_event/listener.rs` | 修改 | keepData/IS_PERSISTENT 路径的 appIdentifier 叠加 |
| security_asset | 自愈 | `services/asset/db_operator/src/database.rs` | 修改 | process_db 中 COUNT → 匹配 → 回迁 |
| security_asset | 在装变更 | `services/asset/core_service/src/` 新增 IPC 处理 | 新增 | Asset SA 的 APPID 变更 IPC 命令 |
| security_asset | dlopen so | `interfaces/inner_kits/dl_operator/asset/` 新目录 | 新增 | cdylib 目标 + C ABI AssetUpdateAppId（候选列表） |
| security_asset | keepdata | `services/asset/db_operator/src/keepdata_cache.rs` | 修改 | 条目新增 appIdentifier |
| security_asset | 构建 | `interfaces/inner_kits/dl_operator/asset/BUILD.gn` + 根 BUILD.gn + bundle.json | 新增/修改 | cdylib 编译目标 + inner_kits 登记 |

## Task 列表

| Task ID | 目标 | 文件范围 | AC 映射 | 前置依赖 | 完成判据 | 状态 |
|---------|------|----------|---------|----------|----------|------|
| TASK-1 | schema：APP_IDENTIFIER 列 + V5 版本 + ALTER TABLE | types.rs, table.rs | AC-4.1~4.3 | — | 编译通过 + 新建库含 appIdentifier 列 + 老库 ALTER 成功 | Done（代码完成，待 CI） |
| TASK-2 | build_aad appIdentifier 条件追加 + CallingInfo/ProcessInfo/BMS FFI 扩展 | common.rs, calling_info.rs, bms_wrapper.cpp | AC-1.1(部分), R-1 | TASK-1 | build_aad 含/不含 appIdentifier 输出正确 + ProcessInfo 携带 appIdentifier | Done（代码完成，待 CI） |
| TASK-3 | 卸载事件 appIdentifier 叠加（**2026-12-15 语义演进：入口第一时间血统过滤**） | listener.rs, keepdata_cache.rs | AC-2.1~2.4 | TASK-1, TASK-2 | 卸载后血统内行 DB appIdentifier 非空 + keepdata.cache 含 appIdentifier | Done（代码完成，待 CI） |
| TASK-4 | 自愈路径（Database::build() 检测 → 匹配 → WrapData 回迁 → 清空） | database.rs | AC-3.1~3.4 | TASK-1, TASK-2 | 有过渡态时自动回迁 + 无过渡态时零额外操作 + 失败打点继续 | Done（代码完成，待 CI） |
| TASK-5 | dlopen so + C ABI + IPC 转发 + 在装变更数据迁移（**SA 侧已改走 B 的 upgrade_user_dbs 核心**） | dl_operator/, IPC 命令, 根 BUILD.gn | AC-1.1~1.4 | TASK-1, TASK-2 | BMS 模拟调用 AssetUpdateAppId → 数据迁移成功 + query 以新 APPID 可查 | Done（代码完成，待 CI） |
| TASK-6 | 测试矩阵（全部 AC 用例） | module_test/, 设备端到端 | 全 AC | TASK-3~5 | VM 全通过 | Todo |
| TASK-7 | **合并对齐（2026-12-09，依据 spec-merged-draft v4）**：事件链移除/常量统一/B 核心接入/卸载血统过滤语义/R-13 安装回迁 | 多文件（见映射表） | R-1~R-13 | TASK-1~5 | 编译通过 + 各入口语义验证 | Done（代码完成，待 CI） |

## Task 详情

### TASK-1: Schema 演进

| 字段 | 内容 |
|------|------|
| 目标 | owner 表新增可空 `appIdentifier` 列（Bytes），DB_UPGRADE_VERSION V4→V5 |
| AC | AC-4.1~4.3 |
| 前置 | — |

**Steps：**
- [x] types.rs：新增 `pub const APP_IDENTIFIER: &str = "appIdentifier"` 列定义
- [x] types.rs：新增 `DB_UPGRADE_VERSION_V5: u32 = 5`，`DB_UPGRADE_VERSION` 改为 5
- [x] types.rs：COLUMN_INFO 末尾追加 `APP_IDENTIFIER` ColumnInfo（Bytes, not_null=false）
- [x] types.rs：新增 `UPGRADE_COLUMN_INFO_V5`（ALTER TABLE 用）
- [x] database.rs：process_db 升级链增加 `DB_UPGRADE_VERSION_V4 => upgrade(V5, V5列)` 分支
- [ ] 编译验证 + 新建库 schema 检查

---

### TASK-2: build_aad 扩展 + CallingInfo/BMS FFI

| 字段 | 内容 |
|------|------|
| 目标 | ①build_aad 末尾条件追加 appIdentifier ②CallingInfo 新增 app_identifier ③bms_wrapper 提取 appIdentifier |
| AC | R-1（spec 规则） |
| 前置 | TASK-1 |

**Steps：**
- [x] common.rs build_aad()：循环后追加 `if let Some(v) = attrs.get(APP_IDENTIFIER) { aad.extend("appIdentifier:"); aad.extend(to_hex(v)?); aad.push(b'_'); }`
- [x] calling_info.rs：新增 `pub app_identifier: Option<Vec<u8>>` 字段（Default None）
- [x] bms_wrapper.cpp GetHapProcessInfo：从 AssetGroupInfo.appIdentifier 提取到 ProcessInfo 新字段
- [ ] 编译验证

---

### TASK-3: 卸载事件 appIdentifier 叠加

| 字段 | 内容 |
|------|------|
| 目标 | keepData 路径 + IS_PERSISTENT 路径的 appIdentifier-AAD 升级 |
| AC | AC-2.1~2.4 |
| 前置 | TASK-1, TASK-2 |

**Steps：**
- [x] listener.rs retain_data_on_keepdata_uninstall：获取 appIdentifier → 对全量保留行执行 WrapData(AAD 叠加) → DB appIdentifier 列设值
- [x] listener.rs on_package_removed 基线路径：delete_data_by_owner 后，对 IS_PERSISTENT=true 存活行执行同上
- [x] keepdata_cache.rs KeepdataEntry：新增 app_identifier 字段
- [ ] 编译验证

---

### TASK-4: 自愈路径

| 字段 | 内容 |
|------|------|
| 目标 | Database::build() 时检测过渡态 → 匹配 → 回迁 |
| AC | AC-3.1~3.4 |
| 前置 | TASK-1, TASK-2 |

**Steps：**
- [x] database.rs process_db：版本升级后，执行 `COUNT(appIdentifier 非空) > 0` 查询
- [x] 有过渡态时：从 CallingInfo 获取 appIdentifier → 与 DB 行比对
- [x] 匹配且 appId 不同 → 调用 WrapData(旧 AAD 含 appIdentifier → 新 AAD) → 更新 OWNER + 清空 appIdentifier
- [x] 失败 → 打点 → 继续原操作
- [ ] 编译验证

---

### TASK-5: dlopen so + 在装变更

| 字段 | 内容 |
|------|------|
| 目标 | Asset 提供 .so（C ABI），BMS dlopen 调用，内部 IPC 转发到 Asset SA 执行在装 APPID 变更数据迁移 |
| AC | AC-1.1~1.4 |
| 前置 | TASK-1, TASK-2 |

**Steps：**
- [x] 新建 `interfaces/inner_kits/dl_operator/asset/` 目录
- [x] dl_operator/src/lib.rs：`#[no_mangle] pub extern "C" fn AssetUpdateAppId(new_appid, old_appids: *const AssetOldAppIdList, ...) -> i32`，内部 IPC 调 Asset SA
- [x] Asset SA：新增 IPC 命令处理（open db → 按 old_calling 限定查询 → 逐候选遍历 → WrapData 旧 AAD 解密 + NewAAD 加密 → 更新 OWNER/SECRET → 删旧key创新key）
- [x] dl_operator/BUILD.gn：ohos_rust_shared_library 目标（cdylib）
- [x] 根 BUILD.gn 注册新 target + bundle.json inner_kits 登记
- [ ] 编译验证

---

### TASK-7: 合并对齐（2026-12-09，依据 spec-merged-draft v4）

| 字段 | 内容 |
|------|------|
| 目标 | 重复项以 20261203184231 已测试实现为准的对齐改造 + 用户三项裁决落地 |
| AC | 合并 spec R-1~R-13 |
| 前置 | TASK-1~5 |

**Steps：**
- [x] 移除 PACKAGE_CHANGED 事件链（8100.json/listener/start_event/old_appid_upgrade/C++ 订阅，终裁：dlopen 唯一在装推送入口）
- [x] 常量去重：删 `PARAM_NAME_NEW_AAD`，统一 B 命名 `PARAM_NAME_APP_NEW_AAD`
- [x] dl 入口 SA 侧改走 B 核心 `upgrade_user_dbs`（删 A 版 migrate_appid_data/AppIdMigrationReport/update_app_id_inner）
- [x] 卸载语义演进：`on_package_removed` 入口**第一时间血统过滤** wrap（每行用自身 owner 的 key，DE+CE；2026-12-15 收紧为血统内行）
- [x] R-13 新增：PACKAGE_ADDED 安装事件回迁（8100.json + C++ HandlePackageAdded/FFI + start_event 分发 + lib.rs 驱动，复用 migrate_transitional_row）
- [x] OD-3（R-13 路径）：TransitionalKeyReport 旧 key 记账，DE+CE 双趟跑完才删（CE 未解锁保留）
- [ ] 编译验证

---

### TASK-6: 测试矩阵

| 字段 | 内容 |
|------|------|
| 目标 | 全 AC 用例覆盖 |
| AC | 全部 |
| 前置 | TASK-3~5 |

**VM 用例：**
| VM | 对应 AC | 步骤 |
|----|---------|------|
| VM-1 | AC-1.1~1.2 | 模拟 BMS 调用 AssetUpdateAppId → 走 B 核心 upgrade_user_dbs → 验证 query 新 APPID resolve 原数据 |
| VM-2 | AC-1.3 | 迁移期间其他应用 query 正常 |
| VM-3 | 合并 R-5 | 卸载事件（keepData 与否）→ **血统内**行（事件 appId + oldAppIds）APP_IDENTIFIER 非空 + AAD 附加（第一时间语义） |
| VM-4 | 合并 R-5 | 普通卸载 → 血统过滤 wrap 后基线删除照常（IS_PERSISTENT 行存活且带标记） |
| VM-5 | 合并 AC-4.1~4.3 | **PACKAGE_ADDED 重装**（appid 变化 + appIdentifier 一致）→ 回迁清标记 + OWNER 更新 + 数据 resolve |
| VM-6 | 合并 AC-4.3 | 重装但 appIdentifier 不一致 → 过渡态保持不动 |
| VM-7 | 合并 AC-4.5~4.6 | R-13 失败/事件丢失 → 首次访问 build 自愈兜底 → 失败不阻断 |
| VM-8 | AC-4.1~4.3（schema） | 老库升级 → ALTER TABLE 成功 + 新建库含列 |
| VM-9 | 合并 R-3（probe） | 新身份 query NotFound → probe → oldAppIds 命中行升级 → 重试返回数据（B 已测试路径回归） |
| VM-10 | 合并 R-8/R-10 | 迁移去重（删老留新）与软删除不复活（B 已测试路径回归） |
| VM-11 | OD-3 | R-13 回迁后旧 key 删除（全成功）；失败/CE 未解锁 → 旧 key 保留 |

## 执行原则

- **Spec 权威：** 实现与 AC/规则冲突时，停止并修订上游文档
- **基线零侵入：** appIdentifier 为空时 build_aad 输出不变（向后兼容）
- **测试先行：** 每个 Task 先确认失败测试再做实现
- **证据回填：** Task 完成当次会话回填追溯

## 代码范围映射

| Task ID | 计划文件 | 实际文件 | Commit | 验证状态 |
|---------|---------|---------|--------|----------|
| TASK-1 | types.rs, table.rs, database.rs | `db_operator/src/types.rs`（V5 列+版本） | 待回填 | 待 CI |
| TASK-2 | common.rs, calling_info.rs, bms_wrapper.cpp | `db_operator/src/common.rs`（build_aad 追加）、`common/src/calling_info.rs`、`os_dependency/src/bms_wrapper.cpp` | 待回填 | 待 CI |
| TASK-3 | listener.rs, keepdata_cache.rs | `core_service/src/common_event/listener.rs`（wrap 三函数 + 入口调用）、`db_operator/src/keepdata_cache.rs` | 待回填 | 待 CI |
| TASK-4 | database.rs | `db_operator/src/database.rs`（self_heal_appid + MIGRATION_FN）、`core_service/src/lib.rs`（注册+回调） | 待回填 | 待 CI |
| TASK-5 | dl_operator/, IPC, BUILD.gn | `interfaces/inner_kits/dl_operator/asset/`（C ABI+IPC）、`core_service/src/stub.rs`+`lib.rs`（IPC+驱动）、根 BUILD.gn + bundle.json | 待回填 | 待 CI |
| TASK-6 | 测试用例 | 待写（VM-1~11 矩阵） | 待回填 | 未开始 |
| TASK-7 | 合并对齐多文件 | `old_appid_upgrade.rs`（pub 化）、`plugin_interface.rs`（常量统一）、事件链 6 文件移除、`sa_profile/8100.json`、`system_event_wrapper.cpp/.h`（PACKAGE_ADDED）、`start_event.rs`/`listener.rs`（R-13 链路）、`lib.rs`（B 核心接入 + R-13 驱动 + OD-3 记账） | 待回填 | 待 CI |
