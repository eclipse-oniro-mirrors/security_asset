---
id: 20261203184231
type: enhancement
title: "Asset 老 appId 数据升级（PACKAGE_CHANGED 主动升级 + not_found 兜底升级）"
spec_schema: ohos-sdd/v1
profile: none
complexity: complex
lineage: new-on-legacy
status: implementing
owner: "TBD"
source_issue: ""
proposal_id: "20261203184231"
archive_path: ""
design_docs_pr: ""
phase_approvals:
  define:
    approved: true
    approver: "用户（OQ-1~OQ-6 会话拍板）"
    approved_at: "2026-12-03"
  specify:
    approved: true
    approver: "用户（目标二语义修正：五接口、升级后重试）"
    approved_at: "2026-12-03"
  design:
    approved: true
    approver: "用户（ADR-1~ADR-10 随 OQ 决策确认）"
    approved_at: "2026-12-03"
  plan:
    approved: false
    approver: ""
    approved_at: ""
  review:
    approved: false
    approver: ""
    approved_at: ""
created_at: "2026-12-03"
updated_at: "2026-12-03"
related: ["20260916754428"]
related_tasks: []
related_decisions: []
subprofiles: []
profile_source: owner
code_refs:
  - "services/asset/os_dependency/inc/system_event_wrapper.h"
  - "services/asset/os_dependency/src/system_event_wrapper.cpp"
  - "services/asset/os_dependency/inc/bms_wrapper.h"
  - "services/asset/os_dependency/src/bms_wrapper.cpp"
  - "services/asset/common/src/old_app_id.rs"
  - "services/asset/common/src/lib.rs"
  - "interfaces/inner_kits/plugin_interface/asset/src/plugin_interface.rs"
  - "services/asset/core_service/src/operations/old_appid_upgrade.rs"
  - "services/asset/core_service/src/operations.rs"
  - "services/asset/core_service/src/common_event/start_event.rs"
  - "services/asset/core_service/src/common_event/listener.rs"
  - "services/asset/core_service/src/operations/operation_query.rs"
  - "services/asset/core_service/src/operations/operation_pre_query.rs"
  - "services/asset/core_service/src/operations/operation_remove.rs"
  - "services/asset/core_service/src/operations/operation_update.rs"
  - "services/asset/core_service/src/operations/operation_add.rs"
  - "sa_profile/8100.json"
test_plan: "test-plan.md"
commits: []
---

# Manifest 说明

- 完整合并版方案（含代码事实基线/时序图/边界/安全/性能）：`docs/old_appid_data_upgrade_sdd.md`
- 事件机制依据：`docs/package_changed_old_appids_solution.md`
- 待补：owner 登记人、source_issue、门禁编译证据（evidence/checks）、review 工件。
