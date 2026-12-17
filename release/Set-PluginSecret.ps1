#requires -Version 7.2
[CmdletBinding()]
param([switch]$Upload)
. "$PSScriptRoot/Plugin.ps1"
$repo = 'wannong719-ui/st-plugins'
$key = Open-PluginKey "$PSScriptRoot/publisher.blob" -Local
try {
    Write-Host '本机插件密钥与 ST 插件公钥匹配。'
    if (!$Upload) { return }
    $gh = (Get-Command gh -CommandType Application -ErrorAction Stop).Source
    $policy = & $gh api "repos/$repo/environments/plugin-release" | ConvertFrom-Json
    if ($LASTEXITCODE -or !$policy.deployment_branch_policy.custom_branch_policies) { throw '请先配置受限发布环境。' }
    $allowed = & $gh api "repos/$repo/environments/plugin-release/deployment-branch-policies" | ConvertFrom-Json
    if ($LASTEXITCODE -or $allowed.total_count -ne 1 -or $allowed.branch_policies[0].name -cne 'main' -or
        $allowed.branch_policies[0].type -ne 'branch') { throw '发布环境只能允许 main 分支。' }
    $names = & $gh secret list --env plugin-release --repo $repo --json name --jq '.[].name'
    if ($LASTEXITCODE) { throw '无法读取仓库 Secret 列表。' }
    if ($names -contains 'ST_PLUGIN_SIGNING_KEY') { throw '已有同名 Secret，未覆盖。' }
    $bytes = $key.ExportPkcs8PrivateKey()
    try {
        [Convert]::ToBase64String($bytes) | & $gh secret set ST_PLUGIN_SIGNING_KEY --env plugin-release --repo $repo
        if ($LASTEXITCODE) { throw '配置插件签名密钥失败。' }
    } finally { [Array]::Clear($bytes) }
    Write-Host "已为 $repo 的 plugin-release 环境设置 ST_PLUGIN_SIGNING_KEY。"
} finally { $key.Dispose() }
