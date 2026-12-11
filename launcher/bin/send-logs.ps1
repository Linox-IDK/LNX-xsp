# Puts the log and settings in one zip on the Desktop, with your Windows user name and PC name
# blanked out. Nothing is sent anywhere: attach the zip yourself.
$ErrorActionPreference = 'Stop'
$home_ = Join-Path $env:APPDATA 'GimzzyLarp'
$pkg = Split-Path -Parent $PSScriptRoot
$work = Join-Path $env:TEMP ("larp-logs-" + [guid]::NewGuid())
New-Item -ItemType Directory $work | Out-Null
$files = @(
    (Join-Path $home_ 'logs\play.log'), (Join-Path $home_ 'logs\play.log.err'), (Join-Path $home_ 'logs\play-before-restart.log'),
    (Join-Path $pkg 'options.ini'), (Join-Path $PSScriptRoot 'extra-env.txt')
) + @(Get-ChildItem (Join-Path $home_ 'data\*\settings.ini') -ErrorAction SilentlyContinue | ForEach-Object FullName)
$found = 0
foreach ($f in $files) {
    if (-not (Test-Path -LiteralPath $f)) { continue }
    $stream = New-Object IO.FileStream($f, 'Open', 'Read', 'ReadWrite')
    $text = (New-Object IO.StreamReader($stream)).ReadToEnd()
    $stream.Close()
    $text = $text -replace '(?i)(Users[\\/]+)[^\\/"\r\n]+', '${1}user'
    foreach ($name in $env:USERNAME, $env:COMPUTERNAME) {
        if ($name -and $name.Length -ge 3) { $text = $text -replace [regex]::Escape($name), 'user' }
    }
    # Owned add-on ids are not needed to find a fault.
    $text = $text -replace 'LARP_OWNED[^\r\n)]*', 'LARP_OWNED (removed)'
    Set-Content -LiteralPath (Join-Path $work (Split-Path -Leaf $f)) -Value $text -Encoding utf8
    $found++
}
if (-not $found) { Write-Host 'No logs yet: start the game once first.'; Remove-Item -Recurse -Force $work; exit 1 }
$zip = Join-Path ([Environment]::GetFolderPath('Desktop')) ("larp-logs-" + (Get-Date -Format 'yyyyMMdd-HHmm') + ".zip")
Compress-Archive -Path (Join-Path $work '*') -DestinationPath $zip -Force
Remove-Item -Recurse -Force $work
Write-Host "Made $zip ($found files). Send that file."
