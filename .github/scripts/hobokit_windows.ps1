param([Parameter(Mandatory)][string]$Tag)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if ($Tag -cnotmatch '^hobokit-(\d+\.\d+\.\d+)-r([1-9]\d*)$') { throw 'Invalid HoboKit tag' }
$version = $Matches[1]
$revision = $Matches[2]
$fileVersion = "$version.$revision"
$displayVersion = python .github/scripts/version_pruefen.py $Tag
$stem = "HoboKit-$displayVersion"

$bin = (Resolve-Path -LiteralPath 'target/release').Path
$exe = Get-Item -LiteralPath (Join-Path $bin 'versekit.exe')
$info = $exe.VersionInfo
if ($info.ProductVersion -cne $displayVersion -or
    "$($info.FileMajorPart).$($info.FileMinorPart).$($info.FileBuildPart).$($info.FilePrivatePart)" -cne $fileVersion) {
    throw 'HoboKit PE version does not match the product version or tag'
}
$dist = (New-Item -ItemType Directory -Force -Path 'dist').FullName
$logs = (New-Item -ItemType Directory -Path "$dist/hobokit-setup-logs").FullName
$archive = Join-Path $dist "$stem-windows-x64.zip"
$commit = git rev-parse HEAD
python -B tools/hobokit-release/pack.py $Tag $commit $bin $archive

$stage = (New-Item -ItemType Directory -Path "$env:RUNNER_TEMP/hobokit-setup").FullName
Expand-Archive -LiteralPath $archive -DestinationPath $stage
$payload = Join-Path $stage 'HoboKit'
$payloadExe = Join-Path $payload 'HoboKit.exe'
if ((Get-FileHash -LiteralPath $payloadExe).Hash -cne (Get-FileHash -LiteralPath $exe.FullName).Hash) {
    throw 'The packaged HoboKit executable differs from the build'
}

# The ship models come from a release of their own. The installer brings them along, the archive for the update
# stays small: the program fetches them itself where they are missing.
$models = Get-Content -LiteralPath 'crates/versekit-core/hobokit-models.json' -Raw | ConvertFrom-Json
$pack = Join-Path $stage $models.asset
Invoke-WebRequest -Uri "https://github.com/adsyde/HoboKit-Models/releases/download/$($models.tag)/$($models.asset)" -OutFile $pack
python -B tools/hobokit-release/models.py unpack $pack (Join-Path $payload 'holo')
Remove-Item -LiteralPath $pack

$inno = Join-Path $stage 'inno'
$bootstrap = Join-Path $stage 'innosetup-6.7.4.exe'
$digest = 'A549929319F9120716677C685535CA4671E4B937B5FDC87E2585F32D8EB30E8C'
Invoke-WebRequest -Uri 'https://github.com/jrsoftware/issrc/releases/download/is-6_7_4/innosetup-6.7.4.exe' -OutFile $bootstrap
if ((Get-FileHash -LiteralPath $bootstrap).Hash -cne $digest) { throw 'Unexpected Inno Setup bootstrap checksum' }
$innoLog = Join-Path $logs 'inno-bootstrap.log'
$installer = Start-Process -FilePath $bootstrap -ArgumentList '/PORTABLE=1','/CURRENTUSER','/VERYSILENT',
    '/SUPPRESSMSGBOXES','/NORESTART','/NOICONS','/TASKS=',"/DIR=`"$inno`"","/LOG=`"$innoLog`"" -Wait -PassThru
if ($installer.ExitCode) { throw "Inno Setup bootstrap exited with $($installer.ExitCode)" }

$compiler = Join-Path $inno 'ISCC.exe'
$installerSource = (Resolve-Path -LiteralPath 'packaging/hobokit-installer.iss').Path
$options = @("/DPayloadDir=$payload", "/DAppVersion=$displayVersion", "/DFileVersion=$fileVersion")
& $compiler @options "/O$dist" "/F$stem-Setup" $installerSource *> "$logs/production-build.log"
$testId = 'HoboKit.ReleaseSmoke.' + [Guid]::NewGuid().ToString('N')
$testWindowsTemp = $env:TEMP
$testWindowsTmp = $env:TMP
$env:TEMP = $stage
$env:TMP = $stage
$env:VERSEKIT_NO_NET = '1'
try {
    & $compiler @options "/O$stage" '/FSetupSmoke' "/DInstallationId=$testId" "/DSmokeRoot=$stage" $installerSource *> "$logs/smoke-build.log"
    python -B -I -X utf8 tools/hobokit-release/smoke-setup.py "$stage/SetupSmoke.exe" $testId $payload $stage $logs $fileVersion
    $checkStage = (New-Item -ItemType Directory -Path "$stage/.hobokit-update-$([Guid]::NewGuid().ToString('N'))00000000").FullName
    $profileRoot = (New-Item -ItemType Directory -Path "$checkStage/check-profile").FullName
    $candidate = Join-Path $checkStage 'next.exe'
    Copy-Item -LiteralPath $payloadExe -Destination $candidate
    $env:VERSEKIT_TESTUMGEBUNG = $profileRoot
    $valid = Start-Process -FilePath $candidate -ArgumentList '--hobokit-check-update','--daten' -WindowStyle Hidden -PassThru -Wait
    if ($valid.ExitCode -ne 73) { throw "Packaged HoboKit update check exited with $($valid.ExitCode)" }
    $profile = Get-ChildItem -LiteralPath $profileRoot -Recurse -File -Filter einstellungen.json |
        Where-Object { (Get-Content -LiteralPath $_.FullName -Raw) -match '"hobokit_update_check"\s*:\s*true' }
    if (!$profile) { throw 'The isolated profile did not record the successful update check' }
    $invalid = Start-Process -FilePath $candidate -ArgumentList '--hobokit-check-update' -WindowStyle Hidden -PassThru -Wait
    if ($invalid.ExitCode -ne 1) { throw "Malformed update check exited with $($invalid.ExitCode)" }
} finally {
    $env:TEMP = $testWindowsTemp
    $env:TMP = $testWindowsTmp
}

Copy-Item -LiteralPath $archive -Destination "$dist/HoboKit-$version-r$revision-windows-x64.zip"
