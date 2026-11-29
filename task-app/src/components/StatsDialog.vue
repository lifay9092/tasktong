<script setup lang="ts">
import { computed } from 'vue'
import type { Category, Task } from '../types'

const props = defineProps<{
  tasks: Task[]
  categories: Category[]
}>()

defineEmits<{ (e: 'close'): void }>()

const catMap = computed(() => {
  const m = new Map<string, Category>()
  for (const c of props.categories) m.set(c.id, c)
  return m
})

const todayStr = new Date().toISOString().slice(0, 10)

// ---------- 总览 ----------
const total = computed(() => props.tasks.length)
const doneCount = computed(() => props.tasks.filter((t) => t.status === 'done').length)
const doingCount = computed(() => props.tasks.filter((t) => t.status === 'doing').length)
const todoCount = computed(() => props.tasks.filter((t) => (t.status ?? 'todo') === 'todo').length)
const overdueCount = computed(
  () => props.tasks.filter((t) => t.due_date && t.due_date < todayStr && t.status !== 'done').length,
)

const doneRate = computed(() => (total.value ? Math.round((doneCount.value / total.value) * 100) : 0))

// ---------- 分类占比 ----------
const catShares = computed(() => {
  const counts = new Map<string, { name: string; color: string; count: number }>()
  for (const t of props.tasks) {
    const key = t.category_id ?? '__none__'
    const cat = t.category_id ? catMap.value.get(t.category_id) : null
    const entry = counts.get(key) ?? {
      name: cat ? `${cat.icon ? cat.icon + ' ' : ''}${cat.name}` : '未分类',
      color: cat?.color || '#8b93a3',
      count: 0,
    }
    entry.count++
    counts.set(key, entry)
  }
  const list = [...counts.values()].sort((a, b) => b.count - a.count)
  const max = Math.max(1, ...list.map((x) => x.count))
  return list.map((x) => ({ ...x, pct: Math.round((x.count / max) * 100) }))
})

// ---------- 近 14 天趋势（新建 / 完成） ----------
interface DayPoint {
  label: string
  created: number
  completed: number
}

const trend = computed<DayPoint[]>(() => {
  const days: DayPoint[] = []
  const createdMap = new Map<string, number>()
  const completedMap = new Map<string, number>()
  for (const t of props.tasks) {
    if (t.created_at) {
      const d = new Date(t.created_at)
      if (!Number.isNaN(d.getTime())) {
        const key = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
        createdMap.set(key, (createdMap.get(key) ?? 0) + 1)
      }
    }
    if (t.completed_at) {
      const d = new Date(t.completed_at)
      if (!Number.isNaN(d.getTime())) {
        const key = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
        completedMap.set(key, (completedMap.get(key) ?? 0) + 1)
      }
    }
  }
  const now = new Date()
  for (let i = 13; i >= 0; i--) {
    const d = new Date(now)
    d.setDate(now.getDate() - i)
    const key = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
    days.push({
      label: `${d.getMonth() + 1}/${d.getDate()}`,
      created: createdMap.get(key) ?? 0,
      completed: completedMap.get(key) ?? 0,
    })
  }
  return days
})

const trendMax = computed(() => Math.max(1, ...trend.value.map((d) => Math.max(d.created, d.completed))))

// ---------- 优先级分布 ----------
const priCounts = computed(() => {
  const m = { high: 0, medium: 0, low: 0 }
  for (const t of props.tasks) {
    const p = (t.priority ?? 'medium') as keyof typeof m
    m[p]++
  }
  return [
    { label: '高', color: '#EF4444', count: m.high },
    { label: '中', color: '#6B7280', count: m.medium },
    { label: '低', color: '#10B981', count: m.low },
  ]
})

const priMax = computed(() => Math.max(1, ...priCounts.value.map((p) => p.count)))
</script>

<template>
  <div class="mask" @click.self="$emit('close')">
    <div class="panel">
      <header>
        <h3>数据统计</h3>
        <span class="count">共 {{ total }} 条任务</span>
        <span class="spacer"></span>
        <button class="ghost" @click="$emit('close')">✕</button>
      </header>

      <div class="content">
        <!-- 总览 -->
        <section class="cards">
          <div class="card">
            <div class="num">{{ total }}</div>
            <div class="lbl">全部</div>
          </div>
          <div class="card ok">
            <div class="num">{{ doneCount }}</div>
            <div class="lbl">已完成</div>
          </div>
          <div class="card doing">
            <div class="num">{{ doingCount }}</div>
            <div class="lbl">进行中</div>
          </div>
          <div class="card">
            <div class="num">{{ todoCount }}</div>
            <div class="lbl">待办</div>
          </div>
          <div class="card danger" :class="{ zero: !overdueCount }">
            <div class="num">{{ overdueCount }}</div>
            <div class="lbl">已逾期</div>
          </div>
        </section>

        <!-- 完成率 -->
        <section>
          <h4>完成率 {{ doneRate }}%</h4>
          <div class="rate-track">
            <div class="rate-fill" :style="{ width: doneRate + '%' }"></div>
          </div>
        </section>

        <!-- 近 14 天趋势 -->
        <section>
          <h4>近 14 天趋势 <span class="legend"><i class="sw create"></i>新建 <i class="sw finish"></i>完成</span></h4>
          <div class="trend">
            <div v-for="d in trend" :key="d.label" class="trend-col" :title="`${d.label}：新建 ${d.created} · 完成 ${d.completed}`">
              <div class="bars">
                <div class="bar create" :style="{ height: (d.created / trendMax) * 100 + '%' }"></div>
                <div class="bar finish" :style="{ height: (d.completed / trendMax) * 100 + '%' }"></div>
              </div>
              <div class="trend-lbl">{{ d.label }}</div>
            </div>
          </div>
        </section>

        <!-- 分类占比 -->
        <section>
          <h4>分类占比</h4>
          <div v-if="!catShares.length" class="empty-line">暂无数据</div>
          <div v-for="s in catShares" :key="s.name" class="share-row">
            <span class="share-name" :title="s.name">{{ s.name }}</span>
            <div class="share-track">
              <div class="share-fill" :style="{ width: s.pct + '%', background: s.color }"></div>
            </div>
            <span class="share-count">{{ s.count }}</span>
          </div>
        </section>

        <!-- 优先级分布 -->
        <section>
          <h4>优先级分布</h4>
          <div class="share-row" v-for="p in priCounts" :key="p.label">
            <span class="share-name">{{ p.label }}</span>
            <div class="share-track">
              <div class="share-fill" :style="{ width: (p.count / priMax) * 100 + '%', background: p.color }"></div>
            </div>
            <span class="share-count">{{ p.count }}</span>
          </div>
        </section>
      </div>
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
  z-index: 70;
}

.panel {
  width: 560px;
  max-width: 94vw;
  max-height: 84vh;
  display: flex;
  flex-direction: column;
  background: var(--panel);
  border-radius: 14px;
  padding: 18px 20px;
  box-shadow: 0 20px 60px rgba(0, 0, 0, 0.3);
}

header {
  display: flex;
  align-items: center;
  gap: 8px;
}

header h3 {
  margin: 0;
  font-size: 16px;
}

.count {
  font-size: 12px;
  color: var(--text-dim);
}

.spacer {
  flex: 1;
}

.ghost {
  border: none;
  background: transparent;
  color: var(--text-dim);
  padding: 3px 8px;
}

.ghost:hover {
  color: var(--accent);
  background: transparent;
}

.content {
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding-top: 6px;
}

section h4 {
  margin: 0 0 8px;
  font-size: 13px;
  color: var(--text-dim);
}

/* 总览卡片 */
.cards {
  display: grid;
  grid-template-columns: repeat(5, 1fr);
  gap: 8px;
}

.card {
  border: 1px solid var(--border);
  border-radius: 10px;
  text-align: center;
  padding: 10px 4px;
}

.card .num {
  font-size: 20px;
  font-weight: 700;
}

.card .lbl {
  font-size: 11px;
  color: var(--text-dim);
  margin-top: 2px;
}

.card.ok .num {
  color: #10b981;
}

.card.doing .num {
  color: var(--accent);
}

.card.danger .num {
  color: var(--danger);
}

.card.danger.zero .num {
  color: var(--text-dim);
}

/* 完成率 */
.rate-track {
  height: 10px;
  background: rgba(128, 128, 128, 0.15);
  border-radius: 999px;
  overflow: hidden;
}

.rate-fill {
  height: 100%;
  background: linear-gradient(90deg, var(--accent), #10b981);
  border-radius: 999px;
  transition: width 0.3s;
}

/* 趋势图 */
.legend {
  font-size: 11px;
  font-weight: 400;
  margin-left: 8px;
}

.sw {
  display: inline-block;
  width: 8px;
  height: 8px;
  border-radius: 2px;
  margin-right: 3px;
}

.sw.create {
  background: var(--accent);
}

.sw.finish {
  background: #10b981;
}

.trend {
  display: flex;
  gap: 4px;
  align-items: stretch;
  height: 110px;
}

.trend-col {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.bars {
  flex: 1;
  display: flex;
  align-items: flex-end;
  justify-content: center;
  gap: 2px;
}

.bar {
  width: 8px;
  border-radius: 2px 2px 0 0;
  min-height: 2px;
}

.bar.create {
  background: var(--accent);
}

.bar.finish {
  background: #10b981;
}

.trend-lbl {
  font-size: 9px;
  color: var(--text-dim);
  text-align: center;
  margin-top: 3px;
  transform: scale(0.9);
  white-space: nowrap;
}

/* 占比条 */
.share-row {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 6px;
}

.share-name {
  width: 90px;
  font-size: 12px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  text-align: right;
}

.share-track {
  flex: 1;
  height: 8px;
  background: rgba(128, 128, 128, 0.15);
  border-radius: 999px;
  overflow: hidden;
}

.share-fill {
  height: 100%;
  border-radius: 999px;
  min-width: 2px;
}

.share-count {
  width: 34px;
  font-size: 12px;
  color: var(--text-dim);
  text-align: right;
}

.empty-line {
  font-size: 12px;
  color: var(--text-dim);
  padding: 6px 0;
}
</style>
