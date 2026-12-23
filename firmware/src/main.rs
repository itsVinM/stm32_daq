#![no_std]
#![no_main]

use defmt::info;
use defmt_rtt as _;
use embassy_executor::Spawner;
use embassy_stm32::rcc::{APBPrescaler, Pll, PllMul, PllPDiv, PllPreDiv, PllSource, Sysclk};
use embassy_stm32::Config;
use panic_probe as _;

mod diagnostics;

#[cfg(any(feature = "analog", feature = "thermal-trace"))]
use embassy_stm32::usart::{Config as UartConfig, Uart};

#[cfg(feature = "analog")]
mod analog;

#[cfg(feature = "digital")]
mod digital;

#[cfg(feature = "thermal-trace")]
mod thermal_trace;

#[cfg(any(
    all(feature = "analog", feature = "digital"),
    all(feature = "analog", feature = "thermal-trace"),
    all(feature = "digital", feature = "thermal-trace")
))]
compile_error!("analog, digital, and thermal-trace modes must be built separately");

#[cortex_m_rt::exception]
unsafe fn HardFault(frame: &cortex_m_rt::ExceptionFrame) -> ! {
    let cfsr = core::ptr::read_volatile(0xE000_ED28 as *const u32);
    let hfsr = core::ptr::read_volatile(0xE000_ED2C as *const u32);
    let mmfar = core::ptr::read_volatile(0xE000_ED34 as *const u32);
    let bfar = core::ptr::read_volatile(0xE000_ED38 as *const u32);
    diagnostics::report_hard_fault(frame.pc(), frame.lr(), cfsr, hfsr, mmfar, bfar);

    loop {
        cortex_m::asm::wfi();
    }
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    diagnostics::initialize_stack_watermark();

    let mut config = Config::default();
    config.rcc.pll = Some(Pll {
        prediv: PllPreDiv::Div8,   // M=8
        mul: PllMul::Mul168,       // N=168
        divp: Some(PllPDiv::Div4), // P=4 -> 84 MHz
        divq: None,
        divr: None,
    });
    config.rcc.pll_src = PllSource::Hsi;
    config.rcc.sys = Sysclk::Pll1P;
    config.rcc.apb1_pre = APBPrescaler::Div2; // 84/2 = 42 MHz, timer clock 84 MHz
    config.rcc.apb2_pre = APBPrescaler::Div1; // 84/1 = 84 MHz

    let p = embassy_stm32::init(config);
    info!("booting...");
    diagnostics::report_stack_watermark();

    #[cfg(any(feature = "analog", feature = "thermal-trace"))]
    {
        let mut uart_cfg = UartConfig::default();
        #[cfg(feature = "analog")]
        let baud = analog::BAUD;
        #[cfg(feature = "thermal-trace")]
        let baud = thermal_trace::BAUD;
        uart_cfg.baudrate = baud;

        let mut uart = Uart::new_blocking(p.USART2, p.PA3, p.PA2, uart_cfg).unwrap();

        #[cfg(feature = "analog")]
        {
            info!("analog capture mode: USART2 921600 8N1");
            analog::run(p.ADC1, p.DMA2_CH0, p.PA0, p.PA1, p.TIM3, &mut uart).await;
        }

        #[cfg(feature = "thermal-trace")]
        thermal_trace::run(p.PA5, &mut uart);
    }

    #[cfg(feature = "digital")]
    {
        let pwm_task = digital::pwm_task(p.TIM1, p.PA8, p.PA9, p.PA10, p.PA11)
            .expect("failed to create PWM task");
        _spawner.spawn(pwm_task);

        let capture_task =
            digital::capture_task(p.TIM3, p.PA6).expect("failed to create capture task");
        _spawner.spawn(capture_task);
    }

    #[cfg(not(any(feature = "analog", feature = "digital", feature = "thermal-trace")))]
    {
        info!("WARNING: no features enabled");
        loop {}
    }
}
