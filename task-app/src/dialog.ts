/**
 * 对话框封装。
 *
 * 背景（重要）：Tauri v2 的 dialog 插件会把 `window.confirm` 覆盖成一个
 * **异步函数**（返回 Promise<boolean>）。因此绝不能写
 *     if (!window.confirm(msg)) return
 * 因为 `!Promise` 恒为 false —— 对话框刚弹出，代码就继续执行了（导致"确认前就已删除"）。
 *
 * 下面统一 `await`，并兼容普通浏览器里同步返回 boolean 的情况。
 */
export async function confirmAction(message: string): Promise<boolean> {
  try {
    const fn = window.confirm as unknown as (m: string) => boolean | Promise<boolean>
    const res = fn(message)
    if (res && typeof (res as Promise<boolean>).then === 'function') {
      return await (res as Promise<boolean>)
    }
    return Boolean(res)
  } catch {
    // 对话框不可用时，选择"不执行"，避免误操作
    return false
  }
}

/**
 * 文本输入封装。兼容同步 prompt 与异步实现；
 * 返回非字符串（如 Promise/undefined）时视为取消，避免把 "[object Promise]" 当成输入。
 */
export async function promptText(message: string, defaultValue = ''): Promise<string | null> {
  try {
    const fn = window.prompt as unknown as (m: string, d?: string) => string | null | Promise<string | null>
    const res = fn(message, defaultValue)
    const value = res && typeof (res as Promise<string | null>).then === 'function'
      ? await (res as Promise<string | null>)
      : res
    return typeof value === 'string' ? value : null
  } catch {
    return null
  }
}