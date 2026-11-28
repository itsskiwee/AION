param(
    [ValidateSet('whpx', 'kvm', 'tcg')] [string]$Accel = 'whpx',
    [switch]$Headless,
    [int]$Timeout = 0,
    [ValidateSet('virtio', 'e1000', 'e1000e', 'none')] [string]$Nic = 'virtio',
    [switch]$NoAudio,
    [string]$Memory = '4G'
)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)
$xtaskArgs = @('xtask', 'run', '--accel', $Accel, '--nic', $Nic, '--memory', $Memory)
if ($Headless) { $xtaskArgs += '--headless' }
if ($Timeout -gt 0) { $xtaskArgs += @('--timeout', "$Timeout") }
if ($NoAudio) { $xtaskArgs += '--no-audio' }
cargo @xtaskArgs
exit $LASTEXITCODE
