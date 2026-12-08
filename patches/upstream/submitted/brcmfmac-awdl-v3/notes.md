# [PATCH wireless-next v3 0/6] wifi: brcmfmac: AWDL for AirDrop on Apple T2 Macs

- Status: superseded by brcmfmac-awdl-v4
- Version: v3
- Date: 2026-11-27
- Base: wireless-next `18d0bedbb5f0`
- Message-ID: `<20261127124104.233236-1-dev@deq.rocks>`
- Link: https://lore.kernel.org/all/20261127124104.233236-1-dev@deq.rocks/
- Previous: brcmfmac-awdl-v2
- Acked-by: Arend van Spriel on 1/6, 2/6, 4/6 and 6/6

## Mails

- `<20261127124104.233236-1-dev@deq.rocks>` [PATCH wireless-next v3 0/6] wifi: brcmfmac: AWDL for AirDrop on Apple T2 Macs
- `<20261127124104.233236-2-dev@deq.rocks>` [PATCH wireless-next v3 1/6] wifi: brcmfmac: move the interface_create definitions to fwil_types.h
- `<20261127124104.233236-3-dev@deq.rocks>` [PATCH wireless-next v3 2/6] wifi: brcmfmac: detect AWDL support of the firmware
- `<20261127124104.233236-4-dev@deq.rocks>` [PATCH wireless-next v3 3/6] wifi: brcmfmac: create and remove the AWDL interface
- `<20261127124104.233236-5-dev@deq.rocks>` [PATCH wireless-next v3 4/6] wifi: brcmfmac: add the AWDL data path
- `<20261127124104.233236-6-dev@deq.rocks>` [PATCH wireless-next v3 5/6] wifi: brcmfmac: add vendor commands for AWDL
- `<20261127124104.233236-7-dev@deq.rocks>` [PATCH wireless-next v3 6/6] wifi: brcmfmac: pass AWDL frames and role changes to user space
- `<20261129153819.1017394-1-arend.vanspriel@broadcom.com>` Arend on 3/6, no new create while an abandoned interface event can still arrive
- `<20261129153819.1017394-2-arend.vanspriel@broadcom.com>` Arend on 5/6, Acked-by for v4, possible duplicate AWDL_STOPPED after an unsolicited removal

## Recipients

To: arend.vanspriel@broadcom.com

Cc: linux-wireless@vger.kernel.org, brcm80211@lists.linux.dev, brcm80211-dev-list.pdl@broadcom.com, linux-kernel@vger.kernel.org, Sasha Finkelstein <k@chaosmail.tech>, Sven Peter <sven@kernel.org>, Janne Grunau <j@jannau.net>, Aditya Garg <aditya.garg@linux.dev>, Andre Eikmeyer <dev@deq.rocks>, Yossef Osman <Yossef.Osman@proton.me> (patches only)
