#requires -Version 7.4
[CmdletBinding()]
param([switch]$UseBuilds)
. "$PSScriptRoot/Plan.ps1"
$PSNativeCommandUseErrorActionPreference = $true
function Assert-Rejected([scriptblock]$Action, [string]$Expected) {
    try { & $Action } catch {
        if ($_.Exception.Message -notlike "*$Expected*") { throw }
        return
    }
    throw "预期拒绝：$Expected"
}
function Set-TestKey {
    $env:ST_PLUGIN_SIGNING_KEY = [Convert]::ToBase64String($rsa.ExportPkcs8PrivateKey())
}
function New-TestRelease([string]$Tag) {
    $release = Get-PluginRelease $Tag
    $exe = if ($UseBuilds) {
        "$PSScriptRoot/../plugins/$(Get-PluginProject $release.Slug)/target/release/st-$($release.Slug).exe"
    } else {
        "$env:SystemRoot/System32/whoami.exe"
    }
    $path = New-PluginPackage $release $exe $root $signing
    $item = Read-PluginPackage $release $path $pub
    if ($item.manifest.version -cne $release.Manifest.version) { throw '版本错误' }
    return $path
}
function Update-TestCatalog([string]$Tag, [string]$Package) {
    Set-TestKey
    & "$PSScriptRoot/Update-Catalog.ps1" -Tag $Tag -Package $Package -Checkout $checkout -PublicKey $pub
    if ($env:ST_PLUGIN_SIGNING_KEY) { throw '密钥环境变量未清除' }
}

$root = [IO.Directory]::CreateTempSubdirectory('st-plugins-').FullName
$pub = Join-Path $root 'test.blob'
$checkout = Join-Path $root 'checkout'
$remote = Join-Path $root 'origin.git'
$rsa = [Security.Cryptography.RSACng]::new(3072)
$signing = $null
try {
    $source = @{
        path = '.github/workflows/release.yml'; event = 'push'; conclusion = 'success'; head_branch = 'main'
        repository = @{full_name='owner/test'}; head_repository = @{full_name='owner/test'}
        actor = @{login='owner'}; triggering_actor = @{login='owner'}
    }
    Assert-PluginRun $source 'owner/test'
    $invalid = @{
        path = '.github/workflows/plugins.yml'; event = 'pull_request'; conclusion = 'failure'; head_branch = 'dev'
        repository = @{full_name='owner/other'}; head_repository = @{full_name='fork/test'}
        actor = @{login='other'}; triggering_actor = @{login='other'}
    }
    foreach ($field in $invalid.Keys) {
        $candidate = $source.Clone()
        $candidate[$field] = $invalid[$field]
        Assert-Rejected { Assert-PluginRun $candidate 'owner/test' } '打包记录'
    }
    $tags = @(Get-PluginTags '[translate-v0.2.0][textpick-v0.1.1] 改进联动')
    if ($tags.Count -ne 2 -or $tags -notcontains 'translate-v0.2.0' -or $tags -notcontains 'textpick-v0.1.1') {
        throw '多插件标题解析失败'
    }
    if ((Get-PluginTags '[qrcode-v1.0.0] 扫码') -cne 'qrcode-v1.0.0') { throw '单插件标题解析失败' }
    if ((Get-PluginTags '优化 [translate-v0.1.0]') -or (Get-PluginTags '[docs] 文档')) { throw '误触发发布' }
    Assert-Rejected { Get-PluginTags '[qrcode-v1.0.0][qrcode-v1.1.0]' } '插件重复'
    Assert-Rejected { Get-PluginTags '[translate-v1.0.0][unknown-v1.0.0]' } '标签无效'
    Assert-Rejected { Get-PluginTags '[textpick-v0.3]' } '标签无效'
    Assert-Rejected { Get-PluginTags '[translate-v1.0.0][textpick-v0.1.0' } '右方括号'
    Assert-Rejected { Assert-PluginVersions $tags @('translate-v0.3.0') } '必须高于'
    Assert-Rejected { Assert-PluginVersions $tags @('translate-v0.2.0 abc') 'other' } '必须高于'
    Assert-PluginVersions $tags @('translate-v0.2.0 abc','qrcode-v9.0.0') 'abc'
    foreach ($tag in 'bad-v1.0.0','translate-v0.01.0','translate-v1.2','textpick-v1.0.0-rc1','PADDLEOCR-v1.2.3') {
        Assert-Rejected { Get-PluginRelease $tag } '标签无效'
    }
    [IO.File]::WriteAllBytes($pub, $rsa.Key.Export([Security.Cryptography.CngKeyBlobFormat]::GenericPublicBlob))
    Set-TestKey
    Assert-Rejected { Open-PluginKey "$PSScriptRoot/publisher.blob" } '不匹配'
    Set-TestKey
    $signing = Open-PluginKey $pub
    # Do not sign old API packages, or accept a signed catalog with a mixed API.
    foreach ($api in 1,2) {
        $legacy = Get-PluginRelease "qrcode-v0.8.$api"
        $legacy.Manifest.api_version = $api
        Assert-Rejected { New-PluginPackage $legacy "$env:SystemRoot/System32/whoami.exe" $root $signing } 'API v3'
        $raw = [Text.Encoding]::UTF8.GetBytes((@{schema_version=3;plugins=@(@{manifest=$legacy.Manifest})} | ConvertTo-Json -Depth 10 -Compress))
        [IO.File]::WriteAllBytes("$root/index.json",$raw)
        [IO.File]::WriteAllBytes("$root/index.sig",(Get-PluginSignature $signing $raw))
        Assert-Rejected { & "$PSScriptRoot/../Test-Catalog.ps1" -Directory $root -PublicKey $pub } 'API v3'
    }
    git init --bare --initial-branch=catalog $remote
    git init --initial-branch=catalog $checkout
    git -C $checkout remote add origin $remote
    git -C $checkout config user.name tests
    git -C $checkout config user.email tests@example.invalid
    $batch = @('translate-v0.1.0','qrcode-v1.0.0')
    $files = @($batch | ForEach-Object { New-TestRelease $_ })
    Set-TestKey
    & "$PSScriptRoot/Update-Catalog.ps1" -Tag $batch -Package $files -Checkout $checkout -PublicKey $pub
    if ((git -C $checkout rev-list --count HEAD) -ne 1 -or (git -C $checkout ls-remote origin refs/heads/main)) {
        throw '首次发布必须只写入一次独立的 catalog 分支'
    }
    # Inject a competing push between reading catalog and publishing the next batch.
    $other = Join-Path $root 'other'
    git clone $remote $other
    git -C $other config user.name tests
    git -C $other config user.email tests@example.invalid
    $otherPackage = New-TestRelease 'paddleocr-v0.1.0'
    $race = @{ pending = $true }
    function git {
        if ($race.pending -and $args.Count -ge 3 -and $args[2] -eq 'push') {
            $race.pending = $false
            Set-TestKey
            & "$PSScriptRoot/Update-Catalog.ps1" -Tag 'paddleocr-v0.1.0' -Package $otherPackage -Checkout $other -PublicKey $pub
        }
        & git.exe @args
    }
    $tag = 'textpick-v0.1.0'
    $package = New-TestRelease $tag
    Update-TestCatalog $tag $package
    # Stub the GitHub CLI. No network, real releases or repository secrets in tests.
    $stateMock = @{ commit = 'a' * 40; created = 0; draft = $true; downloads = 0 }
    function gh {
        if ($args[0] -eq 'api') {
            if ($args[1] -like '*/commits/*') { return $stateMock.commit }
            if ($stateMock.created) { return 'textpick-v0.1.0' }
            return
        }
        switch ($args[1]) {
            create { $stateMock.created++ }
            view { return (@{isDraft=$stateMock.draft; isPrerelease=$false} | ConvertTo-Json -Compress) }
            edit {
                if ($stateMock.downloads -ne 1) { throw '未检查草稿' }
                $stateMock.draft = $false
            }
            download {
                $dir = $args[-1]
                $null = New-Item -ItemType Directory -Force -Path $dir
                Copy-Item -LiteralPath "$root/textpick-0.1.0.stplugin" -Destination $dir -Force
                $stateMock.downloads++
            }
            default { throw "未预期的命令 gh $args" }
        }
    }
    $oldRepo = $env:GITHUB_REPOSITORY
    Push-Location $root
    try {
        $env:GITHUB_REPOSITORY = 'example/test'
        $null = New-Item -ItemType Directory signed
        Copy-Item -LiteralPath $package -Destination signed
        & "$PSScriptRoot/Publish.ps1" -Tag $tag -Commit $stateMock.commit
        & "$PSScriptRoot/Publish.ps1" -Tag $tag -Commit $stateMock.commit
        if ($stateMock.created -ne 1 -or $stateMock.draft -or $stateMock.downloads -ne 3) { throw '发布顺序错误' }
        Assert-Rejected { & "$PSScriptRoot/Publish.ps1" -Tag $tag -Commit 'moved' } '标签已移动'
    } finally {
        Pop-Location
        $env:GITHUB_REPOSITORY = $oldRepo
    }
    $before = git -C $checkout rev-parse HEAD
    Update-TestCatalog $tag $package
    if ($before -ne (git -C $checkout rev-parse HEAD)) { throw '重复发布产生了新提交' }
    $catalog = (Get-Content -Raw "$checkout/v3/index.json" | ConvertFrom-Json).plugins
    if ($catalog.Count -ne 4) { throw '合并后目录缺失插件' }
    foreach ($entry in $catalog) {
        $m = $entry.manifest
        if (!(Test-Json -Json ($m | ConvertTo-Json -Depth 10 -Compress) -SchemaFile "$PSScriptRoot/../docs/v3/manifest.schema.json")) {
            throw '签名清单不符合 API v3'
        }
        $category = if ($m.id -eq 'st.paddleocr') { 'ocr' } else { 'extension' }
        if ($m.category -cne $category -or !$m.builtin_icon -or $m.default_enabled -isnot [bool]) { throw '签名元数据错误' }
        $api = 3
        $min = '0.6.0'
        if ($m.id -in 'st.translate','st.textpick' -and !$m.settings.fields.Count) { throw '缺少设置字段' }
        if ($m.api_version -ne $api -or $m.min_st_version -ne $min) { throw '插件兼容性错误' }
    }
    $oldHash = (Get-FileHash "$checkout/v3/index.json").Hash
    $mark = New-TestRelease 'watermark-v0.1.0'
    Update-TestCatalog 'watermark-v0.1.0' $mark
    $full = (Get-Content -Raw "$checkout/v3.1/index.json" | ConvertFrom-Json).plugins
    $watermark = $full.manifest | Where-Object id -eq 'st.watermark'
    if ($full.Count -ne 5 -or (Get-FileHash "$checkout/v3/index.json").Hash -ne $oldHash -or
        $watermark.output -cne 'image' -or $watermark.min_st_version -ne '0.6.1' -or
        !(Test-Json -Json ($watermark | ConvertTo-Json -Depth 12 -Compress) -SchemaFile "$PSScriptRoot/../docs/v3/manifest.schema.json")) {
        throw '水印目录兼容测试失败'
    }
    $tiny = New-TestRelease 'paddleocr-tiny-v0.3.0'
    Update-TestCatalog 'paddleocr-tiny-v0.3.0' $tiny
    $previous = (Get-FileHash "$checkout/v3.1/index.json").Hash
    $medium = New-TestRelease 'paddleocr-medium-v0.3.0'
    Update-TestCatalog 'paddleocr-medium-v0.3.0' $medium
    $tiers = (Get-Content -Raw "$checkout/v3.2/index.json" | ConvertFrom-Json).plugins
    if ($tiers.Count -ne 7 -or @($tiers.manifest | Where-Object category -eq 'ocr').Count -ne 3 -or
        $previous -ne (Get-FileHash "$checkout/v3.1/index.json").Hash -or
        (Get-Content -Raw "$checkout/v3/index.json").Contains('st.paddleocr-medium')) {
        throw '三档 OCR 目录兼容测试失败'
    }
    $previous = (Get-FileHash "$checkout/v3.2/index.json").Hash
    # Supply a temporary registry so the real release path can be exercised
    # without registering or distributing a placeholder plugin.
    $fixture = "$root/fixture"
    $null = New-Item -ItemType Directory "$fixture/release","$fixture/docs/v3"
    Copy-Item -LiteralPath "$PSScriptRoot/Plugin.ps1","$PSScriptRoot/Update-Catalog.ps1" -Destination "$fixture/release"
    Copy-Item -LiteralPath "$PSScriptRoot/../Test-Catalog.ps1" -Destination $fixture
    Copy-Item -LiteralPath "$PSScriptRoot/../docs/v3/manifest.schema.json" -Destination "$fixture/docs/v3"
    $sample = [pscustomobject]@{
        File = 'recording-0.1.0.stplugin'
        Manifest = Get-Content -Raw "$PSScriptRoot/../plugins/common/protocol/examples/manifest.json" | ConvertFrom-Json -AsHashtable
    }
    $sample.Manifest.builtin_icon = 'extension'
    $sample.Manifest.default_enabled = $true
    $definition = @{} + $sample.Manifest
    $definition.icon = 'extension'
    @{recording=$definition} | ConvertTo-Json -Depth 10 | Set-Content "$fixture/release/plugins.json"
    $file = New-PluginPackage $sample "$env:SystemRoot/System32/whoami.exe" $root $signing
    $item = Read-PluginPackage $sample $file $pub
    Assert-Rejected { Merge-PluginCatalog $item $checkout $signing $pub -Channel 'v3.2' } 'v3.3'
    Set-TestKey
    & "$fixture/release/Update-Catalog.ps1" -Tag 'recording-v0.1.0' -Package $file -Checkout $checkout -PublicKey $pub
    if ((Get-Content -Raw "$checkout/v3.3/index.json" | ConvertFrom-Json).plugins.Count -ne 8 -or
        $previous -ne (Get-FileHash "$checkout/v3.2/index.json").Hash) { throw '交互目录隔离失败' }
    $next = New-TestRelease 'textpick-v0.2.0'
    Update-TestCatalog 'textpick-v0.2.0' $next
    & "$PSScriptRoot/../Test-Catalog.ps1" -Directory "$checkout/v3.3" -PublicKey $pub -PackagePath $file
    Assert-Rejected { Update-TestCatalog $tag $package } '禁止回退'
    $item = Read-PluginPackage (Get-PluginRelease 'textpick-v0.2.0') $next $pub
    $item.sha256 = '0' * 64
    Assert-Rejected { Merge-PluginCatalog $item $checkout $signing $pub } '同版本'
    [IO.File]::AppendAllText("$checkout/v3/index.json", ' ')
    Assert-Rejected { Merge-PluginCatalog $item $checkout $signing $pub } '签名无效'
    $zip = [IO.Compression.ZipFile]::Open($next, 'Update')
    try {
        $stream = $zip.GetEntry('plugin.exe').Open()
        try { $stream.WriteByte(0) } finally { $stream.Dispose() }
    } finally { $zip.Dispose() }
    Assert-Rejected { Read-PluginPackage (Get-PluginRelease 'textpick-v0.2.0') $next $pub } 'SHA-256'
    Write-Host '发布流程本地验证通过。'
} finally {
    $env:ST_PLUGIN_SIGNING_KEY = $null
    if ($signing) { $signing.Dispose() }
    $rsa.Dispose()
    if ((Split-Path -Leaf $root) -like 'st-plugins-*' -and
        (Split-Path -Parent $root) -eq [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath())) {
        Remove-Item -LiteralPath $root -Recurse -Force
    }
}
