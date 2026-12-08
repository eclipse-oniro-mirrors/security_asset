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

//! This module is used to insert an Asset with a specified alias.

use asset_common::CallingInfo;
use asset_crypto_manager::{
    crypto::Crypto,
    db_key_operator::{generate_secret_key_if_needed, get_db_key_by_asset_map},
};
use asset_db_operator::{
    common,
    database::Database,
    types::{column, DbMap, DB_DATA_VERSION},
};
use asset_definition::{
    macros_lib, Accessibility, AssetError, AssetMap, AuthType, ConflictResolution, ErrCode, Extension, LocalStatus, Result,
    SyncStatus, SyncType, Tag, Value,
};
use asset_log::logw;
use asset_sdk::WrapType;
use asset_utils::time;

use crate::operations::common::{
    check_group_validity, check_storage_threshold, inform_asset_ext, update_cloud_sync_status,
};
use crate::operations::old_appid_upgrade;

extern "C" {
    fn CheckSystemHapPermission() -> bool;
}

fn encrypt_secret(calling_info: &CallingInfo, db_data: &mut DbMap) -> Result<()> {
    let secret_key = common::build_secret_key(calling_info, db_data)?;
    generate_secret_key_if_needed(&secret_key)
        .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;

    let secret = db_data
        .get_bytes_attr(&column::SECRET)
        .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;
    let cipher = Crypto::encrypt(&secret_key, secret, &common::build_aad(db_data)?)
        .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;
    db_data.insert(column::SECRET, Value::Bytes(cipher));
    Ok(())
}

fn resolve_conflict(
    calling: &CallingInfo,
    db: &mut Database,
    attrs: &AssetMap,
    query: &DbMap,
    db_data: &mut DbMap,
) -> Result<()> {
    match attrs.get(&Tag::ConflictResolution) {
        Some(Value::Number(num)) if *num == ConflictResolution::Overwrite as u32 => {
            encrypt_secret(calling, db_data)
                .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;
            db.replace_datas(query, false, db_data)
                .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))
        },
        _ => {
            let mut condition = query.clone();
            condition.insert(column::SYNC_TYPE, Value::Number(SyncType::TrustedAccount as u32));
            condition.insert(column::SYNC_STATUS, Value::Number(SyncStatus::SyncDel as u32));
            if db
                .is_data_exists(&condition, false)
                .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?
            {
                encrypt_secret(calling, db_data)
                    .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;
                db.replace_datas(&condition, false, db_data)
                    .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))
            } else {
                macros_lib::log_throw_error!(
                    macros_lib::hisysevent::function!(),
                    ErrCode::Duplicated,
                    "[FATAL][SA]The specified alias already exists."
                )
            }
        },
    }
}

fn add_system_attrs(db_data: &mut DbMap) -> Result<()> {
    db_data.insert(column::VERSION, Value::Number(DB_DATA_VERSION));

    let time = time::system_time_in_millis()?;
    db_data.insert(column::CREATE_TIME, Value::Bytes(time.clone()));
    db_data.insert(column::UPDATE_TIME, Value::Bytes(time));
    Ok(())
}

fn add_default_attrs(db_data: &mut DbMap) {
    db_data.entry(column::ACCESSIBILITY).or_insert(Value::Number(Accessibility::default() as u32));
    db_data.entry(column::AUTH_TYPE).or_insert(Value::Number(AuthType::default() as u32));
    db_data.entry(column::SYNC_TYPE).or_insert(Value::Number(SyncType::default() as u32));
    db_data.entry(column::REQUIRE_PASSWORD_SET).or_insert(Value::Bool(bool::default()));
    db_data.entry(column::IS_PERSISTENT).or_insert(Value::Bool(bool::default()));
    db_data.entry(column::LOCAL_STATUS).or_insert(Value::Number(LocalStatus::Local as u32));
    db_data.entry(column::SYNC_STATUS).or_insert(Value::Number(SyncStatus::SyncAdd as u32));
    db_data.entry(column::WRAP_TYPE).or_insert(Value::Number(WrapType::default() as u32));
}

fn check_arguments(attributes: &AssetMap, calling_info: &CallingInfo) -> Result<()> {
    common::check_required_tags(attributes, &common::REQUIRED_ATTRS)?;

    let mut valid_tags = common::CRITICAL_LABEL_ATTRS.to_vec();
    valid_tags.extend_from_slice(&common::NORMAL_LABEL_ATTRS);
    valid_tags.extend_from_slice(&common::NORMAL_LOCAL_LABEL_ATTRS);
    valid_tags.extend_from_slice(&common::ACCESS_CONTROL_ATTRS);
    valid_tags.extend_from_slice(&common::ASSET_SYNC_ATTRS);
    valid_tags.extend_from_slice(&common::OPTIONAL_ATTRS);
    common::check_tag_validity(attributes, &valid_tags)?;
    check_group_validity(attributes, calling_info)?;
    common::check_value_validity(attributes)?;
    common::check_accessibility_validity(attributes, calling_info)?;
    common::check_sync_permission(attributes, calling_info)?;
    common::check_wrap_permission(attributes, calling_info)?;
    common::check_system_permission(attributes)?;
    common::check_persistent_permission(attributes)
}

fn modify_sync_type(db: &mut DbMap) -> Result<()> {
    if db.get(&column::SYNC_TYPE).is_none()
        || (db.get_num_attr(&column::SYNC_TYPE)? & SyncType::TrustedAccount as u32) == 0
    {
        return Ok(());
    }
    if unsafe { !CheckSystemHapPermission() } {
        logw!("[FATAL]The caller is not system application. Modify store sync type!");
        db.insert(
            column::SYNC_TYPE,
            Value::Number(db.get_num_attr(&column::SYNC_TYPE)? - SyncType::TrustedAccount as u32),
        );
    }
    Ok(())
}

fn local_add(attributes: &AssetMap, calling_info: &CallingInfo) -> Result<()> {
    check_arguments(attributes, calling_info)
        .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;
    check_storage_threshold(calling_info)?;

    // Fill all attributes to DbMap.
    let mut db_data = common::into_db_map(attributes);
    modify_sync_type(&mut db_data).map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;
    common::add_calling_info(calling_info, &mut db_data);
    add_system_attrs(&mut db_data).map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;
    add_default_attrs(&mut db_data);
    let query = common::get_query_condition(attributes, calling_info)
        .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;

    let db_key = get_db_key_by_asset_map(calling_info.user_id(), attributes)
        .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;
    let mut db = Database::build(calling_info, db_key)
        .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;

    let mut data_exists = db.is_data_exists(&query, false)
        .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;
    if !data_exists {
        // The data does not exist under the current owner, but it may belong to
        // an old app id of the caller bundle: upgrade it to the current owner
        // before inserting, so the insert does not create a duplicate.
        let upgrade_err =
            AssetError::new(ErrCode::NotFound, "add data not exists".to_string(), "");
        if old_appid_upgrade::try_upgrade_old_data(calling_info, attributes, &upgrade_err,
            "add_by_old_app_id").is_ok() {
            // The upgrade migrated the old data: re-check the existence.
            data_exists = db.is_data_exists(&query, false)
                .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;
        }
    }
    if data_exists {
        resolve_conflict(calling_info, &mut db, attributes, &query, &mut db_data)
            .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;
    } else {
        encrypt_secret(calling_info, &mut db_data)
            .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;
        let _ =
            db.insert_datas(&db_data).map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;
    }

    Ok(())
}

pub(crate) fn add(calling_info: &CallingInfo, attributes: &AssetMap) -> Result<()> {
    let local_res = local_add(attributes, calling_info);

    if local_res.is_ok() {
        update_cloud_sync_status(calling_info, &vec![common::into_db_map(attributes)]);
    }
    inform_asset_ext(calling_info, attributes);

    local_res
}

#[cfg(feature = "AssetTest")]
/// stub for test
pub mod ut_operation_add_stub {
    include! {"../../../../../test/asset/unittest/ut_test/services/core_service/test_stub/operations/ut_operation_add_stub.rs"}
}
