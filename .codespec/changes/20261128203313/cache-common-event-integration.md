# 卸载事件可靠性方案 V2（samgr cache-common-event 拉取式补发）

> 利用 samgr 既有 `cache-common-event` 机制解决"SA 未启动/加载中时 PACKAGE_REMOVED 丢失"。取代方案 E（dlopen 直连）成为主方案，E 降级为备选。不改变三条迁移链路的数据语义（ADR-3 严格血统过滤不变）。

## 设计元数据

| 字段     | 内容                                                            |
| -------- | --------------------------------------------------------------- |
| Design ID | DESIGN-20261128203313-SUPP-2                                     |
| 关联需求  | `.codespec/changes/20261128203313/proposal.md`                   |
| 关联设计  | `design.md`（ADR-3）· `uninstall-event-reliability.md`（方案 E，降级备选） |
| 状态     | Draft（2026-12-16，待评审）                                      |

## 1. 机制调研结论（samgr 侧全链路，代码证据）

### 1.1 配置面

sa_profile 每个 `systemability` 节点支持 `"cache-common-event": true`：
`parse_util.cpp:52`（`SA_TAG_CACHE_COMMON_EVENT`）→ `:397` 解析至 `saProfile.cacheCommonEvent`（`sa_profiles.h:102`）。

### 1.2 存入侧（samgr 进程）

| 环节 | 代码 | 要点 |
| ---- | ---- | ---- |
| samgr 订阅事件 | `common_event_collect.cpp:148-178 Init` | 开机即以 CES 订阅**所有** SA profile 声明的 on-demand 公共事件——事件不因 SA 未启动而错过 samgr |
| 事件到达 | `CommonEventSubscriber::OnReceiveEvent :694-711` | 转存 + 上报 |
| 拍平存档 | `SaveOnDemandReasonExtraData :352-385` | Want 全参数 → string map 存 `extraDatas_[extraDataId]`，**TTL 5 分钟**（`:42 REMOVE_EXTRA_DATA_DELAY_TIME=300000`） |
| 调度入口 | `ProcessOnDemandEvent`（`system_ability_manager.cpp:473-485`） | **先** `SaveCacheCommonEventSaExtraId` **再**正常按需调度 |
| 按 SA 记账 | `common_event_collect.cpp:418-437` | 对事件匹配且 `cacheCommonEvent=true` 的 SA，把 extraDataId **追加**到 `saExtraDataIdMap_[saId]` **列表（累积不覆盖）**——SA 未加载/加载中/已加载都存 |

### 1.3 拉取侧（SA 主动，IPC）

| 环节 | 代码 | 要点 |
| ---- | ---- | ---- |
| 取 id 列表 | `GetCommonEventExtraDataIdlist(saId, out, eventName)`（`system_ability_manager.cpp:2229-2241`） | 按 eventName（Want 内 action）过滤 |
| 取详情 | `GetOnDemandReasonExtraData(id, parcel)` | code/data/want map，safwk 冷启动 reason 同源同格式（`system_ability.cpp:150-167`） |
| Rust 绑定 | `samgr::manage::SystemAbilityManager::get_common_event_extra_data_id_list`（`manage.rs:234-237`）+ `get_on_demand_reason_extra_date`（`:248-250`） | core_service Cargo.toml 已依赖 `samgr`（`:23`）——零新增依赖 |
| 解析（asset 侧） | `ipc::parcel::MsgParcel::read` 按 `[flag][code][data][wantJson]` 布局读字段 + `ylong_json::from_reader` 反序列化 want map（`keepdata_cache.rs` 同模式，既有依赖） | safwk `Deserialize` impl 符号在构建图不可链（已复现验证：编译元数据有、链接的 `libsystem_ability_fwk.dylib` 无导出），故不走该路径 |
| 权限 | `CanRequest()`（`system_ability_manager_stub.cpp:1377-1386`）仅要求 **TOKEN_NATIVE** | asset_service 原生 token 天然满足 |

### 1.4 清理面

- `extraDatas_` 5 分钟 TTL（`RemoveOnDemandReasonExtraData` 定时删，连带从 SA 列表移除 `:397-405`）
- SA 移除/崩溃/加载失败 → `ClearSaExtraDataId`（`system_ability_manager.cpp:785-787 / 817-819 / 1341-1343`）

## 2. 能力评估

| 维度 | sticky（已否决） | 方案 E dlopen（备选） | **本方案** |
| ---- | ---- | ---- | ---- |
| 跨仓改动 | CES+BMS+Asset | BMS+Asset | **仅 Asset** |
| 多次事件 | 按 action 覆盖（丢） | 独立 IPC | **列表累积** |
| 免疫 reason 覆盖竞态 | ❌ | ✅（binder 直连） | ✅（SA 启动后拉取，不依赖 reason） |
| 重启 | foundation 重启全丢 | 实时无积压 | samgr 重启丢（场景更罕见） |
| 时效 | 持续至覆盖 | 实时 | **5 分钟 TTL** |

### 限制与对策（4 项）

1. **5 分钟 TTL**：SA 加载失败/被杀后超 5 分钟才再触发的事件仍丢。窗口远小于现状（0 缓存）；兜底 = PACKAGE_ADDED 回迁 + probe 自愈 + 36h loopevent（均既有）。
2. **oldAppIds（string 数组）被拍平为空串**（**2026-12-16 已在 samgr 侧根治**）：`GetParamFromWant`（`common_event_collect.cpp`）原只用 `GetStringParam`，数组参数返回 `""`（`want.cpp:1184-1192`，`IString::Query` 对 IArray 返回 null）→ 补发事件血统退化为 {事件 appId}（设备实测：count=2 = {appId, ""}，100 行只 wrap 50）。**修复**：`GetParamFromWant` 增加数组分支——`GetStringArrayParam` 非空数组按 `,` join（与 asset `GROUP_SEPARATOR` 对齐，`services/asset/common/src/lib.rs:38`）→ reason + drain 两条路径同源生效；空串/缺失参数行为不变（无回归）。⚠️ 该改动在 **samgr 主二进制**（`services/samgr/native`），需重编并刷新 samgr 进程才生效。
3. **拉取不清缓存**（仅 TTL/异常清理）→ 与 CES/reason 通道重复投递 → 幂等消化（wrap 幂等、keepdata upsert、delete 幂等，均已具备）。
4. **profile 内全部 13 个 commonevent 都入缓存**：仅 ID 列表，内存可忽略；拉取按 eventName 过滤 6 个数据关键事件（USER_REMOVED / RESTORE_START 于 2026-12-17 纳入），其余生命周期类事件仅运行时投递。

## 3. Asset 接入设计

### 3.1 配置

`sa_profile/8100.json`：SA 8100 节点新增 `"cache-common-event": true`。

### 3.2 时序设计（核心：先订阅、后 drain——零窗口闭环）

现有 OnStart 顺序（`lib.rs:242-256` + `start_service :493-497`）：

```
on_start_with_reason
  → start_service → publish(:493) → subscribe(:497)      ← CES 订阅建立
  → handle_common_event(reason)                           ← reason 分发（既有，ylong 异步）
       → [新增] spawn drain_cached_common_events()        ← 排在订阅之后，闭环成立
```

- 订阅**前**的事件：已在 samgr 缓存（存入与 SA 状态无关）→ drain 拉回 ✅
- 订阅**后**的事件：CES 正常投递 ✅
- 订阅与 drain **之间**的事件：CES 投递 + 缓存可重复拉取（幂等消化）✅
- **丢失窗口 = 0（清单内 6 类数据关键事件；其余生命周期类事件仅运行时投递；除 5 分钟 TTL）**；drain 不依赖 reason，"IPC 覆盖 reason"竞态对本方案无效

### 3.3 drain 实现（start_event.rs 新增）

```text
drain_cached_common_events():
  for event_name in [PACKAGE_REMOVED, SANDBOX_PACKAGE_REMOVED,
                     PACKAGE_UNINSTALLED_DATA_CLEARED, PACKAGE_ADDED,
                     USER_REMOVED, RESTORE_START]:
    drain_one_cached_event(event_name)

drain_one_cached_event(event_name):
  get_common_event_extra_data_id_list(SA_ID, &mut ids, event_name)
  for id in ids:
    fetch_cached_event_data(id):                          // 先拉取，成功后才认领
      get_on_demand_reason_extra_date(id, &mut parcel)   // samgr 既有接口
      read_extra_data_parcel: [flag][code][data][wantJson] 布局 ipc read
      ylong_json::from_reader → (code, HashMap<String, String>)
    mark_extra_data_drained(id)                           // 认领（已认领则跳过）
    dispatch_cached_event(event_name, code, want)         // reason 路径同款 handler
      → handle_package_removed / handle_uninstall_data_cleared /
        handle_package_added / handle_user_removed(code) / handle_restore_start
```

- 仅用 samgr 既有接口（`get_common_event_extra_data_id_list` + `get_on_demand_reason_extra_date`）；解析在 asset 侧（`read_extra_data_parcel` + `ylong_json::from_reader`，keepdata_cache 同模式）
- `USER_REMOVED` 的 userId 在 CommonEventData code 字段（非 want）——fetch 透传 `(code, want)` 供其使用
- ylong spawn + AutoCounter（防处理期间 SA 被卸载，与 `handle_common_event` 同模式）
- 函数 ≤ 50 行：`drain_cached_common_events` / `drain_one_cached_event` / `fetch_cached_event_data` / `read_extra_data_parcel` 分层
- oldAppIds 为空串时现有 `split(GROUP_SEPARATOR)` 产出 `[""]`，无匹配行、无副作用（限制 2 经 samgr 修复后不再触发）

### 3.4 去重（已实现，claim-or-skip，2026-12-17）

reason 通道与 drain 通道会拿到**同一个 extraDataId**（同源 samgr 缓存）：两入口在 `mark_extra_data_drained`（进程内 `HashMap<i64, Instant>`，5 分钟 TTL）上竞争认领——先认领者处理，后来者跳过（`process_common_event_async` 开头与 `drain_one_cached_event` 循环各一处 claim 判断）。**SA 进程生命周期内 exactly-once**；SA 被杀重启后内存表清空、缓存（≤5 分钟）仍在则再消费一次（at-least-once 跨重启，幂等兜底）。runtime（CES 直投）通道拿不到 samgr 内部 id，无法参与对齐，维持幂等消化（窗口小）。

**认领时序（2026-12-17 修订，CR 严重项）**：drain 侧**先拉取成功再认领**——拉取失败不占用 id，留给 reason 通道或重启后的 drain 重试；否则 fetch 失败会把 exactly-once 退化为 zero-times（300s 内两通道全跳过）。

## 4. 实施清单

| # | 文件 | 改动 | 状态 |
| - | ---- | ---- | ---- |
| 1 | `sa_profile/8100.json` | `"cache-common-event": true` | Done（2026-12-16，待设备验证） |
| 2 | `start_event.rs` | `drain_cached_common_events` / `drain_one_cached_event`（先拉取后认领）/ `fetch_cached_event_data` + `read_extra_data_parcel`（**仅用 samgr 既有接口**：parcel 布局读 + `ylong_json::from_reader`）/ `mark_extra_data_drained` 去重 + UT（dedup / parcel 正常 / null flag）/ 6 事件 + USER_REMOVED 与 RESTORE_START handler 抽取 | Done（2026-12-17，待设备验证） |
| 3 | `start_event.rs handle_common_event` | 订阅后 spawn drain（与 reason 分发并行） | Done（2026-12-16，待设备验证） |
| 4 | ~~samgr 新增 `GetOnDemandReasonExtraDataMap` 绑定~~ | **已撤回**（2026-12-17：约束 samgr 零新增 API；safwk `Deserialize` impl 不可链已复现验证，改用 #2 现成接口方案） | Withdrawn |
| 5 | samgr 仓 `services/samgr/native/source/collect/common_event_collect.cpp` | `GetParamFromWant` 数组拼接（`,` join 对齐 `GROUP_SEPARATOR`，官方 `AAFwk::IArray::Query`+`Array::IsStringArray` 判定）——根治 oldAppIds 拍平 | Done；**跨仓前置依赖（唯一）**：samgr 需独立提交合入后本方案才完整生效 |
| 6 | `listener.rs` | `parse_old_app_ids_to_set` 内层逐 blob 判空（FFI 边界防御加固） | Done（2026-12-17） |

## 5. 测试要点

| # | 场景 | 预期 |
| - | ---- | ---- |
| T1 | SA 未启动 → 卸载 → SA 拉起 | drain 拉到 PACKAGE_REMOVED → wrap 执行 |
| T2 | SA 加载中（IPC 先拉起）→ 卸载事件到达（reason 被覆盖）→ 启动完成 | drain 拉回 → wrap 执行（**核心竞态复现**） |
| T3 | SA 未启动期间连续卸载 2 个应用 | drain 拉到 2 条 → 两次 wrap（多事件累积，对照 sticky 覆盖问题） |
| T4 | SA 正常运行时卸载 | CES 正常投递 + 缓存重复 → 幂等无副作用 |
| T5 | 事件后 >5 分钟才启动 SA | 缓存过期 → 拉空（预期行为，自愈兜底） |
| T6 | oldAppIds 数组经 drain | 为空串 → 血统 = 事件 appId（已知限制验证，不误伤） |
| T7 | eventName 过滤 | 非名单事件（CHARGING 等）不被拉取分发 |
| T8 | drain 执行期间 | AutoCounter 驻留 SA 不被提前卸载 |
| T9 | SA 未启动 → 删用户 → SA 拉起 | drain 拉到 USER_REMOVED → `delete_user_de_dir` + `notify_on_user_removed` 执行 |
| T10 | SA 未启动 → 恢复启动 → SA 拉起 | drain 拉到 RESTORE_START → `on_app_restore` 执行（want 解析 userId/bundleName/appIndex） |
| T11 | UT | `test_mark_extra_data_drained_dedup` / `test_read_extra_data_parcel`（正常布局 + null flag） |
| T12 | fetch 失败（注入 IPC 错误） | id 不被认领——reason 通道仍可处理（认领时序修订的回归验证） |

## 6. 开放问题

| # | 问题 | 倾向 |
| - | ---- | ---- |
| Q1 | oldAppIds 拍平根治路径 | ✅ 已解决（2026-12-16）：samgr `GetParamFromWant` 数组拼接（实施清单 #5） |
| Q2 | drain 触发面：仅 OnStart，或 loopevent(36h) 顺手也 drain | 倾向 loopevent 也 drain（成本一次 IPC，覆盖"SA 存活但订阅建立前漏"极窄场景） |
| Q3 | 机制成熟度：全仓 grep 未见生产 SA 调用 `GetCommonEventExtraDataIdlist`（仅测试/mock） | 上库前与 samgr 社区确认该接口的兼容性承诺 |
| Q4 | samgr 重启丢缓存 | 接受（自愈兜底）；与 reason 队列化（方案 D）合并向 samgr 提长期诉求 |
| Q5 | PACKAGE_ADDED 是否纳入 drain | 纳入（成本一致，覆盖重装场景同类竞态） |

## 7. 方案关系

- **主方案：本方案**（cache-common-event 拉取式，零跨仓）
- 备选：方案 E（`uninstall-event-reliability.md`，BMS dlopen 直连）——若 Q3 调研发现机制不可依赖时启用
- 已否决：sticky（广播副作用 / 按 action 覆盖 / 不持久化）
- 长期：samgr reason 队列化（方案 D，独立提案）
