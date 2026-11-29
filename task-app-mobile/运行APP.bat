@echo off
chcp 65001 >nul
title 任务通 APP - 启动模拟器并运行
cd /d "%~dp0"

where flutter >nul 2>nul
if errorlevel 1 (
    echo [错误] 未找到 flutter 命令，请确认 Flutter 已加入 PATH
    pause & exit /b 1
)

if not defined ANDROID_HOME (
    if exist "D:\soft\android-sdk" (
        set "ANDROID_HOME=D:\soft\android-sdk"
        set "ANDROID_SDK_ROOT=D:\soft\android-sdk"
    )
)
if not defined ANDROID_HOME (
    echo [错误] 未设置 ANDROID_HOME，且未在 D:\soft\android-sdk 找到 Android SDK
    pause & exit /b 1
)

echo [1/4] 检查已运行的模拟器...
set "ADB=%ANDROID_HOME%\platform-tools\adb.exe"
set "EMU=%ANDROID_HOME%\emulator\emulator.exe"
set "SERIAL="

for /f "tokens=1" %%a in ('"%ADB%" devices ^| findstr /r "^emulator-[0-9][0-9]*[ ]*device$"') do (
    set "SERIAL=%%a"
    goto :found
)

echo [2/4] 未发现运行中的模拟器，正在启动 Pixel_6_Pro_API_32...
echo       （x86_64 镜像，兼容本机；首次冷启动约需 1-2 分钟）
start "任务通模拟器" "%EMU%" -avd Pixel_6_Pro_API_32 -no-snapshot-load

:waitboot
echo       等待模拟器启动完成...
"%ADB%" wait-for-device
"%ADB%" shell getprop sys.boot_completed >nul 2>&1
if errorlevel 1 (
    ping -n 4 127.0.0.1 >nul
    goto :waitboot
)
set "SERIAL=emulator-5554"

:found
echo [3/4] 模拟器已就绪：%SERIAL%
echo [4/4] 正在编译并安装应用（支持热重载；按 q 退出）...
echo.
echo       快捷键：r=热重载  R=热重启  q=退出
echo.
flutter run -d %SERIAL%

echo.
pause
