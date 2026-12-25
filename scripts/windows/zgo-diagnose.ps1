<#
.SYNOPSIS
    zGo Windows Diagnostic & Cleanup Probe (PowerShell 5.1+)
.DESCRIPTION
    Scans for v0.1 TSF leftovers, zombie processes/mutexes, Defender/SmartScreen/MOTW blocks,
    Application Crash Event Logs (1000/1001), WebView2 Runtime, corrupted data folders,
    and runs a live launch probe capturing exit code (hex) and zgo.log delta.
    Never prints API keys, secrets, keystrokes, or clipboard contents.
#>
param(
    [string]$ExePath = "",
    [switch]$Clean
)

$ErrorActionPreference = "Continue"

$ReportLines = New-Object System.Collections.Generic.List[string]
$Blockers = New-Object System.Collections.Generic.List[string]

function Write-Out {
    param(
        [string]$Text = "",
        [ConsoleColor]$Color = [ConsoleColor]::Gray
    )
    Write-Host $Text -ForegroundColor $Color
    $ReportLines.Add($Text)
}

function Write-Section {
    param([string]$Title)
    Write-Out ""
    Write-Out ("=" * 72) -Color Cyan
    Write-Out $Title -Color Cyan
    Write-Out ("=" * 72) -Color Cyan
}

function Add-Blocker {
    param([string]$Message)
    $Blockers.Add($Message)
    Write-Out ("  [BLOCKER] " + $Message) -Color Red
}

function Save-Report {
    $desktopPath = Join-Path ([Environment]::GetFolderPath("Desktop")) "zgo-diag-report.txt"
    $localDir = Join-Path $env:LOCALAPPDATA "zGo"
    $localPath = Join-Path $localDir "zgo-diag-report.txt"
    $utf8Bom = New-Object System.Text.UTF8Encoding($true)
    $content = ($ReportLines -join "`r`n") + "`r`n"
    $saved = New-Object System.Collections.Generic.List[string]
    try {
        [System.IO.File]::WriteAllText($desktopPath, $content, $utf8Bom)
        $saved.Add($desktopPath)
    } catch {
        Write-Host ("Khong ghi duoc bao cao ra Desktop: " + $_.Exception.Message) -ForegroundColor Yellow
    }
    try {
        if (-not (Test-Path -LiteralPath $localDir)) {
            New-Item -ItemType Directory -Path $localDir -Force | Out-Null
        }
        [System.IO.File]::WriteAllText($localPath, $content, $utf8Bom)
        $saved.Add($localPath)
    } catch {
        Write-Host ("Khong ghi duoc bao cao ra LOCALAPPDATA: " + $_.Exception.Message) -ForegroundColor Yellow
    }
    return $saved
}

# Win32 helper for FindWindowW
$Win32TypeLoaded = $false
try {
    if (-not ("ZgoDiag.Win32" -as [type])) {
        Add-Type -Namespace ZgoDiag -Name Win32 -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("user32.dll", SetLastError = true, CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
public static extern System.IntPtr FindWindowW(string lpClassName, string lpWindowName);

[System.Runtime.InteropServices.DllImport("user32.dll", SetLastError = true)]
public static extern uint GetWindowThreadProcessId(System.IntPtr hWnd, out uint lpdwProcessId);
'@
    }
    $Win32TypeLoaded = $true
} catch {
    $Win32TypeLoaded = $false
}

function Test-ZgoMutex {
    $mutexName = "Local\zGo_v2_SingleInstance"
    $m = $null
    try {
        $opened = [System.Threading.Mutex]::TryOpenExisting($mutexName, [ref]$m)
        if ($opened -and $null -ne $m) {
            $m.Dispose()
            return "EXISTS (LOCKED)"
        }
        return "FREE"
    } catch [System.UnauthorizedAccessException] {
        return "EXISTS (ACCESS DENIED - co the tien trinh cu chay quyen Admin!)"
    } catch {
        return ("ERROR: " + $_.Exception.Message)
    }
}

function Find-ZgoWindows {
    $classes = @("zGo_v2_TrayHost", "zGoMessageWindow", "zGo_GhostOverlay", "zGo_TranslateOverlay")
    $found = @()
    if (-not $Win32TypeLoaded) {
        Write-Out "  (Bo qua FindWindowW - Add-Type bi chan)" -Color Yellow
        return $found
    }
    foreach ($cls in $classes) {
        $hwnd = [ZgoDiag.Win32]::FindWindowW($cls, $null)
        if ($hwnd -ne [System.IntPtr]::Zero) {
            [uint32]$wpid = 0
            [void][ZgoDiag.Win32]::GetWindowThreadProcessId($hwnd, [ref]$wpid)
            $line = ("  FOUND window class={0} hwnd=0x{1:X} pid={2}" -f $cls, $hwnd.ToInt64(), $wpid)
            Write-Out $line -Color Yellow
            $found += [PSCustomObject]@{ Class = $cls; Hwnd = $hwnd; Pid = $wpid }
        } else {
            Write-Out ("  none  window class={0}" -f $cls)
        }
    }
    return $found
}

function Get-PeInfo {
    param([string]$Path)
    $info = [PSCustomObject]@{
        Valid = $false
        Machine = "Unknown"
        Subsystem = -1
        Error = ""
    }
    try {
        $bytes = New-Object byte[] 4096
        $fs = [System.IO.File]::Open($Path, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::ReadWrite)
        try {
            $read = $fs.Read($bytes, 0, $bytes.Length)
        } finally {
            $fs.Close()
        }
        if ($read -lt 0x40 -or $bytes[0] -ne 0x4D -or $bytes[1] -ne 0x5A) {
            $info.Error = "Khong phai file PE hop le (thieu header MZ)"
            return $info
        }
        $peOff = [BitConverter]::ToInt32($bytes, 0x3C)
        if ($peOff -lt 0 -or ($peOff + 96) -gt $read) {
            $info.Error = "PE offset nam ngoai 4096 byte dau"
            return $info
        }
        if ($bytes[$peOff] -ne 0x50 -or $bytes[$peOff + 1] -ne 0x45 -or $bytes[$peOff + 2] -ne 0 -or $bytes[$peOff + 3] -ne 0) {
            $info.Error = "Thieu chu ky PE\\0\\0"
            return $info
        }
        $mach = [BitConverter]::ToUInt16($bytes, $peOff + 4)
        $subsys = [BitConverter]::ToUInt16($bytes, $peOff + 24 + 68)
        switch ($mach) {
            0x8664 { $info.Machine = "x64 (0x8664)" }
            0xAA64 { $info.Machine = "ARM64 (0xAA64)" }
            0x014C { $info.Machine = "x86 (0x014C)" }
            default { $info.Machine = ("0x{0:X4}" -f $mach) }
        }
        $info.Subsystem = $subsys
        $info.Valid = $true
    } catch {
        $info.Error = $_.Exception.Message
    }
    return $info
}

function Resolve-TargetExe {
    param([string]$ExplicitPath)
    if (-not [string]::IsNullOrWhiteSpace($ExplicitPath) -and (Test-Path -LiteralPath $ExplicitPath)) {
        return (Resolve-Path -LiteralPath $ExplicitPath).Path
    }
    $candidates = New-Object System.Collections.Generic.List[string]
    $roots = @($PSScriptRoot)
    $downloads = Join-Path $env:USERPROFILE "Downloads"
    $desktop = [Environment]::GetFolderPath("Desktop")
    if (Test-Path -LiteralPath $downloads) { $roots += $downloads }
    if (Test-Path -LiteralPath $desktop) { $roots += $desktop }

    $names = @("zgo-x64.exe", "zgo-arm64.exe", "zgo.exe", "zgo-host.exe")
    foreach ($root in $roots) {
        if ([string]::IsNullOrWhiteSpace($root)) { continue }
        foreach ($name in $names) {
            $p = Join-Path $root $name
            if (Test-Path -LiteralPath $p) {
                $candidates.Add($p)
            }
        }
    }
    if ($candidates.Count -gt 0) {
        return $candidates[0]
    }
    # Fallback: newest zgo*.exe in Downloads
    if (Test-Path -LiteralPath $downloads) {
        $dl = Get-ChildItem -LiteralPath $downloads -Filter "zgo*.exe" -File -ErrorAction SilentlyContinue |
            Sort-Object LastWriteTime -Descending | Select-Object -First 1
        if ($null -ne $dl) { return $dl.FullName }
    }
    return ""
}

function Invoke-LiveLaunchProbe {
    param(
        [string]$TargetExe,
        [string]$Label = "Live Launch Probe"
    )
    Write-Section $Label
    if ([string]::IsNullOrWhiteSpace($TargetExe) -or -not (Test-Path -LiteralPath $TargetExe)) {
        Write-Out "  Khong tim thay file .exe muc tieu de thu khoi chay." -Color Yellow
        return
    }

    $logPath = Join-Path $env:LOCALAPPDATA "zGo\zgo.log"
    $beforeLines = 0
    if (Test-Path -LiteralPath $logPath) {
        try {
            $beforeLines = @(Get-Content -LiteralPath $logPath -Encoding UTF8 -ErrorAction SilentlyContinue).Count
        } catch {
            $beforeLines = 0
        }
    }

    Write-Out ("  Launching: " + $TargetExe)
    $proc = $null
    try {
        $psi = New-Object System.Diagnostics.ProcessStartInfo
        $psi.FileName = $TargetExe
        $psi.WorkingDirectory = Split-Path -Parent $TargetExe
        $psi.UseShellExecute = $false
        $proc = [System.Diagnostics.Process]::Start($psi)
    } catch {
        $ex = $_.Exception
        $inner = $ex.InnerException
        $nativeCode = ""
        if ($ex -is [System.ComponentModel.Win32Exception]) {
            $nativeCode = (" NativeErrorCode=" + $ex.NativeErrorCode)
        } elseif ($null -ne $inner -and $inner -is [System.ComponentModel.Win32Exception]) {
            $nativeCode = (" NativeErrorCode=" + $inner.NativeErrorCode)
        }
        Add-Blocker ("Khoi chay bi tu choi: " + $ex.Message + $nativeCode)
        Write-Out "  Goi y ma loi: 225=Antivirus/Defender chan, 193=Sai kien truc/file hong, 740=Can Admin, 5=Tu choi truy cap." -Color Yellow
        return
    }

    if ($null -eq $proc) {
        Add-Blocker "Process::Start tra ve null."
        return
    }

    Write-Out ("  Started PID=" + $proc.Id + " - theo doi trong 4 giay...")
    $exitedEarly = $false
    for ($i = 0; $i -lt 16; $i++) {
        Start-Sleep -Milliseconds 250
        if ($proc.HasExited) {
            $exitedEarly = $true
            break
        }
    }

    if ($exitedEarly) {
        $code = [int]$proc.ExitCode
        $ucode = [BitConverter]::ToUInt32([BitConverter]::GetBytes($code), 0)
        $hex = ("0x{0:X8}" -f $ucode)
        Write-Out ("  RESULT: EXITED EARLY code={0} ({1})" -f $code, $hex) -Color Red
        if ($code -eq 0) {
            Add-Blocker "Tien trinh tu thoat ngay voi ma 0 (co the bi mutex/phien ban cu chan hoac thoat som)."
        } elseif ($hex -eq "0xC0000005") {
            Add-Blocker ("Crash Access Violation ({0})." -f $hex)
        } elseif ($hex -eq "0xC0000409") {
            Add-Blocker ("Crash Stack Buffer Overrun / FailFast ({0})." -f $hex)
        } elseif ($hex -eq "0xC0000135") {
            Add-Blocker ("Thieu DLL he thong ({0})." -f $hex)
        } else {
            Add-Blocker ("Tien trinh thoat bat thuong voi ma {0} ({1})." -f $code, $hex)
        }
    } else {
        Write-Out ("  RESULT: ALIVE after 4s (PID=" + $proc.Id + ")") -Color Green
    }

    $afterMutex = Test-ZgoMutex
    Write-Out ("  Mutex sau khi chay: " + $afterMutex)
    [void](Find-ZgoWindows)

    if (Test-Path -LiteralPath $logPath) {
        $allLines = @(Get-Content -LiteralPath $logPath -Encoding UTF8 -ErrorAction SilentlyContinue)
        $deltaCount = $allLines.Count - $beforeLines
        Write-Out ("  zgo.log delta: +" + $deltaCount + " dong moi")
        if ($deltaCount -gt 0) {
            $slice = $allLines[$beforeLines..($allLines.Count - 1)]
            foreach ($l in $slice) {
                Write-Out ("    | " + $l)
            }
        }
    } else {
        Add-Blocker "zgo.log van KHONG duoc tao sau khi chay! (Tien trinh bi chan/crash truoc ham main hoac khong co quyen ghi LOCALAPPDATA.)"
    }
}

# =====================================================================
# SECTION 1: Environment
# =====================================================================
Write-Section "1. MOI TRUONG HE THONG"
$os = Get-CimInstance -ClassName Win32_OperatingSystem -ErrorAction SilentlyContinue
$isAdmin = $false
try {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = New-Object Security.Principal.WindowsPrincipal($identity)
    $isAdmin = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
} catch {
    $isAdmin = $false
}
$osArch = $env:PROCESSOR_ARCHITECTURE
if (-not [string]::IsNullOrWhiteSpace($env:PROCESSOR_ARCHITEW6432)) {
    $osArch = $env:PROCESSOR_ARCHITEW6432
}
Write-Out ("  Timestamp       : " + (Get-Date).ToString("yyyy-MM-dd HH:mm:ss zzz"))
if ($null -ne $os) {
    Write-Out ("  OS              : " + $os.Caption + " | Version " + $os.Version + " (Build " + $os.BuildNumber + ")")
    Write-Out ("  OS Architecture : " + $os.OSArchitecture)
} else {
    Write-Out ("  OS Architecture : " + $osArch)
}
Write-Out ("  PS Architecture : " + [IntPtr]::Size * 8 + "-bit | PSVersion " + $PSVersionTable.PSVersion.ToString())
Write-Out ("  IsAdmin         : " + $isAdmin)
Write-Out ("  ScriptDir       : " + $PSScriptRoot)

# =====================================================================
# SECTION 2: Running Processes, Mutex & Hidden Windows
# =====================================================================
Write-Section "2. TIEN TRINH DANG CHAY, MUTEX & CUA SO AN"
$zgoProcs = @()
try {
    $zgoProcs = @(Get-CimInstance -ClassName Win32_Process -ErrorAction SilentlyContinue | Where-Object {
        $_.Name -like "zgo*" -or $_.Name -like "zGo*"
    })
} catch {
    $zgoProcs = @()
}

if ($zgoProcs.Count -gt 0) {
    Add-Blocker ("Co " + $zgoProcs.Count + " tien trinh zGo dang chay nen!")
    foreach ($p in $zgoProcs) {
        Write-Out ("  PID={0} Name={1} Path={2}" -f $p.ProcessId, $p.Name, $p.ExecutablePath) -Color Yellow
        if (-not [string]::IsNullOrWhiteSpace($p.CommandLine)) {
            Write-Out ("    Cmd: " + $p.CommandLine)
        }
    }
} else {
    Write-Out "  Khong co tien trinh zgo*.exe nao dang chay."
}

try {
    $wvProcs = @(Get-CimInstance -ClassName Win32_Process -ErrorAction SilentlyContinue | Where-Object {
        $_.Name -eq "msedgewebview2.exe" -and ($_.CommandLine -like "*zGo*" -or $_.CommandLine -like "*UiCache*")
    })
    if ($wvProcs.Count -gt 0) {
        Write-Out ("  Tim thay " + $wvProcs.Count + " tien trinh msedgewebview2.exe lien quan den zGo:") -Color Yellow
        foreach ($w in $wvProcs) {
            Write-Out ("    PID={0} Parent={1}" -f $w.ProcessId, $w.ParentProcessId)
        }
    } else {
        Write-Out "  Khong co msedgewebview2.exe nao lien quan den zGo."
    }
} catch {}

$mutexState = Test-ZgoMutex
Write-Out ("  Mutex Local\zGo_v2_SingleInstance : " + $mutexState)
if ($mutexState -like "EXISTS*") {
    Add-Blocker ("Mutex single-instance dang bi khoa: " + $mutexState)
}

[void](Find-ZgoWindows)

# =====================================================================
# SECTION 3: v0.1 TSF COM DLL & Registry Leftovers
# =====================================================================
Write-Section "3. KIEM TRA RAC TU PHIEN BAN v0.1 (TSF / COM / REGISTRY / NOTIFYICON)"
$v01Clsid = "{8E4A9F10-3C72-4B9E-9A51-7D2C6E8F1A01}"
$v01Profiles = @("{8E4A9F10-3C72-4B9E-9A51-7D2C6E8F1A02}", "{8E4A9F10-3C72-4B9E-9A51-7D2C6E8F1A06}")
$regChecks = @(
    ("HKLM:\SOFTWARE\Classes\CLSID\" + $v01Clsid),
    ("HKLM:\SOFTWARE\WOW6432Node\Classes\CLSID\" + $v01Clsid),
    ("HKCU:\SOFTWARE\Classes\CLSID\" + $v01Clsid),
    ("HKLM:\SOFTWARE\Microsoft\CTF\TIP\" + $v01Clsid),
    ("HKLM:\SOFTWARE\WOW6432Node\Microsoft\CTF\TIP\" + $v01Clsid),
    ("HKCU:\SOFTWARE\Microsoft\CTF\TIP\" + $v01Clsid)
)
$foundV01Reg = @()
foreach ($key in $regChecks) {
    if (Test-Path -LiteralPath $key) {
        $foundV01Reg += $key
        Write-Out ("  FOUND v0.1 REG: " + $key) -Color Yellow
    }
}
if ($foundV01Reg.Count -gt 0) {
    Add-Blocker ("Con ton tai " + $foundV01Reg.Count + " khoa Registry cua ban cu v0.1 (TSF COM CLSID/TIP).")
} else {
    Write-Out "  Khong thay khoa Registry TSF/CLSID cua v0.1."
}

foreach ($runPath in @(
    "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run",
    "HKLM:\Software\Microsoft\Windows\CurrentVersion\Run"
)) {
    if (Test-Path -LiteralPath $runPath) {
        $props = Get-ItemProperty -LiteralPath $runPath -ErrorAction SilentlyContinue
        if ($null -ne $props) {
            foreach ($prop in $props.PSObject.Properties) {
                if ($prop.Name -like "PS*") { continue }
                $valStr = [string]$prop.Value
                if ($prop.Name -like "*zgo*" -or $valStr -like "*zgo*") {
                    Write-Out ("  FOUND Run entry: {0} -> {1} = {2}" -f $runPath, $prop.Name, $valStr) -Color Yellow
                }
            }
        }
    }
}

$dirChecks = @(
    (Join-Path $env:ProgramFiles "zGo"),
    (Join-Path $env:LOCALAPPDATA "Programs\zGo")
)
if (-not [string]::IsNullOrWhiteSpace(${env:ProgramFiles(x86)})) {
    $dirChecks += (Join-Path ${env:ProgramFiles(x86)} "zGo")
}
foreach ($d in $dirChecks) {
    if (Test-Path -LiteralPath $d) {
        Write-Out ("  FOUND install dir: " + $d) -Color Yellow
        Get-ChildItem -LiteralPath $d -ErrorAction SilentlyContinue | ForEach-Object {
            Write-Out ("    - {0} ({1} bytes)" -f $_.Name, $_.Length)
        }
    }
}
$sysDlls = Get-ChildItem -LiteralPath (Join-Path $env:SystemRoot "System32") -Filter "zgo_tsf*.dll" -ErrorAction SilentlyContinue
foreach ($dll in $sysDlls) {
    Write-Out ("  FOUND System32 DLL: " + $dll.FullName) -Color Red
    Add-Blocker ("Con file DLL cu trong System32: " + $dll.FullName)
}

# Windows 11 NotifyIconSettings (icon hidden in ^ chevron?)
$nisPath = "HKCU:\Control Panel\NotifyIconSettings"
if (Test-Path -LiteralPath $nisPath) {
    $nisHits = 0
    Get-ChildItem -LiteralPath $nisPath -ErrorAction SilentlyContinue | ForEach-Object {
        $p = Get-ItemProperty -LiteralPath $_.PSPath -ErrorAction SilentlyContinue
        if ($null -ne $p -and ([string]$p.ExecutablePath) -like "*zgo*") {
            $nisHits++
            Write-Out ("  NotifyIconSettings: Path={0} IsPromoted={1}" -f $p.ExecutablePath, $p.IsPromoted)
        }
    }
    if ($nisHits -eq 0) {
        Write-Out "  NotifyIconSettings: khong co muc nao cua zGo (Windows chua tung ghi nhan icon khay)."
    }
}

# =====================================================================
# SECTION 4: v2 Data Folders & zgo.log
# =====================================================================
Write-Section "4. THU MUC DU LIEU v2 & NHAT KY zgo.log"
$appDataDir = Join-Path $env:APPDATA "zGo"
if (Test-Path -LiteralPath $appDataDir) {
    Write-Out ("  APPDATA: " + $appDataDir)
    Get-ChildItem -LiteralPath $appDataDir -ErrorAction SilentlyContinue | ForEach-Object {
        Write-Out ("    - {0} ({1} bytes, {2})" -f $_.Name, $_.Length, $_.LastWriteTime.ToString("yyyy-MM-dd HH:mm:ss"))
        if ($_.Name -in @("config.json", "habits.json", "translate.json")) {
            try {
                $rawJson = Get-Content -LiteralPath $_.FullName -Raw -Encoding UTF8 -ErrorAction Stop
                [void](ConvertFrom-Json -InputObject $rawJson -ErrorAction Stop)
                Write-Out ("      JSON: OK") -Color Green
            } catch {
                Write-Out ("      JSON: LOI CU PHAP (" + $_.Exception.Message + ")") -Color Red
                Add-Blocker ("File cau hinh bi hong JSON: " + $_.FullName)
            }
        }
    }
} else {
    Write-Out ("  APPDATA khong ton tai: " + $appDataDir)
}

$localZgoDir = Join-Path $env:LOCALAPPDATA "zGo"
if (Test-Path -LiteralPath $localZgoDir) {
    Write-Out ("  LOCALAPPDATA: " + $localZgoDir)
    Get-ChildItem -LiteralPath $localZgoDir -ErrorAction SilentlyContinue | ForEach-Object {
        $kind = if ($_.PSIsContainer) { "<DIR>" } else { "$($_.Length) bytes" }
        Write-Out ("    - {0} ({1}, {2})" -f $_.Name, $kind, $_.LastWriteTime.ToString("yyyy-MM-dd HH:mm:ss"))
    }
} else {
    Write-Out ("  LOCALAPPDATA khong ton tai: " + $localZgoDir)
}

$logFile = Join-Path $localZgoDir "zgo.log"
if (Test-Path -LiteralPath $logFile) {
    Write-Out "  --- 60 dong cuoi cua zgo.log ---"
    Get-Content -LiteralPath $logFile -Tail 60 -Encoding UTF8 -ErrorAction SilentlyContinue | ForEach-Object {
        Write-Out ("    | " + $_)
    }
} else {
    Write-Out "  zgo.log KHONG TON TAI." -Color Yellow
}

# =====================================================================
# SECTION 5: Target EXE Inspection & MOTW
# =====================================================================
Write-Section "5. KIEM TRA FILE EXE MUC TIEU & MARK-OF-THE-WEB"
$targetExe = Resolve-TargetExe -ExplicitPath $ExePath
if ([string]::IsNullOrWhiteSpace($targetExe)) {
    Write-Out "  Khong tu dong tim thay file zgo*.exe trong thu muc script / Downloads / Desktop." -Color Yellow
} else {
    $fi = Get-Item -LiteralPath $targetExe
    Write-Out ("  Path      : " + $fi.FullName)
    Write-Out ("  Size      : " + $fi.Length + " bytes")
    Write-Out ("  Modified  : " + $fi.LastWriteTime.ToString("yyyy-MM-dd HH:mm:ss"))
    try {
        $hash = Get-FileHash -LiteralPath $fi.FullName -Algorithm SHA256 -ErrorAction Stop
        Write-Out ("  SHA-256   : " + $hash.Hash)
    } catch {
        Write-Out ("  SHA-256   : khong doc duoc (" + $_.Exception.Message + ")") -Color Yellow
    }

    $pe = Get-PeInfo -Path $fi.FullName
    if ($pe.Valid) {
        Write-Out ("  PE Machine: " + $pe.Machine + " | Subsystem: " + $pe.Subsystem)
    } else {
        Add-Blocker ("File EXE khong hop le: " + $pe.Error)
    }

    try {
        $sig = Get-AuthenticodeSignature -LiteralPath $fi.FullName -ErrorAction Stop
        Write-Out ("  Signature : " + $sig.Status + " (" + $sig.StatusMessage + ")")
    } catch {}

    try {
        $zone = Get-Item -LiteralPath $fi.FullName -Stream "Zone.Identifier" -ErrorAction Stop
        if ($null -ne $zone) {
            Write-Out "  MOTW      : CO Zone.Identifier (file tai tu Internet - co the bi SmartScreen/Defender chan)" -Color Yellow
            Get-Content -LiteralPath $fi.FullName -Stream "Zone.Identifier" -ErrorAction SilentlyContinue | ForEach-Object {
                Write-Out ("    " + $_)
            }
        }
    } catch {
        Write-Out "  MOTW      : Khong co Zone.Identifier (da Unblock)"
    }
}

# =====================================================================
# SECTION 6: Windows Defender / SmartScreen / CodeIntegrity
# =====================================================================
Write-Section "6. KIEM TRA WINDOWS DEFENDER / SMARTSCREEN / CODEINTEGRITY"
try {
    $threats = @(Get-MpThreatDetection -ErrorAction Stop | Where-Object {
        $_.InitialDetectionTime -ge (Get-Date).AddDays(-7) -or ($_.Resources -join " ") -like "*zgo*"
    })
    if ($threats.Count -gt 0) {
        $zgoThreats = @($threats | Where-Object { ($_.Resources -join " ") -like "*zgo*" })
        if ($zgoThreats.Count -gt 0) {
            Add-Blocker ("Windows Defender phat hien " + $zgoThreats.Count + " canh bao lien quan den zGo!")
        } else {
            Write-Out ("  Get-MpThreatDetection: " + $threats.Count + " canh bao KHONG lien quan den zGo (chi tham khao):") -Color Yellow
        }
        foreach ($t in $threats) {
            Write-Out ("    Threat Time={0} ThreatID={1} Resources={2}" -f $t.InitialDetectionTime, $t.ThreatID, ($t.Resources -join "; ")) -Color Yellow
        }
    } else {
        Write-Out "  Get-MpThreatDetection: khong co canh bao nao trong 7 ngay qua."
    }
} catch {
    Write-Out ("  Get-MpThreatDetection: khong truy van duoc (" + $_.Exception.Message + ")")
}

$eventChecks = @(
    @{ Log = "Microsoft-Windows-Windows Defender/Operational"; Ids = @(1006, 1116, 1117, 1121, 1122); FilterZgo = $false },
    @{ Log = "Microsoft-Windows-CodeIntegrity/Operational"; Ids = @(3004, 3033, 3076, 3077, 3089); FilterZgo = $true },
    @{ Log = "Microsoft-Windows-AppLocker/EXE and DLL"; Ids = @(8003, 8004); FilterZgo = $true }
)
foreach ($ec in $eventChecks) {
    try {
        $evts = @(Get-WinEvent -FilterHashtable @{
            LogName = $ec.Log
            Id = $ec.Ids
            StartTime = (Get-Date).AddHours(-72)
        } -MaxEvents 15 -ErrorAction Stop)
        if ($ec.FilterZgo) {
            $evts = @($evts | Where-Object { $_.Message -like "*zgo*" })
        }
        if ($evts.Count -gt 0) {
            Write-Out ("  [" + $ec.Log + "] " + $evts.Count + " su kien:") -Color Yellow
            foreach ($ev in $evts) {
                $short = ($ev.Message -replace "\r?\n", " ")
                if ($short.Length -gt 240) { $short = $short.Substring(0, 240) + "..." }
                Write-Out ("    {0} ID={1}: {2}" -f $ev.TimeCreated.ToString("yyyy-MM-dd HH:mm:ss"), $ev.Id, $short)
                if ($short -like "*zgo*") {
                    Add-Blocker ("Bi chan trong " + $ec.Log + " (ID=" + $ev.Id + ")")
                }
            }
        } else {
            Write-Out ("  [" + $ec.Log + "] khong co su kien lien quan trong 72h.")
        }
    } catch {
        Write-Out ("  [" + $ec.Log + "] khong co du lieu hoac khong du quyen doc.")
    }
}

# =====================================================================
# SECTION 7: Application Crash Logs & CrashDumps
# =====================================================================
Write-Section "7. NHAT KY CRASH UNG DUNG (EVENT ID 1000 / 1001) & CRASHDUMPS"
try {
    $crashes = @(Get-WinEvent -FilterHashtable @{
        LogName = "Application"
        Id = @(1000, 1001)
        StartTime = (Get-Date).AddDays(-3)
    } -MaxEvents 100 -ErrorAction Stop | Where-Object {
        $_.Message -like "*zgo*"
    })
    if ($crashes.Count -gt 0) {
        Add-Blocker ("Tim thay " + $crashes.Count + " su kien crash zGo trong Application Event Log!")
        foreach ($c in ($crashes | Select-Object -First 8)) {
            $msg = ($c.Message -replace "\r?\n", " | ")
            if ($msg.Length -gt 480) { $msg = $msg.Substring(0, 480) + "..." }
            Write-Out ("  {0} ID={1}: {2}" -f $c.TimeCreated.ToString("yyyy-MM-dd HH:mm:ss"), $c.Id, $msg) -Color Red
        }
    } else {
        Write-Out "  Khong co su kien crash zGo trong Application Event Log (3 ngay qua)."
    }
} catch {
    Write-Out ("  Khong doc duoc Application Event Log: " + $_.Exception.Message)
}

$dumpDir = Join-Path $env:LOCALAPPDATA "CrashDumps"
if (Test-Path -LiteralPath $dumpDir) {
    $dumps = @(Get-ChildItem -LiteralPath $dumpDir -Filter "*zgo*" -ErrorAction SilentlyContinue)
    if ($dumps.Count -gt 0) {
        foreach ($dm in $dumps) {
            Write-Out ("  CrashDump: {0} ({1} bytes, {2})" -f $dm.FullName, $dm.Length, $dm.LastWriteTime) -Color Yellow
        }
    } else {
        Write-Out "  CrashDumps: khong co dump zGo."
    }
}

$werDir = Join-Path $env:LOCALAPPDATA "Microsoft\Windows\WER\ReportArchive"
if (Test-Path -LiteralPath $werDir) {
    $wers = @(Get-ChildItem -LiteralPath $werDir -Filter "*zgo*" -ErrorAction SilentlyContinue | Select-Object -First 5)
    foreach ($w in $wers) {
        Write-Out ("  WER Report: " + $w.Name) -Color Yellow
    }
}

# =====================================================================
# SECTION 8: WebView2 Runtime
# =====================================================================
Write-Section "8. KIEM TRA WEBVIEW2 RUNTIME"
$wvFound = $false
foreach ($wvKey in @(
    "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
    "HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
    "HKCU:\Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
)) {
    if (Test-Path -LiteralPath $wvKey) {
        $pv = (Get-ItemProperty -LiteralPath $wvKey -ErrorAction SilentlyContinue).pv
        if (-not [string]::IsNullOrWhiteSpace($pv)) {
            $wvFound = $true
            Write-Out ("  FOUND WebView2 Runtime: " + $pv + " (" + $wvKey + ")") -Color Green
        }
    }
}
if (-not $wvFound) {
    Add-Blocker "Khong tim thay Microsoft Edge WebView2 Runtime!"
}

# =====================================================================
# SECTION 9: Live Launch Probe
# =====================================================================
Invoke-LiveLaunchProbe -TargetExe $targetExe -Label "9. THU KHOI CHAY TRUC TIEP (LIVE LAUNCH PROBE)"

# =====================================================================
# SECTION 10: Summary & Optional Cleanup
# =====================================================================
Write-Section "10. TOM TAT & TUY CHON DON DEP"
if ($Blockers.Count -eq 0) {
    Write-Out "  Khong phat hien blocker ro rang trong luot quet dau." -Color Green
} else {
    Write-Out ("  Phat hien " + $Blockers.Count + " van de tiem an:") -Color Red
    foreach ($b in $Blockers) {
        Write-Out ("    - " + $b) -Color Red
    }
}

$doClean = $Clean.IsPresent
if (-not $doClean) {
    Write-Host ""
    $ans = Read-Host "Ban co muon DON DEP rac cu + Unblock file + chay thu lai ngay bay gio? (Y/N)"
    if ($ans -eq "Y" -or $ans -eq "y") {
        $doClean = $true
    }
}

if ($doClean) {
    Write-Section "11. TIEN HANH DON DEP & CHAY THU LAI"
    # 1. Kill running zgo* processes
    Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.ProcessName -like "zgo*" } | ForEach-Object {
        try {
            Stop-Process -Id $_.Id -Force -ErrorAction Stop
            Write-Out ("  Da dong tien trinh PID=" + $_.Id + " (" + $_.ProcessName + ")") -Color Green
        } catch {
            Write-Out ("  Khong dong duoc PID=" + $_.Id + " (can chay voi quyen Administrator): " + $_.Exception.Message) -Color Red
        }
    }

    # 2. Remove HKCU Run entry
    $hkcuRun = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
    if (Test-Path -LiteralPath $hkcuRun) {
        $props = Get-ItemProperty -LiteralPath $hkcuRun -ErrorAction SilentlyContinue
        if ($null -ne $props) {
            foreach ($prop in $props.PSObject.Properties) {
                if ($prop.Name -like "PS*") { continue }
                if ($prop.Name -like "*zgo*" -or ([string]$prop.Value) -like "*zgo*") {
                    try {
                        Remove-ItemProperty -LiteralPath $hkcuRun -Name $prop.Name -ErrorAction Stop
                        Write-Out ("  Da xoa muc khoi dong: " + $prop.Name) -Color Green
                    } catch {
                        Write-Out ("  Khong xoa duoc Run entry: " + $_.Exception.Message) -Color Yellow
                    }
                }
            }
        }
    }

    # 3. Remove HKCU v0.1 TSF CLSID/TIP leftovers
    foreach ($hkcuKey in @(
        ("HKCU:\SOFTWARE\Classes\CLSID\" + $v01Clsid),
        ("HKCU:\SOFTWARE\Microsoft\CTF\TIP\" + $v01Clsid)
    )) {
        if (Test-Path -LiteralPath $hkcuKey) {
            try {
                Remove-Item -LiteralPath $hkcuKey -Recurse -Force -ErrorAction Stop
                Write-Out ("  Da xoa khoa HKCU cu: " + $hkcuKey) -Color Green
            } catch {
                Write-Out ("  Khong xoa duoc " + $hkcuKey + ": " + $_.Exception.Message) -Color Red
            }
        }
    }

    # Check if HKLM keys remain
    $hklmLeft = @()
    foreach ($hklmKey in @(
        ("HKLM:\SOFTWARE\Classes\CLSID\" + $v01Clsid),
        ("HKLM:\SOFTWARE\WOW6432Node\Classes\CLSID\" + $v01Clsid),
        ("HKLM:\SOFTWARE\Microsoft\CTF\TIP\" + $v01Clsid),
        ("HKLM:\SOFTWARE\WOW6432Node\Microsoft\CTF\TIP\" + $v01Clsid)
    )) {
        if (Test-Path -LiteralPath $hklmKey) { $hklmLeft += $hklmKey }
    }
    if ($hklmLeft.Count -gt 0) {
        if ($isAdmin) {
            foreach ($k in $hklmLeft) {
                try {
                    Remove-Item -LiteralPath $k -Recurse -Force -ErrorAction Stop
                    Write-Out ("  Da xoa khoa HKLM cu: " + $k) -Color Green
                } catch {
                    Write-Out ("  Khong xoa duoc " + $k + ": " + $_.Exception.Message) -Color Red
                }
            }
        } else {
            Write-Out "  Luu y: Con khoa HKLM cua v0.1 - hay chay lai zgo-diagnose.cmd bang 'Run as administrator' de xoa." -Color Yellow
        }
    }

    # 4. Backup APPDATA\zGo and clear LOCALAPPDATA\zGo\UiCache*
    if (Test-Path -LiteralPath $appDataDir) {
        $bak = $appDataDir + ".bak-" + (Get-Date).ToString("yyyyMMdd-HHmmss")
        try {
            Move-Item -LiteralPath $appDataDir -Destination $bak -Force -ErrorAction Stop
            Write-Out ("  Da sao luu APPDATA cu sang: " + $bak) -Color Green
        } catch {
            Write-Out ("  Khong sao luu duoc APPDATA: " + $_.Exception.Message) -Color Yellow
        }
    }
    if (Test-Path -LiteralPath $localZgoDir) {
        Get-ChildItem -LiteralPath $localZgoDir -Filter "UiCache*" -ErrorAction SilentlyContinue | ForEach-Object {
            try {
                Remove-Item -LiteralPath $_.FullName -Recurse -Force -ErrorAction Stop
                Write-Out ("  Da xoa cache cu: " + $_.FullName) -Color Green
            } catch {
                Write-Out ("  Khong xoa duoc cache " + $_.FullName + ": " + $_.Exception.Message) -Color Yellow
            }
        }
    }

    # 5. Unblock target EXE
    if (-not [string]::IsNullOrWhiteSpace($targetExe) -and (Test-Path -LiteralPath $targetExe)) {
        try {
            Unblock-File -LiteralPath $targetExe -ErrorAction Stop
            Write-Out ("  Da Unblock file: " + $targetExe) -Color Green
        } catch {
            Write-Out ("  Unblock-File canh bao: " + $_.Exception.Message) -Color Yellow
        }
    }

    # 6. Re-run Live Launch Probe
    Invoke-LiveLaunchProbe -TargetExe $targetExe -Label "12. CHAY THU LAI SAU KHI DON DEP"
}

$savedPaths = Save-Report
Write-Host ""
Write-Host "Da luu bao cao chan doan tai:" -ForegroundColor Green
foreach ($sp in $savedPaths) {
    Write-Host ("  - " + $sp) -ForegroundColor White
}
