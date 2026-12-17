---
# phase_status: 提案状态机（Clarifying → AwaitingApproval → Approved / ChangesRequested / Blocked）
phase_status: approved
approval:
  status: "approved"
  approver: "yin yaode"
  evidence: "对话中明确批准 Define"
  approved_at: "2026-11-24"
  baseline_digest: ""
target_release:
  id: "7.1"
  status: proposed
# change_type: 变更类型（new-feature/enhancement/optimization/bugfix/refactor/deprecation）
change_type: "enhancement"
proposal_id: "20261128203313"
author: "yin yaode"
date: "2026-11-24"
---

# 需求文档

> 主文档只保存需求输入和已确认基线。澄清过程仅在 complex/critical，或出现澄清阻断、争议决策、跨 SIG/多仓协调时写入条件附录。

## 需求输入

### 基本信息

| 字段 | 内容 |
|------|------|
| 需求ID | 20261128203313（需求方暂无需求号，proposal_id 保留 draft 直至正式变更 ID 迁移） |
| 需求名称 | Asset 应用身份变更（APPID 迁移）适配 |
| 来源 | 需求方口头描述（BMS APPID 变更特性联动） |
| 提出人 | yin yaode |
| 目标发行版本 | OpenHarmony 7.1 |
| 候选 Profile | none |
| 优先级 | 待确认 |
| Define 阶段状态 | Clarifying |

### 原始描述

**背景**：应用的 APPID（BMS 分配的唯一身份标识）可能发生变化。APPID 是 Asset 系统中唯一索引用户身份的关键字段——数据库按 APPID 分库、加密的 AAD（Additional Authenticated Data）以 APPID 为组成部分。APPID 变更后，旧 APPID 关联的数据将无法被新 APPID 的应用访问（库定位失败 + AAD 校验失败双重阻断）。

**场景一：应用在装时的 APPID 变更**

- 输入：BMS 调用 Asset 新增接口，传入新 APPID 和老 APPID
- 处理：Asset 对老 APPID 的数据进行升级（DE/CE 库数据迁移 + HUKS 密钥 AAD 变更），涉及一次开调闭（Asset 开源模块调用闭源加密模块）
- 输出：升级完成后应用以新 APPID 继续查询原有数据

**场景二：应用已卸载（keepData 保留 / IS_PERSISTENT=true）时的 APPID 变更**

- 问题：应用已卸载，APPID 变化后 BMS 不保留历史映射，不会发 APPID 变更通知
- 卸载时处理：获取该应用的 **appIdentifier**（比 APPID 更稳定的标识），将该应用所有数据（CE+DE）的加密保护从 APPID-based AAD **升级为 appIdentifier-based AAD**
- 重装时处理：应用以新 APPID 安装回来，将数据从 appIdentifier-based AAD **替换回新 APPID-based AAD**（同样涉及开调闭）
- 注意：重装后不会再收到 APPID 变更通知，因为 BMS 已无历史信息

**数据库变更**：Asset 全部数据表新增一个**可空的 `appIdentifier` 字段**——非空表示该条数据处于"appIdentifier-AAD 过渡态"（已卸载保留中，等待重装回迁）。

**升级时机矩阵**（事件丢失容错）：

| 时机 | 触发方 | 动作 | 目的 |
|------|--------|------|------|
| APPID 变更通知（在装） | BMS 调用新接口 | 老APPID→新APPID 直接迁移 | 在装应用身份变更 |
| 卸载（keepData / IS_PERSISTENT） | Asset 卸载事件 | APPID-AAD → appIdentifier-AAD | 为重装后可能的 APPID 变化做准备 |
| 重装 | Asset 安装事件 | appIdentifier-AAD → 新APPID-AAD | 恢复正常访问 |
| 运行时自愈（查询/写入路径） | Asset 内部 | 检测 appIdentifier 非空条目 > 0 → 尝试升级 → 无论成败继续 | 事件丢失兜底 |
| 应用安装（一般安装） | Asset 安装事件 | 尝试升级 | 补充时机 |

**输出**：NA（纯系统侧行为，无对外 API 变更——场景一的新接口为 InnerAPI/系统内部接口）

## 附录：澄清与决策记录（条件启用）

> 本变更复杂度=复杂（加密 AAD 体系变更 + 数据库 schema 演进 + 开闭源交互 + 多升级时机状态机），触发本附录。

### 初始假设

| 假设 | 验证方式 | 状态 |
|------|----------|------|
| appIdentifier 是 BMS 提供的稳定标识，同一应用签名不变则 appIdentifier 不变 | BMS 接口文档/需求方确认 | 待验证 |
| AAD 变更需要"解密→新 AAD 重新加密"完整流程（非密钥派生参数调整） | HUKS 接口确认 | 待验证 |
| DE 和 CE 库都需要新增 appIdentifier 字段 | 数据库 schema 确认 | 待验证 |
| 开调闭接口由闭源侧提供（Asset 调用），非 Asset 侧实现加密算法 | 闭源模块接口确认 | 待验证 |
| keepData 卸载场景已在上一需求实现（本需求复用其事件通路） | 已验证（20260916754428） | 已确认 |
| 场景一的新接口为系统内部接口（InnerAPI/SystemAPI），非 Public API | 需求方确认 | 待验证 |

### 澄清问题

| 编号 | 问题 | 为什么需要澄清 | 状态 |
|------|------|---------------|------|
| Q-1 | appIdentifier 的确切格式与获取方式：从 BMS 事件的哪个字段/want 参数获取？是否有专门接口？ | 决定卸载时如何取得该值 | 已澄清（2026-11-24：BMS 三个卸载事件均带 want 参数 appIdentifier（BMS 源码 bundle_common_event_mgr.cpp:327/L710）；格式见 BMS 仓 BundleInfo.appIdentifier；如需查询接口后续由 BMS 新增） |
| Q-2 | "开调闭"的具体接口契约：闭源侧提供什么函数签名？参数？错误码？同步/异步？ | 决定调用链与容错设计 | 已澄清（2026-11-24：参考 EventType::WrapData 的 process_event 调用（upgrade_operator.rs:273），闭源侧执行 AAD 变更并返回密文，Asset 不感知解密过程） |
| Q-3 | AAD 变更的技术路径：是"旧密钥解密 → 新 AAD 加密"还是"HUKS 密钥别名变更 + AAD 更新"？HUKS 是否支持 AAD-only 变更（不解密重加密）？ | 决定性能影响与实现复杂度 | 已澄清（2026-11-24：HUKS 支持直接更新 AAD，闭源侧内部处理解密→新 AAD 加密，Asset 仅传入旧密文获取新密文） |
| Q-4 | 数据库新增 appIdentifier 字段的范围：仅 owner 表？还是包括群组表、adapt_cloud 表？字段名与类型？ | 决定 schema 演进与升级路径 | 已澄清（2026-11-24：仅 owner 表新增可空 appIdentifier 字段；群组表待定（暂不涉及）；adapt_cloud 表不涉及） |
| Q-5 | 场景一的 BMS 调用接口：是 IPC（systemAbility 调用）还是 common event？接口签名？ | 决定接口层设计 | 已澄清（2026-11-24：因 Asset 底层调 BMS 存在循环依赖，BMS 侧通过 dlopen 加载 Asset 提供的 so 来调用新接口） |
| Q-6 | 运行时自愈路径的触发频率：每次 query/add 都检查？还是按 SA 启动/定时检查？ | 决定性能影响（查询热路径不能加额外开销） | 已澄清（2026-11-24：每次打开数据库时执行——检查 appIdentifier 非空条目 > 0 则尝试升级，无论成败继续） |
| Q-7 | 群组数据的处理：群组库数据是否也有 APPID-AAD？APPID 变更时群组数据怎么处理？ | 群组库共享，多个应用身份可能同时关联 | 已澄清（2026-11-24：群组 AAD 用 developerId+groupId 非 APPID，经核实不涉及——见 common.rs:198 build_aad 的 AAD_ATTR 与群组构造逻辑） |
| Q-8 | HUKS 密钥的处理：APPID 变更后 owner 密钥是否需要重新生成？还是仅变更 AAD？密钥别名是否含 APPID？ | 决定密钥迁移方案 | 已澄清（2026-11-24：变更后老密钥删除，新密钥需新创建） |
| Q-9 | 升级失败的补偿：运行时自愈路径"无论成功与否都继续"——失败后是否记录状态避免每次都重试？ | 决定自愈的效率和副作用 | 已澄清（2026-11-24：自愈失败正常往下走（数据库正常打开），记录打点即可，不做重试阻断） |
| Q-10 | 正式需求编号 | 流程登记 | 部分澄清（2026-11-24：暂用 20261128203313 占位，需求号后续补充） |

### 方案取舍（已确认）

| 方案 | 核心思路 | 优势 | 风险/代价 | 结论 |
|------|----------|------|-----------|------|
| A-1 | 卸载时升级为 appIdentifier-AAD + 重装时回迁 + 运行时自愈 | 完整覆盖所有场景 | 卸载/重装路径引入额外加解密开销；schema 演进（新增字段） | **已确认（2026-11-24）** |
| A-2 | 仅靠 BMS 的 APPID 变更通知（不做卸载/重装/自愈） | 实现简单 | 卸载保留场景完全遗漏（BMS 不发通知） | 不满足需求 |
| A-3 | 全量改用 appIdentifier 替代 APPID 作为 AAD | 一次性解决 | 影响面过大 | 备选（演进方向） |

### 架构级澄清（2026-11-24 补充）

| 编号 | 问题 | 结论 |
|------|------|------|
| Q-11 | dlopen 的进程模型 | **方案 B（IPC 转发）**：BMS dlopen so → so 内通过 IPC 调 Asset SA → Asset 自行处理。SA 未启动时 IPC 请求自动拉起（按需启停机制已保障） |
| Q-12 | 数据库文件名是否变更 | **不改**。库名 = `Hap_{bundleName}_{appIndex}.db`（bundleName 不变），APPID 变更只影响公钥哈希部分（在 appId 参数中），**索引到的仍是同一个数据库** |
| Q-13 | keepdata.cache 交叉影响 | **顺便修复**：keepdata.cache 新增 appIdentifier 字段。卸载保留时记录 appIdentifier → 重装后按 appIdentifier 升级回新 APPID → keepdata 标记同步更新。上一需求未商用，直接在同一变更中处理 |
| Q-14 | schema 演进方式 | **ALTER TABLE**（参考既有 DB_UPGRADE_VERSION 机制，版本号 +1）；已有数据 appIdentifier 为空不迁移（无历史可迁） |
| Q-15 | 自愈触发点 | **Database::build() 时**：每次只多查一条 `appIdentifier 非空条数 > 0`（单条 SQL COUNT 查询），性能影响可控 |

### 澄清结论

- [x] Q-1 ~ Q-9 已关闭（2026-11-24 需求方澄清）；Q-10 部分关闭（20261128203313 占位）
- [x] Q-11 ~ Q-15 架构级问题已关闭（2026-11-24 需求方澄清）
- [x] 方案取舍确认（A-1：卸载升级 appIdentifier-AAD + 重装回迁 + 运行时自愈）

**结论：** 基线候选完成（phase_status = awaiting_approval，待批准后进入 Specify）
