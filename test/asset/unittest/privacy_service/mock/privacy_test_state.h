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

#ifndef ASSET_PRIVACY_TEST_STATE_H
#define ASSET_PRIVACY_TEST_STATE_H

#include <cstdint>
#include <string>

// Injectable state for the platform and HUKS stand-ins compiled into
// asset_privacy_service_test. "0" is HKS_SUCCESS; tests include
// hks_error_code.h to build the failure codes.
namespace PrivacyServiceMock {

struct PlatformState {
    int32_t accountStatus{0};
    int32_t userId{100};
    bool managerUnavailable{false};
    bool remoteUnavailable{false};
    bool interfaceUnavailable{false};
    int32_t bundleStatus{0};
    std::string appIdentifier{"com.ohos.privacy.test"};
    std::string appId{"com.ohos.privacy.test.appid"};
    int32_t appIndex{0};
    uint32_t bundleQueries{0};
    int32_t lastUid{-1};
    int32_t lastAbilityId{-1};
    int32_t lastAccountUid{-1};
};

struct HuksState {
    int32_t existResult{0};
    int32_t generateResult{0};
    int32_t initResult{0};
    int32_t updateResult{0};
    int32_t finishResult{0};
    uint32_t seedBytes{32};
    uint32_t exists{0};
    uint32_t generates{0};
    uint32_t inits{0};
    uint32_t finishes{0};
};

PlatformState &Platform();
HuksState &Huks();
void ResetMocks();

} // namespace PrivacyServiceMock

#endif // ASSET_PRIVACY_TEST_STATE_H