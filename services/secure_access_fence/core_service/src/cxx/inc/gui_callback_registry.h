/*
 * Copyright (c) 2026 Huawei Device Co., Ltd.
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

#ifndef GUI_CALLBACK_REGISTRY_H
#define GUI_CALLBACK_REGISTRY_H

#include <cstdint>
#include <map>
#include <mutex>

#include "iremote_broker.h"
#include "iremote_object.h"
#include "refbase.h"

#include "saf_gui_fence.h"
#include "saf_result_code.h"

namespace OHOS::Security::SAF {

/**
 * @brief DeathRecipient that cleans up callbacks when the registering process dies.
 *
 * When OnRemoteDied fires, the dead caller's entry is removed from
 * GuiCallbackRegistry so the SA can unload normally.
 */
class GuiCallbackDeathRecipient : public IRemoteObject::DeathRecipient {
public:
    explicit GuiCallbackDeathRecipient(uint64_t callingUid) : callingUid_(callingUid) {}
    ~GuiCallbackDeathRecipient() override = default;
    void OnRemoteDied(const wptr<IRemoteObject> &object) override;

private:
    uint64_t callingUid_;
};

/**
 * @brief Registry for component click decision callbacks (IPC 506/507/508).
 *
 * Maintains a mapping from callingUid to IGuiCallback proxy. Used by the Service
 * layer to route ReportComponentClickDecision (IPC 507) back to the A app that
 * registered the callback via RegisterComponentClickCallback (IPC 506).
 *
 * Thread safety: std::recursive_mutex protects all operations.
 *
 * Lifecycle: lives as long as the Service process. The SA idle-unload check
 * queries IsEmpty() - the SA will not be unloaded while the registry is non-empty.
 * When a registering process dies, a DeathRecipient automatically removes its
 * callback so the SA can unload.
 */
class GuiCallbackRegistry {
public:
    /**
     * @brief Get the singleton instance.
     * @return The singleton instance reference.
     */
    static GuiCallbackRegistry &GetInstance();

    /**
     * @brief Register a callback for a calling UID.
     *
     * Registers a DeathRecipient on the callback's IRemoteObject so that the
     * entry is automatically removed if the registering process dies.
     *
     * @param callingUid The calling UID identifying the feedback channel.
     * @param callback The IGuiCallback proxy from the A app.
     * @return SAF_SUCCESS on success, SAF_ERR_GUI_SESSION_ALREADY_EXIST if callingUid already registered,
     *         SAF_ERR_NULL_PTR if callback is null.
     */
    int32_t Register(uint64_t callingUid, const GuiCallback &callback);

    /**
     * @brief Unregister a callback by calling UID.
     *
     * Also removes the DeathRecipient from the callback's IRemoteObject.
     *
     * @param callingUid The calling UID to remove.
     * @return SAF_SUCCESS on success, SAF_ERR_GUI_SESSION_NOT_FOUND if callingUid not found.
     */
    int32_t Unregister(uint64_t callingUid);

    /**
     * @brief Find a callback by calling UID.
     * @param callingUid The calling UID to look up.
     * @return The callback proxy, or nullptr if not found.
     */
    GuiCallback Find(uint64_t callingUid) const;

    /**
     * @brief Check whether the registry is empty (no callbacks registered).
     *
     * Used by the SA idle-unload check: if non-empty, the SA must not be unloaded.
     *
     * @return true if empty, false otherwise.
     */
    bool IsEmpty() const;

    /**
     * @brief Clear all registered callbacks. For testing and SA destruction only.
     */
    void Clear();

    /**
     * @brief Reset the singleton state for unit test isolation.
     * Intended for unit test SetUp/TearDown only; must not be called from production code.
     */
    static void ResetForTesting();

    /**
     * @brief Drop the death-recipient bookkeeping for one calling uid, leaving the
     *        callback itself registered.
     *
     * Production code keeps registry_ and deathRecipients_ in sync, so the
     * missing-record fallbacks in Unregister/Clear are unreachable through the
     * public API. This seam desynchronizes the maps on purpose so unit tests can
     * exercise those fallbacks. Intended for unit tests only; must not be called
     * from production code.
     *
     * @param callingUid The calling uid whose death-recipient record is dropped.
     */
    void DropDeathRecipientForTesting(uint64_t callingUid);

    /**
     * @brief Remove a callback by calling UID, called from DeathRecipient.
     *
     * Unlike Unregister, this does not attempt to RemoveDeathRecipient (the
     * remote object is already dead). It also removes the death recipient entry.
     *
     * @param callingUid The calling UID to remove.
     */
    void RemoveByDeath(uint64_t callingUid);

private:
    GuiCallbackRegistry() = default;
    ~GuiCallbackRegistry() = default;
    GuiCallbackRegistry(const GuiCallbackRegistry &) = delete;
    GuiCallbackRegistry &operator=(const GuiCallbackRegistry &) = delete;
    mutable std::recursive_mutex mutex_;
    std::map<uint64_t, GuiCallback> registry_;
    std::map<uint64_t, sptr<GuiCallbackDeathRecipient>> deathRecipients_;
};

} // namespace OHOS::Security::SAF

#endif // GUI_CALLBACK_REGISTRY_H
