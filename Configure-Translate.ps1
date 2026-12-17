#requires -Version 7.2
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$BaseUrl,
    [Parameter(Mandatory)][string]$Model,
    [string]$Target = '简体中文',
    [SecureString]$ApiKey,
    [switch]$NoKey
)
$ErrorActionPreference = 'Stop'
$BaseUrl = $BaseUrl.Trim().TrimEnd('/')
if ($BaseUrl -cnotmatch '^https?://[a-zA-Z0-9.-]+(:[0-9]+)?(/[a-zA-Z0-9._~/-]*)?$' -or
    ![Uri]::IsWellFormedUriString($BaseUrl, 'Absolute') -or ([Uri]$BaseUrl).Port -eq 0 -or
    ($BaseUrl.StartsWith('http://') -and $BaseUrl -notmatch '^http://(localhost|127\.0\.0\.1)(:\d+)?(/|$)')) {
    throw '请输入 HTTPS 服务地址。HTTP 仅限 localhost 或 127.0.0.1。'
}
if (!$Model.Trim() -or $Model.Length -gt 256 -or !$Target.Trim() -or $Target.Length -gt 64) {
    throw '请检查模型名和目标语言。'
}
if ($NoKey -and $ApiKey) { throw '不能同时指定 -NoKey 和 -ApiKey' }
if (!$NoKey -and !$ApiKey) { $ApiKey = Read-Host 'API Key' -AsSecureString }
$key = if ($NoKey) { '' } else { ConvertFrom-SecureString $ApiKey -AsPlainText }
if (!$NoKey -and $key -cnotmatch '^[!-~]{1,4096}$') { throw '密钥不能为空或包含空格、换行。' }

$dir = Join-Path $env:LOCALAPPDATA 'ST-Plugins'
[void][IO.Directory]::CreateDirectory($dir)
$path = Join-Path $dir 'translate.dpapi'
$bytes = [Text.Encoding]::UTF8.GetBytes((ConvertTo-Json -Compress -InputObject @{
    base_url=$BaseUrl; model=$Model.Trim(); target=$Target.Trim(); api_key=$key
}))
try {
    $protected = [Security.Cryptography.ProtectedData]::Protect(
        $bytes, $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)
    [IO.File]::WriteAllBytes($path, $protected)
} finally {
    [Array]::Clear($bytes)
    $key = $null
}
Write-Host "已配置截图翻译，下一次调用生效。仅将 OCR 文字发送到 $BaseUrl，目标语言为 $Target。"
