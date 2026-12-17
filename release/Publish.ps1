#requires -Version 7.2
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Tag, [Parameter(Mandatory)][string]$Commit)
. "$PSScriptRoot/Plugin.ps1"
$PSNativeCommandUseErrorActionPreference = $true
$release = Get-PluginRelease $Tag
$file = $release.File
$repo = $env:GITHUB_REPOSITORY
$package = Join-Path $PWD "signed/$file"
$hash = (Get-FileHash -LiteralPath $package).Hash
function Assert-PluginTag {
    $actual = gh api "repos/$repo/commits/refs/tags/$Tag" --jq .sha
    if ($LASTEXITCODE -or $actual -cne $Commit) { throw '标签已移动，停止发布。' }
}
function Assert-PluginDownload([string]$Directory) {
    gh release download $Tag --repo $repo --pattern $file --dir $Directory
    if ($LASTEXITCODE -or (Get-FileHash -LiteralPath "$Directory/$file").Hash -cne $hash) {
        throw 'Release 附件与签名安装包不一致。'
    }
}

Assert-PluginTag
$existing = gh api --paginate "repos/$repo/releases?per_page=100" --jq '.[].tag_name'
if ($LASTEXITCODE) { throw '无法检查现有 Release。' }
if ($existing -cnotcontains $Tag) {
    gh release create $Tag $package --repo $repo --verify-tag --draft --title "$($release.Manifest.name) $($release.Manifest.version)" --notes "适用于 Windows x64，要求 ST $($release.Manifest.min_st_version) 或以上版本。"
    if ($LASTEXITCODE) { throw '创建草稿失败。' }
}
# Only resume a draft or release with the exact signed bytes from this build.
$state = gh release view $Tag --repo $repo --json isDraft,isPrerelease | ConvertFrom-Json
if ($LASTEXITCODE -or $state.isPrerelease) { throw '无法确认正式发布状态。' }
if ($state.isDraft) {
    Assert-PluginDownload 'draft'
    Assert-PluginTag
    gh release edit $Tag --repo $repo --draft=false
    if ($LASTEXITCODE) { throw '公开发布失败。' }
}
Assert-PluginDownload 'published'
Assert-PluginTag
