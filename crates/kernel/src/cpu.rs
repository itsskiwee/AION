//! CPU feature detection and floating point/vector state initialization.

use core::arch::x86_64::{
    __m256, _mm256_fmadd_ps, _mm256_loadu_ps, _mm256_setzero_ps, _mm256_storeu_ps,
};

#[derive(Clone, Copy)]
struct Features {
    sse42: bool,
    xsave: bool,
    avx2: bool,
    fma: bool,
}

static mut FEATURES: Features = Features {
    sse42: false,
    xsave: false,
    avx2: false,
    fma: false,
};

/// Initialize the x86 floating point and vector state and run a small check.
pub fn init() {
    let leaf1 = cpuid(1, 0);
    let sse42 = leaf1.2 & (1 << 20) != 0;
    let has_xsave = leaf1.2 & (1 << 26) != 0;
    let has_avx = leaf1.2 & (1 << 28) != 0;
    let fma = leaf1.2 & (1 << 12) != 0;
    let max_leaf = cpuid(0, 0).0;
    let avx2 = max_leaf >= 7 && cpuid(7, 0).1 & (1 << 5) != 0;

    // Clear CR0.EM and set CR0.MP; enable SSE exceptions and state saving.
    unsafe {
        let mut cr0: u64;
        core::arch::asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack, preserves_flags));
        cr0 = (cr0 & !(1 << 2)) | (1 << 1);
        core::arch::asm!("mov cr0, {}", in(reg) cr0, options(nomem, nostack, preserves_flags));

        let mut cr4: u64;
        core::arch::asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack, preserves_flags));
        cr4 |= (1 << 9) | (1 << 10); // OSFXSR | OSXMMEXCPT
        let enable_avx = has_xsave && has_avx;
        if enable_avx {
            cr4 |= 1 << 18; // OSXSAVE
        }
        core::arch::asm!("mov cr4, {}", in(reg) cr4, options(nomem, nostack, preserves_flags));

        if enable_avx {
            // XCR0 enables x87, SSE, and AVX state components.
            core::arch::asm!("xsetbv", in("ecx") 0u32, in("eax") 0b111u32, in("edx") 0u32,
                options(nostack, preserves_flags));
        }
    }

    let os_avx = has_xsave && has_avx;
    // Only report AVX2/FMA as usable when the OS has enabled AVX state.
    let features = Features {
        sse42,
        xsave: os_avx,
        avx2: avx2 && os_avx,
        fma: fma && os_avx,
    };
    // SAFETY: initialized once during single-threaded boot before other CPUs start.
    unsafe {
        FEATURES = features;
    }

    let passed = if features.avx2 && features.fma {
        let a = [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
        let b = [8.0f32, 7.0, 6.0, 5.0, 4.0, 3.0, 2.0, 1.0];
        (unsafe { dot(&a, &b) } - 120.0).abs() < 0.001
    } else {
        let a = [1.0f32, 2.0, 3.0];
        let b = [4.0f32, 5.0, 6.0];
        (dot_scalar(&a, &b) - 32.0).abs() < 0.001
    };

    let mut out = crate::SerialWriter;
    let _ = core::fmt::write(
        &mut out,
        format_args!(
            "AION: SIMD sse42={} avx2={} fma={} xsave={} selftest={}",
            bit(features.sse42),
            bit(features.avx2),
            bit(features.fma),
            bit(features.xsave),
            if passed { "ok" } else { "failed" }
        ),
    );
    if !features.sse42 || !features.avx2 || !features.fma || !features.xsave {
        crate::serial_write(" missing=");
        if !features.sse42 {
            crate::serial_write("sse42 ");
        }
        if !features.xsave {
            crate::serial_write("xsave ");
        }
        if !features.avx2 {
            crate::serial_write("avx2 ");
        }
        if !features.fma {
            crate::serial_write("fma ");
        }
    }
    crate::serial_write("\n");
    if !passed {
        panic!("SIMD self-test failed");
    }
}

/// Set PAT entry 4 to write combining for framebuffer PTEs using the PAT bit.
pub fn enable_framebuffer_wc() -> bool {
    if cpuid(1, 0).3 & (1 << 16) == 0 {
        return false;
    }
    let mut low: u32;
    let mut high: u32;
    // SAFETY: PAT is advertised by CPUID and the kernel owns the CPU state.
    unsafe {
        core::arch::asm!("rdmsr", in("ecx") 0x277u32, out("eax") low, out("edx") high, options(nomem, nostack));
        let pat = (u64::from(high) << 32) | u64::from(low);
        let pat = (pat & !(0xffu64 << 32)) | (1u64 << 32); // PAT type 1 = WC.
        low = pat as u32;
        high = (pat >> 32) as u32;
        core::arch::asm!("wrmsr", in("ecx") 0x277u32, in("eax") low, in("edx") high, options(nomem, nostack));
    }
    true
}

/// Returns whether AVX2 is both supported by the CPU and enabled by the OS.
pub fn has_avx2() -> bool {
    // SAFETY: FEATURES is written once before the kernel starts consuming it.
    unsafe { FEATURES.avx2 }
}

#[inline]
fn bit(value: bool) -> u8 {
    if value { 1 } else { 0 }
}

#[inline]
fn cpuid(leaf: u32, subleaf: u32) -> (u32, u32, u32, u32) {
    // CPUID is available in x86-64.
    let result = core::arch::x86_64::__cpuid_count(leaf, subleaf);
    (result.eax, result.ebx, result.ecx, result.edx)
}

fn dot_scalar(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

/// AVX2/FMA implementation used only after the runtime feature checks.
#[target_feature(enable = "avx2,fma")]
unsafe fn dot(a: &[f32], b: &[f32]) -> f32 {
    let len = a.len().min(b.len());
    let mut i = 0;
    let mut sum: __m256 = _mm256_setzero_ps();
    while i + 8 <= len {
        // SAFETY: i + 8 <= len, and unaligned loads accept any f32 alignment.
        let av = unsafe { _mm256_loadu_ps(a.as_ptr().add(i)) };
        let bv = unsafe { _mm256_loadu_ps(b.as_ptr().add(i)) };
        sum = _mm256_fmadd_ps(av, bv, sum);
        i += 8;
    }
    let mut lanes = [0.0f32; 8];
    // SAFETY: lanes has space for all eight vector elements.
    unsafe {
        _mm256_storeu_ps(lanes.as_mut_ptr(), sum);
    }
    let mut total = lanes.iter().sum::<f32>();
    while i < len {
        total += a[i] * b[i];
        i += 1;
    }
    total
}
