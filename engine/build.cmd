@echo off
rem Builds RadioImporter.asi beside this file. The program carries it inside itself, so run cargo build after this.
call "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul
cd /d "%~dp0"
cl /nologo /std:c++17 /O2 /MT /W3 /EHsc /LD radioimporter.cpp /Fo"%TEMP%\ri.obj" /Fe"RadioImporter.asi" /link /NOIMPLIB /NOEXP winmm.lib user32.lib
