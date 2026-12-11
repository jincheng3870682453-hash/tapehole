// tapehole engine: replays a recorded program and gates the input holes.
//
// A recording is a plain-text list of the instructions a program actually ran.
// Where the program asked a human for something, the tape holds an INPUT
// instruction. In front of that hole sits a small gate: it looks at what was
// typed, decides what the type is, and refuses anything that does not fit.
// The program only ever sees a typed value, never raw text.
//
// The tape is compiled into this executable, so it runs on its own: no
// interpreter, no side-car files.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{self, Write};

/// A range: the numbers a for loop walks over.
#[derive(Clone, Debug, PartialEq)]
struct RangeVal {
    start: i64,
    stop: i64,
    step: i64,
    pos: i64,
}

impl RangeVal {
    /// The next number of the range, if there is one left.
    fn next_value(&self) -> Option<i64> {
        if self.step > 0 {
            if self.pos < self.stop {
                Some(self.pos)
            } else {
                None
            }
        } else if self.step < 0 {
            if self.pos > self.stop {
                Some(self.pos)
            } else {
                None
            }
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Value {
    I(i64),
    F(f64),
    B(bool),
    S(String),
    R(RangeVal),
    N,
}

/// The type a hole expects. The tape records what the original program was
/// going to convert to. A type table can override it at run time, so the same
/// executable can take a different type without being recorded again.
#[derive(Clone, Copy, Debug, PartialEq)]
enum HoleType {
    Int,
    Float,
    Str,
    Bool,
}

impl HoleType {
    fn parse(s: &str) -> Option<HoleType> {
        match s {
            "int" => Some(HoleType::Int),
            "float" => Some(HoleType::Float),
            "str" => Some(HoleType::Str),
            "bool" => Some(HoleType::Bool),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            HoleType::Int => "int",
            HoleType::Float => "float",
            HoleType::Str => "str",
            HoleType::Bool => "bool",
        }
    }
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
        Value::R(r) => format!("range({}, {}, {})", r.start, r.stop, r.step),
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
        Value::R(_) => 0.0,
        Value::N => 0.0,
    }
}

/// A range needs whole numbers.
fn whole(v: &Value) -> i64 {
    match v {
        Value::I(i) => *i,
        _ => {
            eprintln!("[engine] a range needs whole numbers");
            std::process::exit(2);
        }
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
        ("//", Value::I(x), Value::I(y)) => Value::I(floor_div(*x, *y)),
        ("%", Value::I(x), Value::I(y)) => Value::I(floor_mod(*x, *y)),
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

/// Division that rounds down, the way Python does it.
fn floor_div(a: i64, b: i64) -> i64 {
    let q = a / b;
    let r = a % b;
    if r != 0 && ((r < 0) != (b < 0)) {
        q - 1
    } else {
        q
    }
}

/// The rest of a division, with the sign of the divisor, like Python.
fn floor_mod(a: i64, b: i64) -> i64 {
    a - floor_div(a, b) * b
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

/// The gate in front of the input hole.
///
/// This is the small piece of interpreter that sits between the human and the
/// program. It decides what was typed and refuses anything that is not the
/// type the program needs, so the program never has to deal with bad text.
fn convert_input(raw: &str, wanted: HoleType) -> Result<Value, String> {
    let text = raw.trim();
    match wanted {
        HoleType::Int => match text.parse::<i64>() {
            Ok(v) => Ok(Value::I(v)),
            Err(_) => Err(format!(
                "not a valid integer: {:?} (this hole wants an int)",
                raw
            )),
        },
        HoleType::Float => match text.parse::<f64>() {
            Ok(v) => Ok(Value::F(v)),
            Err(_) => Err(format!(
                "not a valid decimal number: {:?} (this hole wants a float)",
                raw
            )),
        },
        HoleType::Bool => match text.to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "y" | "on" => Ok(Value::B(true)),
            "false" | "0" | "no" | "n" | "off" => Ok(Value::B(false)),
            _ => Err(format!(
                "not a valid boolean: {:?} (this hole wants true or false)",
                raw
            )),
        },
        HoleType::Str => Ok(Value::S(text.to_string())),
    }
}

/// Reads a type table: one "hole type" pair per line, "#" starts a comment.
///
/// This is what lets the type at a hole be changed without recording again:
/// ship one executable, point it at a different table, and the holes accept
/// different types.
fn load_type_table(path: &str) -> Result<HashMap<usize, HoleType>, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("cannot read {}: {:?}", path, e))?;
    let mut map: HashMap<usize, HoleType> = HashMap::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let idx = parts
            .next()
            .and_then(|s| s.parse::<usize>().ok())
            .ok_or_else(|| format!("{}:{}: expected a hole number", path, n + 1))?;
        let kind = parts
            .next()
            .ok_or_else(|| format!("{}:{}: expected a type name", path, n + 1))?;
        let t = HoleType::parse(kind)
            .ok_or_else(|| format!("{}:{}: unknown type {:?}", path, n + 1, kind))?;
        map.insert(idx, t);
    }
    Ok(map)
}

/// Reads the hole types out of a tape, in order.
fn holes_of(text: &str) -> Vec<HoleType> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut it = line.splitn(2, ' ');
        if it.next().unwrap_or("") != "INPUT" {
            continue;
        }
        let arg = it.next().unwrap_or("").trim();
        out.push(if arg.is_empty() {
            HoleType::Str
        } else {
            HoleType::parse(arg).unwrap_or(HoleType::Str)
        });
    }
    out
}

/// Where a jump goes: the line of the tape it names.
fn jump_to(line_at: &HashMap<usize, usize>, arg: &str) -> usize {
    match arg
        .trim()
        .parse::<usize>()
        .ok()
        .and_then(|n| line_at.get(&n))
    {
        Some(&i) => i,
        None => {
            eprintln!(
                "[engine] the tape jumps to a line that is not there: {}",
                arg
            );
            std::process::exit(2);
        }
    }
}

/// A jump needs a yes or no value. Anything else means a broken tape.
fn truthy(v: &Option<Value>) -> Option<bool> {
    match v {
        Some(Value::B(b)) => Some(*b),
        _ => None,
    }
}

fn main() {
    // The tape is compiled INTO the executable, so it runs on its own.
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
        println!("  tapehole                  run the embedded recording");
        println!("  tapehole <tape>           run the recording in <tape>");
        println!("  tapehole --types <file>   change the type at the input holes");
        println!("  tapehole --show-types     list the types of the input holes");
        println!("  tapehole --help           show this message");
        println!();
        println!("The type table holds one 'hole type' pair per line, for example:");
        println!("  0 int");
        println!("  1 float");
        println!("  # a comment");
        println!("Types: int, float, str, bool.");
        return;
    }

    // An optional type table changes what the input holes accept, so the same
    // executable can take a different type without being recorded again.
    let mut type_override: Option<HashMap<usize, HoleType>> = None;
    let mut show_types = false;
    let mut positional: Vec<String> = Vec::new();
    // args[0] is the path of this executable itself; skip it.
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--types" => {
                let path = match args.get(i + 1) {
                    Some(p) => p,
                    None => {
                        eprintln!("[engine] --types needs a file");
                        std::process::exit(1);
                    }
                };
                match load_type_table(path) {
                    Ok(m) => type_override = Some(m),
                    Err(msg) => {
                        eprintln!("[engine] {}", msg);
                        std::process::exit(1);
                    }
                }
                i += 2;
            }
            "--show-types" => {
                show_types = true;
                i += 1;
            }
            other => {
                positional.push(other.to_string());
                i += 1;
            }
        }
    }

    // A positional argument is a tape path. It must not be confused with
    // the option flags, which are handled above.
    let text = match positional.first() {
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

    if show_types {
        for (n, t) in holes_of(&text).iter().enumerate() {
            println!("hole {}: {}", n, t.name());
        }
        return;
    }

    let mut slots: Vec<Value> = Vec::new();
    let mut stack: Vec<Value> = Vec::new();
    let mut hole_index: usize = 0;

    // The tape is a list of instructions and a jump names a line of it.
    // The program counter walks that list, so a loop in the tape is a loop
    // in the program instead of a loop written out again and again.
    let mut prog: Vec<(usize, String, String)> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        let mut it = t.splitn(2, ' ');
        let op = it.next().unwrap_or("").to_string();
        let arg = it.next().unwrap_or("").trim().to_string();
        prog.push((n + 1, op, arg));
    }
    let mut line_at: HashMap<usize, usize> = HashMap::new();
    for (i, p) in prog.iter().enumerate() {
        line_at.insert(p.0, i);
    }

    let mut pc: usize = 0;
    while pc < prog.len() {
        let (_, op, arg) = prog[pc].clone();

        match op.as_str() {
            "SLOTS" => {
                let n: usize = arg.parse().unwrap();
                slots = vec![Value::I(0); n];
            }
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
                if matches!(arg.as_str(), "/" | "//" | "%") && to_f(&b) == 0.0 {
                    eprintln!("[engine] division by zero");
                    std::process::exit(2);
                }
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
                // ---- the hole, and the gate in front of it ----
                // The prompt sits on the stack as a string.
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
                let clean = clean_input_line(&line);

                // Which type does this hole want? The tape declares it; a
                // type table can override it so the same executable takes a
                // different type without being recorded again.
                let declared = if arg.is_empty() {
                    HoleType::Str
                } else {
                    match HoleType::parse(&arg) {
                        Some(t) => t,
                        None => {
                            eprintln!("[interceptor] unknown hole type {:?}", arg);
                            std::process::exit(2);
                        }
                    }
                };
                let wanted = type_override
                    .as_ref()
                    .and_then(|t| t.get(&hole_index).copied())
                    .unwrap_or(declared);
                hole_index += 1;

                // The gate: turn the text into a value of the wanted type.
                match convert_input(&clean, wanted) {
                    Ok(v) => stack.push(v),
                    Err(msg) => {
                        eprintln!("[interceptor] {}", msg);
                        eprintln!("[interceptor] blocked here, the program did not continue");
                        std::process::exit(2);
                    }
                }
            }
            "TOINT" => {
                // a conversion the original program did on an already typed value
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
            "RANGE" => {
                // the bounds sit on the stack: stop, then start, then step
                let n: usize = arg.parse().unwrap();
                let r = match n {
                    1 => {
                        let stop = stack.pop().expect("stack underflow");
                        RangeVal {
                            start: 0,
                            stop: whole(&stop),
                            step: 1,
                            pos: 0,
                        }
                    }
                    2 => {
                        let stop = stack.pop().expect("stack underflow");
                        let start = stack.pop().expect("stack underflow");
                        let s = whole(&start);
                        RangeVal {
                            start: s,
                            stop: whole(&stop),
                            step: 1,
                            pos: s,
                        }
                    }
                    _ => {
                        let step = stack.pop().expect("stack underflow");
                        let stop = stack.pop().expect("stack underflow");
                        let start = stack.pop().expect("stack underflow");
                        let s = whole(&start);
                        RangeVal {
                            start: s,
                            stop: whole(&stop),
                            step: whole(&step),
                            pos: s,
                        }
                    }
                };
                stack.push(Value::R(r));
            }
            "ITER" => {
                let v = stack.pop().expect("stack underflow");
                match v {
                    Value::R(r) => {
                        let mut it = r.clone();
                        it.pos = it.start;
                        stack.push(Value::R(it));
                    }
                    _ => {
                        eprintln!("[engine] only a range can be looped over");
                        std::process::exit(2);
                    }
                }
            }
            "FORITER" => {
                let r = match stack.last() {
                    Some(Value::R(r)) => r.clone(),
                    _ => {
                        eprintln!("[engine] only a range can be looped over");
                        std::process::exit(2);
                    }
                };
                match r.next_value() {
                    Some(x) => {
                        let step = r.step;
                        let n = stack.len();
                        if let Some(Value::R(r2)) = stack.get_mut(n - 1) {
                            r2.pos += step;
                        }
                        stack.push(Value::I(x));
                    }
                    None => {
                        // no numbers left: drop the iterator, leave None
                        stack.pop();
                        stack.push(Value::N);
                        pc = jump_to(&line_at, &arg);
                        continue;
                    }
                }
            }
            "JMP" => {
                pc = jump_to(&line_at, &arg);
                continue;
            }
            "JMPF" => {
                let v = stack.pop();
                match truthy(&v) {
                    Some(false) => {
                        pc = jump_to(&line_at, &arg);
                        continue;
                    }
                    Some(true) => {}
                    None => {
                        eprintln!("[engine] a jump needs a yes or no value");
                        std::process::exit(2);
                    }
                }
            }
            "JMPT" => {
                let v = stack.pop();
                match truthy(&v) {
                    Some(true) => {
                        pc = jump_to(&line_at, &arg);
                        continue;
                    }
                    Some(false) => {}
                    None => {
                        eprintln!("[engine] a jump needs a yes or no value");
                        std::process::exit(2);
                    }
                }
            }
            "UNREC" => {
                eprintln!("[engine] this branch was never recorded: {}", arg);
                eprintln!("[engine] blocked here, the program did not continue");
                std::process::exit(2);
            }
            "RET" => break,
            _ => {}
        }
        pc += 1;
    }
    let _ = io::stdout().flush();
}

/// The type check the interceptor performs when the program converts a value
/// that was typed earlier.
fn parse_int(raw: &str) -> Result<Value, String> {
    match raw.trim().parse::<i64>() {
        Ok(v) => Ok(Value::I(v)),
        Err(_) => Err(format!("not a valid integer: {:?}", raw)),
    }
}

/// The type check the interceptor performs when the program converts a value
/// that was typed earlier.
fn parse_float(raw: &str) -> Result<Value, String> {
    match raw.trim().parse::<f64>() {
        Ok(v) => Ok(Value::F(v)),
        Err(_) => Err(format!("not a valid decimal number: {:?}", raw)),
    }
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
    fn a_range_walks_over_its_numbers() {
        let up = RangeVal {
            start: 0,
            stop: 5,
            step: 1,
            pos: 0,
        };
        assert_eq!(up.next_value(), Some(0));
        let by_two = RangeVal {
            start: 2,
            stop: 8,
            step: 2,
            pos: 2,
        };
        assert_eq!(by_two.next_value(), Some(2));
        let down = RangeVal {
            start: 8,
            stop: 2,
            step: -2,
            pos: 8,
        };
        assert_eq!(down.next_value(), Some(8));
        let empty = RangeVal {
            start: 0,
            stop: 0,
            step: 1,
            pos: 0,
        };
        assert_eq!(empty.next_value(), None);
        let past = RangeVal {
            start: 0,
            stop: 3,
            step: 1,
            pos: 3,
        };
        assert_eq!(past.next_value(), None);
    }

    #[test]
    fn division_rounds_down_the_way_python_does() {
        assert_eq!(arithmetic("//", &Value::I(7), &Value::I(3)), Value::I(2));
        assert_eq!(arithmetic("//", &Value::I(-7), &Value::I(2)), Value::I(-4));
        assert_eq!(arithmetic("//", &Value::I(7), &Value::I(-2)), Value::I(-4));
        assert_eq!(arithmetic("%", &Value::I(7), &Value::I(-2)), Value::I(-1));
        assert_eq!(arithmetic("%", &Value::I(-7), &Value::I(2)), Value::I(1));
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
    fn the_gate_accepts_valid_integers() {
        assert_eq!(convert_input("42", HoleType::Int), Ok(Value::I(42)));
        assert_eq!(convert_input("  7  ", HoleType::Int), Ok(Value::I(7)));
        assert_eq!(convert_input("-3", HoleType::Int), Ok(Value::I(-3)));
    }

    #[test]
    fn the_gate_rejects_a_bad_integer() {
        assert!(convert_input("abc", HoleType::Int).is_err());
        assert!(convert_input("3.5", HoleType::Int).is_err());
        assert!(convert_input("", HoleType::Int).is_err());
        assert!(convert_input("1 2", HoleType::Int).is_err());
    }

    #[test]
    fn the_gate_accepts_valid_decimals() {
        assert_eq!(convert_input("1.5", HoleType::Float), Ok(Value::F(1.5)));
        assert_eq!(
            convert_input("  2.25 ", HoleType::Float),
            Ok(Value::F(2.25))
        );
        assert_eq!(convert_input("10", HoleType::Float), Ok(Value::F(10.0)));
    }

    #[test]
    fn the_gate_rejects_a_bad_decimal() {
        assert!(convert_input("abc", HoleType::Float).is_err());
        assert!(convert_input("2.5.7", HoleType::Float).is_err());
        assert!(convert_input("", HoleType::Float).is_err());
    }

    #[test]
    fn the_gate_understands_booleans() {
        assert_eq!(convert_input("true", HoleType::Bool), Ok(Value::B(true)));
        assert_eq!(convert_input("YES", HoleType::Bool), Ok(Value::B(true)));
        assert_eq!(convert_input("0", HoleType::Bool), Ok(Value::B(false)));
        assert!(convert_input("maybe", HoleType::Bool).is_err());
    }

    #[test]
    fn the_gate_keeps_text_as_text() {
        assert_eq!(
            convert_input("bob", HoleType::Str),
            Ok(Value::S("bob".into()))
        );
        assert_eq!(
            convert_input(" 3.5 ", HoleType::Str),
            Ok(Value::S("3.5".into()))
        );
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
    fn values_format_the_way_python_prints_them() {
        assert_eq!(fmt_value(&Value::I(40)), "40");
        assert_eq!(fmt_value(&Value::F(9.0)), "9.0");
        assert_eq!(fmt_value(&Value::F(2.25)), "2.25");
        assert_eq!(fmt_value(&Value::B(true)), "True");
        assert_eq!(fmt_value(&Value::N), "None");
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
    fn the_holes_of_a_tape_are_read_in_order() {
        let tape =
            "SLOTS 3\nC s 6e203d20\nINPUT int\nSTORED 0\nC s 6e203d20\nINPUT str\nSTORED 1\n";
        assert_eq!(holes_of(tape), vec![HoleType::Int, HoleType::Str]);
    }

    #[test]
    fn a_type_table_overrides_the_declared_type() {
        let dir = std::env::temp_dir().join("tapehole_type_table_test");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("types.txt");
        std::fs::write(&file, "# comment\n0 float\n1 str\n").unwrap();
        let map = load_type_table(file.to_str().unwrap()).unwrap();
        assert_eq!(map.get(&0), Some(&HoleType::Float));
        assert_eq!(map.get(&1), Some(&HoleType::Str));
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_jump_finds_the_line_it_names() {
        let mut at: HashMap<usize, usize> = HashMap::new();
        at.insert(1, 0);
        at.insert(9, 3);
        assert_eq!(jump_to(&at, "9"), 3);
        assert_eq!(jump_to(&at, " 1 "), 0);
    }

    #[test]
    fn a_jump_needs_a_yes_or_no_value() {
        assert_eq!(truthy(&Some(Value::B(true))), Some(true));
        assert_eq!(truthy(&Some(Value::B(false))), Some(false));
        assert_eq!(truthy(&Some(Value::I(1))), None);
        assert_eq!(truthy(&None), None);
    }

    #[test]
    fn a_bad_type_table_is_rejected() {
        let dir = std::env::temp_dir().join("tapehole_type_table_bad_test");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("types.txt");
        std::fs::write(&file, "0 banana\n").unwrap();
        assert!(load_type_table(file.to_str().unwrap()).is_err());
        let _ = std::fs::remove_file(&file);
    }
}
