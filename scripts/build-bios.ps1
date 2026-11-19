param([switch]$TestException, [switch]$TestExceptionError, [switch]$TestDoubleFault, [switch]$TestUnexpectedIrq, [ValidateSet('exact', 'overflow')] [string]$TestE820, [switch]$TestInput, [switch]$TestGraphics, [switch]$TestAllocator)
$ErrorActionPreference = 'Stop'

$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo

$kernelFeatures = @()
if ($TestException) { $kernelFeatures = @('--features', 'test-exception') }
if ($TestExceptionError) { $kernelFeatures += @('--features', 'test-exception-error') }
if ($TestDoubleFault) { $kernelFeatures += @('--features', 'test-double-fault') }
if ($TestUnexpectedIrq) { $kernelFeatures += @('--features', 'test-unexpected-irq') }
if ($TestInput) { $kernelFeatures += @('--features', 'test-input') }
if ($TestGraphics) { $kernelFeatures += @('--features', 'test-graphics') }
if ($TestAllocator) { $kernelFeatures += @('--features', 'test-allocator') }
cargo rustc @kernelFeatures --release -p aunivra-kernel --target x86_64-unknown-none -- -C relocation-model=static -C link-arg=-Tcrates/kernel/linker.ld
if ($LASTEXITCODE -ne 0) { throw 'Kernel build failed.' }

$nightly = 'nightly-2026-11-17-x86_64-pc-windows-gnu'
$nightlyArg = "+$nightly"
rustup run $nightly rustc --version *> $null
if ($LASTEXITCODE -ne 0) {
    throw "Install the pinned i686 build toolchain with: rustup toolchain install $nightly --profile minimal --component rust-src"
}
$rustComponents = rustup component list --installed --toolchain $nightly
if (-not ($rustComponents -contains 'rust-src')) {
    throw "Install Rust source for the pinned i686 toolchain with: rustup component add rust-src --toolchain $nightly"
}

$previousRustFlags = $env:RUSTFLAGS
try {
    $env:RUSTFLAGS = '-C relocation-model=static -C link-arg=-Tcrates/kernel/linker32.ld'
    cargo $nightlyArg build @kernelFeatures -Zjson-target-spec '-Zbuild-std=core,compiler_builtins' -Zbuild-std-features=compiler-builtins-mem --release -p aunivra-kernel --target targets/i686-aunivra.json
    if ($LASTEXITCODE -ne 0) { throw 'i686 kernel build failed.' }

    $env:RUSTFLAGS = '-C relocation-model=static -C link-arg=-Tcrates/loader-bios/linker.ld'
    $loaderFeatures = @()
    if ($TestE820) { $loaderFeatures = @('--features', "test-e820-$TestE820") }
    cargo build @loaderFeatures --release -p aunivra-loader-bios --target x86_64-unknown-none
    if ($LASTEXITCODE -ne 0) { throw 'BIOS loader build failed.' }
} finally {
    if ($null -eq $previousRustFlags) { Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue }
    else { $env:RUSTFLAGS = $previousRustFlags }
}

$image = Join-Path $repo 'build/aunivra-bios.img'
if ($TestException) { $image = Join-Path $repo 'build/aunivra-bios-exception.img' }
if ($TestExceptionError) { $image = Join-Path $repo 'build/aunivra-bios-exception-error.img' }
if ($TestDoubleFault) { $image = Join-Path $repo 'build/aunivra-bios-double-fault.img' }
if ($TestUnexpectedIrq) { $image = Join-Path $repo 'build/aunivra-bios-unexpected-irq.img' }
if ($TestInput) { $image = Join-Path $repo 'build/aunivra-bios-input.img' }
if ($TestE820) { $image = Join-Path $repo "build/aunivra-bios-e820-$TestE820.img" }
python scripts/pack-bios.py `
    --loader target/x86_64-unknown-none/release/aunivra-loader-bios `
    --kernel64 target/x86_64-unknown-none/release/aunivra-kernel `
    --kernel32 target/i686-aunivra/release/aunivra-kernel `
    --output $image
if ($LASTEXITCODE -ne 0) { throw 'BIOS disk image packing failed.' }

Get-Item -LiteralPath $image | ForEach-Object {
    '{0,8} bytes  {1}' -f $_.Length, $_.FullName
}
