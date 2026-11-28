# AION

Greek personification of eternity and cyclical time. Intelligence beyond generations.

AION is an AI-first, voice-first x86-64 operating system written in Rust. It builds on the Aunivra kernel, whose history is merged into this repository.

## Local VM

On an x86-64 Linux host with Docker, Make, and access to `/dev/kvm`, run
`make vm-setup` to install QEMU in a local Docker image and verify KVM
acceleration. Run `make vm-check` to repeat the verification.

Boot a serial-console-compatible installer with
`make vm-run ISO=/absolute/path/to/installer.iso`. Run `make vm-run` to
boot from the persistent virtual disk after installing a guest. The VM has
2 vCPUs, 2 GiB of RAM, a sparse 32 GiB disk under `.vm/`, and no network
adapter. Press Ctrl+A then X to exit QEMU.
