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

//! This module implements the old app id data upgrade:
//! 1. On the PACKAGE_CHANGED common event, upgrade all the data of the old owners
//!    in the database indexed by the bundle name and the app index.
//! 2. On the not found error of the add/query/pre_query/remove/update operations,
//!    probe the database without the owner conditions: once the data of an owner
//!    belonging to the old app ids of the caller bundle (bms GetBundleInfoV9)
//!    exists, upgrade all such data in the database to the current caller.
//! The legacy data whose alias already exists under the new owner is treated as
//! duplicated: the legacy row is removed and the new one is kept. A soft-deleted
//! row means the user has already deleted the data: such legacy rows are removed
//! physically and never migrated back to life, and the legacy rows whose alias
//! is soft-deleted under the new owner are removed as well.

use std::{collections::{HashMap, HashSet}, sync::{Arc, Mutex}, time::Instant};

use asset_common::{get_bundle_app_id, match_old_app_ids, AutoCounter, CallingInfo, OwnerType};
use asset_crypto_manager::crypto::Crypto;
use asset_crypto_manager::{
    db_key_operator::{generate_secret_key_if_needed, get_db_key, get_db_key_by_asset_map},
    secret_key::SecretKey,
};
use asset_db_operator::{
    common,
    database::Database,
    types::{column, DbMap},
};
use asset_definition::{
    macros_lib, Accessibility, AssetError, AssetMap, AuthType, ErrCode, Extension, Result, SyncStatus, Tag, Value,
};
use asset_file_operator::{
    ce_operator::{get_ce_user_dbs, is_db_key_cipher_file_exist},
    de_operator::get_de_user_dbs,
};
use asset_log::{loge, logi};
use asset_plugin::asset_plugin::AssetPlugin;
use asset_plugin_interface::plugin_interface::{
    EventType, ExtDbMap, IAssetPlugin, PARAM_NAME_AAD, PARAM_NAME_ACCESSIBILITY, PARAM_NAME_APP_NEW_AAD,
    PARAM_NAME_CIPHER, PARAM_NAME_DECRYPT_KEY_ALIAS, PARAM_NAME_ENCRYPT_KEY_ALIAS, PARAM_NAME_USER_ID,
};

use crate::sys_event::{report_op_result, upload_fault_system_event};

lazy_static::lazy_static! {
    /// The per-database upgrade locks: both the package changed event and the
    /// not found fallback may enter the upgrade concurrently on the same
    /// database. The lock is keyed by (user_id, db_name) so different
    /// databases are upgraded in parallel while the same one is serialized.
    static ref DB_UPGRADE_LOCKS: Mutex<HashMap<(i32, String), Arc<Mutex<()>>>> =
        Mutex::new(HashMap::new());
}

/// Acquire the upgrade lock of the database (different databases in parallel,
/// the same database serialized). The Arc is returned so the caller holds the
/// lock in its own scope — the guard borrows the caller's local Arc, not this
/// function's frame.
fn get_db_upgrade_lock(user_id: i32, db_name: &str) -> Arc<Mutex<()>> {
    let key = (user_id, db_name.to_string());
    let mut map = DB_UPGRADE_LOCKS.lock().unwrap();
    Arc::clone(map.entry(key).or_insert_with(|| Arc::new(Mutex::new(()))))
}

/// Minimum parts of the hap owner info: 'bundle name'_'provision id'_'app index'.
const MINIM_OWNER_INFO_PARTS: usize = 3;

/// Parse the bundle name from the hap owner info, whose format is
/// 'bundle name' + '_' + 'provision id' + '_' + 'app index'. The parsing is
/// the same as the one used to construct the split db name.
fn bundle_name_from_owner_info(owner_info: &[u8]) -> Option<String> {
    let owner_info_str = String::from_utf8_lossy(owner_info).to_string();
    let parts: Vec<&str> = owner_info_str.split('_').collect();
    if parts.len() < MINIM_OWNER_INFO_PARTS {
        loge!("[OLD_APPID_UPGRADE]Parse the bundle name from the owner info failed.");
        return None;
    }
    Some(parts[..parts.len() - 2].join("_"))
}

/// Check whether the database contains any row whose owner is not the current
/// caller: only the Owner column is selected (distinct, deduplicated) and
/// matched in Rust. The query is only used to determine which database
/// (DE or CE) to probe.
fn has_other_owner_data(calling_info: &CallingInfo, query: &AssetMap) -> bool {
    // The query is only used to determine which database (DE or CE) to probe:
    // only the Owner column is selected (distinct), checked in Rust for any
    // row whose owner is not the current caller.
    // Fall back to DE when the key determination fails (e.g., the CE key is
    // unavailable because the device is locked): DE data can still be probed.
    let db_key = get_db_key_by_asset_map(calling_info.user_id(), query).unwrap_or(None);
    // Open the db directly (Database::build opens the file by path, no
    // connection cache): the file is guaranteed to exist because the calling
    // business operation already opened it before entering the upgrade.
    let Ok(mut db) = Database::build(calling_info, db_key) else {
        return false;
    };
    let Ok(results) = db.query_datas(&vec![column::OWNER], &DbMap::new(), None, true) else {
        return false;
    };
    results.iter().any(|data| match data.get(column::OWNER) {
        Some(Value::Bytes(owner)) => owner.as_slice() != calling_info.owner_info(),
        _ => false,
    })
}

/// Unwrap the data with the old owner key and re-encrypt it with the new
/// owner key using the huks crypto directly (no plugin required). Only
/// applicable to the data whose auth type is None (no authentication).
fn unwrap_data_via_huks(
    data: &mut DbMap,
    new_calling_info: &CallingInfo,
    old_secret_key: &SecretKey,
    new_secret_key: &SecretKey,
) -> Result<Vec<u8>> {
    let secret = data.get_bytes_attr(&column::SECRET)?.to_vec();
    let old_aad = common::build_aad(data)?;
    // Decrypt with the old owner key and the old aad.
    let plaintext = Crypto::decrypt(old_secret_key, &secret, &old_aad)?;
    // Replace the owner: the aad changes accordingly.
    data.insert(column::OWNER, Value::Bytes(new_calling_info.owner_info().clone()));
    let new_aad = common::build_aad(data)?;
    // Re-encrypt with the new owner key and the new aad.
    let new_cipher = Crypto::encrypt(new_secret_key, &plaintext, &new_aad)?;
    logi!("[OLD_APPID_UPGRADE]Wrap data via huks success, new cipher size:[{}].", new_cipher.len());
    Ok(new_cipher)
}

fn unwrap_data(
    user_id: i32,
    data: &mut DbMap,
    new_calling_info: &CallingInfo,
    old_secret_key: &SecretKey,
    new_secret_key: &SecretKey,
    load: &dyn IAssetPlugin,
) -> Result<Vec<u8>> {
    let accessibility = data.get_enum_attr::<Accessibility>(&column::ACCESSIBILITY)?;
    let secret = data.get_bytes_attr(&column::SECRET)?.to_vec();
    let mut params = ExtDbMap::new();
    params.insert(PARAM_NAME_DECRYPT_KEY_ALIAS, Value::Bytes(old_secret_key.alias().to_vec()));
    params.insert(PARAM_NAME_ENCRYPT_KEY_ALIAS, Value::Bytes(new_secret_key.alias().to_vec()));
    params.insert(PARAM_NAME_ACCESSIBILITY, Value::Number(accessibility as u32));
    params.insert(PARAM_NAME_CIPHER, Value::Bytes(secret));
    params.insert(PARAM_NAME_AAD, Value::Bytes(common::build_aad(data)?));
    data.insert(column::OWNER, Value::Bytes(new_calling_info.owner_info().clone()));
    params.insert(PARAM_NAME_APP_NEW_AAD, Value::Bytes(common::build_aad(data)?));
    params.insert(PARAM_NAME_USER_ID, Value::Number(user_id as u32));

    match load.process_event(EventType::WrapData, &mut params) {
        Ok(()) => {
            let new_cipher = params.get_bytes_attr(&PARAM_NAME_CIPHER)?.to_vec();
            logi!("[OLD_APPID_UPGRADE]Wrap data success, new cipher size:[{}].", new_cipher.len());
            Ok(new_cipher)
        },
        Err(e) => {
            loge!("[OLD_APPID_UPGRADE]Wrap data failed, code:[{}].", e);
            macros_lib::log_throw_error!(
                macros_lib::hisysevent::function!(),
                ErrCode::CryptoError,
                "[FATAL]Wrap data failed."
            )
        },
    }
}

/// Persist the migrated row: the db layer `migrate_row` does the atomic
/// uniqueness-key check + update/delete within one transaction — if the key
/// (Owner, OwnerType, Alias) is already occupied, the legacy row is deleted;
/// otherwise it is updated with the new cipher and owner.
fn update_row_in_db(db: &mut Database, data: &DbMap, new_cipher: &[u8], new_owner: &[u8]) -> Option<bool> {
    // Some(true) = migrated, Some(false) = duplicated (removed), None = failed.
    let row_id = data.get_num_attr(&column::ID).ok()?;
    let mut update_data = DbMap::new();
    update_data.insert(column::SECRET, Value::Bytes(new_cipher.to_vec()));
    update_data.insert(column::OWNER, Value::Bytes(new_owner.to_vec()));
    let mut unique_check = DbMap::new();
    unique_check.insert(column::OWNER, Value::Bytes(new_owner.to_vec()));
    unique_check.insert(column::OWNER_TYPE, Value::Number(row_owner_type(data)));
    if let Ok(alias) = data.get_bytes_attr(&column::ALIAS) {
        unique_check.insert(column::ALIAS, Value::Bytes(alias.to_vec()));
    }
    // The db layer does the uniqueness check + update/delete atomically
    // within one transaction under the db lock.
    match db.migrate_row(row_id, &update_data, &unique_check) {
        Ok(migrated) => Some(migrated),
        Err(e) => {
            loge!("[OLD_APPID_UPGRADE]Migrate the legacy row failed, code:[{}].", e.code);
            None
        },
    }
}

/// Prepare the secret key pair of the legacy row: the key alias is derived
/// from the owner info and the row attributes, so the rows of the same owner
/// with the same attributes share one cached pair and the keys (and the hks
/// existence check) are prepared only once per owner.
fn prepare_keys<'a>(
    user_id: i32,
    data: &DbMap,
    new_calling_info: &CallingInfo,
    key_cache: &'a mut HashMap<(Vec<u8>, u32, u32, bool), (CallingInfo, SecretKey, SecretKey)>,
) -> Option<(&'a CallingInfo, &'a SecretKey, &'a SecretKey)> {
    let owner = data.get_bytes_attr(&column::OWNER).ok()?;
    let auth_type = data.get_enum_attr::<AuthType>(&column::AUTH_TYPE).ok()?;
    let accessibility = data.get_enum_attr::<Accessibility>(&column::ACCESSIBILITY).ok()?;
    let required_password_set = data.get_bool_attr(&column::REQUIRE_PASSWORD_SET).ok()?;
    let cache_key = (owner.to_vec(), auth_type as u32, accessibility as u32, required_password_set);
    if !key_cache.contains_key(&cache_key) {
        let old_calling_info = CallingInfo::new(user_id, OwnerType::Hap, owner.to_vec(), None);
        let old_secret_key =
            match SecretKey::new_without_alias(&old_calling_info, auth_type, accessibility, required_password_set) {
                Ok(key) => key,
                Err(e) => {
                    loge!("[OLD_APPID_UPGRADE]Build the old owner secret key failed, code:[{}].", e.code);
                    return None;
                },
            };
        let new_secret_key =
            match SecretKey::new_without_alias(new_calling_info, auth_type, accessibility, required_password_set) {
                Ok(key) => key,
                Err(e) => {
                    loge!("[OLD_APPID_UPGRADE]Build the new owner secret key failed, code:[{}].", e.code);
                    return None;
                },
            };
        let _ = generate_secret_key_if_needed(&new_secret_key);
        let _ = generate_secret_key_if_needed(&old_secret_key);
        key_cache.insert(cache_key.clone(), (old_calling_info, old_secret_key, new_secret_key));
    }
    let keys = key_cache.get(&cache_key)?;
    Some((&keys.0, &keys.1, &keys.2))
}

/// A lightweight error for the internal condition checks of the upgrade: the
/// caller only checks is_ok() / is_err() and discards the specific error.
fn skip(reason: &str) -> AssetError {
    AssetError::new(ErrCode::NotFound, reason.to_string(), "")
}

/// Probe the data matched without the owner conditions on the not found error:
/// once any data of another owner exists in the database, upload the fault
/// event and upgrade **both the DE and the CE databases** at once (the bms
/// old app ids check is done inside the upgrade per row). Ok(()) means the
/// upgrade happened: the caller retries the operation with the **current**
/// identity; Err(..) means no upgrade, the caller returns the original error.
pub(crate) fn try_upgrade_old_data(
    calling_info: &CallingInfo,
    query: &AssetMap,
    not_found_err: &AssetError,
    func_name: &str,
) -> Result<()> {
    let start = Instant::now();
    // Only the hap queries without the group tag can be upgraded: the data of
    // a group is bound to the group secret key and does not change with the app id.
    if calling_info.owner_type_enum() != OwnerType::Hap || query.get(&Tag::GroupId).is_some() {
        return Err(skip("not a hap query or has the group tag"));
    }
    let bundle_name = bundle_name_from_owner_info(calling_info.owner_info())
        .ok_or_else(|| skip("parse the bundle name from the owner info failed"))?;

        // The trigger: the database of this call contains data of another
    // owner. No bms check here - the upgrade itself filters the rows by
    // the old app ids per row.
    if !has_other_owner_data(calling_info, query) {
        return Err(skip("no data of another owner"));
    }

    // Triggered: upload the fault event and upgrade both DE and CE.
    upload_fault_system_event(
        calling_info,
        Instant::now(),
        func_name,
        "has data of another owner",
        not_found_err,
        &mut ExtDbMap::new(),
    );

    // Upgrade both the DE and the CE databases at once, so that the
    // following requests do not enter the upgrade path again.
    let result = upgrade_user_dbs(
        calling_info.user_id(),
        &bundle_name,
        calling_info.app_index() as i32,
        calling_info.owner_info(),
    );
    // Report the upgrade completion for the not-found fallback path.
    let report_func_name = format!("{}_upgrade", func_name);
    report_op_result(calling_info, start, &report_func_name, &bundle_name, &result);
    result?;
    logi!("[OLD_APPID_UPGRADE]All the data of the old owners in the db is migrated to the current caller.");
    Ok(())
}

/// Check whether the row is soft-deleted (SyncStatus=SyncDel), which is
/// invisible to the business queries but still occupies the uniqueness key.
fn is_sync_deleted(data: &DbMap) -> bool {
    data.get_num_attr(&column::SYNC_STATUS).map_or(false, |status| status == SyncStatus::SyncDel as u32)
}
/// Open the database by its name if the db file exists, to avoid creating an
/// empty database. Returns None if the file does not exist.
fn open_db_if_exist(user_id: i32, db_name: &str, db_key: Option<Vec<u8>>) -> Result<Option<Database>> {
    let is_ce = db_key.is_some();
    let dbs = if is_ce { get_ce_user_dbs(user_id)? } else { get_de_user_dbs(user_id)? };
    if !dbs.iter().any(|db| db == db_name) {
        logi!("[OLD_APPID_UPGRADE]The db:[{}] does not exist, skip upgrading.", db_name);
        return Ok(None);
    }
    Ok(Some(Database::build_with_file_name(user_id, db_name, &db_key)?))
}

/// The (alias, owner type) sets of the new owner used by the upgrade, aligned
/// with the uniqueness key (Owner, OwnerType, Alias): the sets of its active
/// rows (the duplicated legacy rows are removed and the new ones are kept) and
/// the sets of its soft-deleted rows (the user has deleted the data of these
/// aliases, the legacy rows must not be migrated back to life).
struct NewOwnerAliases {
    active: HashSet<(Vec<u8>, u32)>,
    deleted: HashSet<(Vec<u8>, u32)>,
}

/// Read the owner type of the row, part of the uniqueness key
/// (Owner, OwnerType, Alias).
fn row_owner_type(data: &DbMap) -> u32 {
    data.get_num_attr(&column::OWNER_TYPE).unwrap_or(0)
}

/// Collect the (alias, owner type) sets of the new owner from all the rows
/// (including the soft-deleted ones) of the database.
fn collect_new_owner_aliases(datas: &[DbMap], new_owner: &[u8]) -> NewOwnerAliases {
    let mut aliases = NewOwnerAliases { active: HashSet::new(), deleted: HashSet::new() };
    for data in datas {
        let is_new_owner = match data.get(column::OWNER) {
            Some(Value::Bytes(owner)) => owner.as_slice() == new_owner,
            _ => false,
        };
        if !is_new_owner {
            continue;
        }
        if let Ok(alias) = data.get_bytes_attr(&column::ALIAS) {
            let alias_key = (alias.to_vec(), row_owner_type(data));
            if is_sync_deleted(data) {
                aliases.deleted.insert(alias_key);
            } else {
                aliases.active.insert(alias_key);
            }
        }
    }
    aliases
}

/// The counters of one database upgrade.
#[derive(Default)]
struct UpgradeCounts {
    upgraded: usize,
    duplicated: usize,
    deleted: usize,
}
/// Extract the app id from the owner info: the owner info is the app id

/// plus a trailing '_' and the app index (a number, and the public key hash

/// contains no underscore), so the prefix before the last '_' is the app id.

fn extract_app_id(owner: &[u8]) -> Option<String> {

    let owner_str = String::from_utf8_lossy(owner);

    owner_str.rfind('_').map(|pos| owner_str[..pos].to_string())

}


/// Check whether the app id of the owner info (the owner info without the
/// trailing app index) belongs to the old app ids: a local set lookup without
/// any bms call. The app index is a number and the public key hash contains
/// no underscore, so the trailing segment is always the app index.
fn owner_in_old_app_ids(old_app_ids: &HashSet<String>, owner: &[u8]) -> bool {
    let owner_str = String::from_utf8_lossy(owner);
    match owner_str.rfind('_') {
        Some(pos) => old_app_ids.contains(&owner_str[..pos]),
        None => false,
    }
}

/// Classify the rows by the owner in one pass (pure, no mutations): the rows
/// of the new owner are dropped, the rows whose app id does not belong to
/// the old app ids are dropped, and all the remaining rows (including the
/// soft-deleted ones, handled later by the migration) are the candidates.
fn classify_rows_by_owner(
    datas: Vec<DbMap>,
    new_owner: &[u8],
    bundle_name: &str,
    user_id: i32,
) -> Vec<DbMap> {
    // Collect the distinct app ids of the other owners, then match the whole
    // batch against the old app ids of the bundle with one bms call: the
    // matched ids are checked locally below without any further bms call.
    let mut app_ids: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for data in &datas {
        let owner = match data.get(column::OWNER) {
            Some(Value::Bytes(owner)) => owner,
            _ => continue,
        };
        if owner.as_slice() == new_owner {
            continue;
        }
        if let Some(app_id) = extract_app_id(owner) {
            if seen.insert(app_id.clone()) {
                app_ids.push(app_id);
            }
        }
    }
    let flags = match_old_app_ids(bundle_name, user_id, &app_ids).unwrap_or_default();
    let matched: HashSet<String> = app_ids
        .iter()
        .zip(flags.iter())
        .filter(|(_, &flag)| flag)
        .map(|(app_id, _)| app_id.clone())
        .collect();
    let mut candidates = Vec::new();
    for data in datas {
        let owner = match data.get(column::OWNER) {
            Some(Value::Bytes(owner)) => owner,
            _ => continue,
        };
        // The data of the current owner needs no upgrade.
        if owner.as_slice() == new_owner {
            continue;
        }
        // Only the data whose app id (the owner info without the trailing app
        // index) belongs to the old app ids may be migrated or cleaned; the
        // data of any other owner is never touched.
        if !owner_in_old_app_ids(&matched, owner.as_slice()) {
            continue;
        }
        candidates.push(data);
    }
    candidates
}

/// The context shared by the candidate rows of one database upgrade.
struct UpgradeContext {
    user_id: i32,
    new_calling_info: CallingInfo,
    aliases: NewOwnerAliases,
    key_cache: HashMap<(Vec<u8>, u32, u32, bool), (CallingInfo, SecretKey, SecretKey)>,
    /// The plugin handle: None when the plugin fails to load — only the
    /// auth-none data can be upgraded in that case (via huks directly).
    load: Option<Box<dyn IAssetPlugin>>,
}

impl UpgradeContext {
    /// Build the context: the plugin load is best-effort — on failure only
    /// the auth-none data is upgraded (via huks directly), the data with
    /// authentication required is skipped.
    fn new(user_id: i32, new_owner: &[u8], aliases: NewOwnerAliases) -> Result<Self> {
        let load = match AssetPlugin::get_instance().load_plugin() {
            Ok(load) => Some(load),
            Err(e) => {
                loge!("[OLD_APPID_UPGRADE]Load the plugin failed, code:[{}], only the auth-none data will be upgraded via huks.", e.code);
                None
            },
        };
        Ok(Self {
            user_id,
            new_calling_info: CallingInfo::new(user_id, OwnerType::Hap, new_owner.to_vec(), None),
            aliases,
            key_cache: HashMap::new(),
            load,
        })
    }
}

/// Migrate the candidate rows: the soft-deleted, duplicated and deleted-alias
/// rows are collected for the batch removal (one `DELETE WHERE Id IN (...)`
/// at the end); the others are unwrapped with the old owner key and
/// re-encrypted with the new owner key, then persisted atomically via
/// `db.migrate_row` (which also handles any concurrent-add conflict).
fn migrate_candidates(db: &mut Database, ctx: &mut UpgradeContext, candidates: Vec<DbMap>, counts: &mut UpgradeCounts) {
    // The rows to delete are collected during the loop and removed in one
    // batch statement at the end, to reduce the sqlite interactions.
    let mut rows_to_delete: Vec<u32> = Vec::new();
    for mut data in candidates {
        // The soft-deleted legacy row means the user has already deleted
        // this data: collect it for the batch removal.
        if is_sync_deleted(&data) {
            if let Ok(row_id) = data.get_num_attr(&column::ID) {
                rows_to_delete.push(row_id);
                counts.deleted += 1;
            }
            continue;
        }
        if let Ok(alias) = data.get_bytes_attr(&column::ALIAS) {
            // The uniqueness key is (Owner, OwnerType, Alias): all the checks
            // below use the (alias, owner type) key of this row.
            let alias_key = (alias.to_vec(), row_owner_type(&data));
            // The data of another owner whose alias already exists under the
            // new owner is duplicated: collect it for the batch removal.
            if ctx.aliases.active.contains(&alias_key) {
                if let Ok(row_id) = data.get_num_attr(&column::ID) {
                    rows_to_delete.push(row_id);
                    counts.duplicated += 1;
                }
                continue;
            }
            // The alias is soft-deleted under the new owner: the user has
            // already deleted this data under the new identity, collect it
            // for the batch removal.
            if ctx.aliases.deleted.contains(&alias_key) {
                if let Ok(row_id) = data.get_num_attr(&column::ID) {
                    rows_to_delete.push(row_id);
                    counts.deleted += 1;
                }
                continue;
            }
            // Note: no real-time re-check is needed here — the db-layer
            // migrate_row (called via update_row_in_db) does the atomic
            // uniqueness check + update/delete within a transaction, which
            // covers the concurrent-add race window.
        }  else {
            // The alias is a required column (the add path always sets it): a
            // read failure means a corrupted row — skip it (keep the original).
            loge!("[OLD_APPID_UPGRADE]Read the alias of the legacy row failed, skip.");
            continue;
        };
        // Prepare the secret keys of the owner once: all the rows of the same
        // owner with the same attributes share the same cached key pair.
        let (_, old_secret_key, new_secret_key) =
            match prepare_keys(ctx.user_id, &data, &ctx.new_calling_info, &mut ctx.key_cache) {
                Some(keys) => keys,
                None => continue,
        };
        // Unwrap: use the plugin if loaded, or the huks crypto directly
        // for the auth-none data when the plugin is not available.
        let unwrap_result = match &ctx.load {
            Some(load) => {
                unwrap_data(ctx.user_id, &mut data, &ctx.new_calling_info, old_secret_key,
                    new_secret_key, load.as_ref())
            },
            None => {
                let auth_type = data.get_enum_attr::<AuthType>(&column::AUTH_TYPE)
                    .unwrap_or(AuthType::Any);
                if auth_type != AuthType::None {
                    loge!("[OLD_APPID_UPGRADE]Skip: the plugin is not loaded and the data requires authentication.");
                    continue;
                }
                unwrap_data_via_huks(&mut data, &ctx.new_calling_info, old_secret_key, new_secret_key)
            },
        };
        match unwrap_result {
            Ok(new_cipher) => {
                match update_row_in_db(db, &data, &new_cipher, ctx.new_calling_info.owner_info()) {
                    Some(true) => {
                        if let Ok(alias) = data.get_bytes_attr(&column::ALIAS) {
                            ctx.aliases.active.insert((alias.to_vec(), row_owner_type(&data)));
                        }
                        counts.upgraded += 1;
                    },
                    Some(false) => counts.duplicated += 1,
                    None => {},
                }
            },
            // Keep the original data on failure and continue with the next row.
            Err(e) => loge!("[OLD_APPID_UPGRADE]Unwrap data failed, code:[{}], keep the original data.", e.code),
        }
    }
    // Remove all the collected rows in one batch statement after the loop.
    if !rows_to_delete.is_empty() {
        match db.delete_rows_by_ids(&rows_to_delete) {
            Ok(n) => logi!("[OLD_APPID_UPGRADE]Batch removed [{}] legacy rows.", n),
            Err(e) => loge!("[OLD_APPID_UPGRADE]Batch remove failed, code:[{}], rows will be cleaned on the next run.", e.code),
        }
    }
}

/// Upgrade all the data of the old owners in one database: only the rows whose
/// owner belongs to one of the old app ids of the bundle (bms GetBundleInfoV9,
/// checked once per distinct owner) are classified, cleaned and migrated; the
/// data of any other owner is never touched. The rows are classified by the
/// owner in one pass first, then the candidates are migrated with the
/// alias-level checks only. The legacy data whose alias already exists under
/// the new owner is duplicated: the legacy row is removed and the new one is
/// kept. The soft-deleted legacy rows and the legacy rows whose alias is
/// soft-deleted under the new owner are removed physically: the user has
/// already deleted this data and it must not be migrated back to life.
fn upgrade_single_db(
    user_id: i32,
    db_name: &str,
    db_key: Option<Vec<u8>>,
    bundle_name: &str,
    new_owner: &[u8],
) -> Result<()> {
    let Some(mut db) = open_db_if_exist(user_id, db_name, db_key)? else {
        return Ok(());
    };
    // Serialize the upgrade of this database: the package changed event and
    // the not found fallback of the business operations may race on the same
    // database. The lock is acquired after the db is opened so the later
    // caller can still see the file existence check result.
    let db_lock = get_db_upgrade_lock(user_id, db_name);
    let _db_guard = db_lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // Query all the rows including the soft-deleted ones: the uniqueness key
    // (Owner, OwnerType, Alias) is also occupied by the soft-deleted rows.
    let datas = db.query_datas(&vec![], &DbMap::new(), None, false)?;
    let aliases = collect_new_owner_aliases(&datas, new_owner);
    let mut counts = UpgradeCounts::default();
    let candidates = classify_rows_by_owner(datas, new_owner, bundle_name, user_id);
    let mut ctx = UpgradeContext::new(user_id, new_owner, aliases)?;
    migrate_candidates(&mut db, &mut ctx, candidates, &mut counts);
    logi!("[OLD_APPID_UPGRADE]Upgrade the db:[{}] finish, upgraded rows:[{}], removed duplicated rows:[{}], removed deleted rows:[{}].",
        db_name, counts.upgraded, counts.duplicated, counts.deleted);
    Ok(())
}

/// Upgrade the CE database of the bundle only if the db key cipher file exists.
/// The user may not have unlocked the device yet: skip the CE upgrade in that
/// case.
fn upgrade_ce_db_if_unlocked(user_id: i32, db_name: &str, bundle_name: &str, new_owner: &[u8]) -> Result<()> {
    if !is_db_key_cipher_file_exist(user_id).unwrap_or(false) {
        return Ok(());
    }
    let db_key = get_db_key(user_id, true).map_err(|e| {
        loge!("[OLD_APPID_UPGRADE]Get the CE db key failed, code:[{}], skip upgrading the CE db.", e.code);
        e
    })?;
    let ce_db_name = format!("enc_{}", db_name);
    upgrade_single_db(user_id, &ce_db_name, db_key, bundle_name, new_owner)
}

/// Upgrade both the DE and the CE databases of the bundle: the two upgrades
/// are independent — one failing does not stop the other; the error is
/// returned after both are attempted.
fn upgrade_user_dbs(user_id: i32, bundle_name: &str, app_index: i32, new_owner: &[u8]) -> Result<()> {
    let db_name = format!("Hap_{}_{}", bundle_name, app_index);
    let mut result = Ok(());
    // Upgrade the DE database.
    if let Err(e) = upgrade_single_db(user_id, &db_name, None, bundle_name, new_owner) {
        loge!("[OLD_APPID_UPGRADE]Upgrade the DE db:[{}] failed, code:[{}].", db_name, e.code);
        result = Err(e);
    }
    // Upgrade the CE database only if the device is unlocked (the db key
    // cipher file exists): a CE failure does not affect the DE result.
    if let Err(e) = upgrade_ce_db_if_unlocked(user_id, &db_name, bundle_name, new_owner) {
        loge!("[OLD_APPID_UPGRADE]Upgrade the CE db of bundle:[{}] failed, code:[{}].", bundle_name, e.code);
        result = Err(e);
    }
    result
}

pub(crate) fn upgrade_db_data_on_package_changed(user_id: i32, bundle_name: &str, app_index: i32) {
    let _counter_user = AutoCounter::new();
    let start = Instant::now();
    let calling_info = CallingInfo::new_self();
    let new_app_id = match get_bundle_app_id(bundle_name, user_id) {
        Some(app_id) => app_id,
        None => {
            loge!("[OLD_APPID_UPGRADE]Get the current app id of bundle:[{}] failed, skip upgrading.", bundle_name);
            report_op_result(
                &calling_info,
                start,
                "on_package_changed_upgrade",
                bundle_name,
                &macros_lib::log_throw_error!(
                    macros_lib::hisysevent::function!(),
                    ErrCode::BmsError,
                    "[FATAL]Get the current app id failed."
                ),
            );
            return;
        },
    };
    let new_owner = format!("{}_{}", new_app_id, app_index);

    let result = upgrade_user_dbs(user_id, bundle_name, app_index, new_owner.as_bytes());
    report_op_result(&calling_info, start, "on_package_changed_upgrade", bundle_name, &result);
}
