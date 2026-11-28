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

echo [启动] 开发调试模式（Vite 热更新 + Tauri 窗口）...
echo [提示] 关闭应用窗口或按 Ctrl+C 退出
echo.
pnpm tauri dev
pause
