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

//! This module prepares for querying Asset that required secondary identity authentication.

use asset_common::CallingInfo;
use asset_definition::{macros_lib, Accessibility, AssetMap, AuthType, ErrCode, Extension, Result, Tag, Value};
use asset_crypto_manager::{
    crypto::Crypto, crypto_manager::CryptoManager, secret_key::SecretKey,
    db_key_operator::get_db_key_by_asset_map,
};
use asset_db_operator::{
    common,
    database::Database,
    types::{column, DbMap},
};

use crate::operations::common::check_group_validity;
use crate::operations::old_appid_upgrade;

const OPTIONAL_ATTRS: [Tag; 1] = [Tag::AuthValidityPeriod];
const DEFAULT_AUTH_VALIDITY_IN_SECS: u32 = 60;

fn check_arguments(attributes: &AssetMap, calling_info: &CallingInfo) -> Result<()> {
    let mut valid_tags = common::CRITICAL_LABEL_ATTRS.to_vec();
    valid_tags.extend_from_slice(&common::NORMAL_LABEL_ATTRS);
    valid_tags.extend_from_slice(&common::NORMAL_LOCAL_LABEL_ATTRS);
    valid_tags.extend_from_slice(&common::ACCESS_CONTROL_ATTRS);
    valid_tags.extend_from_slice(&OPTIONAL_ATTRS);

    common::check_tag_validity(attributes, &valid_tags)?;
    check_group_validity(attributes, calling_info)?;
    common::check_value_validity(attributes)?;
    common::check_system_permission(attributes)?;

    match attributes.get(&Tag::AuthType) {
        Some(Value::Number(val)) if *val == (AuthType::None as u32) => {
            macros_lib::log_throw_error!(macros_lib::hisysevent::function!(),
                ErrCode::InvalidArgument, "[FATAL][SA]Pre Query AuthType invalid.")
        },
        _ => Ok(()),
    }
}

fn query_key_attrs(calling_info: &CallingInfo, db_data: &DbMap, attrs: &AssetMap) -> Result<(Accessibility, bool)> {
    let db_key = get_db_key_by_asset_map(calling_info.user_id(), attrs).map_err(|e| macros_lib::track_error!(e,
        macros_lib::hisysevent::function!()))?;
    let mut db = Database::build(calling_info, db_key).map_err(|e| macros_lib::track_error!(e,
        macros_lib::hisysevent::function!()))?;

    let results = db.query_datas(&vec![column::ACCESSIBILITY, column::REQUIRE_PASSWORD_SET], db_data, None, true)
        .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;
    match results.len() {
        0 => macros_lib::log_throw_error!(macros_lib::hisysevent::function!(),
            ErrCode::NotFound, "[FATAL][SA]No data that meets the query conditions is found."),
        1 => {
            let access_type = results[0].get_enum_attr::<Accessibility>(&column::ACCESSIBILITY)?;
            let require_password_set = results[0].get_bool_attr(&column::REQUIRE_PASSWORD_SET)?;
            Ok((access_type, require_password_set))
        },
        _ => macros_lib::log_throw_error!(macros_lib::hisysevent::function!(),
            ErrCode::Unsupported,
            "[FATAL][SA]Data of multiple access control types cannot be accessed at the same time."),
    }
}

fn pre_query_execute(calling_info: &CallingInfo, query: &AssetMap) -> Result<Vec<u8>> {
    let mut db_data = common::into_db_map(query);
    if query.get(&Tag::GroupId).is_some() {
        common::add_group(calling_info, &mut db_data);
    } else {
        common::add_owner_info(calling_info, &mut db_data);
    }
    db_data.entry(column::AUTH_TYPE).or_insert(Value::Number(AuthType::Any as u32));

    let (access_type, require_password_set) = query_key_attrs(calling_info, &db_data, query)
        .map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;
    let valid_time = match query.get(&Tag::AuthValidityPeriod) {
        Some(Value::Number(num)) => *num,
        _ => DEFAULT_AUTH_VALIDITY_IN_SECS,
    };
    let secret_key = SecretKey::new_without_alias(calling_info, AuthType::Any, access_type, require_password_set)?;
    let mut crypto = Crypto::build(secret_key, calling_info.clone(), valid_time)?;
    let challenge = crypto.init_key().map_err(|e| macros_lib::track_error!(e,
        macros_lib::hisysevent::function!()))?.to_vec();
    let crypto_manager = CryptoManager::get_instance();
    crypto_manager.lock().unwrap().add(crypto).map_err(|e| macros_lib::track_error!(e,
        macros_lib::hisysevent::function!()))?;
    Ok(challenge)
}

pub(crate) fn pre_query(calling_info: &CallingInfo, query: &AssetMap) -> Result<Vec<u8>> {
    check_arguments(query, calling_info).map_err(|e| macros_lib::track_error!(e, macros_lib::hisysevent::function!()))?;

    match pre_query_execute(calling_info, query) {
        Err(e) if e.code == ErrCode::NotFound => {
            // The data may belong to an old app id of the caller bundle:
            // trigger the upgrade of both the DE and the CE databases, then
            // retry the operation with the current identity; the original
            // error is returned if no upgrade happened.
            match old_appid_upgrade::try_upgrade_old_data(calling_info, query, &e, "pre_query_by_old_app_id") {
                Ok(()) => pre_query_execute(calling_info, query),
                Err(_) => Err(e),

            }
        },
        other => other,
    }
}
