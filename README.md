# stm32_daq — STM32F401RE

Bare-metal Rust firmware for the NUCLEO-F401RE, using Embassy for the async
executor and STM32 peripheral HAL. It has no heap or operating system.

This is **kernel-like learning material, not a custom kernel**: Embassy schedules
statically allocated async tasks cooperatively, and interrupts wake tasks when
their awaited events occur. The firmware does not implement process isolation,
preemptive scheduling, or a general-purpose driver model. See
[docs/DEBUGGING.md](docs/DEBUGGING.md) for the runtime model and a probe-rs guide.
For the detailed pin assignments and file-by-file guide, see
[docs/PROJECT_MAP.md](docs/PROJECT_MAP.md).

## What currently runs

| Build mode | Existing hardware | Behavior |
|---|---|---|
| `analog` (default) | PA0/PA1 → ADC1, TIM3 TRGO, DMA2, USART2 | On `S` over USART2, captures 8,192 interleaved sample pairs at 10 kpair/s and sends a CRC-protected frame. |
| `digital` | TIM1 → PA8–PA11; PA6 → TIM3 input capture | Generates four 10 kHz PWM outputs (25%, 50%, 75%, 10%) and reports the measured input period/pulse width/duty cycle. Jumper an output to PA6. |
| `thermal-trace` | DWT cycle counter, PA5/LD2, USART2 | Runs timed arithmetic, memory, branch, and GPIO-switching workloads, then prints activity-trace CSV rows. |

The ADC DMA ring is **8,192 `u16` samples = 4,096 two-channel pairs**. The
firmware copies 8,192 pairs into a separate static capture buffer before sending
the 32 KiB payload. “Sample” can mean either a channel reading or a time-aligned
pair, so the units are stated explicitly here.

The `analog` and `digital` features use TIM3/PA6 differently and must be built
separately. The bootloader and firmware occupy separate flash regions: 32 KiB
for the bootloader at `0x0800_0000`, then 480 KiB for the application at
`0x0800_8000`. SRAM is 96 KiB (`0x2000_0000`–`0x2001_8000`).

Build the optional activity-trace firmware separately:

```bash
(cd firmware && cargo build --release --locked \
  --no-default-features --features thermal-trace --target-dir ../target/thermal-trace)
```

It waits for a host request, then runs four five-second phases and emits a CSV
trace at 921600 baud. Capture it with:

```bash
cargo run --release -p capture --bin thermal-trace -- \
  --port /dev/cu.usbmodemXXXX --out activity.csv
```

`active_cycles` comes from the Cortex-M DWT counter; `cpu_bit_toggles` is a
workload-data transition proxy, not a count of physical CPU transistors
switching. Power coefficients and temperature response still require
calibration against board measurements.

## Runtime and safety status

- The firmware configures an 84 MHz system clock from HSI and initializes
  Embassy before entering the selected mode.
- Digital mode runs two executor tasks. Analog mode currently runs a single
  async entry task and uses blocking UART I/O around its async DMA reads.
- The bootloader checks that the application stack pointer is in SRAM and its
  reset vector points into application flash, then updates VTOR and branches.
  This is a sanity check, **not** image authentication, CRC validation, or a
  firmware-update mechanism.
- `firmware/src/health.rs` and `firmware/src/mpu.rs` are not compiled into or
  called by the current firmware. There is no active boot-time RAM test,
  stack canary, MPU setup, or stack guard. In particular, do not enable the
  fixed-address RAM checks without redesigning them around the actual linker
  layout; they may overwrite live firmware data.

## Build and test

Build embedded crates from their directories so their target and linker
configuration is used:

```bash
rustup target add thumbv7em-none-eabihf

(cd firmware && cargo build --release --locked) # analog (default)
(cd firmware && cargo build --release --locked \
  --no-default-features --features digital --target-dir ../target/digital)
(cd bootloader && cargo build --release --locked)

cargo test --locked -p capture -p shared

# CI-equivalent size report/check (requires arm-none-eabi-size)
bash scripts/check-memory.sh
```

The workspace root defines the active profiles: development builds are
unoptimized with debug information; release builds optimize for size, retain
debug information, and use LTO. Digital firmware is placed in a separate
target directory so building it does not overwrite the analog ELF used by
Renode.

CI checks memory usage with `arm-none-eabi-size`: each firmware image has a
432 KiB flash budget and 64 KiB static-RAM budget; the bootloader has a 28 KiB
flash budget and the same RAM budget. These leave room in the physical regions
for future code and runtime stack use.

`run.sh` provides the following convenience commands:

```bash
./run.sh build      # Build analog, digital, bootloader, and host capture
./run.sh test       # Build all modes, then run host tests (no Docker required)
./run.sh tests      # List the test inventory
./run.sh sim        # Ensure Docker, build all modes, then run Renode + capture
./run.sh no-renode  # Ensure Docker, build all modes, and test without Renode
./run.sh docker     # Check/start the Docker service
```

With no argument, `./run.sh` runs the full Docker/build/Renode/test pipeline.
On macOS its Docker check starts OrbStack; on Linux it expects Docker to be
managed externally.

For board flashing, RTT logs, breakpoints, and troubleshooting, follow the
[probe-rs debugging guide](docs/DEBUGGING.md). A Nucleo board with its onboard
ST-Link is needed for hardware debugging; the host tests and cross-builds do
not require attached hardware.

After flashing, follow the
[hardware acceptance checklist](docs/HARDWARE_ACCEPTANCE.md) to verify ADC
voltage readings, PWM loopback, and the UART frame CRC.

The analog host tool can be run directly after flashing/running analog firmware:

```bash
cargo run --release -p capture -- \
  --port /dev/cu.usbmodemXXXX --out capture.csv --baud 921600
```

Use the serial device name for your OS (for example, `/dev/ttyACM0` on many
Linux systems). This is separate from RTT: USART2 carries capture commands/data;
probe-rs reads firmware logs over RTT.

## Simulation and optional tools

`./run.sh sim` ensures Docker is available, builds all modes, then invokes
`renode/run-f401.sh`. The simulation script currently boots the analog ELF and
connects Renode's USART2 to `/tmp/f401-uart`; it also runs the host capture
tool. Renode and Docker are optional and not needed for normal builds or
probe-rs hardware debugging. The generated Renode platform and logs are under
`renode/generated/`.

`container/compose.yaml` contains separate optional container workflows for
serial tooling and probe-rs flashing. They are not required for firmware
development when Rust and probe-rs are installed locally.

## Pin map

**Board:** NUCLEO-F401RE · **MCU:** STM32F401RE, Cortex-M4 at 84 MHz

| Pin | Function |
|---|---|
| PA0 | ADC1 channel 0, analog input |
| PA1 | ADC1 channel 1, analog input |
| PA2 / PA3 | USART2 TX / RX |
| PA6 | TIM3 channel 1, PWM capture input |
| PA8 | TIM1 channel 1, PWM output, 25% |
| PA9 | TIM1 channel 2, PWM output, 50% |
| PA10 | TIM1 channel 3, PWM output, 75% |
| PA11 | TIM1 channel 4, PWM output, 10% |
