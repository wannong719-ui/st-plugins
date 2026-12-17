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
    $names = & $gh secret list --app actions --repo $repo --json name --jq '.[].name'
    if ($LASTEXITCODE) { throw '无法读取仓库 Secret 列表。' }
    if ($names -contains 'ST_PLUGIN_SIGNING_KEY') { throw '已有同名 Secret，未覆盖。' }
    $bytes = $key.ExportPkcs8PrivateKey()
    try {
        [Convert]::ToBase64String($bytes) | & $gh secret set ST_PLUGIN_SIGNING_KEY --app actions --repo $repo
        if ($LASTEXITCODE) { throw '配置插件签名密钥失败。' }
    } finally { [Array]::Clear($bytes) }
    Write-Host "已为 $repo 设置 ST_PLUGIN_SIGNING_KEY。"
} finally { $key.Dispose() }
