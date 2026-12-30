//! The card as a USB drive (#103): the USB side of it. It is always there, next to the
//! serial port and the sound card, so that nothing has to be plugged in again, and has no
//! card in it outside of microSD mode. `proto/src/mass_storage.rs` is what it says.

use core::ptr::addr_of_mut;

use shokado_proto::mass_storage::{Disk, Drive, Pipe, PACKET};
use usb_device::class_prelude::*;

const MASS_STORAGE: u8 = 8;
const SCSI: u8 = 6;
const BULK_ONLY: u8 = 0x50;
const GET_MAX_UNIT: u8 = 0xFE;
const RESET: u8 = 0xFF;
/// Packets at a time, so that the rest of the program gets its turns: 32 KB.
const MOST_STEPS: u32 = 64;

/// Whole blocks on their way. The card reads and writes it itself, so it stays in the
/// ordinary memory, which isn't cached there.
const BUFFER: usize = 8192;

#[repr(align(4))]
struct Aligned([u8; BUFFER]);

static mut DATA: Aligned = Aligned([0; BUFFER]);

pub struct Storage<'a, B: UsbBus> {
    interface: InterfaceNumber,
    to_pc: EndpointIn<'a, B>,
    from_pc: EndpointOut<'a, B>,
    drive: Drive,
}

impl<'a, B: UsbBus> Storage<'a, B> {
    pub fn new(bus: &'a UsbBusAllocator<B>) -> Self {
        Self {
            interface: bus.interface(),
            to_pc: bus.bulk(PACKET as u16),
            from_pc: bus.bulk(PACKET as u16),
            drive: Drive::NEW,
        }
    }

    /// Do a piece of what the computer asks. `disk` is the card in microSD mode. True once
    /// when the computer has ejected it.
    pub fn run(&mut self, mut disk: Option<&mut dyn Disk>) -> bool {
        // There is one thread, and only this takes it.
        let buffer = unsafe { &mut (*addr_of_mut!(DATA)).0 };
        let mut ends = Ends {
            to_pc: &self.to_pc,
            from_pc: &self.from_pc,
        };
        for _ in 0..MOST_STEPS {
            let disk: Option<&mut dyn Disk> = match &mut disk {
                Some(disk) => Some(&mut **disk),
                None => None,
            };
            if !self.drive.step(&mut ends, disk, buffer) {
                break;
            }
        }
        self.drive.take_ejected()
    }
}

struct Ends<'a, 'b, B: UsbBus> {
    to_pc: &'a EndpointIn<'b, B>,
    from_pc: &'a EndpointOut<'b, B>,
}

impl<B: UsbBus> Pipe for Ends<'_, '_, B> {
    fn receive(&mut self, packet: &mut [u8]) -> Option<usize> {
        self.from_pc.read(packet).ok()
    }

    fn send(&mut self, packet: &[u8]) -> bool {
        self.to_pc.write(packet).is_ok()
    }
}

impl<B: UsbBus> UsbClass<B> for Storage<'_, B> {
    fn get_configuration_descriptors(
        &self,
        writer: &mut DescriptorWriter,
    ) -> usb_device::Result<()> {
        writer.interface(self.interface, MASS_STORAGE, SCSI, BULK_ONLY)?;
        writer.endpoint(&self.to_pc)?;
        writer.endpoint(&self.from_pc)
    }

    fn reset(&mut self) {
        self.drive.reset();
    }

    fn control_in(&mut self, transfer: ControlIn<B>) {
        let request = transfer.request();
        if self.is_ours(request) && request.request == GET_MAX_UNIT {
            let _ = transfer.accept_with(&[0]);
        }
    }

    fn control_out(&mut self, transfer: ControlOut<B>) {
        let request = transfer.request();
        if self.is_ours(request) && request.request == RESET {
            self.drive.reset();
            let _ = transfer.accept();
        }
    }
}

impl<B: UsbBus> Storage<'_, B> {
    fn is_ours(&self, request: &control::Request) -> bool {
        request.request_type == control::RequestType::Class
            && request.recipient == control::Recipient::Interface
            && request.index == u16::from(u8::from(self.interface))
    }
}
