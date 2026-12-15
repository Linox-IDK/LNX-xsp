# Starts the game with the program in this folder, in its window, and waits for it to end. Started by
# series-x.cmd (the game sees an Xbox Series X) and series-s.cmd (which passes -SeriesS); both hand on
# -Intro, which keeps the game's intro video.
#
# The game's folder is read from game-dir.txt (configure.cmd writes it), the frame-rate cap and the
# stream budget from options.ini, both in the package's folder, at each launch. The shader cache, the
# game's saves and settings, and the log stay there too: cache\, data\, logs\play.log (written anew at
# each launch).
param([switch]$Intro, [switch]$SeriesS, [string]$Resolution, [switch]$ChooseCache, [switch]$Diag, [switch]$Safe)
$ErrorActionPreference = 'Stop'
$bin = $PSScriptRoot
$here = Split-Path -Parent $bin

# GIMZZY: where the shader cache goes. Asked before it is first built, and kept in
# %APPDATA%\GimzzyLarp\cache-dir.txt; change-cache.cmd asks again.
$pick = Join-Path $env:APPDATA 'GimzzyLarp\cache-dir.txt'
$local = Join-Path $here 'cache'
$cache = $null
if (-not $ChooseCache -and (Test-Path -LiteralPath $pick)) {
    $saved = "$(Get-Content -LiteralPath $pick -Encoding UTF8 -TotalCount 1)".Trim()
    if ($saved -eq 'default') { $cache = $local }
    elseif ($saved -and (Test-Path -LiteralPath (Split-Path -Qualifier $saved))) { $cache = $saved }
    else { Write-Host "shader cache: the saved folder '$saved' is not there" -ForegroundColor Yellow }
}
if (-not $cache) {
    Write-Host ''
    Write-Host 'Where should the shader cache go? It grows to several GB.' -ForegroundColor Cyan
    Get-PSDrive -PSProvider FileSystem | Where-Object { $_.Free } | ForEach-Object { Write-Host ("  {0}:  {1:N0} GB free" -f $_.Name, ($_.Free / 1GB)) }
    Write-Host "  1. This game folder ($local)"
    Write-Host '  2. Another drive or folder'
    do { $n = "$(Read-Host 'Number (Enter = 1)')".Trim() } until ($n -in '', '1', '2')
    if ($n -eq '2') {
        do {
            $to = "$(Read-Host 'Folder, as D:\LarpCache (Enter = cancel)')".Trim().Trim('"')
            $ok = $to -eq '' -or ($to -match '^[A-Za-z]:\\' -and (Test-Path -LiteralPath $to.Substring(0, 3)))
            if (-not $ok) { Write-Host 'Type a full path on a drive that exists.' }
        } until ($ok)
        if ($to) { $cache = Join-Path $to 'GimzzyLarpCache' }
    }
    if (-not $cache) { $cache = $local }
    # A cache built here before goes along, into an empty folder only.
    if ($cache -ne $local -and (Test-Path -LiteralPath $local) -and -not $cache.StartsWith("$local\", 'OrdinalIgnoreCase') -and -not (Get-ChildItem -LiteralPath $cache -Force -ErrorAction SilentlyContinue)) {
        Write-Host "shader cache: moving what is already built to $cache (can take a few minutes)"
        robocopy $local $cache /E /MOVE /NFL /NDL /NJH /NJS /NP /R:1 /W:1 | Out-Null
        if ($LASTEXITCODE -ge 8) { throw "moving the shader cache failed (robocopy $LASTEXITCODE): it is partly in $local and partly in $cache" }
    }
    New-Item -ItemType Directory -Force (Split-Path -Parent $pick), $cache | Out-Null
    Set-Content -LiteralPath $pick -Encoding UTF8 -Value $(if ($cache -eq $local) { 'default' } else { $cache })
}
Write-Host "shader cache: $cache"
if ($ChooseCache) { exit 0 }


$gameFile = Join-Path $here 'game-dir.txt'
if (-not (Test-Path $gameFile)) { throw 'no game-dir.txt: run configure.cmd first' }
$gameDir = (Get-Content $gameFile -TotalCount 1).Trim()
$title = Join-Path $gameDir 'game_scarlett_master.exe'
if (-not (Test-Path -LiteralPath $title)) { throw "no game at ${title}: run configure.cmd again" }

# options.ini: `key = value` lines, `;` starts a comment. A key left out keeps the value below.
$ini = Join-Path $here 'options.ini'
$opt = @{ frame_rate = '60'; stream_budget = 'default'; recording_threads = 'default'; keyboard = 'on'; shader_wait = 'full'; ray_tracing = 'full'; graphics = 'default'; detailed_log = 'off' }
if (Test-Path $ini) {
    foreach ($line in Get-Content $ini) {
        $t = ($line -replace '[;#].*$', '').Trim()
        if (-not $t) { continue }
        $k, $v = $t -split '=', 2 | ForEach-Object { $_.Trim().ToLowerInvariant() }
        # Keys this script does not know (the launcher writes more of its own into options.ini) are left alone.
        if ($null -eq $v -or -not $opt.ContainsKey($k)) { continue }
        $opt[$k] = $v
    }
}
if ($opt['frame_rate'] -notin '30', '40', '60') {
    throw "${ini}: frame_rate is 30, 40 or 60, not $($opt['frame_rate'])"
}
if ($opt['stream_budget'] -notmatch '^(default|[1-9][0-9]{0,6})$') {
    throw "${ini}: stream_budget is default or a number of MB (as 2000), not $($opt['stream_budget'])"
}

if ($opt['recording_threads'] -notmatch '^(default|[5-8])$') {
    throw "${ini}: recording_threads is default or 5 to 8, not $($opt['recording_threads'])"
}


if ($opt['keyboard'] -notin 'on', 'off') { throw "${ini}: keyboard is on or off, not $($opt['keyboard'])" }

if ($opt['graphics'] -notin 'default', 'ultra') { throw "${ini}: graphics is default or ultra, not $($opt['graphics'])" }
if ($opt['ray_tracing'] -notin 'full', 'reduced', 'off') { throw "${ini}: ray_tracing is full, reduced or off, not $($opt['ray_tracing'])" }
if ($opt['shader_wait'] -notin 'full', 'skip') { throw "${ini}: shader_wait is full or skip, not $($opt['shader_wait'])" }

# Only these switches: none taken over from the shell this is started in.
Get-ChildItem env:LARP_* | ForEach-Object { Remove-Item "env:$($_.Name)" }
$extraEnv = Join-Path $PSScriptRoot 'extra-env.txt'
if ($Safe) { Remove-Item -LiteralPath (Join-Path $PSScriptRoot 'dxgi.dll') -Force -ErrorAction SilentlyContinue }
if ($Safe) { $env:LARP_DEFAULTS = 'off'; Write-Host 'SAFE START: every default switch and extra-env.txt are off' }
elseif (Test-Path $extraEnv) { foreach ($ln in Get-Content $extraEnv) { if ($ln -match '^\s*((?:LARP|LNX)_\w+)\s*=\s*(.*?)\s*$') { Set-Item -Path "env:$($Matches[1])" -Value $Matches[2] } } }
$env:LARP_CACHE_DIR = $cache
# GIMZZY: saves, settings and logs live in %APPDATA%\GimzzyLarp. A data folder from an earlier
# version beside this script's folder is copied there the first time, and left where it is.
$home_ = Join-Path $env:APPDATA 'GimzzyLarp'
$env:LARP_DATA_DIR = Join-Path $home_ 'data'
$oldData = Join-Path $here 'data'
if (-not (Test-Path $env:LARP_DATA_DIR) -and (Test-Path $oldData)) {
    New-Item -ItemType Directory -Force $home_ | Out-Null
    $copy = "$($env:LARP_DATA_DIR).copying"
    if (Test-Path $copy) { Remove-Item -LiteralPath $copy -Recurse -Force }
    Copy-Item -LiteralPath $oldData -Destination $copy -Recurse
    Rename-Item -LiteralPath $copy -NewName 'data'
    Write-Host "saves: copied from $oldData to $($env:LARP_DATA_DIR)"
}
# GIMZZY: the frame cap is set in the F10 menu. A settings.ini from before gets options.ini's value once.
$settings = Join-Path $env:LARP_DATA_DIR '7952987A\settings.ini'
if (Test-Path $settings) {
    $text = [IO.File]::ReadAllText($settings)
    $new = $text -replace '(?m)^frame_rate = default(?=\r?$)', "frame_rate = $($opt['frame_rate'])"
    if ($new -cne $text) { [IO.File]::WriteAllText($settings, $new) }
}
if ($opt['recording_threads'] -ne 'default') { $env:LARP_SUBRENDER_WORKERS = $opt['recording_threads'] }
# Intel Core Ultra (Arrow Lake / Meteor Lake) freeze for seconds with the default 8 recording threads: 5 fixes it
# (a tester's report). Only when options.ini leaves recording_threads at default.
if ($opt['recording_threads'] -eq 'default' -and (Get-CimInstance Win32_Processor | Select-Object -First 1 -ExpandProperty Name) -match 'Core\(TM\) Ultra') { if (-not $env:LARP_SUBRENDER_WORKERS) { $env:LARP_SUBRENDER_WORKERS = '5' } }
if ($opt['keyboard'] -eq 'on') { $env:LARP_MNK_BINDINGS = Join-Path $bin 'bindings.ini' }
if ($opt['shader_wait'] -eq 'skip') { $env:LARP_PIPELINE_WAIT = '0' }
if ($opt['ray_tracing'] -in 'reduced', 'off') { $env:LARP_RAY_TRACING = $opt['ray_tracing'] }
if ($opt['graphics'] -eq 'ultra') { $env:LARP_GRAPHICS = 'ultra' }
# No size given: use the one saved in the F10 menu.
if (-not $Resolution -and (Test-Path -LiteralPath $settings)) {
    $mode = Select-String -LiteralPath $settings -Pattern '^\s*resolution\s*=\s*(\d{3,5}x\d{3,5})\s*(?:[;#].*)?$' | Select-Object -Last 1
    if ($mode) { $Resolution = $mode.Matches[0].Groups[1].Value }
}
if ($Resolution) { $env:LARP_RESOLUTION = $Resolution }
# More in the log: where the frame time goes (timing reports every 5 s) and the card's own pass times.
# Only with -Diag: both cost frame time (a timestamp query around every pass, a debug line for each audio packet).
if ($Diag -or $opt['detailed_log'] -eq 'on') {
    $env:LARP_LOG = 'info,larp=trace'
    $env:LARP_CARD_TIMES = '1'
}
$env:LARP_DLSS_PATH = Join-Path $bin 'dlss'
$env:LARP_FSR_PATH = Join-Path $bin 'fsr'
# MFG Unlocker (someone else's mod, not included): used if you put it at bin\mfg\MFGUnlocker.dll.
$mfg = Join-Path $bin 'mfg\MFGUnlocker.dll'
if (Test-Path $mfg) {
    $env:LARP_MFG_UNLOCKER_DLL = $mfg
    # The mod's own Backspace menu is taken away: its key becomes F24 (135), which keyboards lack.
    # Frame generation is set in the F10 menu. The mod keeps this file beside larp.exe.
    $ui = Join-Path $bin 'RTX40MFG-UI.ini'
    $lines = @(); if (Test-Path $ui) { $lines = @(Get-Content $ui | Where-Object { $_ -notmatch '^\s*(ToggleKey|FirstLaunchMenuShown)\s*=' }) }
    if ($lines -notcontains '[Overlay]') { $lines += '[Overlay]' }
    $out = foreach ($line in $lines) { $line; if ($line -eq '[Overlay]') { 'ToggleKey=135'; 'FirstLaunchMenuShown=1' } }
    Set-Content -LiteralPath $ui -Encoding ascii -Value $out
}

$logs = Join-Path $home_ 'logs'
New-Item -ItemType Directory -Force $env:LARP_CACHE_DIR, $env:LARP_DATA_DIR, $logs | Out-Null
$log = Join-Path $logs 'play.log'
Set-Location $here
$args_ = @('run', "`"$title`"", '--execute')
if ($SeriesS) { $args_ += @('--console', 'series-s') }
if ($opt['stream_budget'] -ne 'default') { $args_ += @('--stream-budget', $opt['stream_budget']) }
$args_ += '--'
if (-not $Intro) { $args_ += '-skipToIIS' }
Write-Host "game: $title, as an Xbox Series $(if ($SeriesS) { 'S' } else { 'X' })"
Write-Host "options.ini: $($opt['frame_rate']) frames a second, stream budget $($opt['stream_budget'])"
Write-Host "saves: $($env:LARP_DATA_DIR)"
Write-Host "log:  $log"
# GIMZZY V4.5: the NVIDIA driver setting is checked at EVERY start, not only the first. A clean driver
# reinstall (or an NVIDIA profile reset) wipes it, and without it the game crashes (device removed).
# nvidia-profile.ps1 -Status only reads: exit 0 = set (or no NVIDIA driver), 1 = missing.
$nvapi = Join-Path $env:SystemRoot 'System32\nvapi64.dll'
if (-not $ChooseCache -and (Test-Path -LiteralPath $nvapi)) {
    $nvAsked = Join-Path $env:APPDATA 'GimzzyLarp\nvidia-asked.txt'
    $nvScript = Join-Path $bin 'nvidia-profile.ps1'
    $nvCmd = Join-Path $here 'nvidia-profile.cmd'
    try {
        $nvWhy = "$(& powershell -NoProfile -ExecutionPolicy Bypass -File $nvScript -Status)"
        $nvState = $LASTEXITCODE
    } catch { $nvState = 0; $nvWhy = '' }
    if ($nvState -eq 2) { Write-Host "NVIDIA setting: $nvWhy" -ForegroundColor Yellow }
    if ($nvState -eq 1) {
        $nvSaid = if (Test-Path -LiteralPath $nvAsked) { "$(Get-Content -LiteralPath $nvAsked -TotalCount 1)" } else { '' }
        Write-Host ''
        Write-Host 'The NVIDIA driver setting the game needs is MISSING (a clean driver install removes it).' -ForegroundColor Yellow
        Write-Host "  why: $nvWhy" -ForegroundColor Yellow
        if ($nvSaid -like '*no*') {
            Write-Host 'You said no to it earlier. If the game crashes, run nvidia-profile.cmd (asks for administrator).' -ForegroundColor Yellow
        } else {
            Write-Host 'Setting it again now: Windows will ask for administrator rights, answer Yes.' -ForegroundColor Cyan
            try {
                Start-Process -FilePath $nvCmd -Verb RunAs -Wait
                $nvWhy = "$(& powershell -NoProfile -ExecutionPolicy Bypass -File $nvScript -Status)"
                if ($LASTEXITCODE -eq 0) { Write-Host "NVIDIA setting: $nvWhy" -ForegroundColor Green }
                else {
                    Write-Host "NVIDIA setting: still missing ($nvWhy)." -ForegroundColor Red
                    Write-Host '  1. Run nvidia-profile.cmd, answer Yes, and read the line it prints (send it when asking for help).' -ForegroundColor Red
                    Write-Host '  2. NVIDIA App: turn off automatic game optimization, it can undo the setting.' -ForegroundColor Red
                    Write-Host '  3. Manual fix: NVIDIA Profile Inspector, profile with larp.exe, setting 0x001ABC0F = 0x40000000, Apply.' -ForegroundColor Red
                }
            } catch {
                Write-Host "NVIDIA setting not set: $($_.Exception.Message). The game may crash; run nvidia-profile.cmd." -ForegroundColor Red
            }
        }
    }
}

# LNX-xsp: the newest release on GitHub, looked up at most once a day (3 s at most), for F10's
# "Update available" line. Only the public release list is read. LARP_NO_UPDATE_CHECK=1 turns it off.
if ($env:LARP_NO_UPDATE_CHECK -ne '1') {
    try {
        $seen = Join-Path $env:APPDATA 'GimzzyLarp\latest-release.txt'
        if (-not (Test-Path -LiteralPath $seen) -or (Get-Item -LiteralPath $seen).LastWriteTime -lt (Get-Date).AddDays(-1)) {
            $r = Invoke-RestMethod -Uri 'https://api.github.com/repos/Linox-IDK/LNX-xsp/releases/latest' -TimeoutSec 3 -Headers @{ 'User-Agent' = 'LNX-xsp-launcher' }
            New-Item -ItemType Directory -Force (Split-Path $seen) | Out-Null
            Set-Content -LiteralPath $seen -Encoding ascii -Value ([string]$r.tag_name).TrimStart('v')
        }
        $env:LARP_LATEST_RELEASE = "$(Get-Content -LiteralPath $seen -TotalCount 1)".Trim()
    }
    catch { }
}

# LNX-xsp: Re-BAR (Resizable BAR) check on NVIDIA cards. With it on, nvidia-smi's BAR1 window is
# about the card's whole VRAM; with it off, 256 MiB, and the game streams far slower. Only a warning.
# LARP_NO_REBAR_CHECK=1 turns it off.
if ($env:LARP_NO_REBAR_CHECK -ne '1') {
    try {
        $smi = Get-Command nvidia-smi -ErrorAction SilentlyContinue
        if ($smi) {
            $q = & $smi.Source --query-gpu=memory.total --format=csv,noheader,nounits 2>$null | Select-Object -First 1
            $bar = (& $smi.Source -q -d MEMORY 2>$null | Out-String)
            if ($q -and $bar -match 'BAR1 Memory Usage\s+Total\s*:\s*(\d+)\s*MiB') {
                $bar1 = [int]$Matches[1]; $vram = [int]"$q".Trim()
                if ($bar1 -lt 1024 -and $vram -gt 2048) {
                    Write-Host ''
                    Write-Host 'WARNING: Re-BAR (Resizable BAR) is OFF on this PC.' -ForegroundColor Yellow
                    Write-Host '  It is STRONGLY recommended: without it the game loads textures much slower and stutters.' -ForegroundColor Yellow
                    Write-Host '  Turn on "Re-Size BAR Support" and "Above 4G Decoding" in your BIOS (CSM must be off).' -ForegroundColor Yellow
                    Write-Host ''
                }
            }
        }
    }
    catch { }
}

# Exit code 199 is F10 > Misc > Restart now: start the game again.
do {
    # The saves and settings, copied before each start; the last 5 copies are kept.
    $titleData = Join-Path $env:LARP_DATA_DIR '7952987A'
    if (Test-Path (Join-Path $titleData 'saves')) {
        try {
            $backups = Join-Path $home_ 'save-backups'
            $dest = Join-Path $backups (Get-Date -Format 'yyyyMMdd-HHmmss')
            New-Item -ItemType Directory -Force $dest | Out-Null
            foreach ($n in 'saves', 'storage', 'settings.ini') {
                $from = Join-Path $titleData $n
                if (Test-Path $from) { Copy-Item -LiteralPath $from -Destination $dest -Recurse -Force }
            }
            Get-ChildItem -LiteralPath $backups -Directory | Where-Object Name -match '^\d{8}-\d{6}$' |
                Sort-Object Name -Descending | Select-Object -Skip 5 | Remove-Item -Recurse -Force
            Write-Host "saves backed up: $dest"
        }
        catch { Write-Host "save backup failed: $($_.Exception.Message)" -ForegroundColor Yellow }
    }
# The logs of earlier runs are kept in logs\previous (the last 10 files), so a new start does not wipe them.
    try {
        $old = Join-Path $logs 'previous'
        # Moved, not rewritten: a detailed log can be very large.
        foreach ($f in $log, "$log.err") {
            if (-not (Test-Path -LiteralPath $f)) { continue }
            New-Item -ItemType Directory -Force $old | Out-Null
            $name = 'play-{0:yyyyMMdd-HHmmss}{1}.log' -f (Get-Item -LiteralPath $f).LastWriteTime, $(if ($f -like '*.err') { '-err' })
            Move-Item -LiteralPath $f -Destination (Join-Path $old $name) -Force
        }
        Get-ChildItem -LiteralPath $old -Filter 'play-*.log' -ErrorAction SilentlyContinue | Sort-Object Name -Descending |
            Select-Object -Skip 10 | Remove-Item -Force
    }
    catch { Write-Host "keeping the last log failed: $($_.Exception.Message)" -ForegroundColor Yellow }
$p = Start-Process -FilePath (Join-Path $bin 'larp.exe') -ArgumentList $args_ -NoNewWindow -PassThru `
    -RedirectStandardOutput $log -RedirectStandardError "$log.err"
$null = $p.Handle
$p.WaitForExit()
Get-Content "$log.err" | Add-Content $log
Remove-Item -LiteralPath "$log.err"
Write-Host "exit $($p.ExitCode)"
    $again = $p.ExitCode -eq 199
    if ($again) { Copy-Item -LiteralPath $log -Destination (Join-Path $logs 'play-before-restart.log') -Force; Write-Host 'restarting the game'; Start-Sleep -Seconds 2 }
} while ($again)
# The game died: say what the number means, and offer the log zip. (-1073741510: the window was closed.)
if ($p.ExitCode -ne 0 -and $p.ExitCode -ne -1073741510) {
    $why = switch ($p.ExitCode) {
        -1073741819 { 'Memory access crash. Try: nvidia-profile.cmd, no ultrawide mod, close overlays (Afterburner, ReShade, recorders), then play-safe.cmd.' }
        -1073740791 { 'The graphics driver stopped the game. Run fix-gpu.cmd.' }
        -2147483645 { 'Stopped at start or on an internal check. Pick No for the ultrawide mod, and try Series X.' }
        -2005270523 { 'The graphics card was reset (device removed). Update the driver, remove any overclock.' }
        -2005270522 { 'The graphics card hung. Update the driver, remove any overclock, lower the settings.' }
        -1073741515 { 'A file the game needs is missing. Unzip the whole download again.' }
        default { 'No known explanation for this number.' }
    }
    # LNX-xsp: the game's own file check stops it with this number when its files were changed (mods).
    # Archives written after the game was installed, or common mod loaders in its folder, give it away.
    if ($p.ExitCode -eq -2147483645 -and $env:LARP_NO_MOD_HINT -ne '1') {
        try {
            $installed = (Get-Item -LiteralPath (Join-Path $gameDir 'MicrosoftGame.config')).LastWriteTime.AddDays(1)
            $changed = @(Get-ChildItem -LiteralPath $gameDir -Recurse -Filter '*.rpf' -File -ErrorAction SilentlyContinue |
                Where-Object LastWriteTime -gt $installed | Sort-Object LastWriteTime -Descending)
            $loaders = @(Get-ChildItem -LiteralPath $gameDir -File -ErrorAction SilentlyContinue |
                Where-Object { $_.Name -match '^(dinput8|version|winmm)\.dll$|\.asi$|^scripthook' })
            if ($changed.Count -or $loaders.Count -or (Test-Path -LiteralPath (Join-Path $gameDir 'mods'))) {
                $why = 'Your game files look MODIFIED, and the game''s own file check stopped it. Put back the original files (or reinstall the game), then try again.'
                foreach ($f in @($changed | Select-Object -First 3) + $loaders) {
                    $why += "`n  changed: $($f.FullName.Substring($gameDir.Length).TrimStart('\'))"
                }
            }
        }
        catch { }
    }
    # Out of memory ends the game with the same numbers as a driver fault: the log's last lines tell them apart.
    $oom = Get-Content -LiteralPath $log -Tail 400 -ErrorAction SilentlyContinue |
        Select-String -Quiet -Pattern 'paging file is too small|LLVM ERROR: out of memory|memory allocation of \d+ bytes failed|refused to commit pages'
    if ($oom) { $why = 'Your PC ran out of memory (not the graphics driver). Close browsers and other big programs, and make the Windows page file bigger (32768 MB), then restart the PC.' }
    # LNX-xsp: crash logs are kept apart (the last 5), so later good runs do not rotate them away.
    try {
        $crashes = Join-Path $logs 'crashes'
        New-Item -ItemType Directory -Force $crashes | Out-Null
        Copy-Item -LiteralPath $log -Destination (Join-Path $crashes ('crash-{0:yyyyMMdd-HHmmss}-{1}.log' -f (Get-Date), $p.ExitCode)) -Force
        Get-ChildItem -LiteralPath $crashes -Filter 'crash-*.log' | Sort-Object Name -Descending | Select-Object -Skip 5 | Remove-Item -Force
    }
    catch { }
    Write-Host ""
    Write-Host "THE GAME CLOSED WITH ERROR $($p.ExitCode)" -ForegroundColor Red
    Write-Host "crash log kept: $crashes" -ForegroundColor DarkGray
    Write-Host $why -ForegroundColor Yellow
    try {
        if ((Read-Host 'Make a zip of the log on your Desktop for a bug report? (y/n)') -match '^\s*y') {
            & (Join-Path $PSScriptRoot 'send-logs.ps1')
        }
    }
    catch { }
}
exit $p.ExitCode
