param(
    [Parameter(Mandatory)][string]$Directory,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$Commit,
    [Parameter(Mandatory)][long]$ReleaseId,
    [string]$Python = 'python',
    [switch]$VerifyOnly,
    [ValidatePattern('^[0-9a-f]{40}$')][string]$ReviewedNotesCommit
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$repo = 'roadracer/VerseKit'
$tag = 'hobokit-5.13.3-r4'
$previous = 'hobokit-5.13.3-r1'
$previousId = 496184039
$legacyName = 'VerseKit-x86_64.AppImage'
$legacyDigest = 'sha256:0696aae8a70359cf86c579f244d77e11f4cee7f0679ae14445a511c64cccd6e6'
$binaryNames = @('HoboKit-5.13.3-r4-windows-x64.zip', 'HoboKit-5.13.3-r4-Setup.exe',
    'HoboKit-5.13.3-r4-linux-x86_64.AppImage')
$requiredAssets = $binaryNames + @('SHA256SUMS.txt', 'hobokit-update.json',
    'hobokit-update.json.sig', 'hobokit-release-p256.pub')
$expectedDigests = @{ $legacyName = $legacyDigest }
$checkoutCommit = $Commit
if ($ReviewedNotesCommit) {
    if (!$VerifyOnly -or $ReleaseId -ne 496663997 -or $Commit -cne 'a62342a6079812a27cc0fdcb9ff78a100310870b') {
        throw 'Reviewed notes are only for verifying the published HoboKit r4 at its original tag'
    }
    $checkoutCommit = $ReviewedNotesCommit
    $expectedNotesDigest = '89f01ccf22643f6e18d1e0597492ccfe5db72e3905f6bbc44ed7a751774a8470'
    $expectedDigests = @{
        'HoboKit-5.13.3-r4-windows-x64.zip' = 'sha256:3133a6aa9ef18d5f981a4f9576b6d51689cf74c4e14caf5acea6d8c52f0ad4d5'
        'HoboKit-5.13.3-r4-Setup.exe' = 'sha256:0bb9d5e1b3bdde0b7e4f8835363d6128c473570446d38433e9f3bae15970deac'
        'HoboKit-5.13.3-r4-linux-x86_64.AppImage' = 'sha256:418e174e4553fc2c0a89018181b1485588bf1a460ff23497fba00f31c600cd92'
        'SHA256SUMS.txt' = 'sha256:e255695484f846bad0d10b2d3f0b8d687d4012ffe6a331fd1b1d8ae9c854fc2f'
        'hobokit-update.json' = 'sha256:f7065bd0ce52e4d6da0bb2a1dd5bcca41a52acc1e38d40f3f5067a6b9191a145'
        'hobokit-update.json.sig' = 'sha256:e9e0d72fdb1cf78f5a6bcc5b25688a50454c737f48d2e937b5023bd423d86080'
        'hobokit-release-p256.pub' = 'sha256:c002b071ea24ce72f665ceeff4c8ef18315aeb880a4b3c663d1252492475e258'
    }
} else {
    $requiredAssets += $legacyName
}
$repoPath = "repos/$repo"
$releasePath = "$repoPath/releases/$ReleaseId"
$releaseApi = 'https://api.github.com'
$releaseUrl = "https://github.com/$repo/releases"
$noCache = 'Cache-Control: no-cache'
$curlOptions = @('-q', '--silent', '--show-error', '--fail', '--location', '--retry', '2',
    '--retry-all-errors', '--retry-max-time', '20', '--connect-timeout', '15', '--max-time', '180',
    '--proto', '=https', '--proto-redir', '=https', '-H', 'Authorization:', '-H', $noCache)

function Assert-CleanCheckout {
    $currentCommit = & git rev-parse HEAD
    if ($LASTEXITCODE -ne 0 -or $currentCommit -cne $checkoutCommit) { throw 'Reviewed checkout changed' }
    $status = & git status --porcelain
    if ($LASTEXITCODE -ne 0 -or $status) { throw 'Reviewed checkout must be clean' }
}

function Assert-RemoteTag {
    $sha = & gh api --hostname github.com -H $noCache "$repoPath/commits/tags/$tag" --jq '.sha'
    if ($LASTEXITCODE -ne 0 -or $sha -cne $Commit) { throw 'GitHub tag differs from the reviewed commit' }
}

function Get-PublicRelease([string]$Route) {
    $result = & curl.exe @curlOptions -H 'Accept: application/vnd.github+json' "$releaseApi/$repoPath/releases/$Route"
    if ($LASTEXITCODE -ne 0) { throw "Anonymous release lookup failed for $Route" }
    return ($result | ConvertFrom-Json)
}

function Get-PublicationTarget {
    $tagResult = & gh release view $tag --repo "github.com/$repo" --json 'databaseId,id,tagName,isDraft'
    if ($LASTEXITCODE -ne 0) { throw 'Release lookup by tag failed' }
    $byTag = $tagResult | ConvertFrom-Json
    $idResult = & gh api --hostname github.com -H $noCache $releasePath
    if ($LASTEXITCODE -ne 0) { throw "Release lookup failed for ID $ReleaseId" }
    $byId = $idResult | ConvertFrom-Json
    if ($byTag.databaseId -ne $ReleaseId -or $byTag.tagName -cne $tag -or
        $byTag.id -cne $byId.node_id -or $byTag.isDraft -cne $byId.draft) {
        throw 'Release tag and ID lookups disagree'
    }
    return $byId
}

function Get-VerifiedFingerprint($Release, [bool]$Draft) {
    if ($Release.id -ne $ReleaseId -or !$Release.node_id -or $Release.url -cne "$releaseApi/$releasePath" -or
        $Release.tag_name -cne $tag -or $Release.draft -isnot [bool] -or $Release.draft -ne $Draft -or
        $Release.prerelease -ne $false -or ($Draft -and $Release.immutable) -or
        $Release.name -cne 'HoboKit 5.13.3 r4' -or
        $Release.body -isnot [string] -or
        ![string]::Equals($Release.body.Replace("`r`n", "`n"), $notes, [StringComparison]::Ordinal) -or
        @($Release.assets).Count -ne $requiredAssets.Count) {
        throw 'Release identification, status, description or attachment count differs from the reviewed release'
    }
    $assetIds = @()
    $assets = foreach ($name in $requiredAssets) {
        $matchesByName = @($Release.assets | Where-Object name -CEQ $name)
        if ($matchesByName.Count -ne 1) { throw "Missing or duplicate attachment $name" }
        $asset = $matchesByName[0]
        if ($asset.id -le 0 -or $asset.id -in $assetIds -or !$asset.node_id -or $asset.size -le 0 -or
            $asset.url -cne "$releaseApi/$repoPath/releases/assets/$($asset.id)" -or
            (!$Draft -and $asset.browser_download_url -cne "$releaseUrl/download/$tag/$name") -or
            $asset.state -cne 'uploaded' -or $asset.digest -cnotmatch '^sha256:[0-9a-f]{64}$' -or
            ($expectedDigests.ContainsKey($name) -and $asset.digest -cne $expectedDigests[$name])) {
            throw "Unexpected metadata for attachment $name"
        }
        $assetIds += $asset.id
        $asset | Select-Object id,node_id,name,size,digest
    }
    return (ConvertTo-Json -Compress -Depth 4 -InputObject @($Release.node_id, $notes, $assets))
}

function Assert-ReleaseUnchanged($Release, [bool]$Draft) {
    if ((Get-VerifiedFingerprint $Release $Draft) -cne $fingerprint) {
        throw 'Release identity, body or attachments changed during verification'
    }
}

function Assert-PreviousLatest {
    $latest = Get-PublicRelease 'latest'
    if ($latest.id -ne $previousId -or $latest.tag_name -cne $previous -or
        $latest.url -cne "$releaseApi/$repoPath/releases/$previousId" -or
        $latest.draft -ne $false -or $latest.prerelease -ne $false) {
        throw 'Previous latest release changed'
    }
}

function Assert-AssetBytes([string]$Path, $Asset) {
    if ((Get-Item -LiteralPath $Path).Length -ne $Asset.size) { throw "File size differs for $Path" }
    $sha256 = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
    if ("sha256:$sha256" -cne $Asset.digest) { throw "File digest differs for $Path" }
}

if ($ReleaseId -le 0 -or $ReleaseId -eq $previousId -or $ReleaseId -eq 496185938) {
    throw 'Pass the numeric ID of the signed HoboKit r4 release'
}
$resolvedDirectory = [IO.Path]::GetFullPath($Directory, (Get-Location).Path)
if (Test-Path -LiteralPath $resolvedDirectory) { throw 'Use a new directory for the publication check' }
Push-Location -LiteralPath "$PSScriptRoot/../.."
try {
    Assert-CleanCheckout
    $notesJson = & $Python -B tools/hobokit-release/draft.py notes $tag $checkoutCommit
    if ($LASTEXITCODE -ne 0) { throw 'Reviewed release notes could not be read' }
    $notes = $notesJson | ConvertFrom-Json
    if ($notes -isnot [string] -or !$notes.Trim()) { throw 'Reviewed release notes could not be read' }
    if ($ReviewedNotesCommit) {
        # draft.py returns the notes with CRLF already normalized to LF.
        $notesBytes = [Text.Encoding]::UTF8.GetBytes($notes)
        $notesDigest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($notesBytes)).ToLowerInvariant()
        if ($notesDigest -cne $expectedNotesDigest) { throw 'Reviewed release notes digest differs from the maintained release' }
    }
    Assert-RemoteTag
    $before = Get-PublicationTarget
    $fingerprint = Get-VerifiedFingerprint $before $before.draft
    if ($VerifyOnly -and $before.draft) { throw 'The expected release is still a draft' }
    $null = New-Item -ItemType Directory -Path $resolvedDirectory
    $tagDirectory = Join-Path $resolvedDirectory 'public-tag'
    $latestDirectory = Join-Path $resolvedDirectory 'public-latest'
    $null = New-Item -ItemType Directory -Path $tagDirectory, $latestDirectory

    if ($before.draft) {
        Assert-PreviousLatest
        $draftDirectory = Join-Path $resolvedDirectory 'draft'
        & $Python -B tools/hobokit-release/draft.py verify-final $tag $Commit $draftDirectory
        if ($LASTEXITCODE -ne 0) { throw 'Final draft verification failed' }
        foreach ($asset in $before.assets) {
            Assert-AssetBytes (Join-Path $draftDirectory $asset.name) $asset
        }
        Assert-CleanCheckout
        Assert-PreviousLatest
        Assert-ReleaseUnchanged (Get-PublicationTarget) $true
        Assert-RemoteTag
        # GitHub's release endpoint has no conditional update. Change only the verified ID and publish flags.
        $result = & gh api --hostname github.com --method PATCH $releasePath -F 'draft=false' -f 'make_latest=true'
        if ($LASTEXITCODE -ne 0) {
            throw "Publishing release $ReleaseId failed or its response was lost. Inspect the same release ID before retrying."
        }
        Assert-RemoteTag
        Assert-ReleaseUnchanged ($result | ConvertFrom-Json) $false
    }

    Assert-ReleaseUnchanged (Get-PublicRelease "tags/$tag") $false
    Assert-ReleaseUnchanged (Get-PublicRelease 'latest') $false
    foreach ($asset in $before.assets) {
        foreach ($download in @(@{Url="$releaseUrl/download/$tag/$($asset.name)"; Directory=$tagDirectory},
                @{Url="$releaseUrl/latest/download/$($asset.name)"; Directory=$latestDirectory})) {
            $path = Join-Path $download.Directory $asset.name
            & curl.exe @curlOptions --output $path $download.Url
            if ($LASTEXITCODE -ne 0) { throw "Anonymous download failed for $($download.Url)" }
            Assert-AssetBytes $path $asset
        }
        "$($asset.name) $($asset.digest)"
    }
    foreach ($name in $binaryNames) {
        & gh attestation verify (Join-Path $tagDirectory $name) --repo $repo --hostname github.com `
            --signer-workflow "$repo/.github/workflows/release.yml" --source-ref "refs/tags/$tag" --source-digest $Commit
        if ($LASTEXITCODE -ne 0) { throw "Public artifact attestation failed for $name" }
    }
    $manifestOptions = @()
    if ($ReviewedNotesCommit) { $manifestOptions += '-WithoutLegacyR4' }
    & pwsh -NoProfile -File tools/hobokit-release/verify.ps1 -Tag $tag -Directory $tagDirectory @manifestOptions
    if ($LASTEXITCODE -ne 0) { throw 'Public manifest verification failed' }
    Assert-ReleaseUnchanged (Get-PublicRelease "tags/$tag") $false
    Assert-ReleaseUnchanged (Get-PublicRelease 'latest') $false
    Assert-RemoteTag
    "Public tag and latest verified for all $($requiredAssets.Count) assets, release ID $ReleaseId, commit $Commit."
} finally {
    Pop-Location
}
