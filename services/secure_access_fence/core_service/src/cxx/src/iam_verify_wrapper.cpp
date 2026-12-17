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

#include "wrapper.rs.h"
#include "iam_verify_wrapper.h"

#include <chrono>
#include <future>
#include <memory>
#include <mutex>
#include <vector>

#include "saf_log.h"
#include "saf_secure_clear.h"

#ifdef SAF_SUPPORT_USER_AUTH_FRAMEWORK
#include "user_access_ctrl_client.h"
#include "user_access_ctrl_client_callback.h"
#include "attributes.h"
#include "iam_common_defines.h"

using namespace OHOS::UserIam::UserAuth;
#endif

namespace OHOS {
namespace Security {
namespace SAF {

#ifdef SAF_SUPPORT_USER_AUTH_FRAMEWORK
constexpr int32_t IAM_VERIFY_RESULT_NOT_SET = -1;
constexpr int32_t IAM_VERIFY_RESULT_TIMEOUT = -2;
constexpr int32_t IAM_VERIFY_TIMEOUT_MS = 5000;

struct IamVerifyAsyncResult {
    int32_t resultCode {IAM_VERIFY_RESULT_NOT_SET};
    std::vector<uint8_t> challenge;
    uint32_t authTrustLevel {0};
    int32_t tokenType {0};
};

struct IamRedeemAsyncResult {
    int32_t resultCode {IAM_VERIFY_RESULT_NOT_SET};
    std::vector<uint8_t> token;
};

class VerifyTokenCallbackWrapper final : public VerifyTokenCallback {
public:
    explicit VerifyTokenCallbackWrapper(std::weak_ptr<std::promise<IamVerifyAsyncResult>> weakPromise)
        : weakPromise_(weakPromise) {}

    virtual ~VerifyTokenCallbackWrapper() = default;

    void OnResult(int32_t result, const Attributes &extraInfo) override
    {
        std::call_once(flag_, [this, result, &extraInfo]() {
            IamVerifyAsyncResult verifyResult;
            verifyResult.resultCode = result;
            if (result == SUCCESS) {
                extraInfo.GetUint8ArrayValue(Attributes::ATTR_CHALLENGE, verifyResult.challenge);
                extraInfo.GetUint32Value(Attributes::ATTR_AUTH_TRUST_LEVEL, verifyResult.authTrustLevel);
                extraInfo.GetInt32Value(Attributes::ATTR_TOKEN_TYPE, verifyResult.tokenType);
            }
            if (auto sharedPromise = weakPromise_.lock()) {
                sharedPromise->set_value(verifyResult);
            }
        });
    }

private:
    std::once_flag flag_{};
    std::weak_ptr<std::promise<IamVerifyAsyncResult>> weakPromise_;
};

class RedeemTokenCallbackWrapper final : public VerifyTokenCallback {
public:
    explicit RedeemTokenCallbackWrapper(std::weak_ptr<std::promise<IamRedeemAsyncResult>> weakPromise)
        : weakPromise_(weakPromise) {}

    virtual ~RedeemTokenCallbackWrapper() = default;

    void OnResult(int32_t result, const Attributes &extraInfo) override
    {
        std::call_once(flag_, [this, result, &extraInfo]() {
            IamRedeemAsyncResult redeemResult;
            redeemResult.resultCode = result;
            if (result == SUCCESS) {
                extraInfo.GetUint8ArrayValue(Attributes::ATTR_SIGNATURE, redeemResult.token);
            }
            if (auto sharedPromise = weakPromise_.lock()) {
                sharedPromise->set_value(redeemResult);
            }
        });
    }

private:
    std::once_flag flag_{};
    std::weak_ptr<std::promise<IamRedeemAsyncResult>> weakPromise_;
};

IamVerifyResult VerifyAuthToken(const rust::Vec<uint8_t> &authToken, uint64_t allowableDurationMs)
{
    IamVerifyResult ret = {};
    if (authToken.empty()) {
        ret.result_code = IAM_VERIFY_RESULT_NOT_SET;
        return ret;
    }

    std::vector<uint8_t> token(authToken.begin(), authToken.end());
    auto sharedPromise = std::make_shared<std::promise<IamVerifyAsyncResult>>();
    auto future = sharedPromise->get_future();
    auto callback = std::make_shared<VerifyTokenCallbackWrapper>(sharedPromise);
    UserAccessCtrlClient::GetInstance().VerifyAuthToken(token, allowableDurationMs, callback);
    // The client call has serialized the token into the IPC parcel; wipe our copy.
    SecureClear(token);

    if (future.wait_for(std::chrono::milliseconds(IAM_VERIFY_TIMEOUT_MS)) == std::future_status::timeout) {
        LOGE("VerifyAuthToken timeout");
        ret.result_code = IAM_VERIFY_RESULT_TIMEOUT;
        return ret;
    }

    IamVerifyAsyncResult verifyResult = future.get();
    ret.result_code = verifyResult.resultCode;
    for (auto b : verifyResult.challenge) {
        ret.challenge.push_back(b);
    }
    ret.auth_trust_level = verifyResult.authTrustLevel;
    ret.token_type = verifyResult.tokenType;
    return ret;
}

IamRedeemResult RedeemScheduledAuthToken(
    const rust::Vec<uint8_t> &challenge, const rust::Vec<uint8_t> &scheduleToken)
{
    IamRedeemResult ret = {};
    if (challenge.empty() || scheduleToken.empty()) {
        ret.result_code = IAM_VERIFY_RESULT_NOT_SET;
        return ret;
    }

    std::vector<uint8_t> challengeVec(challenge.begin(), challenge.end());
    std::vector<uint8_t> scheduleTokenVec(scheduleToken.begin(), scheduleToken.end());
    auto sharedPromise = std::make_shared<std::promise<IamRedeemAsyncResult>>();
    auto future = sharedPromise->get_future();
    auto callback = std::make_shared<RedeemTokenCallbackWrapper>(sharedPromise);
    UserAccessCtrlClient::GetInstance().RedeemScheduledAuthToken(challengeVec, scheduleTokenVec, callback);
    // The client call has serialized the inputs into the IPC parcel; wipe our copies.
    SecureClear(challengeVec);
    SecureClear(scheduleTokenVec);

    if (future.wait_for(std::chrono::milliseconds(IAM_VERIFY_TIMEOUT_MS)) == std::future_status::timeout) {
        LOGE("RedeemScheduledAuthToken timeout");
        ret.result_code = IAM_VERIFY_RESULT_TIMEOUT;
        return ret;
    }

    IamRedeemAsyncResult redeemResult = future.get();
    ret.result_code = redeemResult.resultCode;
    for (auto b : redeemResult.token) {
        ret.token.push_back(b);
    }
    return ret;
}

#else // !SAF_SUPPORT_USER_AUTH_FRAMEWORK

constexpr int32_t IAM_VERIFY_RESULT_NOT_SUPPORTED = -3;

IamVerifyResult VerifyAuthToken(const rust::Vec<uint8_t> &authToken, uint64_t allowableDurationMs)
{
    (void)authToken;
    (void)allowableDurationMs;
    IamVerifyResult ret = {};
    ret.result_code = IAM_VERIFY_RESULT_NOT_SUPPORTED;
    return ret;
}

IamRedeemResult RedeemScheduledAuthToken(
    const rust::Vec<uint8_t> &challenge, const rust::Vec<uint8_t> &scheduleToken)
{
    (void)challenge;
    (void)scheduleToken;
    IamRedeemResult ret = {};
    ret.result_code = IAM_VERIFY_RESULT_NOT_SUPPORTED;
    return ret;
}

#endif // SAF_SUPPORT_USER_AUTH_FRAMEWORK
} // namespace SAF
} // namespace Security
} // namespace OHOS
