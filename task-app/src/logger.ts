// 前端日志：统一写入后端文件日志（app_data_dir/logs/task-app.log），同时保留控制台输出。
// invoke 失败时静默降级，绝不影响主流程。
import { invoke } from '@tauri-apps/api/core'

type Level = 'INFO' | 'WARN' | 'ERROR'

async function write(level: Level, target: string, message: string) {
  try {
    await invoke('write_log', { level, target, message })
  } catch {
    // 后端未就绪（如启动早期）时忽略
  }
}

export const logInfo = (target: string, message: string) => {
  console.info(`[${target}] ${message}`)
  void write('INFO', target, message)
}

export const logWarn = (target: string, message: string) => {
  console.warn(`[${target}] ${message}`)
  void write('WARN', target, message)
}

export const logError = (target: string, message: string) => {
  console.error(`[${target}] ${message}`)
  void write('ERROR', target, message)
}

/** 查询日志文件路径（用于 UI 展示给用户） */
export const getLogPath = () => invoke<string | null>('get_log_path')

/** 读取最近 N 行日志 */
export const readLogs = (maxLines = 500) => invoke<string[]>('read_logs', { maxLines })
