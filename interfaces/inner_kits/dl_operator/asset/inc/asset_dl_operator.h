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

#ifndef ASSET_DL_OPERATOR_H
#define ASSET_DL_OPERATOR_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    const char *const *old_appid_list;  /* candidate old APPIDs, NULL = empty */
    uint32_t old_appid_count;           /* number of candidates, 0 = empty */
} AssetOldAppIdList;

int32_t AssetUpdateAppId(
    const char *new_appid,
    const AssetOldAppIdList *old_appids,
    int32_t user_id,
    const char *bundle_name,
    int32_t app_index);

#ifdef __cplusplus
}
#endif

#endif
