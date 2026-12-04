import type { Task } from './types'

/** 生成任务 id（兼容不支持 crypto.randomUUID 的 WebView） */
function uid(): string {
  if (typeof crypto !== 'undefined' && 'randomUUID' in crypto) return crypto.randomUUID()
  return 'xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx'.replace(/[xy]/g, (c) => {
    const r = (Math.random() * 16) | 0
    return (c === 'x' ? r : (r & 0x3) | 0x8).toString(16)
  })
}

/**
 * 复制任务：保留全部内容（含到期日与重复规则），只重置身份与完成状态。
 * 子任务 id 全部换新，避免两条任务的子任务 id 冲突。
 */
export function duplicateTask(task: Task): Task {
  return {
    ...task,
    id: uid(),
    subtasks: (task.subtasks ?? []).map((s) => ({ ...s, id: uid(), done: false })),
    status: 'todo',
    completed_at: null,
    created_at: undefined,
    updated_at: undefined,
    deleted: false,
  }
}
