#requires -Version 7.2
[CmdletBinding(DefaultParameterSetName='Build')]
param(
    [Parameter(ParameterSetName='Build')][switch]$BuildOnly,
    [Parameter(ParameterSetName='Test')][switch]$Test,
    [Parameter(ParameterSetName='Run')][switch]$NoHotkeys
)
$ErrorActionPreference = 'Stop'
$target = Join-Path $PSScriptRoot 'plugins\qrcode\target'
$st = Join-Path $PSScriptRoot '..\st\Cargo.toml'
$config = Join-Path $PSScriptRoot 'dev.toml'

. "$PSScriptRoot/release/Plugin.ps1"
# Image results require the new host. Keep them out of the v0.6.0 release catalog.
$plugins = @((Get-PluginDefinitions).psbase.Keys) + 'watermark'
foreach ($plugin in $plugins) {
    $project = Join-Path $PSScriptRoot "plugins\$plugin"
    cargo build --locked --manifest-path (Join-Path $project 'Cargo.toml') --target-dir (Join-Path $project 'target')
    if ($LASTEXITCODE) { throw "$plugin 插件构建失败" }
}
if ($BuildOnly) { return }

if ($Test) {
    foreach ($plugin in $plugins) {
        if ($plugin -eq 'qrcode') { continue } # Generates the image fixture below.
        cargo test --locked --manifest-path (Join-Path $PSScriptRoot "plugins\$plugin\Cargo.toml")
        if ($LASTEXITCODE) { throw "$plugin 插件测试失败" }
    }
    $oldImage = $env:ST_IMAGE_TRANSLATION_FIXTURE
    $image = Join-Path $target "ocr-$([guid]::NewGuid()).png"
    $oldFixture = $env:ST_QR_FIXTURE
    $oldConfig = $env:ST_DEV_TEST_CONFIG
    $oldFlip = $env:ST_FLIP_CONFIG
    $examples = Join-Path $PSScriptRoot 'examples'
    $exampleTarget = Join-Path $examples 'target'
    $flip = "preview-$([guid]::NewGuid())"
    $flipSettings = Join-Path $exampleTarget "$flip.json"
    $flipConfig = Join-Path $exampleTarget "$flip.toml"
    $fixture = Join-Path $target "qr-$([guid]::NewGuid()).png"
    try {
        Add-Type -AssemblyName System.Drawing
        $bitmap = [System.Drawing.Bitmap]::new(360,90)
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        $font = [System.Drawing.Font]::new('Segoe UI',26)
        try {
            $graphics.Clear([System.Drawing.Color]::White)
            $graphics.DrawString('Hello world',$font,[System.Drawing.Brushes]::Black,18,18)
            $bitmap.Save($image,[System.Drawing.Imaging.ImageFormat]::Png)
        } finally {
            $font.Dispose()
            $graphics.Dispose()
            $bitmap.Dispose()
        }
        $env:ST_IMAGE_TRANSLATION_FIXTURE = $image
        $env:ST_QR_FIXTURE = $fixture
        $env:ST_DEV_TEST_CONFIG = $config
        cargo test --locked --manifest-path $st -- --ignored --exact plugins::tests::local_watermark
        if ($LASTEXITCODE) { throw '水印插件联调失败' }
        cargo test --locked --manifest-path $st -- --ignored --exact ocr::window::editor::edit_watermark_in_place
        if ($LASTEXITCODE) { throw '水印编辑器联调失败' }

        # Exercise the generic editor without adding the example to the user's catalog.
        cargo build --locked --manifest-path "$examples/Cargo.toml" --target-dir $exampleTarget --bin image-to-image
        if ($LASTEXITCODE) { throw '翻转示例构建失败' }
        $manifest = Get-Content -Raw -Encoding utf8 -LiteralPath "$examples/image-to-image/manifest.json" | ConvertFrom-Json
        $manifest.settings | ConvertTo-Json -Depth 10 | Set-Content -Encoding utf8 -LiteralPath $flipSettings
        @"
[[plugins]]
id = "st.flip"
name = "图片翻转"
description = "本地测试"
version = "1.0.0"
api_version = 3
output = "image"
executable = "debug/image-to-image.exe"
settings = "$flip.json"
"@ | Set-Content -Encoding utf8 -LiteralPath $flipConfig
        $env:ST_FLIP_CONFIG = $flipConfig
        cargo test --locked --manifest-path $st -- --ignored --exact ocr::window::editor::preview_flip_in_place
        if ($LASTEXITCODE) { throw '图片预览通用编辑器联调失败' }
        cargo test --locked --manifest-path (Join-Path $PSScriptRoot 'plugins\qrcode\Cargo.toml') --target-dir $target
        if ($LASTEXITCODE -or !(Test-Path -LiteralPath $fixture)) { throw '二维码样例生成失败' }
        cargo test --locked --manifest-path $st -- --ignored --exact plugins::tests::local_qrcode --nocapture
        if ($LASTEXITCODE) { throw '本地插件联调失败' }
        cargo test --locked --manifest-path $st -- --ignored --exact plugins::tests::local_picked_translation
        if ($LASTEXITCODE) { throw '取词翻译联调失败' }
        cargo test --locked --manifest-path $st -- --ignored --exact settings::window::tests::local_plugin_controls
        if ($LASTEXITCODE) { throw '开发模式扩展管理测试失败' }
    } finally {
        $env:ST_FLIP_CONFIG = $oldFlip
        foreach ($path in $flipConfig, $flipSettings) {
            if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
        }
        $env:ST_IMAGE_TRANSLATION_FIXTURE = $oldImage
        if (Test-Path -LiteralPath $image) { Remove-Item -LiteralPath $image }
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
