param(
    [Parameter(Mandatory)][string]$Directory,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$Commit,
    [Parameter(Mandatory)][long]$ReleaseId,
    [string]$Python = 'python',
    [switch]$VerifyOnly
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$repo = 'roadracer/VerseKit'
$tag = 'hobokit-5.13.3-r3'
$previous = 'hobokit-5.13.3-r1'
$previousId = 496184039
$legacyName = 'VerseKit-x86_64.AppImage'
$legacyDigest = 'sha256:0696aae8a70359cf86c579f244d77e11f4cee7f0679ae14445a511c64cccd6e6'
$binaryNames = @('HoboKit-5.13.3-r3-windows-x64.zip', 'HoboKit-5.13.3-r3-Setup.exe',
    'HoboKit-5.13.3-r3-linux-x86_64.AppImage')
$requiredAssets = $binaryNames + @($legacyName, 'SHA256SUMS.txt', 'hobokit-update.json',
    'hobokit-update.json.sig', 'hobokit-release-p256.pub')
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
    if ($LASTEXITCODE -ne 0 -or $currentCommit -cne $Commit) { throw 'Reviewed checkout changed' }
    $status = & git status --porcelain
    if ($LASTEXITCODE -ne 0 -or $status) { throw 'Reviewed checkout must be clean' }
}

function Assert-RemoteTag {
    $sha = & gh api --hostname github.com -H $noCache "$repoPath/commits/tags/$tag" --jq '.sha'
    if ($LASTEXITCODE -ne 0 -or $sha -cne $Commit) { throw 'GitHub tag differs from the reviewed commit' }
}

function Assert-SuccessfulReleaseRun {
    $result = & gh api --hostname github.com -H $noCache --paginate --slurp `
        "$repoPath/actions/workflows/release.yml/runs?event=push&head_sha=$Commit&per_page=100"
    if ($LASTEXITCODE -ne 0) { throw 'Release workflow lookup failed' }
    $runs = $result | ConvertFrom-Json -NoEnumerate
    $matchingRuns = @($runs.workflow_runs | Where-Object {
        $_.head_branch -ceq $tag -and $_.head_sha -ceq $Commit -and $_.event -ceq 'push' -and
            $_.path -ceq '.github/workflows/release.yml'
    })
    if ($matchingRuns.Count -ne 1 -or $matchingRuns[0].id -le 0 -or
        $matchingRuns[0].status -cne 'completed' -or $matchingRuns[0].conclusion -cne 'success') {
        throw 'A unique successful release workflow run is required for the reviewed tag and commit'
    }
    $run = $matchingRuns[0]
    $result = & gh api --hostname github.com -H $noCache --paginate --slurp `
        "$repoPath/actions/runs/$($run.id)/jobs?filter=all&per_page=100"
    if ($LASTEXITCODE -ne 0) { throw 'Release job lookup failed' }
    $pages = $result | ConvertFrom-Json -NoEnumerate
    # A rerun may keep successful jobs from an earlier attempt of this same run.
    foreach ($name in 'windows', 'linux', 'hobokit-windows-checks', 'hobokit-draft') {
        $jobs = @($pages.jobs | Where-Object name -CEQ $name | Sort-Object run_attempt -Descending)
        if ($jobs.Count -eq 0 -or $jobs[0].run_attempt -le 0 -or $jobs[0].run_attempt -gt $run.run_attempt -or
            ($jobs.Count -gt 1 -and $jobs[0].run_attempt -eq $jobs[1].run_attempt) -or
            $jobs[0].run_id -ne $run.id -or $jobs[0].head_sha -cne $Commit -or
            $jobs[0].status -cne 'completed' -or $jobs[0].conclusion -cne 'success') {
            throw "Successful release job required: $name"
        }
    }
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
        $Release.name -cne 'HoboKit 5.13.3 r3' -or
        $Release.body.Replace("`r`n", "`n").TrimEnd("`n") -cne $notes -or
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
            ($name -ceq $legacyName -and $asset.digest -cne $legacyDigest)) {
            throw "Unexpected metadata for attachment $name"
        }
        $assetIds += $asset.id
        $asset | Select-Object id,node_id,name,size,digest
    }
    return (ConvertTo-Json -Compress -Depth 4 -InputObject @($Release.node_id, $Release.body, $assets))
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
    throw 'Pass the numeric ID of the signed HoboKit r3 release'
}
$resolvedDirectory = [IO.Path]::GetFullPath($Directory, (Get-Location).Path)
if (Test-Path -LiteralPath $resolvedDirectory) { throw 'Use a new directory for the publication check' }
Push-Location -LiteralPath "$PSScriptRoot/../.."
try {
    Assert-CleanCheckout
    $notes = ((& git show "${Commit}:hobokit/releases/5.13.3-r3.md") -join "`n").TrimEnd("`n")
    if ($LASTEXITCODE -ne 0 -or !$notes.Trim()) { throw 'Reviewed release notes could not be read' }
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
        Assert-SuccessfulReleaseRun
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
    & pwsh -NoProfile -File tools/hobokit-release/verify.ps1 -Tag $tag -Directory $tagDirectory
    if ($LASTEXITCODE -ne 0) { throw 'Public manifest verification failed' }
    Assert-ReleaseUnchanged (Get-PublicRelease "tags/$tag") $false
    Assert-ReleaseUnchanged (Get-PublicRelease 'latest') $false
    Assert-RemoteTag
    "Public tag and latest verified for all eight assets, release ID $ReleaseId, commit $Commit."
} finally {
    Pop-Location
}
