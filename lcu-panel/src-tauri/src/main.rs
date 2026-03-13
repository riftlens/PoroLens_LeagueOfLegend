#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod lcu;
mod model;
mod rules;

use std::fs;
use std::path::{Path, PathBuf};
use std::collections::BTreeMap;
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
#[cfg(target_os = "windows")]
use std::process::Command;

use lcu::{client::LcuClient, lockfile as lcu_lockfile};
use model::{SummonerSnapshot, Tag};
use serde::{Deserialize, Serialize};

use base64::{engine::general_purpose::STANDARD, Engine as _};

// Default game root path; users can change it in settings.
const DEFAULT_GAME_ROOT: &str = "C:\\WeGameApps\\\u{82F1}\u{96C4}\u{8054}\u{76DF}";

/// Resolve the app config file path under the OS config directory.
/// No HTTP API call is used here.
fn app_config_path() -> Option<PathBuf> {
  dirs::config_dir().map(|base: PathBuf| base.join("PoroLens").join("config.json"))
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct AppConfig {
  // User can override the default game root path.
  game_root: Option<String>,
}

/// Load and deserialize local app config from disk.
/// No HTTP API call is used here.
fn load_app_config() -> Option<AppConfig> {
  let path = app_config_path()?;
  let data = fs::read_to_string(path).ok()?;
  serde_json::from_str(&data).ok()
}

/// Persist app config to disk, creating parent directories if needed.
/// No HTTP API call is used here.
fn save_app_config(cfg: &AppConfig) -> anyhow::Result<()> {
  if let Some(path) = app_config_path() {
    if let Some(parent) = path.parent() {
      fs::create_dir_all(parent)?;
    }
    let data = serde_json::to_string_pretty(cfg)?;
    fs::write(path, data)?;
  }
  Ok(())
}

/// Return the effective game root path (user config first, default fallback).
/// No HTTP API call is used here.
fn game_root_path() -> PathBuf {
  if let Some(cfg) = load_app_config() {
    if let Some(p) = cfg.game_root {
      if !p.is_empty() {
        return PathBuf::from(p);
      }
    }
  }
  PathBuf::from(DEFAULT_GAME_ROOT)
}

/// Build Riot Client lockfile path: <game_root>/Riot Client Data/User Data/Config/lockfile.
/// No HTTP API call is used here.
fn riot_lockfile_path() -> PathBuf {
  let root = game_root_path();
  root.join(r"Riot Client Data\User Data\Config\lockfile")
}

#[derive(Serialize)]
struct Status {
  lcu_connected: bool,
  phase: Option<String>,
  detail: String,
}

#[derive(Debug, Clone)]
struct RiotLockfile {
  port: u16,
  password: String,
}

#[derive(Debug, Clone)]
struct LcuDiscoveryResult {
  source_detail: String,
  lock: lcu_lockfile::Lockfile,
}

/// Read and parse Riot lockfile in format: Riot Client:PID:PORT:PASSWORD:PROTOCOL.
/// No HTTP API call is used here.
fn read_riot_lockfile(path: &Path) -> anyhow::Result<RiotLockfile> {
  // Expected format: Riot Client:PID:PORT:PASSWORD:PROTOCOL
  let raw = std::fs::read_to_string(path)?;
  let raw = raw.trim();

  if raw.is_empty() {
    anyhow::bail!("riot lockfile is empty");
  }

  let parts: Vec<&str> = raw.split(':').collect();
  if parts.len() < 5 {
    anyhow::bail!("invalid riot lockfile format");
  }
  if parts[0] != "Riot Client" {
    anyhow::bail!("not a Riot Client lockfile (got: {})", parts[0]);
  }

  let port: u16 = parts[2].parse()?;
  let password = parts[3].to_string();

  Ok(RiotLockfile { port, password })
}

#[derive(Clone)]
struct RiotClient {
  http: reqwest::Client,
  base: String,
  auth_header: String,
}

impl RiotClient {
  /// Construct local RiotClient HTTP client (self-signed certs allowed).
  /// Target base URL: https://127.0.0.1:{riot_port}.
  fn new(lock: &RiotLockfile) -> anyhow::Result<Self> {
    // Riot local API uses a self-signed certificate.
    let http = reqwest::Client::builder()
      .danger_accept_invalid_certs(true)
      .build()?;

    let base = format!("https://127.0.0.1:{}", lock.port);
    let auth = STANDARD.encode(format!("riot:{}", lock.password));
    let auth_header = format!("Basic {}", auth);

    Ok(Self { http, base, auth_header })
  }

  /// Send an authenticated GET request to Riot local API and parse JSON.
  /// API path is provided by caller (for example: /riot-login/v1/status).
  async fn get_json(&self, path: &str) -> anyhow::Result<serde_json::Value> {
    let url = format!("{}{}", self.base, path);
    let resp = self
      .http
      .get(url)
      .header("Authorization", &self.auth_header)
      .send()
      .await?;

    let status = resp.status();
    if !status.is_success() {
      let body = resp.text().await.unwrap_or_default();
      anyhow::bail!("Riot Client HTTP {} {} (body: {})", status.as_u16(), status, body);
    }

    Ok(resp.json::<serde_json::Value>().await?)
  }
}

/// Probe Riot local API availability; success on first responsive endpoint.
/// Probes: /entitlements/v1/token, /entitlements/v2/token, /client-config/v2/entitlements-token, /riot-login/v1/status.
async fn riot_connected(riot: &RiotClient) -> anyhow::Result<String> {
  // If any probe succeeds, Riot Client is considered available.
  let probes = [
    "/entitlements/v1/token",
    "/entitlements/v2/token",
    "/client-config/v2/entitlements-token",
    "/riot-login/v1/status",
  ];

  for p in probes {
    match riot.get_json(p).await {
      Ok(_) => return Ok(format!("ok via {}", p)),
      Err(_) => continue,
    }
  }

  anyhow::bail!("all probe endpoints failed (entitlements/login/status)")
}

/// Extract a CLI argument value from a process command line by prefix match.
/// No HTTP API call is used here.
fn parse_cmd_arg_value(cmdline: &str, key_prefix: &str) -> Option<String> {
  cmdline.split_whitespace().find_map(|token| {
    let token = token
      .trim()
      .trim_matches('"')
      .trim_matches(char::from(39));
    token
      .strip_prefix(key_prefix)
      .map(|v| v.trim_matches('"').trim_matches(char::from(39)).to_string())
  })
}

/// Parse --app-port and --remoting-auth-token from LeagueClientUx command line.
/// No HTTP API call is used here.
fn parse_lcu_from_cmdline(cmdline: &str) -> anyhow::Result<lcu_lockfile::Lockfile> {
  let port_raw = parse_cmd_arg_value(cmdline, "--app-port=")
    .ok_or_else(|| anyhow::anyhow!("missing --app-port in LeagueClientUx command line"))?;
  let token = parse_cmd_arg_value(cmdline, "--remoting-auth-token=").ok_or_else(|| {
    anyhow::anyhow!("missing --remoting-auth-token in LeagueClientUx command line")
  })?;

  let port: u16 = port_raw.parse()?;
  Ok(lcu_lockfile::Lockfile {
    port,
    password: token,
  })
}

/// Trim and truncate long diagnostic text to keep UI errors readable.
/// No HTTP API call is used here.
fn compact_detail_text(text: &str, max_chars: usize) -> String {
  let trimmed = text.trim();
  if trimmed.chars().count() <= max_chars {
    return trimmed.to_string();
  }

  let shortened: String = trimmed.chars().take(max_chars).collect();
  format!("{}...", shortened)
}

#[cfg(target_os = "windows")]
/// Discover LCU credentials from LeagueClientUx.exe process command line.
/// No HTTP API call is used here (process inspection only).
fn discover_lcu_from_process_cmdline() -> anyhow::Result<LcuDiscoveryResult> {
  // Same approach as league-connect: read app-port/token from LeagueClientUx.exe cmdline.
  // 0x08000000 = CREATE_NO_WINDOW to prevent PowerShell popups in polling loops.
  const CREATE_NO_WINDOW: u32 = 0x08000000;
  let mut cmd = Command::new("powershell");
  cmd.creation_flags(CREATE_NO_WINDOW);
  let output = cmd
    .args([
      "-NoProfile",
      "-NonInteractive",
      "-Command",
      "Get-CimInstance Win32_Process -Filter \"name = 'LeagueClientUx.exe'\" | ForEach-Object { 'PID=' + $_.ProcessId + ';CMD=' + $_.CommandLine }",
    ])
    .output()?;

  let stdout = String::from_utf8_lossy(&output.stdout).to_string();
  let stderr = String::from_utf8_lossy(&output.stderr).to_string();

  if !output.status.success() {
    anyhow::bail!(
      "query LeagueClientUx.exe command line failed; status={:?}; stderr={}; stdout={}",
      output.status.code(),
      compact_detail_text(&stderr, 300),
      compact_detail_text(&stdout, 300)
    );
  }

  let mut rows: Vec<(u32, String)> = Vec::new();
  for raw_line in stdout.lines() {
    let line = raw_line.trim();
    if line.is_empty() {
      continue;
    }

    if let Some(rest) = line.strip_prefix("PID=") {
      if let Some((pid_str, cmdline)) = rest.split_once(";CMD=") {
        if let Ok(pid) = pid_str.trim().parse::<u32>() {
          rows.push((pid, cmdline.trim().to_string()));
          continue;
        }
      }
    }
  }

  if rows.is_empty() {
    anyhow::bail!(
      "LeagueClientUx.exe process not found (or query returned empty). stdout={}",
      compact_detail_text(&stdout, 300)
    );
  }

  let pid_list = rows
    .iter()
    .map(|(pid, _)| pid.to_string())
    .collect::<Vec<_>>()
    .join(",");

  let mut last_parse_err: Option<String> = None;
  let mut any_cmdline = false;

  for (pid, cmdline) in rows {
    if cmdline.is_empty() {
      continue;
    }
    any_cmdline = true;

    match parse_lcu_from_cmdline(&cmdline) {
      Ok(lock) => {
        return Ok(LcuDiscoveryResult {
          source_detail: format!("process cmdline: LeagueClientUx.exe pid={} port={}", pid, lock.port),
          lock,
        });
      }
      Err(e) => {
        last_parse_err = Some(format!(
          "pid {} parse failed: {}; cmdline_sample={}",
          pid,
          e,
          compact_detail_text(&cmdline, 220)
        ));
      }
    }
  }

  if !any_cmdline {
    anyhow::bail!(
      "LeagueClientUx.exe process found but CommandLine is empty/unreadable (pids: {}). This usually indicates privilege mismatch.",
      pid_list
    );
  }

  if let Some(err) = last_parse_err {
    anyhow::bail!(
      "LeagueClientUx.exe process found but required args missing (pids: {}): {}",
      pid_list,
      err
    );
  }

  anyhow::bail!("LeagueClientUx.exe process found but no usable command line (pids: {})", pid_list)
}

#[cfg(not(target_os = "windows"))]
/// Discover LCU credentials from LeagueClientUx.exe process command line.
/// No HTTP API call is used here (process inspection only).
fn discover_lcu_from_process_cmdline() -> anyhow::Result<LcuDiscoveryResult> {
  anyhow::bail!("process cmdline discovery is only supported on Windows");
}


/// Poll until usable LCU credentials are discovered from process cmdline.
/// No HTTP API call is used here (credential discovery step only).
async fn wait_for_lcu_credentials(
  _riot: &RiotClient,
  timeout_ms: u64,
  interval_ms: u64,
) -> anyhow::Result<LcuDiscoveryResult> {
  let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
  loop {
    // Only use LeagueClientUx cmdline to read app-port/remoting-auth-token.
    match discover_lcu_from_process_cmdline() {
      Ok(v) => return Ok(v),
      Err(e) => {
        if std::time::Instant::now() >= deadline {
          anyhow::bail!("timeout waiting for LCU credentials via process cmdline: {e}");
        }
      }
    }

    tokio::time::sleep(std::time::Duration::from_millis(interval_ms)).await;
  }
}

/// Run lightweight LCU probe set for hall-level diagnostics.
/// Current probe API: /lol-gameflow/v1/gameflow-phase.
async fn run_lcu_self_check(lcu: &LcuClient, base_detail: String) -> LcuSelfCheck {
  let mut probes = Vec::new();

  let single_paths = ["/lol-gameflow/v1/gameflow-phase"];

  for path in single_paths {
    let mut result = LcuProbeResult {
      path: path.to_string(),
      status: None,
      ok: false,
      error: None,
    };

    match lcu.get_json(path).await {
      Ok(v) => {
        result.status = Some(200);
        result.ok = !v.is_null();
      }
      Err(e) => {
        result.error = Some(e.to_string());
      }
    }
    probes.push(result);
  }

  LcuSelfCheck { base_detail, probes }
}

// Try candidate paths in order and return first success with source path.
/// Try candidate LCU API paths in order and return the first successful path + JSON.
/// API paths are supplied by caller.
async fn lcu_try_paths_with_source(
  lcu: &LcuClient,
  paths: &[String],
) -> anyhow::Result<(String, serde_json::Value)> {
  let mut last_err: Option<anyhow::Error> = None;
  for p in paths {
    match lcu.get_json(p).await {
      Ok(v) => return Ok((p.clone(), v)),
      Err(e) => {
        last_err = Some(e);
        continue;
      }
    }
  }
  Err(last_err.unwrap_or_else(|| anyhow::anyhow!("all candidate paths failed")))
}

/// Fetch summoner profile by summonerId with path fallback.
/// APIs: /lol-summoner/v1/summoners/{summonerId}, /lol-summoner/v2/summoners/{summonerId}.
async fn lcu_fetch_summoner_by_id_with_source(
  lcu: &LcuClient,
  summoner_id: i64,
) -> anyhow::Result<(String, serde_json::Value)> {
  let paths = vec![
    format!("/lol-summoner/v1/summoners/{summoner_id}"),
    format!("/lol-summoner/v2/summoners/{summoner_id}"),
  ];
  lcu_try_paths_with_source(lcu, &paths).await
}

/// Fetch current local summoner profile with path fallback.
/// APIs: /lol-summoner/v1/current-summoner, /lol-summoner/v2/current-summoner, /lol-summoner/v1/me, /lol-summoner/v2/me.
async fn lcu_fetch_current_summoner_with_source(
  lcu: &LcuClient,
) -> anyhow::Result<(String, serde_json::Value)> {
  let paths = vec![
    "/lol-summoner/v1/current-summoner".to_string(),
    "/lol-summoner/v2/current-summoner".to_string(),
    "/lol-summoner/v1/me".to_string(),
    "/lol-summoner/v2/me".to_string(),
  ];
  lcu_try_paths_with_source(lcu, &paths).await
}

/// Fetch recent matches by puuid and compute aggregated games/winrate/kda.
/// Primary APIs: /lol-match-history/v1/products/lol/{puuid}/matches?... with fallback player-path variants.
async fn lcu_fetch_recent_stats_for_puuid(
  lcu: &LcuClient,
  puuid: &str,
) -> anyhow::Result<(u32, f32, f32, String)> {
  // Prefer /products/lol/{puuid}/matches first, then fallback paths.
  let paths = vec![
    format!("/lol-match-history/v1/products/lol/{puuid}/matches?begIndex=0&endIndex=20"),
    format!("/lol-match-history/v1/products/lol/{puuid}/matches?begin=0&count=20"),
    format!("/lol-match-history/v1/products/lol/{puuid}/matches"),
    format!("/lol-match-history/v1/products/lol/player/{puuid}/matches?begIndex=0&endIndex=20"),
    format!("/lol-match-history/v1/products/lol/player/{puuid}/matches"),
  ];

  let (source_path, root) = lcu_try_paths_with_source(lcu, &paths).await?;
  // Support multiple schemas: { games: { games: [...] } } or { games: [...] }.
  let games_array_opt = if let Some(games_obj) = root.get("games") {
    if let Some(arr) = games_obj.get("games").and_then(|x| x.as_array()) {
      Some(arr)
    } else {
      games_obj.as_array()
    }
  } else {
    root.as_array()
  };

  let games = if let Some(arr) = games_array_opt {
    arr
  } else {
    anyhow::bail!("unexpected match-history schema: no games array found");
  };

  let mut total_games: u32 = 0;
  let mut wins: u32 = 0;
  let mut kills: i64 = 0;
  let mut deaths: i64 = 0;
  let mut assists: i64 = 0;

  for game in games.iter().take(20) {
    // Support multiple participant/stat structures:
    // 1) participants contain puuid
    // 2) participants has only one target player (no puuid)
    // 3) game has top-level stats
    let mut stats_opt: Option<serde_json::Value> = None;

    if let Some(participants) = game.get("participants").and_then(|x| x.as_array()) {
      let me_opt = participants
        .iter()
        .find(|p| {
          p.get("puuid")
            .and_then(|x| x.as_str())
            .map(|v| v == puuid)
            .unwrap_or(false)
        })
        .or_else(|| {
          participants.iter().find(|p| {
            p.get("isLocalPlayer")
              .and_then(|x| x.as_bool())
              .unwrap_or(false)
          })
        })
        .or_else(|| if participants.len() == 1 { participants.first() } else { None });

      if let Some(me) = me_opt {
        if let Some(stats) = me.get("stats") {
          stats_opt = Some(stats.clone());
        } else {
          stats_opt = Some(me.clone());
        }
      }
    }

    if stats_opt.is_none() {
      if let Some(stats) = game.get("stats") {
        stats_opt = Some(stats.clone());
      }
    }

    let stats = match stats_opt {
      Some(v) => v,
      None => continue,
    };

    let k = stats.get("kills").and_then(|x| x.as_i64()).unwrap_or(0);
    let d = stats.get("deaths").and_then(|x| x.as_i64()).unwrap_or(0);
    let a = stats.get("assists").and_then(|x| x.as_i64()).unwrap_or(0);
    let win = stats.get("win").and_then(|x| x.as_bool()).unwrap_or(false);

    total_games += 1;
    if win {
      wins += 1;
    }
    kills += k;
    deaths += d;
    assists += a;
  }

  if total_games == 0 {
    anyhow::bail!("no games parsed for puuid");
  }

  let winrate = wins as f32 / total_games as f32;
  let kda = (kills + assists) as f32 / (deaths.max(1) as f32);

  Ok((total_games, winrate, kda, source_path))
}

/// Build one player snapshot: summoner resolve -> puuid -> recent stats -> tags + diagnostics.
/// APIs used internally: /lol-summoner/... and /lol-match-history/....
async fn build_champ_select_player_snapshot(
  lcu: &LcuClient,
  side: &str,
  summoner_id: i64,
) -> ChampSelectPlayerSnapshot {
  let mut name = format!("summoner_{}", summoner_id);
  let mut puuid: Option<String> = None;
  let mut summoner_api: Option<String> = None;
  let mut recent_winrate: Option<f32> = None;
  let mut recent_kda: Option<f32> = None;
  let mut recent_games: Option<u32> = None;
  let mut history_api: Option<String> = None;
  let mut fetch_detail_parts: Vec<String> = Vec::new();
  let mut tags: Vec<Tag> = Vec::new();

  match lcu_fetch_summoner_by_id_with_source(lcu, summoner_id).await {
    Ok((api_path, summoner)) => {
      summoner_api = Some(api_path.clone());
      fetch_detail_parts.push(format!("summoner source api: {}", api_path));

      if let Some(n) = summoner.get("displayName").and_then(|x| x.as_str()) {
        name = n.to_string();
      }
      if let Some(p) = summoner.get("puuid").and_then(|x| x.as_str()) {
        puuid = Some(p.to_string());
      } else {
        fetch_detail_parts.push("error: summoner payload has no puuid".to_string());
        fetch_detail_parts.push(
          "inference: player data is not fully ready in this phase, or visibility is restricted; match history cannot be queried yet".to_string(),
        );
      }
    }
    Err(e) => {
      let msg = compact_detail_text(&e.to_string(), 180);
      fetch_detail_parts.push(format!("error: summoner fetch failed: {}", msg));
      fetch_detail_parts.push(
        "inference: summonerId -> puuid step failed (phase switch, endpoint mismatch, or temporary client data unavailability)"
          .to_string(),
      );
    }
  }

  if let Some(ref p) = puuid {
    match lcu_fetch_recent_stats_for_puuid(lcu, p).await {
      Ok((games, wr, kda, api_path)) => {
        recent_games = Some(games);
        recent_winrate = Some(wr);
        recent_kda = Some(kda);
        history_api = Some(api_path.clone());

        fetch_detail_parts.push(format!("history source api: {}", api_path));
        fetch_detail_parts.push(format!(
          "result: recent {} games, winrate {}%, kda {:.2}",
          games,
          (wr * 100.0).round() as i32,
          kda
        ));

        let snap = SummonerSnapshot {
          name: name.clone(),
          puuid: Some(p.clone()),
          recent20_winrate: Some(wr),
          tags: Vec::new(),
        };
        tags = crate::rules::build_tags(&snap);

        if games < 20 {
          fetch_detail_parts.push(format!("note: sample less than 20 ({} games)", games));
          fetch_detail_parts.push("inference: history is available but sample size is small".to_string());
        } else {
          fetch_detail_parts.push("inference: history pipeline works for this player".to_string());
        }
      }
      Err(e) => {
        let msg = e.to_string();
        let compact = compact_detail_text(&msg, 180);
        fetch_detail_parts.push(format!("error: history fetch failed: {}", compact));

        if msg.contains("no games parsed for puuid") {
          fetch_detail_parts.push(
            "inference: no parseable history for this player, or returned schema differs".to_string(),
          );
        } else if msg.contains("404") {
          fetch_detail_parts.push(
            "inference: this path is unavailable in current phase/region, or access is restricted for this player"
              .to_string(),
          );
        } else if msg.contains("401") || msg.contains("403") {
          fetch_detail_parts.push(
            "inference: endpoint auth passed but this resource is permission-restricted".to_string(),
          );
        } else if msg.contains("timeout") || msg.contains("connect") {
          fetch_detail_parts.push(
            "inference: timing/network instability during phase transitions; retry in the same phase"
              .to_string(),
          );
        } else {
          fetch_detail_parts.push(
            "inference: unexpected history response; keep summonerId/puuid and compare raw response"
              .to_string(),
          );
        }
      }
    }
  }

  let fetch_detail = if fetch_detail_parts.is_empty() {
    None
  } else {
    Some(fetch_detail_parts.join(" | "))
  };

  ChampSelectPlayerSnapshot {
    side: side.to_string(),
    name,
    summoner_id: Some(summoner_id),
    puuid,
    summoner_api,
    recent_winrate,
    recent_kda,
    recent_games,
    history_api,
    fetch_detail,
    tags,
  }
}

/// Build ally team snapshots during ChampSelect (typically 5 players).
/// API: /lol-champ-select/v1/session (myTeam). Champion picks are available from this payload (e.g., championId).
async fn build_ban_phase_players(lcu: &LcuClient) -> anyhow::Result<ChampPlayersResult> {
  // Champ-select stage: read ally team (usually 5 players).
  let sess = lcu.get_json("/lol-champ-select/v1/session").await?;
  let mut players: Vec<ChampSelectPlayerSnapshot> = Vec::new();

  if let Some(my_team) = sess.get("myTeam").and_then(|x| x.as_array()) {
    for p in my_team {
      if let Some(id) = p.get("summonerId").and_then(|x| x.as_i64()) {
        let snap = build_champ_select_player_snapshot(lcu, "ally", id).await;
        players.push(snap);
      }
    }
  }

  if players.is_empty() {
    anyhow::bail!("champ-select session has no myTeam players");
  }

  Ok(ChampPlayersResult {
    stage: "ban_select".to_string(),
    players,
  })
}

/// Build both-team snapshots during Loading (typically 10 players).
/// API: /lol-gameflow/v1/session (gameData.teamOne/teamTwo).
async fn build_loading_phase_players(lcu: &LcuClient) -> anyhow::Result<ChampPlayersResult> {
  // Loading stage: read both teams (usually 10 players).
  let sess = lcu.get_json("/lol-gameflow/v1/session").await?;
  let game_data = sess
    .get("gameData")
    .ok_or_else(|| anyhow::anyhow!("no gameData in /lol-gameflow/v1/session"))?;

  let team_one = game_data
    .get("teamOne")
    .and_then(|x| x.as_array())
    .ok_or_else(|| anyhow::anyhow!("no teamOne in gameData"))?;
  let team_two = game_data
    .get("teamTwo")
    .and_then(|x| x.as_array())
    .ok_or_else(|| anyhow::anyhow!("no teamTwo in gameData"))?;

  let mut players: Vec<ChampSelectPlayerSnapshot> = Vec::new();

  for p in team_one {
    if let Some(id) = p.get("summonerId").and_then(|x| x.as_i64()) {
      let snap = build_champ_select_player_snapshot(lcu, "ally", id).await;
      players.push(snap);
    }
  }

  for p in team_two {
    if let Some(id) = p.get("summonerId").and_then(|x| x.as_i64()) {
      let snap = build_champ_select_player_snapshot(lcu, "enemy", id).await;
      players.push(snap);
    }
  }

  if players.is_empty() {
    anyhow::bail!("no players found in /lol-gameflow/v1/session teamOne/teamTwo");
  }

  Ok(ChampPlayersResult {
    stage: "loading".to_string(),
    players,
  })
}

#[derive(Debug, Clone, Serialize)]
struct LcuProbeResult {
  path: String,
  status: Option<u16>,
  ok: bool,
  error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct LcuSelfCheck {
  base_detail: String,
  probes: Vec<LcuProbeResult>,
}

#[derive(Debug, Clone, Serialize)]
struct CurrentPlayerSelfCheck {
  ok: bool,
  base_detail: String,
  detail: String,
  summoner_api: Option<String>,
  summoner_name: Option<String>,
  summoner_id: Option<i64>,
  puuid: Option<String>,
  recent_games: Option<u32>,
  recent_winrate: Option<f32>,
  recent_kda: Option<f32>,
  history_api: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct ChampSelectPlayerSnapshot {
  side: String,
  name: String,
  summoner_id: Option<i64>,
  puuid: Option<String>,
  summoner_api: Option<String>,
  recent_winrate: Option<f32>,
  recent_kda: Option<f32>,
  recent_games: Option<u32>,
  history_api: Option<String>,
  fetch_detail: Option<String>,
  tags: Vec<Tag>,
}

#[derive(Debug, Clone, Serialize)]
struct ChampPlayersResult {
  stage: String,
  players: Vec<ChampSelectPlayerSnapshot>,
}

#[derive(Debug, Clone, Serialize)]
struct RuntimeContextV2 {
  connected: bool,
  phase_raw: Option<String>,
  stage: String,
  can_fetch_ally_only: bool,
  can_fetch_ally_enemy: bool,
  detail: String,
}

#[derive(Debug, Clone, Serialize)]
struct PlayerIdentityV2 {
  canonical_id: String,
  summoner_id: Option<i64>,
  puuid: Option<String>,
  display_name: Option<String>,
  game_name: Option<String>,
  tag_line: Option<String>,
  riot_id: Option<String>,
  source_api: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct RecentSummaryV2 {
  games: u32,
  wins: u32,
  winrate: f32,
  kda: f32,
}

#[derive(Debug, Clone, Serialize)]
struct RecentMatchParticipantV2 {
  identity: PlayerIdentityV2,
  champion_id: Option<i64>,
  position: Option<String>,
  kills: i64,
  deaths: i64,
  assists: i64,
  win: Option<bool>,
  items: Vec<i64>,
}

#[derive(Debug, Clone, Serialize)]
struct RecentMatchV2 {
  game_id: Option<i64>,
  queue_id: Option<i64>,
  game_creation: Option<i64>,
  game_duration: Option<i64>,
  champion_id: Option<i64>,
  kills: i64,
  deaths: i64,
  assists: i64,
  win: Option<bool>,
  items: Vec<i64>,
  teammates: Vec<RecentMatchParticipantV2>,
  opponents: Vec<RecentMatchParticipantV2>,
  others: Vec<RecentMatchParticipantV2>,
}

#[derive(Debug, Clone, Serialize)]
struct PlayerRecentMatchesV2 {
  player: PlayerIdentityV2,
  summary: Option<RecentSummaryV2>,
  matches: Vec<RecentMatchV2>,
  source_api: Option<String>,
  warnings: Vec<String>,
  detail: String,
}

#[derive(Debug, Clone, Serialize)]
struct StagePlayerV2 {
  side: String,
  identity: PlayerIdentityV2,
  current_champion_id: Option<i64>,
  current_position: Option<String>,
  summary: Option<RecentSummaryV2>,
  recent_matches: Vec<RecentMatchV2>,
  summoner_api: Option<String>,
  history_api: Option<String>,
  warnings: Vec<String>,
  error: Option<String>,
  tags: Vec<Tag>,
}

#[derive(Debug, Clone, Serialize)]
struct HallDashboardV2 {
  runtime: RuntimeContextV2,
  self_player: Option<PlayerIdentityV2>,
  self_summary: Option<RecentSummaryV2>,
  self_recent_matches: Vec<RecentMatchV2>,
  history_api: Option<String>,
  warnings: Vec<String>,
  error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct ChampSelectDashboardV2 {
  runtime: RuntimeContextV2,
  session_api: String,
  players: Vec<StagePlayerV2>,
  warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
struct LoadingDashboardV2 {
  runtime: RuntimeContextV2,
  session_api: String,
  players: Vec<StagePlayerV2>,
  warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
struct AssetUrlsV2 {
  champion: BTreeMap<String, String>,
  item: BTreeMap<String, String>,
  summoner_icon: BTreeMap<String, String>,
  note: String,
}

#[derive(Debug, Clone, Deserialize)]
struct ResolvePlayerIdentityInputV2 {
  summoner_id: Option<i64>,
  puuid: Option<String>,
  riot_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct PlayerRecentMatchesInputV2 {
  summoner_id: Option<i64>,
  puuid: Option<String>,
  count: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct AssetUrlsInputV2 {
  champion_ids: Option<Vec<i64>>,
  item_ids: Option<Vec<i64>>,
  summoner_icon_ids: Option<Vec<i64>>,
}

#[derive(Debug, Clone)]
struct ParsedParticipantInternal {
  identity: PlayerIdentityV2,
  team_id: Option<i64>,
  team_slot: Option<i64>,
  champion_id: Option<i64>,
  position: Option<String>,
  kills: i64,
  deaths: i64,
  assists: i64,
  win: Option<bool>,
  items: Vec<i64>,
}

/// Build one stable canonical id for debugging and traceability.
/// Priority: summonerId -> puuid -> riotId -> displayName -> unknown.
fn canonical_player_id(
  summoner_id: Option<i64>,
  puuid: Option<&str>,
  riot_id: Option<&str>,
  display_name: Option<&str>,
) -> String {
  if let Some(id) = summoner_id {
    return format!("summoner_id:{id}");
  }
  if let Some(v) = puuid {
    if !v.trim().is_empty() {
      return format!("puuid:{v}");
    }
  }
  if let Some(v) = riot_id {
    if !v.trim().is_empty() {
      return format!("riot_id:{v}");
    }
  }
  if let Some(v) = display_name {
    if !v.trim().is_empty() {
      return format!("display_name:{v}");
    }
  }
  "unknown".to_string()
}

/// Read i64 from the first matched JSON key (number or numeric string).
fn json_i64(value: &serde_json::Value, keys: &[&str]) -> Option<i64> {
  for key in keys {
    if let Some(v) = value.get(*key) {
      if let Some(n) = v.as_i64() {
        return Some(n);
      }
      if let Some(s) = v.as_str() {
        if let Ok(n) = s.parse::<i64>() {
          return Some(n);
        }
      }
    }
  }
  None
}

/// Read bool from the first matched JSON key.
fn json_bool(value: &serde_json::Value, keys: &[&str]) -> Option<bool> {
  for key in keys {
    if let Some(v) = value.get(*key).and_then(|x| x.as_bool()) {
      return Some(v);
    }
  }
  None
}

/// Read string from the first matched JSON key.
fn json_string(value: &serde_json::Value, keys: &[&str]) -> Option<String> {
  for key in keys {
    if let Some(v) = value.get(*key).and_then(|x| x.as_str()) {
      if !v.trim().is_empty() {
        return Some(v.to_string());
      }
    }
  }
  None
}

/// Build Riot ID text when both gameName and tagLine are present.
fn compose_riot_id(game_name: Option<&str>, tag_line: Option<&str>) -> Option<String> {
  match (game_name, tag_line) {
    (Some(g), Some(t)) if !g.trim().is_empty() && !t.trim().is_empty() => {
      Some(format!("{g}#{t}"))
    }
    _ => None,
  }
}

/// Normalize gameflow phase into frontend stage enum.
fn stage_from_phase(phase: &str) -> String {
  match phase {
    "None" => "hall".to_string(),
    "Lobby" | "Matchmaking" | "ReadyCheck" => "party".to_string(),
    "ChampSelect" => "champ_select".to_string(),
    "GameStart" => "loading".to_string(),
    "InProgress" | "Reconnect" => "in_game".to_string(),
    "WaitingForStats" | "PreEndOfGame" | "EndOfGame" => "post_game".to_string(),
    _ => "unknown".to_string(),
  }
}

/// Build a PlayerIdentityV2 from a summoner JSON payload.
/// Typical API sources: /lol-summoner/v1/current-summoner or /lol-summoner/v1/summoners/{summonerId}.
fn player_identity_from_summoner_json(
  summoner: &serde_json::Value,
  source_api: Option<String>,
) -> PlayerIdentityV2 {
  let summoner_id = json_i64(summoner, &["summonerId", "summonerID", "id"]);
  let puuid = json_string(summoner, &["puuid"]);
  let display_name = json_string(summoner, &["displayName", "summonerName", "name"]);
  let game_name = json_string(summoner, &["gameName"]);
  let tag_line = json_string(summoner, &["tagLine"]);
  let riot_id = compose_riot_id(game_name.as_deref(), tag_line.as_deref());
  let canonical_id = canonical_player_id(
    summoner_id,
    puuid.as_deref(),
    riot_id.as_deref(),
    display_name.as_deref(),
  );

  PlayerIdentityV2 {
    canonical_id,
    summoner_id,
    puuid,
    display_name,
    game_name,
    tag_line,
    riot_id,
    source_api,
  }
}

/// Parse champion id from participant or match payload with broad field fallback.
fn extract_champion_id(value: &serde_json::Value) -> Option<i64> {
  json_i64(
    value,
    &[
      "championId",
      "championID",
      "champion",
      "championPickIntent",
      "selectedChampionId",
    ],
  )
}

/// Parse position/role text with fallback field names.
fn extract_position(value: &serde_json::Value) -> Option<String> {
  json_string(
    value,
    &[
      "assignedPosition",
      "position",
      "selectedPosition",
      "teamPosition",
      "role",
      "lane",
    ],
  )
}

/// Extract item ids from participant stats.
fn extract_items(stats: &serde_json::Value) -> Vec<i64> {
  let mut out = Vec::new();

  for key in ["item0", "item1", "item2", "item3", "item4", "item5", "item6", "item7"] {
    if let Some(id) = json_i64(stats, &[key]) {
      if id > 0 {
        out.push(id);
      }
    }
  }

  if out.is_empty() {
    if let Some(items) = stats.get("items").and_then(|v| v.as_array()) {
      for it in items {
        if let Some(id) = it.as_i64() {
          if id > 0 {
            out.push(id);
          }
        }
      }
    }
  }

  out
}

/// Parse one participant node from match-history into a normalized internal shape.
fn parse_participant_internal(raw: &serde_json::Value) -> ParsedParticipantInternal {
  let stats = raw.get("stats").unwrap_or(raw);

  let summoner_id = json_i64(raw, &["summonerId", "summonerID", "summoner_id"])
    .or_else(|| json_i64(stats, &["summonerId", "summonerID", "summoner_id"]));
  let puuid = json_string(raw, &["puuid"]).or_else(|| json_string(stats, &["puuid"]));
  let display_name = json_string(raw, &["displayName", "summonerName", "name"])
    .or_else(|| json_string(stats, &["displayName", "summonerName", "name"]));
  let game_name = json_string(raw, &["gameName"]).or_else(|| json_string(stats, &["gameName"]));
  let tag_line = json_string(raw, &["tagLine"]).or_else(|| json_string(stats, &["tagLine"]));
  let riot_id = compose_riot_id(game_name.as_deref(), tag_line.as_deref());
  let canonical_id = canonical_player_id(
    summoner_id,
    puuid.as_deref(),
    riot_id.as_deref(),
    display_name.as_deref(),
  );

  let identity = PlayerIdentityV2 {
    canonical_id,
    summoner_id,
    puuid,
    display_name,
    game_name,
    tag_line,
    riot_id,
    source_api: None,
  };

  ParsedParticipantInternal {
    identity,
    team_id: json_i64(raw, &["teamId", "team", "teamID"])
      .or_else(|| json_i64(stats, &["teamId", "team", "teamID"])),
    team_slot: json_i64(raw, &["teamParticipantId", "participantId"])
      .or_else(|| json_i64(stats, &["teamParticipantId", "participantId"])),
    champion_id: extract_champion_id(raw).or_else(|| extract_champion_id(stats)),
    position: extract_position(raw).or_else(|| extract_position(stats)),
    kills: json_i64(stats, &["kills"]).unwrap_or(0),
    deaths: json_i64(stats, &["deaths"]).unwrap_or(0),
    assists: json_i64(stats, &["assists"]).unwrap_or(0),
    win: json_bool(stats, &["win"]),
    items: extract_items(stats),
  }
}

/// Convert internal participant shape to public DTO.
fn to_recent_match_participant(value: ParsedParticipantInternal) -> RecentMatchParticipantV2 {
  RecentMatchParticipantV2 {
    identity: value.identity,
    champion_id: value.champion_id,
    position: value.position,
    kills: value.kills,
    deaths: value.deaths,
    assists: value.assists,
    win: value.win,
    items: value.items,
  }
}

/// Shared Riot->LCU bootstrap chain used by v2 commands.
/// Riot APIs: /entitlements/v1/token, /entitlements/v2/token, /client-config/v2/entitlements-token, /riot-login/v1/status.
/// LCU credentials are discovered from LeagueClientUx.exe process command line.
async fn connect_lcu_for_v2() -> anyhow::Result<(LcuClient, String)> {
  let path = riot_lockfile_path();
  if !path.exists() {
    anyhow::bail!("riot lockfile not found: {}", path.display());
  }

  let lock = read_riot_lockfile(&path)?;
  let riot = RiotClient::new(&lock)?;
  let riot_detail = riot_connected(&riot).await?;
  let lcu_discovery = wait_for_lcu_credentials(&riot, 30_000, 500).await?;
  let lcu = LcuClient::new(&lcu_discovery.lock)?;
  let detail = format!("{riot_detail}; lcu auth source: {}", lcu_discovery.source_detail);
  Ok((lcu, detail))
}

/// Fetch current runtime phase and stage for frontend routing.
/// LCU API: /lol-gameflow/v1/gameflow-phase.
async fn runtime_context_v2_inner() -> anyhow::Result<(RuntimeContextV2, LcuClient)> {
  let (lcu, base_detail) = connect_lcu_for_v2().await?;
  let phase_val = lcu.get_json("/lol-gameflow/v1/gameflow-phase").await?;
  let phase_raw = phase_val.as_str().map(|s| s.to_string());
  let phase_for_stage = phase_raw.clone().unwrap_or_default();
  let stage = stage_from_phase(&phase_for_stage);

  let ctx = RuntimeContextV2 {
    connected: true,
    phase_raw,
    can_fetch_ally_only: phase_for_stage == "ChampSelect",
    can_fetch_ally_enemy: phase_for_stage == "GameStart" || phase_for_stage == "InProgress",
    stage,
    detail: format!("{base_detail}; ok via /lol-gameflow/v1/gameflow-phase"),
  };
  Ok((ctx, lcu))
}

/// Fetch and parse recent matches with details (champion/KDA/items + teammates/opponents).
/// Primary API: /lol-match-history/v1/products/lol/{puuid}/matches?begIndex=0&endIndex={count}.
async fn lcu_fetch_recent_matches_for_player(
  lcu: &LcuClient,
  target_identity: &PlayerIdentityV2,
  count: u32,
) -> anyhow::Result<(String, RecentSummaryV2, Vec<RecentMatchV2>, Vec<String>)> {
  let puuid = target_identity
    .puuid
    .as_deref()
    .ok_or_else(|| anyhow::anyhow!("target player has no puuid"))?;
  let clamped_count = count.clamp(1, 50);
  let end = clamped_count;
  let paths = vec![
    format!("/lol-match-history/v1/products/lol/{puuid}/matches?begIndex=0&endIndex={end}"),
    format!("/lol-match-history/v1/products/lol/{puuid}/matches?begin=0&count={end}"),
    format!("/lol-match-history/v1/products/lol/{puuid}/matches"),
    format!("/lol-match-history/v1/products/lol/player/{puuid}/matches?begIndex=0&endIndex={end}"),
    format!("/lol-match-history/v1/products/lol/player/{puuid}/matches"),
  ];

  let (source_api, root) = lcu_try_paths_with_source(lcu, &paths).await?;
  let games_array_opt = if let Some(games_obj) = root.get("games") {
    if let Some(arr) = games_obj.get("games").and_then(|x| x.as_array()) {
      Some(arr)
    } else {
      games_obj.as_array()
    }
  } else {
    root.as_array()
  };

  let games = games_array_opt.ok_or_else(|| anyhow::anyhow!("unexpected match-history schema"))?;
  let mut warnings = Vec::<String>::new();
  let mut result_matches = Vec::<RecentMatchV2>::new();

  let mut total_games: u32 = 0;
  let mut total_wins: u32 = 0;
  let mut total_kills: i64 = 0;
  let mut total_deaths: i64 = 0;
  let mut total_assists: i64 = 0;

  for game in games.iter().take(clamped_count as usize) {
    let participants_opt = game.get("participants").and_then(|x| x.as_array());
    let participants = match participants_opt {
      Some(v) => v,
      None => {
        warnings.push("skip one game: participants array missing".to_string());
        continue;
      }
    };
    if participants.is_empty() {
      warnings.push("skip one game: participants array empty".to_string());
      continue;
    }

    let me_idx = participants
      .iter()
      .position(|p| {
        let p_puuid = json_string(p, &["puuid"]);
        if p_puuid.as_deref() == target_identity.puuid.as_deref() {
          return true;
        }
        let p_sid = json_i64(p, &["summonerId", "summonerID", "summoner_id"]);
        if p_sid.is_some() && p_sid == target_identity.summoner_id {
          return true;
        }
        p.get("isLocalPlayer")
          .and_then(|x| x.as_bool())
          .unwrap_or(false)
      })
      .or_else(|| if participants.len() == 1 { Some(0) } else { None });

    let me_idx = match me_idx {
      Some(v) => v,
      None => {
        warnings.push("skip one game: target participant not found".to_string());
        continue;
      }
    };

    let me = parse_participant_internal(&participants[me_idx]);
    let me_team_id = me.team_id;
    let me_team_bucket = me.team_slot.map(|slot| if slot <= 5 { 1 } else { 2 });

    let mut teammates = Vec::<RecentMatchParticipantV2>::new();
    let mut opponents = Vec::<RecentMatchParticipantV2>::new();
    let mut others = Vec::<RecentMatchParticipantV2>::new();

    for (idx, raw) in participants.iter().enumerate() {
      if idx == me_idx {
        continue;
      }
      let p = parse_participant_internal(raw);
      let p_team_bucket = p.team_slot.map(|slot| if slot <= 5 { 1 } else { 2 });

      let relation = if let (Some(a), Some(b)) = (me_team_id, p.team_id) {
        if a == b { "ally" } else { "enemy" }
      } else if let (Some(a), Some(b)) = (me_team_bucket, p_team_bucket) {
        if a == b { "ally" } else { "enemy" }
      } else {
        "unknown"
      };

      let public_p = to_recent_match_participant(p);
      match relation {
        "ally" => teammates.push(public_p),
        "enemy" => opponents.push(public_p),
        _ => others.push(public_p),
      }
    }

    total_games += 1;
    if me.win.unwrap_or(false) {
      total_wins += 1;
    }
    total_kills += me.kills;
    total_deaths += me.deaths;
    total_assists += me.assists;

    result_matches.push(RecentMatchV2 {
      game_id: json_i64(game, &["gameId", "id"]),
      queue_id: json_i64(game, &["queueId", "queueType"]),
      game_creation: json_i64(game, &["gameCreation", "creation", "startTime"]),
      game_duration: json_i64(game, &["gameDuration", "duration", "timePlayed"]),
      champion_id: me.champion_id.or_else(|| extract_champion_id(game)),
      kills: me.kills,
      deaths: me.deaths,
      assists: me.assists,
      win: me.win,
      items: me.items,
      teammates,
      opponents,
      others,
    });
  }

  if total_games == 0 {
    anyhow::bail!("no parseable games for target player");
  }

  let summary = RecentSummaryV2 {
    games: total_games,
    wins: total_wins,
    winrate: total_wins as f32 / total_games as f32,
    kda: (total_kills + total_assists) as f32 / (total_deaths.max(1) as f32),
  };

  Ok((source_api, summary, result_matches, warnings))
}

/// Build one rich stage player object by summonerId with summary + recent matches.
async fn build_stage_player_v2(
  lcu: &LcuClient,
  side: &str,
  summoner_id: i64,
  current_champion_id: Option<i64>,
  current_position: Option<String>,
) -> StagePlayerV2 {
  let mut identity = PlayerIdentityV2 {
    canonical_id: canonical_player_id(Some(summoner_id), None, None, None),
    summoner_id: Some(summoner_id),
    puuid: None,
    display_name: Some(format!("summoner_{summoner_id}")),
    game_name: None,
    tag_line: None,
    riot_id: None,
    source_api: None,
  };

  let mut summoner_api: Option<String> = None;
  let mut history_api: Option<String> = None;
  let mut summary: Option<RecentSummaryV2> = None;
  let mut recent_matches: Vec<RecentMatchV2> = Vec::new();
  let mut warnings: Vec<String> = Vec::new();
  let mut error: Option<String> = None;
  let mut tags: Vec<Tag> = Vec::new();

  match lcu_fetch_summoner_by_id_with_source(lcu, summoner_id).await {
    Ok((api_path, summoner)) => {
      summoner_api = Some(api_path.clone());
      identity = player_identity_from_summoner_json(&summoner, Some(api_path));
    }
    Err(e) => {
      error = Some(format!("summoner fetch failed: {}", compact_detail_text(&e.to_string(), 180)));
    }
  }

  if error.is_none() {
    match lcu_fetch_recent_matches_for_player(lcu, &identity, 20).await {
      Ok((api_path, stats, matches, mut parse_warnings)) => {
        history_api = Some(api_path);
        summary = Some(stats.clone());
        recent_matches = matches;
        warnings.append(&mut parse_warnings);
        let snapshot_for_tag = SummonerSnapshot {
          name: identity
            .display_name
            .clone()
            .unwrap_or_else(|| identity.canonical_id.clone()),
          puuid: identity.puuid.clone(),
          recent20_winrate: Some(stats.winrate),
          tags: vec![],
        };
        tags = crate::rules::build_tags(&snapshot_for_tag);
      }
      Err(e) => {
        error = Some(format!("history fetch failed: {}", compact_detail_text(&e.to_string(), 180)));
      }
    }
  }

  StagePlayerV2 {
    side: side.to_string(),
    identity,
    current_champion_id,
    current_position,
    summary,
    recent_matches,
    summoner_api,
    history_api,
    warnings,
    error,
    tags,
  }
}

#[tauri::command]
/// Public command: return normalized runtime context for frontend page routing.
/// APIs: Riot probes + /lol-gameflow/v1/gameflow-phase.
async fn get_runtime_context_v2() -> Result<RuntimeContextV2, String> {
  let (ctx, _) = runtime_context_v2_inner()
    .await
    .map_err(|e| format!("runtime context fetch failed: {e}"))?;
  Ok(ctx)
}

#[tauri::command]
/// Public command: resolve one player identity for debug and follow-up queries.
/// Supported stable inputs: summonerId (preferred) or puuid.
/// Summoner API: /lol-summoner/v1/summoners/{summonerId}.
async fn resolve_player_identity_v2(
  input: ResolvePlayerIdentityInputV2,
) -> Result<PlayerIdentityV2, String> {
  let (lcu, base_detail) = connect_lcu_for_v2()
    .await
    .map_err(|e| format!("connect failed: {e}"))?;

  if let Some(summoner_id) = input.summoner_id {
    let (api_path, summoner) = lcu_fetch_summoner_by_id_with_source(&lcu, summoner_id)
      .await
      .map_err(|e| format!("{base_detail}; summoner resolve failed: {e}"))?;
    return Ok(player_identity_from_summoner_json(&summoner, Some(api_path)));
  }

  if let Some(puuid) = input.puuid {
    let (api_path, me) = lcu_fetch_current_summoner_with_source(&lcu)
      .await
      .map_err(|e| format!("{base_detail}; current summoner fetch failed: {e}"))?;
    let me_puuid = json_string(&me, &["puuid"]);
    if me_puuid.as_deref() == Some(puuid.as_str()) {
      return Ok(player_identity_from_summoner_json(&me, Some(api_path)));
    }
    return Ok(PlayerIdentityV2 {
      canonical_id: canonical_player_id(None, Some(&puuid), None, None),
      summoner_id: None,
      puuid: Some(puuid),
      display_name: None,
      game_name: None,
      tag_line: None,
      riot_id: None,
      source_api: None,
    });
  }

  if let Some(riot_id) = input.riot_id {
    return Err(format!(
      "{base_detail}; riot_id direct lookup is not enabled yet because no stable verified lookup API is integrated. Use summoner_id for deterministic tracing (received: {riot_id})"
    ));
  }

  Err("resolve_player_identity_v2 requires summoner_id or puuid".to_string())
}

#[tauri::command]
/// Public command: fetch one player's recent matches with champion/KDA/item details.
/// APIs: /lol-summoner/v1/summoners/{summonerId} and /lol-match-history/v1/products/lol/{puuid}/matches.
async fn get_player_recent_matches_v2(
  input: PlayerRecentMatchesInputV2,
) -> Result<PlayerRecentMatchesV2, String> {
  let (lcu, base_detail) = connect_lcu_for_v2()
    .await
    .map_err(|e| format!("connect failed: {e}"))?;

  let count = input.count.unwrap_or(20).clamp(1, 50);

  let identity = if let Some(summoner_id) = input.summoner_id {
    let (api_path, summoner) = lcu_fetch_summoner_by_id_with_source(&lcu, summoner_id)
      .await
      .map_err(|e| format!("{base_detail}; summoner resolve failed: {e}"))?;
    player_identity_from_summoner_json(&summoner, Some(api_path))
  } else if let Some(puuid) = input.puuid {
    PlayerIdentityV2 {
      canonical_id: canonical_player_id(None, Some(&puuid), None, None),
      summoner_id: None,
      puuid: Some(puuid),
      display_name: None,
      game_name: None,
      tag_line: None,
      riot_id: None,
      source_api: None,
    }
  } else {
    return Err("get_player_recent_matches_v2 requires summoner_id or puuid".to_string());
  };

  let (history_api, summary, matches, warnings) =
    lcu_fetch_recent_matches_for_player(&lcu, &identity, count)
      .await
      .map_err(|e| format!("{base_detail}; history fetch failed: {e}"))?;

  Ok(PlayerRecentMatchesV2 {
    player: identity,
    summary: Some(summary),
    matches,
    source_api: Some(history_api),
    warnings,
    detail: base_detail,
  })
}

#[tauri::command]
/// Public command: hall dashboard for current player.
/// APIs: /lol-gameflow/v1/gameflow-phase, /lol-summoner/v1/current-summoner, /lol-match-history/v1/products/lol/{puuid}/matches.
async fn get_hall_dashboard_v2() -> Result<HallDashboardV2, String> {
  let (runtime, lcu) = runtime_context_v2_inner()
    .await
    .map_err(|e| format!("runtime context fetch failed: {e}"))?;

  let mut out = HallDashboardV2 {
    runtime,
    self_player: None,
    self_summary: None,
    self_recent_matches: Vec::new(),
    history_api: None,
    warnings: Vec::new(),
    error: None,
  };

  let (api_path, me) = lcu_fetch_current_summoner_with_source(&lcu)
    .await
    .map_err(|e| format!("current summoner fetch failed: {e}"))?;
  let identity = player_identity_from_summoner_json(&me, Some(api_path));
  out.self_player = Some(identity.clone());

  match lcu_fetch_recent_matches_for_player(&lcu, &identity, 20).await {
    Ok((history_api, summary, matches, mut warnings)) => {
      out.self_summary = Some(summary);
      out.self_recent_matches = matches;
      out.history_api = Some(history_api);
      out.warnings.append(&mut warnings);
    }
    Err(e) => {
      out.error = Some(compact_detail_text(&e.to_string(), 200));
    }
  }

  Ok(out)
}

#[tauri::command]
/// Public command: champ-select dashboard (ally team).
/// APIs: /lol-gameflow/v1/gameflow-phase and /lol-champ-select/v1/session.
async fn get_champ_select_dashboard_v2() -> Result<ChampSelectDashboardV2, String> {
  let (runtime, lcu) = runtime_context_v2_inner()
    .await
    .map_err(|e| format!("runtime context fetch failed: {e}"))?;
  let session_api = "/lol-champ-select/v1/session".to_string();
  let sess = lcu
    .get_json(&session_api)
    .await
    .map_err(|e| format!("fetch {} failed: {e}", session_api))?;

  let mut players = Vec::<StagePlayerV2>::new();
  let mut warnings = Vec::<String>::new();
  let my_team = sess
    .get("myTeam")
    .and_then(|x| x.as_array())
    .ok_or_else(|| "champ-select session has no myTeam".to_string())?;

  for raw in my_team {
    let sid = json_i64(raw, &["summonerId", "summonerID"]);
    if sid.is_none() {
      warnings.push("skip one ally: missing summonerId in myTeam".to_string());
      continue;
    }
    let summoner_id = sid.unwrap_or_default();
    let champion_id = extract_champion_id(raw);
    let position = extract_position(raw);
    let player = build_stage_player_v2(&lcu, "ally", summoner_id, champion_id, position).await;
    players.push(player);
  }

  Ok(ChampSelectDashboardV2 {
    runtime,
    session_api,
    players,
    warnings,
  })
}

#[tauri::command]
/// Public command: loading/in-game dashboard (ally + enemy teams).
/// APIs: /lol-gameflow/v1/gameflow-phase, /lol-gameflow/v1/session, /lol-summoner/v1/current-summoner.
async fn get_loading_dashboard_v2() -> Result<LoadingDashboardV2, String> {
  let (runtime, lcu) = runtime_context_v2_inner()
    .await
    .map_err(|e| format!("runtime context fetch failed: {e}"))?;
  let session_api = "/lol-gameflow/v1/session".to_string();
  let sess = lcu
    .get_json(&session_api)
    .await
    .map_err(|e| format!("fetch {} failed: {e}", session_api))?;
  let game_data = sess
    .get("gameData")
    .ok_or_else(|| "no gameData in /lol-gameflow/v1/session".to_string())?;
  let team_one = game_data
    .get("teamOne")
    .and_then(|x| x.as_array())
    .ok_or_else(|| "no teamOne in /lol-gameflow/v1/session".to_string())?;
  let team_two = game_data
    .get("teamTwo")
    .and_then(|x| x.as_array())
    .ok_or_else(|| "no teamTwo in /lol-gameflow/v1/session".to_string())?;

  let mut warnings = Vec::<String>::new();
  let mut players = Vec::<StagePlayerV2>::new();

  // Decide ally/enemy labels based on local player summoner id when possible.
  let mut team_one_side = "ally".to_string();
  let mut team_two_side = "enemy".to_string();
  if let Ok((_api_path, me)) = lcu_fetch_current_summoner_with_source(&lcu).await {
    if let Some(my_sid) = json_i64(&me, &["summonerId", "summonerID"]) {
      let one_has_me = team_one.iter().any(|p| json_i64(p, &["summonerId", "summonerID"]) == Some(my_sid));
      let two_has_me = team_two.iter().any(|p| json_i64(p, &["summonerId", "summonerID"]) == Some(my_sid));
      if two_has_me && !one_has_me {
        team_one_side = "enemy".to_string();
        team_two_side = "ally".to_string();
      }
    }
  }

  for raw in team_one {
    let sid = json_i64(raw, &["summonerId", "summonerID"]);
    if sid.is_none() {
      warnings.push("skip one player in teamOne: missing summonerId".to_string());
      continue;
    }
    let player = build_stage_player_v2(
      &lcu,
      &team_one_side,
      sid.unwrap_or_default(),
      extract_champion_id(raw),
      extract_position(raw),
    )
    .await;
    players.push(player);
  }

  for raw in team_two {
    let sid = json_i64(raw, &["summonerId", "summonerID"]);
    if sid.is_none() {
      warnings.push("skip one player in teamTwo: missing summonerId".to_string());
      continue;
    }
    let player = build_stage_player_v2(
      &lcu,
      &team_two_side,
      sid.unwrap_or_default(),
      extract_champion_id(raw),
      extract_position(raw),
    )
    .await;
    players.push(player);
  }

  Ok(LoadingDashboardV2 {
    runtime,
    session_api,
    players,
    warnings,
  })
}

#[tauri::command]
/// Public command: build champion/item/profile-icon image URLs.
/// This function uses static CommunityDragon URL templates and does not call local APIs.
async fn get_asset_urls_v2(input: Option<AssetUrlsInputV2>) -> Result<AssetUrlsV2, String> {
  let in_data = input.unwrap_or_default();
  let mut champion = BTreeMap::<String, String>::new();
  let mut item = BTreeMap::<String, String>::new();
  let mut summoner_icon = BTreeMap::<String, String>::new();

  for id in in_data.champion_ids.unwrap_or_default() {
    if id > 0 {
      champion.insert(
        id.to_string(),
        format!("https://raw.communitydragon.org/latest/plugins/rcp-be-lol-game-data/global/default/v1/champion-icons/{id}.png"),
      );
    }
  }

  for id in in_data.item_ids.unwrap_or_default() {
    if id > 0 {
      item.insert(
        id.to_string(),
        format!("https://raw.communitydragon.org/latest/plugins/rcp-be-lol-game-data/global/default/v1/items/icons2d/{id}.png"),
      );
    }
  }

  for id in in_data.summoner_icon_ids.unwrap_or_default() {
    if id > 0 {
      summoner_icon.insert(
        id.to_string(),
        format!("https://raw.communitydragon.org/latest/plugins/rcp-be-lol-game-data/global/default/v1/profile-icons/{id}.jpg"),
      );
    }
  }

  Ok(AssetUrlsV2 {
    champion,
    item,
    summoner_icon,
    note: "Asset URLs are generated from CommunityDragon templates. Verify availability per patch.".to_string(),
  })
}

#[tauri::command]
/// Public command: end-to-end status check for Riot -> LCU connectivity.
/// APIs involved: Riot probes (see riot_connected) and /lol-gameflow/v1/gameflow-phase.
async fn get_status() -> Result<Status, String> {
  // Connection chain: Riot lockfile -> Riot API -> LCU cmdline -> LCU API
  let path = riot_lockfile_path();

  if !path.exists() {
    return Ok(Status {
      lcu_connected: false,
      phase: None,
      detail: format!("riot lockfile not found: {}", path.display()),
    });
  }

  let lock = match read_riot_lockfile(&path) {
    Ok(v) => v,
    Err(e) => {
      return Ok(Status {
        lcu_connected: false,
        phase: None,
        detail: format!("riot lockfile read failed: {e}"),
      })
    }
  };

  let riot = match RiotClient::new(&lock) {
    Ok(v) => v,
    Err(e) => {
      return Ok(Status {
        lcu_connected: false,
        phase: None,
        detail: format!("riot client init failed: {e}"),
      })
    }
  };

  let riot_detail = match riot_connected(&riot).await {
    Ok(detail) => detail,
    Err(e) => {
      return Ok(Status {
        lcu_connected: false,
        phase: None,
        detail: format!("riot client request failed: {e}"),
      })
    }
  };

  let lcu_discovery = match wait_for_lcu_credentials(&riot, 30_000, 500).await {
    Ok(v) => v,
    Err(e) => {
      return Ok(Status {
        lcu_connected: false,
        phase: None,
        detail: format!("{riot_detail}; lcu credentials not ready: {e}"),
      })
    }
  };

  let lcu = match LcuClient::new(&lcu_discovery.lock) {
    Ok(v) => v,
    Err(e) => {
      return Ok(Status {
        lcu_connected: false,
        phase: None,
        detail: format!(
          "{riot_detail}; lcu auth source: {}; lcu client init failed: {e}",
          lcu_discovery.source_detail
        ),
      })
    }
  };

  match lcu.get_json("/lol-gameflow/v1/gameflow-phase").await {
    Ok(v) => Ok(Status {
      lcu_connected: true,
      phase: v.as_str().map(|s| s.to_string()).or(Some("LCU_OK".to_string())),
      detail: format!(
        "{riot_detail}; lcu auth source: {}; ok via /lol-gameflow/v1/gameflow-phase",
        lcu_discovery.source_detail
      ),
    }),
    Err(e) => Ok(Status {
      lcu_connected: false,
      phase: None,
      detail: format!(
        "{riot_detail}; lcu auth source: {}; lcu request failed: {e}",
        lcu_discovery.source_detail
      ),
    }),
  }

}

#[tauri::command]
/// Public command: return structured LCU probe report for diagnostics UI.
/// Current probe API: /lol-gameflow/v1/gameflow-phase.
async fn lcu_self_check() -> Result<LcuSelfCheck, String> {
  let path = riot_lockfile_path();

  if !path.exists() {
    return Err(format!("riot lockfile not found: {}", path.display()));
  }

  let lock = read_riot_lockfile(&path).map_err(|e| format!("riot lockfile read failed: {e}"))?;
  let riot = RiotClient::new(&lock).map_err(|e| format!("riot client init failed: {e}"))?;

  let riot_detail = riot_connected(&riot)
    .await
    .map_err(|e| format!("riot client request failed: {e}"))?;

  let lcu_discovery =
    wait_for_lcu_credentials(&riot, 30_000, 500).await.map_err(|e| {
      format!("{riot_detail}; lcu credentials not ready: {e}")
    })?;

  let lcu = LcuClient::new(&lcu_discovery.lock)
    .map_err(|e| {
      format!(
        "{riot_detail}; lcu auth source: {}; lcu client init failed: {e}",
        lcu_discovery.source_detail
      )
    })?;

  let base_detail = format!("{riot_detail}; lcu auth source: {}", lcu_discovery.source_detail);
  Ok(run_lcu_self_check(&lcu, base_detail).await)
}

#[tauri::command]
/// Public command: self-check current player path and recent history path.
/// APIs: /lol-summoner/v1/current-summoner (with fallbacks) and /lol-match-history/v1/products/lol/{puuid}/matches?...
async fn current_player_self_check() -> Result<CurrentPlayerSelfCheck, String> {
  let path = riot_lockfile_path();

  if !path.exists() {
    return Err(format!("riot lockfile not found: {}", path.display()));
  }

  let lock = read_riot_lockfile(&path).map_err(|e| format!("riot lockfile read failed: {e}"))?;
  let riot = RiotClient::new(&lock).map_err(|e| format!("riot client init failed: {e}"))?;
  let riot_detail = riot_connected(&riot)
    .await
    .map_err(|e| format!("riot client request failed: {e}"))?;

  let lcu_discovery =
    wait_for_lcu_credentials(&riot, 30_000, 500).await.map_err(|e| {
      format!("{riot_detail}; lcu credentials not ready: {e}")
    })?;

  let lcu = LcuClient::new(&lcu_discovery.lock)
    .map_err(|e| {
      format!(
        "{riot_detail}; lcu auth source: {}; lcu client init failed: {e}",
        lcu_discovery.source_detail
      )
    })?;

  let base_detail = format!("{riot_detail}; lcu auth source: {}", lcu_discovery.source_detail);
  let (summoner_api, me) = lcu_fetch_current_summoner_with_source(&lcu)
    .await
    .map_err(|e| format!("{base_detail}; current summoner fetch failed: {e}"))?;

  let summoner_name = me
    .get("displayName")
    .and_then(|x| x.as_str())
    .map(|s| s.to_string())
    .or_else(|| {
      me.get("gameName")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string())
    });
  let summoner_id = me
    .get("summonerId")
    .and_then(|x| x.as_i64())
    .or_else(|| {
      me.get("summonerId")
        .and_then(|x| x.as_str())
        .and_then(|s| s.parse::<i64>().ok())
    });
  let puuid = me
    .get("puuid")
    .and_then(|x| x.as_str())
    .map(|s| s.to_string());

  let mut details = vec![format!("summoner source api: {}", summoner_api)];

  let puuid = match puuid {
    Some(v) if !v.trim().is_empty() => v,
    _ => {
      details.push("current summoner has no puuid; cannot fetch match history".to_string());
      return Ok(CurrentPlayerSelfCheck {
        ok: false,
        base_detail,
        detail: details.join(" | "),
        summoner_api: Some(summoner_api),
        summoner_name,
        summoner_id,
        puuid: None,
        recent_games: None,
        recent_winrate: None,
        recent_kda: None,
        history_api: None,
      });
    }
  };

  match lcu_fetch_recent_stats_for_puuid(&lcu, &puuid).await {
    Ok((games, winrate, kda, history_api)) => {
      details.push(format!("history source api: {}", history_api));
      if games < 20 {
        details.push(format!("history sample less than 20 ({} games)", games));
      }
      Ok(CurrentPlayerSelfCheck {
        ok: true,
        base_detail,
        detail: details.join(" | "),
        summoner_api: Some(summoner_api),
        summoner_name,
        summoner_id,
        puuid: Some(puuid),
        recent_games: Some(games),
        recent_winrate: Some(winrate),
        recent_kda: Some(kda),
        history_api: Some(history_api),
      })
    }
    Err(e) => {
      details.push(format!("history fetch failed: {}", compact_detail_text(&e.to_string(), 160)));
      Ok(CurrentPlayerSelfCheck {
        ok: false,
        base_detail,
        detail: details.join(" | "),
        summoner_api: Some(summoner_api),
        summoner_name,
        summoner_id,
        puuid: Some(puuid),
        recent_games: None,
        recent_winrate: None,
        recent_kda: None,
        history_api: None,
      })
    }
  }
}

#[tauri::command]
/// Public command: return current configured game root path.
/// No HTTP API call is used here.
async fn get_riot_lockfile_path() -> Result<String, String> {
  // Expose current game root path to frontend (keep historical command name).
  Ok(game_root_path().to_string_lossy().to_string())
}

#[tauri::command]
/// Public command: persist user-selected game root path.
/// No HTTP API call is used here.
async fn set_riot_lockfile_path(path: String) -> Result<(), String> {
  let trimmed = path.trim();
  if trimmed.is_empty() {
    return Err("path cannot be empty".to_string());
  }

  let cfg = AppConfig {
    game_root: Some(trimmed.to_string()),
  };
  save_app_config(&cfg).map_err(|e| format!("save config failed: {e}"))?;
  Ok(())
}

#[tauri::command]
/// Public command: fetch player snapshots for ChampSelect or Loading phase.
/// Phase API: /lol-gameflow/v1/gameflow-phase; player data APIs: /lol-champ-select/v1/session or /lol-gameflow/v1/session.
async fn get_champ_select_players() -> Result<ChampPlayersResult, String> {
  let path = riot_lockfile_path();

  if !path.exists() {
    return Err(format!("riot lockfile not found: {}", path.display()));
  }

  let lock = read_riot_lockfile(&path).map_err(|e| format!("riot lockfile read failed: {e}"))?;
  let riot = RiotClient::new(&lock).map_err(|e| format!("riot client init failed: {e}"))?;

  let riot_detail = riot_connected(&riot)
    .await
    .map_err(|e| format!("riot client request failed: {e}"))?;

  let lcu_discovery =
    wait_for_lcu_credentials(&riot, 30_000, 500).await.map_err(|e| {
      format!("{riot_detail}; lcu credentials not ready: {e}")
    })?;

  let lcu = LcuClient::new(&lcu_discovery.lock)
    .map_err(|e| {
      format!(
        "{riot_detail}; lcu auth source: {}; lcu client init failed: {e}",
        lcu_discovery.source_detail
      )
    })?;

  let phase_val = lcu
    .get_json("/lol-gameflow/v1/gameflow-phase")
    .await
    .map_err(|e| format!("gameflow phase fetch failed: {e}"))?;
  let phase = phase_val.as_str().unwrap_or("").to_string();
  // ChampSelect returns ally 5; other phases use loading logic for both teams.

  if phase == "ChampSelect" {
    build_ban_phase_players(&lcu)
      .await
      .map_err(|e| format!("build ban phase players failed: {e}"))
  } else {
    build_loading_phase_players(&lcu)
      .await
      .map_err(|e| format!("build loading phase players failed: {e}"))
  }
}

#[tauri::command]
/// Public command: return development mock teammates for UI/rules preview.
/// No HTTP API call is used here.
async fn get_team_snapshot() -> Result<Vec<SummonerSnapshot>, String> {
  // MVP/dev fallback: return mock data for UI and rules verification.
  let mut data = vec![
    SummonerSnapshot { name: "TeammateA".into(), puuid: None, recent20_winrate: Some(0.72), tags: vec![] },
    SummonerSnapshot { name: "TeammateB".into(), puuid: None, recent20_winrate: Some(0.31), tags: vec![] },
    SummonerSnapshot { name: "TeammateC".into(), puuid: None, recent20_winrate: Some(0.52), tags: vec![] },
    SummonerSnapshot { name: "TeammateD".into(), puuid: None, recent20_winrate: Some(0.61), tags: vec![] },
    SummonerSnapshot { name: "TeammateE".into(), puuid: None, recent20_winrate: Some(0.44), tags: vec![] },
  ];

  for s in data.iter_mut() {
    s.tags = crate::rules::build_tags(s);
  }
  Ok(data)
}

/// Application entrypoint: register Tauri commands and start the desktop app.
/// No HTTP API call is used here.
fn main() {
  tauri::Builder::default()
    .invoke_handler(tauri::generate_handler![
      get_status,
      get_team_snapshot,
      lcu_self_check,
      current_player_self_check,
      get_champ_select_players,
      get_runtime_context_v2,
      resolve_player_identity_v2,
      get_player_recent_matches_v2,
      get_hall_dashboard_v2,
      get_champ_select_dashboard_v2,
      get_loading_dashboard_v2,
      get_asset_urls_v2,
      get_riot_lockfile_path,
      set_riot_lockfile_path
    ])
    .run(tauri::generate_context!())
    .expect("error while running tauri application");
}
