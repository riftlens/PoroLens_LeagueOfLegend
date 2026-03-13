const fs = require('fs');
const file = 'lcu-panel/src/ui/pages/TeamPanel.vue';
let c = fs.readFileSync(file, 'utf8');

if (!c.includes('function playerApiHint(')) {
  c = c.replace(
`function playerFetchHint(p: ChampSelectPlayerSnapshot) {
  if (p.fetch_detail && p.fetch_detail.trim().length > 0) {
    return p.fetch_detail;
  }
  if (p.recent_winrate == null) {
    return "未拿到可用战绩（可能不可见、无历史或接口返回结构差异）";
  }
  return "";
}
`,
`function playerFetchHint(p: ChampSelectPlayerSnapshot) {
  if (p.fetch_detail && p.fetch_detail.trim().length > 0) {
    return p.fetch_detail;
  }
  if (p.recent_winrate == null) {
    return "未拿到可用战绩（可能不可见、无历史或接口返回结构差异）";
  }
  return "";
}

function playerApiHint(p: ChampSelectPlayerSnapshot) {
  return p.history_api ? "战绩API：" + p.history_api : "";
}
`
  );
}

const oldHint = `<div v-if="playerFetchHint(p)" class="text-[11px] text-amber-700 px-1">
            {{ playerFetchHint(p) }}
          </div>`;
const newHint = `<div v-if="playerApiHint(p)" class="text-[11px] text-emerald-700 px-1">
            {{ playerApiHint(p) }}
          </div>
          <div v-if="playerFetchHint(p)" class="text-[11px] text-amber-700 px-1">
            {{ playerFetchHint(p) }}
          </div>`;

// replace all three occurrences
while (c.includes(oldHint)) {
  c = c.replace(oldHint, newHint);
}

fs.writeFileSync(file, c, 'utf8');
console.log('TeamPanel.vue source-api hint applied');
