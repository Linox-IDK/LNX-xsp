# GIMZZY launch check: finds why the game exits at once (exit code -1073740791 / 0x887A0004 and friends)
# and fixes what it safely can. Asks before it changes anything.
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $PSScriptRoot
$bin = Join-Path $here 'bin'
. (Join-Path $bin 'game-config.ps1')
$problems = 0

function Say([string]$tag, [string]$text, [string]$colour) { Write-Host ("  [{0}] " -f $tag) -NoNewline -ForegroundColor $colour; Write-Host $text }
function Ok([string]$text) { Say ' ok ' $text Green }
function Bad([string]$text) { $script:problems++; Say 'FIX ' $text Yellow }
function Info([string]$text) { Say ' .. ' $text DarkGray }
function Ask([string]$q) { (Read-Host "  $q [y/N]") -match '^(y|yes)$' }

Write-Host ''
Write-Host '  GIMZZY launch check' -ForegroundColor Cyan
Write-Host '  -------------------' -ForegroundColor DarkGray

# 1. Windows
$build = [Environment]::OSVersion.Version.Build
if ($build -ge 19045) { Ok "Windows build $build" } else { Bad "Windows build $build is too old: update to Windows 10 22H2 or Windows 11" }

# 2. Files
$need = 'larp.exe', 'SDL3.dll', 'D3D12\D3D12Core.dll'
foreach ($n in $need) {
    $p = Join-Path $bin $n
    if (Test-Path -LiteralPath $p) { Ok "bin\$n is there" }
    else { Bad "bin\$n is missing: your antivirus may have quarantined it. Restore it (or add this folder to its exclusions), or unpack the zip again" }
}

# 3. Downloaded-file blocks
$blocked = @(Get-ChildItem -LiteralPath $bin -Recurse -File -ErrorAction SilentlyContinue | Where-Object { Get-Item -LiteralPath $_.FullName -Stream Zone.Identifier -ErrorAction SilentlyContinue })
if ($blocked.Count -eq 0) { Ok 'no file is marked as downloaded from the internet' }
else {
    Bad "$($blocked.Count) file(s) in bin\ are marked as downloaded (Windows may refuse to load them)"
    if (Ask 'Remove the mark from them?') { $blocked | Unblock-File; Ok 'unblocked' }
}

# 4. Graphics cards
$cards = @(Get-CimInstance Win32_VideoController | Where-Object { $_.Name -and $_.Name -notmatch 'Basic|Remote|Virtual' })
foreach ($c in $cards) { Info "$($c.Name), driver $($c.DriverVersion)" }
$nvidia = @($cards | Where-Object { $_.Name -match 'NVIDIA' })
$other = @($cards | Where-Object { $_.Name -notmatch 'NVIDIA' })
if ($nvidia.Count -eq 0) { Bad 'no NVIDIA card was found: larp needs one (a current driver too)' }
elseif ($other.Count -gt 0) {
    Info 'another graphics adapter is present (a laptop or an iGPU): Windows may start the game on that one'
}

# 5. Make Windows use the strong card for the game
$prefKey = 'HKCU:\Software\Microsoft\DirectX\UserGpuPreferences'
$targets = @((Join-Path $bin 'larp.exe'))
$gameFile = Join-Path $here 'game-dir.txt'
if (Test-Path $gameFile) { $exe = Get-GameExe ((Get-Content $gameFile -TotalCount 1).Trim()); if ($exe) { $targets += $exe } }
$set = @()
foreach ($t in $targets) {
    $cur = $null
    if (Test-Path $prefKey) { $cur = (Get-ItemProperty -Path $prefKey -Name $t -ErrorAction SilentlyContinue).$t }
    if ($cur -match 'GpuPreference=2') { Ok "Windows already uses the high-performance GPU for $(Split-Path -Leaf $t)" } else { $set += $t }
}
if ($set.Count -gt 0) {
    Bad "Windows' graphics preference for $(($set | ForEach-Object { Split-Path -Leaf $_ }) -join ', ') is not high performance"
    if (Ask 'Set it to high performance (your account only, Settings > Display > Graphics)?') {
        if (-not (Test-Path $prefKey)) { New-Item -Path $prefKey -Force | Out-Null }
        foreach ($t in $set) { New-ItemProperty -Path $prefKey -Name $t -Value 'GpuPreference=2;' -PropertyType String -Force | Out-Null }
        Ok 'done'
    }
}

Write-Host ''
if ($problems -eq 0) { Write-Host '  Nothing wrong found. If it still exits at once, send logs from %APPDATA%\GimzzyLarp\logs.' -ForegroundColor Green }
else { Write-Host "  $problems thing(s) flagged above. Run play.cmd again." -ForegroundColor Yellow }
Write-Host ''
