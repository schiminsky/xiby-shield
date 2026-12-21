# Cria uma tarefa agendada que abre o Xiby Shield no logon já como administrador (sem aviso do UAC).
# Rode este script uma vez, numa janela do PowerShell como administrador.
# o .exe fica do lado do script (release baixada) ou em target\release (compilado aqui)
$exe = Join-Path $PSScriptRoot 'xiby-shield.exe'
if (-not (Test-Path $exe)) { $exe = Join-Path $PSScriptRoot 'target\release\xiby-shield.exe' }
if (-not (Test-Path $exe)) { throw "Compile primeiro: .\compilar.ps1" }
$usuario = "$env:USERDOMAIN\$env:USERNAME"
# --bandeja: abre direto no ícone da bandeja, sem mostrar a janela
$acao = New-ScheduledTaskAction -Execute $exe -Argument '--bandeja' -WorkingDirectory $PSScriptRoot
$gatilho = New-ScheduledTaskTrigger -AtLogOn -User $usuario
$principal = New-ScheduledTaskPrincipal -UserId $usuario -LogonType Interactive -RunLevel Highest
$ajustes = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero)
Register-ScheduledTask -TaskName 'Xiby Shield' -Action $acao -Trigger $gatilho -Principal $principal -Settings $ajustes -Force -ErrorAction Stop | Out-Null
Write-Host "Tarefa 'Xiby Shield' criada. Para remover: Unregister-ScheduledTask -TaskName 'Xiby Shield'" -ForegroundColor Green
