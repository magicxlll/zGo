#Requires -RunAsAdministrator
<#
.SYNOPSIS
    Installs and registers zGo TSF COM DLLs (`x64` / `x86` / `ARM64`) with AppContainer ACLs.
.DESCRIPTION
    Zero-cost installation script: copies `zgo_tsf_*.dll` into `C:\Program Files\zGo\`,
    grants Read & Execute (`RX`) permissions for ALL APPLICATION PACKAGES (`*S-1-15-2-1`),
    and registers both native architecture and 32-bit WoW64 COM in-process servers.
#>
param(
    [string]$BinDir = "$PSScriptRoot\..\..\target",
    [string]$InstallDir = "$env:ProgramFiles\zGo",
    [ValidateSet("Release", "Debug")]
    [string]$Profile = "Release"
)

$ErrorActionPreference = "Stop"
$profileFolder = $Profile.ToLowerInvariant()
$arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString().ToLowerInvariant()

New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null

# Grant Read & Execute permissions for ALL APPLICATION PACKAGES (S-1-15-2-1)
# so Win11 Notepad, Edge, Terminal UWP, and Store apps can load the DLL.
& icacls.exe $InstallDir /grant "*S-1-15-2-1:(OI)(CI)RX" /T | Out-Null

if ($arch -eq "arm64") {
    $nativeSrc = Join-Path $BinDir "aarch64-pc-windows-msvc\$profileFolder\zgo_tsf.dll"
    $nativeDst = Join-Path $InstallDir "zgo_tsf_arm64.dll"
    $x64Src = Join-Path $BinDir "x86_64-pc-windows-msvc\$profileFolder\zgo_tsf.dll"
    $x64Dst = Join-Path $InstallDir "zgo_tsf_x64.dll"
    $x86Src = Join-Path $BinDir "i686-pc-windows-msvc\$profileFolder\zgo_tsf.dll"
    $x86Dst = Join-Path $InstallDir "zgo_tsf_x86.dll"
} else {
    $nativeSrc = Join-Path $BinDir "x86_64-pc-windows-msvc\$profileFolder\zgo_tsf.dll"
    $nativeDst = Join-Path $InstallDir "zgo_tsf_x64.dll"
    $x64Src = $null
    $x64Dst = $null
    $x86Src = Join-Path $BinDir "i686-pc-windows-msvc\$profileFolder\zgo_tsf.dll"
    $x86Dst = Join-Path $InstallDir "zgo_tsf_x86.dll"
}

if (!(Test-Path $nativeSrc)) {
    throw "Missing native DLL at $nativeSrc"
}
Copy-Item $nativeSrc $nativeDst -Force
& icacls.exe $nativeDst /grant "*S-1-15-2-1:RX" | Out-Null
& "$env:SystemRoot\System32\regsvr32.exe" /s $nativeDst
if ($LASTEXITCODE -ne 0) { throw "regsvr32 failed for native DLL ($nativeDst)" }

if ($x64Src -and (Test-Path $x64Src)) {
    Copy-Item $x64Src $x64Dst -Force
    & icacls.exe $x64Dst /grant "*S-1-15-2-1:RX" | Out-Null
    $regX64 = "$env:SystemRoot\SysChg32\regsvr32.exe"
    if (Test-Path $regX64) { & $regX64 /s $x64Dst }
}

if (Test-Path $x86Src) {
    Copy-Item $x86Src $x86Dst -Force
    & icacls.exe $x86Dst /grant "*S-1-15-2-1:RX" | Out-Null
    $regWow64 = "$env:SystemRoot\SysWOW64\regsvr32.exe"
    if (Test-Path $regWow64) {
        & $regWow64 /s $x86Dst
        if ($LASTEXITCODE -ne 0) { throw "SysWOW64 regsvr32 failed for x86 DLL ($x86Dst)" }
    }
}

Write-Host "zGo TSF registered cleanly in $InstallDir (AppContainer ACL S-1-15-2-1 applied)."
