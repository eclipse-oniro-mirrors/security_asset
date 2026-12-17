/*
 * Copyright (c) 2026 Huawei Device Co., Ltd.
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *    http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

#include "saf_agent_fence_task_identity_ndk_test.h"

#include <gtest/gtest.h>
#include <vector>
#include <string>
#include <thread>
#include <chrono>
#include <unistd.h>

#include "saf_agent_fence.h"
#include "saf_result_code.h"
#include "mock_permission.h"

#include "access_token.h"
#include "nativetoken_kit.h"
#include "token_setproc.h"

using namespace testing::ext;
using namespace OHOS::Security::SAF;
using namespace OHOS::Security::AccessToken;

namespace UnitTest::SafAgentFenceTaskIdentityNdkTest {

// Permissions kernel-granted onto the borrowed HAP token: GenerateTaskChallenge /
// GenerateTaskIdentity / RevokeTaskIdentity go through the service's
// check_query_tool_permission, which requires QUERY_TOOL_PERMISSIONS plus a
// system-app HAP token (CheckIsSystemHap).
const static std::vector<std::string> GENERATE_CALLER_PERMISSIONS = {
    "ohos.permission.QUERY_TOOL_PERMISSIONS",
};

// Full 64-bit HAP token ID for SetSelfTokenID (high bits carry token type info).
static uint64_t g_testHapTokenIdFull = 0;
// The task owner's uid recorded by the SA at generate time (IPCSkeleton::GetCallingUid
// of this test process). RetrieveAuthTokenByTaskId takes this uid directly as input.
static uint32_t g_testUid = 0;
// Native token (TOKEN_NATIVE) for RetrieveAuthTokenByTaskId calls, which requires
// CheckIsSystemSa(). The HAP token fails that check, so we switch to this native
// token before RetrieveAuthTokenByTaskId and switch back to HAP for Generate/Revoke.
// nativetoken_kit registers its QUERY_TOOL_PERMISSIONS and
// INTERACT_ACROSS_LOCAL_ACCOUNTS bits directly in the kernel.
static uint64_t g_testNativeTokenIdFull = 0;
// MockToken borrowing the permission manager's system HAP token as the generate
// caller. Deleted in TearDownTestCase, which restores the borrowed token's
// original kernel permission bits and the original process token.
static MockToken* g_generateMockToken = nullptr;
// Synthetic caller uid inside os account 100 (100 * 200000 + 101). The xdevice
// test binary runs as root (uid 0), but the SA rejects uid==0 on retrieve and
// keys records by the binder calling uid, so the process drops to this uid in
// GrantTestPermission after the root-dependent token setup is done.
static constexpr uint32_t TEST_CALLER_UID = 20000101;
// True once the process has dropped to TEST_CALLER_UID. SetSelfTokenID writes
// /proc/self/tokenid, which requires root — after the uid drop it silently
// fails, so token switches must temporarily restore root via the saved-uid.
static bool g_uidDropped = false;

static void SetCallerToken(uint64_t token)
{
    if (g_uidDropped) {
        setresuid(0, 0, 0);
    }
    SetSelfTokenID(token);
    if (g_uidDropped) {
        setresuid(TEST_CALLER_UID, TEST_CALLER_UID, 0);
    }
}

static void SwitchToRetrieveCaller()
{
    SetCallerToken(g_testNativeTokenIdFull);
}

static void SwitchToGenerateCaller()
{
    SetCallerToken(g_testHapTokenIdFull);
}

class SafAgentFenceTaskIdentityNdkTest : public testing::Test {
public:
    static void SetUpTestCase(void);
    static void TearDownTestCase(void);
    void SetUp(void);
    void TearDown(void);
};

// Sets up the two calling identities used by this suite without restarting the
// access_token service: the generate caller borrows the permission manager's
// system HAP token through MockToken (a kernel-level QUERY_TOOL_PERMISSIONS
// grant), and the retrieve caller uses a native token whose permission bits
// nativetoken_kit writes directly into the kernel. The previous setup called
// GrantSelfPermission, which restarts the access_token service and then raced
// with the follow-up InitHapToken allocation, making this suite flaky.
static void GrantTestPermission()
{
    // Step 0: native token for RetrieveAuthTokenByTaskId. The service's
    // check_retrieve_auth_token_permission requires CheckIsSystemSa()
    // (TOKEN_NATIVE) plus QUERY_TOOL_PERMISSIONS and
    // INTERACT_ACROSS_LOCAL_ACCOUNTS. GetAccessTokenId writes these permission
    // bits into the kernel itself, so no access_token service round-trip is
    // needed.
    const char *retrievePerms[] = {
        "ohos.permission.QUERY_TOOL_PERMISSIONS",
        "ohos.permission.INTERACT_ACROSS_LOCAL_ACCOUNTS",
    };
    NativeTokenInfoParams retrieveInfo = {
        .dcapsNum = 0,
        .permsNum = 2,
        .aclsNum = 0,
        .dcaps = nullptr,
        .perms = retrievePerms,
        .acls = nullptr,
        .processName = "saf_ndk_task_identity_test",
        .aplStr = "system_basic",
    };
    g_testNativeTokenIdFull = GetAccessTokenId(&retrieveInfo);
    ASSERT_NE(static_cast<uint64_t>(INVALID_TOKENID), g_testNativeTokenIdFull);

    // Step 1: borrow the permission manager's system HAP token and grant
    // QUERY_TOOL_PERMISSIONS at the kernel level for the generate caller.
    // CheckPermission reads kernel permission state first on the service side,
    // and the system-app bit set by MockToken passes CheckIsSystemHap, so no
    // HAP token allocation (InitHapToken) is needed either.
    g_generateMockToken = new MockToken(GENERATE_CALLER_PERMISSIONS, true, true);
    ASSERT_NE(g_generateMockToken, nullptr);

    std::string errorMsg = g_generateMockToken->GetMockErrorMsg();
    if (errorMsg != "success") {
        ASSERT_NE(g_generateMockToken->GetTokenId(), INVALID_TOKENID) << "MockToken failed: " << errorMsg;
    } else {
        ASSERT_NE(g_generateMockToken->GetTokenId(), INVALID_TOKENID) << "Failed to create MockToken";
    }
    g_testHapTokenIdFull = GetSelfTokenID();
    ASSERT_NE(0u, g_testHapTokenIdFull);

    // Drop the root identity AFTER all token allocation is done: the SA keys
    // records by the binder calling uid and rejects uid==0 (root), so a root
    // test process can never generate/retrieve successfully. Keep saved-uid 0
    // so setresuid(0, 0, 0) can restore the root identity if ever needed.
    if (geteuid() == 0 && setresuid(TEST_CALLER_UID, TEST_CALLER_UID, 0) == 0) {
        g_uidDropped = true;
    } else {
        GTEST_LOG_(WARNING) << "setresuid to test caller uid failed";
    }
    // The SA records the IPC caller's uid (this process) at generate time;
    // retrieve must pass the same uid.
    g_testUid = static_cast<uint32_t>(getuid());
}

void SafAgentFenceTaskIdentityNdkTest::SetUpTestCase(void)
{
    GrantTestPermission();
}

// Restore the root identity so gtest can write its XML report at process exit
// (the xdevice output path is root-owned; writing it as TEST_CALLER_UID aborts),
// then release the MockToken, which restores the borrowed HAP token's original
// kernel permission bits and the original process token.
void SafAgentFenceTaskIdentityNdkTest::TearDownTestCase(void)
{
    if (g_uidDropped) {
        setresuid(0, 0, 0);
        g_uidDropped = false;
    }
    if (g_generateMockToken != nullptr) {
        delete g_generateMockToken;
        g_generateMockToken = nullptr;
    }
}

void SafAgentFenceTaskIdentityNdkTest::SetUp(void)
{
}

void SafAgentFenceTaskIdentityNdkTest::TearDown(void)
{
}

static TaskIdentityInfo MakeLowRiskInfo(const std::string &taskId, int32_t expireTime)
{
    TaskIdentityInfo info = {};
    info.taskId = taskId;
    info.taskExpireTime = expireTime;
    info.executeType = ExecuteType::INSTANT;
    info.allowScreenLockExecution = false;
    info.allowableDuration = 0;
    return info;
}

static TaskIdentityInfo MakeDelayedInfo(const std::string &taskId, int32_t expireTime)
{
    TaskIdentityInfo info = {};
    info.taskId = taskId;
    info.taskExpireTime = expireTime;
    info.executeType = ExecuteType::DELAYED;
    info.allowScreenLockExecution = false;
    info.allowableDuration = 0;
    return info;
}

// ==================== GenerateTaskChallenge ====================

HWTEST_F(SafAgentFenceTaskIdentityNdkTest, GenerateTaskChallengeTest001, TestSize.Level0)
{
    TaskIdentityInfo info = MakeLowRiskInfo("ndk_challenge_001", 3600);

    std::vector<uint8_t> challenge;
    int32_t result = SafAgentFence::GenerateTaskChallenge(info, challenge);
    EXPECT_EQ(result, SAF_SUCCESS);
    EXPECT_EQ(challenge.size(), 32u);

    std::vector<std::string> taskIds = {"ndk_challenge_001"};
    SafAgentFence::RevokeTaskIdentity(taskIds);
}

HWTEST_F(SafAgentFenceTaskIdentityNdkTest, GenerateTaskChallengeTest002, TestSize.Level0)
{
    TaskIdentityInfo info = MakeDelayedInfo("ndk_challenge_002", -1);

    std::vector<uint8_t> challenge;
    int32_t result = SafAgentFence::GenerateTaskChallenge(info, challenge);
    EXPECT_EQ(result, SAF_SUCCESS);
    EXPECT_EQ(challenge.size(), 32u);

    std::vector<std::string> taskIds = {"ndk_challenge_002"};
    SafAgentFence::RevokeTaskIdentity(taskIds);
}

HWTEST_F(SafAgentFenceTaskIdentityNdkTest, GenerateTaskChallengeTest003, TestSize.Level0)
{
    TaskIdentityInfo info = MakeLowRiskInfo("ndk_challenge_003", 3600);

    std::vector<uint8_t> challenge1;
    int32_t result1 = SafAgentFence::GenerateTaskChallenge(info, challenge1);
    EXPECT_EQ(result1, SAF_SUCCESS);
    EXPECT_EQ(challenge1.size(), 32u);

    std::vector<uint8_t> challenge2;
    int32_t result2 = SafAgentFence::GenerateTaskChallenge(info, challenge2);
    EXPECT_EQ(result2, SAF_SUCCESS);
    EXPECT_EQ(challenge2.size(), 32u);

    std::vector<std::string> taskIds = {"ndk_challenge_003"};
    SafAgentFence::RevokeTaskIdentity(taskIds);
}

// ==================== GenerateTaskIdentity ====================

HWTEST_F(SafAgentFenceTaskIdentityNdkTest, GenerateTaskIdentityTest001, TestSize.Level0)
{
    TaskIdentityInfo info = MakeLowRiskInfo("ndk_identity_001", 3600);

    TaskIdentity identity;
    int32_t result = SafAgentFence::GenerateTaskIdentity(info, identity);
    EXPECT_EQ(result, SAF_SUCCESS);
    EXPECT_FALSE(identity.taskAttributes.empty());
    EXPECT_FALSE(identity.identity.empty());
    EXPECT_FALSE(identity.challenge.empty());

    std::vector<std::string> taskIds = {"ndk_identity_001"};
    SafAgentFence::RevokeTaskIdentity(taskIds);
}

HWTEST_F(SafAgentFenceTaskIdentityNdkTest, GenerateTaskIdentityTest002, TestSize.Level0)
{
    TaskIdentityInfo info = MakeDelayedInfo("ndk_identity_002", -1);

    TaskIdentity identity;
    int32_t result = SafAgentFence::GenerateTaskIdentity(info, identity);
    EXPECT_EQ(result, SAF_SUCCESS);
    EXPECT_FALSE(identity.taskAttributes.empty());
    EXPECT_FALSE(identity.identity.empty());
    EXPECT_FALSE(identity.challenge.empty());

    std::vector<std::string> taskIds = {"ndk_identity_002"};
    SafAgentFence::RevokeTaskIdentity(taskIds);
}

HWTEST_F(SafAgentFenceTaskIdentityNdkTest, GenerateTaskIdentityTest003, TestSize.Level0)
{
    TaskIdentityInfo info = MakeLowRiskInfo("ndk_identity_003", 3600);

    TaskIdentity identity1;
    int32_t result1 = SafAgentFence::GenerateTaskIdentity(info, identity1);
    EXPECT_EQ(result1, SAF_SUCCESS);
    EXPECT_FALSE(identity1.identity.empty());

    TaskIdentity identity2;
    int32_t result2 = SafAgentFence::GenerateTaskIdentity(info, identity2);
    EXPECT_EQ(result2, SAF_SUCCESS);
    EXPECT_FALSE(identity2.identity.empty());

    std::vector<std::string> taskIds = {"ndk_identity_003"};
    SafAgentFence::RevokeTaskIdentity(taskIds);
}

// ==================== RevokeTaskIdentity ====================

HWTEST_F(SafAgentFenceTaskIdentityNdkTest, RevokeTaskIdentityTest001, TestSize.Level0)
{
    TaskIdentityInfo info = MakeLowRiskInfo("ndk_revoke_001", 3600);

    TaskIdentity identity;
    EXPECT_EQ(SafAgentFence::GenerateTaskIdentity(info, identity), SAF_SUCCESS);

    std::vector<std::string> taskIds = {"ndk_revoke_001"};
    int32_t result = SafAgentFence::RevokeTaskIdentity(taskIds);
    EXPECT_EQ(result, SAF_SUCCESS);

    std::vector<uint8_t> authToken;
    SwitchToRetrieveCaller();
    EXPECT_EQ(SafAgentFence::RetrieveAuthTokenByTaskId(g_testUid, "ndk_revoke_001", authToken),
        SAF_ERR_TASK_IDENTITY_NOT_FOUND);
    SwitchToGenerateCaller();
}

HWTEST_F(SafAgentFenceTaskIdentityNdkTest, RevokeTaskIdentityTest002, TestSize.Level0)
{
    TaskIdentity identity;
    EXPECT_EQ(SafAgentFence::GenerateTaskIdentity(MakeLowRiskInfo("ndk_revoke_002a", 3600), identity), SAF_SUCCESS);
    EXPECT_EQ(SafAgentFence::GenerateTaskIdentity(MakeLowRiskInfo("ndk_revoke_002b", 3600), identity), SAF_SUCCESS);
    EXPECT_EQ(SafAgentFence::GenerateTaskIdentity(MakeLowRiskInfo("ndk_revoke_002c", 3600), identity), SAF_SUCCESS);

    std::vector<std::string> taskIds = {"ndk_revoke_002a", "ndk_revoke_002b", "ndk_revoke_002c"};
    int32_t result = SafAgentFence::RevokeTaskIdentity(taskIds);
    EXPECT_EQ(result, SAF_SUCCESS);

    std::vector<uint8_t> authToken;
    SwitchToRetrieveCaller();
    EXPECT_EQ(SafAgentFence::RetrieveAuthTokenByTaskId(g_testUid, "ndk_revoke_002a", authToken),
        SAF_ERR_TASK_IDENTITY_NOT_FOUND);
    EXPECT_EQ(SafAgentFence::RetrieveAuthTokenByTaskId(g_testUid, "ndk_revoke_002b", authToken),
        SAF_ERR_TASK_IDENTITY_NOT_FOUND);
    EXPECT_EQ(SafAgentFence::RetrieveAuthTokenByTaskId(g_testUid, "ndk_revoke_002c", authToken),
        SAF_ERR_TASK_IDENTITY_NOT_FOUND);
    SwitchToGenerateCaller();
}

HWTEST_F(SafAgentFenceTaskIdentityNdkTest, RevokeTaskIdentityTest003, TestSize.Level0)
{
    std::vector<std::string> taskIds = {"ndk_revoke_nonexistent_003"};
    int32_t result = SafAgentFence::RevokeTaskIdentity(taskIds);
    EXPECT_EQ(result, SAF_SUCCESS);
}

HWTEST_F(SafAgentFenceTaskIdentityNdkTest, RevokeTaskIdentityTest004, TestSize.Level0)
{
    TaskIdentityInfo info = MakeLowRiskInfo("ndk_revoke_twice_004", 3600);

    TaskIdentity identity;
    EXPECT_EQ(SafAgentFence::GenerateTaskIdentity(info, identity), SAF_SUCCESS);

    std::vector<std::string> taskIds = {"ndk_revoke_twice_004"};
    EXPECT_EQ(SafAgentFence::RevokeTaskIdentity(taskIds), SAF_SUCCESS);
    EXPECT_EQ(SafAgentFence::RevokeTaskIdentity(taskIds), SAF_SUCCESS);
}

// ==================== RetrieveAuthTokenByTaskId ====================

HWTEST_F(SafAgentFenceTaskIdentityNdkTest, RetrieveAuthTokenByTaskIdTest001, TestSize.Level0)
{
    TaskIdentityInfo info = MakeLowRiskInfo("ndk_retrieve_001", 3600);

    TaskIdentity identity;
    EXPECT_EQ(SafAgentFence::GenerateTaskIdentity(info, identity), SAF_SUCCESS);

    std::vector<uint8_t> authToken;
    SwitchToRetrieveCaller();
    int32_t result = SafAgentFence::RetrieveAuthTokenByTaskId(g_testUid, "ndk_retrieve_001", authToken);
    EXPECT_EQ(result, SAF_SUCCESS);
    EXPECT_TRUE(authToken.empty());
    SwitchToGenerateCaller();

    std::vector<std::string> taskIds = {"ndk_retrieve_001"};
    SafAgentFence::RevokeTaskIdentity(taskIds);
}

HWTEST_F(SafAgentFenceTaskIdentityNdkTest, RetrieveAuthTokenByTaskIdTest002, TestSize.Level0)
{
    TaskIdentityInfo info = MakeLowRiskInfo("ndk_retrieve_002", 3600);

    TaskIdentity identity;
    EXPECT_EQ(SafAgentFence::GenerateTaskIdentity(info, identity), SAF_SUCCESS);

    std::vector<std::string> taskIds = {"ndk_retrieve_002"};
    EXPECT_EQ(SafAgentFence::RevokeTaskIdentity(taskIds), SAF_SUCCESS);

    std::vector<uint8_t> authToken;
    SwitchToRetrieveCaller();
    int32_t result = SafAgentFence::RetrieveAuthTokenByTaskId(g_testUid, "ndk_retrieve_002", authToken);
    EXPECT_EQ(result, SAF_ERR_TASK_IDENTITY_NOT_FOUND);
    SwitchToGenerateCaller();
}

HWTEST_F(SafAgentFenceTaskIdentityNdkTest, RetrieveAuthTokenByTaskIdTest003, TestSize.Level0)
{
    TaskIdentityInfo info = MakeLowRiskInfo("ndk_retrieve_003", 3600);

    TaskIdentity identity;
    EXPECT_EQ(SafAgentFence::GenerateTaskIdentity(info, identity), SAF_SUCCESS);

    // Use a different uid for retrieve (isolation: records are keyed by uid)
    uint32_t wrongUid = g_testUid + 1;
    std::vector<uint8_t> authToken;
    SwitchToRetrieveCaller();
    int32_t result = SafAgentFence::RetrieveAuthTokenByTaskId(wrongUid, "ndk_retrieve_003", authToken);
    EXPECT_EQ(result, SAF_ERR_TASK_IDENTITY_NOT_FOUND);

    result = SafAgentFence::RetrieveAuthTokenByTaskId(g_testUid, "ndk_retrieve_003", authToken);
    EXPECT_EQ(result, SAF_SUCCESS);
    SwitchToGenerateCaller();

    std::vector<std::string> taskIds = {"ndk_retrieve_003"};
    SafAgentFence::RevokeTaskIdentity(taskIds);
}

}
