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

//! This module implements the capability of querying assets by the old app ids of the caller.
//! When the query by the current app id is not found, the data may belong to an old app id of
//! the caller. In this case the data owner info is queried from the database and passed to
//! the c++ side to match against the old app ids obtained from bms, so that the caller can
//! still query the data stored before the app id changed.

use std::time::Instant;

use asset_common::{is_owner_in_old_app_ids, CallingInfo, OwnerType};
use asset_crypto_manager::db_key_operator::get_db_key_by_asset_map;
use asset_db_operator::{
    common,
    database::{get_db_by_user_id_db_name, Database},
    database_file_upgrade::construct_splited_db_name,
    types::column,
};
use asset_definition::{AssetError, AssetMap, Tag, Value};
use asset_log::logi;
use asset_plugin_interface::plugin_interface::ExtDbMap;
use ipc::Skeleton;

use crate::sys_event::upload_fault_system_event;

/// Query the database without the calling info (owner) conditions and return the owner
/// info of the first matched data. The conditions only contain the attributes given by
/// the caller, such as the alias.
fn probe_data_owner(calling_info: &CallingInfo, query: &AssetMap) -> Option<Vec<u8>> {
    let db_key = get_db_key_by_asset_map(calling_info.user_id(), query).ok()?;
    let db_name = construct_splited_db_name(calling_info, db_key.is_some()).ok()?;
    // The map transferred from the query attributes contains no owner conditions,
    // which means the calling info is removed from the query conditions.
    let probe_data = common::into_db_map(query);
    let columns = vec![column::OWNER];
    let results = match get_db_by_user_id_db_name(calling_info.user_id(), db_name) {
        Some(db) => db.query_datas(&columns, &probe_data, None, true).ok()?,
        None => {
            let mut db = Database::build(calling_info, db_key).ok()?;
            db.query_datas(&columns, &probe_data, None, true).ok()?
        },
    };
    match results.first()?.get(column::OWNER) {
        Some(Value::Bytes(owner)) => Some(owner.clone()),
        _ => None,
    }
}

/// Try to build the calling info with the old app id of the caller when the query by the
/// current app id is not found. The data owner info is queried from the database without
/// owner conditions and passed to the c++ side to match against the old app ids obtained
/// from bms: if matched, the old calling info is returned to retry the query; otherwise
/// the original error is kept. A fault event is reported only when the data owner matches
/// one of the old app ids.
pub(crate) fn find_old_calling_info(
    calling_info: &CallingInfo,
    query: &AssetMap,
    not_found_err: &AssetError,
    func_name: &str,
) -> Option<CallingInfo> {
    if calling_info.owner_type_enum() != OwnerType::Hap || query.get(&Tag::GroupId).is_some() {
        return None;
    }

    let data_owner = probe_data_owner(calling_info, query)?;
    let uid = Skeleton::calling_uid();
    let matched = is_owner_in_old_app_ids(uid, calling_info.user_id(), &data_owner).unwrap_or(false);
    if matched {
        let ext_info = format!("dataOwner={}", String::from_utf8_lossy(&data_owner));
        upload_fault_system_event(calling_info, Instant::now(), func_name, &ext_info, not_found_err,
            &mut ExtDbMap::new());
        logi!("[OLD_APPID_QUERY]The data owner matches one of the old app ids, retry query by old owner.");
        Some(CallingInfo::new(calling_info.user_id(), OwnerType::Hap, data_owner, None))
    } else {
        None
    }
}
