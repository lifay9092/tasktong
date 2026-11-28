@echo off
chcp 65001 >nul
title 云任务 - 编译发布版
cd /d "%~dp0"

where pnpm >nul 2>nul || (
    echo [错误] 未找到 pnpm，请先安装: npm install -g pnpm
    pause & exit /b 1
)
where cargo >nul 2>nul || (
    echo [错误] 未找到 cargo（Rust），请先安装 Rust 工具链
    pause & exit /b 1
)

echo [编译] 正在构建发布版（首次编译较慢，请耐心等待）...
pnpm tauri build
if errorlevel 1 (
    echo.
    echo [失败] 编译出错，请检查上方日志
    pause & exit /b 1
)

set "EXE=%~dp0src-tauri\target\release\task-app.exe"
echo.
echo [完成] 编译成功！
echo [产物] %EXE%
echo.

choice /c YN /m "是否立即启动应用"
if errorlevel 2 goto :end
start "" "%EXE%"

:end
