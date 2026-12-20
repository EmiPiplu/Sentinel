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

QEMU_IMG ?= qemu-img

TEST_DISKS := test-disks

NVME_DISK := $(TEST_DISKS)/nvme.qcow2
USB_DISK := $(TEST_DISKS)/usb.img

$(NVME_DISK):
	mkdir -p $(TEST_DISKS)
	$(QEMU_IMG) create -f qcow2 $@ 2G

$(USB_DISK):
	mkdir -p $(TEST_DISKS)
	$(QEMU_IMG) create -f raw $@ 128M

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

.PHONY: run-hardware

run-hardware: build $(NVME_DISK) $(USB_DISK)
	$(QEMU) \
		-machine q35 \
		-cpu max \
		-m 6G \
		-smp 4 \
		-bios $(OVMF) \
		-drive format=raw,file=fat:rw:disk \
		-serial stdio \
		-device pcie-root-port,id=rp_nvme,bus=pcie.0,addr=0x5,chassis=1,slot=5 \
		-device pcie-root-port,id=rp_usb,bus=pcie.0,addr=0x6,chassis=2,slot=6 \
		-device pcie-root-port,id=rp_net,bus=pcie.0,addr=0x7,chassis=3,slot=7 \
		-drive file=$(NVME_DISK),format=qcow2,if=none,id=nvme0 \
		-device nvme,drive=nvme0,serial=SISYPHUS-NVME,bus=rp_nvme \
		-device qemu-xhci,id=xhci,bus=rp_usb \
		-device usb-kbd,bus=xhci.0 \
		-device usb-mouse,bus=xhci.0 \
		-drive file=$(USB_DISK),format=raw,if=none,id=usbdisk \
		-device usb-storage,drive=usbdisk,bus=xhci.0 \
		-netdev user,id=net0,restrict=on \
		-device e1000e,netdev=net0,bus=rp_net \
		-audiodev none,id=audio0 \
		-device ich9-intel-hda,id=hda \
		-device hda-duplex,bus=hda.0,audiodev=audio0 \
		-no-reboot \
		-no-shutdown