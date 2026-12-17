#requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateRange(1, [long]::MaxValue)][long]$RunId,
    [switch]$Publish
)
. "$PSScriptRoot/Plan.ps1"
if ($env:GITHUB_ACTIONS) { throw '此步骤仅供仓库所有者在本机执行。' }
$repo = 'wannong719-ui/st-plugins'
$account = gh api user --jq .login
if ($account -ne 'wannong719-ui') { throw '请使用仓库所有者的 GitHub CLI 账号。' }
$run = gh api "repos/$repo/actions/runs/$RunId" | ConvertFrom-Json
if ($run.path -cne '.github/workflows/release.yml' -or $run.event -cne 'push' -or
    $run.conclusion -ne 'success' -or $run.head_branch -cne 'main' -or
    $run.repository.full_name -ne $repo -or $run.actor.login -ne $account) {
    throw '需要由仓库所有者触发、已成功的 main 插件打包记录。'
}
$sha = $run.head_sha
$tags = @(Get-MergedPluginTags $repo $sha -Resume)
if (!$tags.Count) { throw '该合并没有发布请求。' }
$pub = Join-Path $PSScriptRoot 'publisher.blob'
$root = [IO.Directory]::CreateTempSubdirectory('st-publish-').FullName
$oldRepo = $env:GITHUB_REPOSITORY
Push-Location $root
try {
    $env:GITHUB_REPOSITORY = $repo
    $checkout = Join-Path $root 'catalog'
    git init --quiet --initial-branch=catalog $checkout
    git -C $checkout remote add origin "https://github.com/$repo.git"
    git -C $checkout fetch --no-tags origin refs/heads/main
    git -C $checkout merge-base --is-ancestor $sha FETCH_HEAD
    git -C $checkout config user.name $account
    git -C $checkout config user.email "$($run.actor.id)+$account@users.noreply.github.com"
    gh run download $RunId --repo $repo --name signed-plugins --dir signed
    $packages = foreach ($tag in $tags) {
        $release = Get-PluginRelease $tag
        $path = Join-Path $root "signed/$($release.File)"
        $item = Read-PluginPackage $release $path $pub
        Write-Host "$tag  $($item.sha256)"
        $path
    }
    if (!$Publish) {
        Write-Host "已核对提交 $sha 和安装包。确认后加 -Publish 发布。"
        return
    }
    $publishBatch = {
        $refs = foreach ($name in $tags) { "$($sha):refs/tags/$name" }
        git -C $checkout push --atomic origin @refs
        foreach ($name in $tags) {
            & "$PSScriptRoot/Publish.ps1" -Tag $name -Commit $sha
        }
    }
    & "$PSScriptRoot/Update-Catalog.ps1" -Tag $tags -Package $packages -Checkout $checkout -Local -BeforePush $publishBatch
} finally {
    Pop-Location
    $env:GITHUB_REPOSITORY = $oldRepo
    if ((Split-Path -Leaf $root) -like 'st-publish-*' -and
        (Split-Path -Parent $root) -eq [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath())) {
        Remove-Item -LiteralPath $root -Recurse -Force
    }
}
