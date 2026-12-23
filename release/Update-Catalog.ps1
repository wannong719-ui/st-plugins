#requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string[]]$Tag,
    [Parameter(Mandatory)][string[]]$Package,
    [Parameter(Mandatory)][string]$Checkout,
    [string]$PublicKey = (Join-Path $PSScriptRoot 'publisher.blob'),
    [switch]$Local,
    [scriptblock]$BeforePush
)
. "$PSScriptRoot/Plugin.ps1"
$PSNativeCommandUseErrorActionPreference = $true
if ($Tag.Count -ne $Package.Count) { throw '标签和安装包数量不同。' }
$items = foreach ($i in 0..($Tag.Count - 1)) {
    Read-PluginPackage (Get-PluginRelease $Tag[$i]) $Package[$i] $PublicKey
}
$key = Open-PluginKey $PublicKey -Local:$Local
try {
    $Checkout = (Get-Item -LiteralPath $Checkout).FullName
    if (git -C $Checkout status --porcelain) { throw '目录工作区必须干净。' }
    $ref = 'refs/heads/catalog'
    for ($attempt = 1; $attempt -le 5; $attempt++) {
        $remote = git -C $Checkout ls-remote origin $ref
        $base = $null
        if ($remote) {
            git -C $Checkout fetch --no-tags origin $ref
            git -C $Checkout switch --detach FETCH_HEAD
            $base = git -C $Checkout rev-parse HEAD
        } elseif ($attempt -eq 1 -and !(git -C $Checkout branch --list)) {
            # First release starts an independent history with no plugin source files.
            Copy-Item -LiteralPath "$PSScriptRoot/../.gitattributes" -Destination $Checkout
            git -C $Checkout add .gitattributes
        } else { throw 'catalog 分支已消失，请重新核对。' }
        $changed = $false
        # v0.6.0 validates every manifest before checking min_st_version.
        # Seed the complete catalog once from the verified text-only snapshot.
        if (!(Test-Path "$Checkout/v3.1") -and (Test-Path "$Checkout/v3")) {
            $null = & "$PSScriptRoot/../Test-Catalog.ps1" -Directory "$Checkout/v3" -PublicKey $PublicKey
            $null = New-Item -ItemType Directory "$Checkout/v3.1"
            Copy-Item -LiteralPath "$Checkout/v3/index.json","$Checkout/v3/index.sig" -Destination "$Checkout/v3.1"
            $changed = $true
        }
        # Earlier hosts reject the entire index if one package exceeds 64 MiB.
        if (!(Test-Path "$Checkout/v3.2") -and (Test-Path "$Checkout/v3.1")) {
            $null = & "$PSScriptRoot/../Test-Catalog.ps1" -Directory "$Checkout/v3.1" -PublicKey $PublicKey
            $null = New-Item -ItemType Directory "$Checkout/v3.2"
            Copy-Item -LiteralPath "$Checkout/v3.1/index.json","$Checkout/v3.1/index.sig" -Destination "$Checkout/v3.2"
            $changed = $true
        }
        # Earlier hosts validate the whole index before filtering by min_st_version.
        if (!(Test-Path "$Checkout/v3.3") -and (Test-Path "$Checkout/v3.2")) {
            $null = & "$PSScriptRoot/../Test-Catalog.ps1" -Directory "$Checkout/v3.2" -PublicKey $PublicKey
            $null = New-Item -ItemType Directory "$Checkout/v3.3"
            Copy-Item -LiteralPath "$Checkout/v3.2/index.json","$Checkout/v3.2/index.sig" -Destination "$Checkout/v3.3"
            $changed = $true
        }
        foreach ($item in $items) {
            if (Merge-PluginCatalog $item $Checkout $key $PublicKey -Channel 'v3.3') { $changed = $true }
            if ($item.manifest.mode -ceq 'interactive') { continue }
            if (Merge-PluginCatalog $item $Checkout $key $PublicKey -Channel 'v3.2') { $changed = $true }
            if ($item.manifest.id -ceq 'st.paddleocr-medium') { continue }
            if (Merge-PluginCatalog $item $Checkout $key $PublicKey -Channel 'v3.1') { $changed = $true }
            if ($item.manifest.output -ceq 'text' -and (Merge-PluginCatalog $item $Checkout $key $PublicKey)) {
                $changed = $true
            }
        }
        foreach ($file in $Package) {
            & "$PSScriptRoot/../Test-Catalog.ps1" -Directory "$Checkout/v3.3" -PublicKey $PublicKey -PackagePath $file
        }
        # Public assets must be verified before any catalog entry becomes visible.
        if ($BeforePush) { & $BeforePush; $BeforePush = $null }
        if (!$changed) { Write-Host "$Tag 已收录。"; return }
        git -C $Checkout add --sparse -- v3.3/index.json v3.3/index.sig
        if (Test-Path "$Checkout/v3.2/index.json") { git -C $Checkout add --sparse -- v3.2/index.json v3.2/index.sig }
        if (Test-Path "$Checkout/v3.1/index.json") { git -C $Checkout add --sparse -- v3.1/index.json v3.1/index.sig }
        if (Test-Path "$Checkout/v3/index.json") { git -C $Checkout add --sparse -- v3/index.json v3/index.sig }
        git -C $Checkout commit -m "chore(catalog): 更新 $($Tag -join '、')"
        $PSNativeCommandUseErrorActionPreference = $false
        try { git -C $Checkout push origin "HEAD:$ref" }
        finally { $PSNativeCommandUseErrorActionPreference = $true }
        if ($LASTEXITCODE -eq 0) { return }
        $remote = git -C $Checkout ls-remote origin $ref
        if (!$remote -or ($remote -split '\s+')[0] -eq $base) { throw '目录推送失败，请检查 catalog 分支权限。' }
        Start-Sleep -Seconds $attempt
    }
    throw 'catalog 分支连续更新，请重试。'
} finally { $key.Dispose() }
