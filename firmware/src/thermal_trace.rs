use core::fmt::{self, Write};

use cortex_m::peripheral::DWT;
use embassy_stm32::gpio::{Level, Output, Speed};
use embassy_stm32::mode::Blocking;
use embassy_stm32::peripherals;
use embassy_stm32::usart::Uart;
use embassy_stm32::Peri;

pub const BAUD: u32 = 921_600;
const CPU_HZ: u64 = 84_000_000;
const PHASE_DURATION_S: u32 = 5;
const CYCLES_PER_PHASE: u32 = CPU_HZ as u32 * PHASE_DURATION_S;

pub fn run<'d>(led_pin: Peri<'static, peripherals::PA5>, uart: &mut Uart<'d, Blocking>) -> ! {
    let mut core = cortex_m::Peripherals::take().expect("Cortex-M peripherals already taken");
    core.DCB.enable_trace();
    core.DWT.enable_cycle_counter();

    let mut led = Output::new(led_pin, Level::Low, Speed::Low);
    let mut output = UartWriter(uart);
    output
        .0
        .blocking_write(b"READY\n")
        .expect("failed to signal thermal trace readiness");
    loop {
        let mut command = [0];
        output
            .0
            .blocking_read(&mut command)
            .expect("failed to read thermal trace command");
        if command[0] == b'S' {
            break;
        }
    }

    writeln!(
        output,
        "phase,duration_s,active_cycles,integer_instructions,memory_instructions,multiply_instructions,branch_instructions,cpu_bit_toggles,gpio_toggles,peripheral_events,power_pcb_w"
    )
    .expect("failed to write thermal trace header");

    emit_phase(&mut output, "integer", integer_workload());
    emit_phase(&mut output, "memory", memory_workload());
    emit_phase(&mut output, "branch", branch_workload());
    emit_phase(&mut output, "gpio_switching", || gpio_workload(&mut led));

    loop {
        cortex_m::asm::wfi();
    }
}

fn emit_phase(output: &mut UartWriter<'_, '_>, name: &str, workload: impl FnOnce() -> (u64, u64)) {
    let start = DWT::cycle_count();
    let (cpu_bit_toggles, gpio_toggles) = workload();
    let cycles = DWT::cycle_count().wrapping_sub(start);
    let (seconds, nanoseconds) = cycles_to_seconds(cycles as u64);

    writeln!(
        output,
        "{name},{seconds}.{nanoseconds:09},{cycles},0,0,0,0,{cpu_bit_toggles},{gpio_toggles},0,0.0"
    )
    .expect("failed to write thermal trace row");
    output
        .0
        .blocking_flush()
        .expect("failed to flush thermal trace");
}

fn integer_workload() -> impl FnOnce() -> (u64, u64) {
    || {
        let start = DWT::cycle_count();
        let mut value = 0x1234_5678u32;
        let mut bit_toggles = 0u64;
        while DWT::cycle_count().wrapping_sub(start) < CYCLES_PER_PHASE {
            for index in 0..256u32 {
                let next = value
                    .wrapping_mul(1_664_525)
                    .wrapping_add(1_013_904_223)
                    .rotate_left(index & 31)
                    ^ index;
                bit_toggles += (value ^ next).count_ones() as u64;
                value = next;
            }
        }
        core::hint::black_box(value);
        (bit_toggles, 0)
    }
}

fn memory_workload() -> impl FnOnce() -> (u64, u64) {
    || {
        static mut SCRATCH: [u32; 64] = [0; 64];
        let start = DWT::cycle_count();
        let scratch = core::ptr::addr_of_mut!(SCRATCH) as *mut u32;
        let mut bit_toggles = 0u64;
        let mut index = 0u32;
        while DWT::cycle_count().wrapping_sub(start) < CYCLES_PER_PHASE {
            let slot = (index as usize) & 63;
            let previous = unsafe { core::ptr::read_volatile(scratch.add(slot)) };
            let next = previous.wrapping_add(index).rotate_left(index & 31) ^ 0xA5A5_5A5A;
            bit_toggles += (previous ^ next).count_ones() as u64;
            unsafe {
                core::ptr::write_volatile(scratch.add(slot), next);
            }
            index = index.wrapping_add(1);
        }
        (bit_toggles, 0)
    }
}

fn branch_workload() -> impl FnOnce() -> (u64, u64) {
    || {
        let start = DWT::cycle_count();
        let mut value = 0x9E37_79B9u32;
        let mut bit_toggles = 0u64;
        let mut index = 0u32;
        while DWT::cycle_count().wrapping_sub(start) < CYCLES_PER_PHASE {
            let next = if value & 1 == 0 {
                value.rotate_left(3).wrapping_add(index)
            } else {
                value.rotate_right(5) ^ index
            };
            bit_toggles += (value ^ next).count_ones() as u64;
            value = next;
            index = index.wrapping_add(1);
        }
        core::hint::black_box(value);
        (bit_toggles, 0)
    }
}

fn gpio_workload(led: &mut Output<'_>) -> (u64, u64) {
    let start = DWT::cycle_count();
    let mut bit_toggles = 0u64;
    let mut gpio_toggles = 0u64;
    let mut value = 0x3141_5926u32;
    while DWT::cycle_count().wrapping_sub(start) < CYCLES_PER_PHASE {
        for index in 0..64u32 {
            let next = value.wrapping_mul(3).wrapping_add(index);
            bit_toggles += (value ^ next).count_ones() as u64;
            value = next;
            led.set_high();
            led.set_low();
            gpio_toggles += 2;
        }
    }
    core::hint::black_box(value);
    (bit_toggles, gpio_toggles)
}

fn cycles_to_seconds(cycles: u64) -> (u64, u64) {
    let seconds = cycles / CPU_HZ;
    let remainder = cycles % CPU_HZ;
    let nanoseconds = (remainder * 1_000_000_000).div_ceil(CPU_HZ);
    if nanoseconds == 1_000_000_000 {
        (seconds + 1, 0)
    } else {
        (seconds, nanoseconds)
    }
}

struct UartWriter<'a, 'd>(&'a mut Uart<'d, Blocking>);

impl Write for UartWriter<'_, '_> {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        self.0
            .blocking_write(value.as_bytes())
            .map_err(|_| fmt::Error)
    }
}
