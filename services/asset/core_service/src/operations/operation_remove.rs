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

//! This module is used to delete the Asset, including single and batch deletion.

use asset_common::CallingInfo;
use asset_crypto_manager::db_key_operator::get_db_key_by_asset_map;
use asset_db_operator::{
    common,
    database::Database,
    types::{column, DbMap},
};
use asset_definition::{macros_lib, AssetMap, ErrCode, Result, SyncStatus, SyncType, Tag, Value};
use asset_log::logi;
use asset_utils::time;

use crate::operations::common::{check_group_validity, inform_asset_ext, update_cloud_sync_status};
use crate::operations::old_appid_upgrade;

fn add_system_attrs(db_data: &mut DbMap) -> Result<()> {
    let time = time::system_time_in_millis()?;
    db_data.insert(column::UPDATE_TIME, Value::Bytes(time));
    Ok(())
}

fn add_normal_attrs(db_data: &mut DbMap) {
    db_data.insert(column::SYNC_STATUS, Value::Number(SyncStatus::SyncDel as u32));
}

fn check_arguments(attributes: &AssetMap, calling_info: &CallingInfo) -> Result<()> {
    let mut valid_tags = common::CRITICAL_LABEL_ATTRS.to_vec();
    valid_tags.extend_from_slice(&common::NORMAL_LABEL_ATTRS);
    valid_tags.extend_from_slice(&common::NORMAL_LOCAL_LABEL_ATTRS);
    valid_tags.extend_from_slice(&common::ACCESS_CONTROL_ATTRS);
    valid_tags.extend_from_slice(&common::ASSET_SYNC_ATTRS);
    common::check_tag_validity(attributes, &valid_tags)?;
    check_group_validity(attributes, calling_info)?;
    common::check_value_validity(attributes)?;
    common::check_system_permission(attributes)
}

fn remove_execute(calling_info: &CallingInfo, query: &AssetMap) -> Result<()> {
    let mut db_data = common::into_db_map(query);
    if query.get(&Tag::GroupId).is_some() {
        common::add_group(calling_info, &mut db_data);
    } else {
        common::add_owner_info(calling_info, &mut db_data);
    }

    let mut update_db_data = DbMap::new();
    add_system_attrs(&mut update_db_data).map_err(|e| macros_lib::track_error!(e,
        macros_lib::hisysevent::function!()))?;
    add_normal_attrs(&mut update_db_data);

    let db_key = get_db_key_by_asset_map(calling_info.user_id(), query).map_err(|e| macros_lib::track_error!(e,
        macros_lib::hisysevent::function!()))?;
    let mut db = Database::build(calling_info, db_key).map_err(|e| macros_lib::track_error!(e,
        macros_lib::hisysevent::function!()))?;
    let results = db.query_datas(&vec![], &db_data, None, true).map_err(|e| macros_lib::track_error!(e,
        macros_lib::hisysevent::function!()))?;
    if results.is_empty() {
        return macros_lib::log_throw_error!(macros_lib::hisysevent::function!(),
            ErrCode::NotFound, "[FATAL]The data to be deleted does not exist.");
    }

    let update_num = db.update_datas(&db_data, true, &update_db_data).map_err(|e| macros_lib::track_error!(e,
        macros_lib::hisysevent::function!()))?;
    if update_num == 0 {
        return macros_lib::log_throw_error!(macros_lib::hisysevent::function!(),
            ErrCode::NotFound, "[FATAL]The data to be deleted does not exist.");
    }

    let mut reverse_condition = DbMap::new();
    reverse_condition.insert(column::SYNC_TYPE, Value::Number(SyncType::TrustedAccount as u32));
    let remove_num = db.delete_datas(&db_data, Some(&reverse_condition), false).map_err(|e| macros_lib::track_error!(e,
        macros_lib::hisysevent::function!()))?;
    logi!("Delete num: {}", remove_num);

    if update_num > 0 {
        update_cloud_sync_status(calling_info, &results);
    }
    inform_asset_ext(calling_info, query);

    Ok(())
}

pub(crate) fn remove(calling_info: &CallingInfo, query: &AssetMap) -> Result<()> {
    check_arguments(query, calling_info).map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;

    match remove_execute(calling_info, query) {
        Err(e) if e.code == ErrCode::NotFound => {
            // The data may belong to an old app id of the caller bundle:
            // trigger the upgrade of both the DE and the CE databases, then
            // retry the operation with the current identity; the original
            // error is returned if no upgrade happened.
            match old_appid_upgrade::try_upgrade_old_data(calling_info, query, &e, "remove_by_old_app_id") {
                Ok(()) => remove_execute(calling_info, query),
                Err(_) => Err(e),

            }
        },
        other => other,
    }
}
