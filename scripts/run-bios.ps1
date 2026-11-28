param(
    [int]$MemoryMb = 32,
    [string]$Cpu = 'max',
    [switch]$Headless,
    [switch]$Build
)
$ErrorActionPreference = 'Stop'

$repo = Split-Path -Parent $PSScriptRoot
if ($Build) { & (Join-Path $PSScriptRoot 'build-bios.ps1') }
$image = Join-Path $repo 'build/aunivra-bios.img'
if (-not (Test-Path -LiteralPath $image)) { throw 'Build first with .\scripts\build-bios.ps1' }

$qemu = Get-Command qemu-system-x86_64.exe -ErrorAction SilentlyContinue
if (-not $qemu) {
    $candidate = 'C:\msys64\ucrt64\bin\qemu-system-x86_64.exe'
    if (Test-Path -LiteralPath $candidate) { $qemuPath = $candidate }
    else { throw 'QEMU not found. Install QEMU or add qemu-system-x86_64.exe to PATH.' }
} else { $qemuPath = $qemu.Source }

$qemuArgs = @(
    '-name', 'Aunivra-BIOS',
    '-machine', 'pc',
    '-cpu', $Cpu,
    '-m', "$MemoryMb",
    '-drive', "format=raw,file=$image,if=ide",
    '-boot', 'c',
    '-vga', 'std',
    '-no-reboot'
)
if ($Headless) {
    $qemuArgs += @('-serial', 'stdio', '-display', 'none')
    & $qemuPath @qemuArgs
    exit $LASTEXITCODE
} else {
    $serialLog = Join-Path $repo 'build/bios-serial.log'
    Remove-Item -LiteralPath $serialLog -Force -ErrorAction SilentlyContinue
    $qemuArgs += @('-serial', "file:$serialLog", '-display', 'gtk,zoom-to-fit=on')
    $process = Start-Process -FilePath $qemuPath -ArgumentList $qemuArgs -PassThru
    "Started Aunivra BIOS VM (PID $($process.Id)); serial log: $serialLog"
}
