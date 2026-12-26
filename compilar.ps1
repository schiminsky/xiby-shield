# Compila o Xiby Shield.
# Opcional: para limitar a velocidade dos downloads do cargo, aponte a variável de ambiente
# XIBY_PROXY_LIMITE para um proxy HTTP em Python que recebe "<porta> <MB/s>" (e XIBY_PYTHON
# para o python.exe, se não estiver no PATH). Sem elas, compila normalmente.
# -Rapido usa o perfil fast (sem LTO, compila em segundos) e gera target\fast\xiby-shield.exe.
param([double]$LimiteMB = 10, [switch]$Debug, [switch]$Rapido)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$python = if ($env:XIBY_PYTHON) { $env:XIBY_PYTHON } else { (Get-Command python -ErrorAction SilentlyContinue).Source }
$proxyPy = $env:XIBY_PROXY_LIMITE
$porta = 18081
$proxy = $null
if ($python -and $proxyPy -and (Test-Path $python) -and (Test-Path $proxyPy)) {
    $proxy = Start-Process $python -ArgumentList "`"$proxyPy`" $porta $LimiteMB" -WindowStyle Hidden -PassThru
    Start-Sleep -Milliseconds 800
    $env:CARGO_HTTP_PROXY = "http://127.0.0.1:$porta"
    $env:CARGO_HTTP_MULTIPLEXING = 'false'
    Write-Host "Downloads limitados a $LimiteMB MB/s" -ForegroundColor DarkGray
}
try {
    $cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
    if (-not (Test-Path $cargo)) { $cargo = 'cargo' }
    $perfil = if ($Debug) { 'debug' } elseif ($Rapido) { 'fast' } else { 'release' }
    if ($Debug) { & $cargo build } elseif ($Rapido) { & $cargo build --profile fast } else { & $cargo build --release }
    if ($LASTEXITCODE -ne 0) { throw "cargo falhou ($LASTEXITCODE)" }
    Write-Host "Pronto: target\$perfil\xiby-shield.exe" -ForegroundColor Green
} finally {
    if ($proxy) { Stop-Process -Id $proxy.Id -Force -ErrorAction SilentlyContinue }
}
