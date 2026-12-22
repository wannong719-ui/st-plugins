#requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateRange(1, [long]::MaxValue)][long]$RunId,
    [switch]$Publish
)
. "$PSScriptRoot/Plan.ps1"
$repo = 'wannong719-ui/st-plugins'
$owner = $repo.Split('/')[0]
$local = !$env:GITHUB_ACTIONS
if ($local) {
    $account = gh api user --jq .login
    if ($account -ne $owner) { throw '请使用仓库所有者的 GitHub CLI 账号。' }
    $proxy = git -C $PSScriptRoot config --local --get --default '' remote.origin.proxy
} elseif ($env:GITHUB_WORKFLOW_REF -cne "$repo/.github/workflows/publish.yml@refs/heads/main" -or
    $env:GITHUB_REPOSITORY -cne $repo -or $env:GITHUB_REF -cne 'refs/heads/main' -or
    $env:GITHUB_ACTOR -ne $owner -or $env:GITHUB_TRIGGERING_ACTOR -ne $owner -or
    $env:GITHUB_EVENT_NAME -notin 'workflow_run','workflow_dispatch' -or !$env:ST_RELEASE_TOKEN) {
    throw '需要所有者在 main 运行 Plugin publish 并配置发布应用。'
}
$run = gh api "repos/$repo/actions/runs/$RunId" | ConvertFrom-Json
Assert-PluginRun $run $repo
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
    if ($local -and $proxy) { git -C $checkout config remote.origin.proxy $proxy }
    git -C $checkout fetch --no-tags origin refs/heads/main
    git -C $checkout merge-base --is-ancestor $sha FETCH_HEAD
    if ($local) {
        git -C $checkout config user.name $owner
        git -C $checkout config user.email "$($run.actor.id)+$owner@users.noreply.github.com"
    } else {
        git -C $checkout config user.name 'github-actions[bot]'
        git -C $checkout config user.email '41898282+github-actions[bot]@users.noreply.github.com'
        git -C $checkout config credential.helper ''
        git -C $checkout config --add credential.https://github.com.helper '!gh auth git-credential'
    }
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
    if (!$local) {
        # Use the App token only for publication, after all source checks.
        $env:GH_TOKEN = $env:ST_RELEASE_TOKEN
        $env:ST_RELEASE_TOKEN = $null
    }
    $publishBatch = {
        # Keep one refspec as an array so splatting never passes individual characters.
        [string[]]$refs = foreach ($name in $tags) { "$($sha):refs/tags/$name" }
        git -C $checkout push --atomic origin @refs
        foreach ($name in $tags) {
            & "$PSScriptRoot/Publish.ps1" -Tag $name -Commit $sha
        }
    }
    & "$PSScriptRoot/Update-Catalog.ps1" -Tag $tags -Package $packages -Checkout $checkout -Local:$local -BeforePush $publishBatch
    if (!$local) {
        "已发布并校验 [打包记录 $RunId](https://github.com/$repo/actions/runs/$RunId) 的插件，签名目录已更新。" >> $env:GITHUB_STEP_SUMMARY
        foreach ($tag in $tags) { "- [$tag](https://github.com/$repo/releases/tag/$tag)" >> $env:GITHUB_STEP_SUMMARY }
    }
} finally {
    Pop-Location
    $env:GITHUB_REPOSITORY = $oldRepo
    if ((Split-Path -Leaf $root) -like 'st-publish-*' -and
        (Split-Path -Parent $root) -eq [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath())) {
        Remove-Item -LiteralPath $root -Recurse -Force
    }
}
