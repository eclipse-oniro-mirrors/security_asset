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

//! This module is used to insert batch Asset with a series of specified aliases.

use asset_common::CallingInfo;
use asset_crypto_manager::db_key_operator::get_db_key_by_asset_map;
use asset_db_operator::{
    common::{check_tag_validity, check_value_validity, add_calling_info, check_system_permission},
    database::Database,
    types::{DbMap, column},
};
use asset_definition::{
    AssetError, AssetMap, ErrCode, Result, SyncStatus, Tag, Value, macros_lib,
};
use asset_log::logi;
use asset_sdk::Extension;
use asset_utils::time;

use crate::operations::common::check_tags_consistency;
use crate::operations::old_appid_upgrade;

const OPTIONAL_ATTRS: [Tag; 3] = [Tag::RequireAttrEncrypted, Tag::GroupId, Tag::Alias];
const CONSISTENCY_ATTRS: [Tag; 2] = [
    Tag::RequireAttrEncrypted, Tag::GroupId
];

fn check_and_get_aliases(attributes_array: &[AssetMap]) -> Result<Vec<Vec<u8>>> {
    check_tags_consistency(&CONSISTENCY_ATTRS, attributes_array)?;
    let mut aliases = Vec::new();
    for attrs in attributes_array {
        check_tag_validity(attrs, &OPTIONAL_ATTRS)?;
        check_value_validity(attrs)?;
        let alias = attrs.get_bytes_attr(&Tag::Alias)
            .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;
        aliases.push(alias.clone());
    }
    Ok(aliases)
}

fn local_batch_remove(attributes_array: &[AssetMap], calling_info: &CallingInfo) -> Result<()> {
    let attributes = match attributes_array.first() {
        Some(attr) => attr,
        None => return Ok(()),
    };
    let aliases = check_and_get_aliases(attributes_array).map_err(|e| macros_lib::track_error!(e,
        macros_lib::hisysevent::function!()))?;

    let db_key = get_db_key_by_asset_map(calling_info.user_id(), attributes).map_err(|e| macros_lib::track_error!(e,
        macros_lib::hisysevent::function!()))?;
    let mut db = Database::build(calling_info, db_key).map_err(|e| macros_lib::track_error!(e,
        macros_lib::hisysevent::function!()))?;
    // The batch operations upgrade the data of the old app ids unconditionally
    // before the business runs (no error trigger, the result is ignored): the
    // deletion sees the migrated data of the current owner.
    let upgrade_err = AssetError::new(ErrCode::NotFound, "batch_remove before delete".to_string(), "");
    let _ = old_appid_upgrade::try_upgrade_old_data(calling_info, attributes, &upgrade_err,
        "batch_remove_by_old_app_id");
    let mut condition = DbMap::new();
    add_calling_info(calling_info, &mut condition);
    check_system_permission(attributes)?;
    let mut update_datas = DbMap::new();
    let time = time::system_time_in_millis()?;
    update_datas.insert(column::UPDATE_TIME, Value::Bytes(time));
    update_datas.insert(column::SYNC_STATUS, Value::Number(SyncStatus::SyncDel as u32));

    let total_removed_count: i32 = db.delete_batch_datas(&condition, &update_datas, &aliases)
        .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;
    logi!("total removed count = {}", total_removed_count);
    Ok(())
}

pub(crate) fn batch_remove(calling_info: &CallingInfo, attributes_array: &[AssetMap]) -> Result<()> {
    local_batch_remove(attributes_array, calling_info)
}
