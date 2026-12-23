use std::{
    env,
    error::Error,
    fs::File,
    io::{self, BufWriter, Write},
    process::ExitCode,
    time::Duration,
};

use serialport::{ClearBuffer, SerialPort};

const BAUD: u32 = 921_600;
const HEADER: &str = "phase,duration_s,active_cycles,integer_instructions,memory_instructions,multiply_instructions,branch_instructions,cpu_bit_toggles,gpio_toggles,peripheral_events,power_pcb_w";
const PHASES: [&str; 4] = ["integer", "memory", "branch", "gpio_switching"];
const MAX_LINE_BYTES: usize = 512;

struct Args {
    port: String,
    output: String,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let args = parse_args()?;
    let mut port = serialport::new(&args.port, BAUD)
        .timeout(Duration::from_secs(15))
        .open()
        .map_err(|error| format!("could not open {}: {error}", args.port))?;
    port.clear(ClearBuffer::Input)?;
    port.write_all(b"S")?;
    port.flush()?;

    let header = read_line(port.as_mut())?;
    validate_header(&header)?;
    let mut output = BufWriter::new(File::create(&args.output)?);
    writeln!(output, "{header}")?;

    for expected_phase in PHASES {
        let row = read_line(port.as_mut())?;
        validate_phase_row(&row, expected_phase)?;
        writeln!(output, "{row}")?;
    }

    output.flush()?;
    eprintln!("wrote STM32F401 activity trace to {}", args.output);
    Ok(())
}

fn parse_args() -> Result<Args, Box<dyn Error>> {
    let mut port = None;
    let mut output = None;
    let mut args = env::args().skip(1);
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--port" => port = Some(args.next().ok_or("--port needs a value")?),
            "--out" => output = Some(args.next().ok_or("--out needs a value")?),
            "-h" | "--help" => {
                println!("usage: thermal-trace --port <serial-port> --out <trace.csv>");
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}").into()),
        }
    }
    Ok(Args {
        port: port.ok_or("missing --port")?,
        output: output.ok_or("missing --out")?,
    })
}

fn read_line(port: &mut dyn SerialPort) -> Result<String, Box<dyn Error>> {
    let mut bytes = Vec::new();
    loop {
        let mut byte = [0];
        port.read_exact(&mut byte)?;
        if byte[0] == b'\n' {
            break;
        }
        if bytes.len() >= MAX_LINE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "thermal trace line exceeds the size limit",
            )
            .into());
        }
        bytes.push(byte[0]);
    }
    let line = String::from_utf8(bytes)?;
    Ok(line.trim_end_matches('\r').to_owned())
}

fn validate_header(header: &str) -> Result<(), Box<dyn Error>> {
    if header != HEADER {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unexpected thermal trace header: {header}"),
        )
        .into());
    }
    Ok(())
}

fn validate_phase_row(row: &str, expected_phase: &str) -> Result<(), Box<dyn Error>> {
    let fields: Vec<&str> = row.split(',').collect();
    if fields.len() != 11 || fields[0] != expected_phase {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("expected an 11-column '{expected_phase}' trace row"),
        )
        .into());
    }
    let duration_s = fields[1].parse::<f64>()?;
    let active_cycles = fields[2].parse::<u32>()?;
    let gpio_toggles = fields[8].parse::<u64>()?;
    if !duration_s.is_finite() || duration_s <= 0.0 || active_cycles == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("'{expected_phase}' trace row has invalid timing"),
        )
        .into());
    }
    if expected_phase == "gpio_switching" && gpio_toggles == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "GPIO workload reported no pin transitions",
        )
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_complete_trace_rows() {
        let row = "gpio_switching,5.000000000,420000000,0,0,0,0,25000000,400000,0,0.0";
        assert!(validate_phase_row(row, "gpio_switching").is_ok());
    }

    #[test]
    fn rejects_wrong_phase_and_malformed_timing() {
        let wrong_phase = "memory,5.000000000,420000000,0,0,0,0,0,0,0,0.0";
        assert!(validate_phase_row(wrong_phase, "integer").is_err());

        let invalid_duration = "integer,NaN,420000000,0,0,0,0,0,0,0,0.0";
        assert!(validate_phase_row(invalid_duration, "integer").is_err());
    }
}
