# report-issue.cmd: asks for a detailed description of a problem, gathers the logs by itself (your Windows user name
# and PC name blanked out), shows what will be sent, and after you say yes sends it to the developer's webhook.
# A report that is not detailed is NOT sent: it is refused with an error.
#
# The webhook address is read from bin\webhook.url (one line, https://discord.com/api/webhooks/...). Without that
# file this package cannot send; then it only makes the zip on the Desktop (as send-logs.cmd does).
# -DryRun: asks and gathers, makes the zip in %TEMP%, sends nothing. -Description / -Context / -Frequency: answers
# given on the command line instead of asked (for tests).
param([switch]$DryRun, [string]$Description, [string]$Context, [string]$Frequency)
$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
$bin = $PSScriptRoot
$pkg = Split-Path -Parent $bin
$data = Join-Path $env:APPDATA 'GimzzyLarp'
$cooldownMin = 5
$maxZipMB = 8

function Fail($msg) { Write-Host ''; Write-Host "ERROR: $msg" -ForegroundColor Red; Write-Host 'Nothing was sent.' -ForegroundColor Red; exit 2 }

# --- is a text detailed enough? returns an error text, or $null when it is fine
$junk = @('idk', 'help', 'it crashes', 'crash', 'crashed', 'bug', 'broken', 'not working', 'doesnt work', 'does not work', 'game crashes', 'it doesnt work', 'fix', 'test', 'asdf')
function Test-Detail([string]$text, [int]$minWords, [int]$minChars, [string]$what) {
    $t = ($text -replace '\s+', ' ').Trim()
    if ($t.Length -lt $minChars) { return "$what is too short ($($t.Length) characters, at least $minChars)." }
    $words = @($t -split ' ' | Where-Object { $_ })
    if ($words.Count -lt $minWords) { return "$what has $($words.Count) words, at least $minWords are needed." }
    if ($junk -contains (($t.ToLower() -replace '[^a-z ]', '').Trim())) { return "$what says nothing specific." }
    if ($t -match '(.)\1{6,}') { return "$what looks like filler (a character repeated)." }
    $distinct = @($words | ForEach-Object { ($_.ToLower() -replace '[^\p{L}\p{N}]', '') } | Where-Object { $_ } | Select-Object -Unique).Count
    if ($distinct -lt [math]::Ceiling($minWords * 0.6)) { return "$what repeats the same words." }
    $letters = ([regex]::Matches($t, '\p{L}')).Count
    if ($letters / $t.Length -lt 0.55) { return "$what is mostly not words." }
    return $null
}

function Read-Detailed([string]$question, [string]$hint, [int]$minWords, [int]$minChars, [string]$what, [string]$given) {
    if ($given) {
        $err = Test-Detail $given $minWords $minChars $what
        if ($err) { Fail $err }
        return (($given -replace '\s+', ' ').Trim())
    }
    for ($try = 1; $try -le 3; $try++) {
        Write-Host ''
        Write-Host $question -ForegroundColor Cyan
        Write-Host $hint
        $lines = @()
        while ($true) {
            $l = Read-Host ('>')
            if (-not "$l".Trim()) { break }
            $lines += $l.Trim()
        }
        $text = ($lines -join ' ')
        $err = Test-Detail $text $minWords $minChars $what
        if (-not $err) { return (($text -replace '\s+', ' ').Trim()) }
        Write-Host "Not detailed enough: $err" -ForegroundColor Yellow
        if ($try -lt 3) { Write-Host "Try again ($try of 3)." -ForegroundColor Yellow }
    }
    Fail "$what was not detailed enough after 3 tries. Say what happened, where in the game, what you were doing, and what you expected."
}

Write-Host ''
Write-Host 'Report a problem' -ForegroundColor Magenta
Write-Host 'Your answers and the logs go to the developer. A short or empty report is refused and not sent.'
Write-Host 'Type your answer (a paste is fine), then press Enter on an empty line to finish.'

# --- cooldown
$last = Join-Path $data 'report-last.txt'
if (-not $DryRun -and (Test-Path -LiteralPath $last)) {
    $then = [datetime]::MinValue
    if ([datetime]::TryParse((Get-Content -LiteralPath $last -TotalCount 1), [ref]$then) -and ((Get-Date) - $then).TotalMinutes -lt $cooldownMin) {
        Fail "A report was sent $([int]((Get-Date) - $then).TotalMinutes) minutes ago. Wait $cooldownMin minutes between reports."
    }
}

# --- the questions
$what = Read-Detailed 'What happened? Describe the problem in detail.' "Say what you saw or what broke, how it looked, any error message or exit code. At least 15 words." 15 80 'The description' $Description
$ctx = Read-Detailed 'What were you doing, and where in the game, right before it happened?' "For example: driving in the city at night, in a shop, loading the game, after changing a setting. At least 8 words." 8 40 'The context' $Context
$freq = $Frequency
if (-not $freq) {
    Write-Host ''; Write-Host 'How often?' -ForegroundColor Cyan
    Write-Host '  1. Every time'; Write-Host '  2. Often'; Write-Host '  3. Once so far'
    $a = "$(Read-Host 'Number (Enter = 2)')".Trim()
    $freq = switch ($a) { '1' { 'every time' } '3' { 'once so far' } default { 'often' } }
}

# --- gather logs, scrubbed
function Get-Clean([string]$f, [int]$tailBytes) {
    $stream = New-Object IO.FileStream($f, 'Open', 'Read', 'ReadWrite')
    try {
        if ($stream.Length -gt $tailBytes) { [void]$stream.Seek(-$tailBytes, 'End') }
        $text = (New-Object IO.StreamReader($stream)).ReadToEnd()
    } finally { $stream.Close() }
    $text = $text -replace '(?i)(Users[\\/]+)[^\\/"\r\n]+', '${1}user'
    foreach ($name in $env:USERNAME, $env:COMPUTERNAME) {
        if ($name -and $name.Length -ge 3) { $text = $text -replace [regex]::Escape($name), 'user' }
    }
    return ($text -replace 'LARP_OWNED[^\r\n)]*', 'LARP_OWNED (removed)')
}
function Build-Zip([int]$tailBytes) {
    $work = Join-Path $env:TEMP ('larp-report-' + [guid]::NewGuid())
    New-Item -ItemType Directory $work | Out-Null
    $logs = Join-Path $data 'logs'
    $files = @((Join-Path $logs 'play.log'), (Join-Path $logs 'play.log.err'), (Join-Path $logs 'play-before-restart.log'), (Join-Path $logs 'mem-watch.csv'),
        (Join-Path $pkg 'options.ini'), (Join-Path $bin 'extra-env.txt'), (Join-Path $data 'play-profile.ini'))
    $files += @(Get-ChildItem (Join-Path $logs 'previous\*.log') -ErrorAction SilentlyContinue | Sort-Object LastWriteTime -Descending | Select-Object -First 2 | ForEach-Object FullName)
    $files += @(Get-ChildItem (Join-Path $data 'data\*\settings.ini') -ErrorAction SilentlyContinue | ForEach-Object FullName)
    $names = @()
    foreach ($f in $files) {
        if (-not (Test-Path -LiteralPath $f) -or (Get-Item -LiteralPath $f).Length -eq 0) { continue }
        $leaf = Split-Path -Leaf $f
        if ($f -like '*\previous\*') { $leaf = 'previous-' + $leaf }
        Set-Content -LiteralPath (Join-Path $work $leaf) -Value (Get-Clean $f $tailBytes) -Encoding utf8
        $names += $leaf
    }
    # What the PC is, and the system's own record of a crash of the game or the layer, today.
    $sys = @()
    try { $os = Get-CimInstance Win32_OperatingSystem; $sys += "Windows: $($os.Caption) build $($os.BuildNumber)"; $sys += "RAM: $([math]::Round($os.TotalVisibleMemorySize / 1MB, 1)) GB; commit limit $([math]::Round($os.TotalVirtualMemorySize / 1MB, 1)) GB" } catch {}
    try { $sys += "CPU: $((Get-CimInstance Win32_Processor | Select-Object -First 1).Name)" } catch {}
    try { Get-CimInstance Win32_VideoController | ForEach-Object { $sys += "GPU: $($_.Name), driver $($_.DriverVersion)" } } catch {}
    $exe = Join-Path $bin 'larp.exe'
    if (Test-Path -LiteralPath $exe) { $i = Get-Item -LiteralPath $exe; $sys += "larp.exe: $($i.Length) bytes, $($i.LastWriteTime.ToString('yyyy-MM-dd HH:mm')), sha256 $((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.Substring(0, 16))"; $sys += "package: $(Split-Path -Leaf $pkg)" }
    try {
        $ev = Get-WinEvent -FilterHashtable @{ LogName = 'Application'; ProviderName = 'Application Error', 'Windows Error Reporting'; StartTime = (Get-Date).AddDays(-1) } -ErrorAction SilentlyContinue |
            Where-Object { $_.Message -match 'larp|_master\.exe' } | Select-Object -First 5
        foreach ($e in $ev) { $sys += ''; $sys += "Crash event $($e.TimeCreated.ToString('yyyy-MM-dd HH:mm:ss')):"; $sys += (($e.Message -split "`n" | Select-Object -First 12) -join "`n") }
        $kp = Get-WinEvent -FilterHashtable @{ LogName = 'System'; Id = 41; StartTime = (Get-Date).AddDays(-1) } -ErrorAction SilentlyContinue | Select-Object -First 3
        foreach ($e in $kp) { $sys += ''; $sys += "Windows restarted without a clean shutdown at $($e.TimeCreated.ToString('yyyy-MM-dd HH:mm:ss'))" }
    } catch {}
    $sysText = ($sys -join "`r`n")
    foreach ($name in $env:USERNAME, $env:COMPUTERNAME) { if ($name -and $name.Length -ge 3) { $sysText = $sysText -replace [regex]::Escape($name), 'user' } }
    Set-Content -LiteralPath (Join-Path $work 'system.txt') -Value $sysText -Encoding utf8
    $names += 'system.txt'
    $zip = Join-Path $env:TEMP ('larp-report-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '.zip')
    if (Test-Path $zip) { Remove-Item -LiteralPath $zip -Force }
    Compress-Archive -Path (Join-Path $work '*') -DestinationPath $zip -Force
    Remove-Item -Recurse -Force $work
    return [pscustomobject]@{ Zip = $zip; Names = $names; Sys = $sysText }
}

Write-Host ''; Write-Host 'Gathering logs...'
$built = Build-Zip (3MB)
if ((Get-Item $built.Zip).Length -gt ($maxZipMB * 1MB)) { Remove-Item $built.Zip -Force; $built = Build-Zip (1MB) }
if ((Get-Item $built.Zip).Length -gt ($maxZipMB * 1MB)) { Remove-Item $built.Zip -Force; Fail "The logs are too large to send (over $maxZipMB MB). Use send-logs.cmd and attach the zip yourself." }
if ($built.Names.Count -le 1) { Remove-Item $built.Zip -Force; Fail 'There are no logs yet: start the game once, then report.' }

$id = ([guid]::NewGuid().ToString('N')).Substring(0, 8).ToUpper()
$zipMB = [math]::Round((Get-Item $built.Zip).Length / 1MB, 2)
Write-Host ''
Write-Host "Report $id" -ForegroundColor Magenta
Write-Host "What happened: $what"
Write-Host "Context:       $ctx"
Write-Host "How often:     $freq"
Write-Host "Files ($zipMB MB zipped): $($built.Names -join ', ')"
Write-Host 'Your Windows user name and PC name are blanked out of them.'

if ($DryRun) { Write-Host ''; Write-Host "DRY RUN: not sent. Zip: $($built.Zip)" -ForegroundColor Yellow; exit 0 }

# --- where it goes
$urlFile = Join-Path $bin 'webhook.url'
$url = $null
if (Test-Path -LiteralPath $urlFile) { $url = (Get-Content -LiteralPath $urlFile -TotalCount 1).Trim() }
if ($url -notmatch '^https://(discord|discordapp|fluxer)\.com/api/webhooks/\d+/[\w-]+$') { $url = $null }
$save = Join-Path ([Environment]::GetFolderPath('Desktop')) "larp-report-$id.zip"
if (-not $url) {
    Copy-Item -LiteralPath $built.Zip -Destination $save -Force; Remove-Item $built.Zip -Force
    Write-Host ''; Write-Host "This package has no report address (bin\webhook.url), so nothing was sent." -ForegroundColor Yellow
    Write-Host "The zip is on your Desktop: $save. Send it with your description yourself."
    exit 3
}

Write-Host ''
$ok = "$(Read-Host 'Send this report and these logs to the developer? Type yes to send')".Trim().ToLower()
if ($ok -ne 'yes') { Remove-Item $built.Zip -Force; Write-Host 'Not sent.'; exit 1 }

# --- send (a Discord webhook: one message with the answers, the zip attached; no @mentions possible)
function Cut([string]$s, [int]$n) { if ($s.Length -le $n) { $s } else { $s.Substring(0, $n - 1) + '…' } }
$gpu = ($built.Sys -split "`r?`n" | Where-Object { $_ -like 'GPU:*' } | Select-Object -First 1)
$exeLine = ($built.Sys -split "`r?`n" | Where-Object { $_ -like 'larp.exe:*' } | Select-Object -First 1)
$payload = @{
    username = 'Larp reports'
    allowed_mentions = @{ parse = @() }
    embeds = @(@{
        title = "Report $id"
        description = (Cut $what 3500)
        color = 15158332
        fields = @(
            @{ name = 'Context'; value = (Cut $ctx 1000); inline = $false },
            @{ name = 'How often'; value = $freq; inline = $true },
            @{ name = 'GPU'; value = (Cut "$gpu" 300); inline = $false },
            @{ name = 'Build'; value = (Cut "$exeLine" 300); inline = $false }
        )
        timestamp = (Get-Date).ToUniversalTime().ToString('o')
    })
} | ConvertTo-Json -Depth 6 -Compress
try {
    Add-Type -AssemblyName System.Net.Http
    $client = New-Object System.Net.Http.HttpClient
    $client.Timeout = [TimeSpan]::FromMinutes(3)
    $form = New-Object System.Net.Http.MultipartFormDataContent
    $form.Add((New-Object System.Net.Http.StringContent($payload, [Text.Encoding]::UTF8, 'application/json')), 'payload_json')
    $bytes = [IO.File]::ReadAllBytes($built.Zip)
    $fc = New-Object System.Net.Http.ByteArrayContent(, $bytes)
    $fc.Headers.ContentType = New-Object System.Net.Http.Headers.MediaTypeHeaderValue('application/zip')
    $form.Add($fc, 'files[0]', "report-$id.zip")
    $resp = $client.PostAsync($url, $form).GetAwaiter().GetResult()
    if (-not $resp.IsSuccessStatusCode) { throw "the server answered $([int]$resp.StatusCode) $($resp.ReasonPhrase)" }
    Set-Content -LiteralPath $last -Value (Get-Date).ToString('o') -Encoding ascii
    Remove-Item $built.Zip -Force
    Write-Host ''; Write-Host "Sent. Report ID: $id (give this ID if you are asked)." -ForegroundColor Green
}
catch {
    Copy-Item -LiteralPath $built.Zip -Destination $save -Force; Remove-Item $built.Zip -Force
    Write-Host ''; Write-Host "ERROR: the report could not be sent: $($_.Exception.Message)" -ForegroundColor Red
    Write-Host "The zip is on your Desktop: $save. Send it with your description yourself."
    exit 4
}
