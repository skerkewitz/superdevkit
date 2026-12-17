# Checks a Windows release zip the way a user gets it: unpacks it into a folder with a space in its
# name and builds an example for the SNES and for Windows with what the zip holds; for the SNES also
# with compiler = "dampfr", which must write what dampf writes (ADR-6HBAH9FZ). It starts the studio on
# the example, which must serve its page and find the zip's command (ADR-6HEFQG2N). JAVA_HOME points
# nowhere, so a launcher that does not take the zip's own Java fails. Without Emscripten on the
# PATH the target web must say what to install. Linux: check_release.sh.
#
#   pwsh dev/check_release.ps1 build/release/superdevkit-<version>-windows-x64.zip
param([Parameter(Mandatory)][string]$Zip)
$ErrorActionPreference = 'Stop'

$tmp = Join-Path ([IO.Path]::GetTempPath()) ([IO.Path]::GetRandomFileName())
$dir = Join-Path $tmp 'a folder'
New-Item -ItemType Directory -Path $dir | Out-Null
try {
    Expand-Archive -Path $Zip -DestinationPath $dir
    $kitHome = (Get-ChildItem -Path $dir -Directory | Select-Object -First 1).FullName
    $kit = Join-Path $kitHome 'bin\superdevkit.bat'
    $env:JAVA_HOME = 'C:\nonexistent'
    Remove-Item Env:EMCC -ErrorAction SilentlyContinue

    # A program's stderr is no error here (Windows PowerShell 5.1 would stop on it), and an expected
    # failure must not stay in LASTEXITCODE, which the script would end with
    function Invoke-Tool {
        param([string]$File, [string[]]$Arguments)
        $ErrorActionPreference = 'Continue'
        $text = & $File @Arguments 2>&1 | Out-String
        $status = $LASTEXITCODE
        $global:LASTEXITCODE = 0
        Write-Host $text
        return [pscustomobject]@{ Text = $text; Status = $status }
    }

    function Invoke-Kit {
        $result = Invoke-Tool $kit $args
        if ($result.Status -ne 0) { throw "superdevkit $args failed" }
        return $result.Text
    }

    $version = (Get-Content (Join-Path $kitHome 'VERSION')).Trim()
    if ((Invoke-Kit --version).Trim() -ne "superdevkit $version") { throw 'superdevkit: wrong version' }
    $dampf = Invoke-Tool (Join-Path $kitHome 'bin\dampf.bat') @('--version')
    if ($dampf.Status -ne 0 -or -not $dampf.Text.Contains($version)) { throw "dampf: wrong version: $($dampf.Text)" }
    $dampfr = Invoke-Tool (Join-Path $kitHome 'bin\dampfr.exe') @('--version')
    if ($dampfr.Status -ne 0 -or $dampfr.Text.Trim() -ne "dampfr $version") { throw "dampfr: wrong version: $($dampfr.Text)" }
    if (-not (Test-Path (Join-Path $kitHome 'raylib\web\include\raylib.h'))) { throw 'no raylib for the web' }

    Set-Location $dir
    Invoke-Kit init hello | Out-Null
    Set-Location (Join-Path $dir 'hello')
    Invoke-Kit build snes | Out-Null
    if ((Get-Item 'build\snes\hello.sfc').Length -eq 0) { throw 'no ROM' }
    # dampfr: the same ROM and files beside it; the labels in any order, the debug file without the times
    Rename-Item 'build\snes' 'snes-dampf'
    $toml = Get-Content -Raw 'superdevkit.toml'
    Set-Content -NoNewline -Path 'superdevkit.toml' -Value ("compiler = `"dampfr`"`n" + $toml)
    Invoke-Kit build snes | Out-Null
    foreach ($f in Get-ChildItem 'build\snes-dampf') {
        $mine = Join-Path 'build\snes' $f.Name
        if (-not (Test-Path $mine)) { throw "dampfr wrote no $($f.Name)" }
        if ($f.Extension -eq '.lbl') {
            $same = ((Get-Content $f.FullName | Sort-Object) -join "`n") -ceq ((Get-Content $mine | Sort-Object) -join "`n")
        } elseif ($f.Extension -eq '.dbg') {
            $same = ((Get-Content $f.FullName) -replace ',mtime=0x[0-9A-F]*', '' -join "`n") -ceq ((Get-Content $mine) -replace ',mtime=0x[0-9A-F]*', '' -join "`n")
        } else {
            $same = (Get-FileHash $f.FullName).Hash -eq (Get-FileHash $mine).Hash
        }
        if (-not $same) { throw "dampfr wrote another $($f.Name) than dampf" }
    }
    Set-Content -NoNewline -Path 'superdevkit.toml' -Value $toml

    # the studio: its page from the zip, and the zip's command for building the game
    $studioLog = Join-Path $tmp 'studio.log'
    $studio = Start-Process -FilePath $kit -ArgumentList @('studio', '.', '--no-open') -NoNewWindow -PassThru `
        -RedirectStandardOutput $studioLog -RedirectStandardError (Join-Path $tmp 'studio-err.log')
    $url = $null
    for ($i = 0; $i -lt 60 -and -not $url; $i++) {
        Start-Sleep -Milliseconds 500
        if (Test-Path $studioLog) {
            $found = Select-String -Path $studioLog -Pattern 'http://127\.0\.0\.1:\d+/\?token=[0-9a-f]+' | Select-Object -First 1
            if ($found) { $url = $found.Matches[0].Value }
        }
    }
    try {
        if (-not $url) { throw "the studio did not start: $(Get-Content -Raw $studioLog -ErrorAction SilentlyContinue)" }
        $base = $url.Substring(0, $url.IndexOf('/?'))
        $token = $url.Substring($url.IndexOf('token=') + 6)
        $page = (Invoke-WebRequest -UseBasicParsing -Uri $url).Content
        $project = (Invoke-WebRequest -UseBasicParsing -Uri "$base/api/project" -Headers @{ Authorization = "Bearer $token" }).Content
    } finally {
        Get-Process -Name 'superdevkit-studio' -ErrorAction SilentlyContinue | Stop-Process -Force
        $studio | Wait-Process -Timeout 30 -ErrorAction SilentlyContinue
    }
    if (-not $page.Contains('<title>superdevkit studio</title>')) { throw 'the studio served no page' }
    if (-not $project.Contains('"superdevkit":true')) { throw "the studio found no superdevkit command: $project" }

    $log = Invoke-Kit build win64
    if (-not (Test-Path 'build\win64\hello.exe')) { throw 'no Windows program' }
    if ($log.Contains('fetching')) { throw 'raylib was fetched, the zip should hold it' }

    $path = $env:PATH
    $env:PATH = "$env:SystemRoot\System32;$env:SystemRoot"
    $web = Invoke-Tool $kit @('build', 'web')
    $env:PATH = $path
    if ($web.Status -eq 0 -or -not $web.Text.Contains('no Emscripten')) { throw 'the target web should say that Emscripten is missing' }

    Write-Host "release zip checked: superdevkit $version"
} finally {
    Set-Location ([IO.Path]::GetTempPath())
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
