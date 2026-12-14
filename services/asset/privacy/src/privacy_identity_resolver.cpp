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

#include "privacy_identity_resolver.h"

#include "bundle_mgr_interface.h"
#include "iservice_registry.h"
#include "os_account_manager.h"
#include "privacy_error_code.h"
#include "privacy_log.h"
#include <limits>
#include <utility>

namespace OHOS::Security::PrivacyComputation {
namespace {
constexpr int32_t BUNDLE_MANAGER_SA_ID = 401;
constexpr char APP_IDENTITY_SEPARATOR = '_';
constexpr size_t FIXED_SALT_BYTES = 32;
constexpr size_t BITS_PER_BYTE = 8;

int32_t QueryApplicationIdentity(int32_t uid, ApplicationIdentity &application)
{
    auto manager = SystemAbilityManagerClient::GetInstance().GetSystemAbilityManager();
    if (manager == nullptr) {
        LOGE("Privacy identity system ability manager is unavailable");
        return PRIVACY_PROTOCOL_INTERNAL_ERROR;
    }
    auto remote = manager->GetSystemAbility(BUNDLE_MANAGER_SA_ID);
    if (remote == nullptr) {
        LOGE("Privacy identity bundle manager is unavailable");
        return PRIVACY_PROTOCOL_INTERNAL_ERROR;
    }
    auto bundleManager = iface_cast<AppExecFwk::IBundleMgr>(remote);
    if (bundleManager == nullptr) {
        LOGE("Privacy identity bundle manager interface is unavailable");
        return PRIVACY_PROTOCOL_INTERNAL_ERROR;
    }
    AppExecFwk::AssetGroupInfo info;
    const auto ret = bundleManager->GetAssetGroupsInfo(uid, info);
    if (ret != 0) {
        LOGE("Privacy application identity query failed, ret=%{public}d", ret);
        return PRIVACY_PROTOCOL_INTERNAL_ERROR;
    }
    application = {std::move(info.appIdentifier), std::move(info.appId), info.appIndex};
    return PRIVACY_PROTOCOL_SUCCESS;
}
} // namespace

int32_t BuildIdentityMaterial(const ApplicationIdentity &application, uint32_t userId, Bytes &material)
{
    if (application.appIndex < 0) {
        LOGE("Privacy application index is invalid");
        return PRIVACY_PROTOCOL_INVALID_ARGUMENT;
    }
    std::string selectedIdentity = application.appIdentifier;
    if (selectedIdentity.empty()) {
        selectedIdentity = application.appId;
        if (selectedIdentity.empty()) {
            LOGE("Privacy application identifiers are both empty");
            return PRIVACY_PROTOCOL_INVALID_ARGUMENT;
        }
        LOGI("Privacy identity uses appId fallback");
    } else {
        LOGI("Privacy identity uses appIdentifier");
    }
    const std::string instanceIdentity = selectedIdentity + APP_IDENTITY_SEPARATOR +
        std::to_string(application.appIndex);
    Bytes encoded(instanceIdentity.begin(), instanceIdentity.end());
    for (size_t i = 0; i < sizeof(userId); ++i) {
        encoded.push_back(static_cast<uint8_t>(userId >> ((sizeof(userId) - 1 - i) * BITS_PER_BYTE)));
    }
    for (size_t i = 0; i < FIXED_SALT_BYTES; ++i) {
        encoded.push_back(static_cast<uint8_t>(i));
    }
    material = std::move(encoded);
    return PRIVACY_PROTOCOL_SUCCESS;
}

int32_t PrepareIdentity(uint32_t uid, CallerIdentity &identity)
{
    if (uid > static_cast<uint32_t>(std::numeric_limits<int32_t>::max())) {
        LOGE("Privacy caller UID exceeds OSAccount integer range");
        return PRIVACY_PROTOCOL_INVALID_ARGUMENT;
    }
    int32_t userId = -1;
    const auto ret = AccountSA::OsAccountManager::GetOsAccountLocalIdFromUid(static_cast<int32_t>(uid), userId);
    if (ret != 0 || userId < 0) {
        LOGE("Privacy caller OS account query failed, ret=%{public}d", ret);
        return PRIVACY_PROTOCOL_INTERNAL_ERROR;
    }
    ApplicationIdentity application;
    auto status = QueryApplicationIdentity(static_cast<int32_t>(uid), application);
    if (status != PRIVACY_PROTOCOL_SUCCESS) {
        return status;
    }
    Bytes material;
    status = BuildIdentityMaterial(application, static_cast<uint32_t>(userId), material);
    if (status != PRIVACY_PROTOCOL_SUCCESS) {
        return status;
    }
    identity = {static_cast<uint32_t>(userId), std::move(material)};
    LOGI("Privacy caller identity prepared");
    return PRIVACY_PROTOCOL_SUCCESS;
}
} // namespace OHOS::Security::PrivacyComputation
