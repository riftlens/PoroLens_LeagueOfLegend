<script setup lang="ts">
import TagPill from "./TagPill.vue";
import type { SummonerSnapshot } from "../types/model";

defineProps<{ s: SummonerSnapshot }>();
const pct = (v?: number | null) => (v == null ? "—" : `${Math.round(v * 100)}%`);
</script>

<template>
  <div class="rounded-xl border p-3 bg-white shadow-sm">
    <div class="flex items-center justify-between">
      <div class="font-semibold">{{ s.name }}</div>
      <div class="text-sm text-slate-600">近20胜率：{{ pct(s.recent20_winrate) }}</div>
    </div>

    <div class="mt-2 flex flex-wrap gap-2">
      <TagPill v-for="t in s.tags" :key="t.id" :tag="t" />
    </div>
  </div>
</template>
