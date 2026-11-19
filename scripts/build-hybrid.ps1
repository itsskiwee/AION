param([switch]$TestException, [switch]$TestExceptionError, [switch]$TestDoubleFault, [switch]$TestUnexpectedIrq, [switch]$TestInput, [switch]$TestGraphics, [switch]$TestAllocator)
$ErrorActionPreference = 'Stop'

$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo

& (Join-Path $PSScriptRoot 'build-bios.ps1') -TestException:$TestException -TestExceptionError:$TestExceptionError -TestInput:$TestInput -TestDoubleFault:$TestDoubleFault -TestUnexpectedIrq:$TestUnexpectedIrq -TestGraphics:$TestGraphics -TestAllocator:$TestAllocator
if ($LASTEXITCODE -ne 0) { throw 'BIOS build failed.' }

& (Join-Path $PSScriptRoot 'build.ps1') -TestException:$TestException -TestExceptionError:$TestExceptionError -TestInput:$TestInput -TestDoubleFault:$TestDoubleFault -TestUnexpectedIrq:$TestUnexpectedIrq -TestGraphics:$TestGraphics -TestAllocator:$TestAllocator
if ($LASTEXITCODE -ne 0) { throw 'UEFI build failed.' }

$image = Join-Path $repo 'build/aunivra-hybrid.img'
if ($TestException) { $image = Join-Path $repo 'build/aunivra-hybrid-exception.img' }
if ($TestExceptionError) { $image = Join-Path $repo 'build/aunivra-hybrid-exception-error.img' }
if ($TestDoubleFault) { $image = Join-Path $repo 'build/aunivra-hybrid-double-fault.img' }
if ($TestUnexpectedIrq) { $image = Join-Path $repo 'build/aunivra-hybrid-unexpected-irq.img' }
if ($TestInput) { $image = Join-Path $repo 'build/aunivra-hybrid-input.img' }
if ($TestGraphics) { $image = Join-Path $repo 'build/aunivra-hybrid-graphics.img' }
if ($TestAllocator) { $image = Join-Path $repo 'build/aunivra-hybrid-allocator.img' }
python scripts/pack-hybrid.py `
    --loader target/x86_64-unknown-none/release/aunivra-loader-bios `
    --kernel64 target/x86_64-unknown-none/release/aunivra-kernel `
    --kernel32 target/i686-aunivra/release/aunivra-kernel `
    --uefi-loader target/x86_64-unknown-uefi/release/aunivra-loader-uefi.efi `
    --kernel-elf target/x86_64-unknown-none/release/aunivra-kernel `
    --output $image
if ($LASTEXITCODE -ne 0) { throw 'Hybrid disk image packing failed.' }

Get-Item -LiteralPath $image | ForEach-Object {
    '{0,8} bytes  {1}' -f $_.Length, $_.FullName
}
