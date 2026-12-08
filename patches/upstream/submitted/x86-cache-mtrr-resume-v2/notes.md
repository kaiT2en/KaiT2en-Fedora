# [PATCH v2] x86/cache: Restore AP cache state while bringing CPUs online on resume

- Status: submitted
- Version: v2
- Date: 2026-12-08
- Base: tip/master `d40169131a93`
- Message-ID: `<20261208104208.125856-1-dev@deq.rocks>`
- Link: https://lore.kernel.org/all/20261208104208.125856-1-dev@deq.rocks/
- In reply to: Dave Hansen's review of v1, `<58e11487-296b-4c95-b2e3-fbe60886a971@intel.com>`
- Previous: x86-cache-mtrr-resume-v1
- Related: Chris Paulson-Ellis, "x86/mtrr: Expedite cache init if MTRRs change on resume", https://lore.kernel.org/all/20260204-macbook-pro-mtrr-resume-fix-v1-1-25fc4326d06a@paulson-ellis.org/

## Recipients

To: tglx@kernel.org, mingo@redhat.com, bp@alien8.de, dave.hansen@linux.intel.com, x86@kernel.org

Cc: hpa@zytor.com, linux-kernel@vger.kernel.org, rafael@kernel.org, linux-pm@vger.kernel.org, lukas@wunner.de, yu.c.chen@intel.com, Juergen Gross <jgross@suse.com>, Chris Paulson-Ellis <chris@paulson-ellis.org>
