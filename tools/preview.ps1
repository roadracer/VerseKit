# Builds the newest commit of a branch and shows it as the preview window with sample data.
# The sources, the build and the hologram models lie in -Folder, apart from the working copy.
param(
    [Parameter(Mandatory)][string]$Branch,
    [string]$Folder = (Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'Perplexity\HoboKit-preview')
)
$ErrorActionPreference = 'Continue'
$env:GIT_TERMINAL_PROMPT = '0'
$source = Join-Path $Folder 'src'
$program = Join-Path $Folder 'HoboKit-preview.exe'
function Stop-Here($text) { Write-Output "FAILED: $text"; exit 1 }

if (Get-Process StarCitizen -ErrorAction SilentlyContinue) { Stop-Here 'Star Citizen is running' }
if (-not (Test-Path (Join-Path $Folder 'holo\kit.json'))) { Stop-Here "no hologram models in $Folder\holo" }
if (-not (Test-Path $source)) {
    cmd /c "git clone -q https://github.com/roadracer/VerseKit.git `"$source`" 2>&1"
    if ($LASTEXITCODE) { Stop-Here 'clone' }
}
cmd /c "git -C `"$source`" -c credential.helper= fetch -q --no-tags origin `"$Branch`" 2>&1"
if ($LASTEXITCODE) { Stop-Here 'fetch' }
cmd /c "git -C `"$source`" checkout -q --detach FETCH_HEAD 2>&1"
if ($LASTEXITCODE) { Stop-Here 'checkout' }
$commit = git -C $source rev-parse --short=8 HEAD

$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:HOBOKIT_BUILD = $commit
$env:CARGO_TARGET_DIR = Join-Path $Folder 'target'
$env:CARGO_PROFILE_RELEASE_LTO = 'off'
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '16'
$env:CARGO_PROFILE_RELEASE_DEBUG = '0'
Push-Location $source
cmd /c "cargo build --release --locked -p versekit-ui --example vorschau 2>&1" | Select-Object -Last 3
$code = $LASTEXITCODE
Pop-Location
if ($code) { Stop-Here 'build' }

Get-Process HoboKit-preview -ErrorAction SilentlyContinue | Stop-Process
Start-Sleep -Milliseconds 500
Copy-Item (Join-Path $env:CARGO_TARGET_DIR 'release\examples\vorschau.exe') $program -Force -ErrorAction Stop
$window = Start-Process $program -WorkingDirectory $Folder -PassThru
Start-Sleep 6
$window.Refresh()
Write-Output "SHOWN $commit pid $($window.Id) $($window.MainWindowTitle)"
