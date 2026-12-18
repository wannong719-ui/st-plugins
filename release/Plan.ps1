#requires -Version 7.4
. "$PSScriptRoot/Plugin.ps1"
$PSNativeCommandUseErrorActionPreference = $true

function Assert-PluginRun($Run, [string]$Repository) {
    $owner = $Repository.Split('/')[0]
    if ($Run.path -cne '.github/workflows/release.yml' -or $Run.event -cne 'push' -or
        $Run.conclusion -ne 'success' -or $Run.head_branch -cne 'main' -or
        $Run.repository.full_name -ne $Repository -or $Run.head_repository.full_name -ne $Repository -or
        $Run.actor.login -ne $owner -or $Run.triggering_actor.login -ne $owner) {
        throw '需要由仓库所有者触发、已成功的 main 插件打包记录。'
    }
}

function Get-PluginTags([string]$Title) {
    $tags = @{}
    $rest = $Title.TrimStart()
    while ($rest.StartsWith('[')) {
        if ($rest -cnotmatch '^\[([^\]]+)\]') {
            if ($tags.Count -or $rest -match '-v') { throw '插件版本前缀缺少右方括号。' }
            break
        }
        $tag = $Matches[1]
        $rest = $rest.Substring($Matches[0].Length).TrimStart()
        if (!$tags.Count -and $tag -notmatch '-v' -and
            !((Get-PluginDefinitions).psbase.Keys | Where-Object { $tag.StartsWith("$_-") })) { break }
        $release = Get-PluginRelease $tag
        if ($tags.ContainsKey($release.Slug)) { throw "插件重复：$($release.Slug)" }
        $tags[$release.Slug] = $tag
    }
    $tags.Values | Sort-Object
}

function Assert-PluginVersions([string[]]$Tags, [string[]]$Existing, [string]$ResumeCommit) {
    foreach ($tag in $Tags) {
        $release = Get-PluginRelease $tag
        foreach ($line in $Existing) {
            $name, $sha = $line -split '\s+', 2
            if ($name -cnotmatch "^$($release.Slug)-v([0-9]+\.[0-9]+\.[0-9]+)$") { continue }
            if ($ResumeCommit -and $tag -ceq $name -and $sha -ceq $ResumeCommit) { continue }
            if ([version]$Matches[1] -ge [version]$release.Manifest.version) {
                throw "$tag 必须高于已有标签 $name。"
            }
        }
    }
}

function Get-MergedPluginTags([string]$Repository, [string]$Commit, [switch]$Resume) {
    if ($Commit -cnotmatch '^[0-9a-f]{40}$') { throw '提交哈希无效。' }
    $query = '.[] | select(.merged_at != null and .base.ref == "main" and .merge_commit_sha == "' + $Commit + '") | .number'
    for ($attempt = 1; $attempt -le 3; $attempt++) {
        $numbers = @(gh api --paginate "repos/$Repository/commits/$Commit/pulls?per_page=100" --jq $query)
        if ($numbers.Count) { break }
        if ($attempt -lt 3) { Start-Sleep -Seconds (3 * $attempt) }
    }
    if (!$numbers.Count) { return }
    if ($numbers.Count -ne 1) { throw '无法确定唯一合并记录。' }
    $number = [int]$numbers[0]
    $pr = gh api "repos/$Repository/pulls/$number" | ConvertFrom-Json
    if (!$pr.merged -or !$pr.merged_at -or $pr.merge_commit_sha -cne $Commit -or
        $pr.base.repo.full_name -ne $Repository -or $pr.base.ref -cne 'main' -or
        $pr.merged_by.login -ne $Repository.Split('/')[0]) { throw '合并记录与仓库所有者或提交不符。' }
    $tags = @(Get-PluginTags $pr.title)
    if (!$tags.Count) { return }
    $edits = gh api --paginate "repos/$Repository/issues/$number/events?per_page=100" --jq '.[] | select(.event == "renamed") | .created_at'
    foreach ($date in $edits) {
        if ([datetimeoffset]$date -ge [datetimeoffset]$pr.merged_at) { throw '合并时或合并后改过标题，停止发布。' }
    }
    $existing = @(gh api --paginate "repos/$Repository/tags?per_page=100" --jq '.[] | [.name, .commit.sha] | @tsv')
    $resumeSha = if ($Resume) { $Commit }
    Assert-PluginVersions $tags $existing $resumeSha
    $tags
}
