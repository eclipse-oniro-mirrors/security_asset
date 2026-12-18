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

// Test-only stand-in for samgr's iservice_registry.h.
// It exposes just the subset privacy_identity_resolver.cpp uses and drives the
// manager/remote availability from PrivacyServiceMock::Platform().

#ifndef ASSET_PRIVACY_TEST_ISERVICE_REGISTRY_H
#define ASSET_PRIVACY_TEST_ISERVICE_REGISTRY_H

#include "bundle_mgr_interface.h"
#include "privacy_test_state.h"

#include <cstdint>
#include <memory>

namespace OHOS {

class PrivacyTestSystemAbilityManager {
public:
    std::shared_ptr<PrivacyTestRemoteObject> GetSystemAbility(int32_t systemAbilityId)
    {
        auto &state = PrivacyServiceMock::Platform();
        state.lastAbilityId = systemAbilityId;
        if (state.remoteUnavailable) {
            return nullptr;
        }
        return std::make_shared<PrivacyTestRemoteObject>();
    }
};

class SystemAbilityManagerClient {
public:
    static SystemAbilityManagerClient &GetInstance()
    {
        static SystemAbilityManagerClient client;
        return client;
    }

    std::shared_ptr<PrivacyTestSystemAbilityManager> GetSystemAbilityManager()
    {
        if (PrivacyServiceMock::Platform().managerUnavailable) {
            return nullptr;
        }
        return std::make_shared<PrivacyTestSystemAbilityManager>();
    }
};

} // namespace OHOS

#endif // ASSET_PRIVACY_TEST_ISERVICE_REGISTRY_H