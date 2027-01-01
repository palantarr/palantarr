<#
.SYNOPSIS
    Benchmarks palantarr in-process (Wasm) mode vs distributed (separate plugin processes) mode.
.DESCRIPTION
    Builds release binaries + WASI 0.2 demo plugin components, starts each mode on
    ephemeral localhost ports, and reports startup latency, total memory (RSS / WorkingSet),
    process count, and /api/v1/library/page p50/p95 latency.
#>
param(
    [int]$Requests = 50,
    [switch]$SkipBuild,
    [switch]$DockerImages
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
Push-Location $root

function Percentile([double[]]$values, [double]$p) {
    $sorted = $values | Sort-Object
    $idx = [math]::Ceiling(($p / 100.0) * $sorted.Count) - 1
    if ($idx -lt 0) { $idx = 0 }
    if ($idx -ge $sorted.Count) { $idx = $sorted.Count - 1 }
    return [math]::Round($sorted[$idx], 2)
}

function Wait-PluginsReady([string]$uiBase, [int]$expectedCount, [int]$timeoutSec = 30) {
    $deadline = (Get-Date).AddSeconds($timeoutSec)
    while ((Get-Date) -lt $deadline) {
        try {
            $plugins = Invoke-RestMethod "$uiBase/api/v1/plugins" -TimeoutSec 2
            $demos = @($plugins | Where-Object { $_.id -like 'demo-*' })
            if ($demos.Count -ge $expectedCount) { return $true }
        } catch {}
        Start-Sleep -Milliseconds 100
    }
    return $false
}

function Measure-Library([string]$uiBase, [int]$count) {
    $times = @()
    # Warmup
    $null = Invoke-RestMethod "$uiBase/api/v1/library/page"
    for ($i = 0; $i -lt $count; $i++) {
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        $null = Invoke-RestMethod "$uiBase/api/v1/library/page"
        $sw.Stop()
        $times += $sw.Elapsed.TotalMilliseconds
    }
    return @{
        p50 = Percentile $times 50
        p95 = Percentile $times 95
    }
}

try {
    if (-not $SkipBuild) {
        Write-Host 'Building release binaries and WASI P2 demo plugins...' -ForegroundColor Cyan
        cargo build --release -p palantarr-server -p palantarr-plugin-demo-books -p palantarr-plugin-demo-manga-comics
        if ($LASTEXITCODE -ne 0) { throw 'lean build failed' }
        Copy-Item target\release\palantarr-server.exe target\release\palantarr-server-lean.exe -Force

        cargo build --release -p palantarr-server --features plugin-host
        if ($LASTEXITCODE -ne 0) { throw 'wasm host build failed' }
        Copy-Item target\release\palantarr-server.exe target\release\palantarr-server-wasm.exe -Force

        cargo build --release --target wasm32-wasip2 --lib -p palantarr-plugin-demo-books -p palantarr-plugin-demo-manga-comics
        if ($LASTEXITCODE -ne 0) { throw 'wasm plugin build failed' }
    }

    $booksWasm = (Resolve-Path 'target\wasm32-wasip2\release\palantarr_plugin_demo_books.wasm').Path.Replace('\', '/')
    $mangaWasm = (Resolve-Path 'target\wasm32-wasip2\release\palantarr_plugin_demo_manga_comics.wasm').Path.Replace('\', '/')

    # --- 1. In-process mode ---
    Write-Host "`nMeasuring in-process mode (palantarr-server-wasm + 2 WASI plugins)..." -ForegroundColor Cyan
    $env:PORT = '18080'
    $env:PLUGIN_PORT = '18081'
    $env:PALANTARR_PLUGIN_HOST = 'true'
    $env:PALANTARR_PLUGINS = "demo-books=file:///$booksWasm,demo-manga-comics=file:///$mangaWasm"

    $swIn = [System.Diagnostics.Stopwatch]::StartNew()
    $pWasm = Start-Process -FilePath 'target\release\palantarr-server-wasm.exe' -PassThru -NoNewWindow
    try {
        if (-not (Wait-PluginsReady 'http://127.0.0.1:18080' 2 30)) { throw 'in-process plugins did not become ready' }
        $swIn.Stop()
        $inLat = Measure-Library 'http://127.0.0.1:18080' $Requests
        $pWasm.Refresh()
        $inMemMb = [math]::Round($pWasm.WorkingSet64 / 1MB, 1)
    } finally {
        if ($pWasm -and -not $pWasm.HasExited) { Stop-Process -Id $pWasm.Id -Force }
    }

    # --- 2. Distributed mode ---
    Write-Host "`nMeasuring distributed mode (lean server + 2 standalone plugin processes)..." -ForegroundColor Cyan
    Remove-Item Env:\PALANTARR_PLUGIN_HOST -ErrorAction SilentlyContinue
    Remove-Item Env:\PALANTARR_PLUGINS -ErrorAction SilentlyContinue
    $env:PORT = '18090'
    $env:PLUGIN_PORT = '18091'

    $swDist = [System.Diagnostics.Stopwatch]::StartNew()
    $pServer = Start-Process -FilePath 'target\release\palantarr-server-lean.exe' -PassThru -NoNewWindow
    $procs = @($pServer)
    try {
        $env:PALANTARR_SERVER_URL = 'http://127.0.0.1:18091'
        $env:PORT = '18092'
        $env:PALANTARR_PLUGIN_URL = 'http://127.0.0.1:18092'
        $pBooks = Start-Process -FilePath 'target\release\palantarr-plugin-demo-books.exe' -PassThru -NoNewWindow
        $procs += $pBooks

        $env:PORT = '18093'
        $env:PALANTARR_PLUGIN_URL = 'http://127.0.0.1:18093'
        $pManga = Start-Process -FilePath 'target\release\palantarr-plugin-demo-manga-comics.exe' -PassThru -NoNewWindow
        $procs += $pManga

        if (-not (Wait-PluginsReady 'http://127.0.0.1:18090' 2 30)) { throw 'distributed plugins did not become ready' }
        $swDist.Stop()
        $distLat = Measure-Library 'http://127.0.0.1:18090' $Requests
        $distMemBytes = 0
        foreach ($pr in $procs) { $pr.Refresh(); $distMemBytes += $pr.WorkingSet64 }
        $distMemMb = [math]::Round($distMemBytes / 1MB, 1)
    } finally {
        foreach ($pr in $procs) {
            if ($pr -and -not $pr.HasExited) { Stop-Process -Id $pr.Id -Force }
        }
    }

    Write-Host "`n=== Results ($Requests requests to /api/v1/library/page) ===" -ForegroundColor Green
    @(
        [PSCustomObject]@{ Mode = 'In-process (Wasm)'; Processes = 1; ColdStartMs = [math]::Round($swIn.Elapsed.TotalMilliseconds, 0); MemoryMB = $inMemMb; LibraryP50Ms = $inLat.p50; LibraryP95Ms = $inLat.p95 }
        [PSCustomObject]@{ Mode = 'Distributed (HTTP)'; Processes = 3; ColdStartMs = [math]::Round($swDist.Elapsed.TotalMilliseconds, 0); MemoryMB = $distMemMb; LibraryP50Ms = $distLat.p50; LibraryP95Ms = $distLat.p95 }
    ) | Format-Table -AutoSize

    if ($DockerImages) {
        Write-Host '=== Docker image sizes ===' -ForegroundColor Green
        docker images --format 'table {{.Repository}}:{{.Tag}}\t{{.Size}}' | Select-String 'palantarr-'
    }
} finally {
    Pop-Location
}
