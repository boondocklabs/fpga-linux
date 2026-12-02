// SPDX-License-Identifier: GPL-2.0

//! Submit an owned, coherent DDR3 buffer to the LiteX DDR engine.

use kernel::{
    c_str,
    device::Core,
    devres::Devres,
    dma::CoherentAllocation,
    fs::File,
    io::mem::ExclusiveIoMem,
    ioctl::_IOWR,
    miscdevice::{MiscDevice, MiscDeviceOptions, MiscDeviceRegistration},
    new_mutex, of, platform,
    prelude::*,
    sync::{Arc, ArcBorrow, Mutex},
    time::{delay::fsleep, Delta, Instant, Monotonic},
    uaccess::{UserPtr, UserSlice},
};

const MAX_BYTES: usize = 256 * 1024;
const REGISTER_BYTES: usize = 32;
const IDENT: usize = 0;
const ADDRESS: usize = 4;
const LENGTH: usize = 8;
const START: usize = 12;
const STATUS: usize = 16;
const CYCLES: usize = 20;
const BEATS: usize = 24;
const CHECKSUM: usize = 28;
const BUSY: u32 = 1;
const DONE: u32 = 2;
const ENGINE_ID: u32 = 0x4452_4431;
const ENGINE_RW_ID: u32 = 0x4452_4432;

// Length, userspace pointer low/high, result checksum, cycles, beats.
type Request = [u32; 6];
const RUN: u32 = _IOWR::<Request>(b'L' as u32, 1);
const WRITE_PATTERN: u32 = _IOWR::<Request>(b'L' as u32, 2);

#[pin_data]
struct Shared {
    #[pin]
    regs: Devres<ExclusiveIoMem<REGISTER_BYTES>>,
    #[pin]
    buffer: Mutex<Option<CoherentAllocation<u8>>>,
}

#[pin_data]
struct Driver {
    // Deregister before releasing the shared state accessed by open().
    #[pin]
    misc: MiscDeviceRegistration<Shared>,
    shared: Arc<Shared>,
}

kernel::of_device_table!(
    OF_TABLE,
    MODULE_OF_TABLE,
    <Driver as platform::Driver>::IdInfo,
    [(of::DeviceId::new(c_str!("litex,ddr-reader-v1")), ())]
);

impl platform::Driver for Driver {
    type IdInfo = ();
    const OF_ID_TABLE: Option<of::IdTable<Self::IdInfo>> = Some(&OF_TABLE);

    fn probe(dev: &platform::Device<Core>, _: Option<&()>) -> Result<Pin<KBox<Self>>> {
        let request = dev.io_request_by_index(0).ok_or(ENODEV)?;
        let dev = dev.as_ref();
        // The OF platform bus sets up DMA. Check the FPGA's narrower DDR3 aperture.
        let buffer = CoherentAllocation::alloc_coherent(dev, MAX_BYTES, GFP_KERNEL)?;
        if buffer.dma_handle() & 0xff != 0 ||
            u64::from(buffer.dma_handle()) > (1 << 30) - MAX_BYTES as u64
        {
            return Err(EINVAL);
        }
        let shared = Arc::try_pin_init(
            try_pin_init!(Shared {
                regs <- request.iomap_exclusive_sized::<REGISTER_BYTES>(),
                buffer <- new_mutex!(Some(buffer)),
            }),
            GFP_KERNEL,
        )?;
        if !matches!(shared.regs.access(dev)?.read32(IDENT), ENGINE_ID | ENGINE_RW_ID) {
            return Err(ENODEV);
        }
        KBox::try_pin_init(
            try_pin_init!(Self {
                shared,
                misc <- MiscDeviceRegistration::register(MiscDeviceOptions {
                    name: c_str!("litex-ddr"),
                }),
            }),
            GFP_KERNEL,
        )
    }

    fn unbind(dev: &platform::Device<Core>, this: Pin<&Self>) {
        // Serialize with ioctl, then remove the buffer so existing open files become inert.
        let mut guard = this.shared.buffer.lock();
        if let Some(buffer) = guard.take() {
            let idle = this.shared.regs.access(dev.as_ref())
                .is_ok_and(|regs| regs.read32(STATUS) & BUSY == 0);
            if !idle {
                // A stalled AXI master can still finish later. Keep its pages allocated.
                core::mem::forget(buffer);
                pr_err!("litex_ddr: DMA still busy during removal, retaining its buffer\n");
            }
        }
    }
}

#[vtable]
impl MiscDevice for Shared {
    type Ptr = Arc<Self>;

    fn open(_: &File, misc: &MiscDeviceRegistration<Self>) -> Result<Arc<Self>> {
        // SAFETY: Every registration of this type is embedded in a pinned Driver.
        // Its shared state is initialized before registration and lives through deregistration.
        let driver = unsafe {
            &*kernel::container_of!(core::ptr::from_ref(misc).cast_mut(), Driver, misc)
        };
        Ok(driver.shared.clone())
    }

    fn ioctl(me: ArcBorrow<'_, Self>, _: &File, cmd: u32, arg: usize) -> Result<isize> {
        let write = cmd == WRITE_PATTERN;
        if cmd != RUN && !write {
            return Err(ENOTTY);
        }
        let (mut input, mut output) =
            UserSlice::new(UserPtr::from_addr(arg), core::mem::size_of::<Request>()).reader_writer();
        let mut header = input.read::<Request>()?;
        let length = header[0] as usize;
        let pointer = (u64::from(header[2]) << 32) | u64::from(header[1]);
        let pointer = usize::try_from(pointer).map_err(|_| EFAULT)?;
        if length == 0 || length > MAX_BYTES || length % if write { 32 } else { 16 } != 0 {
            return Err(EINVAL);
        }

        let mut guard = me.buffer.lock();
        let buffer = guard.as_mut().ok_or(ENODEV)?;
        if me.read_reg(STATUS)? & BUSY != 0 {
            return Err(EBUSY);
        }
        if write && me.read_reg(IDENT)? != ENGINE_RW_ID {
            return Err(ENOTTY);
        }
        // SAFETY: The engine is idle and the mutex excludes other submissions and removal.
        let bytes = unsafe { buffer.as_slice_mut(0, length)? };
        if write {
            bytes.fill(0);
        } else {
            UserSlice::new(UserPtr::from_addr(pointer), length).reader().read_slice(bytes)?;
        }
        me.regs.try_access_with(|regs| {
            regs.write32(buffer.dma_handle() as u32, ADDRESS);
            regs.write32(length as u32, LENGTH);
            // Ordered MMIO makes the coherent buffer stores visible before starting DMA.
            regs.write32(if write { 2 } else { 1 }, START);
        }).ok_or(ENODEV)?;

        let start = Instant::<Monotonic>::now();
        loop {
            let status = me.read_reg(STATUS)?;
            if status & BUSY == 0 {
                if status != DONE {
                    return Err(EIO);
                }
                break;
            }
            if start.elapsed() >= Delta::from_millis(1000) {
                return Err(ETIMEDOUT);
            }
            fsleep(Delta::from_micros(100));
        }
        header[3] = me.read_reg(CHECKSUM)?;
        header[4] = me.read_reg(CYCLES)?;
        header[5] = me.read_reg(BEATS)?;
        if header[4] == 0 || header[5] as usize != length / 16 {
            return Err(EIO);
        }
        if write {
            // SAFETY: Ordered completion MMIO follows the FPGA readback.
            // The engine is idle and the mutex still protects the buffer.
            let result = unsafe { buffer.as_slice_mut(0, length)? };
            UserSlice::new(UserPtr::from_addr(pointer), length).writer().write_slice(result)?;
        }
        drop(guard);
        output.write(&header)?;
        Ok(0)
    }
}

impl Shared {
    fn read_reg(&self, offset: usize) -> Result<u32> {
        // The offsets are limited to the fixed 32-byte CSR block.
        self.regs.try_access_with(|regs| regs.try_read32(offset)).ok_or(ENODEV)?
    }
}

kernel::module_platform_driver! {
    type: Driver,
    name: "litex_ddr",
    authors: ["LiteX HPS contributors"],
    description: "LiteX FPGA DDR3 transfer engine",
    license: "GPL",
}
