param(
    [Parameter(Mandatory)][string]$Tag,
    [Parameter(Mandatory)][string]$Directory,
    [string]$ProductVersion,
    [switch]$Unsigned,
    [switch]$WithoutLegacyR4
)

$ErrorActionPreference = 'Stop'
if ($Tag -cnotmatch '^hobokit-(\d+\.\d+\.\d+)-r([1-9]\d*)$') { throw 'Invalid HoboKit tag' }
if ($WithoutLegacyR4 -and ($Unsigned -or $Tag -cne 'hobokit-5.13.3-r4')) {
    throw 'The seven-asset check is only for the signed HoboKit r4 release'
}
$version = $Matches[1]
$revision = [int]$Matches[2]
$stem = "HoboKit-$version-r$revision"
$files = @("$stem-windows-x64.zip", "$stem-Setup.exe", "$stem-linux-x86_64.AppImage")
$modern = $Tag -cnotmatch '^hobokit-5\.13\.3-r(?:[1-9]|1[0-4])$'
if ($modern) {
    if ($ProductVersion -cnotmatch '^[0-9]+\.[0-9]+\.[0-9]+$') { throw 'Expected product version required' }
    $publicStem = "HoboKit-$ProductVersion"
    $files = @("$publicStem-windows-x64.zip", "$publicStem-Setup.exe", "$publicStem-linux-x86_64.AppImage", $files[0], $files[2])
}
$directoryPath = (Resolve-Path -LiteralPath $Directory).Path
if (!$WithoutLegacyR4 -and $Tag -cin @('hobokit-5.13.3-r2', 'hobokit-5.13.3-r3', 'hobokit-5.13.3-r4')) {
    $files += 'VerseKit-x86_64.AppImage'
    $legacy = Get-FileHash -LiteralPath (Join-Path $directoryPath $files[-1])
    if ($legacy.Hash -cne '0696AAE8A70359CF86C579F244D77E11F4CEE7F0679AE14445A511C64CCCD6E6') {
        throw 'Wrong AUR AppImage'
    }
}
$digests = foreach ($name in $files) {
    $digest = Get-FileHash -LiteralPath (Join-Path $directoryPath $name) -Algorithm SHA256
    "$($digest.Hash.ToLowerInvariant())  $name"
}
$sums = (Get-Content -LiteralPath (Join-Path $directoryPath 'SHA256SUMS.txt')) -creplace '^([a-f0-9]{64}) \*', '$1  '
if (($sums -join "`n") -cne ($digests -join "`n")) { throw 'Release checksum list differs' }
if ($modern) {
    if ($digests[0].Split(' ')[0] -cne $digests[3].Split(' ')[0] -or
        $digests[2].Split(' ')[0] -cne $digests[4].Split(' ')[0]) { throw 'Compatibility copies differ' }
} elseif (!$Unsigned -and $Tag -ceq 'hobokit-5.13.3-r14') {
    $copies = foreach ($index in 0..2) {
        $copyName = $files[$index].Replace($stem, 'HoboKit-1.0.0')
        $hash = (Get-FileHash -LiteralPath (Join-Path $directoryPath $copyName)).Hash.ToLowerInvariant()
        if ($hash -cne $digests[$index].Split(' ')[0]) { throw "Different release copy: $copyName" }
        "$hash  $copyName"
    }
    $publicSums = Get-Content -LiteralPath (Join-Path $directoryPath 'SHA256SUMS-1.0.0.txt')
    if (($publicSums -join "`n") -cne ($copies -join "`n")) { throw 'Product checksum list differs' }
}
if ($Unsigned) { $digests; return }

$publicFile = Join-Path $directoryPath 'hobokit-release-p256.pub'
$public = [IO.File]::ReadAllBytes($publicFile)
$expectedKey = 'C002B071EA24CE72F665CEEFF4C8EF18315AEB880A4B3C663D1252492475E258'
if ($public.Length -ne 65 -or $public[0] -ne 4 -or (Get-FileHash -LiteralPath $publicFile).Hash -cne $expectedKey) {
    throw 'Unexpected release public key'
}
$platforms = @{ 'hobokit-update.json' = 0 }
if ($version -cne '5.13.3' -or $revision -ge 14) { $platforms['hobokit-update-linux.json'] = 2 }
if ($modern) {
    $platforms = @{ 'hobokit-update.json' = 3; 'hobokit-update-linux.json' = 4
                    'hobokit-product.json' = 0; 'hobokit-product-linux.json' = 2 }
}
foreach ($name in $platforms.Keys) {
    $index = $platforms[$name]
    $manifestBytes = [IO.File]::ReadAllBytes((Join-Path $directoryPath $name))
    $signature = [IO.File]::ReadAllBytes((Join-Path $directoryPath "$name.sig"))
    if ($manifestBytes.Length -gt 2048 -or $signature.Length -ne 64) { throw 'Invalid update metadata size' }
    $point = [Security.Cryptography.ECPoint]::new()
    $point.X = [byte[]]$public[1..32]
    $point.Y = [byte[]]$public[33..64]
    $parameters = [Security.Cryptography.ECParameters]::new()
    $parameters.Curve = [Security.Cryptography.ECCurve+NamedCurves]::nistP256
    $parameters.Q = $point
    $verifier = [Security.Cryptography.ECDsa]::Create($parameters)
    try {
        if (!$verifier.VerifyData($manifestBytes, $signature, [Security.Cryptography.HashAlgorithmName]::SHA256,
            [Security.Cryptography.DSASignatureFormat]::IeeeP1363FixedFieldConcatenation)) {
            throw 'Manifest signature did not verify with the public key'
        }
    } finally {
        $verifier.Dispose()
    }
    $manifest = [Text.Encoding]::UTF8.GetString($manifestBytes) | ConvertFrom-Json
    $archive = Get-Item -LiteralPath (Join-Path $directoryPath $files[$index])
    $archiveDigest = $digests[$index].Split(' ')[0]
    if ($manifest.tag -cne $Tag -or $manifest.asset -cne $archive.Name -or $manifest.size -ne $archive.Length -or
        $manifest.sha256 -cne $archiveDigest -or $manifest.version -cne $version -or $manifest.revision -ne $revision) {
        throw 'Signed update metadata does not match the release asset and tag'
    }
}
$digests
'ECDSA P-256 SHA-256 manifest signature verified'
