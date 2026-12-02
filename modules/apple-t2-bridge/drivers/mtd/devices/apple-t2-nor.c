// SPDX-License-Identifier: GPL-2.0 OR MIT
/*
 * Apple T2 effaceable NOR storage
 *
 * The T2 provides the effaceable storage of macOS as a NOR flash made of
 * equally sized regions. The host sends one command at a time on the
 * OSXEffaceableMessageQueue and gets the reply on the
 * gOSEffaceableMessageQueue. Command and reply start with a 4 KiB header,
 * write data follows the command header and read data the reply header.
 *
 * Copyright (C) 2026 Atharva Tiwari <atharvatiwarilinuxdev@gmail.com>
 * Copyright (C) 2026 André Eikmeyer <andre.eikmeyer@kait2en.org>
 */

#include <linux/apple-t2-bridge.h>
#include <linux/auxiliary_bus.h>
#include <linux/cleanup.h>
#include <linux/completion.h>
#include <linux/dma-mapping.h>
#include <linux/math64.h>
#include <linux/module.h>
#include <linux/mtd/mtd.h>
#include <linux/mutex.h>
#include <linux/sizes.h>
#include <linux/wait.h>

#define T2NOR_HDR_SIZE		SZ_4K
#define T2NOR_BUF_SIZE		SZ_16K
#define T2NOR_MAX_DATA		(T2NOR_BUF_SIZE - T2NOR_HDR_SIZE)
#define T2NOR_SQ_LEN		4
#define T2NOR_TIMEOUT_MS	2000
#define T2NOR_PROTO_VERSION	1

enum t2nor_op {
	T2NOR_OP_EXCHANGE_PROTO	= 0,
	T2NOR_OP_REGION_COUNT	= 2,
	T2NOR_OP_REGION_SIZE	= 3,
	T2NOR_OP_READ		= 4,
	T2NOR_OP_WRITE		= 5,
	T2NOR_OP_ERASE		= 6,
};

/* The T2 rejects a command with status 1 and reports a failed access with 2 */
enum t2nor_status {
	T2NOR_STATUS_OK		= 0,
	T2NOR_STATUS_BAD_CMD	= 1,
	T2NOR_STATUS_DEV_ERROR	= 2,
};

/* Read, write and erase take region, length and offset in this order */
struct t2nor_cmd {
	__le16 tag;
	__le16 reserved0;
	__le16 op;
	__le16 reserved1;
	__le16 nparams;
	__le16 reserved2;
	__le64 param[3];
} __packed;

struct t2nor_reply {
	__le16 tag;
	__le16 cmd_tag;
	__le16 type;
	__le16 status;
	__le16 nparams;
	__le16 reserved;
	__le64 value;
} __packed;

struct t2nor {
	struct device *dev;
	struct apple_bce *bce;
	struct apple_bce_cq *cq;
	struct apple_bce_sq *cmd_sq;
	struct apple_bce_sq *reply_sq;

	void *cmd;
	dma_addr_t cmd_dma;
	void *reply;
	dma_addr_t reply_dma;

	/* serializes commands, the T2 handles one at a time */
	struct mutex lock;
	struct completion reply_done;
	wait_queue_head_t idle_wait;
	u32 reply_status;
	u64 reply_size;
	u16 tag;

	u32 region_count;
	u32 region_size;
	struct mtd_info mtd;
};

static bool allow_write;
module_param(allow_write, bool, 0444);
MODULE_PARM_DESC(allow_write,
		 "Register the NOR writable. It holds the effaceable storage of macOS, writing or erasing it can make the macOS volumes unreadable");

static void t2nor_complete(struct apple_bce_sq *sq)
{
	struct t2nor *nor = apple_bce_sq_priv(sq);
	struct apple_bce_completion *c;

	while ((c = apple_bce_sq_next_completion(sq))) {
		bool reply = sq == nor->reply_sq;

		if (reply) {
			nor->reply_status = c->status;
			nor->reply_size = c->data_size;
		}
		apple_bce_sq_complete(sq);
		if (reply)
			complete(&nor->reply_done);
	}
	wake_up(&nor->idle_wait);
}

static void t2nor_flush(struct t2nor *nor, struct apple_bce_sq *sq)
{
	if (!sq || apple_bce_sq_flush(sq))
		return;
	if (!wait_event_timeout(nor->idle_wait, apple_bce_sq_idle(sq),
				msecs_to_jiffies(T2NOR_TIMEOUT_MS)))
		dev_warn(nor->dev, "queue did not drain after flush\n");
}

static int t2nor_submit(struct apple_bce_sq *sq, dma_addr_t dma, size_t size)
{
	unsigned long timeout = msecs_to_jiffies(T2NOR_TIMEOUT_MS);
	int ret;

	ret = apple_bce_sq_reserve(sq, &timeout);
	if (ret)
		return ret;
	apple_bce_sq_add(sq, dma, size);
	apple_bce_sq_submit(sq);
	return 0;
}

/*
 * Run one command. @data_len is the length of the write data that follows
 * the command header. On success the reply header is in nor->reply.
 */
static int t2nor_xfer(struct t2nor *nor, enum t2nor_op op, u16 nparams,
		      u64 p0, u64 p1, u64 p2, size_t data_len)
{
	struct t2nor_cmd *cmd = nor->cmd;
	struct t2nor_reply *reply = nor->reply;
	u16 status;
	int ret;

	lockdep_assert_held(&nor->lock);

	nor->tag++;
	cmd->tag = cpu_to_le16(nor->tag);
	cmd->op = cpu_to_le16(op);
	cmd->nparams = cpu_to_le16(nparams);
	cmd->param[0] = cpu_to_le64(p0);
	cmd->param[1] = cpu_to_le64(p1);
	cmd->param[2] = cpu_to_le64(p2);

	memset(reply, 0, T2NOR_HDR_SIZE);
	reinit_completion(&nor->reply_done);

	ret = t2nor_submit(nor->reply_sq, nor->reply_dma, T2NOR_BUF_SIZE);
	if (ret)
		return ret;

	ret = t2nor_submit(nor->cmd_sq, nor->cmd_dma, T2NOR_HDR_SIZE + data_len);
	if (ret)
		goto abort;

	if (!wait_for_completion_timeout(&nor->reply_done,
					 msecs_to_jiffies(T2NOR_TIMEOUT_MS))) {
		ret = -ETIMEDOUT;
		goto abort;
	}

	if (nor->reply_status != APPLE_BCE_STATUS_SUCCESS) {
		dev_err(nor->dev, "op %u: transfer status %u\n", op,
			nor->reply_status);
		return -EIO;
	}

	status = le16_to_cpu(reply->status);
	dev_dbg(nor->dev,
		"op %u np %u p %llu %llu %llu: tag %u/%u type %u status %u np %u value %llu size %llu\n",
		op, nparams, p0, p1, p2, le16_to_cpu(reply->cmd_tag), nor->tag,
		le16_to_cpu(reply->type), status, le16_to_cpu(reply->nparams),
		le64_to_cpu(reply->value), nor->reply_size);

	switch (status) {
	case T2NOR_STATUS_OK:
		break;
	case T2NOR_STATUS_BAD_CMD:
		return -EINVAL;
	default:
		return -EIO;
	}

	if (le16_to_cpu(reply->cmd_tag) != nor->tag) {
		dev_err(nor->dev, "op %u: reply for tag %u, expected %u\n", op,
			le16_to_cpu(reply->cmd_tag), nor->tag);
		return -EIO;
	}
	return 0;

abort:
	dev_err(nor->dev, "op %u failed (%d), flushing queues\n", op, ret);
	t2nor_flush(nor, nor->cmd_sq);
	t2nor_flush(nor, nor->reply_sq);
	return ret;
}

static int t2nor_query(struct t2nor *nor, enum t2nor_op op, u16 nparams,
		       u64 p0, u64 *value)
{
	struct t2nor_reply *reply = nor->reply;
	int ret;

	ret = t2nor_xfer(nor, op, nparams, p0, 0, 0, 0);
	if (ret)
		return ret;
	if (le16_to_cpu(reply->nparams) != 1)
		return -EIO;
	*value = le64_to_cpu(reply->value);
	return 0;
}

static int t2nor_identify(struct t2nor *nor)
{
	u64 proto, count, size, first = 0;
	u32 i;
	int ret;

	guard(mutex)(&nor->lock);

	ret = t2nor_query(nor, T2NOR_OP_EXCHANGE_PROTO, 1, T2NOR_PROTO_VERSION,
			  &proto);
	if (ret)
		return ret;

	ret = t2nor_query(nor, T2NOR_OP_REGION_COUNT, 0, 0, &count);
	if (ret)
		return ret;
	if (!count || count > U32_MAX)
		return -ENODEV;

	for (i = 0; i < count; i++) {
		ret = t2nor_query(nor, T2NOR_OP_REGION_SIZE, 1, i, &size);
		if (ret)
			return ret;
		dev_dbg(nor->dev, "region %u: %llu bytes\n", i, size);
		if (!i)
			first = size;
		if (!size || size > U32_MAX || size != first) {
			dev_err(nor->dev, "region %u has %llu bytes, region 0 %llu\n",
				i, size, first);
			return -ENODEV;
		}
	}

	nor->region_count = count;
	nor->region_size = first;
	dev_info(nor->dev, "protocol %llu, %u regions of %u bytes\n", proto,
		 nor->region_count, nor->region_size);
	return 0;
}

static u32 t2nor_locate(struct t2nor *nor, loff_t addr, size_t len,
			u32 *offset, size_t *chunk)
{
	u32 region = div_u64_rem(addr, nor->region_size, offset);

	*chunk = min3(len, (size_t)(nor->region_size - *offset),
		      (size_t)T2NOR_MAX_DATA);
	return region;
}

static int t2nor_mtd_read(struct mtd_info *mtd, loff_t from, size_t len,
			  size_t *retlen, u_char *buf)
{
	struct t2nor *nor = mtd->priv;
	size_t chunk;
	u32 region, offset;
	int ret;

	guard(mutex)(&nor->lock);

	while (len) {
		region = t2nor_locate(nor, from, len, &offset, &chunk);
		ret = t2nor_xfer(nor, T2NOR_OP_READ, 3, region, chunk, offset, 0);
		if (ret)
			return ret;
		if (nor->reply_size < T2NOR_HDR_SIZE + chunk) {
			dev_err(nor->dev, "read of %zu bytes returned %llu\n",
				chunk, nor->reply_size);
			return -EIO;
		}
		memcpy(buf, nor->reply + T2NOR_HDR_SIZE, chunk);

		*retlen += chunk;
		buf += chunk;
		from += chunk;
		len -= chunk;
	}
	return 0;
}

static int t2nor_mtd_write(struct mtd_info *mtd, loff_t to, size_t len,
			   size_t *retlen, const u_char *buf)
{
	struct t2nor *nor = mtd->priv;
	size_t chunk;
	u32 region, offset;
	int ret;

	guard(mutex)(&nor->lock);

	while (len) {
		region = t2nor_locate(nor, to, len, &offset, &chunk);
		memcpy(nor->cmd + T2NOR_HDR_SIZE, buf, chunk);
		ret = t2nor_xfer(nor, T2NOR_OP_WRITE, 3, region, chunk, offset,
				 chunk);
		if (ret)
			return ret;

		*retlen += chunk;
		buf += chunk;
		to += chunk;
		len -= chunk;
	}
	return 0;
}

/* Erase works on whole regions */
static int t2nor_mtd_erase(struct mtd_info *mtd, struct erase_info *instr)
{
	struct t2nor *nor = mtd->priv;
	u64 addr = instr->addr;
	u32 region, offset;
	int ret;

	region = div_u64_rem(addr, nor->region_size, &offset);
	if (offset || instr->len % nor->region_size)
		return -EINVAL;

	guard(mutex)(&nor->lock);

	for (; addr < instr->addr + instr->len; addr += nor->region_size) {
		ret = t2nor_xfer(nor, T2NOR_OP_ERASE, 3, region++,
				 nor->region_size, 0, 0);
		if (ret) {
			instr->fail_addr = addr;
			return ret;
		}
	}
	return 0;
}

static void t2nor_teardown(struct t2nor *nor)
{
	struct device *dma_dev = apple_bce_dma_device(nor->bce);

	t2nor_flush(nor, nor->cmd_sq);
	t2nor_flush(nor, nor->reply_sq);
	if (nor->reply_sq)
		apple_bce_sq_destroy(nor->reply_sq);
	if (nor->cmd_sq)
		apple_bce_sq_destroy(nor->cmd_sq);
	if (nor->cq)
		apple_bce_cq_destroy(nor->cq);
	if (nor->reply)
		dma_free_coherent(dma_dev, T2NOR_BUF_SIZE, nor->reply,
				  nor->reply_dma);
	if (nor->cmd)
		dma_free_coherent(dma_dev, T2NOR_BUF_SIZE, nor->cmd,
				  nor->cmd_dma);
}

static int t2nor_probe(struct auxiliary_device *adev,
		       const struct auxiliary_device_id *id)
{
	struct device *dev = &adev->dev;
	struct device *dma_dev;
	struct t2nor *nor;
	int ret;

	nor = devm_kzalloc(dev, sizeof(*nor), GFP_KERNEL);
	if (!nor)
		return -ENOMEM;

	nor->dev = dev;
	nor->bce = dev_get_platdata(dev);
	if (!nor->bce)
		return -ENODEV;
	ret = devm_mutex_init(dev, &nor->lock);
	if (ret)
		return ret;
	init_completion(&nor->reply_done);
	init_waitqueue_head(&nor->idle_wait);
	auxiliary_set_drvdata(adev, nor);

	dma_dev = apple_bce_dma_device(nor->bce);
	nor->cmd = dma_alloc_coherent(dma_dev, T2NOR_BUF_SIZE, &nor->cmd_dma,
				      GFP_KERNEL);
	nor->reply = dma_alloc_coherent(dma_dev, T2NOR_BUF_SIZE,
					&nor->reply_dma, GFP_KERNEL);
	if (!nor->cmd || !nor->reply) {
		ret = -ENOMEM;
		goto err;
	}

	ret = -ENODEV;
	nor->cq = apple_bce_cq_create(nor->bce, 2 * T2NOR_SQ_LEN);
	if (!nor->cq)
		goto err;
	nor->cmd_sq = apple_bce_sq_create(nor->bce, nor->cq,
					  "OSXEffaceableMessageQueue",
					  T2NOR_SQ_LEN, DMA_TO_DEVICE,
					  t2nor_complete, nor);
	if (!nor->cmd_sq)
		goto err;
	nor->reply_sq = apple_bce_sq_create(nor->bce, nor->cq,
					    "gOSEffaceableMessageQueue",
					    T2NOR_SQ_LEN, DMA_FROM_DEVICE,
					    t2nor_complete, nor);
	if (!nor->reply_sq)
		goto err;

	ret = t2nor_identify(nor);
	if (ret)
		goto err;

	nor->mtd.name = "apple-t2-nor";
	nor->mtd.type = MTD_NORFLASH;
	nor->mtd.flags = allow_write ? MTD_CAP_NORFLASH : MTD_CAP_ROM;
	nor->mtd.size = (u64)nor->region_count * nor->region_size;
	nor->mtd.erasesize = nor->region_size;
	nor->mtd.writesize = 1;
	nor->mtd.writebufsize = T2NOR_MAX_DATA;
	nor->mtd.owner = THIS_MODULE;
	nor->mtd.dev.parent = dev;
	nor->mtd.priv = nor;
	nor->mtd._read = t2nor_mtd_read;
	nor->mtd._write = t2nor_mtd_write;
	nor->mtd._erase = t2nor_mtd_erase;

	ret = mtd_device_register(&nor->mtd, NULL, 0);
	if (ret)
		goto err;
	return 0;

err:
	t2nor_teardown(nor);
	return ret;
}

static void t2nor_remove(struct auxiliary_device *adev)
{
	struct t2nor *nor = auxiliary_get_drvdata(adev);

	WARN_ON(mtd_device_unregister(&nor->mtd));
	t2nor_teardown(nor);
}

static const struct auxiliary_device_id t2nor_ids[] = {
	{ .name = "apple_t2_bridge.nor" },
	{ }
};
MODULE_DEVICE_TABLE(auxiliary, t2nor_ids);

static struct auxiliary_driver t2nor_driver = {
	.id_table = t2nor_ids,
	.probe = t2nor_probe,
	.remove = t2nor_remove,
};
module_auxiliary_driver(t2nor_driver);

MODULE_IMPORT_NS("APPLE_T2_BRIDGE");
MODULE_AUTHOR("Atharva Tiwari <atharvatiwarilinuxdev@gmail.com>");
MODULE_AUTHOR("André Eikmeyer <andre.eikmeyer@kait2en.org>");
MODULE_DESCRIPTION("Apple T2 effaceable NOR storage");
MODULE_LICENSE("Dual MIT/GPL");
