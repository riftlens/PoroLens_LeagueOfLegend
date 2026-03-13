<script setup lang="ts">
import type { Tag } from "../types/model";

defineProps<{ tag: Tag }>();

const cls = (s: Tag["severity"]) => {
  if (s === "good") return "bg-green-50 text-green-700 border-green-200";
  if (s === "warn") return "bg-amber-50 text-amber-700 border-amber-200";
  return "bg-slate-50 text-slate-700 border-slate-200";
};
</script>

<template>
  <span
    class="inline-flex items-center px-2 py-1 text-xs border rounded-full cursor-default"
    :class="cls(tag.severity)"
    :title="tag.explain"
  >
    {{ tag.title }}
  </span>
</template>
