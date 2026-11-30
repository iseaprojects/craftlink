# Autoriza CraftLink en el Firewall de Windows (ejecutar como administrador).
# Se eleva solo: acepta el aviso de UAC.

$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot 'craftlink.exe'

$identity  = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = New-Object Security.Principal.WindowsPrincipal($identity)
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Write-Host "Pidiendo permisos de administrador..." -ForegroundColor Yellow
    Start-Process -FilePath "powershell.exe" `
        -ArgumentList "-NoProfile","-ExecutionPolicy","Bypass","-File","`"$PSCommandPath`"" `
        -Verb RunAs
    exit
}

if (-not (Test-Path $exe)) {
    Write-Host "No encuentro craftlink.exe junto a este script." -ForegroundColor Red
    Read-Host "Enter para cerrar"; exit 1
}

# Quitar políticas que grisán la interfaz del firewall.
foreach ($key in @(
    'HKLM:\SOFTWARE\Policies\Microsoft\WindowsFirewall',
    'HKLM:\SOFTWARE\Policies\Microsoft\Windows Defender Security Center')) {
    if (Test-Path $key) { Remove-Item $key -Recurse -Force; Write-Host "Política eliminada: $key" }
}

# Estado estándar del firewall (no se desactiva).
netsh advfirewall set allprofiles state on | Out-Null
netsh advfirewall set allprofiles firewallpolicy blockinbound,allowoutbound | Out-Null

Remove-NetFirewallRule -DisplayName 'CraftLink*' -ErrorAction SilentlyContinue
New-NetFirewallRule -DisplayName 'CraftLink (entrada)'  -Direction Inbound  -Program $exe -Action Allow -Profile Any -Protocol Any | Out-Null
New-NetFirewallRule -DisplayName 'CraftLink (salida)'   -Direction Outbound -Program $exe -Action Allow -Profile Any -Protocol Any | Out-Null
New-NetFirewallRule -DisplayName 'CraftLink - Minecraft LAN (UDP 4445)' -Direction Inbound -Protocol UDP -LocalPort 4445 -Action Allow -Profile Any | Out-Null

Write-Host ""
Write-Host "Listo. Reglas activas:" -ForegroundColor Green
Get-NetFirewallRule -DisplayName 'CraftLink*' |
    Select-Object DisplayName, Enabled, Direction, Action |
    Format-Table -AutoSize

Read-Host "Enter para cerrar"
