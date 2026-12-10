@echo off
setlocal
set "COMFYUI_DIR=D:\AiStack\ComfyUI"
"%COMFYUI_DIR%\venv\Scripts\python.exe" -I -B -X utf8 "%~dp0comfyui-control.py" "%~1" --install "%COMFYUI_DIR%" --state-dir "%~dp0state" --port 8188
exit /b %errorlevel%
