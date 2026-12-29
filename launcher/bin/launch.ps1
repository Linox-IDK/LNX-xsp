# Starts the game with the program in this folder and waits for it to end. The launcher runs it (LNX-xsp.exe, in
# the folder above) and shows what it says; it asks nothing itself.
#
#   -SeriesS      the game sees an Xbox Series S, else a Series X
#   -Resolution   the picture's size, as 1920x1080 (else the one saved in the F10 menu)
#   -Intro        keeps the game's intro video
#   -Safe         without the default switches, extra-env.txt and a dxgi.dll mod
#   -Diag         a detailed log, with the card's own times
#
# The game's folder is read from game-dir.txt, the frame-rate cap and the stream budget from options.ini, both in
# the package's folder, and the shader cache's folder from cache-dir.txt; the launcher writes all three. Saves,
# settings and logs are in %APPDATA%\GimzzyLarp.
param([switch]$Intro, [switch]$SeriesS, [string]$Resolution, [switch]$Diag, [switch]$Safe)
$ErrorActionPreference = 'Stop'
# The launcher shows this line.
trap { Write-Host "NOT STARTED: $($_.Exception.Message)"; exit 1 }
$bin = $PSScriptRoot
$here = Split-Path -Parent $bin
. (Join-Path $bin 'game-config.ps1')

# GIMZZY: where the shader cache goes: "default" (cache\ in the package's folder) or a path.
$pick = Join-Path $env:APPDATA 'GimzzyLarp\cache-dir.txt'
$local = Join-Path $here 'cache'
$cache = $null
if (Test-Path -LiteralPath $pick) {
    $saved = "$(Get-Content -LiteralPath $pick -Encoding UTF8 -TotalCount 1)".Trim()
    if ($saved -eq 'default') { $cache = $local }
    elseif ($saved -and (Test-Path -LiteralPath (Split-Path -Qualifier $saved))) { $cache = $saved }
    else { throw "the shader cache's folder '$saved' is not there: connect its drive, or choose another folder in the launcher (Files)" }
}
if (-not $cache) { throw 'choose where the shader cache goes in the launcher first (Files)' }
Write-Host "shader cache: $cache"

$gameFile = Join-Path $here 'game-dir.txt'
if (-not (Test-Path $gameFile)) { throw "choose the game's folder in the launcher first (Files)" }
$gameDir = (Get-Content $gameFile -TotalCount 1).Trim()
$title = Get-GameExe $gameDir
$titleId = Get-TitleId $here
if (-not $title -or -not $titleId) { throw "no game in ${gameDir}: choose its folder again in the launcher (Files)" }

# options.ini: `key = value` lines, `;` starts a comment. A key left out keeps the value below.
$ini = Join-Path $here 'options.ini'
$opt = @{ frame_rate = '60'; stream_budget = 'default'; recording_threads = 'default'; texture_disk_cache = 'default'; keyboard = 'on'; shader_wait = 'full'; ray_tracing = 'full'; graphics = 'default'; detailed_log = 'off' }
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
if ($opt['texture_disk_cache'] -notmatch '^(default|off|[1-9][0-9]{0,3})$') {
    throw "${ini}: texture_disk_cache is default, off or a number of GB (as 32), not $($opt['texture_disk_cache'])"
}


if ($opt['keyboard'] -notin 'on', 'off') { throw "${ini}: keyboard is on or off, not $($opt['keyboard'])" }

if ($opt['graphics'] -notin 'default', 'ultra') { throw "${ini}: graphics is default or ultra, not $($opt['graphics'])" }
if ($opt['ray_tracing'] -notin 'full', 'reduced', 'off') { throw "${ini}: ray_tracing is full, reduced or off, not $($opt['ray_tracing'])" }
if ($opt['shader_wait'] -notin 'full', 'skip') { throw "${ini}: shader_wait is full or skip, not $($opt['shader_wait'])" }

# Only these switches: none taken over from the shell this is started in.
Get-ChildItem env:LARP_* | ForEach-Object { Remove-Item "env:$($_.Name)" }
$extraEnv = Join-Path $PSScriptRoot 'extra-env.txt'
if ($Safe -and (Test-Path -LiteralPath (Join-Path $bin 'dxgi.dll'))) {
    # Another program's: put aside, not deleted. (The launcher takes the ultrawide mod's out itself.)
    Move-Item -LiteralPath (Join-Path $bin 'dxgi.dll') -Destination (Join-Path $bin 'dxgi.dll.off') -Force
    Write-Host 'SAFE START: bin\dxgi.dll (a mod) was renamed to dxgi.dll.off; rename it back to use it again'
}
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
$settings = Join-Path $env:LARP_DATA_DIR "$titleId\settings.ini"
if (Test-Path $settings) {
    $text = [IO.File]::ReadAllText($settings)
    $new = $text -replace '(?m)^frame_rate = default(?=\r?$)', "frame_rate = $($opt['frame_rate'])"
    if ($new -cne $text) { [IO.File]::WriteAllText($settings, $new) }
}
if ($opt['recording_threads'] -ne 'default') { $env:LARP_SUBRENDER_WORKERS = $opt['recording_threads'] }
# Intel Core Ultra (Arrow Lake / Meteor Lake) freeze for seconds with the default 8 recording threads: 5 fixes it
# (a tester's report). Only when options.ini leaves recording_threads at default.
if ($opt['recording_threads'] -eq 'default' -and (Get-CimInstance Win32_Processor | Select-Object -First 1 -ExpandProperty Name) -match 'Core\(TM\) Ultra') { if (-not $env:LARP_SUBRENDER_WORKERS) { $env:LARP_SUBRENDER_WORKERS = '5' } }
if ($opt['texture_disk_cache'] -ne 'default') { $env:LARP_DSTORAGE_CACHE_GB = $opt['texture_disk_cache'] -replace 'off', '0' }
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
    # Frame generation is set in the F10 menu. The mod keeps this file beside the program.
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
# lnx.exe; larp.exe is its name in older packages, used only where lnx.exe is not there.
$program = Join-Path $bin 'lnx.exe'
$older = Join-Path $bin 'larp.exe'
if (-not (Test-Path -LiteralPath $program) -and (Test-Path -LiteralPath $older)) { $program = $older }
$args_ = @('run', "`"$title`"", '--execute')
if ($SeriesS) { $args_ += @('--console', 'series-s') }
if ($opt['stream_budget'] -ne 'default') { $args_ += @('--stream-budget', $opt['stream_budget']) }
$args_ += '--'
if (-not $Intro) { $args_ += '-skipToIIS' }
Write-Host "game: $title, as an Xbox Series $(if ($SeriesS) { 'S' } else { 'X' })"
Write-Host "options.ini: $($opt['frame_rate']) frames a second, stream budget $($opt['stream_budget'])"
Write-Host "saves: $($env:LARP_DATA_DIR)"
Write-Host "log:  $log"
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

# The log's last lines say how the run ended, in words: the exit number alone tells a reader little.
function Add-Ending([int]$code, [TimeSpan]$ran, [string]$meaning) {
    $how = if ($code -eq 0) { 'the game closed normally' } elseif ($code -eq -1073741510) { 'the game''s window was closed' }
        elseif ($code -eq 199) { 'the game closed to start again (asked in the F10 menu)' } else { 'THE GAME CRASHED or stopped with an error' }
    $lines = @(
        ''
        "how it ended: $how"
        "  ended    : $((Get-Date).ToUniversalTime().ToString('yyyy-MM-dd HH:mm:ss')) UTC, after $([int][Math]::Floor($ran.TotalMinutes)) min $($ran.Seconds) s"
        "  exit code: $code (0x$('{0:X8}' -f $code))"
    )
    if ($meaning) { $lines += "  meaning  : $($meaning -replace "`n", "`n             ")" }
    Add-Content -LiteralPath $log -Value $lines
}

# Exit code 199 is F10 > Misc > Restart now: start the game again.
do {
    # The saves and settings, copied before each start; the last 5 copies are kept.
    $titleData = Join-Path $env:LARP_DATA_DIR $titleId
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
$since = Get-Date
$p = Start-Process -FilePath $program -ArgumentList $args_ -NoNewWindow -PassThru `
    -RedirectStandardOutput $log -RedirectStandardError "$log.err"
$null = $p.Handle
$p.WaitForExit()
# The program's own lines, each with its time, are the log; anything the game's code printed by
# itself follows them. Moved, not rewritten: a detailed log can be very large.
$printed = @(Get-Content -LiteralPath $log)
Move-Item -LiteralPath "$log.err" -Destination $log -Force
if ($printed.Count) { Add-Content -LiteralPath $log -Value (@('', 'printed by the game itself (no times):') + $printed) }
Write-Host "exit $($p.ExitCode)"
    $again = $p.ExitCode -eq 199
    $ran = (Get-Date) - $since
    # A run that ended badly gets its last lines below, once the reason is worked out.
    if ($p.ExitCode -in 0, 199, -1073741510) { Add-Ending $p.ExitCode $ran '' }
    if ($again) { Copy-Item -LiteralPath $log -Destination (Join-Path $logs 'play-before-restart.log') -Force; Write-Host 'restarting the game'; Start-Sleep -Seconds 2 }
} while ($again)
# The game died: say what the number means. (-1073741510: the window was closed.)
if ($p.ExitCode -ne 0 -and $p.ExitCode -ne -1073741510) {
    $why = switch ($p.ExitCode) {
        -1073741819 { 'Memory access crash. Try the NVIDIA setting (Help & tools), no ultrawide mod, no overlays (Afterburner, ReShade, recorders), then a safe start.' }
        -1073740791 { 'Something in the game stopped it at once, without saying what. Close overlays (Afterburner, ReShade, recorders); if it comes back, make a report.' }
        -2147483645 { 'Stopped at start or on an internal check. Turn the ultrawide mod off, and try Series X.' }
        -2005270523 { 'The graphics card was reset (device removed). Update the driver, remove any overclock.' }
        -2005270522 { 'The graphics card hung. Update the driver, remove any overclock, lower the settings.' }
        -1073741795 { 'This processor is too old: the game needs AVX2 (Intel 2013 or newer, any AMD Ryzen). If yours has it, make a report.' }
        -1073741515 { 'A file the game needs is missing. Unzip the whole download again.' }
        default { 'No known explanation for this number.' }
    }
    # LNX-xsp: two of these numbers do not say who stopped the game; the log's last lines do. The same
    # words as in the launcher (app/src/crash.rs).
    $end = @(Get-Content -LiteralPath $log -Tail 400 -ErrorAction SilentlyContinue)
    if ($p.ExitCode -eq -1073740791 -and ($end -match '; ending the process|larp: unimplemented import|panicked at')) {
        $why = 'The program hit an error of its own and stopped. This is not your PC''s fault: make a report.'
    }
    # That failure can take several lines.
    $failed = $end -join "`n"
    $at = $failed.LastIndexOf('host GPU failure: ')
    $failed = if ($at -ge 0) { $failed.Substring($at) }
    if ($p.ExitCode -eq -2005270523 -and $failed -and $failed -cnotmatch 'device removed|DEVICE_REMOVED|0x887A00(05|06|07|20)') {
        $why = if ($failed -match '0x8007000E') { 'The game ran out of video memory. Pick a lighter preset, and close other programs that use the graphics card.' }
        else { 'The program could not finish a step on the graphics card, and stopped. This is likely a fault of the program, not of your PC: make a report.' }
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
    $oom = $end |
        Select-String -Quiet -Pattern 'paging file is too small|LLVM ERROR: out of memory|memory allocation of \d+ bytes failed|refused to commit pages'
    if ($oom) { $why = 'Your PC ran out of memory (not the graphics driver). Close browsers and other big programs, and make the Windows page file bigger (32768 MB), then restart the PC.' }
    Add-Ending $p.ExitCode $ran $why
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
}
exit $p.ExitCode
