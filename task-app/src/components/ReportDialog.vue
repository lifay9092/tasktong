<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import * as api from '../api'
import type { Category, ReportDay, ReportResponse } from '../types'

const props = defineProps<{ categories: Category[] }>()
const emit = defineEmits<{
  (e: 'close'): void
  (e: 'open-task', id: string): void
}>()

type Period = 'this-week' | 'last-week' | 'this-month' | 'last-month' | 'custom'

const period = ref<Period>('this-week')
const customStart = ref('')
const customEnd = ref('')
const categoryId = ref('')
const keyword = ref('')
const actionFilter = ref('')
const data = ref<ReportResponse | null>(null)
const busy = ref(false)
const errorMsg = ref('')
const copied = ref('')
/** 当前选中的日期（点击每日柱状条高亮并滚动定位） */
const activeDate = ref('')

function fmtDate(d: Date): string {
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
}
function mondayOf(d: Date): Date {
  const x = new Date(d.getFullYear(), d.getMonth(), d.getDate())
  const wd = (x.getDay() + 6) % 7 // 周一=0
  x.setDate(x.getDate() - wd)
  return x
}
function addDays(d: Date, n: number): Date {
  const x = new Date(d)
  x.setDate(x.getDate() + n)
  return x
}

const range = computed(() => {
  const now = new Date()
  const mon = mondayOf(now)
  switch (period.value) {
    case 'this-week':
      return { start: fmtDate(mon), end: fmtDate(addDays(mon, 6)) }
    case 'last-week':
      return { start: fmtDate(addDays(mon, -7)), end: fmtDate(addDays(mon, -1)) }
    case 'this-month':
      return {
        start: fmtDate(new Date(now.getFullYear(), now.getMonth(), 1)),
        end: fmtDate(new Date(now.getFullYear(), now.getMonth() + 1, 0)),
      }
    case 'last-month':
      return {
        start: fmtDate(new Date(now.getFullYear(), now.getMonth() - 1, 1)),
        end: fmtDate(new Date(now.getFullYear(), now.getMonth(), 0)),
      }
    default:
      return { start: customStart.value, end: customEnd.value }
  }
})

const catMap = computed(() => {
  const m = new Map<string, Category>()
  for (const c of props.categories) m.set(c.id, c)
  return m
})

const ACTION_LABEL: Record<string, string> = {
  created: '新建',
  updated: '修改',
  completed: '完成',
  deleted: '删除',
  restored: '恢复',
}
const WEEKDAY = ['周日', '周一', '周二', '周三', '周四', '周五', '周六']

function dayLabel(dateStr: string): string {
  const [y, m, d] = dateStr.split('-').map(Number)
  const dt = new Date(y, m - 1, d)
  return `${m}月${d}日 ${WEEKDAY[dt.getDay()]}`
}
function timeOf(ts: string): string {
  const d = new Date(ts)
  if (Number.isNaN(d.getTime())) return ''
  return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`
}
function catName(id?: string | null): string {
  if (!id) return ''
  return catMap.value.get(id)?.name ?? ''
}

async function load() {
  const { start, end } = range.value
  if (!start || !end) return
  errorMsg.value = ''
  busy.value = true
  try {
    data.value = await api.getReportLogs({
      start_date: start,
      end_date: end,
      category_id: categoryId.value || null,
      keyword: keyword.value.trim() || null,
    })
  } catch (e) {
    errorMsg.value = String(e)
  } finally {
    busy.value = false
  }
}

function setPeriod(p: Period) {
  period.value = p
  if (p === 'custom' && !customStart.value) {
    const now = new Date()
    customStart.value = fmtDate(new Date(now.getFullYear(), now.getMonth(), 1))
    customEnd.value = fmtDate(now)
  }
  void load()
}

/** 按动作类型过滤后的每日列表 */
const filteredDays = computed<ReportDay[]>(() => {
  if (!data.value) return []
  if (!actionFilter.value) return data.value.days
  return data.value.days
    .map((d) => ({ ...d, items: d.items.filter((i) => i.action === actionFilter.value) }))
    .filter((d) => d.items.length > 0)
})

const barMax = computed(() =>
  Math.max(1, ...filteredDays.value.map((d) => d.created + d.updated + d.completed + d.deleted)),
)

/** 聚合预览：按天生成可抄进周报/月报的文字 */
function buildText(markdown: boolean): string {
  const { start, end } = range.value
  const title = `【${period.value.includes('month') ? '月报' : '周报'} ${start} ~ ${end}】`
  const lines: string[] = markdown ? [`## ${title}`, ''] : [title]
  for (const day of filteredDays.value) {
    const groups: Record<string, string[]> = { created: [], updated: [], completed: [], deleted: [] }
    for (const it of day.items) {
      const label = it.task_name + (it.changes.length ? `（${it.changes.join('、')}）` : '')
      if (!groups[it.action]?.includes(label)) groups[it.action].push(label)
    }
    const parts: string[] = []
    for (const key of ['created', 'updated', 'completed', 'deleted']) {
      if (groups[key].length) parts.push(`${ACTION_LABEL[key]} ${groups[key].join('、')}`)
    }
    lines.push(markdown ? `- **${dayLabel(day.date)}**：${parts.join('；')}` : `${dayLabel(day.date)}：${parts.join('；')}`)
  }
  return lines.join('\n')
}

async function copyText(markdown: boolean) {
  const text = buildText(markdown)
  try {
    await navigator.clipboard.writeText(text)
    copied.value = markdown ? '已复制 Markdown' : '已复制周报文本'
  } catch {
    copied.value = '复制失败，请手动选择文本'
  }
  window.setTimeout(() => (copied.value = ''), 2000)
}

function exportMd() {
  const text = buildText(true)
  const blob = new Blob([text], { type: 'text/markdown;charset=utf-8' })
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = `任务通_${period.value.includes('month') ? '月报' : '周报'}_${range.value.start}_${range.value.end}.md`
  a.click()
  URL.revokeObjectURL(url)
}

function jumpTo(date: string) {
  activeDate.value = date
  const el = document.getElementById(`report-day-${date}`)
  el?.scrollIntoView({ behavior: 'smooth', block: 'start' })
}

watch([categoryId, keyword], () => {
  // 关键字输入做简单防抖
  window.clearTimeout(searchTimer)
  searchTimer = window.setTimeout(() => void load(), 250)
})

let searchTimer: number | undefined
onMounted(() => void load())
</script>

<template>
  <div class="mask" @click.self="emit('close')">
    <div class="panel">
      <header>
        <h3>周报 / 月报日志</h3>
        <span class="hint-top">按天回顾新建与修改，一键生成汇报内容</span>
        <span class="spacer"></span>
        <button class="ghost" @click="emit('close')">✕</button>
      </header>

      <!-- 周期与筛选 -->
      <div class="toolbar">
        <div class="periods">
          <button :class="{ on: period === 'this-week' }" @click="setPeriod('this-week')">本周</button>
          <button :class="{ on: period === 'last-week' }" @click="setPeriod('last-week')">上周</button>
          <button :class="{ on: period === 'this-month' }" @click="setPeriod('this-month')">本月</button>
          <button :class="{ on: period === 'last-month' }" @click="setPeriod('last-month')">上月</button>
          <button :class="{ on: period === 'custom' }" @click="setPeriod('custom')">自定义</button>
        </div>
        <template v-if="period === 'custom'">
          <input v-model="customStart" type="date" @change="load" />
          <span>~</span>
          <input v-model="customEnd" type="date" @change="load" />
        </template>
        <span class="range-label">{{ range.start }} ~ {{ range.end }}</span>
      </div>

      <div class="filters">
        <select v-model="categoryId">
          <option value="">全部分类</option>
          <option v-for="c in categories" :key="c.id" :value="c.id">{{ c.name }}</option>
        </select>
        <select v-model="actionFilter">
          <option value="">全部动作</option>
          <option value="created">新建</option>
          <option value="updated">修改</option>
          <option value="completed">完成</option>
          <option value="deleted">删除</option>
        </select>
        <input v-model="keyword" placeholder="搜索任务名/描述…" />
        <span v-if="data?.source" class="source-tag" :title="data.source === 'http' ? '服务端变更记录，覆盖所有设备' : '本机缓存变更记录，仅含本机可见变更'">
          {{ data.source === 'http' ? '全端记录' : '本机记录' }}
        </span>
      </div>

      <div v-if="errorMsg" class="error">{{ errorMsg }}</div>

      <div class="content">
        <!-- 总览 -->
        <section v-if="data" class="cards">
          <div class="card"><div class="num">{{ data.totals.active_days }}</div><div class="lbl">活跃天数</div></div>
          <div class="card"><div class="num">{{ data.totals.created }}</div><div class="lbl">新建</div></div>
          <div class="card"><div class="num">{{ data.totals.updated }}</div><div class="lbl">修改</div></div>
          <div class="card ok"><div class="num">{{ data.totals.completed }}</div><div class="lbl">完成</div></div>
          <div class="card danger"><div class="num">{{ data.totals.deleted }}</div><div class="lbl">删除</div></div>
          <div class="card"><div class="num">{{ data.totals.tasks }}</div><div class="lbl">涉及任务</div></div>
        </section>

        <!-- 每日活跃概览 -->
        <section v-if="filteredDays.length">
          <h4>每日活动 <span class="sub">点击某天定位明细</span></h4>
          <div class="bars">
            <button
              v-for="d in filteredDays"
              :key="d.date"
              class="bar-col"
              :class="{ active: activeDate === d.date }"
              :title="`${dayLabel(d.date)}：新建 ${d.created} · 修改 ${d.updated} · 完成 ${d.completed} · 删除 ${d.deleted}`"
              @click="jumpTo(d.date)"
            >
              <div class="bar-stack">
                <i class="seg create" :style="{ height: (d.created / barMax) * 100 + '%' }"></i>
                <i class="seg updated" :style="{ height: (d.updated / barMax) * 100 + '%' }"></i>
                <i class="seg completed" :style="{ height: (d.completed / barMax) * 100 + '%' }"></i>
                <i class="seg deleted" :style="{ height: (d.deleted / barMax) * 100 + '%' }"></i>
              </div>
              <span class="bar-lbl">{{ d.date.slice(5) }}</span>
            </button>
          </div>
        </section>

        <!-- 明细 -->
        <section>
          <h4>每日明细</h4>
          <div v-if="busy" class="empty-line">加载中…</div>
          <div v-else-if="!filteredDays.length" class="empty-line">所选区间内暂无任务变更记录</div>
          <div
            v-for="d in filteredDays"
            :id="`report-day-${d.date}`"
            :key="d.date"
            class="day-block"
            :class="{ active: activeDate === d.date }"
          >
            <div class="day-head">
              <strong>{{ dayLabel(d.date) }}</strong>
              <span class="day-sum">新建 {{ d.created }} · 修改 {{ d.updated }} · 完成 {{ d.completed }}<template v-if="d.deleted"> · 删除 {{ d.deleted }}</template></span>
            </div>
            <div v-for="it in d.items" :key="it.id" class="item">
              <span class="time">{{ timeOf(it.timestamp) }}</span>
              <span class="action" :class="it.action">{{ ACTION_LABEL[it.action] ?? it.action }}</span>
              <button class="task-name" :title="it.task_name" @click="emit('open-task', it.entity_id)">{{ it.task_name }}</button>
              <span v-if="catName(it.category_id)" class="cat">{{ catName(it.category_id) }}</span>
              <span v-if="it.changes.length" class="diff" :title="it.changes.join('；')">{{ it.changes.join('；') }}</span>
            </div>
          </div>
        </section>

        <p v-if="data?.earliest_log_at" class="footnote">
          变更记录始于 {{ data.earliest_log_at.slice(0, 10) }}；更早的历史未在服务端留存。
        </p>
      </div>

      <footer>
        <span v-if="copied" class="copied">{{ copied }}</span>
        <span class="spacer"></span>
        <button @click="exportMd">导出 .md</button>
        <button @click="copyText(false)">复制周报文本</button>
        <button class="primary" @click="copyText(true)">复制 Markdown</button>
      </footer>
    </div>
  </div>
</template>

<style scoped>
.mask {
  position: fixed;
  inset: 0;
  background: rgba(0, 0, 0, 0.35);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 72;
}
.panel {
  width: 820px;
  max-width: 95vw;
  max-height: 88vh;
  display: flex;
  flex-direction: column;
  background: var(--panel);
  border-radius: 14px;
  padding: 16px 20px;
  box-shadow: 0 20px 60px rgba(0, 0, 0, 0.3);
}
header { display: flex; align-items: center; gap: 8px; }
header h3 { margin: 0; font-size: 16px; }
.hint-top { font-size: 12px; color: var(--text-dim); }
.spacer { flex: 1; }
.ghost { border: none; background: transparent; color: var(--text-dim); padding: 3px 8px; cursor: pointer; }
.ghost:hover { color: var(--accent); background: transparent; }

.toolbar, .filters {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  padding-top: 8px;
}
.periods { display: flex; gap: 2px; border: 1px solid var(--border); border-radius: 8px; padding: 2px; }
.periods button {
  border: none; background: transparent; color: var(--text-dim);
  font-size: 12px; padding: 4px 10px; border-radius: 6px; cursor: pointer;
}
.periods button.on { background: var(--accent-soft); color: var(--accent); font-weight: 600; }
.range-label { font-size: 12px; color: var(--text-dim); margin-left: auto; }
.filters select, .filters input, .toolbar input {
  background: transparent; color: var(--text); border: 1px solid var(--border);
  border-radius: 6px; padding: 4px 8px; font-size: 12px;
}
.filters input { flex: 1; min-width: 140px; }
.source-tag {
  font-size: 11px; padding: 2px 8px; border-radius: 999px;
  background: var(--accent-soft); color: var(--accent);
}
.error { color: var(--danger); font-size: 12px; padding-top: 6px; }

.content { overflow-y: auto; display: flex; flex-direction: column; gap: 14px; padding-top: 10px; }
.cards { display: grid; grid-template-columns: repeat(6, 1fr); gap: 8px; }
.card { border: 1px solid var(--border); border-radius: 10px; text-align: center; padding: 8px 4px; }
.card .num { font-size: 19px; font-weight: 700; }
.card .lbl { font-size: 11px; color: var(--text-dim); }
.card.ok .num { color: #10b981; }
.card.danger .num { color: var(--danger); }
section h4 { margin: 0 0 8px; font-size: 13px; color: var(--text-dim); }
.sub { font-size: 11px; font-weight: 400; margin-left: 6px; opacity: 0.75; }

.bars { display: flex; gap: 4px; align-items: stretch; height: 100px; }
.bar-col {
  flex: 1; min-width: 0; border: none; background: transparent; cursor: pointer;
  display: flex; flex-direction: column; padding: 0;
}
.bar-stack { flex: 1; display: flex; flex-direction: column; justify-content: flex-end; gap: 1px; }
.seg { display: block; border-radius: 2px 2px 0 0; min-height: 0; }
.seg.create { background: var(--accent); }
.seg.updated { background: #f59e0b; }
.seg.completed { background: #10b981; }
.seg.deleted { background: var(--danger); }
.bar-lbl { font-size: 9px; color: var(--text-dim); margin-top: 3px; white-space: nowrap; }
.bar-col.active .bar-lbl { color: var(--accent); font-weight: 700; }

.day-block { border: 1px solid var(--border); border-radius: 10px; padding: 8px 10px; margin-bottom: 8px; }
.day-block.active { border-color: var(--accent); }
.day-head { display: flex; align-items: center; gap: 10px; margin-bottom: 6px; font-size: 12px; }
.day-sum { font-size: 11px; color: var(--text-dim); }
.item { display: flex; align-items: center; gap: 8px; font-size: 12px; padding: 3px 0; }
.time { color: var(--text-dim); font-variant-numeric: tabular-nums; width: 38px; flex: none; }
.action { font-size: 11px; padding: 1px 6px; border-radius: 999px; flex: none; background: rgba(128,128,128,0.15); }
.action.created { color: var(--accent); background: var(--accent-soft); }
.action.updated { color: #f59e0b; background: rgba(245,158,11,0.14); }
.action.completed, .action.restored { color: #10b981; background: rgba(16,185,129,0.14); }
.action.deleted { color: var(--danger); background: rgba(239,68,68,0.12); }
.task-name {
  border: none; background: transparent; color: var(--text); cursor: pointer;
  padding: 0; font-size: 12px; text-align: left; max-width: 240px;
  white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
}
.task-name:hover { color: var(--accent); text-decoration: underline; }
.cat { font-size: 11px; color: var(--text-dim); flex: none; }
.diff { font-size: 11px; color: var(--text-dim); margin-left: auto; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 40%; }
.empty-line { font-size: 12px; color: var(--text-dim); padding: 12px 0; }
.footnote { font-size: 11px; color: var(--text-dim); margin: 0; }

footer { display: flex; align-items: center; gap: 8px; padding-top: 10px; }
footer button {
  border: 1px solid var(--border); background: transparent; color: var(--text);
  border-radius: 7px; padding: 5px 12px; font-size: 12px; cursor: pointer;
}
footer button:hover { background: var(--accent-soft); color: var(--accent); }
footer button.primary { background: var(--accent); color: #fff; border-color: var(--accent); }
footer button.primary:hover { opacity: 0.9; color: #fff; }
.copied { font-size: 12px; color: #10b981; }
</style>
