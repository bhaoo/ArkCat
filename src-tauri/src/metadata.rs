use crate::get_userdata_dir;
use crate::proxy::{build_http_client_for_module, ProxyModule};
use chrono::{SecondsFormat, Utc};
use reqwest::header::HeaderMap;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tauri::http::{header, Method, Request, Response, StatusCode};
use tauri::{command, AppHandle, UriSchemeResponder};
use tokio::sync::{Mutex, OnceCell};

const USER_AGENT: &str = "ArkCat-Metadata/2.0";
const PROBE_TIMEOUT_SECS: u64 = 10;
const DOWNLOAD_TIMEOUT_SECS: u64 = 30;
const STATE_SCHEMA_VERSION: u32 = 1;

const KENGXXIAO_GACHA_URL: &str =
    "https://raw.githubusercontent.com/Kengxxiao/ArknightsGameData/master/zh_CN/gamedata/excel/gacha_table.json";
const KENGXXIAO_CHAR_URL: &str =
    "https://raw.githubusercontent.com/Kengxxiao/ArknightsGameData/master/zh_CN/gamedata/excel/character_table.json";
const PRTS_GACHA_URL: &str = "https://weedy.prts.wiki/gacha_table.json";

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);
static LEGACY_MIGRATION_DONE: OnceLock<()> = OnceLock::new();
static ASSET_FETCHER: OnceLock<MetadataAssetFetcher> = OnceLock::new();

type SingleflightCell = Arc<OnceCell<Result<Vec<u8>, String>>>;

struct MetadataAssetFetcher {
    inflight_assets: Mutex<HashMap<String, SingleflightCell>>,
}

impl MetadataAssetFetcher {
    fn new() -> Self {
        Self {
            inflight_assets: Mutex::new(HashMap::new()),
        }
    }

    fn global() -> &'static Self {
        ASSET_FETCHER.get_or_init(Self::new)
    }

    async fn get_or_fetch_char_icon(&self, char_id: &str) -> Result<Vec<u8>, String> {
        let dir = arknights_char_icons_dir()?;
        let file_path = dir.join(format!("{}.png", char_id));
        if let Ok(bytes) = tokio::fs::read(&file_path).await {
            if is_valid_png(&bytes) {
                return Ok(bytes);
            }
        }

        let key = format!("arknights:char_icon:{}", char_id);
        let cell: SingleflightCell = {
            let mut inflight = self.inflight_assets.lock().await;
            inflight
                .entry(key.clone())
                .or_insert_with(|| Arc::new(OnceCell::new()))
                .clone()
        };

        let char_id_owned = char_id.to_string();
        let path_owned = file_path.clone();
        let result = cell
            .get_or_init(|| async move {
                if let Ok(bytes) = tokio::fs::read(&path_owned).await {
                    if is_valid_png(&bytes) {
                        return Ok(bytes);
                    }
                }

                let client = build_client(DOWNLOAD_TIMEOUT_SECS)?;
                let sources = [
                    format!(
                        "https://torappu.prts.wiki/assets/char_avatar/{}.png",
                        char_id_owned
                    ),
                    format!(
                        "https://raw.githubusercontent.com/yuanyan3060/ArknightsGameResource/main/avatar/{}.png",
                        char_id_owned
                    ),
                ];

                let mut last_err = String::from("所有头像源均不可用");
                for url in sources {
                    match client.get(&url).send().await {
                        Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                            Ok(bytes) => {
                                let vec = bytes.to_vec();
                                if is_valid_png(&vec) {
                                    let _ = write_bytes_atomic(&path_owned, &vec);
                                    return Ok(vec);
                                }
                                last_err = format!("{} 返回非 PNG 数据", url);
                            }
                            Err(err) => {
                                last_err = format!("读取 {} 失败: {}", url, err);
                            }
                        },
                        Ok(resp) => {
                            last_err = format!("{} 返回 HTTP {}", url, resp.status().as_u16());
                        }
                        Err(err) => {
                            last_err = format!("请求 {} 失败: {}", url, err);
                        }
                    }
                }

                Err(last_err)
            })
            .await
            .clone();

        {
            let mut inflight = self.inflight_assets.lock().await;
            if let Some(existing) = inflight.get(&key) {
                if Arc::ptr_eq(existing, &cell) {
                    inflight.remove(&key);
                }
            }
        }

        result
    }
}

fn default_state_schema_version() -> u32 {
    STATE_SCHEMA_VERSION
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AkCharMeta {
    pub id: String,
    pub name: String,
    /// 1-6 星
    pub rarity: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AkPoolMeta {
    pub pool_id: String,
    pub pool_name: String,
    pub rule_type: String,
    pub open_time: i64,
    pub end_time: i64,
    #[serde(default)]
    pub up6_ids: Vec<String>,
    #[serde(default)]
    pub up5_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limited_char_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weight_up6_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_free_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linkage_guarantee_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linkage_guarantee_loop: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceValidator {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_length: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DataChecksums {
    #[serde(default)]
    pub characters: String,
    #[serde(default)]
    pub pools: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MetadataSourcesState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kengxxiao_char: Option<SourceValidator>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kengxxiao_gacha: Option<SourceValidator>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prts_gacha: Option<SourceValidator>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataRuntimeState {
    #[serde(default = "default_state_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub last_checked_at: String,
    #[serde(default)]
    pub last_synced_at: String,
    #[serde(default)]
    pub last_error: String,
    #[serde(default)]
    pub data_checksums: DataChecksums,
    #[serde(default)]
    pub sources: MetadataSourcesState,
}

impl Default for MetadataRuntimeState {
    fn default() -> Self {
        Self {
            schema_version: STATE_SCHEMA_VERSION,
            last_checked_at: String::new(),
            last_synced_at: String::new(),
            last_error: String::new(),
            data_checksums: DataChecksums::default(),
            sources: MetadataSourcesState::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AkCacheStats {
    pub avatar_count: u64,
    pub avatar_bytes: u64,
    pub data_bytes: u64,
    pub total_bytes: u64,
    pub last_checked_at: String,
    pub last_synced_at: String,
    pub last_error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AkGamedataBundle {
    pub has_local_data: bool,
    pub chars: HashMap<String, AkCharMeta>,
    pub pools: HashMap<String, AkPoolMeta>,
    pub cache_stats: AkCacheStats,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataCheckUpdateResult {
    pub has_update: bool,
    pub is_first_init: bool,
    pub chars_need_update: bool,
    pub pools_need_update: bool,
    pub checked_at: String,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataSyncCoreResult {
    pub updated: bool,
    pub chars_updated: bool,
    pub pools_updated: bool,
    pub char_count: usize,
    pub pool_count: usize,
    pub bundle: AkGamedataBundle,
}

fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn sha256_upper_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:X}", hasher.finalize())
}

fn is_valid_png(bytes: &[u8]) -> bool {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    bytes.len() > PNG_SIG.len() && &bytes[..PNG_SIG.len()] == PNG_SIG
}

fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }

    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let tmp_path =
        path.with_file_name(format!(".{}.tmp.{}.{}", file_name, std::process::id(), seq));

    fs::write(&tmp_path, bytes).map_err(|e| format!("写入临时文件失败: {}", e))?;

    if let Err(first_err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(path);
        if let Err(second_err) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("原子替换文件失败: {} ({})", second_err, first_err));
        }
    }

    Ok(())
}

fn metadata_root_dir() -> Result<PathBuf, String> {
    let dir = get_userdata_dir()?.join("metadata");
    if !dir.exists() {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    Ok(dir)
}

fn arknights_data_dir() -> Result<PathBuf, String> {
    let dir = metadata_root_dir()?.join("data").join("arknights");
    if !dir.exists() {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    Ok(dir)
}

fn metadata_assets_dir() -> Result<PathBuf, String> {
    let dir = metadata_root_dir()?.join("assets");
    if !dir.exists() {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    Ok(dir)
}

fn arknights_char_icons_dir() -> Result<PathBuf, String> {
    let dir = metadata_assets_dir()?
        .join("arknights")
        .join("images")
        .join("character")
        .join("icon");
    if !dir.exists() {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    Ok(dir)
}

fn characters_data_path() -> Result<PathBuf, String> {
    Ok(arknights_data_dir()?.join("characters.json"))
}

fn pools_data_path() -> Result<PathBuf, String> {
    Ok(arknights_data_dir()?.join("pools.json"))
}

fn runtime_state_path() -> Result<PathBuf, String> {
    Ok(metadata_root_dir()?.join("state.json"))
}

fn migrate_legacy_cache_in(userdata_root: &Path) -> Result<usize, String> {
    let legacy_root = userdata_root.join("cache").join("arknights");
    if !legacy_root.exists() {
        return Ok(0);
    }

    let mut migrated = 0usize;
    let legacy_avatars = legacy_root.join("avatars");
    if legacy_avatars.is_dir() {
        let target_dir = userdata_root
            .join("metadata")
            .join("assets")
            .join("arknights")
            .join("images")
            .join("character")
            .join("icon");
        if !target_dir.exists() {
            fs::create_dir_all(&target_dir).map_err(|e| e.to_string())?;
        }

        if let Ok(entries) = fs::read_dir(&legacy_avatars) {
            for entry in entries.flatten() {
                let src_path = entry.path();
                if !src_path.is_file() {
                    continue;
                }
                let Some(file_name) = src_path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                let Some(char_id) = file_name.strip_suffix(".png") else {
                    continue;
                };
                if !is_valid_char_id(char_id) {
                    continue;
                }
                let dst_path = target_dir.join(file_name);
                if dst_path.exists() {
                    continue;
                }
                if fs::rename(&src_path, &dst_path).is_ok() {
                    migrated += 1;
                } else if fs::copy(&src_path, &dst_path).is_ok() {
                    let _ = fs::remove_file(&src_path);
                    migrated += 1;
                }
            }
        }
    }

    let _ = fs::remove_dir_all(&legacy_root);
    let legacy_cache_parent = userdata_root.join("cache");
    if legacy_cache_parent.is_dir() {
        let is_empty = fs::read_dir(&legacy_cache_parent)
            .map(|mut it| it.next().is_none())
            .unwrap_or(false);
        if is_empty {
            let _ = fs::remove_dir(&legacy_cache_parent);
        }
    }

    Ok(migrated)
}

fn ensure_legacy_cache_migrated() {
    LEGACY_MIGRATION_DONE.get_or_init(|| {
        if let Ok(root) = get_userdata_dir() {
            if let Ok(count) = migrate_legacy_cache_in(&root) {
                if count > 0 {
                    log::info!("[metadata] 已从旧 cache 目录迁移 {} 张干员头像", count);
                }
            }
        }
    });
}

fn build_client(timeout_secs: u64) -> Result<Client, String> {
    build_http_client_for_module(
        USER_AGENT,
        Duration::from_secs(timeout_secs),
        ProxyModule::Metadata,
    )
    .map(|(client, _)| client)
}

fn load_runtime_state() -> MetadataRuntimeState {
    let Ok(path) = runtime_state_path() else {
        return MetadataRuntimeState::default();
    };
    if !path.exists() {
        return MetadataRuntimeState::default();
    }
    fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<MetadataRuntimeState>(&s).ok())
        .unwrap_or_default()
}

fn save_runtime_state(state: &MetadataRuntimeState) -> Result<(), String> {
    let path = runtime_state_path()?;
    let bytes = serde_json::to_vec_pretty(state).map_err(|e| e.to_string())?;
    write_bytes_atomic(&path, &bytes)
}

fn extract_validator_from_headers(headers: &HeaderMap) -> SourceValidator {
    let etag = headers
        .get(reqwest::header::ETAG)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let last_modified = headers
        .get(reqwest::header::LAST_MODIFIED)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let content_length = headers
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok());

    SourceValidator {
        etag,
        last_modified,
        content_length,
    }
}

fn validator_matches(local: Option<&SourceValidator>, remote: &SourceValidator) -> bool {
    let Some(local) = local else {
        return false;
    };

    if let (Some(l_etag), Some(r_etag)) = (&local.etag, &remote.etag) {
        return l_etag == r_etag;
    }

    if let (Some(l_lm), Some(r_lm)) = (&local.last_modified, &remote.last_modified) {
        if l_lm != r_lm {
            return false;
        }
        if let (Some(l_len), Some(r_len)) = (local.content_length, remote.content_length) {
            return l_len == r_len;
        }
        return true;
    }

    if let (Some(l_len), Some(r_len)) = (local.content_length, remote.content_length) {
        return l_len == r_len;
    }

    false
}

async fn head_source_validator(client: &Client, url: &str) -> Result<SourceValidator, String> {
    let resp = client
        .head(url)
        .send()
        .await
        .map_err(|e| format!("HEAD {} 失败: {}", url, e))?;

    if !resp.status().is_success() {
        return Err(format!("HEAD {} 返回 HTTP {}", url, resp.status().as_u16()));
    }

    Ok(extract_validator_from_headers(resp.headers()))
}

async fn fetch_json_with_validator(
    client: &Client,
    url: &str,
) -> Result<(Value, SourceValidator), String> {
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("请求 {} 失败: {}", url, e))?;

    if !resp.status().is_success() {
        return Err(format!("请求 {} 返回 HTTP {}", url, resp.status().as_u16()));
    }

    let mut validator = extract_validator_from_headers(resp.headers());
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("读取 {} 响应失败: {}", url, e))?;
    if validator.content_length.is_none() {
        validator.content_length = Some(bytes.len() as u64);
    }

    let val: Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("解析 JSON 失败 ({}): {}", url, e))?;
    Ok((val, validator))
}

fn parse_rarity(val: &Value) -> u8 {
    if let Some(n) = val.as_u64() {
        return (n + 1).min(6) as u8;
    }
    match val.as_str().unwrap_or("") {
        "TIER_1" => 1,
        "TIER_2" => 2,
        "TIER_3" => 3,
        "TIER_4" => 4,
        "TIER_5" => 5,
        "TIER_6" => 6,
        _ => 0,
    }
}

fn parse_chars_list(char_table: &Value) -> Vec<AkCharMeta> {
    let mut chars = Vec::new();
    let Some(obj) = char_table.as_object() else {
        return chars;
    };
    for (id, item) in obj {
        if !id.starts_with("char_") {
            continue;
        }
        let Some(name) = item.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let rarity = item.get("rarity").map(parse_rarity).unwrap_or(0);
        chars.push(AkCharMeta {
            id: id.clone(),
            name: name.to_string(),
            rarity,
        });
    }
    chars.sort_by(|a, b| a.id.cmp(&b.id));
    chars
}

#[derive(Debug, Default, Clone)]
struct PrtsPoolDetail {
    up6_ids: Vec<String>,
    up5_ids: Vec<String>,
    limited_char_id: Option<String>,
    weight_up6_ids: Vec<String>,
}

fn push_unique(target: &mut Vec<String>, seen: &mut HashSet<String>, value: &str) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return;
    }
    if seen.insert(trimmed.to_string()) {
        target.push(trimmed.to_string());
    }
}

fn extract_prts_details(prts_table: &Value) -> HashMap<String, PrtsPoolDetail> {
    let mut details = HashMap::new();
    let Some(list) = prts_table.get("gachaPoolClient").and_then(|v| v.as_array()) else {
        return details;
    };

    for pool in list {
        let Some(pool_id) = pool.get("gachaPoolId").and_then(|v| v.as_str()) else {
            continue;
        };
        let detail_info = pool
            .get("gachaPoolDetail")
            .and_then(|v| v.get("detailInfo"));

        let limited_char_id = detail_info
            .and_then(|d| d.get("limitedChar"))
            .and_then(|l| l.as_array())
            .and_then(|a| a.first())
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);

        let mut up6_ids = Vec::new();
        let mut up6_seen = HashSet::new();
        let mut up5_ids = Vec::new();
        let mut up5_seen = HashSet::new();

        if let Some(per_char) = detail_info
            .and_then(|d| d.get("upCharInfo"))
            .and_then(|u| u.get("perCharList"))
            .and_then(|p| p.as_array())
        {
            for entry in per_char {
                let rank = entry
                    .get("rarityRank")
                    .and_then(|r| r.as_i64())
                    .unwrap_or(-1);
                let Some(ids) = entry.get("charIdList").and_then(|c| c.as_array()) else {
                    continue;
                };
                for id_val in ids {
                    if let Some(cid) = id_val.as_str() {
                        if rank == 5 {
                            push_unique(&mut up6_ids, &mut up6_seen, cid);
                        } else if rank == 4 {
                            push_unique(&mut up5_ids, &mut up5_seen, cid);
                        }
                    }
                }
            }
        }

        let mut weight_up6_ids = Vec::new();
        let mut weight_seen = HashSet::new();
        if let Some(weight_list) = detail_info
            .and_then(|d| d.get("weightUpCharInfoList"))
            .and_then(|w| w.as_array())
        {
            for entry in weight_list {
                let rank = entry
                    .get("rarityRank")
                    .and_then(|r| r.as_i64())
                    .unwrap_or(-1);
                if rank == 5 {
                    if let Some(cid) = entry.get("charId").and_then(|c| c.as_str()) {
                        push_unique(&mut weight_up6_ids, &mut weight_seen, cid);
                    }
                }
            }
        }

        details.insert(
            pool_id.to_string(),
            PrtsPoolDetail {
                up6_ids,
                up5_ids,
                limited_char_id,
                weight_up6_ids,
            },
        );
    }

    details
}

fn infer_rule_type(pool_id: &str) -> String {
    if pool_id.starts_with("BOOT") {
        return "BOOT".to_string();
    }
    if pool_id.starts_with("CLASSIC_ATTAIN") {
        return "CLASSIC_ATTAIN".to_string();
    }
    if pool_id.starts_with("CLASSIC_DOUBLE") {
        return "CLASSIC_DOUBLE".to_string();
    }
    if pool_id.starts_with("RETURN") {
        return "BACKFLOW".to_string();
    }
    let prefix = pool_id.split('_').next().unwrap_or("");
    if prefix == "NORM" {
        "NORMAL".to_string()
    } else {
        prefix.to_string()
    }
}

fn parse_pools_list(gacha_table: &Value, prts_table: Option<&Value>) -> Vec<AkPoolMeta> {
    let mut pools: HashMap<String, AkPoolMeta> = HashMap::new();
    let prts_details = prts_table.map(extract_prts_details).unwrap_or_default();

    if let Some(list) = gacha_table
        .get("gachaPoolClient")
        .and_then(|v| v.as_array())
    {
        for p in list {
            let Some(pool_id) = p.get("gachaPoolId").and_then(|v| v.as_str()) else {
                continue;
            };
            let pool_name = p
                .get("gachaPoolName")
                .and_then(|v| v.as_str())
                .unwrap_or(pool_id)
                .to_string();
            let rule_type = p
                .get("gachaRuleType")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| infer_rule_type(pool_id));
            let open_time = p.get("openTime").and_then(|v| v.as_i64()).unwrap_or(0);
            let end_time = p.get("endTime").and_then(|v| v.as_i64()).unwrap_or(0);

            let prts = prts_details.get(pool_id);

            let limit_free_count = p
                .get("limitParam")
                .and_then(|l| l.get("freeCount"))
                .and_then(|v| v.as_u64())
                .filter(|&v| v > 0)
                .map(|v| v as u32);
            let limited_char_id = p
                .get("limitParam")
                .and_then(|l| l.get("limitedCharId"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .or_else(|| prts.and_then(|d| d.limited_char_id.clone()));

            let linkage_loop_6 = p
                .get("linkageParam")
                .and_then(|l| l.get("loopTarget6Count"))
                .and_then(|v| v.as_u64())
                .filter(|&v| v > 0)
                .map(|v| v as u32);
            let linkage_g6 = p
                .get("linkageParam")
                .and_then(|l| l.get("guaranteeTarget6Count"))
                .and_then(|v| v.as_u64())
                .filter(|&v| v > 0)
                .map(|v| v as u32);
            let (linkage_guarantee_count, linkage_guarantee_loop) =
                match (linkage_loop_6, linkage_g6) {
                    (Some(count), _) => (Some(count), Some(true)),
                    (None, Some(count)) => (Some(count), Some(false)),
                    (None, None) => (None, None),
                };

            let (up6_ids, up5_ids, weight_up6_ids) = match prts {
                Some(d) => (
                    d.up6_ids.clone(),
                    d.up5_ids.clone(),
                    d.weight_up6_ids.clone(),
                ),
                None => (Vec::new(), Vec::new(), Vec::new()),
            };

            pools.insert(
                pool_id.to_string(),
                AkPoolMeta {
                    pool_id: pool_id.to_string(),
                    pool_name,
                    rule_type,
                    open_time,
                    end_time,
                    up6_ids,
                    up5_ids,
                    limited_char_id,
                    weight_up6_ids,
                    limit_free_count,
                    linkage_guarantee_count,
                    linkage_guarantee_loop,
                },
            );
        }
    }

    if let Some(newbee) = gacha_table
        .get("newbeeGachaPoolClient")
        .and_then(|v| v.as_array())
    {
        for p in newbee {
            let Some(pool_id) = p.get("gachaPoolId").and_then(|v| v.as_str()) else {
                continue;
            };
            pools
                .entry(pool_id.to_string())
                .or_insert_with(|| AkPoolMeta {
                    pool_id: pool_id.to_string(),
                    pool_name: "新手寻访".to_string(),
                    rule_type: "BOOT".to_string(),
                    open_time: 0,
                    end_time: 0,
                    up6_ids: Vec::new(),
                    up5_ids: Vec::new(),
                    limited_char_id: None,
                    weight_up6_ids: Vec::new(),
                    limit_free_count: None,
                    linkage_guarantee_count: None,
                    linkage_guarantee_loop: None,
                });
        }
    }

    // 补充仅 PRTS 收录、Kengxxiao 尚未更新的近期卡池
    for (pool_id, detail) in prts_details {
        if pools.contains_key(&pool_id) {
            continue;
        }
        let rule_type = infer_rule_type(&pool_id);
        let pool_name = if rule_type == "BOOT" {
            "新手寻访".to_string()
        } else {
            pool_id.clone()
        };
        pools.insert(
            pool_id.clone(),
            AkPoolMeta {
                pool_id,
                pool_name,
                rule_type,
                open_time: 0,
                end_time: 0,
                up6_ids: detail.up6_ids,
                up5_ids: detail.up5_ids,
                limited_char_id: detail.limited_char_id,
                weight_up6_ids: detail.weight_up6_ids,
                limit_free_count: None,
                linkage_guarantee_count: None,
                linkage_guarantee_loop: None,
            },
        );
    }

    let mut list: Vec<AkPoolMeta> = pools.into_values().collect();
    list.sort_by(|a, b| a.open_time.cmp(&b.open_time).then(a.pool_id.cmp(&b.pool_id)));
    list
}

fn load_local_chars_map() -> HashMap<String, AkCharMeta> {
    let Ok(path) = characters_data_path() else {
        return HashMap::new();
    };
    let Ok(bytes) = fs::read(&path) else {
        return HashMap::new();
    };
    let Ok(list) = serde_json::from_slice::<Vec<AkCharMeta>>(&bytes) else {
        return HashMap::new();
    };
    list.into_iter().map(|c| (c.id.clone(), c)).collect()
}

fn load_local_pools_map() -> HashMap<String, AkPoolMeta> {
    let Ok(path) = pools_data_path() else {
        return HashMap::new();
    };
    let Ok(bytes) = fs::read(&path) else {
        return HashMap::new();
    };
    let Ok(list) = serde_json::from_slice::<Vec<AkPoolMeta>>(&bytes) else {
        return HashMap::new();
    };
    list.into_iter().map(|p| (p.pool_id.clone(), p)).collect()
}

fn collect_cache_stats(state: &MetadataRuntimeState) -> Result<AkCacheStats, String> {
    let data_dir = arknights_data_dir()?;
    let icons_dir = arknights_char_icons_dir()?;

    let mut data_bytes = 0u64;
    if let Ok(entries) = fs::read_dir(&data_dir) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    data_bytes = data_bytes.saturating_add(meta.len());
                }
            }
        }
    }

    let mut avatar_count = 0u64;
    let mut avatar_bytes = 0u64;
    if let Ok(entries) = fs::read_dir(&icons_dir) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() && meta.len() > 0 {
                    avatar_count += 1;
                    avatar_bytes = avatar_bytes.saturating_add(meta.len());
                }
            }
        }
    }

    Ok(AkCacheStats {
        avatar_count,
        avatar_bytes,
        data_bytes,
        total_bytes: avatar_bytes.saturating_add(data_bytes),
        last_checked_at: state.last_checked_at.clone(),
        last_synced_at: state.last_synced_at.clone(),
        last_error: state.last_error.clone(),
    })
}

fn build_local_bundle(state: &MetadataRuntimeState, warning: Option<String>) -> Result<AkGamedataBundle, String> {
    let chars = load_local_chars_map();
    let pools = load_local_pools_map();
    let has_local_data = !chars.is_empty() && !pools.is_empty();
    let cache_stats = collect_cache_stats(state)?;

    Ok(AkGamedataBundle {
        has_local_data,
        chars,
        pools,
        cache_stats,
        warning,
    })
}

#[command]
pub async fn metadata_load_local() -> Result<AkGamedataBundle, String> {
    ensure_legacy_cache_migrated();
    let state = load_runtime_state();
    let warning = if state.last_error.is_empty() {
        None
    } else {
        Some(state.last_error.clone())
    };
    build_local_bundle(&state, warning)
}

#[command]
pub async fn metadata_check_update() -> Result<MetadataCheckUpdateResult, String> {
    ensure_legacy_cache_migrated();
    let checked_at = now_iso();
    let mut state = load_runtime_state();
    state.last_checked_at = checked_at.clone();

    let chars_exists = characters_data_path().map(|p| p.exists()).unwrap_or(false);
    let pools_exists = pools_data_path().map(|p| p.exists()).unwrap_or(false);
    let is_first_init = !chars_exists || !pools_exists;

    let client = build_client(PROBE_TIMEOUT_SECS)?;
    let (char_res, gacha_res, prts_res) = tokio::join!(
        head_source_validator(&client, KENGXXIAO_CHAR_URL),
        head_source_validator(&client, KENGXXIAO_GACHA_URL),
        head_source_validator(&client, PRTS_GACHA_URL),
    );

    let mut errors = Vec::new();
    let mut success_count = 0usize;

    let chars_remote_changed = match char_res {
        Ok(remote) => {
            success_count += 1;
            !validator_matches(state.sources.kengxxiao_char.as_ref(), &remote)
        }
        Err(err) => {
            errors.push(err);
            false
        }
    };

    let gacha_remote_changed = match gacha_res {
        Ok(remote) => {
            success_count += 1;
            !validator_matches(state.sources.kengxxiao_gacha.as_ref(), &remote)
        }
        Err(err) => {
            errors.push(err);
            false
        }
    };

    let prts_remote_changed = match prts_res {
        Ok(remote) => {
            success_count += 1;
            !validator_matches(state.sources.prts_gacha.as_ref(), &remote)
        }
        Err(err) => {
            errors.push(err);
            false
        }
    };

    if success_count == 0 {
        let err_msg = format!("检查元数据更新失败：{}", errors.join("；"));
        state.last_error = err_msg.clone();
        let _ = save_runtime_state(&state);
        return Err(err_msg);
    }

    let chars_need_update = !chars_exists || chars_remote_changed;
    let pools_need_update = !pools_exists || gacha_remote_changed || prts_remote_changed;
    let has_update = chars_need_update || pools_need_update;

    let warning = if errors.is_empty() {
        state.last_error.clear();
        None
    } else {
        let msg = errors.join("；");
        state.last_error = msg.clone();
        Some(msg)
    };
    let _ = save_runtime_state(&state);

    Ok(MetadataCheckUpdateResult {
        has_update,
        is_first_init,
        chars_need_update,
        pools_need_update,
        checked_at,
        warning,
    })
}

#[command]
pub async fn metadata_sync_core(
    force: Option<bool>,
    chars_need_update: Option<bool>,
    pools_need_update: Option<bool>,
) -> Result<MetadataSyncCoreResult, String> {
    ensure_legacy_cache_migrated();
    let force = force.unwrap_or(false);
    let now = now_iso();
    let mut state = load_runtime_state();
    state.last_checked_at = now.clone();

    let chars_path = characters_data_path()?;
    let pools_path = pools_data_path()?;
    let chars_exists = chars_path.exists();
    let pools_exists = pools_path.exists();

    let client = build_client(DOWNLOAD_TIMEOUT_SECS)?;

    let (should_sync_chars, should_sync_pools) = if force {
        (true, true)
    } else if chars_need_update.is_some() || pools_need_update.is_some() {
        (
            !chars_exists || chars_need_update.unwrap_or(false),
            !pools_exists || pools_need_update.unwrap_or(false),
        )
    } else {
        // 未传入探测结果时自动执行一次 HEAD 探测
        let probe_client = build_client(PROBE_TIMEOUT_SECS)?;
        let (char_res, gacha_res, prts_res) = tokio::join!(
            head_source_validator(&probe_client, KENGXXIAO_CHAR_URL),
            head_source_validator(&probe_client, KENGXXIAO_GACHA_URL),
            head_source_validator(&probe_client, PRTS_GACHA_URL),
        );
        let c_changed = char_res
            .map(|r| !validator_matches(state.sources.kengxxiao_char.as_ref(), &r))
            .unwrap_or(false);
        let g_changed = gacha_res
            .map(|r| !validator_matches(state.sources.kengxxiao_gacha.as_ref(), &r))
            .unwrap_or(false);
        let p_changed = prts_res
            .map(|r| !validator_matches(state.sources.prts_gacha.as_ref(), &r))
            .unwrap_or(false);
        (
            !chars_exists || c_changed,
            !pools_exists || g_changed || p_changed,
        )
    };

    let mut warnings = Vec::new();
    let mut chars_updated = false;
    let mut pools_updated = false;

    let char_fut = async {
        if should_sync_chars {
            Some(fetch_json_with_validator(&client, KENGXXIAO_CHAR_URL).await)
        } else {
            None
        }
    };

    let gacha_fut = async {
        if should_sync_pools {
            Some(fetch_json_with_validator(&client, KENGXXIAO_GACHA_URL).await)
        } else {
            None
        }
    };

    let prts_fut = async {
        if should_sync_pools {
            Some(fetch_json_with_validator(&client, PRTS_GACHA_URL).await)
        } else {
            None
        }
    };

    let (char_fetch, gacha_fetch, prts_fetch) = tokio::join!(char_fut, gacha_fut, prts_fut);

    if let Some(res) = char_fetch {
        match res {
            Ok((char_val, validator)) => {
                let list = parse_chars_list(&char_val);
                if list.is_empty() {
                    warnings.push("干员表解析为空，已保留本地数据".to_string());
                } else {
                    let bytes = serde_json::to_vec_pretty(&list).map_err(|e| e.to_string())?;
                    let next_checksum = sha256_upper_hex(&bytes);
                    write_bytes_atomic(&chars_path, &bytes)?;
                    chars_updated =
                        !chars_exists || !state.data_checksums.characters.eq_ignore_ascii_case(&next_checksum);
                    state.data_checksums.characters = next_checksum;
                    state.sources.kengxxiao_char = Some(validator);
                }
            }
            Err(err) => warnings.push(err),
        }
    }

    if should_sync_pools {
        match (gacha_fetch, prts_fetch) {
            (Some(Ok((gacha_val, gacha_validator))), Some(Ok((prts_val, prts_validator)))) => {
                let list = parse_pools_list(&gacha_val, Some(&prts_val));
                if list.is_empty() {
                    warnings.push("卡池表解析为空，已保留本地数据".to_string());
                } else {
                    let bytes = serde_json::to_vec_pretty(&list).map_err(|e| e.to_string())?;
                    let next_checksum = sha256_upper_hex(&bytes);
                    write_bytes_atomic(&pools_path, &bytes)?;
                    pools_updated =
                        !pools_exists || !state.data_checksums.pools.eq_ignore_ascii_case(&next_checksum);
                    state.data_checksums.pools = next_checksum;
                    state.sources.kengxxiao_gacha = Some(gacha_validator);
                    state.sources.prts_gacha = Some(prts_validator);
                }
            }
            (Some(Ok((gacha_val, gacha_validator))), Some(Err(prts_err))) => {
                warnings.push(prts_err);
                // 本地尚无 pools.json 时先写入基础卡池信息（不更新 prts_gacha 指纹，下次启动继续补齐 UP）
                // 本地已有完整 pools.json 时不降级覆盖已有 UP 信息
                if !pools_exists {
                    let list = parse_pools_list(&gacha_val, None);
                    if !list.is_empty() {
                        let bytes = serde_json::to_vec_pretty(&list).map_err(|e| e.to_string())?;
                        let next_checksum = sha256_upper_hex(&bytes);
                        write_bytes_atomic(&pools_path, &bytes)?;
                        pools_updated = true;
                        state.data_checksums.pools = next_checksum;
                        state.sources.kengxxiao_gacha = Some(gacha_validator);
                    }
                }
            }
            (Some(Err(gacha_err)), Some(Ok((_prts_val, _)))) => {
                warnings.push(gacha_err);
            }
            (Some(Err(gacha_err)), Some(Err(prts_err))) => {
                warnings.push(gacha_err);
                warnings.push(prts_err);
            }
            _ => {}
        }
    }

    let updated = chars_updated || pools_updated;
    if warnings.is_empty() {
        state.last_error.clear();
        state.last_synced_at = now;
    } else {
        if updated {
            state.last_synced_at = now;
        }
        state.last_error = warnings.join("；");
    }
    save_runtime_state(&state)?;

    let warning = if warnings.is_empty() {
        None
    } else {
        Some(warnings.join("；"))
    };

    if (should_sync_chars || should_sync_pools)
        && !updated
        && !warnings.is_empty()
        && (!chars_path.exists() || !pools_path.exists())
    {
        return Err(warnings.join("；"));
    }

    let bundle = build_local_bundle(&state, warning)?;
    let char_count = bundle.chars.len();
    let pool_count = bundle.pools.len();

    Ok(MetadataSyncCoreResult {
        updated,
        chars_updated,
        pools_updated,
        char_count,
        pool_count,
        bundle,
    })
}

#[command]
pub async fn metadata_cache_stats() -> Result<AkCacheStats, String> {
    ensure_legacy_cache_migrated();
    let state = load_runtime_state();
    collect_cache_stats(&state)
}

#[command]
pub async fn metadata_clear_image_cache() -> Result<AkCacheStats, String> {
    ensure_legacy_cache_migrated();
    let assets_dir = metadata_assets_dir()?;
    if assets_dir.exists() {
        fs::remove_dir_all(&assets_dir).map_err(|e| e.to_string())?;
    }
    let _ = arknights_char_icons_dir()?;
    let state = load_runtime_state();
    collect_cache_stats(&state)
}

fn is_valid_char_id(id: &str) -> bool {
    id.starts_with("char_")
        && id.len() <= 80
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn parse_arkcat_asset_route(uri_path: &str) -> Option<String> {
    let segments: Vec<&str> = uri_path
        .trim_start_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();

    if segments.len() != 5 {
        return None;
    }

    if segments[0] != "arknights"
        || segments[1] != "images"
        || segments[2] != "character"
        || segments[3] != "icon"
    {
        return None;
    }

    let raw_id = segments[4].trim();
    let char_id = raw_id.strip_suffix(".png").unwrap_or(raw_id);
    if is_valid_char_id(char_id) {
        Some(char_id.to_string())
    } else {
        None
    }
}

fn build_http_response(
    status: StatusCode,
    content_type: &str,
    body: Vec<u8>,
    immutable: bool,
) -> Response<Vec<u8>> {
    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, OPTIONS");

    if immutable {
        builder = builder.header(header::CACHE_CONTROL, "public, max-age=31536000, immutable");
    } else {
        builder = builder.header(header::CACHE_CONTROL, "no-store");
    }

    builder
        .body(body)
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

pub fn handle_asset_protocol(
    _app: AppHandle,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    if request.method() == Method::OPTIONS {
        responder.respond(build_http_response(
            StatusCode::NO_CONTENT,
            "text/plain",
            Vec::new(),
            false,
        ));
        return;
    }

    if request.method() != Method::GET {
        responder.respond(build_http_response(
            StatusCode::METHOD_NOT_ALLOWED,
            "text/plain; charset=utf-8",
            b"Method Not Allowed".to_vec(),
            false,
        ));
        return;
    }

    let Some(char_id) = parse_arkcat_asset_route(request.uri().path()) else {
        responder.respond(build_http_response(
            StatusCode::NOT_FOUND,
            "text/plain; charset=utf-8",
            b"Not Found".to_vec(),
            false,
        ));
        return;
    };

    tauri::async_runtime::spawn(async move {
        ensure_legacy_cache_migrated();
        match MetadataAssetFetcher::global()
            .get_or_fetch_char_icon(&char_id)
            .await
        {
            Ok(bytes) => {
                responder.respond(build_http_response(
                    StatusCode::OK,
                    "image/png",
                    bytes,
                    true,
                ));
            }
            Err(err) => {
                log::warn!("[metadata] 拉取干员头像失败 ({}): {}", char_id, err);
                responder.respond(build_http_response(
                    StatusCode::NOT_FOUND,
                    "text/plain; charset=utf-8",
                    b"Avatar Not Found".to_vec(),
                    false,
                ));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_parse_chars_list_excludes_profession_and_sorts() {
        let raw = json!({
            "char_4087_ines": {
                "name": "伊内丝",
                "rarity": "TIER_6",
                "profession": "PIONEER"
            },
            "char_1035_wisdel": {
                "name": "维什戴尔",
                "rarity": 5,
                "profession": "SNIPER"
            },
            "token_10000_silent_healrb": {
                "name": "无人机",
                "rarity": "TIER_1",
                "profession": "TOKEN"
            }
        });

        let list = parse_chars_list(&raw);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "char_1035_wisdel");
        assert_eq!(list[0].name, "维什戴尔");
        assert_eq!(list[0].rarity, 6);
        assert_eq!(list[1].id, "char_4087_ines");
        assert_eq!(list[1].rarity, 6);

        let serialized = serde_json::to_value(&list[0]).unwrap();
        assert!(serialized.get("profession").is_none());
    }

    #[test]
    fn test_parse_pools_list_multi_up_limited_linkage_and_no_up() {
        let gacha_table = json!({
            "gachaPoolClient": [
                {
                    "gachaPoolId": "DOUBLE_59_0_2",
                    "gachaPoolName": "适合多种场合的强力干员",
                    "gachaRuleType": "DOUBLE",
                    "openTime": 1741809600,
                    "endTime": 1743019199,
                    "limitParam": null,
                    "linkageParam": null
                },
                {
                    "gachaPoolId": "LIMITED_61_0_1",
                    "gachaPoolName": "布道自由",
                    "gachaRuleType": "LIMITED",
                    "openTime": 1746086400,
                    "endTime": 1747252799,
                    "limitParam": {
                        "freeCount": 300,
                        "limitedCharId": "char_1041_angel2"
                    },
                    "linkageParam": null
                },
                {
                    "gachaPoolId": "LINKAGE_74_0_1",
                    "gachaPoolName": "幽境狩人",
                    "gachaRuleType": "LINKAGE",
                    "openTime": 1775808000,
                    "endTime": 1776974399,
                    "limitParam": null,
                    "linkageParam": {
                        "loopTarget6Count": 120,
                        "guaranteeTarget6Char": "char_1048_orchd2"
                    }
                },
                {
                    "gachaPoolId": "SPECIAL_54_0_5",
                    "gachaPoolName": "定向甄选",
                    "gachaRuleType": "SPECIAL",
                    "openTime": 1727424000,
                    "endTime": 1728590399,
                    "limitParam": null,
                    "linkageParam": null
                }
            ],
            "newbeeGachaPoolClient": [
                { "gachaPoolId": "BOOT_0_1_1" }
            ]
        });

        let prts_table = json!({
            "gachaPoolClient": [
                {
                    "gachaPoolId": "DOUBLE_59_0_2",
                    "gachaPoolDetail": {
                        "detailInfo": {
                            "upCharInfo": {
                                "perCharList": [
                                    { "rarityRank": 5, "charIdList": ["char_322_lmlee", "char_1033_swire2"] },
                                    { "rarityRank": 4, "charIdList": ["char_4045_heidi", "char_4014_lunacu", "char_4078_bdhkgt"] }
                                ]
                            },
                            "limitedChar": null,
                            "weightUpCharInfoList": null
                        }
                    }
                },
                {
                    "gachaPoolId": "LIMITED_61_0_1",
                    "gachaPoolDetail": {
                        "detailInfo": {
                            "upCharInfo": {
                                "perCharList": [
                                    { "rarityRank": 5, "charIdList": ["char_1041_angel2", "char_4193_lemuen"] },
                                    { "rarityRank": 4, "charIdList": ["char_4194_rmixer"] }
                                ]
                            },
                            "limitedChar": ["char_1041_angel2"],
                            "weightUpCharInfoList": [
                                { "rarityRank": 5, "charId": "char_249_mlyss", "weight": 500 },
                                { "rarityRank": 5, "charId": "char_245_cello", "weight": 500 },
                                { "rarityRank": 5, "charId": "char_1035_wisdel", "weight": 500 }
                            ]
                        }
                    }
                },
                {
                    "gachaPoolId": "LINKAGE_74_0_1",
                    "gachaPoolDetail": {
                        "detailInfo": {
                            "upCharInfo": {
                                "perCharList": [
                                    { "rarityRank": 5, "charIdList": ["char_1048_orchd2"] },
                                    { "rarityRank": 4, "charIdList": ["char_4211_snhunt"] }
                                ]
                            }
                        }
                    }
                },
                {
                    "gachaPoolId": "SPECIAL_54_0_5",
                    "gachaPoolDetail": {
                        "detailInfo": {
                            "availCharInfo": {
                                "perAvailList": [
                                    { "rarityRank": 5, "charIdList": ["char_479_sleach", "char_4087_ines", "char_4133_logos"] }
                                ]
                            },
                            "upCharInfo": { "perCharList": [] }
                        }
                    }
                }
            ]
        });

        let pools = parse_pools_list(&gacha_table, Some(&prts_table));
        assert_eq!(pools.len(), 5);

        let by_id: HashMap<&str, &AkPoolMeta> =
            pools.iter().map(|p| (p.pool_id.as_str(), p)).collect();

        let double = by_id["DOUBLE_59_0_2"];
        assert_eq!(double.up6_ids, vec!["char_322_lmlee", "char_1033_swire2"]);
        assert_eq!(
            double.up5_ids,
            vec!["char_4045_heidi", "char_4014_lunacu", "char_4078_bdhkgt"]
        );
        let double_json = serde_json::to_value(double).unwrap();
        assert!(double_json.get("limitedCharId").is_none());
        assert!(double_json.get("weightUp6Ids").is_none());

        let limited = by_id["LIMITED_61_0_1"];
        assert_eq!(limited.up6_ids, vec!["char_1041_angel2", "char_4193_lemuen"]);
        assert_eq!(limited.up5_ids, vec!["char_4194_rmixer"]);
        assert_eq!(limited.limited_char_id.as_deref(), Some("char_1041_angel2"));
        assert_eq!(
            limited.weight_up6_ids,
            vec!["char_249_mlyss", "char_245_cello", "char_1035_wisdel"]
        );
        assert_eq!(limited.limit_free_count, Some(300));

        let linkage = by_id["LINKAGE_74_0_1"];
        assert_eq!(linkage.up6_ids, vec!["char_1048_orchd2"]);
        assert_eq!(linkage.linkage_guarantee_count, Some(120));
        assert_eq!(linkage.linkage_guarantee_loop, Some(true));

        let special = by_id["SPECIAL_54_0_5"];
        assert!(special.up6_ids.is_empty());
        assert!(special.up5_ids.is_empty());

        let boot = by_id["BOOT_0_1_1"];
        assert_eq!(boot.pool_name, "新手寻访");
        assert_eq!(boot.rule_type, "BOOT");
    }

    #[test]
    fn test_validator_matching() {
        let local_etag = SourceValidator {
            etag: Some("\"abc\"".to_string()),
            last_modified: None,
            content_length: Some(100),
        };
        let same_etag = SourceValidator {
            etag: Some("\"abc\"".to_string()),
            last_modified: None,
            content_length: Some(100),
        };
        let diff_etag = SourceValidator {
            etag: Some("\"def\"".to_string()),
            last_modified: None,
            content_length: Some(100),
        };

        assert!(validator_matches(Some(&local_etag), &same_etag));
        assert!(!validator_matches(Some(&local_etag), &diff_etag));
        assert!(!validator_matches(None, &same_etag));

        let local_lm = SourceValidator {
            etag: None,
            last_modified: Some("Mon, 07 Dec 2026 08:21:05 GMT".to_string()),
            content_length: Some(200),
        };
        let same_lm = local_lm.clone();
        let diff_len_lm = SourceValidator {
            content_length: Some(201),
            ..local_lm.clone()
        };
        assert!(validator_matches(Some(&local_lm), &same_lm));
        assert!(!validator_matches(Some(&local_lm), &diff_len_lm));
    }

    #[test]
    fn test_arkcat_asset_route_parsing() {
        assert_eq!(
            parse_arkcat_asset_route("/arknights/images/character/icon/char_1035_wisdel"),
            Some("char_1035_wisdel".to_string())
        );
        assert_eq!(
            parse_arkcat_asset_route("/arknights/images/character/icon/char_1035_wisdel.png"),
            Some("char_1035_wisdel".to_string())
        );
        assert_eq!(parse_arkcat_asset_route("/character/char_1035_wisdel"), None);
        assert_eq!(
            parse_arkcat_asset_route("/arknights/images/character/icon/../evil.png"),
            None
        );
        assert_eq!(
            parse_arkcat_asset_route("/arknights/images/character/portrait/char_1035_wisdel"),
            None
        );
        assert_eq!(
            parse_arkcat_asset_route("/arknights/images/character/icon/invalid_id"),
            None
        );
    }

    #[test]
    fn test_migrate_legacy_cache_moves_avatars_and_cleans_dir() {
        let base = std::env::temp_dir().join(format!(
            "arkcat_meta_migration_test_{}_{}",
            std::process::id(),
            TMP_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let legacy_avatars = base.join("cache").join("arknights").join("avatars");
        fs::create_dir_all(&legacy_avatars).unwrap();
        fs::write(
            base.join("cache").join("arknights").join("gacha_table.json"),
            b"{}",
        )
        .unwrap();
        fs::write(legacy_avatars.join("char_1035_wisdel.png"), b"\x89PNG\r\n\x1a\n123").unwrap();
        fs::write(legacy_avatars.join("bad_file.txt"), b"ignore").unwrap();

        let migrated = migrate_legacy_cache_in(&base).unwrap();
        assert_eq!(migrated, 1);

        let moved_icon = base
            .join("metadata")
            .join("assets")
            .join("arknights")
            .join("images")
            .join("character")
            .join("icon")
            .join("char_1035_wisdel.png");
        assert!(moved_icon.exists());
        assert!(!base.join("cache").join("arknights").exists());
        assert!(!base.join("cache").exists());

        let _ = fs::remove_dir_all(&base);
    }
}
