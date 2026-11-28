VM_IMAGE := aion-qemu:local

.PHONY: vm-setup vm-check

vm-setup:
	docker build --tag $(VM_IMAGE) tools/vm
	$(MAKE) vm-check

vm-check:
	@output=$$(printf '%s\n' '{"execute":"qmp_capabilities"}' '{"execute":"query-kvm"}' '{"execute":"quit"}' | \
		docker run --rm -i --device /dev/kvm --network none $(VM_IMAGE) \
		-machine q35,accel=kvm -m 256 -nodefaults -display none -nic none -S -qmp stdio) && \
		printf '%s\n' "$$output" && \
		printf '%s\n' "$$output" | grep -E '"enabled"[[:space:]]*:[[:space:]]*true'

.PHONY: vm-run
vm-run:
	@tools/vm/run
