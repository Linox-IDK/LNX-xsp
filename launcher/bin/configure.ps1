# Names the game's folder (the one holding MicrosoftGame.config and the game's exe) in game-dir.txt, in the package's
# folder. Started by configure.cmd.
#
#   configure.cmd                 asks for the folder
#   configure.cmd -GameDir D:\Games\MyGame
param([string]$GameDir)
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $PSScriptRoot
. (Join-Path $PSScriptRoot 'game-config.ps1')

if (-not $GameDir) { $GameDir = Read-Host 'Folder of the game (the one with MicrosoftGame.config)' }
$GameDir = $GameDir.Trim().Trim('"')
if (-not (Get-GameExe $GameDir)) {
    throw "no MicrosoftGame.config naming an executable that is there, in $GameDir"
}
$GameDir = (Resolve-Path -LiteralPath $GameDir).Path

$file = Join-Path $here 'game-dir.txt'
$GameDir | Set-Content -Encoding utf8 $file
Write-Host "game folder: $GameDir"
Write-Host 'now start play.cmd'
