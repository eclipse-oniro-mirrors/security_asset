/*
 * Copyright (c) 2023-2026 Huawei Device Co., Ltd.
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

//! The APPID transitional migration module (spec R-3/R-13): the two data
//! modification chains of the appIdentifier transitional state.
//! 1. Wrap (add the marker): on the uninstall event, all the rows of the
//!    bundle databases are re-encrypted with the appIdentifier-appended AAD.
//! 2. Migrate (remove the marker): on the install event and the self-heal,
//!    the transitional rows are migrated back to the normal AAD under the
//!    current APPID.

use std::sync::Arc;
use asset_common::{get_bundle_app_id, CallingInfo, OwnerType};
use asset_crypto_manager::{db_key_operator::get_db_key, secret_key::SecretKey};
use asset_db_operator::database::Database;
use asset_db_operator::types::{column, DbMap};
use asset_definition::{macros_lib, ErrCode, Extension, Result, SyncStatus, Value};
use asset_file_operator::ce_operator::is_db_key_cipher_file_exist;
use asset_log::{loge, logi, logw};
use asset_plugin::asset_plugin::AssetPlugin;
use asset_plugin_interface::plugin_interface::{
    EventType, ExtDbMap, PARAM_NAME_AAD, PARAM_NAME_APP_NEW_AAD, PARAM_NAME_CIPHER,
    PARAM_NAME_DECRYPT_KEY_ALIAS, PARAM_NAME_ENCRYPT_KEY_ALIAS, PARAM_NAME_USER_ID,
    PARAM_NAME_ACCESSIBILITY
};

use crate::operations::old_appid_upgrade::{get_db_upgrade_lock, open_db_if_exist, prepare_keys, KeyPairCache};

/// Overlay the appIdentifier AAD on one row (spec R-3): re-encrypt with the
/// row owner's own key under the appIdentifier-appended AAD and set the
/// transitional marker column.
fn wrap_one_row_with_app_identifier(
    db: &mut Database,
    user_id: i32,
    app_identifier: &str,
    data: &mut DbMap,
) -> Result<()> {
    // Idempotency: a row already carrying a marker (a re-delivered uninstall
    // event) is already in the transitional state, the re-wrap is skipped.
    if let Some(Value::Bytes(v)) = data.get(column::APP_IDENTIFIER) {
        if !v.is_empty() {
            return Ok(());
        }
    }
    let old_aad = asset_db_operator::common::build_aad(data)?;
    // The bundle database may contain rows of several historical owners.
    let row_owner = data.get_bytes_attr(&column::OWNER)?.clone();
    let row_calling = CallingInfo::new(user_id, OwnerType::Hap, row_owner, None);
    // Build the new AAD before the marker column is set (spec R-3).
    let new_aad = asset_db_operator::common::build_appid_aad(data, app_identifier.as_bytes())?;
    data.insert(column::APP_IDENTIFIER, Value::Bytes(app_identifier.as_bytes().to_vec()));
    let secret = data.get_bytes_attr(&column::SECRET)?.to_vec();
    // Uninstall path: same key, only the AAD changes (spec R-3).
    let secret_key = asset_db_operator::common::build_secret_key(&row_calling, data)?;
    let mut params = ExtDbMap::new();
    params.insert(PARAM_NAME_DECRYPT_KEY_ALIAS, Value::Bytes(secret_key.alias().to_vec()));
    params.insert(PARAM_NAME_ENCRYPT_KEY_ALIAS, Value::Bytes(secret_key.alias().to_vec()));
    params.insert(PARAM_NAME_AAD, Value::Bytes(old_aad));
    params.insert(PARAM_NAME_ACCESSIBILITY, data.get(column::ACCESSIBILITY).cloned().unwrap_or(Value::Number(0)));
    params.insert(PARAM_NAME_CIPHER, Value::Bytes(secret));
    params.insert(PARAM_NAME_USER_ID, Value::Number(user_id as u32));
    params.insert(PARAM_NAME_APP_NEW_AAD, Value::Bytes(new_aad));
    let load = AssetPlugin::get_instance().load_plugin()?;
    if let Err(e) = load.process_event(EventType::WrapData, &mut params) {
        loge!("[FATAL]Wrap APPID: WrapData failed, code:[{}].", e);
        return macros_lib::log_throw_error!(
            macros_lib::hisysevent::function!(),
            ErrCode::CryptoError,
            "[FATAL]Wrap data failed."
        );
    }
    let cipher = params.get_bytes_attr(&PARAM_NAME_CIPHER)?.to_vec();
    data.insert(column::SECRET, Value::Bytes(cipher));
    let mut condition = DbMap::new();
    asset_db_operator::common::add_owner_info(&row_calling, &mut condition);
    condition.insert(column::ALIAS, Value::Bytes(data.get_bytes_attr(&column::ALIAS)?.clone()));
    if let Err(e) = db.update_datas(&condition, false, data) {
        loge!("[FATAL]Wrap APPID: update row failed, code:{}, msg:{}", e.code as u32, e.msg);
    }
    Ok(())
}

fn overlay_rows_with_app_identifier(
    db: &mut Database,
    user_id: i32,
    app_id: &str,
    app_index: i32,
    app_identifier: &str,
) {
    // Only wrap rows of the current owner or BMS-confirmed oldAppIds:
    // unrelated owners (different signing lineage) must not get this
    // bundle's appIdentifier marker (they would be incorrectly migrated
    // on reinstall).
    let current_owner = format!("{}_{}", app_id, app_index);
    let rows = match db.query_datas(&vec![], &DbMap::new(), None, false) {
        Ok(rows) => rows,
        Err(e) => {
            loge!("[FATAL]Wrap APPID: query rows failed, code:{}, msg:{}", e.code as u32, e.msg);
            return;
        },
    };
    if rows.is_empty() {
        return;
    }
    // Filter: only wrap rows of the current owner. BMS is unavailable during
    // the uninstall event (the bundle is already removed), so oldAppIds
    // cannot be queried — the historical-owner rows are left untouched and
    // handled by the B-core probe path if needed.
    let total = rows.len();
    let eligible: Vec<DbMap> = rows.into_iter()
        .filter(|row| {
            row.get_bytes_attr(&column::OWNER)
                .map(|owner| String::from_utf8_lossy(owner) == current_owner.as_str())
                .unwrap_or(false)
        })
        .collect();
    if eligible.is_empty() {
        logi!("Wrap APPID: no eligible rows (current owner or oldAppIds).");
        return;
    }
    logi!("Wrap APPID: overlay appIdentifier AAD on {} rows (of {} total).",
        eligible.len(), total);
    let (mut succeeded, mut failed) = (0u32, 0u32);
    for mut data in eligible {
        match wrap_one_row_with_app_identifier(db, user_id, app_identifier, &mut data) {
            Ok(()) => succeeded += 1,
            Err(e) => {
                failed += 1;
                loge!("[FATAL]Wrap APPID: overlay row failed, code:{}, msg:{}", e.code as u32, e.msg);
            },
        }
    }
    logi!("Wrap APPID: done, succeeded:{}, failed:{}.", succeeded, failed);
}

/// Overlay the appIdentifier AAD on all rows of the bundle's DE and CE
/// databases right after the uninstall event arrives (spec R-3/ADR-3): the
/// rows become transitional, so a later reinstall migration can migrate the
/// data back under the new APPID. The rest of the uninstall flow proceeds
/// unchanged afterwards. Best-effort: failures are logged and skipped.
pub(crate) fn wrap_db_rows_with_app_identifier(
    user_id: i32,
    bundle_name: &str,
    app_id: &str,
    app_index: i32,
    app_identifier: &str,
) {
    if app_identifier.is_empty() {
        logw!("Wrap APPID: appIdentifier is empty, skip the AAD overlay.");
        return;
    }
    let db_name = format!("Hap_{}_{}", bundle_name, app_index);
    // DE database.
    match open_db_if_exist(user_id, &db_name, None) {
        Ok(Some(mut db)) => {
            // Serialize with the other migration paths on this database.
            let lock = get_db_upgrade_lock(user_id, &db_name);
            let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            overlay_rows_with_app_identifier(&mut db, user_id, app_id, app_index, app_identifier);
        },
        Ok(None) => (),
        Err(e) => loge!("[FATAL]Wrap APPID: open DE db failed, code:{}, msg:{}", e.code as u32, e.msg),
    }
    // CE database: only if the device is unlocked (the db key cipher file
    // exists), same as the old-appid upgrade CE path.
    if !is_db_key_cipher_file_exist(user_id).unwrap_or(false) {
        return;
    }
    let ce_db_name = format!("enc_{}", db_name);
    match get_db_key(user_id, true) {
        Ok(Some(ce_key)) => {
            match open_db_if_exist(user_id, &ce_db_name, Some(ce_key)) {
                Ok(Some(mut db)) => {
                    let lock = get_db_upgrade_lock(user_id, &ce_db_name);
                    let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                    overlay_rows_with_app_identifier(&mut db, user_id, app_id, app_index, app_identifier);
                },
                Ok(None) => (),
                Err(e) => loge!("[FATAL]Wrap APPID: open CE db failed, code:{}, msg:{}", e.code as u32, e.msg),
            }
        },
        Ok(None) => logw!("Wrap APPID: CE db key not found, skip the CE overlay."),
        Err(e) => loge!("[FATAL]Wrap APPID: get CE db key failed, code:{}, msg:{}", e.code as u32, e.msg),
    }
}

/// Register the self-heal migration callback into the db_operator (called
/// once at SA start; the callback re-encrypts transitional rows marked with
/// the caller's appIdentifier back to the current APPID, spec R-4/ADR-6).
pub(crate) fn register_appid_migration_fn() {
    let mut migration_fn = asset_db_operator::database::MIGRATION_FN.lock().unwrap_or_else(|e| e.into_inner());
    if migration_fn.is_some() {
        return;
    }
    *migration_fn = Some(Arc::new(|db: &mut Database, row: &DbMap, calling_info: &CallingInfo| {
        // The self-heal processes one row per callback: a fresh key cache
        // prepares the single key pair of this row.
        let mut key_cache = KeyPairCache::default();
        match prepare_keys(calling_info.user_id(), row, calling_info, &mut key_cache) {
            Some((_, old_secret_key, new_secret_key)) => {
                migrate_transitional_row(db, row, calling_info, old_secret_key, new_secret_key)
            },
            None => {
                loge!("[FATAL]Migrate APPID: prepare the key pair failed.");
                macros_lib::log_throw_error!(
                    macros_lib::hisysevent::function!(),
                    ErrCode::CryptoError,
                    "[FATAL]Prepare the secret keys failed."
                )
            },
        }
    }));
}

/// Migrate one transitional (appIdentifier-marked) row back to the current
/// APPID: re-encrypt with the current AAD, update the OWNER and clear the
/// marker. The reinstall owner differs from the row owner, so the old key
/// decrypts and a new key of the current owner encrypts.
/// Check whether the row is soft-deleted (the deleted data must not be
/// migrated back to life, the conflict rules of the old-appid upgrade).
fn is_sync_deleted(data: &DbMap) -> bool {
    data.get_num_attr(&column::SYNC_STATUS).map_or(false, |status| status == SyncStatus::SyncDel as u32)
}

/// Migrate one transitional row: orchestrates the soft-deleted cleanup, the
/// re-encryption and the persistence (spec R-13).
fn migrate_transitional_row(
    db: &mut Database,
    row: &DbMap,
    calling_info: &CallingInfo,
    old_secret_key: &SecretKey,
    new_secret_key: &SecretKey,
) -> Result<()> {
    // The soft-deleted transitional row is removed physically: the user has
    // already deleted this data, it must not be migrated back to life (the
    // conflict rules of the old-appid upgrade, spec R-10).
    if is_sync_deleted(row) {
        delete_soft_deleted_row(db, row);
        return Ok(());
    }
    // Re-encrypt: the marker-appended AAD decrypts, the normal AAD encrypts.
    let cipher = rewrap_transitional_row(row, calling_info, old_secret_key, new_secret_key)?;
    // Persist the re-encrypted row.
    persist_migrated_row(db, row, calling_info, &cipher)
}

/// Physically remove a soft-deleted transitional row (the deleted data must
/// not be migrated back to life).
fn delete_soft_deleted_row(db: &mut Database, row: &DbMap) {
    if let Ok(row_id) = row.get_num_attr(&column::ID) {
        let mut del_condition = DbMap::new();
        del_condition.insert(column::ID, Value::Number(row_id));
        if let Err(e) = db.delete_datas(&del_condition, None, false) {
            loge!("[FATAL]Migrate APPID: delete soft-deleted row {} failed, code:{}, msg:{}",
                row_id, e.code as u32, e.msg);
        }
    }
}

/// Re-encrypt the transitional row: the marker-appended AAD decrypts, the
/// normal AAD (marker cleared, owner updated) encrypts (spec R-13).
fn rewrap_transitional_row(
    row: &DbMap,
    calling_info: &CallingInfo,
    old_secret_key: &SecretKey,
    new_secret_key: &SecretKey,
) -> Result<Vec<u8>> {
    let mut data = row.clone();
    // The transitional row is encrypted with the marker-appended AAD: build it
    // explicitly from the row own marker value ([build_aad] ignores the column).
    let app_identifier = data.get_bytes_attr(&column::APP_IDENTIFIER)?.clone();
    let old_aad = asset_db_operator::common::build_appid_aad(&data, &app_identifier)?;
    data.insert(column::OWNER, Value::Bytes(calling_info.owner_info().to_vec()));
    // Clear the transitional appIdentifier; the current AAD must not keep it.
    data.insert(column::APP_IDENTIFIER, Value::Bytes(Vec::new()));
    let new_aad = asset_db_operator::common::build_aad(&data)?;
    let secret = data.get_bytes_attr(&column::SECRET)?.to_vec();
    let mut params = ExtDbMap::new();
    params.insert(PARAM_NAME_DECRYPT_KEY_ALIAS, Value::Bytes(old_secret_key.alias().to_vec()));
    params.insert(PARAM_NAME_ENCRYPT_KEY_ALIAS, Value::Bytes(new_secret_key.alias().to_vec()));
    params.insert(PARAM_NAME_AAD, Value::Bytes(old_aad));
    params.insert(PARAM_NAME_ACCESSIBILITY, row.get(column::ACCESSIBILITY).cloned()
        .unwrap_or(Value::Number(0)));
    params.insert(PARAM_NAME_APP_NEW_AAD, Value::Bytes(new_aad));
    params.insert(PARAM_NAME_CIPHER, Value::Bytes(secret));
    params.insert(PARAM_NAME_USER_ID, Value::Number(calling_info.user_id() as u32));
    let load = AssetPlugin::get_instance().load_plugin()?;
    if let Err(e) = load.process_event(EventType::WrapData, &mut params) {
        loge!("[FATAL]Migrate APPID: WrapData failed, code:[{}].", e);
        return macros_lib::log_throw_error!(
            macros_lib::hisysevent::function!(),
            ErrCode::CryptoError,
            "[FATAL]Wrap data failed."
        );
    }
    Ok(params.get_bytes_attr(&PARAM_NAME_CIPHER)?.to_vec())
}

/// Persist the re-encrypted row (spec R-10 conflict rules).
fn persist_migrated_row(
    db: &mut Database,
    row: &DbMap,
    calling_info: &CallingInfo,
    cipher: &[u8],
) -> Result<()> {
    let row_id = row.get_num_attr(&column::ID)?;
    let mut update_data = DbMap::new();
    update_data.insert(column::SECRET, Value::Bytes(cipher.to_vec()));
    update_data.insert(column::OWNER, Value::Bytes(calling_info.owner_info().to_vec()));
    update_data.insert(column::APP_IDENTIFIER, Value::Bytes(Vec::new()));
    // Owner unchanged: update in place (the unique check would match self).
    let owner_changed = row.get_bytes_attr(&column::OWNER)
        .map_or(false, |owner| owner.as_slice() != calling_info.owner_info().as_slice());
    if !owner_changed {
        let mut condition = DbMap::new();
        condition.insert(column::ID, Value::Number(row_id));
        if let Err(e) = db.update_datas(&condition, false, &update_data) {
            loge!("[FATAL]Migrate APPID: row {} update failed, code:{}, msg:{}",
                row_id, e.code as u32, e.msg);
        }
        return Ok(());
    }
    // The owner changed: the db layer does the uniqueness check + update/delete
    // atomically within one transaction — when the (new owner, owner type,
    // alias) key is already occupied, this transitional row is deleted and the
    // new owner's data is kept.
    let mut unique_check = DbMap::new();
    unique_check.insert(column::OWNER, Value::Bytes(calling_info.owner_info().to_vec()));
    unique_check.insert(column::OWNER_TYPE, Value::Number(calling_info.owner_type()));
    unique_check.insert(column::ALIAS, Value::Bytes(row.get_bytes_attr(&column::ALIAS)?.to_vec()));
    match db.migrate_row(row_id, &update_data, &unique_check) {
        Ok(true) => (),
        Ok(false) => logw!("Migrate APPID: row {} duplicated (deleted, new owner data kept).", row_id),
        Err(e) => {
            loge!("[FATAL]Migrate APPID: row {} migrate_row failed, code:{}, msg:{}",
                row_id, e.code as u32, e.msg);
            // Propagate the error so the caller keeps the old key (spec OD-3):
            // deleting the old key after a failed migration would make the
            // row permanently unreadable.
            return Err(e);
        },
    };
    Ok(())
}

/// The old keys touched by an install-time transitional migration: a key is
/// deleted only when every row referencing it was migrated successfully.
#[derive(Default)]
struct TransitionalKeyReport {
    /// Old keys whose rows were re-encrypted and stored successfully.
    migrated_keys: Vec<SecretKey>,
    /// Aliases of old keys still referenced by unmigrated rows.
    failed_aliases: Vec<Vec<u8>>,
}

impl TransitionalKeyReport {
    /// Delete the old keys whose rows all migrated; keep keys still referenced
    /// by unmigrated rows so a later retry can still decrypt them.
    fn delete_migrated_keys(&mut self) {
        for key in self.migrated_keys.drain(..) {
            if self.failed_aliases.iter().any(|alias| alias == key.alias()) {
                continue;
            }
            if let Err(e) = key.delete() {
                loge!("[FATAL]Package added: delete old key failed, code:{}, msg:{}", e.code as u32, e.msg);
            }
        }
    }
}

/// Handle the PACKAGE_ADDED install event (spec R-13): migrate the
/// transitional rows (appIdentifier AAD) of the bundle's databases back to
/// the normal AAD under the new APPID. Only the rows whose stored
/// appIdentifier matches the event one are migrated; the others are left
/// untouched. Best-effort: failures are logged and skipped.
pub(crate) fn migrate_appid_data_on_package_added(
    user_id: i32,
    bundle_name: &str,
    new_appid: &str,
    app_index: i32,
    app_identifier: &str,
) {
    if app_identifier.is_empty() {
        logw!("Package added: appIdentifier is empty, skip the migration.");
        return;
    }
    // The event may not carry the app id: query the bundle manager when
    // missing (the event value is trusted, the BMS query is only a fallback).
    let new_appid = if new_appid.is_empty() {
        match get_bundle_app_id(bundle_name, user_id) {
            Some(app_id) => app_id,
            None => {
                logw!("Package added: get the current app id of bundle:{} failed, skip.", bundle_name);
                return;
            },
        }
    } else {
        new_appid.to_string()
    };
    let new_owner = format!("{}_{}", new_appid, app_index);
    let calling_info = CallingInfo::new(user_id, OwnerType::Hap, new_owner.as_bytes().to_vec(), None);
    migrate_transitional_dbs(user_id, bundle_name, app_index, &calling_info, app_identifier);
}

/// Migrate the transitional rows (appIdentifier AAD) of the bundle's DE and
/// CE databases to the normal AAD under the given calling (spec R-13). The
/// DE and CE databases share the HUKS secret keys, so the old keys are
/// deleted only after both passes finish; a skipped CE pass (the device is
/// locked) keeps the keys for the later retries. Best-effort: failures are
/// logged and skipped.
fn migrate_transitional_dbs(
    user_id: i32,
    bundle_name: &str,
    app_index: i32,
    calling_info: &CallingInfo,
    app_identifier: &str,
) {
    let db_name = format!("Hap_{}_{}", bundle_name, app_index);
    let mut report = TransitionalKeyReport::default();
    let mut ce_finished = false;
    // DE database.
    if let Ok(Some(mut db)) = open_db_if_exist(user_id, &db_name, None) {
        // Serialize with the other migration paths on this database.
        let lock = get_db_upgrade_lock(user_id, &db_name);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        migrate_transitional_rows_in_db(&mut db, calling_info, app_identifier, &mut report);
    }
    // CE database: only if the device is unlocked (the db key cipher file
    // exists), same as the old-appid upgrade CE path.
    if is_db_key_cipher_file_exist(user_id).unwrap_or(false) {
        if let Ok(Some(ce_key)) = get_db_key(user_id, true) {
            let ce_db_name = format!("enc_{}", db_name);
            if let Ok(Some(mut db)) = open_db_if_exist(user_id, &ce_db_name, Some(ce_key)) {
                let lock = get_db_upgrade_lock(user_id, &ce_db_name);
                let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                migrate_transitional_rows_in_db(&mut db, calling_info, app_identifier, &mut report);
                ce_finished = true;
            }
        }
    }
    if ce_finished {
        report.delete_migrated_keys();
    }
}

/// Migrate the transitional rows of one database: every selected row is
/// migrated regardless of the app id change, because the marker must always
/// be removed (the install event filters by the appIdentifier value).
fn migrate_transitional_rows_in_db(
    db: &mut Database,
    calling_info: &CallingInfo,
    app_identifier: &str,
    report: &mut TransitionalKeyReport,
) {
    // The equality condition selects only the matching rows (spec R-13).
    let mut condition = DbMap::new();
    condition.insert(column::APP_IDENTIFIER, Value::Bytes(app_identifier.as_bytes().to_vec()));
    let rows = match db.query_datas(&vec![], &condition, None, false) {
        Ok(rows) => rows,
        Err(e) => {
            loge!("[FATAL]Package added: query transitional rows failed, code:{}, msg:{}", e.code as u32, e.msg);
            return;
        },
    };
    if rows.is_empty() {
        return;
    }
    logi!("Migrate APPID: {} transitional rows to migrate.", rows.len());
    // Key pairs cached per (owner, attributes).
    let mut key_cache = KeyPairCache::default();
    let (mut succeeded, mut failed) = (0u32, 0u32);
    for row in rows {
        // Track the old key only when the owner changed (spec OD-3).
        let owner_changed = row
            .get_bytes_attr(&column::OWNER)
            .map_or(false, |owner| owner.as_slice() != calling_info.owner_info().as_slice());
        let (_, old_secret_key, new_secret_key) =
            match prepare_keys(calling_info.user_id(), &row, calling_info, &mut key_cache) {
                Some(keys) => keys,
                None => continue,
            };
        match migrate_transitional_row(db, &row, calling_info, old_secret_key, new_secret_key) {
            Ok(()) => {
                succeeded += 1;
                if owner_changed {
                    report.migrated_keys.push(old_secret_key.clone());
                }
            },
            Err(e) => {
                failed += 1;
                loge!("[FATAL]Migrate APPID: migrate row failed, code:{}, msg:{}", e.code as u32, e.msg);
                if owner_changed {
                    report.failed_aliases.push(old_secret_key.alias().to_vec());
                }
            },
        }
    }
    logi!("Migrate APPID: done, succeeded:{}, failed:{}.", succeeded, failed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use asset_db_operator::types::{column, DbMap};
    use asset_definition::Value;

    fn build_test_row(alias: &str, owner: &str, app_identifier: Option<&str>) -> DbMap {
        let mut data = DbMap::new();
        data.insert(column::ALIAS, Value::Bytes(alias.as_bytes().to_vec()));
        data.insert(column::OWNER, Value::Bytes(owner.as_bytes().to_vec()));
        data.insert(column::SECRET, Value::Bytes(vec![0x42; 16]));
        data.insert(column::OWNER_TYPE, Value::Number(0));
        if let Some(id) = app_identifier {
            data.insert(column::APP_IDENTIFIER, Value::Bytes(id.as_bytes().to_vec()));
        }
        data
    }

    // === is_sync_deleted ===

    #[test]
    fn test_is_sync_deleted_true() {
        let mut data = DbMap::new();
        data.insert(column::SYNC_STATUS, Value::Number(SyncStatus::SyncDel as u32));
        assert!(is_sync_deleted(&data));
    }

    #[test]
    fn test_is_sync_deleted_false_sync() {
        let mut data = DbMap::new();
        data.insert(column::SYNC_STATUS, Value::Number(SyncStatus::Sync as u32));
        assert!(!is_sync_deleted(&data));
    }

    #[test]
    fn test_is_sync_deleted_missing() {
        let data = DbMap::new();
        assert!(!is_sync_deleted(&data));
    }

    // === build_appid_aad: the marker-appended AAD ===

    #[test]
    fn test_build_appid_aad_appends_identifier() {
        let data = build_test_row("test_alias", "appid_0", None);
        let base_aad = asset_db_operator::common::build_aad(&data).unwrap();
        let appid_aad = asset_db_operator::common::build_appid_aad(&data, b"test_identifier").unwrap();
        // The appid AAD must be longer (the identifier is appended).
        assert!(appid_aad.len() > base_aad.len());
        // The base part must match.
        assert_eq!(&appid_aad[..base_aad.len()], &base_aad[..]);
    }

    #[test]
    fn test_build_appid_aad_empty_identifier() {
        let data = build_test_row("test_alias", "appid_0", None);
        let base_aad = asset_db_operator::common::build_aad(&data).unwrap();
        let appid_aad = asset_db_operator::common::build_appid_aad(&data, b"").unwrap();
        // An empty identifier appends only the "appIdentifier:" prefix.
        assert!(appid_aad.len() > base_aad.len());
    }

    #[test]
    fn test_build_appid_aad_differs_by_identifier() {
        let data = build_test_row("test_alias", "appid_0", None);
        let aad1 = asset_db_operator::common::build_appid_aad(&data, b"id_1").unwrap();
        let aad2 = asset_db_operator::common::build_appid_aad(&data, b"id_2").unwrap();
        assert_ne!(aad1, aad2);
    }

    // === build_aad: the base AAD ignores APP_IDENTIFIER ===

    #[test]
    fn test_build_aad_ignores_app_identifier() {
        let with_marker = build_test_row("test_alias", "appid_0", Some("marker"));
        let without_marker = build_test_row("test_alias", "appid_0", None);
        let aad1 = asset_db_operator::common::build_aad(&with_marker).unwrap();
        let aad2 = asset_db_operator::common::build_aad(&without_marker).unwrap();
        assert_eq!(aad1, aad2);
    }

    // === the idempotency check pattern ===

    #[test]
    fn test_idempotency_check_row_with_marker() {
        let data = build_test_row("test_alias", "appid_0", Some("marker"));
        assert!(matches!(
            data.get(column::APP_IDENTIFIER),
            Some(Value::Bytes(v)) if !v.is_empty()
        ));
    }

    #[test]
    fn test_idempotency_check_row_without_marker() {
        let data = build_test_row("test_alias", "appid_0", None);
        assert!(data.get(column::APP_IDENTIFIER).is_none());
    }

    #[test]
    fn test_idempotency_check_row_with_empty_marker() {
        let mut data = build_test_row("test_alias", "appid_0", None);
        data.insert(column::APP_IDENTIFIER, Value::Bytes(Vec::new()));
        // An empty marker is treated as no marker (the row is re-wrapped).
        assert!(matches!(
            data.get(column::APP_IDENTIFIER),
            Some(Value::Bytes(v)) if v.is_empty()
        ));
    }

    // === the owner_changed comparison pattern ===

    #[test]
    fn test_owner_changed_true() {
        let row = build_test_row("test_alias", "old_appid_0", None);
        let calling = CallingInfo::new(100, OwnerType::Hap, b"new_appid_0".to_vec(), None);
        let changed = row.get_bytes_attr(&column::OWNER)
            .map_or(false, |owner| owner.as_slice() != calling.owner_info().as_slice());
        assert!(changed);
    }

    #[test]
    fn test_owner_changed_false() {
        let row = build_test_row("test_alias", "same_appid_0", None);
        let calling = CallingInfo::new(100, OwnerType::Hap, b"same_appid_0".to_vec(), None);
        let changed = row.get_bytes_attr(&column::OWNER)
            .map_or(false, |owner| owner.as_slice() != calling.owner_info().as_slice());
        assert!(!changed);
    }

    // === APP_IDENTIFIER column round trip ===

    #[test]
    fn test_app_identifier_column_round_trip() {
        let mut data = DbMap::new();
        data.insert(column::APP_IDENTIFIER, Value::Bytes(b"test_id".to_vec()));
        match data.get(column::APP_IDENTIFIER) {
            Some(Value::Bytes(v)) => assert_eq!(v, b"test_id".to_vec()),
            _ => panic!("APP_IDENTIFIER not found"),
        }
        // Clear it.
        data.insert(column::APP_IDENTIFIER, Value::Bytes(Vec::new()));
        match data.get(column::APP_IDENTIFIER) {
            Some(Value::Bytes(v)) => assert!(v.is_empty()),
            _ => panic!("APP_IDENTIFIER not found"),
        }
    }

    // === CallingInfo app_identifier accessor ===

    #[test]
    fn test_calling_info_app_identifier() {
        let info = CallingInfo::new(100, OwnerType::Hap, b"appid_0".to_vec(), None);
        assert!(info.app_identifier().is_none());
    }
}
