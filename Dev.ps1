#requires -Version 7.2
[CmdletBinding(DefaultParameterSetName='Build')]
param(
    [Parameter(ParameterSetName='Build')][switch]$BuildOnly,
    [Parameter(ParameterSetName='Test')][switch]$Test,
    [Parameter(ParameterSetName='Run')][switch]$NoHotkeys
)
$ErrorActionPreference = 'Stop'
$project = Join-Path $PSScriptRoot 'plugins\qrcode'
$manifest = Join-Path $project 'Cargo.toml'
$target = Join-Path $project 'target'
$st = Join-Path $PSScriptRoot '..\st\Cargo.toml'
$config = Join-Path $PSScriptRoot 'dev.toml'

cargo build --locked --manifest-path $manifest --target-dir $target
if ($LASTEXITCODE) { throw '二维码插件构建失败' }
if ($BuildOnly) { return }

if ($Test) {
    $oldFixture = $env:ST_QR_FIXTURE
    $oldConfig = $env:ST_DEV_TEST_CONFIG
    $fixture = Join-Path $target "qr-$([guid]::NewGuid()).png"
    try {
        $env:ST_QR_FIXTURE = $fixture
        $env:ST_DEV_TEST_CONFIG = $config
        cargo test --locked --manifest-path $manifest --target-dir $target
        if ($LASTEXITCODE -or !(Test-Path -LiteralPath $fixture)) { throw '二维码样例生成失败' }
        cargo test --locked --manifest-path $st -- --ignored --exact plugins::tests::local_qrcode --nocapture
        if ($LASTEXITCODE) { throw '本地插件联调失败' }
        cargo test --locked --manifest-path $st -- --ignored --exact settings::window::tests::local_plugin_controls
        if ($LASTEXITCODE) { throw '开发模式扩展管理测试失败' }
    } finally {
        $env:ST_QR_FIXTURE = $oldFixture
        $env:ST_DEV_TEST_CONFIG = $oldConfig
        if (Test-Path -LiteralPath $fixture) { Remove-Item -LiteralPath $fixture }
    }
    return
}

$root = Split-Path $st -Parent
& (Join-Path $root 'build.ps1') dev
$launch = @('--dev-plugins', $config)
if ($NoHotkeys) { $launch += '--no-hotkeys' }
& (Join-Path $root 'dist\dev\st-dev.exe') @launch
if ($LASTEXITCODE) { throw 'ST 开发模式运行失败' }
