/*
 * cinder_a30fm.c — gives the NW-A30 series' FM tuner its I2C address back.
 *
 * On a board whose bid2 is not 1288/1290 (the NW-A30 series), Sony's
 * arch/arm/mach-mt8590/icx_audio_i2c_devs.c registers the audio I2C table on bus 2. That table holds
 * the WM1-only mkl17z32vda4_fw at 0x10, whose probe then fails ("Not supported") but whose client
 * keeps the address. The Si4708 FM tuner, registered on bus 2 at 0x10 by icx_radio_i2c_devs.c, is
 * refused (-EBUSY), so /proc/regmon/Si4708icx never appears.
 *
 * Loaded, this module removes that driverless mkl17z client and registers the tuner where Sony's
 * board file would have: bus 2, 0x10, with the BBDMP3 project's platform data (i2c_timing 400,
 * reset GPIO278). On any other board, including every NW-A50, it finds nothing to fix and refuses
 * to load (-ENODEV), changing nothing. Unloading removes the tuner's client; nothing persists past a
 * reboot.
 *
 * GPL-2.0, like the kernel it builds against (see ../LICENSE).
 */
#include <linux/module.h>
#include <linux/i2c.h>
#include <linux/platform_data/icx_si4708.h>

#define BUS 2
#define ADDR 0x10
#define DEAD_NAME "mkl17z32vda4_fw"

/* arch/arm/mach-mt8590/icx_radio_i2c_devs.c, the file the BBDMP3 project compiles. */
static SI4708ICX_PLATFORM_RESOURCE si4708 = { .i2c_timing = 400, .port_reset = 278 };

static struct i2c_client *tuner;

static int __init a30fm_init(void)
{
	struct i2c_board_info info = { I2C_BOARD_INFO("Si4708icx", ADDR), .platform_data = &si4708 };
	struct i2c_adapter *adap;
	struct i2c_client *old;
	struct device *dev;
	char name[16];

	snprintf(name, sizeof(name), "%d-%04x", BUS, ADDR);
	dev = bus_find_device_by_name(&i2c_bus_type, NULL, name);
	if (!dev)
		return -ENODEV;
	old = i2c_verify_client(dev);
	if (!old || strcmp(old->name, DEAD_NAME) || dev->driver) {
		put_device(dev);
		return -ENODEV;
	}
	adap = i2c_get_adapter(BUS);
	if (!adap) {
		put_device(dev);
		return -ENODEV;
	}
	pr_info("cinder_a30fm: %s holds %s with no driver; giving the address to the FM tuner\n",
		name, DEAD_NAME);
	i2c_unregister_device(old);
	put_device(dev);
	tuner = i2c_new_device(adap, &info);
	i2c_put_adapter(adap);
	if (!tuner) {
		pr_err("cinder_a30fm: could not register Si4708icx at %s\n", name);
		return -EBUSY;
	}
	return 0;
}

static void __exit a30fm_exit(void)
{
	i2c_unregister_device(tuner);
}

module_init(a30fm_init);
module_exit(a30fm_exit);
MODULE_LICENSE("GPL");
MODULE_DESCRIPTION("Register the NW-A30 series FM tuner over a driverless mkl17z client");
