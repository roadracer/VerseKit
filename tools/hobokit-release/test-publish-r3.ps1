$ErrorActionPreference = 'Stop'
$publisher = Join-Path $PSScriptRoot 'publish-r3.ps1'
$repo = 'roadracer/VerseKit'
$repoPath = "repos/$repo"
$tag = 'hobokit-5.13.3-r3'
$commit = 'b' * 40
$id = 61100123
$runId = 91720394
$previousId = 496184039
$api = "https://api.github.com/$repoPath/releases"
$web = "https://github.com/$repo/releases"
$notes = "# HoboKit 5.13.3 r3`n`nОписание выпуска."
$legacy = 'VerseKit-x86_64.AppImage'
$legacySha = '0696aae8a70359cf86c579f244d77e11f4cee7f0679ae14445a511c64cccd6e6'
$binaryNames = @('HoboKit-5.13.3-r3-windows-x64.zip', 'HoboKit-5.13.3-r3-Setup.exe',
    'HoboKit-5.13.3-r3-linux-x86_64.AppImage')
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

function New-TestRelease {
    $nextAssetId = 911
    $assets = foreach ($name in $assetNames) {
        $nextAssetId++
        $bytes = Get-TestAssetBytes $name
        $digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()
        if ($name -ceq $legacy) { $digest = $legacySha }
        @{
            id = $nextAssetId; node_id = "RA_$nextAssetId"; name = $name; digest = "sha256:$digest"
            size = $bytes.Length; state = 'uploaded'; url = "$api/assets/$nextAssetId"
            browser_download_url = "$web/download/$tag/$name"
        }
    }
    return @{
        id = $id; node_id = 'RE_candidate'; url = "$api/$id"; tag_name = $tag
        name = 'HoboKit 5.13.3 r3'; body = "$notes`n"; draft = $state.Draft
        prerelease = $false; immutable = !$state.Draft; assets = @($assets)
    }
}

function git {
    $global:LASTEXITCODE = 0
    switch ($args -join ' ') {
        'rev-parse HEAD' { $commit }
        'status --porcelain' {}
        "show ${commit}:hobokit/releases/5.13.3-r3.md" { $notes -split "`n" }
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
                'extra-asset' { $release.assets += $release.assets[0] }
                'wrong-legacy-sha' { ($release.assets | Where-Object { $_.name -ceq $legacy }).digest = 'sha256:' + '0' * 64 }
                'replaced-asset' {
                    if ($state.IdsRead -eq 2) {
                        $release.assets[0].id = 333
                        $release.assets[0].url = "$api/assets/333"
                    }
                }
            }
            $release | ConvertTo-Json -Depth 4
        }
        "api --hostname github.com -H Cache-Control: no-cache --paginate --slurp $repoPath/actions/workflows/release.yml/runs?event=push&head_sha=$commit&per_page=100" {
            $state.RunReads++
            $run = @{ id = $runId; head_branch = $tag; head_sha = $commit; event = 'push';
                path = '.github/workflows/release.yml'; status = 'completed'; conclusion = 'success'; run_attempt = 1 }
            switch ($state.Fault) {
                'different-run-ref' { $run.head_branch = 'candidate' }
                'failed-run' { $run.conclusion = 'failure' }
                'partial-rerun' { $run.run_attempt = 2 }
                'superseded-job' { $run.run_attempt = 2 }
            }
            ConvertTo-Json -Depth 4 -InputObject @(@{ workflow_runs = @($run) })
        }
        "api --hostname github.com -H Cache-Control: no-cache --paginate --slurp $repoPath/actions/runs/$runId/jobs?filter=all&per_page=100" {
            $state.JobReads++
            $jobs = foreach ($name in 'windows', 'linux', 'hobokit-windows-checks', 'hobokit-draft') {
                @{ name = $name; run_id = $runId; head_sha = $commit; status = 'completed';
                    conclusion = 'success'; run_attempt = 1 }
            }
            switch ($state.Fault) {
                'skipped-check' { $jobs[2].conclusion = 'skipped' }
                'cancelled-build' { $jobs[0].conclusion = 'cancelled' }
                'missing-draft-job' { $jobs = $jobs[0..2] }
                'partial-rerun' { $jobs[3].run_attempt = 2 }
                'superseded-job' {
                    $jobs += @{ name = 'hobokit-windows-checks'; run_id = $runId; head_sha = $commit;
                        status = 'completed'; conclusion = 'failure'; run_attempt = 2 }
                }
            }
            ConvertTo-Json -Depth 4 -InputObject @(@{ jobs = @($jobs) })
        }
        "api --hostname github.com --method PATCH $repoPath/releases/$id -F draft=false -f make_latest=true" {
            Assert-Equal $state.Events[-1] 'tag-sha'
            Assert-Equal $state.RunReads 1
            Assert-Equal $state.JobReads 1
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
    if ([IO.Path]::GetFileName($LiteralPath) -ceq $legacy -and
        [IO.File]::ReadAllText($LiteralPath) -ceq "Fixture for $legacy") {
        return @{ Hash = $legacySha }
    }
    Microsoft.PowerShell.Utility\Get-FileHash -LiteralPath $LiteralPath -Algorithm $Algorithm
}

function Invoke-TestPython {
    Assert-Equal ($args[0..5] -join ' ') "-B tools/hobokit-release/draft.py verify-final $tag $commit $($args[5])"
    $state.DraftChecks++
    $path = $args[-1]
    $null = New-Item -ItemType Directory -Path $path
    foreach ($name in $assetNames) {
        [IO.File]::WriteAllBytes((Join-Path $path $name), (Get-TestAssetBytes $name))
    }
    $global:LASTEXITCODE = 0
}

function pwsh {
    Assert-Equal ($args[0..5] -join ' ') "-NoProfile -File tools/hobokit-release/verify.ps1 -Tag $tag -Directory"
    Assert-Equal (Split-Path -Leaf $args[-1]) 'public-tag'
    $state.ManifestChecks++
    $global:LASTEXITCODE = 0
}

function Reset-State([string]$Fault = '', [bool]$Draft = $true) {
    $state.Clear()
    $state.Fault = $Fault
    $state.Draft = $Draft
    $state.Events = [Collections.Generic.List[string]]::new()
    foreach ($name in 'Patches','IdsRead','TagReads','RunReads','JobReads','Downloads','Attestations','DraftChecks','ManifestChecks') {
        $state[$name] = 0
    }
}

function Invoke-Scenario([string]$Name, [string]$ExpectedError, [switch]$VerifyOnly) {
    $observed = ''
    try {
        $result = & $publisher -Commit $commit -ReleaseId $id -Directory (Join-Path $testDirectory $Name) `
            -Python Invoke-TestPython -VerifyOnly:$VerifyOnly
        Assert-Equal ($result | Select-Object -Last 1) "Public tag and latest verified for all eight assets, release ID $id, commit $commit."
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

    Reset-State 'partial-rerun'
    Invoke-Scenario 'partial-rerun' ''
    Assert-Equal $state.Patches 1

    foreach ($scenario in @(
        @{ Fault = 'different-id'; Error = 'tag and ID lookups disagree' }
        @{ Fault = 'different-repo'; Error = 'Release identification' }
        @{ Fault = 'wrong-body'; Error = 'description or attachment count' }
        @{ Fault = 'extra-asset'; Error = 'description or attachment count' }
        @{ Fault = 'wrong-legacy-sha'; Error = "Unexpected metadata for attachment $legacy" }
        @{ Fault = 'replaced-asset'; Error = 'attachments changed during verification' }
        @{ Fault = 'different-run-ref'; Error = 'successful release workflow run is required' }
        @{ Fault = 'failed-run'; Error = 'successful release workflow run is required' }
        @{ Fault = 'skipped-check'; Error = 'Successful release job required: hobokit-windows-checks' }
        @{ Fault = 'cancelled-build'; Error = 'Successful release job required: windows' }
        @{ Fault = 'missing-draft-job'; Error = 'Successful release job required: hobokit-draft' }
        @{ Fault = 'superseded-job'; Error = 'Successful release job required: hobokit-windows-checks' }
        @{ Fault = 'moved-tag-before'; Error = 'tag differs from the reviewed commit' }
    )) {
        Reset-State $scenario.Fault
        Invoke-Scenario $scenario.Fault $scenario.Error
        Assert-Equal $state.Patches 0
    }
    Reset-State
    Invoke-Scenario 'read-only-draft' 'still a draft' -VerifyOnly
    Assert-Equal $state.Patches 0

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
    Assert-Equal $state.RunReads 0
    Assert-Equal $state.Downloads 16
    Assert-Equal $state.Attestations 3
    Assert-Equal $state.ManifestChecks 1
} finally {
    $resolved = (Resolve-Path -LiteralPath $testDirectory).Path
    if ($resolved -ceq [IO.Path]::GetFullPath($testDirectory)) {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}
