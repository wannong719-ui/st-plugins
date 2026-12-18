#requires -Version 7.2
using namespace System.Security.Cryptography

[CmdletBinding()]
param(
    [string]$PublicKey = (Join-Path $PSScriptRoot 'release\publisher.blob'),
    [string]$Directory = $PSScriptRoot,
    [switch]$PackageOnly,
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
    if ($PackageOnly -and !$PackagePath) { throw '缺少安装包。' }
    if (!$PackageOnly) {
        $raw = [IO.File]::ReadAllBytes("$Directory\index.json")
        $sig = [IO.File]::ReadAllBytes("$Directory\index.sig")
        if ($raw.Length -gt 256KB) { throw '插件目录超过 256 KiB' }
        $catalog = Read-SignedJson $raw $sig 'index.json'
        if ($catalog.schema_version -ne 1) { throw '不支持的目录版本' }
        $releases = @{}
        foreach ($group in 'plugins','plugins_v2') {
            if ($group -eq 'plugins_v2' -and $catalog.PSObject.Properties.Name -cnotcontains $group) { continue }
            foreach ($item in $catalog.$group) {
                $id = $item.manifest.id
                $keyName = "$group/$id"
                if ($id -cnotmatch '^st\.[a-z][a-z0-9-]{0,31}$' -or $releases.ContainsKey($keyName)) {
                    throw "插件 ID 无效或重复：$id"
                }
                $fields = @($item.manifest.PSObject.Properties.Name | Where-Object { $_ -cin 'category','icon','default_enabled' })
                if (($group -eq 'plugins' -and $fields.Count) -or ($group -eq 'plugins_v2' -and $fields.Count -ne 3)) {
                    throw "插件清单与目录版本不匹配：$id"
                }
                if ($item.sha256 -cnotmatch '^[0-9a-f]{64}$' -or $item.size -le 0 -or $item.size -gt 64MB) {
                    throw "插件包摘要或大小无效：$id"
                }
                $releases[$keyName] = $item
            }
        }
        Write-Output "目录签名有效，共 $($releases.Count) 个版本。"
        if (!$PackagePath) { return }
    }
    $file = Get-Item -LiteralPath $PackagePath
    if ($file.Length -gt 64MB) { throw '插件包超过 64 MiB' }
    $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash
    if (!$PackageOnly) {
        $matchList = @($releases.Values | Where-Object { $_.sha256 -eq $hash -and $_.size -eq $file.Length })
        if ($matchList.Count -ne 1) { throw '插件包大小或 SHA-256 与签名目录不匹配' }
        $expected = $matchList[0].manifest
    }
    $zip = [IO.Compression.ZipFile]::OpenRead($file.FullName)
    try {
        if ($zip.Entries.Count -ne 3) { throw '插件包文件数量错误' }
        $data = Read-PluginEntry $zip 'manifest.json' 8KB
        $signature = Read-PluginEntry $zip 'signature.sig' 384
        $manifest = Read-SignedJson $data $signature 'manifest.json'
        if ($manifest.id -cnotmatch '^st\.[a-z][a-z0-9-]{0,31}$') { throw '插件 ID 无效' }
        $name = $manifest.id.Substring(3)
        $tag = "$name-v$($manifest.version)"
        if ($file.Name -cne "$name-$($manifest.version).stplugin") { throw '附件名称与 ST 下载路径不匹配' }
        if (!$PackageOnly) {
            foreach ($field in $expected.PSObject.Properties) {
                if ($manifest.($field.Name) -cne $field.Value) { throw "清单与目录不一致：$($field.Name)" }
            }
        }
        $exe = Read-PluginEntry $zip 'plugin.exe' 64MB
        if ([Convert]::ToHexString([SHA256]::HashData($exe)) -ne $manifest.executable_sha256) {
            throw 'plugin.exe 的 SHA-256 与清单不一致'
        }
        if ($exe.Length -lt 64 -or [BitConverter]::ToUInt16($exe, 0) -ne 0x5a4d) { throw '非 Windows EXE' }
        $offset = [BitConverter]::ToUInt32($exe, 60)
        if ($offset -gt $exe.Length - 6 -or [BitConverter]::ToUInt32($exe, $offset) -ne 0x4550 -or
            [BitConverter]::ToUInt16($exe, $offset + 4) -ne 0x8664) { throw '需要 Windows x64 EXE' }
        if ($PackageOnly) {
            return [ordered]@{manifest=$manifest; sha256=$hash.ToLowerInvariant(); size=$file.Length}
        }
        Write-Output "安装包校验通过。Release 标签 $tag，附件 $($file.Name)"
    } finally { $zip.Dispose() }
} finally {
    $rsa.Dispose()
    $key.Dispose()
}
