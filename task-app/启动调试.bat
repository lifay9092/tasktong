@echo off
chcp 65001 >nul
title 云任务 - 开发调试模式
cd /d "%~dp0"

where pnpm >nul 2>nul
if errorlevel 1 (
    echo [错误] 未找到 pnpm，请先安装: npm install -g pnpm
    pause
    exit /b 1
)

echo [检查] 清理占用端口 1420 的残留 Vite 进程...
set "CLEANED=0"
for /f "tokens=5" %%P in ('netstat -ano ^| findstr ":1420" ^| findstr "LISTENING"') do (
    if not "%%P"=="0" (
        echo [清理] 结束 PID=%%P
        taskkill /F /PID %%P >nul 2>&1
        set "CLEANED=1"
    )
)

echo [检查] 清理残留的 task-app.exe...
for /f "tokens=2" %%P in ('tasklist /FI "IMAGENAME eq task-app.exe" /NH ^| findstr /i "task-app.exe"') do (
    echo [清理] 结束 task-app.exe PID=%%P
    taskkill /F /PID %%P >nul 2>&1
    set "CLEANED=1"
)

if "%CLEANED%"=="1" (
    echo [等待] 端口释放中...
    ping -n 2 127.0.0.1 >nul
)

echo [启动] 开发调试模式（Vite 热更新 + Tauri 窗口，独立数据目录 com.lifay.task-app.dev）...
echo [提示] 关闭应用窗口或按 Ctrl+C 退出
echo.
pnpm tauri dev --config src-tauri/tauri.dev.conf.json
pause
