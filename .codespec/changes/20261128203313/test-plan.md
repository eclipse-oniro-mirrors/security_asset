# APPID 迁移（合并版）—— 测试计划

> 变更 ID: 20261128203313（合并 20261203184231）
> 覆盖代码：`appid_migration.rs` + `old_appid_upgrade.rs` + dlopen IPC + 事件链路（PACKAGE_ADDED/PACKAGE_REMOVED）+ 自愈
> 测试类型：模块级功能测试 + 真机集成验证
> 前提：BMS PACKAGE_ADDED/PACKAGE_REMOVED 事件携带 appIdentifier；dl so 已部署并注册

---

## 一、数据分类矩阵

### 密钥维度（12 种组合）

同 B 方案测试计划（3.1 节），此处不再重复。重点关注：
- **同 key 换 AAD**（卸载 wrap 方向）——所有 12 种组合同 key 解密+加密
- **旧 key 解密 + 新 key 加密**（跨 appid 回迁方向）

### 存储维度

| 存储类型 | db 文件 | 过渡态行为 |
| -------- | ------- | ---------- |
| DE 数据 | `Hap_{bundle}_{appIndex}.db` | 卸载时血统过滤 wrap；重装时回迁 |
| CE 数据 | `enc_Hap_{bundle}_{appIndex}.db` | 同 DE，但仅解锁时操作 |
| 群组数据 | `Group_xxx.db` | **不参与**（密钥随群组不随 appId） |

### 调用者维度

| 类型 | 过渡态标记 | 回迁判定 |
| ---- | ---------- | -------- |
| 主应用 (appIndex=0) | ✅ wrap 血统行 | ✅ 事件/自愈回迁 |
| 分身 (appIndex=1~100) | ✅ 独立库 wrap | ✅ 独立库回迁 |
| 群组 | ❌ | ❌ |
| Native | ❌ | ❌ |

---

## 二、测试数据准备

### 应用版本

| 版本 | 签名 | 用途 |
| ---- | ---- | ---- |
| V1 | 证书 A | 基础版本，写入全量数据 |
| V2 | 证书 A（同签名重装） | 同 appId 重装场景 |
| V3 | 证书 B（换签名） | 跨 appId 迁移场景 |

### 基础数据集（userId=100，appIndex=0，DE）

| 编号 | alias | ACD | AuthType | 说明 |
| ---- | ----- | --- | -------- | ---- |
| D01 | test_pow_none | DevicePowerOn | None | 开机可用 |
| D02 | test_pow_any | DevicePowerOn | Any | 开机+认证 |
| D03 | test_ful_none | DeviceFirstUnlocked | None | 首解后 |
| D04 | test_ful_any | DeviceFirstUnlocked | Any | 首解+认证 |
| D05 | test_unl_none | DeviceUnlocked | None | 解锁时 |
| D06 | test_unl_any | DeviceUnlocked | Any | 解锁+认证 |

### CE 数据集（IsPersistent=true）

| 编号 | alias | ACD |
| ---- | ----- | --- |
| C01 | ce_pow_none | DevicePowerOn |
| C02 | ce_ful_none | DeviceFirstUnlocked |

---

## 三、测试用例

### 3.1 卸载事件 —— 血统过滤 Wrap（加 appIdentifier 标记）

| ID | 场景 | 操作 | 预期 |
| -- | ---- | ---- | ---- |
| TC-W01 | 正常卸载 wrap | V1 写 D01~D06 → 卸载（非 keepData） | 血统内行（事件 appId）APP_IDENTIFIER 非空；日志 `overlay on N rows`；无错误 |
| TC-W02 | keepData 卸载 wrap | V1 写 D01~D06 → 卸载（keepData=true） | 同 TC-W01；keepdata cache 记录 appIdentifier |
| TC-W03 | CE 数据 wrap | V1 写 C01~C02 → 卸载 | DE+CE 两库均 wrap；日志各一条 `overlay` |
| TC-W04 | CE 未解锁 | V1 写 CE 数据 → 锁屏 → 卸载 | CE 跳过（`CE db key not found`）；DE 正常 |
| TC-W05 | 事件重投递 | 卸载事件触发两次 | 第二次幂等跳过（已标记行 skip） |
| TC-W06 | appIdentifier 为空 | 卸载时事件无 appIdentifier | `appIdentifier is empty, skip`；数据保持正常态 |
| TC-W07 | 多行同 owner | 同 owner 写多条（D01~D06）→ 卸载 | 全部 wrap，每行用同 key 换 AAD |
| TC-W08 | 历史 owner 行 | 库中混有旧 appId 的行（部分在事件 oldAppIds 内）→ 卸载 | 血统内历史行 wrap（每行用自身 owner key）；oldAppIds 外的行不动 |
| TC-W09 | 群组数据不受影响 | 有群组数据 → 卸载 | 群组库不 wrap |
| TC-W10 | 插件参数完整性 | 卸载 wrap → 检查 ExtDbMap | 传 AppIdentifier + asset_accessibility + NewAAD + AAD + Cipher + KeyAlias + UserId（与 B 的 unwrap_data 参数对齐） |

### 3.2 安装事件 —— 回迁（去 appIdentifier 标记）

| ID | 场景 | 操作 | 预期 |
| -- | ---- | ---- | ---- |
| TC-R01 | 同 appId 重装回迁 | 卸载 wrap → 重装 V2（同签名） → PACKAGE_ADDED | 过渡态行全部去标记；日志 `updated in place (owner unchanged)` |
| TC-R02 | 跨 appId 重装回迁 | 卸载 wrap → 重装 V3（换签名） → PACKAGE_ADDED | 过渡态行去标记+换 owner；日志 `migrated, new owner set` |
| TC-R03 | CE 数据回迁 | 卸载 wrap（含 CE）→ 重装 | DE+CE 两库均回迁 |
| TC-R04 | CE 未解锁 | 重装时锁屏 | CE 跳过；解锁后首次访问触发 build 自愈补迁 |
| TC-R05 | appIdentifier 不匹配 | 卸载 wrap → 重装但 appIdentifier 不同 | 行保持过渡态（`放着不动`）；数据不丢 |
| TC-R06 | 事件无 appId | PACKAGE_ADDED 无 appId 参数 | Rust 侧查 BMS `get_bundle_app_id`；查到则正常回迁 |
| TC-R07 | 事件无 appId + BMS 失败 | PACKAGE_ADDED 无 appId + BMS 不可用 | `get the current app id failed, skip`；行保持过渡态 |
| TC-R08 | 部分行匹配 | 库内两行不同 appIdentifier → 重装 | 仅匹配行回迁；不匹配行保持过渡态 |
| TC-R09 | 事件重投递 | PACKAGE_ADDED 触发两次 | 第二次查不到过渡态行（`0 transitional rows`），幂等 |
| TC-R10 | 密钥对缓存 | 多行同 owner 同属性 → 回迁 | `prepare_keys` 只构建一次（日志验证）；所有行用同 key |

### 3.3 自愈（Database::build 触发的兜底回迁）

| ID | 场景 | 操作 | 预期 |
| -- | ---- | ---- | ---- |
| TC-H01 | 安装事件丢失 | 卸载 wrap → 重装但事件未到达 → 应用 query | build → 自愈触发 → 回迁 → query 返回数据 |
| TC-H02 | 自愈幂等 | TC-H01 后再次 query | COUNT=0，零额外开销 |
| TC-H03 | 自愈失败不阻断 | 回迁失败（mock）→ query | 数据库正常打开，query 正常返回（原数据可能 NotFound） |
| TC-H04 | native 调用不自愈 | native 进程 query | appIdentifier=None → 跳过自愈 |
| TC-H05 | CE 解锁后自愈 | CE 数据过渡态 → 锁屏重装 → 解锁 → query | CE 库自愈触发 → 回迁成功 |

### 3.4 dlopen IPC（BMS 在装变更推送）

| ID | 场景 | 操作 | 预期 |
| -- | ---- | ---- | ---- |
| TC-D01 | 正常 dlopen 迁移 | BMS 调用 AssetUpdateAppId（候选列表） | IPC 即回 0；后台线程执行迁移；日志 `migration done` |
| TC-D02 | 调用方校验 | 非 BMS 进程调用 AssetUpdateAppId | tokenType 非 native → `caller is not BMS, rejected` |
| TC-D03 | foundation 进程非 BMS SA | foundation 进程内其他 SA 调用 | processName != foundation → 拒绝（进程粒度判定） |
| TC-D04 | 候选列表直传 | BMS 传 old_appid_list | `classify_rows_by_owner` 直接用列表，**零 BMS IPC**（无 `match_old_app_ids` 调用日志） |
| TC-D05 | 候选列表为空 | BMS 传空列表 + None | 走 `match_old_app_ids` BMS 自查 |
| TC-D06 | 异步不阻塞 BMS | 大量数据 → BMS 调用 → 测 BMS 响应时间 | BMS 收到 IPC 响应 < 100ms（不等待迁移完成） |
| TC-D07 | 过渡态行不迁移 | 库中有过渡态行 → dlopen 迁移 | 过渡态行被 classify 过滤（`APP_IDENTIFIER 非空 skip`） |
| TC-D08 | 迁移核心（B 已测试） | dlopen 触发后数据验证 | 同 B 方案 TC-E01~E08（去重/软删/冲突/ACD 约束等） | | TC-D09 | **AutoCounter 防 SA 被杀** | dlopen 触发异步迁移 → 无其他业务调用 → 等待 SA idle 超时 | SA **不被卸载**（AutoCounter 持引用）；迁移完成后 counter drop → SA 可 idle；日志 `migration done` 后 SA 正常卸载 | | TC-D10 | 迁移中 SA 不被杀 | dlopen 触发 → 立即发 idle 请求（无业务调用） | SA 进程存活；迁移完成后 SA 才响应 idle 卸载 | | TC-D11 | AutoCounter 生命周期 | 迁移成功后检查 counter 释放 | SA 恢复可 idle 状态（后续 idle 请求正常触发卸载） |

### 3.5 probe 兜底（query NotFound 触发，B 已测试）

同 B 方案 3.4 节（TC-Q01~Q04, TC-A01~A03, TC-R01, TC-U01, TC-P01），验证 dlopen 与 probe 双入口并存时幂等。

### 3.6 同 appId 重装（owner 不变）

| ID | 场景 | 操作 | 预期 |
| -- | ---- | ---- | ---- |
| TC-S01 | 去标记归一 | 卸载 → 重装（同签名） → query | 日志 `updated in place`；数据可查；APP_IDENTIFIER 列空 |
| TC-S02 | 同 key 不删旧 key | 同 appId 回迁后 → 检查 HUKS | 旧 key 保留（同 alias 不记账删除） |
| TC-S03 | 软删除行不复活 | V1 add → V1 remove（软删）→ 卸载 wrap → 重装 → query | 软删行被物理删除（`is_sync_deleted`）；新 query 返回 NotFound |
| TC-S04 | 并发 add 同 alias | 重装后立即 add 同 alias（另一线程）→ 同时回迁触发 | `migrate_row` 事务内检测冲突 → 删老留新（`duplicated`） |

### 3.7 跨 appId 迁移（owner 变化）

| ID | 场景 | 操作 | 预期 |
| -- | ---- | ---- | ---- |
| TC-X01 | 换新 owner | 卸载 → 重装（换签名） → 回迁 | OWNER 列更新为新 appId；旧 key 记账删除（`delete_migrated_keys`） |
| TC-X02 | 新旧 key 不同 | 跨 appId 回迁 → 查 HUKS | DECRYPT 用旧 key、ENCRYPT 用新 key；新 key 已 `generate_secret_key_if_needed` |
| TC-X03 | 旧 key 删除守卫 | 多行同旧 owner，部分行失败 | 失败行的旧 key 保留（`failed_aliases` 排除）；成功行的旧 key 仅在 CE 也完成后删 |
| TC-X04 | CE 未解锁时 key 保留 | DE 迁移成功 + CE 锁屏跳过 | 旧 key 不删（`ce_finished=false`）；解锁后 CE 补迁 → key 补删 |
| TC-X05 | 去重（删老留新） | 新 owner 已有同 alias 活跃行 → 跨 appId 回迁 | 过渡态行删除（`duplicated`）；新 owner 数据保留 |

### 3.8 升级锁与并发

| ID | 场景 | 操作 | 预期 |
| -- | ---- | ---- | ---- |
| TC-L01 | wrap vs B 核心 | 卸载事件 wrap 与 probe 升级同时触发 | `DB_UPGRADE_LOCKS` 串行；无标记/密文错位 |
| TC-L02 | R-13 vs B 核心 | 安装回迁与 probe 升级同时 | 同库串行；行集不相交（B 过滤过渡态行） |
| TC-L03 | wrap vs R-13 | 快速卸载+安装（事件几乎同时） | 串行执行；先 wrap 后回迁 |
| TC-L04 | 不同库并行 | 主应用+分身同时触发 | 各库独立锁，并行执行 |

### 3.9 数据库 Schema 升级（V4 → V5 OTA）

数据库新增 `appIdentifier` 可空列（V4→V5），**OTA 升级后存量数据不丢失**：

| ID | 场景 | 操作 | 预期 |
| -- | ---- | ---- | ---- |
| TC-DB01 | OTA 存量数据保留 | 老版本（V4，无 appIdentifier 列）写入 D01~D06 → OTA 升级到 V5 → query | ALTER TABLE 成功；D01~D06 全部可查可解密；数据零丢失 |
| TC-DB02 | OTA 后新列默认值 | TC-DB01 后检查数据库 | 所有行 `appIdentifier` 列为 NULL/空（非 `NOT NULL DEFAULT`）；正常态行不受影响 |
| TC-DB03 | OTA 后新写入 | OTA 升级后 add 新数据 → 检查 | 新行正常写入；`appIdentifier` 列为 NULL；全接口正常 |
| TC-DB04 | OTA 后 wrap 流程 | TC-DB01 后卸载 → 检查 | wrap 正常执行（V5 列可写）；`appIdentifier` 非空 |
| TC-DB05 | OTA 后回迁流程 | TC-DB04 后重装 → query | 回迁正常（V5 列可清空）；数据可查 |
| TC-DB06 | OTA 中断恢复 | 模拟 OTA 升级中断（kill 进程）→ 重启 → query | 版本升级幂等（ALTER TABLE IF NOT EXISTS 或版本号检查）；数据无损 |
| TC-DB07 | 多用户 OTA | userId=100 和 101 各有数据 → OTA | 两用户库均升级到 V5；数据各自保留 |
| TC-DB08 | 混合版本数据 | 老库 V4 数据 + 升级后 V5 新写入 → query | 两代数据共存，均可正常读写 |
| TC-DB09 | CE 库 OTA | 老版本 CE 数据 → OTA → 解锁 → query | CE 库同样 ALTER TABLE；数据可查 |
| TC-DB10 | 版本号一致性 | OTA 后检查 `PRAGMA user_version` | DE/CE 库均为 5；与代码 `DB_UPGRADE_VERSION_V5` 一致 |

### 3.10 打点验证

| ID | 验证点 | 预期 |
| -- | ------ | ---- |
| TC-T01 | 卸载 wrap 打点 | `update_app_id` 事件含 `overlay rows` |
| TC-T02 | dlopen 异步打点 | `report_op_result` 在后台线程发出（含 `bundle/candidates/new`） |
| TC-T03 | R-13 回迁打点 | 自愈/事件路径的 fault 事件 |
| TC-T04 | 旧 key 删除打点 | `delete old key failed/success` |

---

## 四、回归项

| 场景 | 验证点 |
| ---- | ------ |
| 未卸载应用的正常操作 | 全接口行为不变 |
| 群组数据 | 群组读写不受 wrap/回迁影响 |
| Native 调用者 | 不触发自愈/wrap/回迁 |
| PACKAGE_CHANGED 事件 | 已移除——确认无残留处理逻辑 |
| 多用户 | 各用户数据目录独立，迁移互不影响 |
| IsCallerBms 校验 | 非调用路径（query/add 等业务接口）不受校验影响 |

---

## 五、通过标准

1. 所有 TC 标记 PASS
2. **卸载 wrap → 重装回迁闭环**：同 appId 和跨 appId 两种场景数据完整恢复
3. **dlopen 异步**：BMS 调用方不被阻塞（< 100ms 响应），迁移后台完成
4. **调用方校验**：非 BMS 调用被拒绝（tokenType/进程名）
5. **锁与冲突**：并发场景无数据损坏（标记/密文不错位）
6. **失败自愈**：wrap/回迁/dlopen 失败时原数据无损，下次触发自然重试
7. **B 核心回归**：probe 路径和 dlopen 路径的 B 代码行为与独立测试一致
