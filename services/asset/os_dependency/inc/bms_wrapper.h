/*
 * Copyright (c) 2023 Huawei Device Co., Ltd.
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

#ifndef BMS_WRAPPER
#define BMS_WRAPPER

#include <stdint.h>
#include <vector>
#include <string>
#include "asset_type.h"
#include "system_event_wrapper.h"

#ifdef __cplusplus
extern "C" {
#endif

#define ARRAY_SIZE(arr) ((sizeof(arr)) / (sizeof((arr)[0])))

enum OwnerType {
    HAP = 0,
    NATIVE = 1,
    HAP_GROUP = 2,
};

typedef struct {
    int32_t appIndex;
    Asset_Blob appId;
    Asset_Blob groupId;
    Asset_Blob developerId;
    Asset_Blob appIdentifier; // only for HAP, NULL for native
} HapInfo;

typedef struct {
    uint32_t size;
    Asset_Blob *blob;
} MutAssetBlobArrayChangeable;

// The max count of asset access groups that the caller pre-allocates for the
// group ids buffer passed to GetCallingHapGroups. Keep in sync with
// MAX_GROUP_ID_COUNT in services/asset/common/src/lib.rs.
#define ASSET_MAX_GROUP_ID_COUNT 512

typedef struct {
    uint32_t uid;
} NativeInfo;

typedef struct {
    uint32_t userId;
    OwnerType ownerType;
    // Bundle name for hap or process name for native.
    Asset_Blob processName;
    HapInfo hapInfo;
    NativeInfo nativeInfo;
} ProcessInfo;

int32_t GetCallingProcessInfo(uint32_t userId, uint64_t uid, ProcessInfo *processInfo, bool preload);

int32_t GetCloneAppIndexes(int32_t userId, int32_t *appIndexes, uint32_t *indexSize, const char *appName);

int32_t IsHapInAllowList(int32_t userId, const char *appName, bool *is_in_list);

int32_t GetUninstallGroups(int32_t userId, ConstAssetBlob *developerId, MutAssetBlobArray *groupIds);

int32_t GetCallingHapGroups(uint64_t uid, MutAssetBlobArrayChangeable *groupIds, Asset_Blob *developerId);

const char *GetCeUpgradeInfo();

int32_t IsDbInCeRemoveList(const char *db_name, bool *is_in_list);

/// Check whether the current IPC caller is the bundle manager service (the
/// dlopen so is loaded inside the BMS process): the caller token type must
/// be the native (system ability) type and the caller must run in the
/// foundation process hosting BMS.
bool IsCallerBms();

int32_t MatchOldAppIds(const char *bundleName, int32_t userId,
    ConstAssetBlob *appIds, Asset_Blob *matches);

int32_t GetBundleAppId(const char *bundleName, int32_t userId, Asset_Blob *appId);

#ifdef __cplusplus
}
#endif

#endif