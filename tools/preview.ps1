# Builds the newest commit of a branch and starts it: the program players get, on a fresh copy of the own data.
# It writes into the copy only. The key of the organization is not copied. The sources, the build, the copy and
# the hologram models lie in -Folder, apart from the working copy.
param(
    [Parameter(Mandatory)][string]$Branch,
    [string]$Folder = (Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'Perplexity\HoboKit-preview'),
    [switch]$Local,
    [string]$Models = '',
    [string]$Data = (Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'VerseKit')
)
$ErrorActionPreference = 'Continue'
$savedEnvironment = @{}
foreach ($name in 'GIT_TERMINAL_PROMPT', 'PATH', 'CARGO_TARGET_DIR', 'CARGO_PROFILE_RELEASE_LTO',
                  'CARGO_PROFILE_RELEASE_CODEGEN_UNITS', 'CARGO_PROFILE_RELEASE_DEBUG', 'VERSEKIT_ORGA_ORDNER') {
    $savedEnvironment[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
}
try {
    $env:GIT_TERMINAL_PROMPT = '0'
    $source = Join-Path $Folder 'src'
    $program = Join-Path $Folder 'HoboKit.exe'
    $copy = Join-Path $Folder 'data'
    function Stop-Here($text) { Write-Output "FAILED: $text"; exit 1 }

    if (Get-Process StarCitizen -ErrorAction SilentlyContinue) { Stop-Here 'Star Citizen is running' }
    if ($Local) {
        $source = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
        $head = git -C $source rev-parse --verify HEAD
        $requested = git -C $source rev-parse --verify "refs/heads/$Branch"
        if ($LASTEXITCODE -or $requested -ne $head) { Stop-Here 'requested local branch must be checked out at its tip' }
        $changes = git -C $source status --porcelain
        if ($LASTEXITCODE -or $changes) { Stop-Here 'commit changes before showing a local branch' }
        $Folder = Join-Path $source "target/preview/$head"
        New-Item -ItemType Directory -Force -Path $Folder | Out-Null
        $program = Join-Path $Folder 'HoboKit.exe'
        $copy = Join-Path $Folder 'local-preview-data'
    } else {
        if (-not (Test-Path $source)) {
            cmd /c "git -c credential.helper= clone -q https://github.com/roadracer/VerseKit.git `"$source`" 2>&1"
            if ($LASTEXITCODE) { Stop-Here 'clone' }
        }
        cmd /c "git -C `"$source`" -c credential.helper= fetch -q --no-tags origin `"$Branch`" 2>&1"
        if ($LASTEXITCODE) { Stop-Here 'fetch' }
        cmd /c "git -C `"$source`" checkout -q --detach FETCH_HEAD 2>&1"
        if ($LASTEXITCODE) { Stop-Here 'checkout' }
    }
    $commit = git -C $source rev-parse --short=8 HEAD
    $wanted = (Get-Content (Join-Path $source 'crates\versekit-core\hobokit-models.json') -Raw | ConvertFrom-Json).sha256
    $there = Join-Path $Folder 'holo\models.txt'
    if (-not (Test-Path $there) -or (Get-Content $there -Raw).Trim() -ne $wanted) {
        # From a pack built here, or by the program itself from its release.
        if ($Models) {
            python -B (Join-Path $source 'tools\hobokit-release\models.py') unpack $Models (Join-Path $Folder 'holo')
            if ($LASTEXITCODE) { Stop-Here 'models' }
        } else { Write-Output 'The program fetches the ship models itself' }
    }

    $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
    $env:CARGO_TARGET_DIR = if ($Local) { Join-Path $source 'target' } else { Join-Path $Folder 'target' }
    $env:CARGO_PROFILE_RELEASE_LTO = 'off'
    $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '16'
    $env:CARGO_PROFILE_RELEASE_DEBUG = '0'
    Push-Location $source
    cmd /c "cargo build --release --locked -p versekit-app 2>&1" | Select-Object -Last 3
    $code = $LASTEXITCODE
    Pop-Location
    if ($code) { Stop-Here 'build' }

    $built = Join-Path $env:CARGO_TARGET_DIR 'release\versekit.exe'
    if (-not (Test-Path $built)) { Stop-Here "no $built" }

    if (Get-Process HoboKit -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $program }) {
        Stop-Here 'this preview is already running'
    }
    Copy-Item $built $program -Force -ErrorAction Stop
    # Every run owns a new data directory, including repeated previews of one commit.
    $copy = "$copy-$([Guid]::NewGuid().ToString('N'))"
    New-Item -ItemType Directory -Path $copy -ErrorAction Stop | Out-Null
    if (Test-Path $Data) {
        robocopy $Data (Join-Path $copy 'VerseKit-Daten') /E /XJ /XF verbindungen.json verbindungen.dpapi /NFL /NDL /NJH /NJS /NP | Out-Null
        if ($LASTEXITCODE -ge 8) { Stop-Here "profile copy failed ($LASTEXITCODE)" }
    }
    Set-Content (Join-Path $Folder 'BUILD.txt') "$Branch $commit"

    # Launch just the main window on the isolated copy. The simulator lives in Telemetry.
    $env:VERSEKIT_ORGA_ORDNER = Join-Path $copy 'main-orga'
    $shown = Start-Process -FilePath $program -ArgumentList '--hauptfenster', '--daten', "`"$copy`"" `
        -WorkingDirectory $Folder -PassThru -ErrorAction Stop
    for ($i = 0; $i -lt 60 -and -not $shown.HasExited -and $shown.MainWindowHandle -eq [IntPtr]::Zero; $i++) {
        Start-Sleep -Milliseconds 500
        $shown.Refresh()
    }
    if ($shown.HasExited -or $shown.MainWindowHandle -eq [IntPtr]::Zero) { Stop-Here 'the main window did not open' }
    Write-Output "SHOWN $commit"
    Write-Output "$($shown.Id) $($shown.MainWindowTitle)"
} finally {
    foreach ($name in $savedEnvironment.Keys) {
        if ($null -eq $savedEnvironment[$name]) {
            Remove-Item -LiteralPath "Env:$name" -ErrorAction SilentlyContinue
        } else {
            [Environment]::SetEnvironmentVariable($name, $savedEnvironment[$name], 'Process')
        }
    }
}
