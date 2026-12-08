# [PATCH v4 0/3] Bluetooth: hci_bcm4377: resume after ACPI S3 and ASPM

- Status: submitted
- Version: v4
- Date: 2026-12-08
- Base: bluetooth-next `37d36a7c7d90`
- Message-ID: `<20261208114537.148960-1-dev@deq.rocks>`
- Link: https://lore.kernel.org/all/20261208114537.148960-1-dev@deq.rocks/
- Previous: bluetooth-bcm4377-resume-v3
- Reviewed-by: Sven Peter on 1/3
- Acked-by: Sven Peter on 3/3, kept in v4
- Tested-by: Raymond Berger on all patches

## Mails

- `<20261208114537.148960-1-dev@deq.rocks>` [PATCH v4 0/3] Bluetooth: hci_bcm4377: resume after ACPI S3 and ASPM
- `<20261208114537.148960-2-dev@deq.rocks>` [PATCH v4 1/3] Bluetooth: hci_bcm4377: check hci_register_dev() for a negative return
- `<20261208114537.148960-3-dev@deq.rocks>` [PATCH v4 2/3] Bluetooth: hci_bcm4377: probe again after a resume through firmware
- `<20261208114537.148960-4-dev@deq.rocks>` [PATCH v4 3/3] Bluetooth: hci_bcm4377: keep ASPM off only while the firmware boots

## Recipients

To: sven@kernel.org, marcel@holtmann.org, luiz.dentz@gmail.com

Cc: j@jannau.net, neal@gompa.dev, asahi@lists.linux.dev, linux-arm-kernel@lists.infradead.org, linux-bluetooth@vger.kernel.org, linux-kernel@vger.kernel.org, Raymond Berger <ray.berger@archive.org>
