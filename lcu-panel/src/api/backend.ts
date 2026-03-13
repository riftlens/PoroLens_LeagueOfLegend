import { invoke } from "@tauri-apps/api/core";
import type {
  Status,
  SummonerSnapshot,
  ChampPlayersResult,
  LcuSelfCheck,
  CurrentPlayerSelfCheck,
  RuntimeContextV2,
  PlayerIdentityV2,
  PlayerRecentMatchesV2,
  HallDashboardV2,
  ChampSelectDashboardV2,
  LoadingDashboardV2,
  ResolvePlayerIdentityInputV2,
  PlayerRecentMatchesInputV2,
  AssetUrlsInputV2,
  AssetUrlsV2,
} from "../ui/types/model.ts";

export const getStatus = () => invoke<Status>("get_status");
export const getTeamSnapshot = () => invoke<SummonerSnapshot[]>("get_team_snapshot");
export const lcuSelfCheck = () => invoke<LcuSelfCheck>("lcu_self_check");
export const currentPlayerSelfCheck = () =>
  invoke<CurrentPlayerSelfCheck>("current_player_self_check");
export const getChampSelectPlayers = () => invoke<ChampPlayersResult>("get_champ_select_players");
export const getRiotLockfilePath = () => invoke<string>("get_riot_lockfile_path");
export const setRiotLockfilePath = (path: string) =>
  invoke<void>("set_riot_lockfile_path", { path });

export const getRuntimeContextV2 = () =>
  invoke<RuntimeContextV2>("get_runtime_context_v2");
export const resolvePlayerIdentityV2 = (input: ResolvePlayerIdentityInputV2) =>
  invoke<PlayerIdentityV2>("resolve_player_identity_v2", { input });
export const getPlayerRecentMatchesV2 = (input: PlayerRecentMatchesInputV2) =>
  invoke<PlayerRecentMatchesV2>("get_player_recent_matches_v2", { input });
export const getHallDashboardV2 = () =>
  invoke<HallDashboardV2>("get_hall_dashboard_v2");
export const getChampSelectDashboardV2 = () =>
  invoke<ChampSelectDashboardV2>("get_champ_select_dashboard_v2");
export const getLoadingDashboardV2 = () =>
  invoke<LoadingDashboardV2>("get_loading_dashboard_v2");
export const getAssetUrlsV2 = (input?: AssetUrlsInputV2) =>
  invoke<AssetUrlsV2>("get_asset_urls_v2", { input });
