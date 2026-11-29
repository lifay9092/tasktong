@echo off
chcp 65001 >nul
title 任务通 Sync Server
cd /d "%~dp0"

if not exist "target\release\sync-server.exe" (
    echo [提示] 未找到 release 产物，正在编译...
    cargo build --release
    if errorlevel 1 (
        echo [失败] 编译出错
        pause & exit /b 1
    )
)

echo [启动] 任务通 Sync Server（http://127.0.0.1:8787）
echo [提示] 正式部署请用 --tls-cert/--tls-key 启用 HTTPS
echo.
target\release\sync-server.exe --token 961bd89227ec5ead2d3b22a6d182eb1bee99040127e640301e614e0c3a05f5b1 --listen 127.0.0.1:8787 --db "%~dp0sync-server.db"

pause
