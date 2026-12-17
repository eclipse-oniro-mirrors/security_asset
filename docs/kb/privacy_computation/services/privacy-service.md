# 隐私计算服务侧模块 Context

> 文档版本：v1.0
> 更新时间：2026-12-11
> 来源：`services/asset/privacy/`（构建目标 `asset_privacy`）

## 定位

asset_service 进程内的隐私计算实现，以 C ABI（`AssetGenPrivacyTarget`/`AssetDecryptPrivacyCiphertext`）对 Rust Stub 暴露。职责：入参校验、调用者身份解析（查询应用身份与 OS account）、HUKS 根密钥准备、调用协议库。不在本层做协议运算。

## 快速路由

### 源码入口

| 关注点 | 稳定路径 | 说明 |
|--------|----------|------|
| C ABI 实现 | `services/asset/privacy/src/privacy_service.cpp` | 两个 `extern "C"` 入口 |
| C ABI 声明 | `services/asset/privacy/inc/privacy_request.h` | 带 uid 参数的服务侧契约 |
| 身份解析 | `services/asset/privacy/src/privacy_identity_resolver.cpp`、`inc/privacy_identity_resolver.h` | 查询并选择应用身份，构造派生材料 |
| HUKS 种子派生 | `services/asset/privacy/src/huks_seed_deriver.cpp`、`inc/huks_seed_deriver.h` | `HuksSeedDeriver : internal::IHeSeedDeriver` |
| 构建目标 | `services/asset/privacy/BUILD.gn` | 静态库 `asset_privacy` |
| 上游分发 | `services/asset/core_service/src/privacy.rs` | Rust Stub 按 IPC 码调用本模块 C ABI |

### 外部依赖入口

| 依赖 | 构建目标 | 用途 |
|------|----------|------|
| HUKS | `huks:libhukssdk` | CE 命名空间根密钥派生 |
| OS 账户 | `os_account:os_account_innerkits` | uid → userId 解析 |
| IPC | `ipc:ipc_single` | 系统服务通信 |
| BMS / SAMgr | `bundle_framework:appexecfwk_core`、`bundle_framework:appexecfwk_base`、`samgr:samgr_proxy` | 按真实调用 UID 查询应用身份 |

### 测试入口

| 测试 | 稳定路径 |
|------|----------|
| HUKS 种子派生 | `test/asset/unittest/privacy_root/` |
| SA 边界（null 参数/超限/错误码路径） | `test/asset/unittest/privacy_coverage/` |

## 安全边界要点

- HE 种子根密钥固定别名存于调用者 OS account 的 **HUKS CE 命名空间**，根密钥字节不出 HUKS；派生输入包含完整调用者身份的 materialHash
- 根密钥策略不对称：`genPrivacyTarget` 允许 `CREATE_IF_MISSING` 创建；`decryptCiphertext` 要求 `REQUIRE_EXISTING`，缺失即失败（防止未初始化用户解密）
- provider 注册（`internal::SetHeSeedDeriver`）用函数级静态量保证每个 SA 进程仅注册一次
- uid/userId 等身份字段日志走 `%{private}u`，不外显

## 常见问题定位

| 问题 | 优先查看 |
|------|----------|
| `PRIVACY_PROTOCOL_INTERNAL_ERROR` 且日志含身份解析失败 | `privacy_identity_resolver.cpp` 的账户与应用身份查询 |
| 解密报根密钥缺失 | `huks_seed_deriver` 的 `REQUIRE_EXISTING` 策略——先执行过 genPrivacyTarget 才可解密 |
| CE 命名空间/多用户问题 | `HuksSeedDeriver::Derive` 的 userId 选命名空间逻辑 |
| 输出超限 | `privacy_service.cpp` 的 capacity 校验与 `privacy_limits.h` 常量 |

## 数据流

```
core_service/src/privacy.rs（Rust Stub，Binder UID）
  → AssetGenPrivacyTarget / AssetDecryptPrivacyCiphertext（C ABI）
  → PrepareIdentity（查询应用身份、appIndex、userId，构造 keyMaterial）→ PrepareRootKey（HUKS CE）
  → privacy_protocol::GenPrivacyTarget / DecryptCiphertext
  → 结果拷回 PrivacyBuffer
```

## 应用身份与派生材料

第一、第三接口共用 Asset SA 的身份解析逻辑。UID 来自原有 IPC 调用链，用于查询调用应用与账户，
应用标识和 appIndex 不接受业务方指定。BMS 一次查询返回 appIdentifier、appId、appIndex。
查询成功且 appIdentifier 为空时才使用 appId；查询失败直接返回错误。
两个标识均为空或 appIndex 为负时拒绝请求。

服务侧按顺序拼接：选中的应用标识、下划线、十进制 appIndex、固定四字节大端 userId、
固定 32 字节 salt（字节值从 0 到 31）。UID 本身不再参与派生。
协议库仅对集成方提供的 keyMaterial 计算 SHA-256 摘要，再调用注入的派生实现；
不查询 BMS、不选择身份来源、不定义应用实例编码规则。
HUKS 仍通过 userId 选择 CE 命名空间，以摘要作为 HKDF salt 派生 HE seed。
固定 salt 和应用标识属于派生输入，不是根密钥；根密钥仍由 HUKS 保管。

## 支持范围与限制

本次不改变 JS 接口、IPC 契约或密文序列化格式，不增加身份来源标记或身份选择持久化。
加密与解密要求所选身份值、appIndex、userId 及 HUKS 根密钥保持一致。

- appIdentifier 持续非空且不变时，appId 改变不影响派生材料。
- appIdentifier 持续为空时使用 appId，要求 appId 本身不变。
- 不支持加密时缺失 appIdentifier、解密时补充 appIdentifier，以及反向移除的场景。
  身份来源切换可能导致 seed 改变，无法保证恢复已有查询，业务需重新发起查询。
- 不支持所选身份值变化后恢复旧查询，不在解密失败后尝试另一个标识。
- 不提供历史 UID 派生密文的迁移或恢复能力；HE 解密不能作为可靠的密钥正确性判据。
- 本次修改针对开源软实现，闭源 TA 路径不在范围内。

## 相关主题

- [隐私计算架构](../architecture/overview.md)
- [隐私计算协议库](../protocol/privacy-protocol.md)
- [FFI/IPC 客户端](../frameworks/ipc-client.md)
- [Asset 服务架构](../../asset/architecture/service.md)
