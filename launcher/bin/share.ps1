# GIMZZY: settings and keys as one file to share (export-settings.cmd / import-settings.cmd).
# The format is the one CNF's larp writes ([larp-settings], [settings], [bindings]).
param([switch]$Import, [string]$File, [string]$DataDir, [string]$BindingsFile)
$ErrorActionPreference = 'Stop'
if (-not $DataDir) {
    . (Join-Path $PSScriptRoot 'game-config.ps1')
    $id = Get-TitleId (Split-Path -Parent $PSScriptRoot)
    $data = Join-Path $env:APPDATA 'GimzzyLarp\data'
    # No game-dir.txt: the one title folder under data that holds a settings.ini.
    if (-not $id) { $id = Get-ChildItem -LiteralPath $data -Directory -ErrorAction SilentlyContinue | Where-Object { Test-Path (Join-Path $_.FullName 'settings.ini') } | Select-Object -First 1 -ExpandProperty Name }
    if (-not $id) { throw 'no title folder with a settings.ini under the data folder: start the game once first' }
    $DataDir = Join-Path $data $id
}
if (-not $BindingsFile) { $BindingsFile = Join-Path $PSScriptRoot 'bindings.ini' }
$ini = Join-Path $DataDir 'settings.ini'
if (-not $File) { $File = Join-Path ([Environment]::GetFolderPath('Desktop')) 'larp-settings-export.ini' }
# Never shared: the screen's size and the switches for one card.
$excluded = 'resolution', 'dlss_mfg_unlock', 'mfg_unlocker'
$utf8 = New-Object Text.UTF8Encoding $false
$pair = '^\s*([^;#\[\s=][^=]*?)\s*=\s*([^;#]*?)\s*(?:[;#].*)?$'

if (-not (Test-Path -LiteralPath $ini)) { throw "no settings.ini yet ($ini): start the game once first" }

if (-not $Import) {
    $out = @('; larp settings, to share: import-settings.cmd', '[larp-settings]', 'format = larp-settings', 'version = 1', '', '[settings]')
    $n = 0
    foreach ($line in [IO.File]::ReadAllLines($ini)) {
        if ($line -match $pair -and $excluded -notcontains $matches[1] -and $matches[2] -ne 'default') {
            $out += "$($matches[1]) = $($matches[2])"
            $n++
        }
    }
    if (Test-Path -LiteralPath $BindingsFile) {
        $out += '', '[bindings]'
        foreach ($line in [IO.File]::ReadAllLines($BindingsFile)) {
            if ($line -match $pair) { $out += "$($matches[1]) = $($matches[2])" }
        }
    }
    [IO.File]::WriteAllLines($File, [string[]]$out, $utf8)
    Write-Host "Exported $n settings and your keys to $File" -ForegroundColor Green
    return
}

if (Get-Process larp -ErrorAction SilentlyContinue) { throw 'close the game first, or it writes its own settings over the imported ones' }
if (-not (Test-Path -LiteralPath $File)) { throw "no file to import: $File (drag it onto import-settings.cmd)" }
if ((Get-Item -LiteralPath $File).Length -gt 1MB) { throw 'that is not a settings file (too big)' }
$section = ''; $settings = @{}; $keys = [ordered]@{}; $format = ''
foreach ($line in [IO.File]::ReadAllLines($File)) {
    if ($line -match '^\s*\[(.+)\]\s*$') { $section = $matches[1].Trim().ToLower(); continue }
    if ($line -notmatch $pair) { continue }
    $k = $matches[1]; $v = $matches[2]
    if ($section -eq 'larp-settings' -and $k -eq 'format') { $format = $v }
    elseif ($section -eq 'settings' -and $excluded -notcontains $k) { $settings[$k] = $v }
    elseif ($section -eq 'bindings') { $keys[$k] = $v }
}
if ($format -ne 'larp-settings') { throw 'not a larp settings file' }

# Only keys settings.ini already has are set; the game itself ignores a value it does not take.
Copy-Item -LiteralPath $ini -Destination "$ini.before-import" -Force
$set = 0
$lines = foreach ($line in [IO.File]::ReadAllLines($ini)) {
    if ($line -match $pair -and $settings.ContainsKey($matches[1])) { $set++; "$($matches[1]) = $($settings[$matches[1]])" }
    else { $line }
}
[IO.File]::WriteAllLines($ini, [string[]]$lines, $utf8)
Write-Host "Imported $set settings." -ForegroundColor Green

if ($keys.Count -and (Test-Path -LiteralPath $BindingsFile)) {
    Copy-Item -LiteralPath $BindingsFile -Destination "$BindingsFile.before-import" -Force
    $done = @{}
    $merged = @(foreach ($line in [IO.File]::ReadAllLines($BindingsFile)) {
        if ($line -match $pair -and $keys.Contains($matches[1])) { $done[$matches[1]] = $true; "$($matches[1]) = $($keys[$matches[1]])" }
        else { $line }
    })
    foreach ($k in $keys.Keys) { if (-not $done.ContainsKey($k)) { $merged += "$k = $($keys[$k])" } }
    [IO.File]::WriteAllLines($BindingsFile, [string[]]$merged, $utf8)
    Write-Host 'Imported your keys.' -ForegroundColor Green
}
