# 特性规格（合并草案 v2）：Asset 应用身份变更数据迁移

> spec_schema: ohos-sdd/v1（DRAFT——合并 `20261128203313` 与 `20261203184231` 两份 spec，待 Owner 评审定稿）

> **合并原则（2026-12-09 用户裁决）**：所有重复项**以 20261203184231 的实现为准**（其实现均已测试验证，参照 security_asset_2775 工作副本）。

> **入口裁决（2026-12-09 用户终裁，修正前版）**：**dlopen 保留**（在装变更唯一推送入口，调用更保险）；**PACKAGE_CHANGED 公共事件监听去除**（与 dlopen 承担相同效用）；**NotFound probe 保留**（存量数据兜底，效用不同）。最终两入口：dlopen（推，在装变更）+ probe（拉，存量兜底）。

> **合并动机**：两份 spec 解决同一问题（换签名 appId 变化 → 旧数据不可访问），存在 9 处重复。B（20261203184231）的实现已测试，重复部分以其为基准；A（draft-20261120）仅保留 B 未覆盖的独有能力（appIdentifier 过渡态 / 自愈 / schema V5 / keepdata.cache）。

## 概述

| 属性 | 值 |
|------|-----|
| 特性名称 | Asset 应用身份变更（APPID 迁移）数据升级（合并版） |
| 特性编号 | 20261128203313-migration（正式需求号） |
| 合并来源 | 20261128203313（Approved 2026-11-24）+ 20261203184231（implementing，**实现已测试**） |
| 优先级 | 待确认 |
| 目标版本 | OpenHarmony 7.1 |
| SIG 归属 | 安全（Asset 子系统） |
| 状态 | **implementing（合并版，入口终裁已定）** |

## 总体架构（合并后，B 为基准）

```
                    ┌────────────────────────────────────────┐
  入口一（推，A 已决 │  统一迁移核心（以 B 已测试实现为基准）    │
  保留，唯一在装入口）│  · unwrap_data：逐行 WrapData           │
  BMS dlopen so ──►  │    AAD 旧→NewAAD（B 实现为基准）        │
  （AssetUpdateAppId │  · update_row_in_db：按行落盘            │
   + 候选列表）       │  · 去重/软删除（删老留新，B R-10）      │
                    │  · 幂等 + best-effort + 打点             │
  入口二（拉/兜底，B）│  · oldAppIds 判定（match_old_app_ids）   │
  接口 NotFound      │  · 迁移后重试本次请求（对调用者透明）     │
  probe ──────────►  └────────────────────────────────────────┘

  ~~入口：PACKAGE_CHANGED 事件监听（B R-1/R-2）~~ 已按 2026-12-09
  终裁去除（与 dlopen 同效用，dlopen 调用更保险）。

  卸载线 + 重装回迁线（A 独有，B 不覆盖）：
  keepData/IS_PERSISTENT 卸载 → 第一时间血统过滤（事件 appId + oldAppIds）同 key 升级 appIdentifier-AAD（过渡态）
  重装回迁（过渡态 → 新 APPID-AAD）双触发：
    ① PACKAGE_ADDED 安装事件（R-13，装上即迁）
    ② Database::build 自愈（R-6/R-7，首次访问兜底）
```

## 本次变更范围（Delta）

| 类型 | 内容 | 来源 | 重复裁决 |
|------|------|------|---------|
| REMOVED | ~~PACKAGE_CHANGED 事件订阅~~（运行时订阅 + sa_profile 按需拉起） | B | **终裁去除**（与 dlopen 同效用，dlopen 调用更保险；已进仓的事件链需移除） |
| ADDED | 四接口 NotFound probe + 透明重试（存量兜底） | B | **B 为准** |
| ADDED | 统一迁移核心（unwrap_data / update_row_in_db / 去重 / 并发防重） | B | **B 为准** |
| ADDED | 卸载时 appIdentifier-AAD 升级（第一时间血统过滤，同 key） | A | A 独有，保留 |
| ADDED | PACKAGE_ADDED 安装事件触发回迁（过渡态 → 新 APPID-AAD，R-13） | A | A 独有，新增 |
| ADDED | 重装自愈回迁（Database::build 检测过渡态） | A | A 独有，保留（WrapData 参数对齐 B） |
| ADDED | schema V5：owner 表新增可空 `appIdentifier` 列 | A | A 独有，保留 |
| MODIFIED | keepdata.cache 条目新增 appIdentifier 字段 | A | A 独有，保留 |
| ADDED | dlopen so C ABI `AssetUpdateAppId`（候选列表契约，在装变更唯一推送入口） | A | **已决保留**（事件监听终裁去除，dlopen 更保险；与 probe 并存由幂等+去重保证安全） |

## 核心术语定义

| 术语 | 定义 | 来源 |
|------|------|------|
| **APPID** | BMS 分配的应用唯一身份标识（`B{bundleName}_{签名哈希}`） | 共有 |
| **appIdentifier** | BMS 稳定应用标识（want 参数）。同应用签名不变则不变 | A |
| **oldAppIds** | BMS `GetBundleInfoV9`（`match_old_app_ids`，B 已测试）提供的历史 appId 集合 | 共有（**以 B 为准**） |
| **过渡态** | `appIdentifier` 列非空的行——已升级为 appIdentifier-AAD，等待重装回迁 | A |
| **软删除** | 用户已删的行——不得被迁移复活 | B |
| **NewAAD** | WrapData 新 AAD 承载参数，常量 **`PARAM_NAME_APP_NEW_AAD`**（值 `"NewAAD"`，plugin 侧同版本支持）——**以 B 命名为准** | 共有（**以 B 为准**） |

## 用户故事与验收标准

### US-1: 在装 APPID 变更数据迁移（dlopen 唯一推送入口，事件终裁去除）

| AC | 验收标准 | 来源 |
|----|----------|------|
| AC-1.1 | WHEN BMS dlopen 调用 `AssetUpdateAppId(new_appid, old_appids, user_id, bundle_name, app_index)`（候选列表） THEN 逐个候选尝试触发迁移（无数据 no-op，单候选失败不中断） | A |
| AC-1.2 | WHEN 迁移执行 THEN 按 bundleName+appIndex 定位 `Hap_{bundle}_{index}` DE/CE 库，对 owner ≠ 当前 owner 且**命中 oldAppIds** 的行升级（含去重 R-8） | 共有 |
| AC-1.3 | WHEN 迁移完成 THEN 新 APPID query 返回原数据（secret 一致，OWNER 列更新，新 owner 密钥可解密） | 共有 |
| AC-1.4 | WHEN 迁移失败 THEN 单行失败记日志继续、保留原行；无半写（按行事务）；重复触发安全（幂等：owner==new_owner 跳过） | B |
| AC-1.5 | WHEN 迁移中 THEN 其他应用数据隔离不变 | 共有 |

### US-2: 接口 NotFound 自动升级（B 为准）

| AC | 验收标准 | 来源 |
|----|----------|------|
| AC-2.1 | `query/pre_query/remove/update` 返回 NotFound（add 在插入前 is_data_exists=false 分支触发）→ 去 owner 条件 probe → 命中"非本次 owner 且命中 oldAppIds"的行 → 升级（仅命中行）→ 升级后重试本次请求 | B |
| AC-2.2 | 迁移成功 → 当前 calling_info 重试一次；迁移失败但 owner 匹配 → 旧 owner fallback 重试一次；probe 无命中 → 返回原错误 | B |
| AC-2.3 | post_query 查证不可能返回 NotFound，不接入；batch_* 本期不接入 | B |

### US-3: 卸载事件第一时间血统过滤升级为过渡态（A 独有，2026-12-15 语义修订）

AC：WHEN 卸载事件到达（keepData 与否）THEN **入口处第一时间**对 `Hap_{bundle}_{index}` DE+CE 中 owner 属于身份血统（事件 appId + 事件 oldAppIds）的行（每行用自身 owner 的 key）同 key 升级 appIdentifier-AAD 并设标记，血统外行不动；其余卸载流程（keepData 保留/基线删除/打点）不变；失败 best-effort 不阻断。

### US-4: 重装回迁（A 独有，双触发：安装事件 + build 自愈）

| AC | 验收标准 | 来源 |
|----|----------|------|
| AC-4.1 | WHEN PACKAGE_ADDED 事件到达且该 bundle 在 DE 或 CE 下存在数据库 THEN 对库内 appIdentifier 参与 AAD 的行（过渡态）执行回迁判定 | A（R-13 新增） |
| AC-4.2 | WHEN 判定：事件 appIdentifier 与行 APP_IDENTIFIER 列值**一致** THEN 回迁该行（去掉 appIdentifier 的 AAD + OWNER 更新为当前 appid owner + 新 key），成功后清空标记。**不论 appid 是否变化都回迁**——安装必须去掉 appIdentifier 标记（2026-12-09 语义修正） | A（R-13 修正） |
| AC-4.3 | WHEN 判定不一致（appIdentifier 不匹配）THEN 保持过渡态不升级（放着不动） | A（R-13 新增） |
| AC-4.4 | WHEN appid 未变化 THEN **同样回迁去标记归一**（此时新旧 key 同 alias，不做旧 key 记账删除） | A（R-13 修正） |
| AC-4.5 | WHEN 应用首次访问触发 Database::build 且库内有匹配过渡态条目 THEN 自愈回迁（兜底入口，事件丢失/失败时生效） | A（原 R-6/R-7） |
| AC-4.6 | WHEN 任一回迁失败 THEN 不阻断（安装事件处理/数据库打开原样继续），打点记录，下次触发自然重试 | A |

### US-5: 去重与软删除（B 为准）

AC 同 B 原 AC（R-10 全规则）：删老留新（delete_rows_by_ids 批量）、多历史 appId 仅保留首个迁移行、软删除不复活。

### US-6: schema 演进（A 独有）

AC 同 A 原 AC-4.1~4.3。

## 规则定义（合并后 R 集，重复项以 B 为准）

| 规则ID | 类型 | 触发条件 | 预期行为 | 来源 |
|--------|------|----------|----------|------|
| R-1 | 行为 | 任意入口触发迁移 | **统一迁移核心 = B 已测试实现**：`unwrap_data` 逐行 WrapData（旧 AAD 解密 + `PARAM_NAME_APP_NEW_AAD` 新 AAD 加密，密钥按 B 属性组实现）→ `update_row_in_db` 按行落盘 → OWNER 更新 → 清 appIdentifier（若有）→ 去重/软删除（R-8）。**行选择排除 `APP_IDENTIFIER` 非空的过渡态行**（归 R-13/自愈线独占） | **B 为准** |
| R-2 | 行为 | ~~PACKAGE_CHANGED 事件~~ | **终裁去除**（与 dlopen 同效用）：已进仓的事件链（on_package_changed_ffi / EventCallback 注册 / start_event.rs PACKAGE_CHANGED / C++ 订阅侧 / sa_profile 触发项）需移除 | ~~B~~（去除） |
| R-3 | 行为 | 接口 NotFound | 去 owner probe → oldAppIds 命中行升级 → 五接口统一重试语义 | B |
| R-4 | 行为 | oldAppIds 获取 | **两个等价来源**：①dlopen 入口——BMS 直传候选列表（**提供时直接用于行过滤，免 `match_old_app_ids` 的 BMS IPC**，2026-12-09 优化）；②probe 入口——BMS `GetBundleInfoV9`（`match_old_app_ids`，已测试）。迁移/清理判定必须命中 oldAppIds | **B 为准**（来源并存） |
| R-5 | 行为 | 卸载事件（PACKAGE_REMOVED，keepData 与非 keepData 均含） | **第一时间血统过滤升级**：`Hap_{bundle}_{index}` DE+CE 中 **owner 属于身份血统（事件 appId + 事件 oldAppIds）的行**（每行用自身 owner 的 key 同 key 换 AAD）升级为 appIdentifier-AAD 并设过渡态标记（`build_appid_aad` 显式构造、已标记行幂等跳过；血统外行不动，2026-12-15 语义演进）；**DE/CE 逐库升级锁**（R-14）；其余卸载流程不变（keepData 保留 / 基线删除照常）；群组库不涉及。实现于 `appid_migration.rs` 模块 | A |
| R-6 | 行为 | Database::build 且有过渡态条目 | COUNT > 0 才回迁；回迁复用 B 的 `prepare_keys` **密钥对缓存**（(owner, 属性组) 键控）与 `migrate_row` **原子冲突语义**（R-14）；成败均不阻断；无升级锁（与 wrap 时序不相交、与 R-13 同向双迁等价幂等、与 B 核心行集不相交——良性） | A |
| R-7 | 行为 | 任何失败 | 单行失败记日志继续、保留原行、打点；不自动重试（下次触发自然重试）；按行事务无半写 | 共有（**以 B 实测语义为准**） |
| R-8 | 行为 | 迁移中遇同 (alias, owner_type) 或软删除 | 删老留新；软删除不复活（US-5 全规则，B 已测试） | **B 为准** |
| R-9 | 行为 | schema 演进 | ALTER TABLE 新增 appIdentifier 可空列，V4→V5 | A |
| R-10 | 行为 | keepData 卸载写 cache | 条目含 appIdentifier | A |
| R-11 | 行为 | 并发 | owner 分类一次完成；密钥对按 owner-属性组缓存、plugin 单次加载；快照未命中后实时复查 `(new_owner, alias)` 占用 | B |
| R-12 | 行为 | dlopen so 被调用 | IPC 转发至 SA 走统一迁移核心（**在装变更唯一推送入口**）；**调用方校验**：仅 BMS——tokenType 为 native（SA）型 + native token 进程名 == BMS 进程名（**本地 IPC/access_token 均不携带调用方 SA id，以进程名为最强身份锚定**，2026-12-10 定稿）；**候选列表直传核心**（`upgrade_user_dbs` 收 `Option<&[String]>`，提供时行过滤直接用、省一次 BMS IPC）；**dl/probe 入口不触碰过渡态行**——B 核心行选择过滤 `APP_IDENTIFIER` 非空行；与 probe 入口并存（幂等 + 去重消化重复触发） | A（**已决保留**；校验/直传/过滤 2026-12-09~10） |
| R-13 | 行为 | 监听 `usual.event.PACKAGE_ADDED`（应用安装）事件，且该 bundle（bundleName+appIndex）在 DE（`Hap_{bundle}_{index}`）或 CE（`enc_...`）下存在数据库 | 对库内 **appIdentifier 参与 AAD 的行**（APP_IDENTIFIER 列非空的过渡态行）升级为**不参与 AAD** 的正常态。**判定**：事件携带的 appIdentifier 与行 APP_IDENTIFIER 列存储值**一致 → 回迁（不论 appid 是否变化——安装必须去 appIdentifier 标记）**；**不一致 → 保持过渡态不升级**。appid 未变化时新旧 key 同 alias，不做旧 key 记账删除。回迁实现（`appid_migration.rs` 模块）：B 的 `prepare_keys` 密钥对缓存 + `migrate_row` 原子冲突语义（R-14）+ **DE/CE 逐库升级锁**（R-14）。事件链：C++ 订阅（sa_profile 按需拉起 + 运行时订阅）→ Rust FFI | A（2026-12-09 语义修正：不论 appid 一致都升级） |
| R-14 | 行为 | **并发与冲突保障（全迁移路径总则，2026-12-09 补）** | ①**升级锁**：所有迁移驱动（B 核心 / 卸载 wrap / R-13 安装回迁）持有同一把 `DB_UPGRADE_LOCKS`（(user_id, db_name) 键控——同库串行、异库并行，B 原生设计，开库成功后加锁）；自愈不持锁（R-6 良性论证）。②**原子冲突落盘**：迁移落盘统一走 `migrate_row`（db 层单事务：唯一性检查 + 更新/删除）——新 owner 下同 (owner, owner_type, alias) 键被占 → **删老留新**；软删除过渡行 → **物理删除不复活**（B 冲突规则，spec R-8/R-10）；并发 add 同键竞态由事务覆盖。③wrap 路径不改 owner，无唯一键冲突，行级条件 update。④`NewOwnerAliases` 预扫描不引入（B 的批量性能优化，正确性由 ② 独立保证，过渡态行数有限）。⑤db 层 `db_lock.mtx` 连接锁为既有基线 | 合并（2026-12-09） |

## 密钥状态验收 oracle（以 B 实测为准）

| 操作 | HUKS 密钥期望状态 | 说明 |
|------|------------------|------|
| probe 入口升级（B） | 以 B `unwrap_data` 实测行为为准（属性组密钥对） | **B 为准** |
| dlopen 入口 | 同核心，同 B 行为 | **已决保留**（唯一在装推送入口） |
| 卸载升级 appIdentifier-AAD（A） | 同 key（owner 未变，仅 AAD 变更；每行用自身 owner 的 key） | A 独有 |
| 重装回迁（事件/build 双触发，A） | 旧 owner key 解密 → 新 owner key 加密（alias 随 owner 派生，必须换）；旧 key 保守保留 | A 独有 |

## 边界与约束（合并，以 B 为准）

| 场景 | 约束 | 来源 |
|------|------|------|
| 群组（HapGroup / Tag::GroupId） | 不参与（密钥/AAD 随群组不随 appId） | 共有 |
| Native 调用者 | 不参与 | B |
| 克隆应用（appIndex 1~100） | oldAppIds 按 bundleName 一致；库按 appIndex 独立 | B |
| CE 设备未解锁 | get_db_key 失败跳过 CE 仅记日志（解锁后补偿 backlog） | B |
| batch_* / post_query | 本期不接入 | B |
| 敏感信息 | 日志不打 secret/authToken/密文 | 共有 |
| 库名 | `Hap_{bundleName}_{appIndex}.db` 不因 APPID 变更改名 | 共有 |

## 对现有 A 实现的对齐清单（重复部分需替换/改造）

> 2026-12-09 ha→master 合并后现状：B 实现已随合并**进仓**（`services/asset/core_service/src/operations/old_appid_upgrade.rs`，690 行，含 unwrap_data/probe/去重/GetBundleInfoV9）；A 侧实现除 TASK-3 写入端在 listener.rs 冲突解决中**丢失**外全部存活。对齐动作如下：

| # | 对象 | 对齐动作 |
|---|------|---------|
| 1 | plugin_interface.rs 两个同值常量（L92 `PARAM_NAME_APP_NEW_AAD`（B，已进仓）+ L143 `PARAM_NAME_NEW_AAD`（A）） | **删除 A 的 `PARAM_NAME_NEW_AAD`**，lib.rs 等引用统一改 `PARAM_NAME_APP_NEW_AAD`（值 "NewAAD" 不变） |
| 2 | A 版 `migrate_appid_data`（lib.rs）与 B 版 `unwrap_data`（old_appid_upgrade.rs，已进仓）重复 | dl 入口的 SA 侧迁移**改走 B 的 `unwrap_data`/`update_row_in_db`**（已测试）；A 版重复逻辑收敛删除 |
| 3 | `migrate_transitional_row`（自愈回调） | 保留（A 独有场景），常量名与 WrapData 模式对齐 B |
| 4 | ~~`wrap_one_row_with_app_identifier`（卸载叠加）~~ 合并丢失 | **需恢复**（A 独有场景），常量名对齐 B |
| 5 | dl_operator 全链路（dlopen so + IPC + 候选列表） | **已决保留**：在装变更唯一推送入口（事件终裁去除） |
| 6 | keepdata/appIdentifier 过渡态/schema V5 | 保留（B 无对应实现） |
| 7 | 已进仓的 PACKAGE_CHANGED 事件链 | **需移除**（终裁）：on_package_changed_ffi + EventCallback 注册 + start_event.rs PACKAGE_CHANGED + C++ 订阅侧 + sa_profile 触发项 |
| 8 | probe / GetBundleInfoV9 / 去重软删除 / 并发防重 | 已随合并进仓（old_appid_upgrade.rs），保留并作为统一核心 |
| 9 | PACKAGE_ADDED 安装事件链（R-13） | **新增**（未实现）：8100.json 触发项 + C++ 订阅/FFI + Rust 分发 + 回迁判定逻辑（复用 migrate_transitional_row 行级语义） |

## 待 Owner 决策的开放点（Open Decisions）

| OD | 问题 | 选项 | 建议 |
|----|------|------|------|
| OD-1 | NewAAD 常量命名 | ~~A `PARAM_NAME_NEW_AAD`~~ / B `PARAM_NAME_APP_NEW_AAD` | **已决：以 B 为准**（A 侧改名，值不变） |
| OD-2 | dlopen 入口（A）与 PACKAGE_CHANGED（B）关系 | ①废弃 dlopen ②事件并存 ③dlopen 唯一、事件去除 | **终裁（2026-12-09）：③**——dlopen 保留（调用更保险），公共事件监听去除（同效用）；probe 保留（存量兜底，效用不同） |
| OD-3 | 自愈回迁旧 key 删除 | 回迁后删 / 保守保留 | 本期保守保留（回调逐行无跨行记账）；对齐 B 后可复用其密钥对缓存补删除 |
| OD-4 | 事务粒度 | 按行（B 实测语义）/ 按库事务 | 以 B 实测为准（按行 + 幂等） |
| OD-5 | B 实现接入方式 | ~~从 2775 副本移植~~ / 按 B spec 重写 | **已闭环：B 实现已随 ha→master 合并进仓**（old_appid_upgrade.rs），无需移植 |

## 附：现状对照（截至 2026-12-09）

| 规则 | 实现状态（2026-12-09 全量对齐后） |
|------|---------|
| R-1 核心（B 模式） | ✅ B 版进仓为统一核心；A 版重复逻辑已删（dl 入口改走 `upgrade_user_dbs`，候选列表直传） |
| R-2 PACKAGE_CHANGED 订阅 | ✅ 事件链已按终裁移除（on_package_changed_ffi 链清零） |
| R-3 NotFound probe + 重试 | ✅ B 已测试进仓 |
| R-4 oldAppIds 来源 | ✅ GetBundleInfoV9（probe）+ dl 候选列表直传（省一次 BMS IPC） |
| R-5 卸载升级 | ✅ 已恢复并语义演进（入口第一时间血统过滤，每行自身 owner key）→ `appid_migration.rs` 模块 |
| R-6 自愈 | ✅ MIGRATION_FN 注册 + B `prepare_keys` 缓存 + `migrate_row` 冲突语义 |
| R-7 失败语义 | ✅（语义与 B 一致） |
| R-8 去重/软删除 | ✅ B 核心已测试 + 过渡态回迁路径同规则（`migrate_row`） |
| R-9 schema V5 | ✅ |
| R-10 keepdata.cache | ✅ |
| R-11 并发防重 | ✅ B 已测试 |
| R-12 dlopen | ✅ 已决保留（唯一在装推送入口；SA 侧走 B 核心 + 过滤过渡态行 + 候选直传） |
| R-13 PACKAGE_ADDED 回迁 | ✅ 全链实现（8100.json + C++ HandlePackageAdded/FFI + start_event 分发 + `appid_migration.rs` 驱动） |
| R-14 锁与冲突 | ✅ wrap/R-13 双驱动补 `DB_UPGRADE_LOCKS`；回迁落盘换 `migrate_row` 原子冲突语义 |
| — | 常量去重 ✅（统一 `PARAM_NAME_APP_NEW_AAD`）；`build_aad` 纯基线 + `build_appid_aad` 唯一标记 AAD 构造点 ✅；两条数据修改链独立 `appid_migration.rs` 模块 ✅ |
| — | 待办：TASK-6 测试矩阵（VM-1~11）、外部协同（BMS dlopen ABI 适配、闭源插件 NewAAD 版本）、OD-3 自愈路径旧 key 保守保留 |
