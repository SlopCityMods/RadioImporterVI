@echo off
rem Builds gtav.exe beside this file. Give it the folder of a CodeWalker. The program carries gtav.exe inside itself, so run cargo build after this.
cd /d "%~dp0"
set F=%WINDIR%\Microsoft.NET\Framework64\v4.0.30319
%F%\csc.exe /nologo /optimize /platform:x64 /r:"%~1\CodeWalker.Core.dll" /r:%F%\netstandard.dll /out:gtav.exe gtav.cs
