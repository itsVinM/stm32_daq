# Project map and pin reference

This guide is a quick orientation to the current workspace: which firmware
uses each pin, how data moves through it, and where to find the implementation.
It describes MCU port names (for example, `PA0`), not Nucleo header positions.
Use the NUCLEO-F401RE board pinout to identify the matching physical header pin.

## Board and pin assignments

Board: **NUCLEO-F401RE** · MCU: **STM32F401RE**, Cortex-M4 at 84 MHz.

| MCU pin | Direction at MCU | Peripheral/function | Mode | Notes |
|---|---|---|---|---|
| PA0 | Input | ADC1 channel 0 | Analog | First channel in the analog sample pair. |
| PA1 | Input | ADC1 channel 1 | Analog | Second channel in the analog sample pair. |
| PA2 | Output | USART2 TX | Analog | Sends `READY`, frame header, and capture payload to the host. |
| PA3 | Input | USART2 RX | Analog | Receives one-byte host commands: `S` capture, `P` ping. |
| PA6 | Input | TIM3 channel 1 | Digital | PWM input capture; jumper a PWM output here. |
| PA8 | Output | TIM1 channel 1 | Digital | 10 kHz PWM, 25% duty. |
| PA9 | Output | TIM1 channel 2 | Digital | 10 kHz PWM, 50% duty. |
| PA10 | Output | TIM1 channel 3 | Digital | 10 kHz PWM, 75% duty. |
| PA11 | Output | TIM1 channel 4 | Digital | 10 kHz PWM, 10% duty. |
| GND | — | Signal reference | Both | Join grounds for any external analog source. |
| 3V3 | Output supply | Board analog/digital rail | Analog test only | Measure first; never drive PA0/PA1 above VDDA. |

`Analog` and `Digital` identify mutually exclusive firmware builds, not runtime
switches. Analog mode uses TIM3 internally as the ADC trigger; digital mode
uses TIM3 channel 1 and PA6 for input capture. Do not connect external signals
above the MCU supply or below ground. For jumper wiring, see
[HARDWARE_ACCEPTANCE.md](HARDWARE_ACCEPTANCE.md).

## Data paths

### Analog

```text
host sends S
    ↓ USART2 RX / PA3
firmware starts ADC1 scan on PA0 and PA1
    ↓ TIM3 update trigger at 10 kHz
DMA2 fills an 8,192-u16 ring (4,096 pairs)
    ↓ firmware copies four half-ring chunks
static capture buffer: 8,192 pairs / 32 KiB
    ↓ USART2 TX / PA2: header + CRC-16 + payload
host validates frame and writes CSV
```

`PAIRS` is the count of time-aligned channel pairs; the DMA ring length is
measured in individual `u16` channel samples. RTT/defmt logging is separate
from USART2 and is read through the ST-Link with probe-rs.

### Digital

```text
Embassy executor
  ├─ pwm_task: TIM1 → PA8, PA9, PA10, PA11
  └─ capture_task: PA6 → TIM3 input capture → RTT measurements
```

Connect one output to PA6 at a time. TIM3 counts at 1 MHz, so a nominal 10 kHz
PWM period is about 100 ticks. RTT reports measured frequency, signed
frequency error in ppm, duty-cycle error from the nearest configured output,
and raw period/width ticks.
At 10 kHz, one timer tick is 1 us, so the period measurement changes in about
100 Hz (1%) steps; ppm is the arithmetic error unit, not a claim of ppm-level
hardware accuracy.

The firmware also paints unused main-stack space at startup and reports a
linker-bounded high-water estimate. A HardFault logs the stacked PC/LR and
Cortex-M fault-status registers over RTT.

## Source and configuration files

### Workspace root

| Path | Purpose |
|---|---|
| [`Cargo.toml`](../Cargo.toml) | Workspace members and shared dev/release profiles. |
| [`Cargo.lock`](../Cargo.lock) | Locked versions of workspace dependencies. |
| [`.cargo/config.toml`](../.cargo/config.toml) | Intentionally leaves the default target native so host crates build normally. |
| [`.gitignore`](../.gitignore) | Excludes build output and generated Renode files. |
| [`run.sh`](../run.sh) | Convenience entry point for builds, host tests, Docker checks, and Renode. |
| [`.github/workflows/ci.yml`](../.github/workflows/ci.yml) | Host tests, firmware feature builds, bootloader build, and memory-budget checks. |
| [`scripts/check-memory.sh`](../scripts/check-memory.sh) | Reports ELF text/data/BSS and enforces flash and static-RAM limits. |

### Embedded firmware

| Path | Purpose |
|---|---|
| [`firmware/src/main.rs`](../firmware/src/main.rs) | Clock setup, Embassy initialization, and compile-time selection of analog or digital mode. |
| [`firmware/src/analog.rs`](../firmware/src/analog.rs) | ADC1, TIM3 trigger, DMA2 ring, USART2 command handling, and framed capture transmit. |
| [`firmware/src/digital.rs`](../firmware/src/digital.rs) | TIM1 PWM output task and TIM3/PA6 input-capture task. |
| [`firmware/src/thermal_trace.rs`](../firmware/src/thermal_trace.rs) | Optional Cortex-M DWT workload profiler that emits CSV activity windows over USART2. |
| [`host/src/bin/thermal-trace.rs`](../host/src/bin/thermal-trace.rs) | Requests, validates, and saves the STM32F401 workload trace. |
| [`firmware/src/diagnostics.rs`](../firmware/src/diagnostics.rs) | Linker-symbol-bounded stack watermark and HardFault RTT reporting; does not use the fixed SRAM addresses in `health.rs`. |
| [`firmware/src/health.rs`](../firmware/src/health.rs) | Experimental clock/RAM checks; not included in the running firmware. Its fixed RAM addresses are unsafe to enable without a linker-layout redesign. |
| [`firmware/src/mpu.rs`](../firmware/src/mpu.rs) | Experimental direct MPU register setup; not called by current startup. |
| [`firmware/Cargo.toml`](../firmware/Cargo.toml) | Firmware dependencies and mutually exclusive `analog`/`digital` features. |
| [`firmware/.cargo/config.toml`](../firmware/.cargo/config.toml) | Cortex-M target, linker, probe-rs runner, and defmt configuration. |
| [`firmware/build.rs`](../firmware/build.rs) | Copies `memory.x` into Cargo's build output and adds it to the linker search path. |
| [`firmware/memory.x`](../firmware/memory.x) | Places the application at `0x0800_8000` and defines its 480 KiB flash / 96 KiB SRAM regions. |

### Bootloader

| Path | Purpose |
|---|---|
| [`bootloader/src/main.rs`](../bootloader/src/main.rs) | Checks the application stack pointer/reset vector, sets VTOR, and branches to the app. |
| [`bootloader/Cargo.toml`](../bootloader/Cargo.toml) | Small bootloader dependency set. |
| [`bootloader/.cargo/config.toml`](../bootloader/.cargo/config.toml) | Cortex-M target and linker configuration, without firmware RTT linker flags. |
| [`bootloader/build.rs`](../bootloader/build.rs) | Copies the bootloader memory map into the linker search path. |
| [`bootloader/memory.x`](../bootloader/memory.x) | Reserves the first 32 KiB flash for the bootloader and defines SRAM. |

This bootloader is a vector-table sanity check, not a secure-boot or firmware
update implementation.

### Shared code and host tool

| Path | Purpose |
|---|---|
| [`shared/src/lib.rs`](../shared/src/lib.rs) | `no_std` library root shared by firmware and host. |
| [`shared/src/frame.rs`](../shared/src/frame.rs) | Capture-frame header, bounds checks, and CRC-16/CCITT-FALSE implementation. |
| [`shared/src/capture.rs`](../shared/src/capture.rs) | Safe payload-pair decoding, ADC-count conversion, and pure PWM frequency/duty error calculations, with host-runnable tests. |
| [`shared/Cargo.toml`](../shared/Cargo.toml) | Manifest for the `no_std` shared library. |
| [`host/src/main.rs`](../host/src/main.rs) | Serial capture CLI; sends `S`, verifies the frame CRC, prints a summary, and writes CSV. |
| [`host/Cargo.toml`](../host/Cargo.toml) | Manifest for the native `capture` command. |

### Documentation and optional tooling

| Path | Purpose |
|---|---|
| [`README.md`](../README.md) | Project summary, build/test commands, and links to the detailed guides. |
| [`docs/DEBUGGING.md`](DEBUGGING.md) | Embassy runtime model and probe-rs build, flash, RTT, and debug workflow. |
| [`docs/HARDWARE_ACCEPTANCE.md`](HARDWARE_ACCEPTANCE.md) | Safe analog-input, UART-frame, and PWM-loopback checks. |
| [`renode/run-f401.sh`](../renode/run-f401.sh) | Generates a Renode platform, boots the analog ELF, and connects USART2 to a PTY. |
| [`renode/f401-sil.resc`](../renode/f401-sil.resc) | Renode machine setup script/template. |
| [`renode/generated/`](../renode/generated/) | Generated Renode platform descriptions and logs; normally do not edit by hand. |
| [`container/compose.yaml`](../container/compose.yaml) | Optional container workflows for serial tools and probe-rs flashing. |
| [`container/Dockerfile`](../container/Dockerfile) | Images used by the optional Compose workflows. |
| [`container/init-docker.sh`](../container/init-docker.sh) | Older direct-Docker helper for build, serial, and flash operations. |
| [`shared/Screenshot 2026-04-17 at 20.36.45.png`](../shared/Screenshot%202026-04-17%20at%2020.36.45.png) | Image asset; not used by the Rust build. |

The top-level [`src/`](../src/) directory contains older HIL/fault-injection
prototype modules. It is **not a workspace member** in the root manifest and
is not built or tested by the commands above; do not confuse it with the active
`host/` capture tool.

| Path | Purpose/status |
|---|---|
| [`src/bus.rs`](../src/bus.rs) | Maps byte streams into simulated UART, CAN, SPI, or I²C transactions. |
| [`src/scenario.rs`](../src/scenario.rs) | YAML scenario replay; references an older protocol/parser API and is not integrated. |
| [`src/transport.rs`](../src/transport.rs) | Simulated and serial transport abstractions for the prototype. |
