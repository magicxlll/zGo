#Requires -RunAsAdministrator
<#
.SYNOPSIS
    Unregisters zGo TSF COM DLLs (`x64` / `x86` / `ARM64`) cleanly.
#>
param(
    [string]$InstallDir = "$env:ProgramFiles\zGo"
)

$ErrorActionPreference = "Stop"

foreach ($name in @("zgo_tsf_arm64.dll", "zgo_tsf_x64.dll")) {
    $path = Join-Path $InstallDir $name
    if (Test-Path $path) {
        & "$env:SystemRoot\System32\regsvr32.exe" /s /u $path
    }
}

$x86Path = Join-Path $InstallDir "zgo_tsf_x86.dll"
$regWow64 = "$env:SystemRoot\SysWOW64\regsvr32.exe"
if ((Test-Path $x86Path) -and (Test-Path $regWow64)) {
    & $regWow64 /s /u $x86Path
}

Write-Host "zGo TSF COM registration removed."
