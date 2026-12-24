$ErrorActionPreference = 'Stop'
$publisher = Join-Path $PSScriptRoot 'publish-r4.ps1'
$repo = 'roadracer/VerseKit'
$repoPath = "repos/$repo"
$tag = 'hobokit-5.13.3-r4'
$commit = 'a62342a6079812a27cc0fdcb9ff78a100310870b'
$id = 496663997
$notesCommit = 'b' * 40
$previousId = 496184039
$api = "https://api.github.com/$repoPath/releases"
$web = "https://github.com/$repo/releases"
$reviewedNotes = "# HoboKit 5.13.3 r4`n`nОписание выпуска.`n`n"
$maintainedNotesPath = Join-Path $PSScriptRoot '../../hobokit/releases/5.13.3-r4.md'
$maintainedNotes = [IO.File]::ReadAllText($maintainedNotesPath).Replace("`r`n", "`n")
$legacy = 'VerseKit-x86_64.AppImage'
$legacySha = '0696aae8a70359cf86c579f244d77e11f4cee7f0679ae14445a511c64cccd6e6'
$binaryNames = @('HoboKit-5.13.3-r4-windows-x64.zip', 'HoboKit-5.13.3-r4-Setup.exe',
    'HoboKit-5.13.3-r4-linux-x86_64.AppImage')
$assetNames = $binaryNames + @($legacy, 'SHA256SUMS.txt', 'hobokit-update.json',
    'hobokit-update.json.sig', 'hobokit-release-p256.pub')
$state = @{}
$testDirectory = Join-Path ([IO.Path]::GetTempPath()) "hobokit-publish-test-$([guid]::NewGuid())"
$null = New-Item -ItemType Directory -Path $testDirectory

function Assert-Equal($Actual, $Expected) {
    if ($Actual -cne $Expected) { throw "Expected [$Expected], got [$Actual]" }
}

function Get-TestAssetBytes([string]$Name) {
    return , ([Text.Encoding]::UTF8.GetBytes("Fixture for $Name"))
}

function Get-TestAssetDigest([string]$Name) {
    if ($state.Maintained) { return $maintainedDigests[$Name] }
    if ($Name -ceq $legacy) { return $legacySha }
    $bytes = Get-TestAssetBytes $Name
    return [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()
}

function New-TestRelease {
    $nextAssetId = 911
    $assets = foreach ($name in $assetNames) {
        $nextAssetId++
        $bytes = Get-TestAssetBytes $name
        $digest = Get-TestAssetDigest $name
        @{
            id = $nextAssetId; node_id = "RA_$nextAssetId"; name = $name; digest = "sha256:$digest"
            size = $bytes.Length; state = 'uploaded'; url = "$api/assets/$nextAssetId"
            browser_download_url = "$web/download/$tag/$name"
        }
    }
    return @{
        id = $id; node_id = 'RE_candidate'; url = "$api/$id"; tag_name = $tag
        name = 'HoboKit 5.13.3 r4'; body = $state.Notes; draft = $state.Draft
        prerelease = $false; immutable = !$state.Draft; assets = @($assets)
    }
}

function git {
    $global:LASTEXITCODE = 0
    switch ($args -join ' ') {
        'rev-parse HEAD' { $state.CheckoutCommit }
        'status --porcelain' {}
        default { throw "Unexpected git call $args" }
    }
}

function gh {
    $global:LASTEXITCODE = 0
    switch ($args -join ' ') {
        "release view $tag --repo github.com/$repo --json databaseId,id,tagName,isDraft" {
            $resolvedId = if ($state.Fault -eq 'different-id') { 821 } else { $id }
            @{ databaseId = $resolvedId; id = 'RE_candidate'; tagName = $tag; isDraft = $state.Draft } | ConvertTo-Json
        }
        "api --hostname github.com -H Cache-Control: no-cache $repoPath/commits/tags/$tag --jq .sha" {
            $state.Events.Add('tag-sha')
            $state.TagReads++
            if (($state.Fault -eq 'moved-tag-before' -and $state.TagReads -eq 2) -or
                ($state.Fault -eq 'moved-tag-after' -and $state.Patches -eq 1)) {
                return ('a' * 40)
            }
            $commit
        }
        "api --hostname github.com -H Cache-Control: no-cache $repoPath/releases/$id" {
            $state.IdsRead++
            $release = New-TestRelease
            switch ($state.Fault) {
                'different-repo' { $release.url = "https://api.github.com/repos/other/VerseKit/releases/$id" }
                'wrong-body' { $release.body = 'Deutscher Veröffentlichungstext' }
                'extra-body-newline' { $release.body += "`n" }
                'missing-body-newline' { $release.body = $release.body.Substring(0, $release.body.Length - 1) }
                'crlf-body' { $release.body = $release.body.Replace("`n", "`r`n") }
                'extra-asset' { $release.assets += $release.assets[0] }
                'wrong-legacy-sha' { ($release.assets | Where-Object { $_.name -ceq $legacy }).digest = 'sha256:' + '0' * 64 }
                'wrong-sums-sha' { ($release.assets | Where-Object name -CEQ 'SHA256SUMS.txt').digest = 'sha256:' + '0' * 64 }
                'replaced-asset' {
                    if ($state.IdsRead -eq 2) {
                        $release.assets[0].id = 333
                        $release.assets[0].url = "$api/assets/333"
                    }
                }
            }
            $release | ConvertTo-Json -Depth 4
        }
        "api --hostname github.com --method PATCH $repoPath/releases/$id -F draft=false -f make_latest=true" {
            Assert-Equal $state.Events[-1] 'tag-sha'
            Assert-Equal $state.DraftChecks 1
            $state.Events.Add('PATCH')
            $state.Patches++
            $state.Draft = $false
            if ($state.Fault -eq 'lost-patch-response') {
                $global:LASTEXITCODE = 28
                return
            }
            New-TestRelease | ConvertTo-Json -Depth 4
        }
        default {
            $file = Get-Item -LiteralPath $args[2] -ErrorAction SilentlyContinue
            $expected = "attestation verify $($args[2]) --repo $repo --hostname github.com " +
                "--signer-workflow $repo/.github/workflows/release.yml --source-ref refs/tags/$tag --source-digest $commit"
            if ($file.Name -cin $binaryNames -and ($args -join ' ') -ceq $expected) {
                $state.Attestations++
                return
            }
            throw "Unexpected gh call $args"
        }
    }
}

function curl.exe {
    $global:LASTEXITCODE = 0
    Assert-Equal $args[0] '-q'
    Assert-Equal ('Authorization:' -cin $args) $true
    $url = $args[-1]
    if ($url -ceq "$api/latest" -and $state.Draft) {
        @{ id = $previousId; tag_name = 'hobokit-5.13.3-r1'; url = "$api/$previousId";
            draft = $false; prerelease = $false } | ConvertTo-Json
        return
    }
    if ($state.Draft) { throw "Unexpected public read of a draft at $url" }
    if ($url -cin @("$api/latest", "$api/tags/$tag")) {
        $state.Events.Add('public')
        $release = New-TestRelease
        if ($state.Fault -eq 'changed-public-body') { $release.body += ' altered' }
        if ($state.Fault -eq 'extra-public-newline') { $release.body += "`n" }
        $release | ConvertTo-Json -Depth 4
        return
    }
    $name = $url.Split('/')[-1]
    if ($name -cnotin $assetNames -or $url -cnotin @("$web/download/$tag/$name", "$web/latest/download/$name")) {
        throw "Unexpected curl URL $url"
    }
    $state.Downloads++
    if ($state.Fault -eq 'public-network-error') {
        $global:LASTEXITCODE = 28
        return
    }
    $path = $args[([array]::IndexOf($args, '--output') + 1)]
    $bytes = Get-TestAssetBytes $name
    if ($state.Fault -eq 'tampered-public-bytes') { $bytes[0] = 0 }
    [IO.File]::WriteAllBytes($path, $bytes)
}

function Get-FileHash([string]$LiteralPath, [string]$Algorithm) {
    $name = [IO.Path]::GetFileName($LiteralPath)
    if ($name -cin $assetNames -and [IO.File]::ReadAllText($LiteralPath) -ceq "Fixture for $name") {
        return @{ Hash = Get-TestAssetDigest $name }
    }
    Microsoft.PowerShell.Utility\Get-FileHash -LiteralPath $LiteralPath -Algorithm $Algorithm
}

function Invoke-TestPython {
    $global:LASTEXITCODE = 0
    if (($args -join ' ') -ceq "-B tools/hobokit-release/draft.py notes $tag $($state.CheckoutCommit)") {
        ConvertTo-Json -InputObject $state.Notes
        return
    }
    Assert-Equal ($args[0..5] -join ' ') "-B tools/hobokit-release/draft.py verify-final $tag $commit $($args[5])"
    $state.DraftChecks++
    if ($state.Fault -eq 'draft-verification-failed') {
        $global:LASTEXITCODE = 1
        return
    }
    $path = $args[-1]
    $null = New-Item -ItemType Directory -Path $path
    foreach ($name in $assetNames) {
        [IO.File]::WriteAllBytes((Join-Path $path $name), (Get-TestAssetBytes $name))
    }
}

function pwsh {
    Assert-Equal ($args[0..5] -join ' ') "-NoProfile -File tools/hobokit-release/verify.ps1 -Tag $tag -Directory"
    Assert-Equal (Split-Path -Leaf $args[6]) 'public-tag'
    Assert-Equal ('-WithoutLegacyR4' -cin $args) $state.Maintained
    $state.ManifestChecks++
    $global:LASTEXITCODE = 0
}

function Reset-State([string]$Fault = '', [bool]$Draft = $true, [switch]$Maintained) {
    $state.Clear()
    $state.Fault = $Fault
    $state.Draft = $Draft
    $state.Maintained = $Maintained.IsPresent
    $state.CheckoutCommit = if ($Maintained) { $notesCommit } else { $commit }
    $state.Notes = if ($Maintained) { $maintainedNotes } else { $reviewedNotes }
    $state.Events = [Collections.Generic.List[string]]::new()
    foreach ($name in 'Patches','IdsRead','TagReads','Downloads','Attestations','DraftChecks','ManifestChecks') {
        $state[$name] = 0
    }
}

function Invoke-Scenario([string]$Name, [string]$ExpectedError, [switch]$VerifyOnly, [switch]$WithReviewedNotes) {
    $observed = ''
    $options = @{}
    if ($WithReviewedNotes) { $options.ReviewedNotesCommit = $state.CheckoutCommit }
    try {
        $result = & $publisher -Commit $commit -ReleaseId $id -Directory (Join-Path $testDirectory $Name) `
            -Python Invoke-TestPython -VerifyOnly:$VerifyOnly @options
        Assert-Equal ($result | Select-Object -Last 1) "Public tag and latest verified for all $($assetNames.Count) assets, release ID $id, commit $commit."
    } catch {
        $observed = $_.Exception.Message
    }
    if ($observed -notlike "*$ExpectedError*" -or (!$ExpectedError -and $observed)) {
        throw "Scenario $Name expected [$ExpectedError]; observed [$observed]"
    }
    "PASS $Name"
}

try {
    Reset-State
    Invoke-Scenario 'publish' ''
    Assert-Equal ($state.Events[0..3] -join ',') 'tag-sha,tag-sha,PATCH,tag-sha'
    Assert-Equal $state.Patches 1
    Assert-Equal $state.DraftChecks 1
    Assert-Equal $state.Downloads 16
    Assert-Equal $state.Attestations 3
    Assert-Equal $state.ManifestChecks 1

    foreach ($scenario in @(
        @{ Fault = 'different-id'; Error = 'tag and ID lookups disagree' }
        @{ Fault = 'different-repo'; Error = 'Release identification' }
        @{ Fault = 'wrong-body'; Error = 'description or attachment count' }
        @{ Fault = 'extra-body-newline'; Error = 'description or attachment count' }
        @{ Fault = 'missing-body-newline'; Error = 'description or attachment count' }
        @{ Fault = 'extra-asset'; Error = 'description or attachment count' }
        @{ Fault = 'wrong-legacy-sha'; Error = "Unexpected metadata for attachment $legacy" }
        @{ Fault = 'replaced-asset'; Error = 'attachments changed during verification' }
        @{ Fault = 'draft-verification-failed'; Error = 'Final draft verification failed' }
        @{ Fault = 'moved-tag-before'; Error = 'tag differs from the reviewed commit' }
    )) {
        Reset-State $scenario.Fault
        Invoke-Scenario $scenario.Fault $scenario.Error
        Assert-Equal $state.Patches 0
    }
    Reset-State
    Invoke-Scenario 'read-only-draft' 'still a draft' -VerifyOnly
    Assert-Equal $state.Patches 0

    foreach ($fault in 'extra-body-newline', 'missing-body-newline', 'extra-public-newline') {
        Reset-State $fault $false
        Invoke-Scenario "read-only-$fault" 'description or attachment count' -VerifyOnly
        Assert-Equal $state.Patches 0
    }
    Reset-State 'crlf-body' $false
    Invoke-Scenario 'read-only-normalizes-crlf' '' -VerifyOnly

    foreach ($scenario in @(
        @{ Fault = 'moved-tag-after'; Error = 'tag differs from the reviewed commit' }
        @{ Fault = 'lost-patch-response'; Error = 'response was lost' }
        @{ Fault = 'public-network-error'; Error = 'Anonymous download failed' }
        @{ Fault = 'tampered-public-bytes'; Error = 'File digest differs' }
        @{ Fault = 'changed-public-body'; Error = 'description or attachment count' }
    )) {
        Reset-State $scenario.Fault
        Invoke-Scenario $scenario.Fault $scenario.Error
        Assert-Equal $state.Patches 1
    }

    Reset-State 'public-network-error'
    Invoke-Scenario 'transient-failure' 'Anonymous download failed'
    Reset-State '' $state.Draft
    Invoke-Scenario 'retry-public' '' -VerifyOnly
    Assert-Equal $state.Patches 0
    Assert-Equal $state.DraftChecks 0
    Assert-Equal $state.Downloads 16
    Assert-Equal $state.Attestations 3
    Assert-Equal $state.ManifestChecks 1

    $assetNames = @($assetNames | Where-Object { $_ -cne $legacy })
    $maintainedDigests = @{
        'HoboKit-5.13.3-r4-windows-x64.zip' = '3133a6aa9ef18d5f981a4f9576b6d51689cf74c4e14caf5acea6d8c52f0ad4d5'
        'HoboKit-5.13.3-r4-Setup.exe' = '0bb9d5e1b3bdde0b7e4f8835363d6128c473570446d38433e9f3bae15970deac'
        'HoboKit-5.13.3-r4-linux-x86_64.AppImage' = '418e174e4553fc2c0a89018181b1485588bf1a460ff23497fba00f31c600cd92'
        'SHA256SUMS.txt' = 'e255695484f846bad0d10b2d3f0b8d687d4012ffe6a331fd1b1d8ae9c854fc2f'
        'hobokit-update.json' = 'f7065bd0ce52e4d6da0bb2a1dd5bcca41a52acc1e38d40f3f5067a6b9191a145'
        'hobokit-update.json.sig' = 'e9e0d72fdb1cf78f5a6bcc5b25688a50454c737f48d2e937b5023bd423d86080'
        'hobokit-release-p256.pub' = 'c002b071ea24ce72f665ceeff4c8ef18315aeb880a4b3c663d1252492475e258'
    }

    Reset-State -Draft $false -Maintained
    Invoke-Scenario 'verify-maintained-release' '' -VerifyOnly -WithReviewedNotes
    Assert-Equal $state.Patches 0
    Assert-Equal $state.DraftChecks 0
    Assert-Equal $state.Downloads 14
    Assert-Equal $state.Attestations 3
    Assert-Equal $state.ManifestChecks 1

    Reset-State -Draft $false -Maintained
    # Simulate a clean checkout whose changed notes match all public release responses.
    $state.CheckoutCommit = 'c' * 40
    $state.Notes += "`nИзменённое описание.`n"
    Invoke-Scenario 'maintained-matching-altered-notes' 'Reviewed release notes digest differs' -VerifyOnly -WithReviewedNotes
    Assert-Equal $state.TagReads 0
    Assert-Equal $state.Downloads 0

    Reset-State -Fault 'changed-public-body' -Draft $false -Maintained
    Invoke-Scenario 'maintained-changed-public-body' 'description or attachment count' -VerifyOnly -WithReviewedNotes
    Assert-Equal $state.Downloads 0

    Reset-State -Draft $false -Maintained
    Invoke-Scenario 'maintained-mode-cannot-publish' 'only for verifying' -WithReviewedNotes
    Assert-Equal $state.Patches 0

    Reset-State -Fault 'wrong-sums-sha' -Draft $false -Maintained
    Invoke-Scenario 'maintained-wrong-sums' 'Unexpected metadata for attachment SHA256SUMS.txt' -VerifyOnly -WithReviewedNotes
    Assert-Equal $state.Downloads 0

    Reset-State -Fault 'extra-asset' -Draft $false -Maintained
    Invoke-Scenario 'maintained-extra-asset' 'description or attachment count' -VerifyOnly -WithReviewedNotes
    Assert-Equal $state.Downloads 0
} finally {
    $resolved = (Resolve-Path -LiteralPath $testDirectory).Path
    if ($resolved -ceq [IO.Path]::GetFullPath($testDirectory)) {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}
