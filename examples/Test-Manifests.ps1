#requires -Version 7.4
param([string]$Manifest)

$ErrorActionPreference = 'Stop'
$schema = Join-Path $PSScriptRoot '../docs/v3/manifest.schema.json'

function Test-ExampleManifest([string]$Json) {
    if (!(Test-Json -Json $Json -SchemaFile $schema -ErrorAction SilentlyContinue)) {
        return $false
    }
    $m = $Json | ConvertFrom-Json -AsHashtable
    if ($m.id.StartsWith('st.') -or $m.mode -cnotin 'once','interactive' -or
        [Text.Encoding]::UTF8.GetByteCount($Json) -gt 8192) { return $false }
    if ($m.capability -ceq 'translate') {
        foreach ($key in 'source','target') {
            if (!($m.settings.fields | Where-Object { $_.key -ceq $key -and $_.kind -ceq 'choice' })) { return $false }
        }
    }
    $fields = @($m.settings.fields | Where-Object { $_ })
    if (@($fields | Select-Object -Skip 1 | Where-Object { $_.section }).Count -gt 1) {
        return $false
    }
    $keys = [System.Collections.Generic.HashSet[string]]::new()
    $parents = [Collections.Generic.Dictionary[string,object]]::new()
    $toggles = [Collections.Generic.HashSet[string]]::new()
    $rows = $fields.Count
    $inline = 0
    $previousInline = $false
    foreach ($field in $fields) {
        if (!$keys.Add($field.key)) { return $false }
        if ($field.display -ceq 'inline') {
            if ($inline -ge 3 -or ($inline -and !$previousInline)) { return $false }
            if ($inline) { $rows-- }
            $inline++
        }
        $previousInline = $field.display -ceq 'inline'
        if ($field.show_when) {
            $rule = $field.show_when
            if (!$parents.ContainsKey($rule.field) -or $rule.equals -cnotin $parents[$rule.field]) { return $false }
        }
        if ($field.kind -ceq 'toggle') {
            $null = $toggles.Add($field.key)
            $parents.Add($field.key, @('true','false'))
        }
        if ($field.max_length -or $field.integer_range) {
            $range = $field.integer_range
            if ($range -and $range[0] -gt $range[1]) { return $false }
            foreach ($value in @($field.default) + @($field.choices)) {
                if ([string]::IsNullOrEmpty($value)) { continue }
                if ($field.max_length -and @($value.EnumerateRunes()).Count -gt $field.max_length) { return $false }
                if (!$range) { continue }
                $n = 0
                if ($value -cmatch '^[+-]?[0-9]*$') {
                    if (![int]::TryParse($value, [ref]$n) -or $n -lt $range[0] -or $n -gt $range[1]) { return $false }
                } elseif ($value -cne $field.default -or $value -cnotin $field.choices) { return $false }
            }
        }
        if ($field.kind -cne 'choice') { continue }
        if ($field.default -cnotin $field.choices) { return $false }
        $parents.Add($field.key, $field.choices)
        $count = $field.choices.Count
        if ($field.display.dots) {
            if ($field.display.dots.Count -ne $count) { return $false }
            if ($count -eq 9) { $rows += 2 } elseif ($count -gt 5) { $rows++ }
            $limit = 4
        } elseif ($field.display.colors) {
            if ($field.display.colors.Count -ne $count) { return $false }
            $limit = 3
        } elseif ($field.display -ceq 'buttons') {
            $limit = [Math]::Min(10.0, [Math]::Floor(30 / $count))
        } else {
            continue
        }
        foreach ($label in $field.choices) {
            if (@($label.EnumerateRunes()).Count -gt $limit) { return $false }
        }
    }
    foreach ($key in $m.settings.require_one) {
        if (!$toggles.Contains($key)) { return $false }
    }
    return $rows -le 10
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

foreach ($file in Get-ChildItem "$PSScriptRoot/providers/*.json") {
    if (!(Test-ExampleManifest (Get-Content $file.FullName -Raw))) { throw "Invalid example manifest for $file" }
    Write-Output "OK $($file.BaseName)"
}

# The same basic controls and validation rules work for a text result.
$sample = $json | ConvertFrom-Json -AsHashtable
$sample.output = 'text'
$sample.settings = @{
    require_one = @('clip','disk')
    fields = @(
        @{ key='clip'; label='复制'; kind='toggle'; display='inline'; default='true' }
        @{ key='disk'; label='保存'; kind='toggle'; display='inline'; default='false' }
        @{ key='prefix'; label='前缀'; kind='text'; max_length=12; default='记录' }
        @{ key='limit'; label='数量'; kind='text'; integer_range=@(1,50); choices=@('自动','10'); default='自动' }
    )
}
if (!(Test-ExampleManifest ($sample | ConvertTo-Json -Depth 10 -Compress))) {
    throw 'Rejected shared settings controls'
}

# Mutate the flip example in memory. Keep all installed packages untouched.
$cases = [ordered]@{
    reserved = { $m.id = 'st.flip' }
    officialDefaults = { $m.default_enabled = $true }
    officialIcon = { $m.builtin_icon = 'translate' }
    manualFetch = { $m.settings.fields[0].fetch = $true }
    missingCapability = { $m.Remove("capability") }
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
    previewTextResult = { $m.output = 'text'; $m.settings.fields[0].preview = $true }
    previewNetwork = { $m.network = $true; $m.settings.fields[0].preview = $true }
    previewSecret = { $m.settings.fields = @(@{ key='token'; label='密钥'; kind='secret'; preview=$true }) }
    wrongToggle = { $m.settings.require_one = @('axis','missing') }
    textLimit = { $m.settings.fields[0].max_length = 1 }
    range = { $m.settings.fields = @(@{ key='scale'; label='比例'; kind='text'; integer_range=@(5,2) }) }
    outOfRange = { $m.settings.fields = @(@{ key='scale'; label='比例'; kind='text'; integer_range=@(1,5); default='6' }) }
    conditional = { $m.settings.fields[0].show_when = @{ field='axis'; equals='水平' } }
    palette = { $m.settings.fields[0].display = @{ colors=@('ffffff','000000','123456') } }
    dot = { $m.settings.fields[0].display = @{ dots=@(@(7,8), @(14,15)) } }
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

# Reserved IDs stay official. The same contract also accepts an independent local ID.
$session = Get-Content -Raw "$PSScriptRoot/../plugins/common/protocol/examples/manifest.json"
if (!(Test-Json -Json $session -SchemaFile $schema) -or (Test-ExampleManifest $session)) {
    throw 'Invalid interactive fixture or third-party admission'
}
if (!(Test-ExampleManifest ($session.Replace('st.recording','example.recording')))) { throw 'Local session rejected' }
$invalid = [ordered]@{
    capability = { $m.capability = 'image' }
    network = { $m.network = $true }
    category = { $m.category = 'ocr' }
    permissions = { $m.permissions += 'network' }
    missing = { $m.Remove('permissions') }
    entrypoint = { $m.entrypoints += 'history' }
    input = { $m.input = 'frames' }
    output = { $m.output = 'image' }
    mode = { $m.mode = 'once' }
}
foreach ($case in $invalid.GetEnumerator()) {
    $m = $session | ConvertFrom-Json -AsHashtable
    & $case.Value
    if (Test-Json -Json ($m | ConvertTo-Json -Depth 10 -Compress) -SchemaFile $schema -ErrorAction SilentlyContinue) {
        throw "Unexpectedly accepted interactive $($case.Key)"
    }
}
Write-Output "Rejected $($invalid.Count) invalid interactive manifests."
