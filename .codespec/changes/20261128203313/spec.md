# 特性规格

> 固化用户可见行为和验收标准。

> **THEN 边界：** 本特性无新增对外 API。可观察表面为：①既有 `@ohos.security.asset` 公共 API（query/add）在 APPID 变更/卸载保留/重装后的返回值与数据可用性；②数据库 schema 变更（appIdentifier 字段）；③系统行为（卸载事件处理中的数据升级、自愈路径的数据库打开触发）。

## 概述

| 属性 | 值 |
|------|-----|
| 特性名称 | Asset 应用身份变更（APPID 迁移）适配 |
| 特性编号 | 20261128203313 |
| 优先级 | 待确认 |
| 目标版本 | OpenHarmony 7.1 |
| SIG 归属 | 安全（Asset 子系统） |
| 状态 | Approved（yin yaode，2026-11-24） |
| 复杂度 | 复杂 |

## 本次变更范围（Delta）

| 类型 | 内容 | 说明 |
|------|------|------|
| ADDED | **BMS dlopen 调用接口（场景一）**：Asset 提供一个 .so，BMS dlopen 调用，内部通过 IPC 转发到 Asset SA 处理 APPID 变更 | 在装应用身份变更的入口 |
| ADDED | **卸载时 appIdentifier-AAD 升级**：卸载（keepData 或 IS_PERSISTENT 保留）时，将保留数据升级为 appIdentifier 作为 AAD 的加密保护 | 为重装后可能的 APPID 变化做准备 |
| ADDED | **重装/自愈回迁**：应用以新 APPID 访问时，Database::build() 检测 appIdentifier 非空条目 → 调用闭源模块回迁为新 APPID-AAD → 清空 appIdentifier 字段 | 数据恢复正常可用 |
| ADDED | **数据库 schema 变更**：owner 表新增可空 `appIdentifier` 字段（ALTER TABLE，DB_UPGRADE_VERSION +1） | 标记数据处于过渡态 |
| MODIFIED | **keepdata.cache**：条目新增 appIdentifier 字段 | 交叉需求 20260916754428 的顺便修复 |
| REMOVED | 无 | — |

## 核心术语定义

| 术语 | 定义 |
|------|------|
| **APPID** | BMS 分配的应用唯一身份标识（格式：`B{bundleName}_{签名哈希}`）。变更后旧 APPID 关联的数据无法被新 APPID 的应用访问 |
| **appIdentifier** | BMS 提供的稳定应用标识（`want` 参数 `appIdentifier`，BMS bundle_common_event_mgr.cpp:327/L710）。同一应用签名不变则 appIdentifier 不变 |
| **AAD** | Additional Authenticated Data，AES-GCM 加密的附加认证数据。当前由 `build_aad()`（common.rs:198）从数据库字段构建，含 OWNER（含 APPID） |
| **appIdentifier-AAD** | 以 appIdentifier 替代 OWNER（含 APPID）作为 AAD 的加密保护状态。用于卸载保留期间的数据过渡 |
| **过渡态** | 数据库中 `appIdentifier` 字段非空的行——表示该数据已升级为 appIdentifier-AAD，等待重装后回迁 |
| **开调闭** | Asset 开源模块通过 `AssetPlugin::process_event(EventType::WrapData, ...)` 调用闭源插件（upgrade_operator.rs:273 同款模式） |
| **dlopen so** | Asset 编译产出的动态库，导出 C ABI 函数供 BMS dlopen 调用。内部通过 IPC 转发请求到 Asset SA |

## 用户故事

### US-1: 在装应用 APPID 变更数据迁移

**作为**设备用户,
**我想要**在装应用的 APPID 发生变更时，已存储的关键资产自动迁移到新 APPID,
**以便**应用无感知地继续访问原有数据.

**正常流程：**

1. 应用 A（APPID=old）已有关键资产存储
2. BMS 触发 APPID 变更（如签名更新）→ BMS dlopen Asset 的 so，传入 new_appid + 候选 old_appid 列表（BMS 无法唯一确定老 APPID）
3. so 内部 IPC 调用 Asset SA → Asset SA 执行数据迁移
4. 应用 A（APPID=new）调用 query → 返回原有数据

| AC编号 | 验收标准 | 可观察表面 | 类型 | 关联Story |
|--------|----------|--------------|------|-----------|
| AC-1.1 | WHEN BMS 调用 Asset 的 APPID 变更接口（new_appid + 候选 old_appid 列表） THEN Asset 逐个候选尝试，将该候选名下的 DE/CE 数据迁移到 new_appid 的加密保护下（AAD 变更 + OWNER 字段更新 + 密钥重建），无数据的候选为 no-op | 迁移后 query（新 APPID）resolve 原数据 | 正常 | US-1 |
| AC-1.2 | WHEN APPID 变更迁移完成后 THEN 应用以新 APPID query 能查到原有数据（secret 一致） | Public API query 返回值 | 正常 | US-1 |
| AC-1.3 | WHEN APPID 变更迁移中 THEN 不影响其他应用的数据（隔离不降级） | 其他应用 query 正常 | 异常 | US-1 |
| AC-1.4 | WHEN 迁移失败 THEN Asset SA 正常运行，记录打点，数据保持老 APPID 状态（不自愈则下次 build 再试） | hilog 打点 + query 行为 | 异常 | US-1 |

### US-2: 卸载保留数据升级为 appIdentifier-AAD

**作为**设备用户,
**我想要**卸载保留（keepData / IS_PERSISTENT）时，数据自动升级为 appIdentifier-AAD,
**以便**重装后即使 APPID 变化也能恢复数据.

**正常流程：**

1. 应用 A（APPID=old）有关键资产
2. 卸载 A（keepData=true 或 IS_PERSISTENT=true 数据保留）
3. Asset 从卸载事件 want 获取 appIdentifier
4. 调用闭源模块将保留数据升级为 appIdentifier-AAD
5. 数据库中对应行的 appIdentifier 字段设为非空（标记过渡态）
6. keepdata.cache 条目同时记录 appIdentifier

| AC编号 | 验收标准 | 可观察表面 | 类型 | 关联Story |
|--------|----------|--------------|------|-----------|
| AC-2.1 | WHEN 卸载事件到达（keepData 与否均含） THEN Asset 对 `Hap_{bundle}_{index}` DE+CE 中 **owner 属于身份血统（事件 appId + 事件 oldAppIds）的行**（每行用自身 owner 的 key）升级为 appIdentifier-AAD 并设过渡态标记（2026-12-15 语义演进：入口血统过滤） | 血统内行 appIdentifier 字段非空，血统外行不动 | 正常 | US-2 |
| AC-2.2 | WHEN 卸载（非 keepData 且存在 IS_PERSISTENT 行） THEN 血统过滤 wrap 后基线删除照常执行，IS_PERSISTENT 幸存行保留过渡态标记 | 数据库 appIdentifier 字段非空（仅 persistent 行存活） | 正常 | US-2 |
| AC-2.3 | WHEN 升级失败 THEN Asset SA 正常运行，卸载事件处理不中断，打点记录 | hilog 打点 | 异常 | US-2 |
| AC-2.4 | WHEN keepData 卸载 THEN keepdata.cache 条目同时记录 appIdentifier | keepdata.cache 内容 | 正常 | US-2 |

### US-3: 重装/自愈回迁

**作为**设备用户,
**我想要**应用以新 APPID 重装后，过渡态数据自动回迁为新 APPID-AAD,
**以便**数据恢复正常可用.

**正常流程：**

1. 应用 A 曾以 APPID=old 卸载保留（数据处于 appIdentifier-AAD 过渡态）
2. 应用 A 重装（可能 APPID=new）
3. 应用调用 query/add → 触发 Database::build()
4. build() 检测 appIdentifier 非空条目 > 0 → 尝试回迁（调用闭源模块将 appIdentifier-AAD → 新 APPID-AAD）
5. 回迁成功 → 清空 appIdentifier 字段 → 继续原操作
6. 回迁失败 → 打点 → 继续原操作（数据库正常打开）

| AC编号 | 验收标准 | 可观察表面 | 类型 | 关联Story |
|--------|----------|--------------|------|-----------|
| AC-3.1 | WHEN 应用以新 APPID 访问且数据库有 appIdentifier 非空条目 THEN Database::build() 触发回迁（appIdentifier-AAD → 新APPID-AAD），成功后清空字段 | query resolve 原数据 + appIdentifier 字段清空 | 正常 | US-3 |
| AC-3.2 | WHEN 回迁失败 THEN 数据库正常打开，原操作正常执行（不阻断），打点记录 | hilog 打点 + query 行为 | 异常 | US-3 |
| AC-3.3 | WHEN 自愈触发 THEN 仅增加一次 COUNT 查询（appIdentifier 非空条数 > 0），性能影响可控 | 操作耗时无明显劣化 | 边界 | US-3 |
| AC-3.4 | WHEN 数据库无过渡态条目（appIdentifier 全空） THEN 自愈路径不做任何额外操作 | 无额外日志/耗时 | 边界 | US-3 |

### US-4: 数据库 schema 演进

| AC编号 | 验收标准 | 可观察表面 | 类型 | 关联Story |
|--------|----------|--------------|------|-----------|
| AC-4.1 | WHEN 数据库升级 THEN owner 表新增可空 `appIdentifier` 列（ALTER TABLE），DB_UPGRADE_VERSION +1 | 设备侧数据库 schema 检查 | 正常 | US-4 |
| AC-4.2 | WHEN 老版本数据库升级到新版本 THEN 已有数据 appIdentifier 全为空（默认值），不做数据迁移 | query 老数据正常（无过渡态） | 兼容 | US-4 |
| AC-4.3 | WHEN 新创建数据库 THEN 表结构包含 appIdentifier 列 | 新建库 schema 检查 | 正常 | US-4 |

## 验收追溯

| AC | 关联规则 | 可观察表面 |
|----|----------|--------------|
| AC-1.1 | R-1, R-2 | Public API + IPC |
| AC-1.2 | R-1 | Public API query 返回值 |
| AC-1.3 | R-6 | Public API |
| AC-1.4 | R-7 | hilog |
| AC-2.1 | R-3 | 数据库字段 |
| AC-2.2 | R-3 | 数据库字段 |
| AC-2.3 | R-7 | hilog |
| AC-2.4 | R-8 | keepdata.cache |
| AC-3.1 | R-4, R-5 | Public API + 数据库字段 |
| AC-3.2 | R-7 | hilog + Public API |
| AC-3.3 | R-5 | 操作耗时 |
| AC-3.4 | R-5 | 无额外行为 |
| AC-4.1 | R-9 | schema |
| AC-4.2 | R-9 | query |
| AC-4.3 | R-9 | schema |

## 规则定义

| 规则ID | 类型 | 触发条件 | 预期行为 | 边界/约束 | 关联AC |
|--------|------|----------|----------|-----------|--------|
| R-1 | 行为 | BMS 通过 dlopen so 调用 Asset 的 APPID 变更接口 | Asset SA 执行：逐个候选 old_appid 获取全部数据（查询限定 OWNER+OWNER_TYPE，无数据即跳过） → 调用闭源模块以 new_appid 的 AAD 重新加密（`PARAM_NAME_AAD` 旧 AAD 解密 + `PARAM_NAME_NEW_AAD` 新 AAD 加密） → 更新 OWNER 字段 → 重建 HUKS 密钥（老删新建） → 清除 appIdentifier（若有） | IPC 接口仅处理场景一（在装变更）；卸载场景走事件驱动；单候选失败不中断其余候选（best-effort） | AC-1.1, AC-1.2 |
| R-2 | 行为 | dlopen so 接口被 BMS 调用 | so 内部通过 IPC 调用 Asset SA；SA 未启动时自动拉起 | so 导出 C ABI 函数 `AssetUpdateAppId(new_appid, old_appids: *const AssetOldAppIdList, user_id, bundle_name, app_index)`（列表与长度封装为 `AssetOldAppIdList` 结构体）；BMS 传入 new_appid、候选 old_appid 列表、user_id、bundleName、appIndex | AC-1.1 |
| R-3 | 行为 | 卸载事件（PACKAGE_REMOVED，keepData 与非 keepData 均含） | **入口第一时间血统过滤升级**：`Hap_{bundle}_{index}` DE+CE 中 **owner 属于身份血统（事件 appId + 事件 oldAppIds）的行**（每行用自身 owner 的 key 同 key 换 AAD）升级为 appIdentifier-AAD 并设过渡态标记（`build_appid_aad` 显式构造、已标记行幂等跳过；血统外行不动，2026-12-15 语义演进）；**DE/CE 逐库升级锁**（R-14）；其余卸载流程不变（keepData 保留 / 基线删除照常）；群组库不涉及。实现于 `appid_migration.rs` 模块 | A |
| R-4 | 行为 | 重装/自愈回迁 | appIdentifier 匹配的行**全部回迁**（**不论 appId 是否变化**——安装必须去 appIdentifier 标记，2026-12-09 修正）；不匹配的行放着不动；owner 未变化时新旧 key 同 alias 不做记账删除 | A（修正） |
| R-5 | 行为 | Database::build() 自愈路径 | 先 COUNT 查询（appIdentifier 非空条数 > 0）→ 仅 > 0 时执行回迁 → 无论成败继续 → 失败时打点 | COUNT 查询为单条 SQL，不影响无过渡态的数据库；不做重试阻断 | AC-3.1~3.4 |
| R-6 | 行为 | APPID 变更/数据迁移过程 | 仅影响目标应用的数据；其他应用数据隔离不变 | 数据库按 bundleName 索引（Q-12），不同应用不同库 | AC-1.3 |
| R-7 | 行为 | 任何升级/回迁/迁移失败 | Asset SA 正常运行，事件处理/查询不中断，打点记录（hisysevent） | 不设自动重试；自愈路径下次 build 时自然重试 | AC-1.4, AC-2.3, AC-3.2 |
| R-8 | 行为 | keepData 卸载时写 keepdata.cache | 条目新增 appIdentifier 字段（与 owner 表字段一致） | 交叉需求 20260916754428 顺便修复 | AC-2.4 |
| R-9 | 行为 | 数据库 schema 演进 | ALTER TABLE owner 表新增 `appIdentifier` 列（可空，Bytes）；DB_UPGRADE_VERSION +1（V4→V5） | 参考既有 ALTER TABLE 机制（table.rs:337 upgrade）；已有数据 appIdentifier 为空 | AC-4.1~4.3 |

## 密钥状态验收 oracle

| 迁移/回迁操作后 | HUKS 密钥期望状态 | 说明 |
|----------------|------------------|------|
| 在装 APPID 变迁 | 老密钥删除，新密钥（基于新 CallingInfo）创建 | Q-8 |
| 重装/自愈回迁 | 旧 owner key 解密 → 新 owner key 加密（alias 随 owner 派生，**必须换**）；旧 key 保守保留（OD-3） | A（修正） |
| 重装/自愈回迁 | 旧 owner key 解密 → 新 owner key 加密（alias 随 owner 派生，**必须换**）；旧 key 保守保留（OD-3） | A（修正） |

## API 变更分析

> 本变更无新增/变更/废弃 Public API。场景一的新接口为**系统内部接口**（BMS dlopen so），非 d.ts 声明。

### 新增 API

无 Public API 变更。新增系统内部能力：Asset 提供的 .so（C ABI），由 BMS dlopen 调用。

### API 与错误码事实

| 事实项 | 事实类型 | 精确数值 | 触发条件 | 对外行为 | 事实来源 | 关联 AC |
|--------|----------|----------|----------|----------|----------|---------|
| Asset query NotFound | Existing Error Code | 24000002 | 迁移失败后 query | reject | `frameworks/asset/definition/src/lib.rs:204` | AC-1.4 |
| WrapData 调用 | Existing Plugin Interface | EventType::WrapData | 闭源 AAD 变更 | 密文返回 | `plugin_interface.rs:65` | R-1, R-3, R-4 |

## 兼容性声明

- **已有 API 行为变更:** 否。全部 Public API 签名/权限/错误码不变。
- **数据库 schema 变更:** 是（owner 表新增可空 `appIdentifier` 列，DB_UPGRADE_VERSION V4→V5）。
- **keepdata.cache 格式变更:** 是（条目新增 appIdentifier 字段，与上一需求 20260916754428 联动）。
- **升级兼容:** ALTER TABLE + 既有 DB_UPGRADE_VERSION 机制；已有数据 appIdentifier 为空。
- **群组数据:** 不涉及（群组 AAD 用 developerId+groupId，非 APPID）。

## 架构约束

| 关键约束 | 约束说明 | 影响 AC |
|----------|----------|---------|
| 查询热路径零改动（自愈除外） | query/add/update/remove 业务路径仅新增 Database::build() 中一次 COUNT 查询；无过渡态时零额外开销 | AC-3.3, AC-3.4 |
| dlopen so 仅做 IPC 转发 | so 不直接操作数据库（进程安全）；所有数据操作在 Asset SA 进程内完成 | R-2 |
| 开调闭通过 process_event | AAD 变更统一走 EventType::WrapData 的 process_event 接口（参考 upgrade_operator.rs:273 模式） | R-1, R-3, R-4 |
| 库名不变 | Hap_{bundleName}_{appIndex}.db 不因 APPID 变更而改名（Q-12） | R-1, R-6 |
| 闭源模块原子性 | WrapData 调用内部由闭源保证原子性（成功返回新密文或失败不改变原数据） | R-1, R-3, R-4 |

## 审批确认记录（Spec 评审结论）

> 评审项已于 2026-11-24 由 Owner（yin yaode）逐项确认；**Spec 已批准。**

| # | 确认项 | 结论 | 状态 |
|---|--------|------|------|
| C-1 | dlopen so 的 C ABI 符号名与参数 | `AssetUpdateAppId(new_appid, old_appids, user_id, bundle_name, app_index)`；原 old_appid 单值参数已于 2026-12-01 变更为候选列表（BMS 无法唯一确定老 APPID） | ✅ 已确认（2026-12-01 契约变更） |
| C-2 | AAD 构建方式 | **appIdentifier 叠加到原有 AAD（不替换 OWNER）**；重装时新 app 的 appIdentifier 与数据库一致且 appId 不同 → 升级为新 appId 的 AAD（去掉 appIdentifier） | ✅ 已确认 |
| C-3 | CE 数据库路径 | 相同逻辑（同一个闭源调用覆盖 DE+CE） | ✅ 已确认 |
| C-4 | 目标版本与优先级 | OpenHarmony 7.1 / 优先级随需求号后补 | ✅ 已确认 |
