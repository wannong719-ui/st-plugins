#requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Tag,
    [Parameter(Mandatory)][string]$Package,
    [Parameter(Mandatory)][string]$Checkout,
    [string]$PublicKey = (Join-Path $PSScriptRoot 'publisher.blob')
)
. "$PSScriptRoot/Plugin.ps1"
$PSNativeCommandUseErrorActionPreference = $true
$release = Get-PluginRelease $Tag
$key = Open-PluginKey $PublicKey
try {
    $item = Read-PluginPackage $release $Package $PublicKey
    $Package = (Get-Item -LiteralPath $Package).FullName
    $Checkout = (Get-Item -LiteralPath $Checkout).FullName
    # Dedicated checkout. Each try starts from the latest main, even after a rejected push.
    if (git -C $Checkout status --porcelain) { throw '目录工作区必须干净。' }
    for ($attempt = 1; $attempt -le 5; $attempt++) {
        git -C $Checkout fetch --no-tags origin refs/heads/main
        git -C $Checkout switch --detach FETCH_HEAD
        $base = git -C $Checkout rev-parse HEAD
        $changed = Merge-PluginCatalog $item $Checkout $key $PublicKey
        & "$PSScriptRoot/../Test-Catalog.ps1" -Directory $Checkout -PublicKey $PublicKey -PackagePath $Package
        if (!$changed) { Write-Host "$Tag 已收录。"; return }
        git -C $Checkout add --sparse -- index.json index.sig
        git -C $Checkout -c 'user.name=github-actions[bot]' -c 'user.email=41898282+github-actions[bot]@users.noreply.github.com' commit -m "chore(catalog): 更新 $Tag"
        $PSNativeCommandUseErrorActionPreference = $false
        try { git -C $Checkout push origin HEAD:refs/heads/main }
        finally { $PSNativeCommandUseErrorActionPreference = $true }
        if ($LASTEXITCODE -eq 0) { return }
        $remote = git -C $Checkout ls-remote origin refs/heads/main
        if (!$remote -or ($remote -split '\s+')[0] -eq $base) { throw '目录推送失败，请检查 main 分支权限。' }
        Start-Sleep -Seconds $attempt
    }
    throw 'main 分支连续更新，请重试目录任务。'
} finally { $key.Dispose() }
