#!/usr/bin/env bash
# Builds somtum-launcher.exe (Windows, .NET Framework 4.7.2) on Linux or Windows.
# Needs a .NET SDK with WindowsDesktop (WPF) support; the reference assemblies come from NuGet.
set -euo pipefail
cd "$(dirname "$0")"
dotnet build Somtum.Launcher/Somtum.Launcher.csproj -c Release "$@"
ls -la Somtum.Launcher/bin/Release/somtum-launcher.exe
