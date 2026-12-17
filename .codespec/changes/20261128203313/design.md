# 架构设计

> 确认目标仓和模块的架构约束、关键设计决策、Spec 拆分方向。

## 设计元数据

| 字段         | 内容                                                             |
| ------------ | ---------------------------------------------------------------- |
| Design ID    | DESIGN-20261128203313                            |
| 关联需求     | `.codespec/changes/20261128203313/proposal.md` |
| 目标 Feature | FEAT-20261128203313                              |
| 复杂度       | 复杂                                                             |
| 目标版本     | OpenHarmony 7.1（P3）                                            |
| Owner        | yin yaode                                                        |
| 状态         | Approved（yin yaode，2026-11-24）                                |

## 需求基线

| 项                 | 补充说明                                                                                                                                                                                                        |
| ------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| AAD 叠加           | appIdentifier **追加**到 `build_aad` 输出（不替换 OWNER）；DB 的 `appIdentifier` 列非空 = 过渡态                                                                                                      |
| dlopen so          | `AssetUpdateAppId(new_appid, old_appids, user_id, bundle_name, app_index)` C ABI，位于 `interfaces/inner_kits/dl_operator/asset/`；BMS 无法唯一确定老 APPID，传入候选列表逐个尝试；内部 IPC 转发到 Asset SA |
| WrapData 换 AAD    | 闭源插件已支持同 key 换 AAD（R-1 已确认）；开源侧新增 `PARAM_NAME_NEW_AAD` 契约参数传入新 AAD（`PARAM_NAME_AAD` 为解密 AAD）                                                                                |
| 自愈触发           | `Database::build()` 时 COUNT 查一次 → 仅 > 0 时走回迁                                                                                                                                                        |
| appIdentifier 来源 | `GetAssetGroupsInfo`（BMS 既有接口，`AssetGroupInfo` 已含 `appIdentifier` 字段，`bundle_info.h:843`）                                                                                                   |
| 密钥策略           | 卸载 wrap：同 key（owner 未变，仅 AAD 变更）；重装回迁：旧 owner key 解密 + 新 owner key 加密（alias 随 owner 派生必换）+ 旧 key 双趟守卫删除（OD-3）；在装变更（dlopen）：新 key 加密 + 老 key 删除 | A：全程同 key（否决——回迁时 alias 随 owner 变化，同 key 无法解密新行） | 卸载最小开销（同 key）；重装/在装保证新 owner 可解密 | secret_key.rs 密钥派生 |

## 上下文和现状

### 涉及仓和模块

| 仓库               | 补充架构说明                                                                                                                                                                                                            |
| ------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `security_asset` | 唯一实现仓。涉及：core_service（IPC/dlopen so）、db_operator（schema/build_aad/自愈）、crypto_manager（密钥管理）、os_dependency（BMS FFI）、plugin（闭源调用）、listener.rs（卸载事件）、keepdata_cache.rs（交叉需求） |

### 代码事实基线

| 代码引用                                                                 | 基线现状                                                                              | 对本设计的约束                                                                                           |
| ------------------------------------------------------------------------ | ------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| `db_operator/src/common.rs:60-76 AAD_ATTR`                             | 15 个字段参与 AAD 构建（OWNER 含 appId）                                              | appIdentifier 追加为第 16 个（非空才参与）                                                               |
| `common.rs:198 build_aad()`                                            | 遍历 AAD_ATTR → to_hex(Bytes) / to_le_bytes(Number)                                  | 需增加 appIdentifier 的条件追加逻辑                                                                      |
| `core_service/src/upgrade_operator.rs:252-289 unwrap_and_insert`       | WrapData 闭源调用模式：旧 key 解密 → 新 key 加密 → 更新 SECRET + OWNER              | 本设计复用此模式（卸载路径共用 key，在装路径分新旧 key）                                                 |
| `os_dependency/src/bms_wrapper.cpp:130-157 GetHapProcessInfo`          | 调 BMS `GetAssetGroupsInfo(uid)` → AssetGroupInfo → 提取 appId/developerId/groups | **AssetGroupInfo 已含 appIdentifier**（BMS bundle_info.h:843）→ 在此链路上增加 appIdentifier 提取 |
| `db_operator/src/database.rs:~540 process_db`                          | 数据库打开时的版本升级链（DB_UPGRADE_VERSION 机制）                                   | 自愈路径插入在此处（版本升级后、callback 前）                                                            |
| `db_operator/src/table.rs:337 upgrade()`                               | ALTER TABLE + set_version 模式                                                        | appIdentifier 列通过此机制新增（V4→V5）                                                                 |
| `db_operator/src/types.rs:33-50 DB_UPGRADE_VERSION`                    | 当前 V4 / DB_DATA_VERSION V4                                                          | 新增 V5 常量 + UPGRADE_COLUMN_INFO_V5                                                                    |
| `core_service/src/common_event/listener.rs:387-434 on_package_removed` | 卸载基线路径（keepData=false）                                                        | IS_PERSISTENT 数据的 appIdentifier 叠加插入在 delete_data_by_owner 之后                                  |
| `listener.rs:305-385 retain_data_on_keepdata_uninstall`                | keepData 保留路径                                                                     | appIdentifier 叠加插入在此（全量数据）                                                                   |
| `os_dependency/src/bms_wrapper.cpp GetAssetGroupsInfo`                 | BMS 接口，返回 AssetGroupInfo（含 appIdentifier）                                     | 自愈路径的 appIdentifier 获取复用此接口                                                                  |

### 既有模式复用

| 模式                    | 参考代码                        | 本设计的复用方式                                                     |
| ----------------------- | ------------------------------- | -------------------------------------------------------------------- |
| WrapData 闭源调用       | `upgrade_operator.rs:252-289` | 卸载/重装/在装变更均通过 `process_event(EventType::WrapData, ...)` |
| ALTER TABLE 版本升级    | `table.rs:337 upgrade()`      | appIdentifier 列新增（V4→V5）                                       |
| BMS AssetGroupInfo 获取 | `bms_wrapper.cpp:130-157`     | appIdentifier 从 AssetGroupInfo 提取（已有字段）                     |
| keepdata.cache          | `keepdata_cache.rs`           | 条目新增 appIdentifier 字段                                          |

## 关键设计决策

| 决策ID | 问题                                  | 推荐方案                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | 替代方案                                                                                                                            | 取舍理由                                                                             | 影响                                                            |
| ------ | ------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ | --------------------------------------------------------------- |
| ADR-1  | build_aad 中 appIdentifier 的参与方式 | **条件追加**：在 AAD_ATTR 循环后，若 `attrs[column::APP_IDENTIFIER]` 为非空 Bytes → 追加 ` "appIdentifier:{hex}_"` 到 aad 尾部                                                                                                                                                                                                                                                                                                                                                                                     | A：替换 OWNER（已否决——C-2 确认叠加）；B：新增独立 AAD 列表                                                                       | 叠加保持向后兼容（无 appIdentifier 时 AAD 不变）；条件追加不影响现有加密/解密路径    | common.rs build_aad；所有加解密路径（add/query/update）自动感知 |
| ADR-2  | 自愈路径的 appIdentifier 获取         | **在 `GetHapProcessInfo` 链路上提取 appIdentifier**，存入 ProcessInfo → 传递到 CallingInfo → Database::build() 时可直接比对                                                                                                                                                                                                                                                                                                                                                                                         | A：新增 BMS FFI（已否决——AssetGroupInfo 已有字段）；B：本地缓存映射                                                               | 复用既有 BMS 调用链路（GetAssetGroupsInfo 一次调用全拿到）；零新增 IPC               | os_dependency bms_wrapper；common calling_info                  |
| ADR-3  | 卸载时 AAD 叠加的时机与范围         | **入口血统过滤**（2026-12-15 语义演进，收紧 2026-12-09 入口全库）：`on_package_removed` 入口处第一时间对 `Hap_{bundle}_{index}` DE+CE 中 **owner 属于身份血统（事件 appId + 事件 oldAppIds）的行**（每行用自身 owner 的 key）同 key 换 AAD 并设过渡态标记，血统外行不动；**不再区分 keepData/IS_PERSISTENT 路径**——其余卸载流程（keepData 保留 / 基线删除）照常执行；DE/CE 逐库升级锁（R-14）；appIdentifier 为空跳过（向后兼容） | A：keepData 路径/IS_PERSISTENT 路径分别处理（否决——两路分散时机不统一）；B：入口全库（2026-12-09 版，2026-12-15 收紧否决——行扫描使血统过滤空转，血统外行不应被标记） | 血统内行（事件 appId + oldAppIds）确定时机叠加；血统外行不动（oldAppIds 不全的老 era 行不被 wrap，已知取舍） | listener.rs 入口调用 |
| ADR-4  | 在座变更（dlopen so）的数据迁移       | **Asset SA 收到 IPC 请求后**：按 bundleName 打开对应数据库 → 遍历行 → WrapData(旧 key 解密+旧 AAD → 新 key 加密+新 AAD) → 更新 OWNER/SECRET → 删旧 key 创新 key → 事务提交                                                                                                                                                                                                                                                                                                                                        | A：so 直接操作数据库（已否决——进程安全）                                                                                          | 复用 unwrap_and_insert 模式；事务保证原子性                                          | 新 IPC 接口 + upgrade_operator 模式复用                         |
| ADR-5  | dlopen so 的构建                      | **新编译目标**：`interfaces/inner_kits/dl_operator/asset/`（Rust cdylib；跨部件接口须经 inner_kits 登记供 BMS external_deps 依赖），导出 C ABI `AssetUpdateAppId(new_appid: *const c_char, old_appids: *const AssetOldAppIdList, user_id: i32, bundle_name: *const c_char, app_index: i32) -> i32`，其中 `AssetOldAppIdList = { old_appid_list: *const *const c_char, old_appid_count: u32 }`（BMS 无法唯一确定老 APPID，传候选列表；逐个尝试，无数据即 no-op；单候选失败不中断）；内部通过 samgr IPC 调 Asset SA | A：BMS 侧实现调用逻辑（否决——循环依赖）；B：old_appid 单值参数（否决——2026-12-01 BMS 反馈无法确定哪个是老 APPID，改为候选列表） | 最小化 so 体积（仅一个函数+IPC 转发）；BMS dlopen 即用；列表+长度封装结构体消除错配  | BUILD.gn 新 target + bundle.json inner_kits 登记                |
| ADR-6  | 自愈迁移匹配与执行                  | **Database::build() 里**（process_db 的版本升级之后）：COUNT(appIdentifier 非空匹配 CallingInfo 的 appIdentifier) > 0 → 逐行回迁（**不论 appId 是否变化**——去标记归一，2026-12-09 语义修正）→ WrapData(旧 AAD → 新 AAD) → 数据更新 OWNER + 清空 appIdentifier → 失败兜底。回迁复用 B 的 `prepare_keys` 密钥对缓存 + `migrate_row` 原子冲突语义（R-14） | A：在 query/add 操作层触发（否决——build 层更自然） | build() 里不改动用户透明层；COUNT 检查完成后才走 | database.rs process_db |

## 设计骨架

### 后续 Task 拆分

| Task ID | 目标                                                                                          | 受影响文件                                  | 依赖           |
| ------- | --------------------------------------------------------------------------------------------- | ------------------------------------------- | -------------- |
| TASK-1  | schema 演进：types.rs 新增 APP_IDENTIFIER 列 + DB_UPGRADE_VERSION_V5 + UPGRADE_COLUMN_INFO_V5 | types.rs, table.rs                          | —             |
| TASK-2  | build_aad appIdentifier 条件追加 + ProcessInfo/CallingInfo 扩展 appIdentifier                 | common.rs, calling_info.rs, bms_wrapper.cpp | TASK-1         |
| TASK-3  | 卸载事件 appIdentifier 叠加（keepData 路径 + IS_PERSISTENT 路径）                             | listener.rs, keepdata_cache.rs              | TASK-1, TASK-2 |
| TASK-4  | 自愈路径（Database::build() 中检测 → 匹配 → 回迁）                                          | database.rs, upgrade_operator 模式          | TASK-1, TASK-2 |
| TASK-5  | dlopen so 编译目标 + C ABI + IPC 转发 + 在装变更迁移                                          | 新目录 dl_operator/, BUILD.gn               | TASK-1, TASK-2 |
| TASK-6  | keepdata.cache appIdentifier 字段 + 测试用例                                                  | keepdata_cache.rs, module_test              | TASK-3         |

## 可选设计扩展

### 升级时序

### build_aad 变更示意

```
现有:  aad = [ALIAS:hex_] [OWNER:hex_] [OWNER_TYPE:bytes_] ... [WRAP_TYPE:num_]
新增:  若 attrs[APP_IDENTIFIER] 非空:
       aad += [APP_IDENTIFIER:hex_]
```

## 构建系统影响

### BUILD.gn 变更

```
新增: interfaces/inner_kits/dl_operator/asset/BUILD.gn（cdylib 目标，导出 AssetUpdateAppId）
修改: 根 BUILD.gn 注册新 target；bundle.json inner_kits 登记 asset_dl_operator（含 asset_dl_operator.h）
```

## 风险和开放问题

| #   | 风险                                                                                                   | 影响                              | 缓解                                          |
| --- | ------------------------------------------------------------------------------------------------------ | --------------------------------- | --------------------------------------------- |
| R-1 | ~~WrapData 闭源接口是否支持"同 key 不同 AAD"模式~~ **已确认支持（2026-11-24 Owner：既有功能）** | 无                                | 已闭环                                        |
| R-2 | dlopen so 的部署与 BMS 的 dlopen 路径对齐                                                              | so 安装位置需与 BMS 约定          | design 阶段确认部署路径                       |
| R-3 | CallingInfo 扩展 appIdentifier 对现有 API 路径的影响                                                   | 所有调用 CallingInfo 的地方需适配 | 仅新增 Option 字段，默认 None，现有路径零改动 |

```Verilog
sequenceDiagram
    participant BMS as BMS
    participant SA as Asset SA
    participant DB as Database
    participant PL as Plugin(闭源)

    Note over BMS,SA: 场景一：在装 APPID 变更
    BMS->>SA: dlopen so → AssetUpdateAppId(new, 候选old列表, uid, bundle)
    SA->>SA: IPC 接收 → 打开对应数据库
    SA->>DB: 遍历行
    loop 每行
        SA->>PL: WrapData(旧key, 旧AAD, cipher)
        PL-->>SA: 新cipher(新key, 新AAD)
        SA->>DB: 更新 OWNER + SECRET
    end
    SA->>SA: 删旧key → 创新key → 事务提交

    Note over BMS,SA: 场景二：卸载保留 → appIdentifier 叠加
    BMS->>SA: PACKAGE_REMOVED(keepData=true, appIdentifier)
    SA->>SA: 获取 appIdentifier
    loop 保留的每一行
        SA->>PL: WrapData(同key, 旧AAD + appIdentifier)
        PL-->>SA: 新cipher(AAD含appIdentifier)
        SA->>DB: SECRET 更新 + appIdentifier 列设值
    end

    Note over BMS,SA: 场景三：重装/自愈 → 回迁
    BMS->>SA: 应用 query(新APPID)
    SA->>DB: Database::build()
    DB->>DB: COUNT(appIdentifier非空) > 0?
    alt 有过渡态
        DB->>SA: CallingInfo.appIdentifier 与 DB 匹配？
        alt 匹配且appId不同
            SA->>PL: WrapData(同key, 旧AAD含appIdentifier → 新AAD)
            PL-->>SA: 新cipher
            SA->>DB: OWNER 更新 + appIdentifier 清空
        end
    end
    SA-->>BMS: query 结果
```
