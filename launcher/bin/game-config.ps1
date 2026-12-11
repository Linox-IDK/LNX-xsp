# The game's executable and title ID, read from MicrosoftGame.config in the game's folder (dot-sourced
# by the other scripts). Nothing about the game is written in these scripts: it all comes from that file.

function Get-GameConfig([string]$GameDir) {
    $file = Get-ChildItem -LiteralPath $GameDir -File -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -ieq 'MicrosoftGame.config' } | Select-Object -First 1
    if (-not $file) { return $null }
    try { [xml]$xml = Get-Content -LiteralPath $file.FullName -Raw } catch { return $null }
    $exe = $xml.SelectSingleNode("//*[local-name()='Executable']")
    $id = $xml.SelectSingleNode("//*[local-name()='TitleId']")
    if (-not $exe -or -not $exe.Name) { return $null }
    [pscustomobject]@{ Exe = $exe.Name; TitleId = $(if ($id) { $id.InnerText.Trim() } else { '' }) }
}

# The full path of the game's executable in $GameDir, or $null.
function Get-GameExe([string]$GameDir) {
    $c = Get-GameConfig $GameDir
    if (-not $c) { return $null }
    $path = Join-Path $GameDir $c.Exe
    if (Test-Path -LiteralPath $path) { $path } else { $null }
}

# The title ID of the game named in game-dir.txt (in $PackageDir), or $null.
function Get-TitleId([string]$PackageDir) {
    $gameFile = Join-Path $PackageDir 'game-dir.txt'
    if (-not (Test-Path -LiteralPath $gameFile)) { return $null }
    $c = Get-GameConfig ((Get-Content -LiteralPath $gameFile -TotalCount 1).Trim())
    if ($c -and $c.TitleId) { $c.TitleId } else { $null }
}
