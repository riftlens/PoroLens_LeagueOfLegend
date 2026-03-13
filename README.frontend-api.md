# Frontend API Guide (CN LoL / LCU)

This document describes the **implemented backend APIs** for frontend integration, with emphasis on:
- stable per-player identifiers for debugging,
- validated Riot/LCU routes,
- stage-specific dashboard payloads.

## 1) What Is Implemented Now

### 1.1 Existing commands (kept for compatibility)
- `get_status`
- `lcu_self_check`
- `current_player_self_check`
- `get_champ_select_players`
- `get_team_snapshot`
- `get_riot_lockfile_path`
- `set_riot_lockfile_path`

### 1.2 New v2 commands (implemented)
- `get_runtime_context_v2`
- `resolve_player_identity_v2`
- `get_player_recent_matches_v2`
- `get_hall_dashboard_v2`
- `get_champ_select_dashboard_v2`
- `get_loading_dashboard_v2`
- `get_asset_urls_v2`

## 2) Core Design Rule (for Debug Stability)

Every resolved player now carries a stable backend id:
- `canonical_id` (priority: `summoner_id` -> `puuid` -> `riot_id` -> `display_name`)
- `summoner_id` (when available)
- `puuid` (when available)

This means frontend logs can always reference `canonical_id` to trace exactly which step failed.

## 3) Command Reference

## `get_runtime_context_v2`
Purpose:
- return connection + stage routing context.

Output (key fields):
- `connected`
- `phase_raw`
- `stage`: `hall | party | champ_select | loading | in_game | post_game | unknown`
- `can_fetch_ally_only`
- `can_fetch_ally_enemy`
- `detail`

## `resolve_player_identity_v2(input)`
Purpose:
- resolve one player identity for follow-up history queries.

Input:
- `summoner_id?`
- `puuid?`
- `riot_id?`

Output:
- `PlayerIdentityV2`

Notes:
- deterministic path is `summoner_id`.
- `riot_id` direct reverse-lookup is intentionally not enabled yet (no integrated stable verified reverse endpoint).

## `get_player_recent_matches_v2(input)`
Purpose:
- fetch recent matches with detailed per-game stats.

Input:
- `summoner_id?`
- `puuid?`
- `count?` (1..50, default 20)

Output:
- `player` (`PlayerIdentityV2`)
- `summary` (`games/wins/winrate/kda`)
- `matches[]`
- `source_api`
- `warnings[]`
- `detail`

`matches[]` includes:
- own champion/KDA/items
- teammates/opponents/others with identity + champion/KDA/items

## `get_hall_dashboard_v2()`
Purpose:
- hall dashboard payload for current player.

Output:
- `runtime`
- `self_player`
- `self_summary`
- `self_recent_matches[]`
- `history_api`
- `warnings[]`
- `error?`

## `get_champ_select_dashboard_v2()`
Purpose:
- champ-select ally team dashboard.

Source session API:
- `/lol-champ-select/v1/session`

Output:
- `runtime`
- `session_api`
- `players[]` (`StagePlayerV2`)
- `warnings[]`

Each `StagePlayerV2` includes:
- `side`
- `identity` (with `canonical_id`)
- `current_champion_id`
- `current_position`
- `summary`
- `recent_matches[]`
- `summoner_api`, `history_api`
- `warnings[]`, `error?`
- `tags[]`

## `get_loading_dashboard_v2()`
Purpose:
- loading/in-game ally+enemy dashboard.

Source session API:
- `/lol-gameflow/v1/session`

Output:
- `runtime`
- `session_api`
- `players[]` (`StagePlayerV2`)
- `warnings[]`

Notes:
- side assignment prefers current local summoner id to decide ally/enemy team.
- position fields are best-effort (schema differs by phase/region payload).

## `get_asset_urls_v2(input?)`
Purpose:
- generate image URLs for champion/item/profile icon ids.

Input:
- `champion_ids?`
- `item_ids?`
- `summoner_icon_ids?`

Output:
- `champion: Record<string,string>`
- `item: Record<string,string>`
- `summoner_icon: Record<string,string>`
- `note`

## 4) API Validation Matrix

### 4.1 Riot routes (present in `api_help/openapi_v3.json` and used)
- `/entitlements/v1/token`
- `/entitlements/v2/token`
- `/client-config/v2/entitlements-token`
- `/riot-login/v1/status`

Status:
- documented in local `api_help`
- runtime-verified

### 4.2 LCU routes used by this project
- `/lol-gameflow/v1/gameflow-phase`
- `/lol-champ-select/v1/session`
- `/lol-gameflow/v1/session`
- `/lol-summoner/v1/current-summoner`
- `/lol-summoner/v1/summoners/{summonerId}`
- `/lol-match-history/v1/products/lol/{puuid}/matches`
- fallback variants under `/lol-match-history/v1/products/lol/...`

Status:
- not listed in current local `api_help/openapi_v3.json` (that file is Riot Client plugin-focused)
- runtime-verified in your machine tests
- aligned with Akali/league-connect-style ecosystem usage (process-cmdline LCU auth + local LCU JSON APIs)

## 5) Akali / league-connect Method Alignment

Implemented alignment:
- LCU credential discovery by reading `LeagueClientUx.exe` command line:
  - `--app-port`
  - `--remoting-auth-token`
- then local HTTPS to `https://127.0.0.1:{port}` with Basic auth.

This is the same high-confidence discovery model used in Akali-like tools.

## 6) Not Yet Fully Verified (Decision Items)

- Exact reverse lookup by `riot_id` (`中文名#数字`) for arbitrary players:
  - currently not enabled in backend command path.
- Role mapping stability (`TOP/JUNGLE/MID/ADC/SUP`) across all loading payload variants:
  - implemented as best-effort multi-field parse.
- Asset URL availability per patch/CDN path:
  - URLs are generated by template; client should handle 404 fallback gracefully.

## 7) Frontend Integration Order (Recommended)

1. Use `get_runtime_context_v2` for page routing.
2. Use stage dashboard APIs:
- hall: `get_hall_dashboard_v2`
- champ select: `get_champ_select_dashboard_v2`
- loading/in-game: `get_loading_dashboard_v2`
3. For drill-down or manual lookup, call:
- `resolve_player_identity_v2`
- `get_player_recent_matches_v2`
4. Always log `canonical_id`, `summoner_id`, `puuid`, `summoner_api`, `history_api` when errors occur.

## 8) Build/Check Status

- Rust: `cargo check` passed.
- TypeScript: `vue-tsc -b` passed.
- Full Vite build could not be completed in this environment due `spawn EPERM` (sandbox/runtime restriction), not due TS type errors.
