<script setup lang="ts">
import { ref } from 'vue'
import * as api from '../api'
import type { ParsedTask } from '../types'

const emit = defineEmits<{
  (e: 'parsed', data: ParsedTask): void
  (e: 'close'): void
}>()

const text = ref('')
const busy = ref(false)
const errorMsg = ref('')

const SAMPLE = `主题：产品评审会
腾讯会议：123-456-789
会议时间：2026-12-05 14:00-15:30
https://meeting.tencent.com/dm/abcdef`

async function doParse() {
  if (!text.value.trim()) return
  busy.value = true
  errorMsg.value = ''
  try {
    const data = await api.parseTaskText(text.value)
    if (!data.name) {
      errorMsg.value = '未能识别出任务名称，请检查文本'
      return
    }
    emit('parsed', data)
    emit('close')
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
        <h3>粘贴文本，智能解析</h3>
        <button class="ghost" @click="emit('close')">✕</button>
      </header>
      <div class="hint">支持会议邀请（腾讯会议等）、含日期时间的日程。自动提取：名称 / 分类 / 会议号 / 到期时间。</div>
      <textarea v-model="text" rows="9" :placeholder="SAMPLE"></textarea>
      <div v-if="errorMsg" class="error">{{ errorMsg }}</div>
      <footer>
        <button class="ghost" @click="text = SAMPLE">填入示例</button>
        <span class="spacer"></span>
        <button @click="emit('close')">取消</button>
        <button class="primary" :disabled="busy || !text.trim()" @click="doParse">
          {{ busy ? '解析中…' : '解析' }}
        </button>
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
  z-index: 80;
}

.panel {
  width: 560px;
  max-width: 94vw;
  background: var(--panel);
  border-radius: 14px;
  padding: 18px 20px;
  box-shadow: 0 20px 60px rgba(0, 0, 0, 0.3);
  display: flex;
  flex-direction: column;
  gap: 10px;
}

header {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

header h3 {
  margin: 0;
  font-size: 16px;
}

.hint {
  font-size: 12px;
  color: var(--text-dim);
}

textarea {
  width: 100%;
  resize: vertical;
  line-height: 1.5;
  font-size: 13px;
}

.error {
  color: var(--danger);
  font-size: 12px;
}

footer {
  display: flex;
  align-items: center;
  gap: 10px;
}

.spacer {
  flex: 1;
}

.ghost {
  border: none;
  background: transparent;
  color: var(--text-dim);
  padding: 4px 8px;
}

.ghost:hover {
  color: var(--accent);
  background: transparent;
}
</style>