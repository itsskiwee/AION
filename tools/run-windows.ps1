# Build AION and boot it under QEMU + OVMF on Windows.
#
#   powershell -ExecutionPolicy Bypass -File tools\run-windows.ps1
#   powershell -ExecutionPolicy Bypass -File tools\run-windows.ps1 -Accel tcg -NoAudio
#
# Needs: rustup (the pinned toolchain installs itself), Python 3 on PATH (temporary, for
# INIT.ELF until xtask replaces it), and QEMU for Windows (qemu.weilnetz.de, or MSYS2:
# pacman -S mingw-w64-ucrt-x86_64-qemu). Serial output, where every kernel line starts
# with "AION: ", prints to this console and to build\serial.log.
# G2 BOOT will replace this with `cargo xtask run`.
param(
    [ValidateSet('whpx', 'tcg')] [string]$Accel = 'whpx',
    [switch]$NoAudio,
    [switch]$NoNet,
    [string]$Memory = '4G',
    [string]$Qemu = ''
)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)

function Find-Qemu {
    if ($Qemu) { return $Qemu }
    $cmd = Get-Command qemu-system-x86_64 -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    foreach ($p in @('C:\Program Files\qemu\qemu-system-x86_64.exe',
                     'C:\msys64\ucrt64\bin\qemu-system-x86_64.exe',
                     'C:\msys64\mingw64\bin\qemu-system-x86_64.exe')) {
        if (Test-Path -LiteralPath $p) { return $p }
    }
    throw 'qemu-system-x86_64 not found. Install QEMU for Windows or pass -Qemu <path>.'
}

$qemuExe = Find-Qemu
$qemuDir = Split-Path -Parent $qemuExe
$ovmf = @("$qemuDir\share\edk2-x86_64-code.fd", "$qemuDir\..\share\qemu\edk2-x86_64-code.fd",
          "$env:AION_OVMF_CODE") | Where-Object { $_ -and (Test-Path -LiteralPath $_) } | Select-Object -First 1
if (-not $ovmf) { throw "OVMF (edk2-x86_64-code.fd) not found next to QEMU. Set `$env:AION_OVMF_CODE." }

cargo build --release -p aion-kernel --target x86_64-unknown-none
if ($LASTEXITCODE -ne 0) { throw 'Kernel build failed.' }
cargo build --release -p aion-loader-uefi --target x86_64-unknown-uefi
if ($LASTEXITCODE -ne 0) { throw 'UEFI loader build failed.' }

$esp = 'build\esp'
if (Test-Path $esp) { Remove-Item -Recurse -Force $esp }
New-Item -ItemType Directory -Force "$esp\EFI\BOOT", "$esp\AION" | Out-Null
Copy-Item target\x86_64-unknown-uefi\release\aion-loader-uefi.efi "$esp\EFI\BOOT\BOOTX64.EFI"
Copy-Item target\x86_64-unknown-none\release\aion-kernel "$esp\AION\KERNEL64.ELF"
python tools\legacy\make-user-elf.py --output "$esp\AION\INIT.ELF" | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'INIT.ELF generation failed (is Python 3 on PATH?).' }
if (Test-Path build\modules) { Copy-Item -Recurse build\modules\* "$esp\AION\" }

$accelArg = if ($Accel -eq 'whpx') { 'whpx,kernel-irqchip=off' } else { 'tcg' }
$qargs = @('-machine', 'q35', '-accel', $accelArg, '-cpu', 'max', '-smp', '4', '-m', $Memory, '-no-reboot',
          '-drive', "if=pflash,format=raw,readonly=on,file=$ovmf",
          # Relative path on purpose: a drive-letter colon confuses QEMU's fat: syntax.
          '-drive', 'format=raw,file=fat:rw:build/esp',
          '-serial', 'stdio', '-device', 'isa-debug-exit,iobase=0xf4,iosize=0x04')
if (-not $NoNet) {
    # MCP server for VoiceOS: http://localhost:7777/mcp
    $qargs += @('-netdev', 'user,id=n0,hostfwd=tcp::7777-:7777', '-device', 'virtio-net-pci,netdev=n0')
}
# COM2 = AION's MCP channel for VoiceOS (aion-voiceos-bridge --serial 127.0.0.1:7778).
$qargs += @('-chardev', 'socket,id=mcp,host=127.0.0.1,port=7778,server=on,wait=off', '-device', 'isa-serial,chardev=mcp')
if (-not $NoAudio) {
    $qargs += @('-audiodev', 'dsound,id=a0', '-device', 'intel-hda', '-device', 'hda-duplex,audiodev=a0')
}

Write-Host "QEMU: $qemuExe  accel=$Accel  OVMF: $ovmf"
& $qemuExe @qargs 2>&1 | Tee-Object -FilePath build\serial.log
if ($Accel -eq 'whpx' -and $LASTEXITCODE -ne 0) {
    Write-Host 'WHPX failed? Enable "Windows Hypervisor Platform" in Windows Features, or rerun with -Accel tcg.'
}
