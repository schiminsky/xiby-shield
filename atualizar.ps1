# Compila e troca o Xiby Shield que está rodando, sem pedir administrador:
# o app novo sobe pela tarefa agendada (que já roda elevada) e a janela é mostrada no fim.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$rel = Join-Path $PSScriptRoot 'target\release'
$exe = Join-Path $rel 'xiby-shield.exe'
# o .exe em uso não pode ser sobrescrito, mas pode ser renomeado
if (Test-Path $exe) {
    New-Item -ItemType Directory (Join-Path $rel 'em-uso') -Force | Out-Null
    Move-Item $exe (Join-Path $rel ("em-uso\xiby-shield-{0:HHmmss}.exe" -f (Get-Date))) -Force
}
# compila com os downloads passando pelo limitador de velocidade
& (Join-Path $PSScriptRoot 'compilar.ps1')
if (-not (Test-Path $exe)) { throw 'a compilação falhou' }
try { [System.Threading.EventWaitHandle]::OpenExisting('Local\xiby-shield-sair').Set() | Out-Null } catch { }
for ($i = 0; $i -lt 20 -and (Get-Process xiby-shield -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 250 }
Start-ScheduledTask -TaskName 'Xiby Shield'
Start-Sleep -Seconds 3
try { [System.Threading.EventWaitHandle]::OpenExisting('Local\xiby-shield-mostrar').Set() | Out-Null } catch { }
Get-ChildItem (Join-Path $rel 'em-uso') -Filter *.exe | Remove-Item -ErrorAction SilentlyContinue
Write-Host 'Xiby Shield atualizado.' -ForegroundColor Green
