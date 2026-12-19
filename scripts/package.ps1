#Requires -Version 7.0
# Run after cargo build --release --locked on Windows x64.
param([switch]$ReleaseArchive)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path $PSScriptRoot -Parent
$scratch = $null
Push-Location -LiteralPath $root
try {
    $metadata = cargo metadata --format-version 1 --locked --offline --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json -AsHashtable -Depth 100
    if ($LASTEXITCODE -ne 0) { throw 'Unable to read the locked Rust dependency graph.' }
    $exe = 'codex-sessions-view.exe'
    $binary = Join-Path $metadata.target_directory "release/$exe"
    $dist = New-Item -ItemType Directory -Path 'dist' -Force
    $target = (Resolve-Path -LiteralPath $metadata.target_directory).Path
    $scratchName = "package-" + [guid]::NewGuid().ToString('N')
    $scratch = New-Item -ItemType Directory -Path (Join-Path $target $scratchName)
    $bundle = Join-Path $scratch.FullName 'codex-sessions-view-windows-x64.zip'
    $stage = New-Item -ItemType Directory -Path (Join-Path $scratch.FullName 'stage')
    $payload = @($binary, 'prices.json')
    if (-not $ReleaseArchive) {
        # Keep documentation in the local bundle only.
        $payload += 'README.md'
        $docs = New-Item -ItemType Directory -Path (Join-Path $stage.FullName 'docs')
        Copy-Item -LiteralPath 'docs/overview.png' -Destination $docs.FullName
    }
    Copy-Item -LiteralPath $payload -Destination $stage.FullName

    # Only release dependencies and their license files. Do not bundle a working directory.
    $deps = cargo tree --locked --offline --color never --edges normal --prefix none --format '{p}'
    if ($LASTEXITCODE -ne 0) { throw 'Unable to list release dependencies.' }
    $notices = foreach ($pkg in $metadata.packages) {
        $name = "$($pkg.name) v$($pkg.version)"
        if (!$pkg.source -or $deps -notcontains $name) { continue }
        "===== $name ($($pkg.license)) ====="
        $dir = Split-Path $pkg.manifest_path -Parent
        foreach ($file in Get-ChildItem -LiteralPath $dir -File | Sort-Object Name) {
            if ($file.Name -match '^(LICENSE|LICENCE|COPYING|NOTICE)([-_.].*)?$') {
                Get-Content -LiteralPath $file.FullName -Raw -Encoding utf8
            }
        }
    }
    if (!$notices) { throw 'No dependency notices found.' }
    $noticesDirectory = if ($ReleaseArchive) { $scratch.FullName } else { $stage.FullName }
    $noticesPath = Join-Path $noticesDirectory 'ThirdPartyNotices.txt'
    $notices | Set-Content -LiteralPath $noticesPath -Encoding utf8
    Compress-Archive -Path (Join-Path $stage.FullName '*') -DestinationPath $bundle -Force
    if ($ReleaseArchive) {
        $archive = [IO.Compression.ZipFile]::OpenRead($bundle)
        try {
            $entries = @($archive.Entries.FullName)
            if ($entries.Count -ne 2 -or $exe -cnotin $entries -or 'prices.json' -cnotin $entries) {
                throw "Unexpected release ZIP entries: $($entries -join ', ')"
            }
        } finally {
            $archive.Dispose()
        }
    }

    # Run the extracted program outside the source tree, with no Python or user logs involved.
    $unpacked = Join-Path $scratch.FullName 'unpacked'
    Expand-Archive -LiteralPath $bundle -DestinationPath $unpacked
    $fixture = Join-Path $scratch.FullName 'sample.jsonl'
    @(
        '{"timestamp":"2026-01-01T00:00:00Z","type":"session_meta","payload":{"id":"test"}}'
        '{"timestamp":"2026-01-01T00:00:01Z","type":"token_usage_record","payload":{"model":"gpt-6.1-sol","response_id":"r1","usage":{"input_tokens":22767,"cached_input_tokens":14720,"output_tokens":707,"reasoning_output_tokens":663}}}'
        '{"timestamp":"2026-01-01T00:00:02Z","type":"token_usage_record","payload":{"model":"codex-auto-review","response_id":"r2","usage":{"input_tokens":500}}}'
    ) | Set-Content -LiteralPath $fixture -Encoding utf8
    $csv = Join-Path $scratch.FullName 'result.csv'
    $process = Start-Process -FilePath (Join-Path $unpacked $exe) -WorkingDirectory $unpacked -WindowStyle Hidden -Wait -PassThru -ArgumentList @('--sessions', ('"' + $fixture + '"'), '--export', ('"' + $csv + '"'))
    if ($process.ExitCode -ne 0) { throw "Smoke test failed with exit code $($process.ExitCode)" }
    $rows = @(Import-Csv -LiteralPath $csv -Encoding utf8)
    if ($rows.Count -ne 1 -or $rows[0].'模型' -ne 'gpt-6.1-sol' -or $rows[0].'API调用数' -ne '1' -or $rows[0].'输入tokens' -ne '22767') {
        throw 'Unexpected CSV from the extracted package.'
    }
    $hash = (Get-FileHash -LiteralPath $bundle -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $(Split-Path $bundle -Leaf)" | Set-Content -LiteralPath "$bundle.sha256" -Encoding ascii
    Copy-Item -LiteralPath $bundle,"$bundle.sha256" -Destination $dist.FullName -Force
    if ($ReleaseArchive) {
        Copy-Item -LiteralPath $noticesPath -Destination $dist.FullName -Force
    }
    Write-Output "Verified $(Join-Path $dist.FullName (Split-Path $bundle -Leaf)) ($hash)"
} finally {
    Pop-Location
    if ($scratch) {
        $path = (Resolve-Path -LiteralPath $scratch.FullName).Path
        if ((Split-Path $path -Parent) -eq $target -and (Split-Path $path -Leaf) -eq $scratchName -and !$scratch.LinkType) {
            Remove-Item -LiteralPath $path -Recurse -Force
        }
    }
}
