TARGET := x86_64-unknown-uefi
PROFILE := debug
CARGO_FLAGS :=

ifeq ($(RELEASE),1)
    PROFILE := release
    CARGO_FLAGS := --release
endif

EFI := target/$(TARGET)/$(PROFILE)/sentinel.efi
BOOT := disk/EFI/BOOT/BOOTX64.EFI

QEMU := qemu-system-x86_64
OVMF := OVMF.fd

.PHONY: all build run clean

all: build

build:
	cargo build $(CARGO_FLAGS)
	mkdir -p disk/EFI/BOOT
	cp $(EFI) $(BOOT)

run: build
	$(QEMU) \
		-machine q35 \
		-cpu max \
		-m 6G \
		-smp 4 \
		-bios $(OVMF) \
		-drive format=raw,file=fat:rw:disk \
		-serial stdio \
		-net none \
		-no-reboot \
		-no-shutdown

clean:
	cargo clean
	rm -f $(BOOT)