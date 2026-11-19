# Aunivra engineering rules

Aunivra is a real operating system, not a demo. Every change must look like it
was written by an experienced systems programmer who knows the established
conventions (Linux, the BSDs, the OSDev community, the vendor manuals) and
follows them. If a change would look out of place in a serious kernel tree, it
does not belong here.

These rules apply to every contributor and every AI tool working in this
repository. When a rule and a request conflict, ask the owner.

## 1. Follow established practice, do not invent

- Before writing hardware or boot code, use the standard technique, as described
  in the authoritative source:
  - Intel SDM / AMD APM
  - UEFI and ACPI specifications
  - VESA BIOS Extensions
  - ELF specification
  - the OSDev wiki
  - how Linux or a BSD does it
- Cite the source in a comment when the code depends on it, for example
  `/* Intel SDM Vol. 3A, 4.5: 4-level paging */`.
- Use conventional names and layout: `arch/x86_64`, `mm`, `console`, `serial`,
  `idt`, `gdt`, `fb`. Do not coin new terms for things that already have names.
- Use standard data instead of hand-made substitutes: real bitmap fonts, real
  scan-code tables, real constant values from the spec. Never hand-draw glyphs
  or make up values.

## 2. User interface and output: plain and conventional

- The console looks like a normal kernel console: a standard bitmap font, light
  grey on black, text from the top-left, scrolling at the bottom.
- No decoration unless the owner explicitly asks for it. That means:
  - no banners
  - no accent bars or boxes
  - no gradients
  - no large logo text
  - no colour schemes
  - no emoji
  - no ASCII art
- Visual style is decided by the owner only. Do not "improve" the look on your
  own initiative.
- Messages read like kernel log lines: short, factual, lower-noise.
  - Good: `Framebuffer: 1024x768, 32 bpp`
  - Bad: `FRAMEBUFFER READY`, `Kernel initialized successfully!`,
    `Welcome to Aunivra`
- Serial markers (`AUNIVRA: ...`) are for automated tests and follow the format
  in `implementation/README.md`. Do not add new marker styles.

## 3. No over-engineering

- One job, one function. Each operation is implemented in exactly one place and
  done well. Do not write several functions that do the same thing in slightly
  different ways. Extend or parameterise the existing one instead.
  - Example: one serial writer shared by the loader and the kernel, not a copy
    in each.
  - Example: one memory-map validator in `boot-protocol`, not a separate check in
    every caller.
- Before adding a function, search for one that already does the job. If two
  copies exist, merge them as part of your change.
- No layers for their own sake: no wrapper that only forwards to another
  function, no builder or trait for a single use, no "manager" or "helper"
  types.
- Write the simplest code that fully solves the problem. Less code means a
  smaller binary, fewer bugs and less to read. If a change makes the code
  longer, it must be because it does more, not because it is more elaborate.

## 4. Code

- **Small, single-purpose modules:**
  - one subsystem per file
  - no thousand-line files
  - no "utils" grab-bags
- **No speculative code:**
  - no abstractions, traits, generics or config options without a current
    user
  - no dead code
  - no commented-out code
  - no stubs that pretend to work
- **No magic numbers:** hardware constants get a named `const` with a spec
  reference.
- **Comments explain *why* and cite sources.** Do not narrate the code
  (`// loop over regions`) and do not restate the function name.
- **Every `unsafe` block has a `// SAFETY:` comment** stating the actual invariant
  that makes it sound, not "this is safe".
- **Errors are reported, never swallowed.** A failed check takes a distinct
  failure path. It must never fall through to success output.
- **Tooling:** `cargo fmt` and `cargo clippy` clean. No `#[allow]` without a
  comment explaining why.
- **Lightness is a requirement:** every byte, allocation and dependency must earn
  its place (see the budgets in `implementation/README.md`). Measure sizes when
  you change them.

## 5. Honesty

- Never claim something works unless it was built and run, and the result was
  checked. Say exactly what was tested and what was not.
- Never fake output, hard-code expected results, or weaken a test to make it
  pass.
- If something is a temporary limitation, say so in the code and in the README,
  with the reason.

## 6. Changes and commits

- One logical change at a time. Do not mix unrelated fixes, refactors and
  features.
- Commit messages follow the usual kernel style: a short imperative subject
  line, a blank line, then what changed and why.
  - Example: `x86_64: load kernel GDT and IDT before dropping identity map`
- Do not add AI attribution or co-author lines to commits.
- Before editing, check whether another tool is working on the same files. Do
  not overwrite work you did not read.

## 7. When unsure

Ask the owner rather than guessing. Pick the boring, conventional option over
the clever or novel one.
