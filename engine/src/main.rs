// Native engine with a Rust interceptor sitting on the input hole.
use std::env;
use std::fs;
use std::io::{self, Write};

#[derive(Clone, Debug, PartialEq)]
enum Value {
    I(i64),
    F(f64),
    B(bool),
    S(String),
    N,
}

fn fmt_value(v: &Value) -> String {
    match v {
        Value::I(i) => i.to_string(),
        Value::F(f) => {
            if f.fract() == 0.0 && f.abs() < 1e15 {
                format!("{:.1}", f)
            } else {
                format!("{}", f)
            }
        }
        Value::B(b) => {
            if *b {
                "True".to_string()
            } else {
                "False".to_string()
            }
        }
        Value::S(s) => s.clone(),
        Value::N => "None".to_string(),
    }
}

fn to_f(v: &Value) -> f64 {
    match v {
        Value::I(i) => *i as f64,
        Value::F(f) => *f,
        Value::B(b) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        Value::S(_) => 0.0,
        Value::N => 0.0,
    }
}

fn hex_decode(s: &str) -> String {
    let bytes: Vec<u8> = (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap_or(0))
        .collect();
    String::from_utf8_lossy(&bytes).to_string()
}

/// Arithmetic on two recorded values. Integer inputs keep integer results;
/// anything else falls back to floating point, like CPython does.
fn arithmetic(op: &str, a: &Value, b: &Value) -> Value {
    match (op, a, b) {
        ("+", Value::I(x), Value::I(y)) => Value::I(x + y),
        ("-", Value::I(x), Value::I(y)) => Value::I(x - y),
        ("*", Value::I(x), Value::I(y)) => Value::I(x * y),
        ("//", Value::I(x), Value::I(y)) => Value::I(x.div_euclid(*y)),
        ("%", Value::I(x), Value::I(y)) => Value::I(x.rem_euclid(*y)),
        _ => {
            let x = to_f(a);
            let y = to_f(b);
            match op {
                "+" => Value::F(x + y),
                "-" => Value::F(x - y),
                "*" => Value::F(x * y),
                "/" => Value::F(x / y),
                "//" => Value::F((x / y).floor()),
                "%" => Value::F(x - (x / y).floor() * y),
                _ => panic!("unknown op {}", op),
            }
        }
    }
}

/// Comparison of two recorded values.
fn compare(op: &str, a: &Value, b: &Value) -> bool {
    match op {
        "<" => to_f(a) < to_f(b),
        ">" => to_f(a) > to_f(b),
        "<=" => to_f(a) <= to_f(b),
        ">=" => to_f(a) >= to_f(b),
        "==" => to_f(a) == to_f(b),
        "!=" => to_f(a) != to_f(b),
        _ => panic!("unknown cmp {}", op),
    }
}

/// The type check the interceptor performs at the input hole.
fn parse_int(raw: &str) -> Result<Value, String> {
    match raw.trim().parse::<i64>() {
        Ok(v) => Ok(Value::I(v)),
        Err(_) => Err(format!("not a valid integer: {:?}", raw)),
    }
}

/// The type check the interceptor performs at the input hole.
fn parse_float(raw: &str) -> Result<Value, String> {
    match raw.trim().parse::<f64>() {
        Ok(v) => Ok(Value::F(v)),
        Err(_) => Err(format!("not a valid decimal number: {:?}", raw)),
    }
}

/// Strips a UTF-8 BOM a Windows shell may prepend, plus surrounding blanks.
fn clean_input_line(line: &str) -> String {
    line.trim_start_matches('\u{feff}').trim().to_string()
}

/// The line ending the local Python would use. Python writes CRLF on Windows
/// and LF everywhere else, so the engine has to follow the same rule to stay
/// byte-identical with the original program.
fn line_ending() -> &'static str {
    if cfg!(windows) {
        "\r\n"
    } else {
        "\n"
    }
}

fn main() {
    // The tape is compiled INTO the executable, so the EXE runs on its own.
    // Passing a path as argument 1 still lets you run a different recording.
    let embedded: &str = include_str!(concat!(env!("OUT_DIR"), "/tape.txt"));

    let args: Vec<String> = env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("tapehole {}", env!("CARGO_PKG_VERSION"));
        println!();
        println!("Runs a recorded program. The program is normally baked");
        println!("into this executable; a tape path may be given to run another one.");
        println!();
        println!("Usage:");
        println!("  tapehole            run the embedded recording");
        println!("  tapehole <tape>     run the recording in <tape>");
        println!("  tapehole --help     show this message");
        return;
    }
    let text = match args.get(1) {
        Some(path) => match fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("[engine] cannot read tape file {}: {:?}", path, e);
                std::process::exit(1);
            }
        },
        None => embedded.to_string(),
    };
    if text.trim().is_empty() {
        eprintln!("[engine] no program is embedded in this executable");
        eprintln!("[engine] pass a tape file path as the first argument");
        std::process::exit(1);
    }

    let mut slots: Vec<Value> = Vec::new();
    let mut stack: Vec<Value> = Vec::new();

    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let mut it = line.splitn(2, ' ');
        let op = it.next().unwrap_or("");
        let arg = it.next().unwrap_or("").trim().to_string();

        if op == "SLOTS" {
            let n: usize = arg.parse().unwrap();
            slots = vec![Value::I(0); n];
            continue;
        }

        match op {
            "C" => {
                let mut p = arg.splitn(2, ' ');
                let ty = p.next().unwrap_or("n");
                let v = p.next().unwrap_or("");
                let val = match ty {
                    "i" => Value::I(v.parse::<i64>().unwrap()),
                    "f" => Value::F(v.parse::<f64>().unwrap()),
                    "b" => Value::B(v == "1"),
                    "s" => Value::S(hex_decode(v)),
                    "n" => Value::N,
                    _ => Value::S(String::new()),
                };
                stack.push(val);
            }
            "LOADD" => {
                let i: usize = arg.parse().unwrap();
                stack.push(slots[i].clone());
            }
            "STORED" => {
                let i: usize = arg.parse().unwrap();
                let v = stack.pop().expect("stack underflow");
                slots[i] = v;
            }
            "OP" => {
                let b = stack.pop().expect("stack underflow");
                let a = stack.pop().expect("stack underflow");
                stack.push(arithmetic(&arg, &a, &b));
            }
            "CMP" => {
                let b = stack.pop().expect("stack underflow");
                let a = stack.pop().expect("stack underflow");
                stack.push(Value::B(compare(&arg, &a, &b)));
            }
            "P" => {
                stack.pop();
            }
            "PRINT" => {
                let n: usize = arg.parse().unwrap();
                let mut vals = Vec::new();
                for _ in 0..n {
                    vals.push(stack.pop().expect("stack underflow"));
                }
                vals.reverse();
                let s: Vec<String> = vals.iter().map(fmt_value).collect();
                // print immediately so the order matches the original program
                // the line ending follows the platform, like Python's own print
                print!("{}{}", s.join(" "), line_ending());
                let _ = io::stdout().flush();
                // Python leaves a None on the stack after the call; the
                // recorder emits a matching "P" to drop it later
                stack.push(Value::N);
            }
            "INPUT" => {
                // ---- the Rust interceptor sits right here ----
                let prompt = match stack.pop() {
                    Some(Value::S(s)) => s,
                    Some(other) => fmt_value(&other),
                    None => String::new(),
                };
                print!("{}", prompt);
                let _ = io::stdout().flush();
                let mut line = String::new();
                if io::stdin().read_line(&mut line).unwrap_or(0) == 0 {
                    eprintln!("[interceptor] no input received, aborting");
                    std::process::exit(2);
                }
                // strip a possible UTF-8 BOM that a Windows shell may prepend
                stack.push(Value::S(clean_input_line(&line)));
            }
            "TOINT" => {
                // ---- type check happens here, in native code ----
                let raw = match stack.pop() {
                    Some(Value::S(s)) => s,
                    Some(other) => fmt_value(&other),
                    None => String::new(),
                };
                match parse_int(&raw) {
                    Ok(v) => stack.push(v),
                    Err(msg) => {
                        eprintln!("[interceptor] {}", msg);
                        eprintln!("[interceptor] blocked here, the program did not continue");
                        std::process::exit(2);
                    }
                }
            }
            "TOFLOAT" => {
                // ---- type check happens here, in native code ----
                let raw = match stack.pop() {
                    Some(Value::S(s)) => s,
                    Some(other) => fmt_value(&other),
                    None => String::new(),
                };
                match parse_float(&raw) {
                    Ok(v) => stack.push(v),
                    Err(msg) => {
                        eprintln!("[interceptor] {}", msg);
                        eprintln!("[interceptor] blocked here, the program did not continue");
                        std::process::exit(2);
                    }
                }
            }
            "RET" => break,
            _ => {}
        }
    }
    let _ = io::stdout().flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_arithmetic_stays_integer() {
        assert_eq!(arithmetic("+", &Value::I(2), &Value::I(3)), Value::I(5));
        assert_eq!(arithmetic("-", &Value::I(2), &Value::I(3)), Value::I(-1));
        assert_eq!(arithmetic("*", &Value::I(4), &Value::I(3)), Value::I(12));
        assert_eq!(arithmetic("//", &Value::I(7), &Value::I(3)), Value::I(2));
        assert_eq!(arithmetic("%", &Value::I(7), &Value::I(3)), Value::I(1));
    }

    #[test]
    fn mixing_int_and_float_falls_back_to_float() {
        assert_eq!(arithmetic("*", &Value::I(2), &Value::F(1.5)), Value::F(3.0));
        assert_eq!(arithmetic("+", &Value::F(1.5), &Value::I(2)), Value::F(3.5));
    }

    #[test]
    fn comparisons_work_across_types() {
        assert!(compare("<", &Value::I(1), &Value::I(2)));
        assert!(!compare("<", &Value::I(2), &Value::I(1)));
        assert!(compare(">", &Value::F(2.5), &Value::F(1.5)));
        assert!(compare("==", &Value::I(3), &Value::F(3.0)));
    }

    #[test]
    fn the_interceptor_accepts_valid_integers() {
        assert_eq!(parse_int("42"), Ok(Value::I(42)));
        assert_eq!(parse_int("  7  "), Ok(Value::I(7)));
        assert_eq!(parse_int("-3"), Ok(Value::I(-3)));
    }

    #[test]
    fn the_interceptor_rejects_everything_else() {
        assert!(parse_int("abc").is_err());
        assert!(parse_int("3.5").is_err());
        assert!(parse_int("").is_err());
        assert!(parse_int("1 2").is_err());
    }

    #[test]
    fn the_interceptor_accepts_valid_decimals() {
        assert_eq!(parse_float("1.5"), Ok(Value::F(1.5)));
        assert_eq!(parse_float("  2.25 "), Ok(Value::F(2.25)));
        assert_eq!(parse_float("10"), Ok(Value::F(10.0)));
    }

    #[test]
    fn the_interceptor_rejects_bad_decimals() {
        assert!(parse_float("abc").is_err());
        assert!(parse_float("2.5.7").is_err());
        assert!(parse_float("").is_err());
    }

    #[test]
    fn a_bom_and_blanks_are_stripped_from_input() {
        assert_eq!(clean_input_line("\u{feff}42\r\n"), "42");
        assert_eq!(clean_input_line("  42  "), "42");
        assert_eq!(clean_input_line("\u{feff}李雷"), "李雷");
    }

    #[test]
    fn strings_survive_the_hex_round_trip() {
        assert_eq!(hex_decode("6e616d65203d20"), "name = ");
        assert_eq!(hex_decode("e69d8ee99bb7"), "李雷");
    }

    #[test]
    fn the_line_ending_follows_the_platform() {
        if cfg!(windows) {
            assert_eq!(line_ending(), "\r\n");
        } else {
            assert_eq!(line_ending(), "\n");
        }
    }

    #[test]
    fn values_format_the_way_python_prints_them() {
        assert_eq!(fmt_value(&Value::I(40)), "40");
        assert_eq!(fmt_value(&Value::F(9.0)), "9.0");
        assert_eq!(fmt_value(&Value::F(2.25)), "2.25");
        assert_eq!(fmt_value(&Value::B(true)), "True");
        assert_eq!(fmt_value(&Value::N), "None");
    }
}
