# SAF NAPI 弹窗依赖说明：ace_engine 与 eventhandler

> 文档版本：v1.0
> 更新时间：2026-11-09
> 来源：`frameworks/secure_access_fence/js/napi/BUILD.gn`、`bundle.json`

## 定位

`ace_engine` 与 `eventhandler` 两个组件依赖仅被 SAF NAPI 模块 `libabilitytoolaccessctrl_napi` 使用，服务于 `requestControlAppPermission` 接口的系统授权弹窗流程。Asset 核心服务与 inner_api 均不依赖它们。

## 依赖声明位置

| 位置 | 内容 |
|------|------|
| `bundle.json` 的 `component.deps.components` | 声明 `ace_engine`、`eventhandler` 两个组件依赖 |
| `frameworks/secure_access_fence/js/napi/BUILD.gn:45` | `ace_engine:ace_uicontent` |
| `frameworks/secure_access_fence/js/napi/BUILD.gn:46` | `eventhandler:libeventhandler` |

## 各依赖用途

### ace_engine（`ace_engine:ace_uicontent`）

- **头文件**：`#include "ui-content.h"`（`agent_fence_napi.cpp:33`），命名空间 `OHOS::Ace`
- **作用**：获取当前 Ability 的 `UIContent`，并通过它 `CreateModalUIExtension` 拉起系统级模态 UI Extension（即控制权限的授权弹窗）
- **关键调用**：
  - `GetUIContentFromContext()`（`agent_fence_napi.cpp:664`）：从 NAPI context 引用取出 `AbilityContext`，调用 `abilityContext->GetUIContent()`
  - `CreateUIExtensionMainThread()`（`agent_fence_napi.cpp:690`）：构造 `OHOS::Ace::ModalUIExtensionConfig`（`isProhibitBack=true`、`isModalRequestFocus=false`），调用 `uiContent->CreateModalUIExtension(want, callbacks, config)` 创建弹窗会话
  - `CloseModalUIExtensionMainThread()`：关闭弹窗会话
- **一句话**：依赖 ArkUI 的 `UIContent` / `ModalUIExtension` 能力来弹出"应用控制权限请求"对话框

### eventhandler（`eventhandler:libeventhandler`）

- **头文件**：`#include "event_handler.h"`（`agent_fence_napi.cpp:35`），命名空间 `OHOS::AppExecFwk`
- **作用**：弹窗的创建/关闭必须在 UI 主线程执行。代码在 NAPI 异步线程中创建绑定到主线程 EventRunner 的 `EventHandler`，再用 `PostSyncTask` 把任务同步投递到主线程
- **关键调用**：
  - `PopDialogAndWaitResult()`（`agent_fence_napi.cpp:888`）：
    ```cpp
    asyncContext->handler = std::make_shared<OHOS::AppExecFwk::EventHandler>(
        OHOS::AppExecFwk::EventRunner::GetMainEventRunner());
    ```
  - `CreateUIExtensionMainThread()` 末尾（`agent_fence_napi.cpp:726`）：`ctx->handler->PostSyncTask(task, "SAF:CreateUIExtensionMainThread")`
- **一句话**：用主线程 `EventHandler` 把弹窗任务同步投递到 UI 主线程，满足 ArkUI 操作的线程约束

## 两者协作关系

```
NAPI 异步线程
   │
   │  EventHandler(PostSyncTask)  ──►  UI 主线程
   │                                       │
   │                                       │  UIContent.CreateModalUIExtension
   │                                       │  ▼
   │                                       │  系统授权弹窗（Modal UI Extension）
   │   ◄────────────────────────────────────┘
   │           (等待用户决策，回调返回结果)
   ▼
返回 JS
```

`eventhandler` 负责"切到主线程"，`ace_engine` 负责"在主线程上拉起/关闭 ArkUI 模态弹窗"，二者共同支撑 `requestControlAppPermission` 在异步调用中弹出系统授权 UI 并等待用户决策。

## 维护提示

- 这两个依赖仅在 NAPI 模块（`libabilitytoolaccessctrl_napi`）被引用；从 `bundle.json` 删除将导致该 NAPI 编译失败
- 若未来 `requestControlAppPermission` 弹窗实现方式变更（例如改用其它弹窗机制），需同步评估这两个依赖是否仍需要
- 新增其它需要在主线程操作 ArkUI 的 NAPI 接口时，可参考 `GetUIContentFromContext` + `EventHandler::PostSyncTask` 的组合模式

## 相关主题

- [SAF NAPI 绑定模块 Context](./napi-bindings.md)
- [安全访问围栏架构](../architecture/service.md)
