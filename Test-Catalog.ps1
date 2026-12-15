#requires -Version 7.2
using namespace System.Security.Cryptography

[CmdletBinding()]
param(
    [string]$PublicKey = (Join-Path $PSScriptRoot '..\st\plugin-kit\publisher.blob'),
    [string]$PackagePath
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Read-PluginEntry($Archive, [string]$Name, [int]$Limit) {
    $entry = $Archive.GetEntry($Name)
    if (!$entry -or $entry.Length -gt $Limit) { throw "缺少文件或超过大小限制：$Name" }
    $source = $entry.Open()
    $buffer = [IO.MemoryStream]::new()
    try {
        $source.CopyTo($buffer)
        return ,$buffer.ToArray()
    } finally {
        $source.Dispose()
        $buffer.Dispose()
    }
}

function Read-SignedJson([byte[]]$Data, [byte[]]$Signature, [string]$Name) {
    if (!$rsa.VerifyData($Data, $Signature, 'SHA256', [RSASignaturePadding]::Pkcs1)) {
        throw "$Name 签名无效"
    }
    [Text.Encoding]::UTF8.GetString($Data) | ConvertFrom-Json
}

$key = [CngKey]::Import([IO.File]::ReadAllBytes((Get-Item -LiteralPath $PublicKey).FullName),
    [CngKeyBlobFormat]::GenericPublicBlob)
$rsa = [RSACng]::new($key)
try {
    $raw = [IO.File]::ReadAllBytes("$PSScriptRoot\index.json")
    $sig = [IO.File]::ReadAllBytes("$PSScriptRoot\index.sig")
    if ($raw.Length -gt 256KB) { throw '插件目录超过 256 KiB' }
    $catalog = Read-SignedJson $raw $sig 'index.json'
    if ($catalog.schema_version -ne 1) { throw '不支持的目录版本' }
    $releases = @{}
    foreach ($item in $catalog.plugins) {
        $id = $item.manifest.id
        if ($id -cnotmatch '^st\.[a-z][a-z0-9-]{0,31}$' -or $releases.ContainsKey($id)) {
            throw "插件 ID 无效或重复：$id"
        }
        if ($item.sha256 -cnotmatch '^[0-9a-f]{64}$' -or $item.size -le 0 -or $item.size -gt 64MB) {
            throw "插件包摘要或大小无效：$id"
        }
        $releases[$id] = $item
    }
    Write-Output "目录签名有效，共 $($releases.Count) 个插件。"
    if (!$PackagePath) { return }

    $file = Get-Item -LiteralPath $PackagePath
    if ($file.Length -gt 64MB) { throw '插件包超过 64 MiB' }
    $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash
    $matchList = @($releases.Values | Where-Object { $_.sha256 -eq $hash -and $_.size -eq $file.Length })
    if ($matchList.Count -ne 1) { throw '插件包大小或 SHA-256 与签名目录不匹配' }
    $expected = $matchList[0].manifest
    $tag = "$($expected.id.Substring(3))-v$($expected.version)"
    if ($file.Name -cne "$($expected.id.Substring(3))-$($expected.version).stplugin") {
        throw '附件名称与 ST 下载路径不匹配'
    }
    $zip = [IO.Compression.ZipFile]::OpenRead($file.FullName)
    try {
        if ($zip.Entries.Count -ne 3) { throw '插件包文件数量错误' }
        $data = Read-PluginEntry $zip 'manifest.json' 8KB
        $signature = Read-PluginEntry $zip 'signature.sig' 384
        $manifest = Read-SignedJson $data $signature 'manifest.json'
        foreach ($field in $expected.PSObject.Properties) {
            if ($manifest.($field.Name) -cne $field.Value) { throw "清单与目录不一致：$($field.Name)" }
        }
        $exe = Read-PluginEntry $zip 'plugin.exe' 64MB
        if ([Convert]::ToHexString([SHA256]::HashData($exe)) -ne $manifest.executable_sha256) {
            throw 'plugin.exe 的 SHA-256 与清单不一致'
        }
        Write-Output "安装包校验通过。Release 标签 $tag，附件 $($file.Name)"
    } finally { $zip.Dispose() }
} finally {
    $rsa.Dispose()
    $key.Dispose()
}
