# Registry

> 全局索引，记录本仓所有变更的状态和关系。新增或归档任何变更/ADR 都必须更新本文件。

| ID | Type | Title | Release | Profile | Lineage | Status | Related | Path |
|----|------|-------|---------|---------|---------|--------|---------|------|
| 20260905541319 | feature | 任务级身份凭证支撑 Agent 长时/定时任务在锁屏下执行 | OpenHarmony 7.1 | none | new-on-legacy | verifying | — | `.codespec/changes/20260905541319` |
| 20260916754428 | enhancement | Asset 适配用户卸载保留数据 | OpenHarmony 7.1 | none | new-on-legacy | implementing | — | `.codespec/changes/20260916754428` |
| 20261128203313 | enhancement | Asset 应用身份变更（APPID 迁移）适配（含与 20261203184231 的合并对齐：spec-merged-draft v4，dlopen/probe 双入口 + 卸载全库过渡态 + PACKAGE_ADDED 安装回迁） | TBD | none | new-on-legacy | implementing | 20261203184231 | `.codespec/changes/20261128203313` |
| 20261130213735 | enhancement | 任务身份凭证 allowableDuration 支持 -1 无时限（对齐 user_auth INFINITE_DURATION） | OpenHarmony 7.1 | none | derives-from:20260905541319 | verifying | 20260905541319 | `.codespec/changes/20261130213735` |
| 20261203184231 | enhancement | Asset 老 appId 数据升级（PACKAGE_CHANGED 主动升级 + not_found 兜底升级） | OpenHarmony 7.1 | none | new-on-legacy | implementing | 20260916754428 | `.codespec/changes/20261203184231` |
| 20261210181207 | enhancement | INSTANT 任务使用周期 authToken，Retrieve 按 IAM token 类型兑换实时 token | OpenHarmony 7.1 | none | derives-from:20261130213735 | implementing | 20261130213735 | `.codespec/changes/20261210181207` |