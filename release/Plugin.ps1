#requires -Version 7.2
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Get-PluginDefinitions {
    $plugins = Get-Content -Raw -Encoding utf8 -LiteralPath "$PSScriptRoot/plugins.json" | ConvertFrom-Json -AsHashtable
    foreach ($slug in $plugins.psbase.Keys) {
        $p = $plugins[$slug]
        if ($slug -cin 'recording','scroll') {
            if ($p.mode -cne 'interactive' -or $p.output -cne 'file' -or $p.category -cne 'extension' -or
                [version]$p.min_st_version -lt [version]'0.7.0') { throw "交互插件配置无效：$slug" }
        } elseif ($p.Contains('mode') -and $p.mode -cne 'once') { throw "插件模式无效：$slug" }
        elseif ($p.Contains('output') -and ($p.output -cne 'image' -or $p.category -cne 'extension' -or
            [version]$p.min_st_version -lt [version]'0.6.1')) { throw "图片插件配置无效：$slug" }
        if ($slug -cnotmatch '\A[a-z][a-z0-9-]{0,31}\z' -or
            $p.category -cnotin 'extension','ocr' -or
            $p.icon -cnotin 'extension','ocr','translate','textpick','qrcode' -or
            $p.default_enabled -isnot [bool] -or
            $p.api_version -isnot [long] -or $p.api_version -ne 3 -or
            $p.min_st_version -cnotmatch '\A(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\z' -or
            $p.name -isnot [string] -or $p.description -isnot [string] -or
            [string]::IsNullOrWhiteSpace($p.name) -or $p.name.Length -gt 24 -or $p.description.Length -gt 100 -or
            ($p.name + $p.description) -match '\p{Cc}') { throw "插件配置无效：$slug" }
    }
    return $plugins
}

# Each OCR profile ships one binary from the same Cargo project.
function Get-PluginProject([string]$Slug) {
    if ($Slug -cin 'paddleocr-tiny','paddleocr-medium') { return 'paddleocr' }
    return $Slug
}

function Get-PluginRelease([string]$Tag) {
    if ($Tag -cnotmatch '\A([a-z][a-z0-9-]{0,31})-v((?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*))\z') {
        throw "插件标签无效：$Tag"
    }
    $slug = $Matches[1]
    $version = $Matches[2]
    $null = [version]$version
    $plugins = Get-PluginDefinitions
    if ($slug -cnotin $plugins.psbase.Keys) { throw "插件标签无效：$Tag" }
    $p = $plugins[$slug]
    $release = [pscustomobject]@{
        Slug = $slug
        Tag = $Tag
        File = "$slug-$version.stplugin"
        Manifest = [ordered]@{
            id = "st.$slug"; name = $p.name; description = $p.description; version = $version
            api_version = $p.api_version; min_st_version = $p.min_st_version
            category = $p.category; builtin_icon = $p.icon; default_enabled = $p.default_enabled
            platform = 'windows-x86_64'; author = 'ST'; mode = 'once'
            input = $(if ($slug -ceq 'translate') { 'text' } else { 'image' })
            output = $(if ($p.Contains('output')) { $p.output } else { 'text' }); network = ($slug -ceq 'translate')
            entrypoints = @(if ($slug -ceq 'translate') { 'text-result' } else { 'screenshot' })
        }
    }
    if ($slug -cin 'recording','scroll') {
        $release.Manifest.mode = 'interactive'
        $release.Manifest.input = 'region'
        $release.Manifest.permissions = @('screen_capture','own_window','save_file')
    }
    $schema = "$PSScriptRoot/../plugins/$slug/settings.json"
    if (Test-Path -LiteralPath $schema) {
        $release.Manifest.settings = Get-Content -Raw -Encoding utf8 -LiteralPath $schema | ConvertFrom-Json
    } elseif ($slug -cin 'translate','textpick','watermark','recording') { throw "缺少插件设置：$slug" }
    return $release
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
    if ($Release.Manifest.api_version -isnot [long] -or $Release.Manifest.api_version -ne 3) {
        throw '仅允许打包 API v3 插件'
    }
    $file = Get-Item -LiteralPath $Executable
    $limit = if ($Release.Manifest.id -ceq 'st.paddleocr-medium') { 192MB } else { 64MB }
    if ($file.Length -gt $limit -or $file.Length -lt 64) { throw 'EXE 大小无效。' }
    $exe = [IO.File]::ReadAllBytes($file.FullName)
    $manifest = [ordered]@{}
    foreach ($field in $Release.Manifest.Keys) { $manifest[$field] = $Release.Manifest[$field] }
    $manifest.executable_sha256 = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($exe)).ToLowerInvariant()
    $json = [Text.Encoding]::UTF8.GetBytes(($manifest | ConvertTo-Json -Depth 10 -Compress))
    if ($json.Length -gt 8KB) { throw "插件清单超过 8 KiB" }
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
        $actual = ConvertTo-Json -InputObject $item.manifest.$field -Depth 10 -Compress
        $expected = ConvertTo-Json -InputObject $Release.Manifest[$field] -Depth 10 -Compress
        if ($actual -cne $expected) { throw "安装包与标签配置不符：$field" }
    }
    return $item
}

function Merge-PluginCatalog($Item, [string]$Directory, $Key, [string]$PublicKey, [ValidateSet('v3','v3.1','v3.2','v3.3')]$Channel = 'v3') {
    if ($Item.manifest.api_version -ne 3) { throw '仅接受 API v3' }
    if ($Channel -eq 'v3' -and $Item.manifest.output -cne 'text') { throw '旧目录不能包含图片插件' }
    if ($Channel -ne 'v3.3' -and $Item.manifest.mode -ceq 'interactive') { throw '交互插件需要 v3.3 目录' }
    if ($Channel -notin 'v3.2','v3.3' -and $Item.manifest.id -ceq 'st.paddleocr-medium') { throw '高精度版需要 v3.2 目录' }
    $Directory = Join-Path $Directory $Channel
    $null = [IO.Directory]::CreateDirectory($Directory)
    $index = Join-Path $Directory 'index.json'
    $sig = Join-Path $Directory 'index.sig'
    $items = @()
    if ((Test-Path -LiteralPath $index) -or (Test-Path -LiteralPath $sig)) {
        $null = & "$PSScriptRoot/../Test-Catalog.ps1" -Directory $Directory -PublicKey $PublicKey
        $catalog = Get-Content -Raw -Encoding utf8 -LiteralPath $index | ConvertFrom-Json
        $items = @($catalog.plugins)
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
    $data = [ordered]@{
        schema_version = 3
        plugins = @($items | Sort-Object { $_.manifest.id })
    }
    $json = [Text.Encoding]::UTF8.GetBytes(($data | ConvertTo-Json -Depth 10 -Compress))
    if ($json.Length -gt 256KB) { throw '插件目录超过 256 KiB。' }
    [IO.File]::WriteAllBytes($index, $json)
    [IO.File]::WriteAllBytes($sig, (Get-PluginSignature $Key $json))
    return $true
}
