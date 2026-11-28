<script setup lang="ts">
import { computed, ref } from 'vue'
import type { Directory } from '../types'

const props = defineProps<{
  directories: Directory[]
  selectedId: string | null
}>()

const emit = defineEmits<{
  (e: 'select', id: string | null): void
  (e: 'create', payload: { parentId: string | null; name: string }): void
  (e: 'rename', dir: Directory): void
  (e: 'remove', dir: Directory): void
}>()

const collapsed = ref<Set<string>>(new Set())

interface FlatNode {
  dir: Directory
  depth: number
  hasChildren: boolean
}

const flat = computed<FlatNode[]>(() => {
  const byParent = new Map<string | null, Directory[]>()
  for (const d of props.directories) {
    const key = d.parent_id ?? null
    if (!byParent.has(key)) byParent.set(key, [])
    byParent.get(key)!.push(d)
  }
  for (const list of byParent.values()) list.sort((a, b) => (a.sort_order ?? 0) - (b.sort_order ?? 0))

  const out: FlatNode[] = []
  const walk = (parentId: string | null, depth: number) => {
    for (const dir of byParent.get(parentId) ?? []) {
      const children = byParent.get(dir.id) ?? []
      out.push({ dir, depth, hasChildren: children.length > 0 })
      if (children.length && !collapsed.value.has(dir.id)) walk(dir.id, depth + 1)
    }
  }
  walk(null, 0)
  return out
})

function toggle(id: string) {
  const s = new Set(collapsed.value)
  s.has(id) ? s.delete(id) : s.add(id)
  collapsed.value = s
}

const creating = ref(false)
const pendingParent = ref<string | null>(null)
const newName = ref('')

function startCreate(parentId: string | null = null) {
  creating.value = true
  pendingParent.value = parentId
  newName.value = ''
  if (parentId) collapsed.value.delete(parentId)
}

function confirmCreate() {
  const name = newName.value.trim()
  if (name) emit('create', { parentId: pendingParent.value, name })
  creating.value = false
}
</script>

<template>
  <aside class="tree">
    <div class="head">
      <span>目录</span>
      <button class="icon" title="新建顶层目录" @click="startCreate(null)">＋</button>
    </div>

    <div
      class="node all"
      :class="{ active: selectedId === null }"
      @click="emit('select', null)"
    >
      全部任务
    </div>

    <div
      v-for="node in flat"
      :key="node.dir.id"
      class="node"
      :class="{ active: selectedId === node.dir.id }"
      :style="{ paddingLeft: 12 + node.depth * 16 + 'px' }"
      @click="emit('select', node.dir.id)"
    >
      <span
        v-if="node.hasChildren"
        class="caret"
        @click.stop="toggle(node.dir.id)"
      >{{ collapsed.has(node.dir.id) ? '▸' : '▾' }}</span>
      <span v-else class="caret placeholder"></span>
      <span class="dot" :style="{ background: node.dir.color || 'transparent' }"></span>
      <span class="label">{{ node.dir.name }}</span>
      <span class="ops" @click.stop>
        <button class="icon" title="新建子目录" @click="startCreate(node.dir.id)">＋</button>
        <button class="icon" title="重命名" @click="emit('rename', node.dir)">✎</button>
        <button class="icon danger" title="删除" @click="emit('remove', node.dir)">✕</button>
      </span>
    </div>

    <div v-if="creating" class="create-row">
      <input
        v-model="newName"
        placeholder="新目录名，回车确定"
        autofocus
        @keydown.enter="confirmCreate"
        @keydown.esc="creating = false"
      />
    </div>
  </aside>
</template>

<style scoped>
.tree {
  width: 230px;
  flex-shrink: 0;
  padding: 12px 10px;
  border-right: 1px solid var(--border);
  overflow-y: auto;
}

.head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  font-size: 12px;
  color: var(--text-dim);
  padding: 0 6px 8px;
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

.node {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 7px 8px;
  border-radius: 8px;
  cursor: pointer;
  user-select: none;
}

.node:hover {
  background: var(--accent-soft);
}

.node.active {
  background: var(--accent-soft);
  color: var(--accent);
  font-weight: 600;
}

.node.all {
  padding-left: 12px;
}

.caret {
  width: 12px;
  font-size: 10px;
  color: var(--text-dim);
  cursor: pointer;
}

.caret.placeholder {
  cursor: default;
}

.dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  flex-shrink: 0;
}

.label {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.ops {
  display: none;
  gap: 2px;
}

.node:hover .ops {
  display: flex;
}

.icon {
  border: none;
  background: transparent;
  padding: 0 4px;
  color: var(--text-dim);
  border-radius: 4px;
  line-height: 1;
}

.icon:hover {
  color: var(--accent);
  background: transparent;
}

.icon.danger:hover {
  color: var(--danger);
}

.create-row {
  padding: 6px;
}

.create-row input {
  width: 100%;
  padding: 5px 8px;
  font-size: 13px;
}
</style>