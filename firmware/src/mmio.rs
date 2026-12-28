//! Register access. Peripheral addresses are from ST's RM0399 manual.

pub fn read(addr: u32) -> u32 {
    unsafe { (addr as *const u32).read_volatile() }
}

pub fn write(addr: u32, value: u32) {
    unsafe { (addr as *mut u32).write_volatile(value) }
}

pub fn read8(addr: u32) -> u8 {
    unsafe { (addr as *const u8).read_volatile() }
}

pub fn write8(addr: u32, value: u8) {
    unsafe { (addr as *mut u8).write_volatile(value) }
}

pub fn write16(addr: u32, value: u16) {
    unsafe { (addr as *mut u16).write_volatile(value) }
}

pub fn modify(addr: u32, clear: u32, set: u32) {
    write(addr, read(addr) & !clear | set);
}

pub const RCC: u32 = 0x5802_4400;
pub const RCC_CR: u32 = RCC;
pub const RCC_CFGR: u32 = RCC + 0x10;
pub const RCC_D1CFGR: u32 = RCC + 0x18;
pub const RCC_D2CFGR: u32 = RCC + 0x1C;
pub const RCC_D3CFGR: u32 = RCC + 0x20;
pub const RCC_PLLCKSELR: u32 = RCC + 0x28;
pub const RCC_PLLCFGR: u32 = RCC + 0x2C;
pub const RCC_PLL1DIVR: u32 = RCC + 0x30;
pub const RCC_PLL2DIVR: u32 = RCC + 0x38;
pub const RCC_PLL3DIVR: u32 = RCC + 0x40;
pub const RCC_PLL3FRACR: u32 = RCC + 0x44;
pub const RCC_D1CCIPR: u32 = RCC + 0x4C;
pub const RCC_D2CCIP1R: u32 = RCC + 0x50;
pub const RCC_D2CCIP2R: u32 = RCC + 0x54;
pub const RCC_D3CCIPR: u32 = RCC + 0x58;
pub const RCC_AHB3RSTR: u32 = RCC + 0x7C;
pub const RCC_AHB1RSTR: u32 = RCC + 0x80;
pub const RCC_APB3RSTR: u32 = RCC + 0x8C;
pub const RCC_APB1LRSTR: u32 = RCC + 0x90;
pub const RCC_APB2RSTR: u32 = RCC + 0x98;
pub const RCC_APB4RSTR: u32 = RCC + 0x9C;
pub const RCC_RSR: u32 = RCC + 0xD0;
pub const RCC_AHB3ENR: u32 = RCC + 0xD4;
pub const RCC_AHB1ENR: u32 = RCC + 0xD8;
pub const RCC_AHB4ENR: u32 = RCC + 0xE0;
pub const RCC_APB3ENR: u32 = RCC + 0xE4;
pub const RCC_APB1LENR: u32 = RCC + 0xE8;
pub const RCC_APB2ENR: u32 = RCC + 0xF0;
pub const RCC_APB4ENR: u32 = RCC + 0xF4;

pub const GPIOA: u32 = 0x5802_0000;
pub const GPIOB: u32 = 0x5802_0400;
pub const GPIOC: u32 = 0x5802_0800;
pub const GPIOD: u32 = 0x5802_0C00;
pub const GPIOE: u32 = 0x5802_1000;
pub const GPIOF: u32 = 0x5802_1400;
pub const GPIOG: u32 = 0x5802_1800;
pub const GPIOH: u32 = 0x5802_1C00;
pub const GPIOI: u32 = 0x5802_2000;
pub const GPIOJ: u32 = 0x5802_2400;
pub const GPIO_IDR: u32 = 0x10;

pub const USB1_OTG_HS: u32 = 0x4004_0000;

pub const PWR_CR3: u32 = 0x5802_480C;

// Only ever read.
pub const FLASH_ACR: u32 = 0x5200_2000;
pub const DBGMCU_IDCODE: u32 = 0x5C00_1000;
pub const FLASH_OPTSR_CUR: u32 = 0x5200_201C;
pub const RTC_BKP0R: u32 = 0x5800_4050;
