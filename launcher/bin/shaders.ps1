# LNX-xsp: will the next launch compile shaders, and how far is a compile that runs now.
$ErrorActionPreference = 'Stop'
$root   = Split-Path $PSScriptRoot -Parent
$exe    = Join-Path $PSScriptRoot 'larp.exe'
$envf   = Join-Path $PSScriptRoot 'extra-env.txt'
$home_  = Join-Path $env:APPDATA 'GimzzyLarp'
# The shader cache folder, as launch.ps1 picks it (change-cache.cmd sets it).
$cache  = Join-Path $root 'cache'
$pick   = Join-Path $home_ 'cache-dir.txt'
if (Test-Path -LiteralPath $pick) {
    $saved = "$(Get-Content -LiteralPath $pick -Encoding UTF8 -TotalCount 1)".Trim()
    if ($saved -and $saved -ne 'default') { $cache = $saved }
}
$marker = Join-Path $cache 'shaders-ready.txt'
$snap   = Join-Path $home_ 'shader-switches.last'
$log    = Join-Path $home_ 'logs\play.log'

# The switches that change the translated shaders (a change = full recompile).
$shaderSwitch = '^(LARP_LEGACY_MUL|LARP_SHADER_[A-Z_]+|LARP_F16_[A-Z_]+|LARP_WAVE[A-Z_]*|LARP_NO_[A-Z_]+|LARP_DEPTH_OF_FIELD|LARP_DARK_EDGES|LARP_HEAT_HAZE|LARP_SAMPLER_ORDER|LARP_VODKA_SHADERS)='
function Get-ShaderLines {
    if (-not (Test-Path $envf)) { return '' }
    return ((Get-Content $envf | Where-Object { $_ -match $shaderSwitch } | Sort-Object) -join "`n")
}

$running = Get-Process -Name larp -ErrorAction SilentlyContinue
Write-Host "Shader cache: $cache" -ForegroundColor Cyan

if ($running) {
    # Live: "(N being made)" in the 5 s fps lines of play.log.
    $lines = @(Get-Content $log -Tail 4000 | Where-Object { $_ -match '^(\S+)Z .*?(\d+) draws/frame; dropped per frame: \d+ without a host pipeline \((\d+) being made\)' } |
        ForEach-Object { [pscustomobject]@{ t = [datetime]$matches[1]; draws = [int]$matches[2]; left = [int]$matches[3] } })
    if (-not $lines.Count) { Write-Host 'Game is running, no progress lines yet (still starting).'; exit 0 }
    $now = $lines[-1]
    if ($now.left -lt 50) {
        Write-Host 'Game is running: nothing left to compile.' -ForegroundColor Green
        if ($now.draws -lt 500) { Write-Host 'Safe to load in.' }
        exit 0
    }
    Write-Host ("Game is running: {0} pipelines still being made." -f $now.left) -ForegroundColor Yellow
    $back = $lines | Where-Object { ($now.t - $_.t).TotalSeconds -ge 60 } | Select-Object -Last 1
    if ($back -and $back.left -gt $now.left) {
        $perMin = ($back.left - $now.left) / ($now.t - $back.t).TotalMinutes
        Write-Host ("Pace: about {0:N0} a minute, about {1:N0} min left." -f $perMin, ($now.left / $perMin))
    } else {
        Write-Host 'Pace: not known yet (run this again in a minute).'
    }
    if ($now.draws -lt 500) { Write-Host 'Wait for the "Compiling pipelines" box to go before loading in, or the world stays black.' }
    exit 0
}

# Not running: what the next launch will do.
if (-not (Test-Path -LiteralPath $marker)) {
    Write-Host 'Next launch: FULL compile (no finished compile on record). Plan on ~30 min.' -ForegroundColor Yellow
    exit 0
}
$ready = (Get-Item $marker).LastWriteTime
$built = (Get-Item $exe).LastWriteTime
$lines = Get-ShaderLines
if ($built -gt $ready) {
    Write-Host ("Next launch: maybe a compile. larp.exe ({0:g}) is newer than the last finished compile ({1:g}): it compiles again only if the new build changed the shader code." -f $built, $ready) -ForegroundColor Yellow
    exit 0
}
if (Test-Path $snap) {
    $before = (Get-Content $snap -Raw).Trim()
    if ($before -ne $lines.Trim()) {
        Write-Host 'Next launch: FULL compile. Shader switches changed since the last finished compile:' -ForegroundColor Yellow
        Write-Host "  then: $($before -replace "`n", ', ')"
        Write-Host "  now:  $($lines -replace "`n", ', ')"
        exit 0
    }
} elseif ((Get-Item $envf).LastWriteTime -gt $ready) {
    Write-Host 'Next launch: probably ready, but extra-env.txt changed after the last compile; if a shader switch changed it compiles again.' -ForegroundColor Yellow
    Set-Content -LiteralPath $snap -Value $lines -Encoding ascii
    exit 0
}
Set-Content -LiteralPath $snap -Value $lines -Encoding ascii
Write-Host ("Next launch: READY, no shader compile (last finished {0:g})." -f $ready) -ForegroundColor Green
if ($lines) { Write-Host "Shader switches: $($lines -replace "`n", ', ')" }
