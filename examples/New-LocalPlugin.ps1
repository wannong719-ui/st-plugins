#requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Manifest,
    [Parameter(Mandatory)][string]$Executable,
    [string]$OutputDirectory = '.'
)
$ErrorActionPreference = 'Stop'
$limit = 64MB
$source = Get-Item -LiteralPath $Manifest
$program = Get-Item -LiteralPath $Executable
if ($source.Length -gt 8KB -or $program.Length -gt $limit) { throw '清单不能超过 8 KiB，程序不能超过 64 MiB。' }
& "$PSScriptRoot/Test-Manifests.ps1" -Manifest $source.FullName | Out-Host
$m = Get-Content -Raw -LiteralPath $source.FullName -Encoding utf8 | ConvertFrom-Json -AsHashtable
if ($m.input -eq 'text') {
    if ($m.output -ne 'text') { throw '本地文字扩展目前只支持返回文字。' }
} elseif ($m.output -notin 'image','text' -or
          !($m.entrypoints -contains 'screenshot' -or $m.entrypoints -contains 'image-file')) {
    throw '图片扩展需要 screenshot 或 image-file 入口，返回文字或图片。'
}
$exe = [IO.File]::ReadAllBytes($program.FullName)
if ($exe.Length -lt 64 -or [BitConverter]::ToUInt16($exe,0) -ne 0x5a4d) { throw '需要 Windows x64 EXE。' }
$pe = [BitConverter]::ToUInt32($exe,60)
if ($pe -gt $exe.Length-6 -or [BitConverter]::ToUInt32($exe,$pe) -ne 0x4550 -or
    [BitConverter]::ToUInt16($exe,($pe+4)) -ne 0x8664) { throw '需要 Windows x64 EXE。' }
function Get-ByteDigest([byte[]]$Data) {
    [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($Data)).ToLowerInvariant()
}
$m.executable_sha256 = Get-ByteDigest $exe
$files = [ordered]@{ 'plugin.exe' = $exe }
if ($m.icon) {
    $icon = Get-Item -LiteralPath (Join-Path $source.DirectoryName 'icon.png')
    if ($icon.Length -gt 256KB) { throw 'icon.png 不能超过 256 KiB。' }
    $files['icon.png'] = [IO.File]::ReadAllBytes($icon.FullName)
    $m.icon_sha256 = Get-ByteDigest $files['icon.png']
}
$json = $m | ConvertTo-Json -Depth 32 -Compress
$files['manifest.json'] = [Text.Encoding]::UTF8.GetBytes($json)
if ($files['manifest.json'].Length -gt 8KB -or !(Test-Json -Json $json -SchemaFile "$PSScriptRoot/../docs/v3/manifest.schema.json")) {
    throw '打包后的清单无效或超出大小限制。'
}
$root = [IO.Directory]::CreateDirectory($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory))
$out = Join-Path $root.FullName "$($m.id)-$($m.version).stplugin"
$buffer = [IO.MemoryStream]::new()
try {
    $zip = [IO.Compression.ZipArchive]::new($buffer, 'Create', $true)
    try {
        foreach ($item in $files.GetEnumerator()) {
            $entry = $zip.CreateEntry($item.Key)
            $entry.LastWriteTime = [DateTimeOffset]::new(2000,1,1,0,0,0,[TimeSpan]::Zero)
            $stream = $entry.Open()
            try { $stream.Write($item.Value,0,$item.Value.Length) } finally { $stream.Dispose() }
        }
    } finally { $zip.Dispose() }
    if ($buffer.Length -gt $limit) { throw '扩展包不能超过 64 MiB。' }
    $bytes = $buffer.ToArray()
    $hash = Get-ByteDigest $bytes
    if (Test-Path -LiteralPath $out) {
        if ((Get-FileHash -LiteralPath $out).Hash -ne $hash) { throw '同版本包已存在且内容不同，请提高版本号或更换输出目录。' }
    } else {
        $file = [IO.File]::Open($out,'CreateNew','Write','None')
        try { $file.Write($bytes,0,$bytes.Length) } finally { $file.Dispose() }
    }
    Write-Host "SHA-256  $hash"
    Get-Item -LiteralPath $out
} finally { $buffer.Dispose() }
