#requires -Version 7.4
param([string]$Manifest)

$ErrorActionPreference = 'Stop'
$schema = Join-Path $PSScriptRoot '../docs/v3/manifest.schema.json'

function Test-ExampleManifest([string]$Json) {
    if (!(Test-Json -Json $Json -SchemaFile $schema -ErrorAction SilentlyContinue)) {
        return $false
    }
    $m = $Json | ConvertFrom-Json -AsHashtable
    if ($m.id.StartsWith('st.') -or $m.mode -cne 'once' -or
        [Text.Encoding]::UTF8.GetByteCount($Json) -gt 8192) { return $false }
    $fields = @($m.settings.fields | Where-Object { $_ })
    if (@($fields | Select-Object -Skip 1 | Where-Object { $_.section }).Count -gt 1) {
        return $false
    }
    $keys = [System.Collections.Generic.HashSet[string]]::new()
    foreach ($field in $fields) {
        if (!$keys.Add($field.key)) { return $false }
        if ($field.kind -ceq 'choice' -and $field.default -cnotin $field.choices) { return $false }
    }
    return $true
}

if ($Manifest) {
    $json = Get-Content -Raw -LiteralPath $Manifest -Encoding utf8
    if (!(Test-ExampleManifest $json)) { throw "Invalid third-party manifest: $Manifest" }
    Write-Output "OK $Manifest (structure only)"
    return
}

foreach ($name in 'hello-world', 'image-to-text', 'image-to-image') {
    $json = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot "$name/manifest.json")
    if (!(Test-ExampleManifest $json)) { throw "Invalid example manifest for $name" }
    Write-Output "OK $name"
}

# Mutate the flip example in memory. Keep all installed packages untouched.
$cases = [ordered]@{
    reserved = { $m.id = 'st.flip' }
    officialDefaults = { $m.default_enabled = $true }
    officialIcon = { $m.builtin_icon = 'translate' }
    manualFetch = { $m.settings.fields[0].fetch = $true }
    legacyV1 = { $m.api_version = 1 }
    legacyV2 = { $m.api_version = 2 }
    futureVersion = { $m.api_version = 4 }
    stringVersion = { $m.api_version = '3' }
    missingVersion = { $m.Remove('api_version') }
    legacyAction = { $m.action = 'image-to-text' }
    entrypoint = { $m.entrypoints = @('text-result') }
    duplicate = { $m.entrypoints = @('pin', 'pin') }
    unsupported = { $m.output = 'script' }
    session = { $m.mode = 'session' }
    field = { $m.settings.fields[0].default = '未知' }
    secret = { $m.settings.fields = @(@{ key='token'; label='密钥'; kind='secret'; default='test' }) }
    collision = { $m.settings.fields += @(@{ key='axis'; label='重复'; kind='text' }) }
    icon = { $m.icon = '../icon.png' }
    digest = { $m.executable_sha256 = '1234' }
    packagedIcon = { $m.icon = 'icon.png'; $m.executable_sha256 = '0' * 64 }
    unknown = { $m.command = 'unexpected' }
}
foreach ($case in $cases.GetEnumerator()) {
    $m = $json | ConvertFrom-Json -AsHashtable
    & $case.Value
    if (Test-ExampleManifest ($m | ConvertTo-Json -Depth 10 -Compress)) {
        throw "Unexpectedly accepted $($case.Key)"
    }
}
Write-Output "Rejected $($cases.Count) invalid manifests."
