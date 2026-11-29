@echo off
chcp 65001 >nul
title 任务通 APP - 正式打包（Release APK）
cd /d "%~dp0"

where flutter >nul 2>nul
if errorlevel 1 (
    echo [错误] 未找到 flutter 命令，请确认 Flutter 已加入 PATH
    pause & exit /b 1
)

echo [打包] 正在生成 Release APK（体积更小、性能更好）...
echo [提示] 当前使用 debug 签名，仅用于内测分发
echo.

flutter build apk --release
if errorlevel 1 (
    echo.
    echo [失败] Release APK 打包出错，请查看上方日志
    pause & exit /b 1
)

set "OUT=build\app\outputs\flutter-apk\app-release.apk"
echo.
echo [完成] APK 已生成：
echo         %~dp0%OUT%
for %%F in ("%OUT%") do echo [大小] %%~zF 字节
echo.

choice /c YN /m "是否打开 APK 所在文件夹"
if errorlevel 2 goto :end
explorer "%~dp0build\app\outputs\flutter-apk"

:end
