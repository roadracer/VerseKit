# HoboKit release metadata. Run on the maintainer's Windows account, after packaging.
param(
    [Parameter(Mandatory)][string]$Archive,
    [Parameter(Mandatory)][string]$ProductVersion,
    [Parameter(Mandatory)][string]$PublicKey
)
$ErrorActionPreference = 'Stop'
$file = Get-Item -LiteralPath $Archive
if ($file.Name -cnotmatch '^HoboKit-([0-9]+\.[0-9]+\.[0-9]+)-r([1-9][0-9]*)-windows-x64\.zip$') {
    throw 'Unexpected HoboKit archive name'
}
$version = $Matches[1]
$revision = [int]$Matches[2]
$tag = "hobokit-$version-r$revision"
& "$PSScriptRoot/verify.ps1" -Unsigned -Tag $tag -Directory $file.DirectoryName -ProductVersion $ProductVersion
$keyName = 'HoboKit.Release.P256.v1'
$store = [System.Security.Cryptography.CngProvider]::MicrosoftSoftwareKeyStorageProvider
$key = [System.Security.Cryptography.CngKey]::Open($keyName, $store)
try {
    $signer = [System.Security.Cryptography.ECDsaCng]::new($key)
    $pub = $signer.ExportParameters($false)
    [byte[]]$point = @(4) + $pub.Q.X + $pub.Q.Y
    if ([Convert]::ToBase64String($point) -cne [Convert]::ToBase64String([IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $PublicKey).Path))) {
        throw 'Public key mismatch'
    }
    $linux = Get-Item -LiteralPath (Join-Path $file.DirectoryName "HoboKit-$version-r$revision-linux-x86_64.AppImage")
    $targets = [ordered]@{
        'hobokit-update.json' = $file
        'hobokit-update-linux.json' = $linux
        'hobokit-product.json' = Get-Item -LiteralPath (Join-Path $file.DirectoryName "HoboKit-$ProductVersion-windows-x64.zip")
        'hobokit-product-linux.json' = Get-Item -LiteralPath (Join-Path $file.DirectoryName "HoboKit-$ProductVersion-linux-x86_64.AppImage")
    }
    foreach ($name in $targets.Keys) {
        $asset = $targets[$name]
        $digest = (Get-FileHash -LiteralPath $asset.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        $manifest = [ordered]@{
            tag = "hobokit-$version-r$revision"
            version = $version
            revision = $revision
            asset = $asset.Name
            size = $asset.Length
            sha256 = $digest
        }
        $bytes = [Text.Encoding]::UTF8.GetBytes(($manifest | ConvertTo-Json -Compress))
        $hash = [System.Security.Cryptography.HashAlgorithmName]::SHA256
        $sig = $signer.SignData($bytes, $hash)
        if ($sig.Length -ne 64 -or !$signer.VerifyData($bytes, $sig, $hash)) { throw 'Signature verification failed' }
        $path = Join-Path $asset.DirectoryName $name
        [IO.File]::WriteAllBytes($path, $bytes)
        [IO.File]::WriteAllBytes("$path.sig", $sig)
        $manifest
    }
} finally {
    if ($signer) { $signer.Dispose() }
    $key.Dispose()
}
