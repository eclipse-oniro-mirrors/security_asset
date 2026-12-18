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

// Test-only stand-in for bundle_framework's bundle_mgr_interface.h.
// privacy_identity_resolver.cpp is compiled into the test binary, so the
// application identity lookup is redirected here and every QueryApplicationIdentity
// branch can be scripted without a deployed BMS.

#ifndef ASSET_PRIVACY_TEST_BUNDLE_MGR_INTERFACE_H
#define ASSET_PRIVACY_TEST_BUNDLE_MGR_INTERFACE_H

#include "privacy_test_state.h"

#include <cstdint>
#include <memory>
#include <string>

namespace OHOS {

struct PrivacyTestRemoteObject final {};

namespace AppExecFwk {

struct AssetGroupInfo {
    std::string appIdentifier;
    std::string appId;
    int32_t appIndex{0};
};

class IBundleMgr {
public:
    int32_t GetAssetGroupsInfo(int32_t uid, AssetGroupInfo &info)
    {
        auto &state = PrivacyServiceMock::Platform();
        ++state.bundleQueries;
        state.lastUid = uid;
        info.appIdentifier = state.appIdentifier;
        info.appId = state.appId;
        info.appIndex = state.appIndex;
        return state.bundleStatus;
    }
};

} // namespace AppExecFwk

template<typename T>
std::shared_ptr<T> iface_cast(const std::shared_ptr<PrivacyTestRemoteObject> &)
{
    if (PrivacyServiceMock::Platform().interfaceUnavailable) {
        return nullptr;
    }
    return std::make_shared<T>();
}

} // namespace OHOS

#endif // ASSET_PRIVACY_TEST_BUNDLE_MGR_INTERFACE_H