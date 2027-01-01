# Puts a Windows package together: a folder that starts from LNX-xsp.exe (the launcher), and its zip.
#
#   powershell -ExecutionPolicy Bypass -File launcher\package.ps1 -Version 2.2.0 -Runtime D:\runtime -Out D:\release
#
# Before it: build the program (cargo build --release -p larp).
# -Runtime  a folder with what comes from others and is not in this repository, laid out as in bin\:
#           SDL3.dll, D3D12\D3D12Core.dll, streamline\, dlss\, fsr\, the Visual C++ files. It is copied as it is,
#           but NVIDIA's DLSS 5 and frame warp files are not part of a package: with one in it this stops.
# -Target   where cargo put the program (target\ in the repository, or CARGO_TARGET_DIR).
# -Exe      the program itself, if it is not in -Target.
# It builds the launcher, checks that nothing needed is missing and nothing private is in, and writes only to -Out.
param([Parameter(Mandatory)][string]$Version, [Parameter(Mandatory)][string]$Runtime, [Parameter(Mandatory)][string]$Out,
    [string]$Target, [string]$Exe,
    # -Blood   the launcher written in Blood (blood-ui\build.cmd), put beside LNX-xsp.exe as LNX-xsp-blood.exe.
    # -Native  a folder with the second engine, laid out as in bin\native\.
    [string]$Blood, [string]$Native)
$ErrorActionPreference = 'Stop'
$from = $PSScriptRoot
$repo = Split-Path -Parent $from
if (-not $Target) { $Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repo 'target' } }
if (-not $Exe) { $Exe = Join-Path $Target 'release\lnx.exe' }
if ($Version -notmatch '^[\w.-]+$') { throw "not a version: $Version" }
# The launcher offers an update when GitHub's newest release has a higher number than the program's own.
$own = [regex]::Match((Get-Content -Raw -LiteralPath (Join-Path $repo 'crates\larp-gpu\src\overlay.rs')), 'LNX_VERSION: &str = "([^"]+)"').Groups[1].Value
if ($Version -match '^\d+(\.\d+)+$' -and $Version -ne $own) { throw "-Version is $Version but LNX_VERSION in crates\larp-gpu\src\overlay.rs is $own : set it and build again" }
$name = "LNX-xsp-$Version-windows-x64"
$pkg = Join-Path $Out $name
if (Test-Path -LiteralPath $pkg) { throw "$pkg is there already: remove it first" }

Push-Location (Join-Path $from 'app')
$old = $env:CARGO_TARGET_DIR
try {
    $env:CARGO_TARGET_DIR = Join-Path $Target 'launcher'
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'the launcher did not build' }
    $launcher = Join-Path $env:CARGO_TARGET_DIR 'release\lnx-launcher.exe'
}
finally { $env:CARGO_TARGET_DIR = $old; Pop-Location }

$bin = Join-Path $pkg 'bin'
New-Item -ItemType Directory -Force $bin | Out-Null
Copy-Item -Path (Join-Path $Runtime '*') -Destination $bin -Recurse
Copy-Item -Path (Join-Path $from 'bin\*') -Destination $bin -Recurse -Force
Copy-Item -LiteralPath $Exe -Destination (Join-Path $bin 'lnx.exe') -Force
# The program's build writes them to target\ in the repository, wherever cargo puts the program.
$shaders = Join-Path $repo 'target\shader-replace'
if (Test-Path -LiteralPath $shaders) { Copy-Item -LiteralPath $shaders -Destination $bin -Recurse -Force }
Copy-Item -LiteralPath $launcher -Destination (Join-Path $pkg 'LNX-xsp.exe')
# The new programs look for Microsoft's files beside themselves, not in bin\.
if ($Blood) { Copy-Item -LiteralPath $Blood -Destination (Join-Path $pkg 'LNX-xsp-blood.exe'); Copy-Item -Path (Join-Path $Runtime 'vcruntime140*.dll') -Destination $pkg }
if ($Native) { Copy-Item -LiteralPath $Native -Destination (Join-Path $bin 'native') -Recurse; Copy-Item -Path (Join-Path $Runtime 'vcruntime140*.dll'), (Join-Path $Runtime 'msvcp140.dll') -Destination (Join-Path $bin 'native') }
Copy-Item -LiteralPath (Join-Path $from 'options.ini'), (Join-Path $from 'README.txt') -Destination $pkg
Copy-Item -LiteralPath (Join-Path $repo 'LICENSE') -Destination (Join-Path $pkg 'LICENSE.txt')
Copy-Item -LiteralPath (Join-Path $repo 'docs\THIRD-PARTY-NOTICES.txt'), (Join-Path $repo 'docs\COPYRIGHT-GIMZZY.txt') -Destination $pkg

$need = 'LNX-xsp.exe', 'options.ini', 'README.txt', 'LICENSE.txt', 'THIRD-PARTY-NOTICES.txt', 'bin\lnx.exe', 'bin\launch.ps1', 'bin\game-config.ps1',
    'bin\nvidia-profile.ps1', 'bin\bindings.ini', 'bin\extra-env.txt', 'bin\SDL3.dll', 'bin\D3D12\D3D12Core.dll', 'bin\shader-replace'
$missing = @($need | Where-Object { -not (Test-Path -LiteralPath (Join-Path $pkg $_)) })
# One player's own files, and NVIDIA's that are not part of a package.
$private = @(Get-ChildItem -LiteralPath $pkg -Recurse -Force | Where-Object {
        $_.Name -in 'nvngx_dlssnr.dll', 'nvngx_latewarp.dll', 'vram.jsonl', 'game-dir.txt', 'nvidia-profile-backup.txt', 'settings.ini', 'launcher-art', 'mods', 'cache', 'saves', 'appdata', 'webhook.url' -or $_.Name -match '\.(cmd|bat|bak|log|pdb)$' })
if ($missing.Count -or $private.Count) {
    throw "not a package yet ($pkg).`n  missing: $($missing -join ', ')`n  does not belong: $(($private | ForEach-Object { $_.FullName.Substring($pkg.Length + 1) }) -join ', ')"
}
# No owned add-ons or fault-finding switched on, and no name of this PC or its user in any file.
$lines = [IO.File]::ReadAllLines((Join-Path $bin 'extra-env.txt'))
$local = @($lines | Where-Object { $_ -match '^\s*(LARP_OWNED|LNX_VRAM_FULL)\s*=' })
$latin = [Text.Encoding]::GetEncoding(28591)
$named = @(Get-ChildItem -LiteralPath $pkg -Recurse -File -Force | Where-Object {
        $text = $latin.GetString([IO.File]::ReadAllBytes($_.FullName))
        foreach ($n in $env:USERNAME, $env:COMPUTERNAME) {
            if (-not $n) { continue }
            $word = [regex]::Escape($n)
            $wide = ($n.ToCharArray() | ForEach-Object { [regex]::Escape([string]$_) }) -join '\x00'
            if ($text -match "(?<![A-Za-z0-9])$word(?![A-Za-z0-9])|(?<![A-Za-z0-9]\x00)$wide(?!\x00[A-Za-z0-9])") { return $true }
        }
    })
if ($local.Count -or $named.Count) {
    throw "not for others yet ($pkg).`n  switches: $($local -join ', ')`n  names this PC or its user: $(($named | ForEach-Object { $_.FullName.Substring($pkg.Length + 1) }) -join ', ')"
}
$zip = "$pkg.zip"
Compress-Archive -LiteralPath $pkg -DestinationPath $zip
Write-Host "package: $pkg"
Write-Host "zip:     $zip"
Write-Host "sha256:  $((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLower())"
