// 主题应用：light / dark / system
export type Theme = 'light' | 'dark' | 'system'

const KEY = 'theme'

export function resolveTheme(theme: Theme): 'light' | 'dark' {
  if (theme === 'system') {
    return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'
  }
  return theme
}

/** 应用主题到 <html data-theme>，并缓存到 localStorage（启动前先用缓存避免闪烁） */
export function applyTheme(theme: Theme) {
  const resolved = resolveTheme(theme)
  document.documentElement.dataset.theme = resolved
  try {
    window.localStorage.setItem(KEY, theme)
  } catch {
    /* ignore */
  }
}

export function cachedTheme(): Theme {
  try {
    const v = window.localStorage.getItem(KEY)
    if (v === 'light' || v === 'dark' || v === 'system') return v
  } catch {
    /* ignore */
  }
  return 'system'
}

/** 跟随系统时，监听系统主题变化并重新应用 */
export function watchSystemTheme(getTheme: () => Theme) {
  const mq = window.matchMedia('(prefers-color-scheme: dark)')
  const handler = () => {
    if (getTheme() === 'system') applyTheme('system')
  }
  mq.addEventListener('change', handler)
  return () => mq.removeEventListener('change', handler)
}