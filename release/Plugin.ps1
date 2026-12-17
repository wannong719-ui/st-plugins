#requires -Version 7.2
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Get-PluginRelease([string]$Tag) {
    if ($Tag -cnotmatch '\A(qrcode|translate|textpick|paddleocr)-v((?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*))\z') {
        throw "插件标签无效：$Tag"
    }
    $slug = $Matches[1]
    $version = $Matches[2]
    $null = [version]$version
    $plugins = @{
        qrcode    = @('二维码识别', '在本机读取截图中的二维码', 1, '0.1.0')
        translate = @('AI 翻译', '截图翻译、划词翻译和输入框原位替换', 2, '0.3.0')
        textpick  = @('截图取词', 'F6 在截图上拖选和复制文字，本机识别', 2, '0.3.0')
        paddleocr = @('PaddleOCR', '离线识别中英文，为取词、图片翻译和 F7 提供文字', 1, '0.3.0')
    }
    $name, $description, $api, $min = $plugins[$slug]
    [pscustomobject]@{
        Slug = $slug
        Tag = $Tag
        File = "$slug-$version.stplugin"
        Manifest = [ordered]@{
            id = "st.$slug"; name = $name; description = $description; version = $version
            api_version = $api; min_st_version = $min
            platform = 'windows-x86_64'; action = 'image-to-text'
        }
    }
}

function Open-PluginKey([string]$PublicKey, [switch]$Local) {
    $rsa = [Security.Cryptography.RSACng]::new()
    try {
        if ($Local) {
            if ($env:GITHUB_ACTIONS) { throw '请在发布者本机使用本地密钥。' }
            $file = Join-Path $env:LOCALAPPDATA 'ST-Publisher\plugin-rsa.dpapi'
            $bytes = [Security.Cryptography.ProtectedData]::Unprotect(
                [IO.File]::ReadAllBytes($file), $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)
        } else {
            try {
                if (!$env:ST_PLUGIN_SIGNING_KEY) { throw '请先配置 ST_PLUGIN_SIGNING_KEY。' }
                $bytes = [Convert]::FromBase64String($env:ST_PLUGIN_SIGNING_KEY)
            } finally { $env:ST_PLUGIN_SIGNING_KEY = $null }
        }
        $read = 0
        try { $rsa.ImportPkcs8PrivateKey($bytes, [ref]$read) } finally { [Array]::Clear($bytes) }
        $pub = $rsa.Key.Export([Security.Cryptography.CngKeyBlobFormat]::GenericPublicBlob)
        if ($rsa.KeySize -ne 3072 -or ![Security.Cryptography.CryptographicOperations]::FixedTimeEquals(
            $pub, [IO.File]::ReadAllBytes($PublicKey))) { throw '签名密钥与 ST 插件公钥不匹配。' }
        return $rsa
    } catch {
        $rsa.Dispose()
        throw
    }
}

function Get-PluginSignature($Key, [byte[]]$Data) {
    return ,$Key.SignData($Data, [Security.Cryptography.HashAlgorithmName]::SHA256,
        [Security.Cryptography.RSASignaturePadding]::Pkcs1)
}

function New-PluginPackage($Release, [string]$Executable, [string]$Directory, $Key) {
    $file = Get-Item -LiteralPath $Executable
    if ($file.Length -gt 64MB -or $file.Length -lt 64) { throw 'EXE 大小无效。' }
    $exe = [IO.File]::ReadAllBytes($file.FullName)
    $manifest = [ordered]@{}
    foreach ($field in $Release.Manifest.Keys) { $manifest[$field] = $Release.Manifest[$field] }
    $manifest.executable_sha256 = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($exe)).ToLowerInvariant()
    $json = [Text.Encoding]::UTF8.GetBytes(($manifest | ConvertTo-Json -Compress))
    $entries = [ordered]@{
        'manifest.json' = $json
        'signature.sig' = Get-PluginSignature $Key $json
        'plugin.exe' = $exe
    }
    $null = [IO.Directory]::CreateDirectory($Directory)
    $path = Join-Path $Directory $Release.File
    $zip = [IO.Compression.ZipFile]::Open($path, 'Create')
    try {
        foreach ($name in $entries.Keys) {
            $entry = $zip.CreateEntry($name)
            $entry.LastWriteTime = [DateTimeOffset]::new(2000, 1, 1, 0, 0, 0, [TimeSpan]::Zero)
            $stream = $entry.Open()
            try { $stream.Write($entries[$name]) } finally { $stream.Dispose() }
        }
    } finally { $zip.Dispose() }
    return $path
}

function Read-PluginPackage($Release, [string]$Package, [string]$PublicKey) {
    $item = & "$PSScriptRoot/../Test-Catalog.ps1" -PackageOnly -PublicKey $PublicKey -PackagePath $Package
    foreach ($field in $Release.Manifest.Keys) {
        if ($item.manifest.$field -cne $Release.Manifest[$field]) { throw "安装包与标签配置不符：$field" }
    }
    return $item
}

function Merge-PluginCatalog($Item, [string]$Directory, $Key, [string]$PublicKey) {
    $index = Join-Path $Directory 'index.json'
    $sig = Join-Path $Directory 'index.sig'
    $items = @()
    if ((Test-Path -LiteralPath $index) -or (Test-Path -LiteralPath $sig)) {
        $null = & "$PSScriptRoot/../Test-Catalog.ps1" -Directory $Directory -PublicKey $PublicKey
        $items = @((Get-Content -Raw -Encoding utf8 -LiteralPath $index | ConvertFrom-Json).plugins)
    }
    $id = $Item.manifest.id
    foreach ($old in $items) {
        if ($old.manifest.id -cne $id) { continue }
        if ([version]$old.manifest.version -gt [version]$Item.manifest.version) { throw "禁止回退 $id 的版本。" }
        if ($old.manifest.version -ceq $Item.manifest.version) {
            if ($old.sha256 -cne $Item.sha256) { throw "禁止覆盖 $id 的同版本安装包。" }
            return $false
        }
    }
    $items = @($items | Where-Object { $_.manifest.id -cne $id }) + @($Item)
    $data = [ordered]@{schema_version=1; plugins=@($items | Sort-Object { $_.manifest.id })}
    $json = [Text.Encoding]::UTF8.GetBytes(($data | ConvertTo-Json -Depth 10 -Compress))
    if ($json.Length -gt 256KB) { throw '插件目录超过 256 KiB。' }
    [IO.File]::WriteAllBytes($index, $json)
    [IO.File]::WriteAllBytes($sig, (Get-PluginSignature $Key $json))
    return $true
}
