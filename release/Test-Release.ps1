#requires -Version 7.4
[CmdletBinding()]
param([switch]$UseBuilds)
. "$PSScriptRoot/Plugin.ps1"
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
        "$PSScriptRoot/../plugins/$($release.Slug)/target/release/st-$($release.Slug).exe"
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
    foreach ($tag in 'bad-v1.0.0','translate-v0.01.0','translate-v1.2','textpick-v1.0.0-rc1','PADDLEOCR-v1.2.3') {
        Assert-Rejected { Get-PluginRelease $tag } '标签无效'
    }
    [IO.File]::WriteAllBytes($pub, $rsa.Key.Export([Security.Cryptography.CngKeyBlobFormat]::GenericPublicBlob))
    Set-TestKey
    Assert-Rejected { Open-PluginKey "$PSScriptRoot/publisher.blob" } '不匹配'
    Set-TestKey
    $signing = Open-PluginKey $pub
    git init --bare --initial-branch=main $remote
    git init --initial-branch=main $checkout
    git -C $checkout remote add origin $remote
    Copy-Item -LiteralPath "$PSScriptRoot/../.gitattributes" -Destination $checkout
    git -C $checkout add .gitattributes
    git -C $checkout -c user.name=tests -c user.email=tests@example.invalid commit -m init
    git -C $checkout push origin main
    git -C $checkout sparse-checkout set --no-cone '/.gitattributes' '/index.json' '/index.sig'
    # Inject a competing real push between reading main and the first catalog push.
    $other = Join-Path $root 'other'
    git clone $remote $other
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
    foreach ($tag in 'translate-v0.1.0','qrcode-v1.0.0','textpick-v0.1.0') {
        $package = New-TestRelease $tag
        Update-TestCatalog $tag $package
    }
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
    $catalog = (Get-Content -Raw "$checkout/index.json" | ConvertFrom-Json).plugins
    if ($catalog.Count -ne 4) { throw '合并后目录缺失插件' }
    foreach ($entry in $catalog) {
        $m = $entry.manifest
        $api = if ($m.id -in 'st.translate','st.textpick') { 2 } else { 1 }
        $min = if ($m.id -eq 'st.qrcode') { '0.1.0' } else { '0.3.0' }
        if ($m.api_version -ne $api -or $m.min_st_version -ne $min) { throw '插件兼容性错误' }
    }
    $next = New-TestRelease 'textpick-v0.2.0'
    Update-TestCatalog 'textpick-v0.2.0' $next
    Assert-Rejected { Update-TestCatalog $tag $package } '禁止回退'
    $item = Read-PluginPackage (Get-PluginRelease 'textpick-v0.2.0') $next $pub
    $item.sha256 = '0' * 64
    Assert-Rejected { Merge-PluginCatalog $item $checkout $signing $pub } '同版本'
    [IO.File]::AppendAllText("$checkout/index.json", ' ')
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
