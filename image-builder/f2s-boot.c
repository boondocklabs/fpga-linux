// SPDX-License-Identifier: GPL-2.0+
// Included by the SoCFPGA Gen5 U-Boot source for the opt-in SDRAM benchmark.
#ifndef CONFIG_XPL_BUILD
#include <command.h>
#include <linux/string.h>

#define F2S_OCRAM ((void *)(SOCFPGA_OCRAM_ADDRESS + 0x4000))
#define F2S_COMMAND_PORT0 BIT(8)
#define F2S_READ_128_MASK (BIT(1) | BIT(0))
#define F2S_READ_256_MASK GENMASK(3, 0)
#define F2S_WRITE_256_MASK GENMASK(7, 4)

extern char f2s_apply_start[], f2s_apply_end[];
/* Entire apply operation runs in on-chip RAM, with no stack or DDR access.
 * r0 is the staticcfg register address. r3 holds the original SCTLR.
 */
asm(
	".pushsection .text.f2s_apply, \"ax\"\n"
	".balign 32\n"
	"f2s_apply_start:\n"
	"mrc p15, 0, r3, c1, c0, 0\n"
	"bic r1, r3, #0x1800\n" /* I-cache and branch prediction */
	"mcr p15, 0, r1, c1, c0, 0\n"
	"dsb sy\n"
	"isb\n"
	"ldr r1, [r0]\n"
	"orr r1, r1, #8\n"
	"str r1, [r0]\n"
	"dsb sy\n"
	"mcr p15, 0, r3, c1, c0, 0\n"
	"isb\n"
	"bx lr\n"
	"f2s_apply_end:\n"
	".popsection\n"
);

static int do_f2sapply(struct cmd_tbl *cmdtp, int flag, int argc, char *const argv[])
{
	struct socfpga_sdr_ctrl *ctrl = (void *)(SOCFPGA_SDR_ADDRESS + 0x5000);
	void (*apply)(void *) = F2S_OCRAM;
	bool cached = dcache_status();
	unsigned int cpsr, width, read_mask;

	if (argc != 2)
		return CMD_RET_USAGE;
	if (!strcmp(argv[1], "128")) {
		width = 2;
		read_mask = F2S_READ_128_MASK;
	} else if (!strcmp(argv[1], "256") || !strcmp(argv[1], "256rw")) {
		width = 3;
		read_mask = F2S_READ_256_MASK;
		if (!strcmp(argv[1], "256rw"))
			read_mask |= F2S_WRITE_256_MASK;
	} else {
		return CMD_RET_USAGE;
	}

	if (readl(&ctrl->fpgaport_rst) ||
	    (readl(&ctrl->cport_width) & 3) != width ||
	    (width == 3 && (readl(&ctrl->rfifo_cmap) & 0xffff)) ||
	    ((read_mask & F2S_WRITE_256_MASK) && (readl(&ctrl->wfifo_cmap) & 0xffff))) {
		printf("F2S: expected isolated %s-bit port 0, width=%x map=%x reset=%x\n",
		       argv[1], readl(&ctrl->cport_width), readl(&ctrl->rfifo_cmap),
		       readl(&ctrl->fpgaport_rst));
		return CMD_RET_FAILURE;
	}

	memcpy(F2S_OCRAM, f2s_apply_start, f2s_apply_end - f2s_apply_start);
	asm volatile("mrs %0, cpsr; cpsid if" : "=r"(cpsr) :: "memory");
	if (cached)
		dcache_disable();
	invalidate_icache_all();
	apply(&ctrl->static_cfg);
	if (cached)
		dcache_enable();
	asm volatile("msr cpsr_c, %0" :: "r"(cpsr) : "memory");

	/* Linux releases command 0 and the selected data FIFOs. */
	writel(F2S_COMMAND_PORT0 | read_mask,
	       socfpga_get_sysmgr_addr() + SYSMGR_ISWGRP_HANDOFF_OFFSET(3));
	printf("F2S: applied %s-bit port 0 configuration\n", argv[1]);
	return CMD_RET_SUCCESS;
}

U_BOOT_CMD(f2sapply, 2, 0, do_f2sapply, "apply dedicated SDRAM port configuration", "128|256|256rw");
#endif
