export type Status = {
  lcu_connected: boolean;
  phase?: string | null;
  detail: string;
};

export type Tag = {
  id: string;
  title: string;
  severity: "good" | "warn" | "info";
  explain: string;
};

export type SummonerSnapshot = {
  name: string;
  puuid?: string | null;
  recent20_winrate?: number | null;
  tags: Tag[];
};

// LCU self-check result type (matches Rust LcuSelfCheck).
export type LcuProbeResult = {
  path: string;
  status?: number | null;
  ok: boolean;
  error?: string | null;
};

export type LcuSelfCheck = {
  base_detail: string;
  probes: LcuProbeResult[];
};

export type CurrentPlayerSelfCheck = {
  ok: boolean;
  base_detail: string;
  detail: string;
  summoner_api?: string | null;
  summoner_name?: string | null;
  summoner_id?: number | null;
  puuid?: string | null;
  recent_games?: number | null;
  recent_winrate?: number | null;
  recent_kda?: number | null;
  history_api?: string | null;
};

// Single player snapshot type for champ-select/loading (matches Rust ChampSelectPlayerSnapshot).
export type ChampSelectPlayerSnapshot = {
  side: "ally" | "enemy";
  name: string;
  summoner_id?: number | null;
  puuid?: string | null;
  summoner_api?: string | null;
  recent_winrate?: number | null;
  recent_kda?: number | null;
  recent_games?: number | null;
  history_api?: string | null;
  fetch_detail?: string | null;
  tags: Tag[];
};

// Whole stage result type for champ-select/loading (matches Rust ChampPlayersResult).
export type ChampPlayersResult = {
  stage: "ban_select" | "loading";
  players: ChampSelectPlayerSnapshot[];
};

export type RuntimeContextV2 = {
  connected: boolean;
  phase_raw?: string | null;
  stage: "hall" | "party" | "champ_select" | "loading" | "in_game" | "post_game" | "unknown";
  can_fetch_ally_only: boolean;
  can_fetch_ally_enemy: boolean;
  detail: string;
};

export type PlayerIdentityV2 = {
  canonical_id: string;
  summoner_id?: number | null;
  puuid?: string | null;
  display_name?: string | null;
  game_name?: string | null;
  tag_line?: string | null;
  riot_id?: string | null;
  source_api?: string | null;
};

export type RecentSummaryV2 = {
  games: number;
  wins: number;
  winrate: number;
  kda: number;
};

export type RecentMatchParticipantV2 = {
  identity: PlayerIdentityV2;
  champion_id?: number | null;
  position?: string | null;
  kills: number;
  deaths: number;
  assists: number;
  win?: boolean | null;
  items: number[];
};

export type RecentMatchV2 = {
  game_id?: number | null;
  queue_id?: number | null;
  game_creation?: number | null;
  game_duration?: number | null;
  champion_id?: number | null;
  kills: number;
  deaths: number;
  assists: number;
  win?: boolean | null;
  items: number[];
  teammates: RecentMatchParticipantV2[];
  opponents: RecentMatchParticipantV2[];
  others: RecentMatchParticipantV2[];
};

export type PlayerRecentMatchesV2 = {
  player: PlayerIdentityV2;
  summary?: RecentSummaryV2 | null;
  matches: RecentMatchV2[];
  source_api?: string | null;
  warnings: string[];
  detail: string;
};

export type StagePlayerV2 = {
  side: "ally" | "enemy";
  identity: PlayerIdentityV2;
  current_champion_id?: number | null;
  current_position?: string | null;
  summary?: RecentSummaryV2 | null;
  recent_matches: RecentMatchV2[];
  summoner_api?: string | null;
  history_api?: string | null;
  warnings: string[];
  error?: string | null;
  tags: Tag[];
};

export type HallDashboardV2 = {
  runtime: RuntimeContextV2;
  self_player?: PlayerIdentityV2 | null;
  self_summary?: RecentSummaryV2 | null;
  self_recent_matches: RecentMatchV2[];
  history_api?: string | null;
  warnings: string[];
  error?: string | null;
};

export type ChampSelectDashboardV2 = {
  runtime: RuntimeContextV2;
  session_api: string;
  players: StagePlayerV2[];
  warnings: string[];
};

export type LoadingDashboardV2 = {
  runtime: RuntimeContextV2;
  session_api: string;
  players: StagePlayerV2[];
  warnings: string[];
};

export type ResolvePlayerIdentityInputV2 = {
  summoner_id?: number | null;
  puuid?: string | null;
  riot_id?: string | null;
};

export type PlayerRecentMatchesInputV2 = {
  summoner_id?: number | null;
  puuid?: string | null;
  count?: number | null;
};

export type AssetUrlsInputV2 = {
  champion_ids?: number[];
  item_ids?: number[];
  summoner_icon_ids?: number[];
};

export type AssetUrlsV2 = {
  champion: Record<string, string>;
  item: Record<string, string>;
  summoner_icon: Record<string, string>;
  note: string;
};
