<script setup lang="ts">
import { onMounted, ref } from 'vue'
import * as api from '../api'
import type { Category, ConflictRecord, Directory, Task } from '../types'

const props = defineProps<{ categories: Category[]; directories: Directory[] }>()
const emit = defineEmits<{
  (e: 'changed'): void
  (e: 'close'): void
}>()

const conflicts = ref<ConflictRecord[]>([])
const loading = ref(true)
const errorMsg = ref('')
const busy = ref(false)

/** 每条冲突的字段选择：selection[conflictId][fieldKey] = 'local' | 'remote' */
const selection = ref<Record<string, Record<string, 'local' | 'remote'>>>({})

interface FieldDef {
  key: string
  label: string
}

/** 参与逐字段合并的字段（其余字段跟随所选侧的整份快照） */
const FIELDS: FieldDef[] = [
  { key: 'name', label: '名称' },
  { key: 'description', label: '描述' },
  { key: 'status', label: '状态' },
  { key: 'priority', label: '优先级' },
  { key: 'due_date', label: '到期日期' },
  { key: 'due_time', label: '到期时间' },
  { key: 'remind_enabled', label: '提醒' },
  { key: 'remind_before', label: '提前提醒' },
  { key: 'category_id', label: '分类' },
  { key: 'directory_id', label: '目录' },
  { key: 'tags', label: '标签' },
  { key: 'subtasks', label: '子任务' },
  { key: 'attachments', label: '附件' },
]

function asRec(v: Task | Record<string, unknown>): Record<string, unknown> {
  return v as Record<string, unknown>
}

/** LWW 生效侧（整任务 updated_at 较新者），作为字段默认选择 */
function winnerSide(c: ConflictRecord): 'local' | 'remote' {
  const l = String(asRec(c.local).updated_at ?? '')
  const r = String(asRec(c.remote).updated_at ?? '')
  return r >= l ? 'remote' : 'local'
}

function initSelection(c: ConflictRecord) {
  const side = winnerSide(c)
  const m: Record<string, 'local' | 'remote'> = {}
  for (const f of FIELDS) m[f.key] = side
  selection.value[c.id] = m
}

async function load() {
  loading.value = true
  errorMsg.value = ''
  try {
    conflicts.value = await api.listConflicts()
    for (const c of conflicts.value) initSelection(c)
  } catch (e) {
    errorMsg.value = String(e)
  } finally {
    loading.value = false
  }
}

onMounted(load)

function valueOf(c: ConflictRecord, side: 'local' | 'remote', key: string): unknown {
  return asRec(side === 'local' ? c.local : c.remote)[key]
}

function isSame(key: string, c: ConflictRecord): boolean {
  return JSON.stringify(valueOf(c, 'local', key)) === JSON.stringify(valueOf(c, 'remote', key))
}

function conflictName(c: ConflictRecord): string {
  return String(asRec(c.local).name ?? asRec(c.remote).name ?? '(未命名)')
}

function fmtTs(ts: unknown): string {
  const s = String(ts ?? '')
  return s ? s.slice(0, 19).replace('T', ' ') : '—'
}

const STATUS_LABEL: Record<string, string> = { todo: '待办', doing: '进行中', done: '已完成', expired: '已过期' }
const PRIORITY_LABEL: Record<string, string> = { low: '低', medium: '中', high: '高' }

function fmtVal(key: string, v: unknown): string {
  if (v === null || v === undefined || v === '') return '—'
  switch (key) {
    case 'description':
      return String(v).length > 80 ? `${String(v).slice(0, 80)}…` : String(v)
    case 'status':
      return STATUS_LABEL[String(v)] ?? String(v)
    case 'priority':
      return PRIORITY_LABEL[String(v)] ?? String(v)
    case 'remind_enabled':
      return v ? '开启' : '关闭'
    case 'remind_before':
      return `${v} 分钟`
    case 'category_id': {
      const c = props.categories.find((x) => x.id === v)
      return c ? `${c.icon ? c.icon + ' ' : ''}${c.name}` : '—'
    }
    case 'directory_id': {
      const d = props.directories.find((x) => x.id === v)
      return d?.name ?? '—'
    }
    case 'tags': {
      const arr = v as unknown[]
      return arr.length ? arr.map(String).join('、') : '—'
    }
    case 'subtasks': {
      const arr = v as { done?: boolean }[]
      const done = arr.filter((s) => s.done).length
      return `${arr.length} 项（完成 ${done}）`
    }
    case 'attachments': {
      const arr = v as unknown[]
      return `${arr.length} 个`
    }
    default:
      return String(v)
  }
}

/** 按字段选择合成合并后的任务：以云端快照为基底，选中"本地"的字段用本地值覆盖 */
function mergedTask(c: ConflictRecord): Task {
  const base = { ...asRec(c.remote) } as Record<string, unknown>
  const sel = selection.value[c.id] ?? {}
  for (const f of FIELDS) {
    if (sel[f.key] === 'local' && !isSame(f.key, c)) {
      base[f.key] = valueOf(c, 'local', f.key)
    }
  }
  return base as unknown as Task
}

async function resolve(c: ConflictRecord, resolution: 'local' | 'remote' | 'merged') {
  busy.value = true
  errorMsg.value = ''
  try {
    await api.resolveConflict(c.id, resolution, resolution === 'merged' ? mergedTask(c) : undefined)
    await load()
    emit('changed')
  } catch (e) {
    errorMsg.value = String(e)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="mask" @click.self="emit('close')">
    <div class="panel">
      <header>
        <h3>同步冲突</h3>
        <span class="count">{{ conflicts.length }} 条</span>
        <span class="spacer"></span>
        <button class="ghost" @click="emit('close')">✕</button>
      </header>

      <div class="hint">
        多端同时修改了同一条任务。系统已按"较新者生效"，本地被覆盖前的版本留在这里——可整份保留，或逐字段挑选合并。
      </div>

      <div v-if="loading" class="empty">加载中…</div>
      <div v-else-if="!conflicts.length" class="empty">没有待处理的冲突 🎉</div>
      <div v-else class="list">
        <div v-for="c in conflicts" :key="c.id" class="card">
          <div class="card-head">
            <span class="name" :title="conflictName(c)">{{ conflictName(c) }}</span>
            <span class="spacer"></span>
            <button :disabled="busy" @click="resolve(c, 'local')">保留本地</button>
            <button :disabled="busy" @click="resolve(c, 'remote')">保留云端</button>
            <button class="primary" :disabled="busy" @click="resolve(c, 'merged')">保存合并</button>
          </div>
          <div class="times">
            本地更新于 {{ fmtTs(asRec(c.local).updated_at) }} · 云端更新于 {{ fmtTs(asRec(c.remote).updated_at) }}
          </div>
          <table class="diff">
            <thead>
              <tr>
                <th class="f">字段</th>
                <th>本地版本</th>
                <th>云端版本</th>
                <th class="pick">采用</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="f in FIELDS" :key="f.key" :class="{ same: isSame(f.key, c) }">
                <td class="f">{{ f.label }}</td>
                <td class="val" :title="fmtVal(f.key, valueOf(c, 'local', f.key))">
                  {{ fmtVal(f.key, valueOf(c, 'local', f.key)) }}
                </td>
                <td class="val" :title="fmtVal(f.key, valueOf(c, 'remote', f.key))">
                  {{ fmtVal(f.key, valueOf(c, 'remote', f.key)) }}
                </td>
                <td class="pick">
                  <span v-if="isSame(f.key, c)" class="same-tag">相同</span>
                  <span v-else class="sides">
                    <button
                      class="side"
                      :class="{ on: selection[c.id]?.[f.key] === 'local' }"
                      @click="selection[c.id]![f.key] = 'local'"
                    >本地</button>
                    <button
                      class="side"
                      :class="{ on: selection[c.id]?.[f.key] === 'remote' }"
                      @click="selection[c.id]![f.key] = 'remote'"
                    >云端</button>
                  </span>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>

      <div v-if="errorMsg" class="error">{{ errorMsg }}</div>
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
  width: 760px;
  max-width: 94vw;
  max-height: 82vh;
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

.hint {
  font-size: 12px;
  color: var(--text-dim);
  margin: 8px 0 12px;
}

.list {
  flex: 1;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.card {
  border: 1px solid var(--border);
  border-radius: 10px;
  padding: 10px 12px;
}

.card-head {
  display: flex;
  align-items: center;
  gap: 8px;
}

.card-head .name {
  font-size: 13px;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.card-head button {
  padding: 3px 10px;
  font-size: 12px;
}

.card-head button.primary {
  background: var(--accent);
  border-color: var(--accent);
  color: #fff;
}

.times {
  font-size: 11px;
  color: var(--text-dim);
  margin: 4px 0 8px;
}

.diff {
  width: 100%;
  border-collapse: collapse;
  font-size: 12px;
}

.diff th {
  text-align: left;
  font-weight: 600;
  color: var(--text-dim);
  padding: 4px 6px;
  border-bottom: 1px solid var(--border);
}

.diff td {
  padding: 4px 6px;
  border-bottom: 1px dashed var(--border);
  vertical-align: top;
}

.diff tr.same .val {
  color: var(--text-dim);
  opacity: 0.7;
}

.diff .f {
  width: 72px;
  color: var(--text-dim);
  white-space: nowrap;
}

.diff .pick {
  width: 110px;
  white-space: nowrap;
}

.diff .val {
  max-width: 240px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.same-tag {
  font-size: 11px;
  color: var(--text-dim);
}

.sides {
  display: inline-flex;
  gap: 4px;
}

.side {
  padding: 1px 8px;
  font-size: 11px;
  border-radius: 999px;
}

.side.on {
  background: var(--accent);
  border-color: var(--accent);
  color: #fff;
}

.empty {
  text-align: center;
  color: var(--text-dim);
  padding: 36px 0;
  font-size: 13px;
}

.error {
  color: var(--danger);
  font-size: 12px;
  margin-top: 8px;
}
</style>
