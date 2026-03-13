<script setup lang="ts">
import { onMounted, onBeforeUnmount, ref, computed } from "vue";
import {
  getRuntimeContextV2,
  lcuSelfCheck,
  getHallDashboardV2,
  getChampSelectDashboardV2,
  getLoadingDashboardV2,
  setRiotLockfilePath,
  getRiotLockfilePath,
} from "../../api/backend";
import type {
  RuntimeContextV2,
  LcuSelfCheck,
  HallDashboardV2,
  StagePlayerV2,
  RecentMatchV2,
  ChampSelectDashboardV2,
  LoadingDashboardV2,
  PlayerIdentityV2,
} from "../types/model";

const runtime = ref<RuntimeContextV2 | null>(null);
const loading = ref(false);
const err = ref<string | null>(null);

const selfCheck = ref<LcuSelfCheck | null>(null);
const checking = ref(false);

const checkingCurrentPlayer = ref(false);
const currentPlayerErr = ref<string | null>(null);
const currentPlayerLines = ref<string[]>([]);

const loadingChampPlayers = ref(false);
const champError = ref<string | null>(null);
const stagePlayerLines = ref<string[]>([]);

const riotLockfilePath = ref<string>("");
const savingPath = ref(false);

let timer: number | undefined;
let inflight = false;

const stageText = computed(() => {
  const stage = runtime.value?.stage ?? "unknown";
  switch (stage) {
    case "hall":
      return "大厅";
    case "party":
      return "组队";
    case "champ_select":
      return "选人";
    case "loading":
      return "游戏中（加载）";
    case "in_game":
      return "游戏中";
    case "post_game":
      return "结算";
    default:
      return "未知";
  }
});

const connectedText = computed(() =>
  runtime.value?.connected ? "已连接客户端" : "未连接客户端"
);

function pct(v?: number | null) {
  if (v == null) return "-";
  return `${Math.round(v * 100)}%`;
}

function fixed2(v?: number | null) {
  if (v == null) return "-";
  return v.toFixed(2);
}

function formatRiotId(identity?: PlayerIdentityV2 | null) {
  if (!identity) return "unknown#unknown";
  if (identity.riot_id) return identity.riot_id;
  const name = identity.display_name || identity.game_name || "unknown";
  const tag = identity.tag_line || identity.summoner_id?.toString() || "unknown";
  return `${name}#${tag}`;
}

function matchKda(match?: RecentMatchV2) {
  if (!match) return "-";
  return `${match.kills}/${match.deaths}/${match.assists}`;
}

function latestTwoKda(matches: RecentMatchV2[]) {
  const first = matchKda(matches[0]);
  const second = matchKda(matches[1]);
  return `${first} | ${second}`;
}

function stagePlayerLine(player: StagePlayerV2) {
  const idText = formatRiotId(player.identity);
  const wr = pct(player.summary?.winrate);
  const kda = fixed2(player.summary?.kda);
  const two = latestTwoKda(player.recent_matches || []);
  return `[${player.side === "ally" ? "己方" : "敌方"}] ${idText} | Winrate ${wr} | KDA ${kda} | 最近两局KDA ${two}`;
}

function stagePlayerErrorLine(player: StagePlayerV2) {
  if (!player.error) return "";
  const sid = formatRiotId(player.identity);
  const summonerApi = player.summoner_api || "-";
  const historyApi = player.history_api || "-";
  return `API定位 -> ${sid} | summoner_api=${summonerApi} | history_api=${historyApi} | 原因=${player.error}`;
}

function nextIntervalMs() {
  return runtime.value?.connected ? 10000 : 15000;
}

async function refresh() {
  if (inflight) return;
  inflight = true;

  loading.value = true;
  err.value = null;
  try {
    runtime.value = await getRuntimeContextV2();
  } catch (e: any) {
    err.value = String(e);
  } finally {
    loading.value = false;
    inflight = false;

    if (timer) window.clearTimeout(timer);
    timer = window.setTimeout(refresh, nextIntervalMs());
  }
}

async function runSelfCheck() {
  checking.value = true;
  selfCheck.value = null;
  try {
    selfCheck.value = await lcuSelfCheck();
  } catch (e: any) {
    err.value = `LCU 自检失败：${String(e)}`;
  } finally {
    checking.value = false;
  }
}

async function runCurrentPlayerCheck() {
  checkingCurrentPlayer.value = true;
  currentPlayerErr.value = null;
  currentPlayerLines.value = [];
  try {
    const dashboard: HallDashboardV2 = await getHallDashboardV2();
    const lines: string[] = [];
    const playerId = formatRiotId(dashboard.self_player);

    lines.push(`玩家: ${playerId}`);
    lines.push(`Winrate: ${pct(dashboard.self_summary?.winrate)}`);
    lines.push(`KDA: ${fixed2(dashboard.self_summary?.kda)}`);
    lines.push(`最近两局KDA: ${latestTwoKda(dashboard.self_recent_matches || [])}`);
    lines.push(`identity_api: ${dashboard.self_player?.source_api || "-"}`);
    lines.push(`history_api: ${dashboard.history_api || "-"}`);

    if (dashboard.error) {
      lines.push(
        `API定位 -> ${playerId} | history_api=${dashboard.history_api || "-"} | 原因=${dashboard.error}`
      );
    }

    for (const w of dashboard.warnings || []) {
      lines.push(`warning: ${w}`);
    }

    currentPlayerLines.value = lines;
  } catch (e: any) {
    currentPlayerErr.value = `测试失败：${String(e)}`;
  } finally {
    checkingCurrentPlayer.value = false;
  }
}

async function fetchStagePlayers() {
  loadingChampPlayers.value = true;
  champError.value = null;
  stagePlayerLines.value = [];

  try {
    const ctx = await getRuntimeContextV2();
    runtime.value = ctx;

    const lines: string[] = [];
    lines.push(`连接: ${ctx.connected ? "已连接" : "未连接"} | 阶段: ${stageText.value}`);

    if (ctx.stage === "champ_select") {
      const dash: ChampSelectDashboardV2 = await getChampSelectDashboardV2();
      lines.push(`session_api: ${dash.session_api}`);
      for (const p of dash.players) {
        lines.push(stagePlayerLine(p));
        const detail = stagePlayerErrorLine(p);
        if (detail) lines.push(detail);
        for (const w of p.warnings || []) lines.push(`warning: ${formatRiotId(p.identity)} | ${w}`);
      }
      for (const w of dash.warnings || []) lines.push(`warning: ${w}`);
    } else if (ctx.stage === "loading" || ctx.stage === "in_game" || ctx.stage === "post_game") {
      const dash: LoadingDashboardV2 = await getLoadingDashboardV2();
      lines.push(`session_api: ${dash.session_api}`);
      for (const p of dash.players) {
        lines.push(stagePlayerLine(p));
        const detail = stagePlayerErrorLine(p);
        if (detail) lines.push(detail);
        for (const w of p.warnings || []) lines.push(`warning: ${formatRiotId(p.identity)} | ${w}`);
      }
      for (const w of dash.warnings || []) lines.push(`warning: ${w}`);
    } else {
      lines.push("当前阶段无法获取10人战绩，请在选人/加载/对局中点击。");
    }

    stagePlayerLines.value = lines;
  } catch (e: any) {
    champError.value = `拉取失败：${String(e)}`;
  } finally {
    loadingChampPlayers.value = false;
  }
}

async function saveRiotLockfilePath() {
  if (!riotLockfilePath.value) return;
  savingPath.value = true;
  try {
    await setRiotLockfilePath(riotLockfilePath.value);
  } catch (e: any) {
    err.value = `保存路径失败：${String(e)}`;
  } finally {
    savingPath.value = false;
  }
}

async function browseRiotLockfile() {
  window.alert("当前版本未接入文件选择器，请手动粘贴路径。");
}

onMounted(() => {
  refresh();
  getRiotLockfilePath()
    .then((p) => {
      riotLockfilePath.value = p;
    })
    .catch(() => {
      // Ignore init error.
    });
});

onBeforeUnmount(() => {
  if (timer) window.clearTimeout(timer);
});
</script>

<template>
  <div class="p-4 max-w-5xl space-y-4">
    <div class="flex items-center justify-between mb-2">
      <div class="text-lg font-bold">队友扫描 · LCU 国服实验室</div>
      <div class="text-sm text-slate-600">
        {{ connectedText }} · 当前状态：{{ stageText }}
      </div>
    </div>

    <div class="flex flex-wrap gap-2 mb-3">
      <div class="flex items-center gap-2 text-xs mb-2 w-full">
        <span class="text-slate-600">LOL 安装根目录:</span>
        <input
          v-model="riotLockfilePath"
          class="flex-1 px-2 py-1 border border-slate-300 rounded text-xs"
          placeholder="e.g. C:\\Program Files (x86)\\LOL(26)"
        />
        <button
          class="px-2 py-1 text-xs rounded border border-slate-300 hover:bg-slate-100 disabled:opacity-50"
          :disabled="savingPath || !riotLockfilePath"
          @click="saveRiotLockfilePath"
        >
          {{ savingPath ? "保存中..." : "保存路径" }}
        </button>
        <button
          class="px-2 py-1 text-xs rounded border border-slate-300 hover:bg-slate-100"
          @click="browseRiotLockfile"
        >
          浏览...
        </button>
      </div>

      <button
        class="px-3 py-1 text-xs rounded border border-slate-300 hover:bg-slate-100"
        :disabled="checking"
        @click="runSelfCheck"
      >
        {{ checking ? "自检中..." : "大厅自检（Riot Client → LCU）" }}
      </button>

      <button
        class="px-3 py-1 text-xs rounded border border-blue-300 text-blue-700 hover:bg-blue-50"
        :disabled="checkingCurrentPlayer"
        @click="runCurrentPlayerCheck"
      >
        {{ checkingCurrentPlayer ? "测试中..." : "Test current player" }}
      </button>

      <button
        class="px-3 py-1 text-xs rounded border border-emerald-400 text-emerald-700 hover:bg-emerald-50 disabled:opacity-50"
        :disabled="loadingChampPlayers"
        @click="fetchStagePlayers"
      >
        {{ loadingChampPlayers ? "获取中..." : "在选人阶段获取 10 人战绩" }}
      </button>
    </div>

    <div v-if="err" class="mb-3 text-sm text-red-600">错误：{{ err }}</div>

    <div v-if="selfCheck" class="border border-slate-200 rounded p-3 text-xs space-y-1">
      <div class="font-semibold mb-1">大厅自检结果</div>
      <div class="text-slate-500 mb-1">{{ selfCheck.base_detail }}</div>
      <table class="w-full text-left text-[11px]">
        <thead>
          <tr class="text-slate-500">
            <th class="py-1 pr-2">路径</th>
            <th class="py-1 pr-2">状态码</th>
            <th class="py-1 pr-2">OK</th>
            <th class="py-1">错误</th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="p in selfCheck.probes"
            :key="p.path"
            class="border-t border-slate-100"
          >
            <td class="py-1 pr-2">{{ p.path }}</td>
            <td class="py-1 pr-2">{{ p.status ?? "-" }}</td>
            <td class="py-1 pr-2">
              <span :class="p.ok ? 'text-emerald-600' : 'text-red-600'">
                {{ p.ok ? "YES" : "NO" }}
              </span>
            </td>
            <td class="py-1 text-slate-500 truncate max-w-[260px]">{{ p.error ?? "" }}</td>
          </tr>
        </tbody>
      </table>
    </div>

    <div v-if="currentPlayerLines.length || currentPlayerErr" class="border border-blue-200 rounded p-3 text-xs space-y-1 bg-blue-50/40">
      <div class="font-semibold mb-1">Current Player 输出</div>
      <div v-if="currentPlayerErr" class="text-red-600">{{ currentPlayerErr }}</div>
      <div
        v-for="(line, idx) in currentPlayerLines"
        :key="`current-${idx}`"
        class="text-slate-700 break-all"
      >
        {{ line }}
      </div>
    </div>

    <div v-if="loading" class="text-xs text-slate-500">状态刷新中...</div>

    <div v-if="champError" class="text-sm text-red-600">错误：{{ champError }}</div>

    <div v-if="stagePlayerLines.length" class="border border-emerald-200 rounded p-3 text-xs space-y-1 bg-emerald-50/30">
      <div class="font-semibold mb-1">阶段玩家输出</div>
      <div
        v-for="(line, idx) in stagePlayerLines"
        :key="`stage-${idx}`"
        class="text-slate-700 break-all"
      >
        {{ line }}
      </div>
    </div>
  </div>
</template>
