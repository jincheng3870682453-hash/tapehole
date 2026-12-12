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
//
// The tape is read once and turned into a vector of instructions. Running it
// is then a jump table and a stack, with no text handling and no allocation
// in the loop. That is what makes the replay quicker than the original.

use std::cell::RefCell;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::rc::Rc;

/// Asking the console about itself, on Windows.
///
/// The console a program is given tells how the program was started: a
/// console that was made for one program alone means it was opened from
/// the file manager, and a console the shell is part of means it was
/// typed at a prompt.
#[cfg(windows)]
mod console {
    use core::ffi::c_void;

    unsafe extern "system" {
        fn GetStdHandle(which: u32) -> *mut c_void;
        fn GetFileType(handle: *mut c_void) -> u32;
        fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
    }

    const STD_INPUT_HANDLE: u32 = 0xFFFF_FFF6;
    const FILE_TYPE_CHAR: u32 = 0x0002;

    /// Whether what the program reads is a terminal.
    pub fn reads_from_a_terminal() -> bool {
        unsafe { GetFileType(GetStdHandle(STD_INPUT_HANDLE)) == FILE_TYPE_CHAR }
    }

    /// How many programs share the console this one sits in.
    pub fn programs_in_the_console() -> u32 {
        let mut list = [0u32; 8];
        unsafe { GetConsoleProcessList(list.as_mut_ptr(), list.len() as u32) }
    }
}

#[cfg(not(windows))]
mod console {
    pub fn reads_from_a_terminal() -> bool {
        false
    }

    pub fn programs_in_the_console() -> u32 {
        0
    }
}

/// Whether the program was opened by double-clicking it.
///
/// A terminal that is read from, and a console that holds this program
/// alone, together mean the file manager made a window for the program
/// and nothing else is in it.
fn opened_from_the_desktop() -> bool {
    console::reads_from_a_terminal() && console::programs_in_the_console() == 1
}

/// Keeps the window open so that the last words stay on screen.
///
/// A program that was started from a prompt leaves as soon as it is done.
/// A program that was opened by double-clicking would take its window with
/// it, so the window is held until someone presses Enter.
fn hold_the_window() {
    if !opened_from_the_desktop() {
        return;
    }
    print!("{}{}", line_ending(), "press Enter to close");
    let _ = io::stdout().flush();
    let mut line = String::new();
    let _ = io::stdin().read_line(&mut line);
    print!("{}", line_ending());
    let _ = io::stdout().flush();
}

/// Ends the program, holding the window open when it has to be held.
fn stop(code: i32) -> ! {
    hold_the_window();
    std::process::exit(code);
}

/// A value the program holds.
///
/// The two bulky kinds (text and a range) live behind a pointer, so a value
/// stays small. That matters more than it looks: the hot loop copies values
/// on every single instruction, and a big value makes every copy expensive.
#[derive(Clone, Debug, PartialEq)]
enum Value {
    I(i64),
    F(f64),
    B(bool),
    S(Rc<str>),
    R(Box<RangeVal>),
    L(List),
    LI(Rc<RefCell<ListIter>>),
    N,
}

/// A list: the things a program keeps together.
///
/// The list lives behind a pointer and is changed in place, so two names
/// for the same list see the same changes, the way Python does it.
type List = Rc<RefCell<Vec<Value>>>;

/// An iterator that walks over a list.
///
/// The position lives with the list, so a loop over a list that grows
/// while it is walked sees the new things, the way Python does it.
#[derive(Clone, Debug, PartialEq)]
struct ListIter {
    list: List,
    pos: usize,
}

impl ListIter {
    /// The next thing in the list, and the iterator moves on.
    fn take_next(&mut self) -> Option<Value> {
        let items = self.list.borrow();
        if self.pos < items.len() {
            let v = items[self.pos].clone();
            self.pos += 1;
            Some(v)
        } else {
            None
        }
    }
}

impl Value {
    /// Whether this is a list, or something that walks over one.
    fn is_list(&self) -> bool {
        matches!(self, Value::L(_) | Value::LI(_))
    }
}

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

    /// The next number of the range, and the range moves on.
    ///
    /// The range is walked in place. Copying it would mean a fresh piece
    /// of memory on every round of the loop, and a for loop has millions
    /// of rounds.
    fn take_next(&mut self) -> Option<i64> {
        let v = self.next_value()?;
        self.pos += self.step;
        Some(v)
    }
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

/// The arithmetic the tape can do.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Arith {
    Add,
    Sub,
    Mul,
    Div,
    FloorDiv,
    Mod,
}

impl Arith {
    fn parse(s: &str) -> Result<Arith, String> {
        Ok(match s {
            "+" => Arith::Add,
            "-" => Arith::Sub,
            "*" => Arith::Mul,
            "/" => Arith::Div,
            "//" => Arith::FloorDiv,
            "%" => Arith::Mod,
            other => return Err(format!("unknown operator {:?}", other)),
        })
    }

    /// The result of the operation on two whole numbers.
    ///
    /// This is the path a loop takes, so it does not build any values it
    /// does not need and never turns a whole number into a decimal.
    fn apply_int(self, x: i64, y: i64) -> Value {
        match self {
            Arith::Add => Value::I(x + y),
            Arith::Sub => Value::I(x - y),
            Arith::Mul => Value::I(x * y),
            Arith::FloorDiv => Value::I(floor_div(x, y)),
            Arith::Mod => Value::I(floor_mod(x, y)),
            Arith::Div => Value::F(x as f64 / y as f64),
        }
    }

    /// The result of the operation on two values.
    fn apply(self, a: &Value, b: &Value) -> Value {
        if a.is_list() || b.is_list() {
            eprintln!("[engine] this operation does not work on a list");
            stop(2);
        }
        match (self, a, b) {
            (Arith::Add, Value::I(x), Value::I(y)) => Value::I(x + y),
            (Arith::Sub, Value::I(x), Value::I(y)) => Value::I(x - y),
            (Arith::Mul, Value::I(x), Value::I(y)) => Value::I(x * y),
            (Arith::FloorDiv, Value::I(x), Value::I(y)) => Value::I(floor_div(*x, *y)),
            (Arith::Mod, Value::I(x), Value::I(y)) => Value::I(floor_mod(*x, *y)),
            (Arith::Add, Value::S(x), Value::S(y)) => {
                let mut out = x.to_string();
                out.push_str(y);
                Value::S(Rc::from(out.as_str()))
            }
            (Arith::Mul, Value::S(x), Value::I(n)) | (Arith::Mul, Value::I(n), Value::S(x)) => {
                if *n < 0 {
                    eprintln!("[engine] a text cannot be repeated a negative number of times");
                    stop(2);
                }
                Value::S(Rc::from(x.repeat(*n as usize).as_str()))
            }
            _ => {
                let x = to_f(a);
                let y = to_f(b);
                match self {
                    Arith::Add => Value::F(x + y),
                    Arith::Sub => Value::F(x - y),
                    Arith::Mul => Value::F(x * y),
                    Arith::Div => Value::F(x / y),
                    Arith::FloorDiv => Value::F((x / y).floor()),
                    Arith::Mod => Value::F(x - (x / y).floor() * y),
                }
            }
        }
    }
}

/// The comparisons the tape can do.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cmp {
    Lt,
    Gt,
    Le,
    Ge,
    Eq,
    Ne,
}

impl Cmp {
    fn parse(s: &str) -> Result<Cmp, String> {
        Ok(match s {
            "<" => Cmp::Lt,
            ">" => Cmp::Gt,
            "<=" => Cmp::Le,
            ">=" => Cmp::Ge,
            "==" => Cmp::Eq,
            "!=" => Cmp::Ne,
            other => return Err(format!("unknown comparison {:?}", other)),
        })
    }

    /// Whether the comparison holds.
    fn test(self, a: &Value, b: &Value) -> bool {
        if a.is_list() || b.is_list() {
            eprintln!("[engine] this comparison does not work on a list");
            stop(2);
        }
        match (a, b) {
            (Value::I(x), Value::I(y)) => self.test_int(*x, *y),
            (Value::S(x), Value::S(y)) => self.test_text(x.as_ref(), y.as_ref()),
            (Value::I(x), Value::F(y)) => self.test_int_float(*x, *y),
            (Value::F(x), Value::I(y)) => self.flip().test_int_float(*y, *x),
            _ => {
                let x = to_f(a);
                let y = to_f(b);
                match self {
                    Cmp::Lt => x < y,
                    Cmp::Gt => x > y,
                    Cmp::Le => x <= y,
                    Cmp::Ge => x >= y,
                    Cmp::Eq => x == y,
                    Cmp::Ne => x != y,
                }
            }
        }
    }

    /// Whether two whole numbers compare the way this comparison says.
    fn test_int(self, a: i64, b: i64) -> bool {
        match self {
            Cmp::Lt => a < b,
            Cmp::Gt => a > b,
            Cmp::Le => a <= b,
            Cmp::Ge => a >= b,
            Cmp::Eq => a == b,
            Cmp::Ne => a != b,
        }
    }

    /// Whether two pieces of text compare the way this comparison says.
    fn test_text(self, a: &str, b: &str) -> bool {
        match self {
            Cmp::Lt => a < b,
            Cmp::Gt => a > b,
            Cmp::Le => a <= b,
            Cmp::Ge => a >= b,
            Cmp::Eq => a == b,
            Cmp::Ne => a != b,
        }
    }

    /// Whether a whole number and a decimal compare the way this says.
    fn test_int_float(self, a: i64, b: f64) -> bool {
        if b.is_nan() {
            return match self {
                Cmp::Ne => true,
                _ => false,
            };
        }
        // a decimal that is really a whole number is compared as one, so
        // big numbers keep their exact value
        if b.fract() == 0.0 && b >= -(2f64.powi(63)) && b < 2f64.powi(63) {
            return self.test_int(a, b as i64);
        }
        let x = a as f64;
        match self {
            Cmp::Lt => x < b,
            Cmp::Gt => x > b,
            Cmp::Le => x <= b,
            Cmp::Ge => x >= b,
            Cmp::Eq => x == b,
            Cmp::Ne => x != b,
        }
    }

    /// The same comparison with its sense turned around.
    fn flip(self) -> Cmp {
        match self {
            Cmp::Lt => Cmp::Gt,
            Cmp::Gt => Cmp::Lt,
            Cmp::Le => Cmp::Ge,
            Cmp::Ge => Cmp::Le,
            Cmp::Eq => Cmp::Eq,
            Cmp::Ne => Cmp::Ne,
        }
    }
}

/// One instruction of the tape, already parsed.
#[derive(Clone, Debug)]
enum Op {
    Slots(usize),
    Const(Value),
    LoadSlot(usize),
    StoreSlot(usize),
    Arith(Arith),
    Compare(Cmp),
    Pop,
    Print(usize),
    Input(HoleType),
    ToInt,
    ToFloat,
    Range(usize),
    /// make a list of the n values on the stack
    List(usize),
    /// the thing at a place in a list
    Subscr,
    /// put a value into a list at a place
    StoreSubscr,
    /// how many things a list holds
    Len,
    /// add a value to the end of a list
    Append,
    Iter,
    ForIter(usize),
    Jmp(usize),
    JmpFalse(usize),
    JmpTrue(usize),
    /// slot[dst] = slot[a] <op> slot[b]
    SlotOp(Arith, usize, usize, usize),
    /// slot[dst] = slot[a] <op> a whole number
    ConstOp(Arith, usize, usize, i64),
    /// push slot[a] <cmp> slot[b]
    Cmp2(Cmp, usize, usize),
    /// push slot[a] <op> slot[b]
    Op2(Arith, usize, usize),
    /// push slot[a] <op> a whole number
    Op1c(Arith, usize, i64),
    /// slot[dst] = slot[src]
    Move(usize, usize),
    /// slot[dst] = a whole number
    Set(usize, i64),
    /// print n values and leave nothing behind
    PrintD(usize),
    /// jump when slot[a] <cmp> slot[b] is false
    JmpFalse2(Cmp, usize, usize, usize),
    /// jump when slot[a] <cmp> slot[b] is true
    JmpTrue2(Cmp, usize, usize, usize),
    /// push slot[a] <cmp> a whole number
    Cmp2c(Cmp, usize, i64),
    /// jump when slot[a] <cmp> a whole number is false
    JmpFalse2c(Cmp, usize, i64, usize),
    /// jump when slot[a] <cmp> a whole number is true
    JmpTrue2c(Cmp, usize, i64, usize),
    /// take the next number of the iterator and put it in a slot
    ForiStore(usize, usize),
    /// jump to one of two places, depending on slot[a] <cmp> slot[b]
    Jmp2(Cmp, usize, usize, usize, usize),
    /// jump to one of two places, depending on slot[a] <cmp> a whole number
    Jmp2c(Cmp, usize, i64, usize, usize),
    /// add a whole number to a slot, then jump on the comparison
    IncrJmp(Cmp, usize, usize, i64, usize, usize),
    /// add a whole number to a slot, then jump on the comparison
    IncrJmpc(Cmp, usize, i64, i64, usize, usize),
    /// slot[dst] = slot[a] <op> slot[b], then jump to a line
    SlotOpJ(Arith, usize, usize, usize, usize),
    /// slot[dst] = slot[a] <op> a whole number, then jump to a line
    ConstOpJ(Arith, usize, usize, i64, usize),
    /// slot[dst] = slot[src], then jump to a line
    MoveJ(usize, usize, usize),
    /// slot[dst] = a whole number, then jump to a line
    SetJ(usize, i64, usize),
    /// pop a value into a slot, then jump to a line
    StoreSlotJ(usize, usize),
    /// push (slot[a] <op> a whole number) <cmp> a whole number
    Op1cCmp(Arith, Cmp, usize, i64, i64),
    /// call a function: the arguments go into its own slots, then jump
    Call(usize, usize, usize),
    /// not the value on top of the stack
    Not,
    /// the number on top of the stack, turned around
    Neg,
    /// copy the top n values
    Dup(usize),
    /// the value on top of the stack as a yes or no
    ToBool,
    /// the value on top of the stack as text
    Format,
    /// join n values into one piece of text
    Concat(usize),
    /// whether the value under the top one is in the top one
    Contains,
    /// call a function that is built into the engine
    CallFn(String, usize),
    /// call a method that is built into the engine
    Method(String, usize),
    Unrec(String),
    Ret,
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
        Value::S(s) => s.to_string(),
        Value::R(r) => format!("range({}, {}, {})", r.start, r.stop, r.step),
        Value::L(l) => fmt_list(l),
        Value::LI(_) => "<list_iterator>".to_string(),
        Value::N => "None".to_string(),
    }
}

/// A list the way Python prints it: the things in it, with a comma between.
fn fmt_list(l: &List) -> String {
    let items = l.borrow();
    let parts: Vec<String> = items.iter().map(fmt_repr).collect();
    format!("[{}]", parts.join(", "))
}

/// A value the way Python writes it inside a list.
fn fmt_repr(v: &Value) -> String {
    match v {
        Value::S(s) => repr_text(s),
        other => fmt_value(other),
    }
}

/// A piece of text the way Python writes it inside a list.
///
/// Python puts the text in single quotes, unless the text holds a single
/// quote and no double quote. Then it uses double quotes.
fn repr_text(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::new();
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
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
        Value::L(_) => 0.0,
        Value::LI(_) => 0.0,
        Value::N => 0.0,
    }
}

/// Whether a value is zero, the way Python sees it.
///
/// A list is not a number, so it is not zero. The operation that gets
/// there stops with a message that says what is really wrong.
fn is_zero(v: &Value) -> bool {
    if v.is_list() {
        return false;
    }
    to_f(v) == 0.0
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

fn hex_decode(s: &str) -> String {
    let bytes: Vec<u8> = (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap_or(0))
        .collect();
    String::from_utf8_lossy(&bytes).to_string()
}

/// A range needs whole numbers.
fn whole(v: &Value) -> i64 {
    match v {
        Value::I(i) => *i,
        _ => {
            eprintln!("[engine] a range needs whole numbers");
            stop(2);
        }
    }
}

/// The thing at a place in a list.
fn item_of(list: &Value, idx: &Value) -> Value {
    let things = match list {
        Value::L(l) => l,
        _ => {
            eprintln!("[engine] only a list can be picked from");
            stop(2);
        }
    };
    let i = place(idx);
    let items = things.borrow();
    let at = spot(i, items.len());
    if at < 0 || at as usize >= items.len() {
        eprintln!("[engine] the list has no item at {}", i);
        stop(2);
    }
    items[at as usize].clone()
}

/// Puts a value into a list at a place.
fn put_item(list: &Value, idx: &Value, val: Value) {
    let things = match list {
        Value::L(l) => l,
        _ => {
            eprintln!("[engine] only a list can be written to");
            stop(2);
        }
    };
    let i = place(idx);
    let mut items = things.borrow_mut();
    let at = spot(i, items.len());
    if at < 0 || at as usize >= items.len() {
        eprintln!("[engine] the list has no item at {}", i);
        stop(2);
    }
    items[at as usize] = val;
}

/// The place in a list, counting from the end when it is negative.
///
/// Python counts a place from the end of the list when it is negative,
/// so the last thing in a list is at -1.
fn spot(i: i64, len: usize) -> i64 {
    if i < 0 {
        i + len as i64
    } else {
        i
    }
}

/// The place in a list is a whole number.
fn place(idx: &Value) -> i64 {
    match idx {
        Value::I(i) => *i,
        _ => {
            eprintln!("[engine] the place in a list has to be a whole number");
            stop(2);
        }
    }
}

/// How many things a list holds, or how many letters a text has.
fn length_of(list: &Value) -> i64 {
    match list {
        Value::L(l) => l.borrow().len() as i64,
        Value::S(s) => s.chars().count() as i64,
        _ => {
            eprintln!("[engine] only a list or a text has a length");
            stop(2);
        }
    }
}

/// Puts a value at the end of a list.
fn add_to(list: &Value, val: Value) {
    match list {
        Value::L(l) => l.borrow_mut().push(val),
        _ => {
            eprintln!("[engine] only a list can be added to");
            stop(2);
        }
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
        HoleType::Str => Ok(Value::S(Rc::from(text))),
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

/// Turns the text of a tape into instructions.
///
/// The tape is read once here. After this the engine never looks at text
/// again, and a jump is an index into the instruction list rather than a
/// line number to be looked up every time round the loop.
fn parse_tape(text: &str) -> Result<Vec<Op>, String> {
    let mut rows: Vec<(usize, String, String)> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        let mut it = t.splitn(2, ' ');
        let op = it.next().unwrap_or("").to_string();
        let arg = it.next().unwrap_or("").trim().to_string();
        rows.push((n + 1, op, arg));
    }
    let mut at: HashMap<usize, usize> = HashMap::new();
    for (i, row) in rows.iter().enumerate() {
        at.insert(row.0, i);
    }

    let mut out = Vec::with_capacity(rows.len());
    for (_, op, arg) in &rows {
        let parsed = match op.as_str() {
            "SLOTS" => Op::Slots(number(arg, "slot count")?),
            "C" => Op::Const(parse_const(arg)?),
            "LOADD" => Op::LoadSlot(number(arg, "slot")?),
            "STORED" => Op::StoreSlot(number(arg, "slot")?),
            "OP" => Op::Arith(Arith::parse(arg)?),
            "CMP" => Op::Compare(Cmp::parse(arg)?),
            "P" => Op::Pop,
            "PRINT" => Op::Print(number(arg, "count")?),
            "INPUT" => Op::Input(if arg.is_empty() {
                HoleType::Str
            } else {
                HoleType::parse(arg).ok_or_else(|| format!("unknown hole type {:?}", arg))?
            }),
            "TOINT" => Op::ToInt,
            "TOFLOAT" => Op::ToFloat,
            "RANGE" => Op::Range(number(arg, "range")?),
            "LIST" => Op::List(number(arg, "list length")?),
            "SUBSCR" => Op::Subscr,
            "STORESUBSCR" => Op::StoreSubscr,
            "LEN" => Op::Len,
            "APPEND" => Op::Append,
            "ITER" => Op::Iter,
            "NOT" => Op::Not,
            "NEG" => Op::Neg,
            "DUP" => Op::Dup(number(arg, "count")?),
            "TOBOOL" => Op::ToBool,
            "FORMAT" => Op::Format,
            "CONCAT" => Op::Concat(number(arg, "count")?),
            "CONTAINS" => Op::Contains,
            "CALLFN" => {
                let mut p = arg.splitn(2, ' ');
                let name = p.next().unwrap_or("").trim().to_string();
                let n = number(p.next().unwrap_or("").trim(), "argument count")?;
                Op::CallFn(name, n)
            }
            "METHOD" => {
                let mut p = arg.splitn(2, ' ');
                let name = p.next().unwrap_or("").trim().to_string();
                let n = number(p.next().unwrap_or("").trim(), "argument count")?;
                Op::Method(name, n)
            }
            "FORITER" => Op::ForIter(jump(&at, arg)?),
            "JMP" => Op::Jmp(jump(&at, arg)?),
            "JMPF" => Op::JmpFalse(jump(&at, arg)?),
            "JMPT" => Op::JmpTrue(jump(&at, arg)?),
            "SLOTOP" => {
                let mut p = arg.split_whitespace();
                let a = Arith::parse(p.next().unwrap_or(""))?;
                let dst = number(p.next().unwrap_or(""), "slot")?;
                let x = number(p.next().unwrap_or(""), "slot")?;
                let y = number(p.next().unwrap_or(""), "slot")?;
                Op::SlotOp(a, dst, x, y)
            }
            "CONSTOP" => {
                let mut p = arg.split_whitespace();
                let a = Arith::parse(p.next().unwrap_or(""))?;
                let dst = number(p.next().unwrap_or(""), "slot")?;
                let x = number(p.next().unwrap_or(""), "slot")?;
                let k = p.next().unwrap_or("").parse::<i64>().map_err(|_| {
                    format!("expected a whole number, got {:?}", p.next().unwrap_or(""))
                })?;
                Op::ConstOp(a, dst, x, k)
            }
            "CMP2" => {
                let mut p = arg.split_whitespace();
                let c = Cmp::parse(p.next().unwrap_or(""))?;
                let x = number(p.next().unwrap_or(""), "slot")?;
                let y = number(p.next().unwrap_or(""), "slot")?;
                Op::Cmp2(c, x, y)
            }
            "OP2" => {
                let mut p = arg.split_whitespace();
                let a = Arith::parse(p.next().unwrap_or(""))?;
                let x = number(p.next().unwrap_or(""), "slot")?;
                let y = number(p.next().unwrap_or(""), "slot")?;
                Op::Op2(a, x, y)
            }
            "OP1C" => {
                let mut p = arg.split_whitespace();
                let a = Arith::parse(p.next().unwrap_or(""))?;
                let x = number(p.next().unwrap_or(""), "slot")?;
                let k = p
                    .next()
                    .unwrap_or("")
                    .parse::<i64>()
                    .map_err(|_| "expected a whole number".to_string())?;
                Op::Op1c(a, x, k)
            }
            "MOVE" => {
                let mut p = arg.split_whitespace();
                let dst = number(p.next().unwrap_or(""), "slot")?;
                let src = number(p.next().unwrap_or(""), "slot")?;
                Op::Move(dst, src)
            }
            "SET" => {
                let mut p = arg.split_whitespace();
                let dst = number(p.next().unwrap_or(""), "slot")?;
                let k = p
                    .next()
                    .unwrap_or("")
                    .parse::<i64>()
                    .map_err(|_| "expected a whole number".to_string())?;
                Op::Set(dst, k)
            }
            "PRINTD" => Op::PrintD(number(arg, "count")?),
            "JMPF2" => {
                let mut p = arg.split_whitespace();
                let c = Cmp::parse(p.next().unwrap_or(""))?;
                let x = number(p.next().unwrap_or(""), "slot")?;
                let y = number(p.next().unwrap_or(""), "slot")?;
                let t = jump(&at, p.next().unwrap_or(""))?;
                Op::JmpFalse2(c, x, y, t)
            }
            "JMPT2" => {
                let mut p = arg.split_whitespace();
                let c = Cmp::parse(p.next().unwrap_or(""))?;
                let x = number(p.next().unwrap_or(""), "slot")?;
                let y = number(p.next().unwrap_or(""), "slot")?;
                let t = jump(&at, p.next().unwrap_or(""))?;
                Op::JmpTrue2(c, x, y, t)
            }
            "CMP2C" => {
                let mut p = arg.split_whitespace();
                let c = Cmp::parse(p.next().unwrap_or(""))?;
                let x = number(p.next().unwrap_or(""), "slot")?;
                let k = p
                    .next()
                    .unwrap_or("")
                    .parse::<i64>()
                    .map_err(|_| "expected a whole number".to_string())?;
                Op::Cmp2c(c, x, k)
            }
            "JMPF2C" => {
                let mut p = arg.split_whitespace();
                let c = Cmp::parse(p.next().unwrap_or(""))?;
                let x = number(p.next().unwrap_or(""), "slot")?;
                let k = p
                    .next()
                    .unwrap_or("")
                    .parse::<i64>()
                    .map_err(|_| "expected a whole number".to_string())?;
                let t = jump(&at, p.next().unwrap_or(""))?;
                Op::JmpFalse2c(c, x, k, t)
            }
            "JMPT2C" => {
                let mut p = arg.split_whitespace();
                let c = Cmp::parse(p.next().unwrap_or(""))?;
                let x = number(p.next().unwrap_or(""), "slot")?;
                let k = p
                    .next()
                    .unwrap_or("")
                    .parse::<i64>()
                    .map_err(|_| "expected a whole number".to_string())?;
                let t = jump(&at, p.next().unwrap_or(""))?;
                Op::JmpTrue2c(c, x, k, t)
            }
            "JMP2" => {
                let mut p = arg.split_whitespace();
                let c = Cmp::parse(p.next().unwrap_or(""))?;
                let x = number(p.next().unwrap_or(""), "slot")?;
                let y = number(p.next().unwrap_or(""), "slot")?;
                let t1 = jump(&at, p.next().unwrap_or(""))?;
                let t2 = jump(&at, p.next().unwrap_or(""))?;
                Op::Jmp2(c, x, y, t1, t2)
            }
            "JMP2C" => {
                let mut p = arg.split_whitespace();
                let c = Cmp::parse(p.next().unwrap_or(""))?;
                let x = number(p.next().unwrap_or(""), "slot")?;
                let k = p
                    .next()
                    .unwrap_or("")
                    .parse::<i64>()
                    .map_err(|_| "expected a whole number".to_string())?;
                let t1 = jump(&at, p.next().unwrap_or(""))?;
                let t2 = jump(&at, p.next().unwrap_or(""))?;
                Op::Jmp2c(c, x, k, t1, t2)
            }
            "INCRJMP" => {
                let mut p = arg.split_whitespace();
                let c = Cmp::parse(p.next().unwrap_or(""))?;
                let d = number(p.next().unwrap_or(""), "slot")?;
                let b = number(p.next().unwrap_or(""), "slot")?;
                let k = p
                    .next()
                    .unwrap_or("")
                    .parse::<i64>()
                    .map_err(|_| "expected a whole number".to_string())?;
                let t1 = jump(&at, p.next().unwrap_or(""))?;
                let t2 = jump(&at, p.next().unwrap_or(""))?;
                Op::IncrJmp(c, d, b, k, t1, t2)
            }
            "INCRJMPC" => {
                let mut p = arg.split_whitespace();
                let c = Cmp::parse(p.next().unwrap_or(""))?;
                let d = number(p.next().unwrap_or(""), "slot")?;
                let k = p
                    .next()
                    .unwrap_or("")
                    .parse::<i64>()
                    .map_err(|_| "expected a whole number".to_string())?;
                let m = p
                    .next()
                    .unwrap_or("")
                    .parse::<i64>()
                    .map_err(|_| "expected a whole number".to_string())?;
                let t1 = jump(&at, p.next().unwrap_or(""))?;
                let t2 = jump(&at, p.next().unwrap_or(""))?;
                Op::IncrJmpc(c, d, k, m, t1, t2)
            }
            "FORISTORE" => {
                let mut p = arg.split_whitespace();
                let s = number(p.next().unwrap_or(""), "slot")?;
                let t = jump(&at, p.next().unwrap_or(""))?;
                Op::ForiStore(s, t)
            }
            "SLOTOPJ" => {
                let mut p = arg.split_whitespace();
                let a = Arith::parse(p.next().unwrap_or(""))?;
                let dst = number(p.next().unwrap_or(""), "slot")?;
                let x = number(p.next().unwrap_or(""), "slot")?;
                let y = number(p.next().unwrap_or(""), "slot")?;
                let t = jump(&at, p.next().unwrap_or(""))?;
                Op::SlotOpJ(a, dst, x, y, t)
            }
            "CONSTOPJ" => {
                let mut p = arg.split_whitespace();
                let a = Arith::parse(p.next().unwrap_or(""))?;
                let dst = number(p.next().unwrap_or(""), "slot")?;
                let x = number(p.next().unwrap_or(""), "slot")?;
                let k = p
                    .next()
                    .unwrap_or("")
                    .parse::<i64>()
                    .map_err(|_| "expected a whole number".to_string())?;
                let t = jump(&at, p.next().unwrap_or(""))?;
                Op::ConstOpJ(a, dst, x, k, t)
            }
            "MOVEJ" => {
                let mut p = arg.split_whitespace();
                let dst = number(p.next().unwrap_or(""), "slot")?;
                let src = number(p.next().unwrap_or(""), "slot")?;
                let t = jump(&at, p.next().unwrap_or(""))?;
                Op::MoveJ(dst, src, t)
            }
            "SETJ" => {
                let mut p = arg.split_whitespace();
                let dst = number(p.next().unwrap_or(""), "slot")?;
                let k = p
                    .next()
                    .unwrap_or("")
                    .parse::<i64>()
                    .map_err(|_| "expected a whole number".to_string())?;
                let t = jump(&at, p.next().unwrap_or(""))?;
                Op::SetJ(dst, k, t)
            }
            "STOREDJ" => {
                let mut p = arg.split_whitespace();
                let s = number(p.next().unwrap_or(""), "slot")?;
                let t = jump(&at, p.next().unwrap_or(""))?;
                Op::StoreSlotJ(s, t)
            }
            "CALL" => {
                let mut p = arg.split_whitespace();
                let t = jump(&at, p.next().unwrap_or(""))?;
                let base = number(p.next().unwrap_or(""), "slot")?;
                let n = number(p.next().unwrap_or(""), "argument count")?;
                Op::Call(t, base, n)
            }
            "OP1CCMP" => {
                let mut p = arg.split_whitespace();
                let a = Arith::parse(p.next().unwrap_or(""))?;
                let c = Cmp::parse(p.next().unwrap_or(""))?;
                let x = number(p.next().unwrap_or(""), "slot")?;
                let k = p
                    .next()
                    .unwrap_or("")
                    .parse::<i64>()
                    .map_err(|_| "expected a whole number".to_string())?;
                let m = p
                    .next()
                    .unwrap_or("")
                    .parse::<i64>()
                    .map_err(|_| "expected a whole number".to_string())?;
                Op::Op1cCmp(a, c, x, k, m)
            }
            "UNREC" => Op::Unrec(arg.clone()),
            "RET" => Op::Ret,
            other => return Err(format!("unknown instruction {:?}", other)),
        };
        out.push(parsed);
    }
    check_slots(&out)?;
    Ok(out)
}

/// Checks that every slot the tape names is really there.
///
/// This runs once, when the tape is read. After it, the engine can read a
/// slot without looking at the number again.
fn check_slots(prog: &[Op]) -> Result<(), String> {
    let n = match prog.first() {
        Some(Op::Slots(n)) => *n,
        _ => return Err("the tape has to start with SLOTS".to_string()),
    };
    for op in prog.iter() {
        let mut want = |i: usize| -> Result<(), String> {
            if i < n {
                Ok(())
            } else {
                Err(format!(
                    "slot {} does not exist, the tape has {} slots",
                    i, n
                ))
            }
        };
        match op {
            Op::LoadSlot(i) | Op::StoreSlot(i) | Op::StoreSlotJ(i, _) => want(*i)?,
            Op::SlotOp(_, d, a, b) | Op::SlotOpJ(_, d, a, b, _) => {
                want(*d)?;
                want(*a)?;
                want(*b)?;
            }
            Op::ConstOp(_, d, a, _) | Op::ConstOpJ(_, d, a, _, _) => {
                want(*d)?;
                want(*a)?;
            }
            Op::Cmp2(_, a, b) | Op::Op2(_, a, b) => {
                want(*a)?;
                want(*b)?;
            }
            Op::Cmp2c(_, a, _) | Op::Op1c(_, a, _) | Op::Op1cCmp(_, _, a, _, _) => want(*a)?,
            Op::Move(d, s) | Op::MoveJ(d, s, _) => {
                want(*d)?;
                want(*s)?;
            }
            Op::Set(d, _) | Op::SetJ(d, _, _) => want(*d)?,
            Op::JmpFalse2(_, a, b, _) | Op::JmpTrue2(_, a, b, _) => {
                want(*a)?;
                want(*b)?;
            }
            Op::JmpFalse2c(_, a, _, _) | Op::JmpTrue2c(_, a, _, _) => want(*a)?,
            Op::Jmp2(_, a, b, _, _) => {
                want(*a)?;
                want(*b)?;
            }
            Op::Jmp2c(_, a, _, _, _) => want(*a)?,
            Op::IncrJmp(_, d, b, _, _, _) => {
                want(*d)?;
                want(*b)?;
            }
            Op::IncrJmpc(_, d, _, _, _, _) => want(*d)?,
            Op::ForiStore(s, _) => want(*s)?,
            Op::Call(_, base, n) => {
                for i in 0..*n {
                    want(base + i)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn number(arg: &str, what: &str) -> Result<usize, String> {
    arg.parse::<usize>()
        .map_err(|_| format!("expected a {}, got {:?}", what, arg))
}

fn jump(at: &HashMap<usize, usize>, arg: &str) -> Result<usize, String> {
    let line = arg
        .parse::<usize>()
        .map_err(|_| format!("expected a line number, got {:?}", arg))?;
    at.get(&line)
        .copied()
        .ok_or_else(|| format!("the tape jumps to line {}, which is not there", line))
}

fn parse_const(arg: &str) -> Result<Value, String> {
    let mut it = arg.splitn(2, ' ');
    let ty = it.next().unwrap_or("n");
    let v = it.next().unwrap_or("");
    Ok(match ty {
        "i" => Value::I(
            v.parse::<i64>()
                .map_err(|_| format!("bad integer {:?}", v))?,
        ),
        "f" => Value::F(
            v.parse::<f64>()
                .map_err(|_| format!("bad decimal {:?}", v))?,
        ),
        "b" => Value::B(v == "1"),
        "s" => Value::S(Rc::from(hex_decode(v))),
        "n" => Value::N,
        other => return Err(format!("unknown constant type {:?}", other)),
    })
}

/// Whether a value counts as true, the way Python says it.
///
/// Nothing is not true, zero is not true, an empty text is not true and
/// an empty list is not true. Everything else is.
fn truthy(v: &Value) -> bool {
    match v {
        Value::B(b) => *b,
        Value::I(i) => *i != 0,
        Value::F(f) => *f != 0.0,
        Value::S(s) => !s.is_empty(),
        Value::L(l) => !l.borrow().is_empty(),
        Value::LI(_) => true,
        Value::R(_) => true,
        Value::N => false,
    }
}

/// The type check the interceptor performs when the program converts a value
/// that was typed earlier.
/// A text with the first letter of every word in capitals, the way Python
/// writes a title.
fn title_case(s: &str) -> String {
    let mut out = String::new();
    let mut start_of_word = true;
    for c in s.chars() {
        if c.is_alphabetic() {
            if start_of_word {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            start_of_word = false;
        } else {
            out.push(c);
            start_of_word = true;
        }
    }
    out
}

/// The name of the kind of a value, the way Python says it.
fn kind_of(v: &Value) -> &'static str {
    match v {
        Value::I(_) => "int",
        Value::F(_) => "float",
        Value::B(_) => "bool",
        Value::S(_) => "str",
        Value::R(_) => "range",
        Value::L(_) => "list",
        Value::LI(_) => "list_iterator",
        Value::N => "NoneType",
    }
}

/// Two values that count as the same, even when one of them is a whole
/// number and the other a decimal.
fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::I(x), Value::F(y)) => (*x as f64) == *y,
        (Value::F(x), Value::I(y)) => *x == (*y as f64),
        _ => a == b,
    }
}

/// Whether a list holds a thing, or whether a text holds a text.
fn holds(container: &Value, item: &Value) -> bool {
    match container {
        Value::L(l) => l.borrow().iter().any(|v| same_value(v, item)),
        Value::S(s) => match item {
            Value::S(t) => s.contains(t.as_ref()),
            _ => false,
        },
        _ => false,
    }
}

/// How two values stand in order to each other.
fn order(a: &Value, b: &Value) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a, b) {
        (Value::S(x), Value::S(y)) => x.cmp(y),
        (Value::I(x), Value::I(y)) => x.cmp(y),
        _ => {
            let x = to_f(a);
            let y = to_f(b);
            x.partial_cmp(&y).unwrap_or(Ordering::Equal)
        }
    }
}

/// Two values added together, the way Python adds them.
fn add_values(a: &Value, b: &Value) -> Value {
    match (a, b) {
        (Value::I(x), Value::I(y)) => Value::I(x + y),
        (Value::S(x), Value::S(y)) => {
            let mut out = x.to_string();
            out.push_str(y);
            Value::S(Rc::from(out.as_str()))
        }
        _ => Value::F(to_f(a) + to_f(b)),
    }
}

/// A number rounded the way Python rounds it: a half goes to the even
/// number next to it.
fn round_half_even(x: f64, places: i64) -> f64 {
    let factor = 10f64.powi(places as i32);
    let scaled = x * factor;
    let floor = scaled.floor();
    let rest = scaled - floor;
    let rounded = if rest > 0.5 {
        floor + 1.0
    } else if rest < 0.5 {
        floor
    } else if (floor as i64) % 2 == 0 {
        floor
    } else {
        floor + 1.0
    };
    rounded / factor
}

/// The functions the engine knows without being told.
fn call_fn(name: &str, args: &[Value]) -> Result<Value, String> {
    let first = args.first().cloned().unwrap_or(Value::N);
    match name {
        "abs" => match first {
            Value::I(i) => Ok(Value::I(i.abs())),
            Value::F(f) => Ok(Value::F(f.abs())),
            other => Err(format!("abs does not work on a {}", kind_of(&other))),
        },
        "round" => {
            let places = match args.get(1) {
                None => 0,
                Some(Value::I(n)) => *n,
                Some(Value::F(f)) => *f as i64,
                Some(other) => return Err(format!("round does not work on a {}", kind_of(other))),
            };
            match first {
                Value::I(i) => Ok(Value::I(round_half_even(i as f64, 0) as i64)),
                Value::F(f) => {
                    if places == 0 {
                        Ok(Value::I(round_half_even(f, 0) as i64))
                    } else {
                        Ok(Value::F(round_half_even(f, places)))
                    }
                }
                other => Err(format!("round does not work on a {}", kind_of(&other))),
            }
        }
        "min" | "max" => {
            let things: Vec<Value> = if args.len() == 1 {
                match &first {
                    Value::L(l) => l.borrow().clone(),
                    other => return Err(format!("{} does not work on a {}", name, kind_of(other))),
                }
            } else {
                args.to_vec()
            };
            if things.is_empty() {
                return Err(format!("{} of nothing", name));
            }
            let mut best = things[0].clone();
            for v in things.iter().skip(1) {
                let better = if name == "min" {
                    order(v, &best) == std::cmp::Ordering::Less
                } else {
                    order(v, &best) != std::cmp::Ordering::Less
                };
                if better {
                    best = v.clone();
                }
            }
            Ok(best)
        }
        "sum" => match args.first() {
            Some(Value::L(l)) => {
                let things = l.borrow().clone();
                let mut total = Value::I(0);
                for v in things {
                    total = add_values(&total, &v);
                }
                Ok(total)
            }
            Some(other) => Err(format!("sum does not work on a {}", kind_of(other))),
            None => Err("sum needs a list".to_string()),
        },
        "bool" => Ok(Value::B(truthy(&first))),
        "str" => Ok(Value::S(Rc::from(fmt_value(&first).as_str()))),
        "type" => Ok(Value::S(Rc::from(
            format!("<class '{}'>", kind_of(&first)).as_str(),
        ))),
        "ord" => match &first {
            Value::S(t) => match t.chars().next() {
                Some(c) => Ok(Value::I(c as i64)),
                None => Err("ord of an empty text".to_string()),
            },
            other => Err(format!("ord does not work on a {}", kind_of(other))),
        },
        "chr" => match &first {
            Value::I(n) => match char::from_u32(*n as u32) {
                Some(c) => Ok(Value::S(Rc::from(c.to_string().as_str()))),
                None => Err("chr of a number that is not a letter".to_string()),
            },
            other => Err(format!("chr does not work on a {}", kind_of(other))),
        },
        "sorted" => match &first {
            Value::L(l) => {
                let mut things = l.borrow().clone();
                things.sort_by(|a, b| order(a, b));
                Ok(Value::L(Rc::new(RefCell::new(things))))
            }
            other => Err(format!("sorted does not work on a {}", kind_of(other))),
        },
        other => Err(format!("the engine does not know the function {}", other)),
    }
}

/// The methods a value knows.
fn call_method(name: &str, recv: &Value, args: &[Value]) -> Result<Value, String> {
    match recv {
        Value::S(s) => text_method(name, s, args),
        Value::L(l) => list_method(name, l, args),
        other => Err(format!(
            "the engine does not know that method on a {}",
            kind_of(other)
        )),
    }
}

/// The methods a piece of text knows.
fn text_method(name: &str, s: &str, args: &[Value]) -> Result<Value, String> {
    let mut out;
    match name {
        "upper" => out = Value::S(Rc::from(s.to_uppercase().as_str())),
        "lower" => out = Value::S(Rc::from(s.to_lowercase().as_str())),
        "title" => out = Value::S(Rc::from(title_case(s).as_str())),
        "capitalize" => {
            let mut chars = s.chars();
            let head: String = match chars.next() {
                Some(c) => c.to_uppercase().collect(),
                None => String::new(),
            };
            let tail = chars.as_str().to_lowercase();
            out = Value::S(Rc::from((head + &tail).as_str()));
        }
        "strip" | "lstrip" | "rstrip" => {
            let letters: Option<Vec<char>> = match args.first() {
                None => None,
                Some(Value::S(t)) => Some(t.chars().collect()),
                Some(other) => {
                    return Err(format!("this method does not work on a {}", kind_of(other)))
                }
            };
            let piece = match &letters {
                None => {
                    if name == "strip" {
                        s.trim()
                    } else if name == "lstrip" {
                        s.trim_start()
                    } else {
                        s.trim_end()
                    }
                }
                Some(chars) => {
                    if name == "strip" {
                        s.trim_matches(|c| chars.contains(&c))
                    } else if name == "lstrip" {
                        s.trim_start_matches(|c| chars.contains(&c))
                    } else {
                        s.trim_end_matches(|c| chars.contains(&c))
                    }
                }
            };
            out = Value::S(Rc::from(piece));
        }
        "split" | "rsplit" => {
            let sep: Option<String> = match args.first() {
                None => None,
                Some(Value::S(t)) => Some(t.to_string()),
                Some(other) => {
                    return Err(format!("this method does not work on a {}", kind_of(other)))
                }
            };
            let mut parts: Vec<String> = match &sep {
                None => s.split_whitespace().map(|x| x.to_string()).collect(),
                Some(sep) => s.split(sep.as_str()).map(|x| x.to_string()).collect(),
            };
            if name == "rsplit" {
                parts.reverse();
            }
            let things: Vec<Value> = parts
                .into_iter()
                .map(|p| Value::S(Rc::from(p.as_str())))
                .collect();
            out = Value::L(Rc::new(RefCell::new(things)));
        }
        "join" => {
            let things = match args.first() {
                Some(Value::L(l)) => l.borrow().clone(),
                Some(other) => return Err(format!("join does not work on a {}", kind_of(other))),
                None => return Err("join needs a list".to_string()),
            };
            let mut piece = String::new();
            for (i, v) in things.iter().enumerate() {
                if i > 0 {
                    piece.push_str(s);
                }
                match v {
                    Value::S(t) => piece.push_str(t),
                    other => return Err(format!("join does not work on a {}", kind_of(other))),
                }
            }
            out = Value::S(Rc::from(piece.as_str()));
        }
        "replace" => {
            let old = match args.first() {
                Some(Value::S(t)) => t.to_string(),
                Some(other) => {
                    return Err(format!("this method does not work on a {}", kind_of(other)))
                }
                None => return Err("replace needs two arguments".to_string()),
            };
            let new = match args.get(1) {
                Some(Value::S(t)) => t.to_string(),
                Some(other) => {
                    return Err(format!("this method does not work on a {}", kind_of(other)))
                }
                None => return Err("replace needs two arguments".to_string()),
            };
            out = Value::S(Rc::from(s.replace(&old, &new).as_str()));
        }
        "find" | "rfind" => {
            let needle = match args.first() {
                Some(Value::S(t)) => t.to_string(),
                Some(other) => {
                    return Err(format!("this method does not work on a {}", kind_of(other)))
                }
                None => return Err("find needs a text".to_string()),
            };
            let at = if name == "find" {
                s.find(&needle)
            } else {
                s.rfind(&needle)
            };
            out = Value::I(match at {
                Some(byte) => s[..byte].chars().count() as i64,
                None => -1,
            });
        }
        "count" => {
            let needle = match args.first() {
                Some(Value::S(t)) => t.to_string(),
                Some(other) => {
                    return Err(format!("this method does not work on a {}", kind_of(other)))
                }
                None => return Err("count needs a text".to_string()),
            };
            out = Value::I(s.matches(&needle).count() as i64);
        }
        "startswith" | "endswith" => {
            let needle = match args.first() {
                Some(Value::S(t)) => t.to_string(),
                Some(other) => {
                    return Err(format!("this method does not work on a {}", kind_of(other)))
                }
                None => return Err("this method needs a text".to_string()),
            };
            let yes = if name == "startswith" {
                s.starts_with(&needle)
            } else {
                s.ends_with(&needle)
            };
            out = Value::B(yes);
        }
        "zfill" => {
            let width = match args.first() {
                Some(Value::I(n)) => *n,
                Some(Value::F(f)) => *f as i64,
                Some(other) => {
                    return Err(format!("this method does not work on a {}", kind_of(other)))
                }
                None => return Err("zfill needs a number".to_string()),
            };
            let piece = if (s.chars().count() as i64) < width {
                let mut p = String::new();
                let sign = s.starts_with('-') || s.starts_with('+');
                for _ in 0..(width - s.chars().count() as i64) {
                    p.push('0');
                }
                if sign {
                    let mut c = s.chars();
                    let head = c.next().unwrap_or(' ');
                    p.push(head);
                    p.push_str(c.as_str());
                } else {
                    p.push_str(s);
                }
                p
            } else {
                s.to_string()
            };
            out = Value::S(Rc::from(piece.as_str()));
        }
        "removeprefix" => {
            let needle = match args.first() {
                Some(Value::S(t)) => t.to_string(),
                Some(other) => {
                    return Err(format!("this method does not work on a {}", kind_of(other)))
                }
                None => return Err("removeprefix needs a text".to_string()),
            };
            out = Value::S(Rc::from(s.strip_prefix(&needle).unwrap_or(s)));
        }
        "removesuffix" => {
            let needle = match args.first() {
                Some(Value::S(t)) => t.to_string(),
                Some(other) => {
                    return Err(format!("this method does not work on a {}", kind_of(other)))
                }
                None => return Err("removesuffix needs a text".to_string()),
            };
            out = Value::S(Rc::from(s.strip_suffix(&needle).unwrap_or(s)));
        }
        "isdigit" => out = Value::B(!s.is_empty() && s.chars().all(|c| c.is_ascii_digit())),
        "isalpha" => out = Value::B(!s.is_empty() && s.chars().all(|c| c.is_alphabetic())),
        "isspace" => out = Value::B(!s.is_empty() && s.chars().all(|c| c.is_whitespace())),
        "isupper" => {
            out = Value::B(
                s.chars().any(|c| c.is_uppercase())
                    && s.chars()
                        .filter(|c| c.is_alphabetic())
                        .all(|c| c.is_uppercase()),
            )
        }
        "islower" => {
            out = Value::B(
                s.chars().any(|c| c.is_lowercase())
                    && s.chars()
                        .filter(|c| c.is_alphabetic())
                        .all(|c| c.is_lowercase()),
            )
        }
        other => {
            return Err(format!(
                "the engine does not know that method on a text: {}",
                other
            ))
        }
    }
    Ok(out)
}

/// The methods a list knows.
fn list_method(name: &str, l: &List, args: &[Value]) -> Result<Value, String> {
    let out = match name {
        "append" => {
            let v = args.first().cloned().unwrap_or(Value::N);
            l.borrow_mut().push(v);
            Value::N
        }
        "insert" => {
            let at = match args.first() {
                Some(Value::I(i)) => *i,
                Some(Value::F(f)) => *f as i64,
                _ => 0,
            };
            let v = args.get(1).cloned().unwrap_or(Value::N);
            let mut things = l.borrow_mut();
            let at = if at < 0 {
                (things.len() as i64 + at).max(0) as usize
            } else {
                (at as usize).min(things.len())
            };
            things.insert(at, v);
            Value::N
        }
        "pop" => {
            let mut things = l.borrow_mut();
            if things.is_empty() {
                return Err("pop on an empty list".to_string());
            }
            let at = match args.first() {
                Some(Value::I(i)) => *i,
                Some(Value::F(f)) => *f as i64,
                _ => -1,
            };
            let at = if at < 0 { things.len() as i64 + at } else { at };
            if at < 0 || at as usize >= things.len() {
                return Err("pop on a list that is too short".to_string());
            }
            things.remove(at as usize)
        }
        "remove" => {
            let v = args.first().cloned().unwrap_or(Value::N);
            let mut things = l.borrow_mut();
            match things.iter().position(|x| same_value(x, &v)) {
                Some(at) => {
                    things.remove(at);
                    Value::N
                }
                None => return Err("the list does not hold that".to_string()),
            }
        }
        "clear" => {
            l.borrow_mut().clear();
            Value::N
        }
        "extend" => match args.first() {
            Some(Value::L(o)) => {
                let more = o.borrow().clone();
                l.borrow_mut().extend(more);
                Value::N
            }
            Some(other) => return Err(format!("extend does not work on a {}", kind_of(other))),
            None => return Err("extend needs a list".to_string()),
        },
        "count" => {
            let v = args.first().cloned().unwrap_or(Value::N);
            let n = l.borrow().iter().filter(|x| same_value(x, &v)).count();
            Value::I(n as i64)
        }
        "index" => {
            let v = args.first().cloned().unwrap_or(Value::N);
            match l.borrow().iter().position(|x| same_value(x, &v)) {
                Some(at) => Value::I(at as i64),
                None => return Err("the list does not hold that".to_string()),
            }
        }
        "reverse" => {
            l.borrow_mut().reverse();
            Value::N
        }
        "sort" => {
            let mut things = l.borrow_mut();
            things.sort_by(|a, b| order(a, b));
            Value::N
        }
        "copy" => {
            let things = l.borrow().clone();
            Value::L(Rc::new(RefCell::new(things)))
        }
        other => {
            return Err(format!(
                "the engine does not know that method on a list: {}",
                other
            ))
        }
    };
    Ok(out)
}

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
                        stop(1);
                    }
                };
                match load_type_table(path) {
                    Ok(m) => type_override = Some(m),
                    Err(msg) => {
                        eprintln!("[engine] {}", msg);
                        stop(1);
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
                stop(1);
            }
        },
        None => embedded.to_string(),
    };
    if text.trim().is_empty() {
        eprintln!("[engine] no program is embedded in this executable");
        eprintln!("[engine] pass a tape file path as the first argument");
        stop(1);
    }

    if show_types {
        for (n, t) in holes_of(&text).iter().enumerate() {
            println!("hole {}: {}", n, t.name());
        }
        return;
    }

    let prog = match parse_tape(&text) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("[engine] {}", msg);
            stop(1);
        }
    };

    let mut slots: Vec<Value> = Vec::new();
    let mut stack: Vec<Value> = Vec::new();
    // where to go back to when a function returns
    let mut returns: Vec<usize> = Vec::new();
    let mut hole_index: usize = 0;
    let mut pc: usize = 0;

    while pc < prog.len() {
        match &prog[pc] {
            Op::Slots(n) => {
                slots = vec![Value::I(0); *n];
            }
            Op::Const(v) => stack.push(v.clone()),
            Op::LoadSlot(i) => {
                stack.push(slots.get(*i).cloned().unwrap_or(Value::N));
            }
            Op::StoreSlot(i) => {
                let v = stack.pop().unwrap_or(Value::N);
                if let Some(slot) = slots.get_mut(*i) {
                    *slot = v;
                }
            }
            Op::Arith(a) => {
                let b = stack.pop().unwrap_or(Value::N);
                let c = stack.pop().unwrap_or(Value::N);
                if matches!(a, Arith::Div | Arith::FloorDiv | Arith::Mod) && is_zero(&b) {
                    eprintln!("[engine] division by zero");
                    stop(2);
                }
                stack.push(a.apply(&c, &b));
            }
            Op::Compare(c) => {
                let b = stack.pop().unwrap_or(Value::N);
                let a = stack.pop().unwrap_or(Value::N);
                stack.push(Value::B(c.test(&a, &b)));
            }
            Op::Pop => {
                stack.pop();
            }
            Op::Print(n) => {
                let mut vals = Vec::new();
                for _ in 0..*n {
                    vals.push(stack.pop().unwrap_or(Value::N));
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
            Op::Input(declared) => {
                // ---- the hole, and the gate in front of it ----
                // The prompt sits on the stack as a string.
                let prompt = match stack.pop() {
                    Some(Value::S(s)) => s.to_string(),
                    Some(other) => fmt_value(&other),
                    None => String::new(),
                };
                print!("{}", prompt);
                let _ = io::stdout().flush();

                let mut line = String::new();
                if io::stdin().read_line(&mut line).unwrap_or(0) == 0 {
                    eprintln!("[interceptor] no input received, aborting");
                    stop(2);
                }
                let clean = clean_input_line(&line);

                // Which type does this hole want? The tape declares it; a
                // type table can override it so the same executable takes a
                // different type without being recorded again.
                let wanted = type_override
                    .as_ref()
                    .and_then(|t| t.get(&hole_index).copied())
                    .unwrap_or(*declared);
                hole_index += 1;

                // The gate: turn the text into a value of the wanted type.
                match convert_input(&clean, wanted) {
                    Ok(v) => stack.push(v),
                    Err(msg) => {
                        eprintln!("[interceptor] {}", msg);
                        eprintln!("[interceptor] blocked here, the program did not continue");
                        stop(2);
                    }
                }
            }
            Op::ToInt => {
                let raw = match stack.pop() {
                    Some(Value::S(s)) => s.to_string(),
                    Some(other) => fmt_value(&other),
                    None => String::new(),
                };
                match parse_int(&raw) {
                    Ok(v) => stack.push(v),
                    Err(msg) => {
                        eprintln!("[interceptor] {}", msg);
                        eprintln!("[interceptor] blocked here, the program did not continue");
                        stop(2);
                    }
                }
            }
            Op::ToFloat => {
                let raw = match stack.pop() {
                    Some(Value::S(s)) => s.to_string(),
                    Some(other) => fmt_value(&other),
                    None => String::new(),
                };
                match parse_float(&raw) {
                    Ok(v) => stack.push(v),
                    Err(msg) => {
                        eprintln!("[interceptor] {}", msg);
                        eprintln!("[interceptor] blocked here, the program did not continue");
                        stop(2);
                    }
                }
            }
            Op::Range(n) => {
                // the bounds sit on the stack: stop, then start, then step
                let r = match n {
                    1 => {
                        let stop = stack.pop().unwrap_or(Value::N);
                        RangeVal {
                            start: 0,
                            stop: whole(&stop),
                            step: 1,
                            pos: 0,
                        }
                    }
                    2 => {
                        let stop = stack.pop().unwrap_or(Value::N);
                        let start = stack.pop().unwrap_or(Value::N);
                        let s = whole(&start);
                        RangeVal {
                            start: s,
                            stop: whole(&stop),
                            step: 1,
                            pos: s,
                        }
                    }
                    _ => {
                        let step = stack.pop().unwrap_or(Value::N);
                        let stop = stack.pop().unwrap_or(Value::N);
                        let start = stack.pop().unwrap_or(Value::N);
                        let s = whole(&start);
                        RangeVal {
                            start: s,
                            stop: whole(&stop),
                            step: whole(&step),
                            pos: s,
                        }
                    }
                };
                stack.push(Value::R(Box::new(r)));
            }
            Op::List(n) => {
                let mut things = Vec::with_capacity(*n);
                for _ in 0..*n {
                    things.push(stack.pop().unwrap_or(Value::N));
                }
                things.reverse();
                stack.push(Value::L(Rc::new(RefCell::new(things))));
            }
            Op::Subscr => {
                let idx = stack.pop().unwrap_or(Value::N);
                let list = stack.pop().unwrap_or(Value::N);
                stack.push(item_of(&list, &idx));
            }
            Op::StoreSubscr => {
                let idx = stack.pop().unwrap_or(Value::N);
                let list = stack.pop().unwrap_or(Value::N);
                let val = stack.pop().unwrap_or(Value::N);
                put_item(&list, &idx, val);
            }
            Op::Len => {
                let list = stack.pop().unwrap_or(Value::N);
                stack.push(Value::I(length_of(&list)));
            }
            Op::Append => {
                let val = stack.pop().unwrap_or(Value::N);
                let list = stack.pop().unwrap_or(Value::N);
                add_to(&list, val);
                stack.push(Value::N);
            }
            Op::Not => {
                let v = stack.pop().unwrap_or(Value::N);
                stack.push(Value::B(!truthy(&v)));
            }
            Op::Neg => {
                let v = stack.pop().unwrap_or(Value::N);
                stack.push(match v {
                    Value::I(i) => Value::I(-i),
                    Value::F(f) => Value::F(-f),
                    other => {
                        eprintln!("[engine] a {} cannot be turned around", kind_of(&other));
                        stop(2);
                    }
                });
            }
            Op::Dup(n) => {
                let n = *n;
                if n > 0 {
                    let take = stack.len().saturating_sub(n);
                    let extra: Vec<Value> = stack[take..].to_vec();
                    stack.extend(extra);
                }
            }
            Op::ToBool => {
                let v = stack.pop().unwrap_or(Value::N);
                stack.push(Value::B(truthy(&v)));
            }
            Op::Format => {
                let v = stack.pop().unwrap_or(Value::N);
                stack.push(Value::S(Rc::from(fmt_value(&v).as_str())));
            }
            Op::Concat(n) => {
                let mut parts = Vec::with_capacity(*n);
                for _ in 0..*n {
                    parts.push(stack.pop().unwrap_or(Value::N));
                }
                parts.reverse();
                let mut piece = String::new();
                for v in parts {
                    piece.push_str(&fmt_value(&v));
                }
                stack.push(Value::S(Rc::from(piece.as_str())));
            }
            Op::Contains => {
                let container = stack.pop().unwrap_or(Value::N);
                let item = stack.pop().unwrap_or(Value::N);
                stack.push(Value::B(holds(&container, &item)));
            }
            Op::CallFn(name, n) => {
                let mut args = Vec::with_capacity(*n);
                for _ in 0..*n {
                    args.push(stack.pop().unwrap_or(Value::N));
                }
                args.reverse();
                match call_fn(name, &args) {
                    Ok(v) => stack.push(v),
                    Err(e) => {
                        eprintln!("[engine] {}", e);
                        stop(2);
                    }
                }
            }
            Op::Method(name, n) => {
                let mut args = Vec::with_capacity(*n);
                for _ in 0..*n {
                    args.push(stack.pop().unwrap_or(Value::N));
                }
                args.reverse();
                let recv = stack.pop().unwrap_or(Value::N);
                match call_method(name, &recv, &args) {
                    Ok(v) => stack.push(v),
                    Err(e) => {
                        eprintln!("[engine] {}", e);
                        stop(2);
                    }
                }
            }
            Op::Iter => {
                let v = stack.pop().unwrap_or(Value::N);
                match v {
                    Value::R(r) => {
                        let mut it = r.clone();
                        it.pos = it.start;
                        stack.push(Value::R(it));
                    }
                    Value::L(l) => {
                        let it = ListIter { list: l, pos: 0 };
                        stack.push(Value::LI(Rc::new(RefCell::new(it))));
                    }
                    _ => {
                        eprintln!("[engine] only a range or a list can be looped over");
                        stop(2);
                    }
                }
            }
            Op::ForiStore(slot, target) => {
                // The next number of the iterator goes straight into the
                // slot, so it never has to travel through the stack. The
                // iterator itself is walked where it lies: copying it
                // would mean a fresh piece of memory on every round.
                let next = match stack.last_mut() {
                    Some(Value::R(r)) => r.take_next().map(Value::I),
                    Some(Value::LI(it)) => it.borrow_mut().take_next(),
                    _ => {
                        eprintln!("[engine] only a range or a list can be looped over");
                        stop(2);
                    }
                };
                match next {
                    Some(x) => {
                        if let Some(s) = slots.get_mut(*slot) {
                            *s = x;
                        }
                    }
                    None => {
                        stack.pop();
                        stack.push(Value::N);
                        pc = *target;
                        continue;
                    }
                }
            }
            Op::ForIter(target) => {
                let next = match stack.last_mut() {
                    Some(Value::R(r)) => r.take_next().map(Value::I),
                    Some(Value::LI(it)) => it.borrow_mut().take_next(),
                    _ => {
                        eprintln!("[engine] only a range or a list can be looped over");
                        stop(2);
                    }
                };
                match next {
                    Some(x) => {
                        stack.push(x);
                    }
                    None => {
                        // nothing left: drop the iterator, leave None
                        stack.pop();
                        stack.push(Value::N);
                        pc = *target;
                        continue;
                    }
                }
            }
            Op::SlotOp(a, dst, x, y) => {
                // The two values are read, not copied. A loop does this
                // millions of times, and copying a value costs more than
                // the arithmetic itself.
                let r = match (slots.get(*x), slots.get(*y)) {
                    (Some(Value::I(p)), Some(Value::I(q))) => {
                        if matches!(a, Arith::Div | Arith::FloorDiv | Arith::Mod) && *q == 0 {
                            eprintln!("[engine] division by zero");
                            stop(2);
                        }
                        a.apply_int(*p, *q)
                    }
                    (Some(xv), Some(yv)) => {
                        if matches!(a, Arith::Div | Arith::FloorDiv | Arith::Mod) && is_zero(yv) {
                            eprintln!("[engine] division by zero");
                            stop(2);
                        }
                        a.apply(xv, yv)
                    }
                    _ => {
                        let xv = slots.get(*x).cloned().unwrap_or(Value::N);
                        let yv = slots.get(*y).cloned().unwrap_or(Value::N);
                        a.apply(&xv, &yv)
                    }
                };
                if let Some(slot) = slots.get_mut(*dst) {
                    *slot = r;
                }
            }
            Op::ConstOp(a, dst, x, k) => {
                let r = match slots.get(*x) {
                    Some(Value::I(p)) => {
                        if matches!(a, Arith::Div | Arith::FloorDiv | Arith::Mod) && *k == 0 {
                            eprintln!("[engine] division by zero");
                            stop(2);
                        }
                        a.apply_int(*p, *k)
                    }
                    Some(xv) => {
                        if matches!(a, Arith::Div | Arith::FloorDiv | Arith::Mod) && *k == 0 {
                            eprintln!("[engine] division by zero");
                            stop(2);
                        }
                        a.apply(xv, &Value::I(*k))
                    }
                    None => a.apply(&Value::N, &Value::I(*k)),
                };
                if let Some(slot) = slots.get_mut(*dst) {
                    *slot = r;
                }
            }
            Op::Cmp2c(c, x, k) => {
                let r = match slots.get(*x) {
                    Some(Value::I(p)) => c.test_int(*p, *k),
                    Some(xv) => c.test(xv, &Value::I(*k)),
                    None => c.test(&Value::N, &Value::I(*k)),
                };
                stack.push(Value::B(r));
            }
            Op::JmpFalse2c(c, x, k, target) => {
                let holds = match slots.get(*x) {
                    Some(Value::I(p)) => c.test_int(*p, *k),
                    Some(xv) => c.test(xv, &Value::I(*k)),
                    None => c.test(&Value::N, &Value::I(*k)),
                };
                if !holds {
                    pc = *target;
                    continue;
                }
            }
            Op::JmpTrue2c(c, x, k, target) => {
                let holds = match slots.get(*x) {
                    Some(Value::I(p)) => c.test_int(*p, *k),
                    Some(xv) => c.test(xv, &Value::I(*k)),
                    None => c.test(&Value::N, &Value::I(*k)),
                };
                if holds {
                    pc = *target;
                    continue;
                }
            }
            Op::Jmp2(c, x, y, t1, t2) => {
                let holds = match (slots.get(*x), slots.get(*y)) {
                    (Some(Value::I(p)), Some(Value::I(q))) => c.test_int(*p, *q),
                    (Some(xv), Some(yv)) => c.test(xv, yv),
                    _ => c.test(&Value::N, &Value::N),
                };
                pc = if holds { *t1 } else { *t2 };
                continue;
            }
            Op::Jmp2c(c, x, k, t1, t2) => {
                let holds = match slots.get(*x) {
                    Some(Value::I(p)) => c.test_int(*p, *k),
                    Some(xv) => c.test(xv, &Value::I(*k)),
                    None => c.test(&Value::N, &Value::I(*k)),
                };
                pc = if holds { *t1 } else { *t2 };
                continue;
            }
            Op::IncrJmp(c, d, b, k, t1, t2) => {
                // The counter goes up and the comparison follows in one go,
                // so a loop that counts is one instruction per round.
                let r = match slots.get(*d) {
                    Some(Value::I(p)) => Value::I(p + k),
                    Some(xv) => Arith::Add.apply(xv, &Value::I(*k)),
                    None => Value::N,
                };
                if let Some(s) = slots.get_mut(*d) {
                    *s = r;
                }
                let holds = match (slots.get(*d), slots.get(*b)) {
                    (Some(Value::I(p)), Some(Value::I(q))) => c.test_int(*p, *q),
                    (Some(xv), Some(yv)) => c.test(xv, yv),
                    _ => c.test(&Value::N, &Value::N),
                };
                pc = if holds { *t1 } else { *t2 };
                continue;
            }
            Op::IncrJmpc(c, d, k, m, t1, t2) => {
                let r = match slots.get(*d) {
                    Some(Value::I(p)) => Value::I(p + k),
                    Some(xv) => Arith::Add.apply(xv, &Value::I(*k)),
                    None => Value::N,
                };
                if let Some(s) = slots.get_mut(*d) {
                    *s = r;
                }
                let holds = match slots.get(*d) {
                    Some(Value::I(p)) => c.test_int(*p, *m),
                    Some(xv) => c.test(xv, &Value::I(*m)),
                    None => c.test(&Value::N, &Value::I(*m)),
                };
                pc = if holds { *t1 } else { *t2 };
                continue;
            }
            Op::Cmp2(c, x, y) => {
                let r = match (slots.get(*x), slots.get(*y)) {
                    (Some(Value::I(p)), Some(Value::I(q))) => c.test_int(*p, *q),
                    (Some(xv), Some(yv)) => c.test(xv, yv),
                    _ => c.test(&Value::N, &Value::N),
                };
                stack.push(Value::B(r));
            }
            Op::Op2(a, x, y) => {
                let r = match (slots.get(*x), slots.get(*y)) {
                    (Some(Value::I(p)), Some(Value::I(q))) => {
                        if matches!(a, Arith::Div | Arith::FloorDiv | Arith::Mod) && *q == 0 {
                            eprintln!("[engine] division by zero");
                            stop(2);
                        }
                        a.apply_int(*p, *q)
                    }
                    (Some(xv), Some(yv)) => {
                        if matches!(a, Arith::Div | Arith::FloorDiv | Arith::Mod) && is_zero(yv) {
                            eprintln!("[engine] division by zero");
                            stop(2);
                        }
                        a.apply(xv, yv)
                    }
                    _ => {
                        let xv = slots.get(*x).cloned().unwrap_or(Value::N);
                        let yv = slots.get(*y).cloned().unwrap_or(Value::N);
                        a.apply(&xv, &yv)
                    }
                };
                stack.push(r);
            }
            Op::Op1c(a, x, k) => {
                let r = match slots.get(*x) {
                    Some(Value::I(p)) => {
                        if matches!(a, Arith::Div | Arith::FloorDiv | Arith::Mod) && *k == 0 {
                            eprintln!("[engine] division by zero");
                            stop(2);
                        }
                        a.apply_int(*p, *k)
                    }
                    Some(xv) => {
                        if matches!(a, Arith::Div | Arith::FloorDiv | Arith::Mod) && *k == 0 {
                            eprintln!("[engine] division by zero");
                            stop(2);
                        }
                        a.apply(xv, &Value::I(*k))
                    }
                    None => a.apply(&Value::N, &Value::I(*k)),
                };
                stack.push(r);
            }
            Op::Move(dst, src) => {
                let v = match slots.get(*src) {
                    Some(v) => v.clone(),
                    None => Value::N,
                };
                if let Some(slot) = slots.get_mut(*dst) {
                    *slot = v;
                }
            }
            Op::Set(dst, k) => {
                if let Some(slot) = slots.get_mut(*dst) {
                    *slot = Value::I(*k);
                }
            }
            Op::SlotOpJ(a, dst, x, y, target) => {
                // The work, and then the jump to the next round, in one go.
                let r = match (slots.get(*x), slots.get(*y)) {
                    (Some(Value::I(p)), Some(Value::I(q))) => {
                        if matches!(a, Arith::Div | Arith::FloorDiv | Arith::Mod) && *q == 0 {
                            eprintln!("[engine] division by zero");
                            stop(2);
                        }
                        a.apply_int(*p, *q)
                    }
                    (Some(xv), Some(yv)) => {
                        if matches!(a, Arith::Div | Arith::FloorDiv | Arith::Mod) && is_zero(yv) {
                            eprintln!("[engine] division by zero");
                            stop(2);
                        }
                        a.apply(xv, yv)
                    }
                    _ => {
                        let xv = slots.get(*x).cloned().unwrap_or(Value::N);
                        let yv = slots.get(*y).cloned().unwrap_or(Value::N);
                        a.apply(&xv, &yv)
                    }
                };
                if let Some(slot) = slots.get_mut(*dst) {
                    *slot = r;
                }
                pc = *target;
                continue;
            }
            Op::ConstOpJ(a, dst, x, k, target) => {
                let r = match slots.get(*x) {
                    Some(Value::I(p)) => {
                        if matches!(a, Arith::Div | Arith::FloorDiv | Arith::Mod) && *k == 0 {
                            eprintln!("[engine] division by zero");
                            stop(2);
                        }
                        a.apply_int(*p, *k)
                    }
                    Some(xv) => {
                        if matches!(a, Arith::Div | Arith::FloorDiv | Arith::Mod) && *k == 0 {
                            eprintln!("[engine] division by zero");
                            stop(2);
                        }
                        a.apply(xv, &Value::I(*k))
                    }
                    None => a.apply(&Value::N, &Value::I(*k)),
                };
                if let Some(slot) = slots.get_mut(*dst) {
                    *slot = r;
                }
                pc = *target;
                continue;
            }
            Op::MoveJ(dst, src, target) => {
                let v = match slots.get(*src) {
                    Some(v) => v.clone(),
                    None => Value::N,
                };
                if let Some(slot) = slots.get_mut(*dst) {
                    *slot = v;
                }
                pc = *target;
                continue;
            }
            Op::SetJ(dst, k, target) => {
                if let Some(slot) = slots.get_mut(*dst) {
                    *slot = Value::I(*k);
                }
                pc = *target;
                continue;
            }
            Op::StoreSlotJ(i, target) => {
                let v = stack.pop().unwrap_or(Value::N);
                if let Some(slot) = slots.get_mut(*i) {
                    *slot = v;
                }
                pc = *target;
                continue;
            }
            Op::Op1cCmp(a, c, x, k, m) => {
                // A whole number is worked out and compared with another
                // whole number, without going through the stack twice.
                let v = match slots.get(*x) {
                    Some(Value::I(p)) => {
                        if matches!(a, Arith::Div | Arith::FloorDiv | Arith::Mod) && *k == 0 {
                            eprintln!("[engine] division by zero");
                            stop(2);
                        }
                        a.apply_int(*p, *k)
                    }
                    Some(xv) => {
                        if matches!(a, Arith::Div | Arith::FloorDiv | Arith::Mod) && *k == 0 {
                            eprintln!("[engine] division by zero");
                            stop(2);
                        }
                        a.apply(xv, &Value::I(*k))
                    }
                    None => a.apply(&Value::N, &Value::I(*k)),
                };
                let holds = match v {
                    Value::I(p) => c.test_int(p, *m),
                    Value::F(f) => c.flip().test_int_float(*m, f),
                    other => c.test(&other, &Value::I(*m)),
                };
                stack.push(Value::B(holds));
            }
            Op::PrintD(n) => {
                let mut vals = Vec::new();
                for _ in 0..*n {
                    vals.push(stack.pop().unwrap_or(Value::N));
                }
                vals.reverse();
                let s: Vec<String> = vals.iter().map(fmt_value).collect();
                print!("{}{}", s.join(" "), line_ending());
                let _ = io::stdout().flush();
            }
            Op::JmpFalse2(c, x, y, target) => {
                let holds = match (slots.get(*x), slots.get(*y)) {
                    (Some(Value::I(p)), Some(Value::I(q))) => c.test_int(*p, *q),
                    (Some(xv), Some(yv)) => c.test(xv, yv),
                    _ => c.test(&Value::N, &Value::N),
                };
                if !holds {
                    pc = *target;
                    continue;
                }
            }
            Op::JmpTrue2(c, x, y, target) => {
                let holds = match (slots.get(*x), slots.get(*y)) {
                    (Some(Value::I(p)), Some(Value::I(q))) => c.test_int(*p, *q),
                    (Some(xv), Some(yv)) => c.test(xv, yv),
                    _ => c.test(&Value::N, &Value::N),
                };
                if holds {
                    pc = *target;
                    continue;
                }
            }
            Op::Jmp(target) => {
                pc = *target;
                continue;
            }
            Op::JmpFalse(target) => {
                let v = stack.pop().unwrap_or(Value::N);
                if !truthy(&v) {
                    pc = *target;
                    continue;
                }
            }
            Op::JmpTrue(target) => {
                let v = stack.pop().unwrap_or(Value::N);
                if truthy(&v) {
                    pc = *target;
                    continue;
                }
            }
            Op::Unrec(text) => {
                eprintln!("[engine] this branch was never recorded: {}", text);
                eprintln!("[engine] blocked here, the program did not continue");
                stop(2);
            }
            Op::Call(target, base, nargs) => {
                // the arguments go into the callee's own slots, the last
                // one first, so each one lands where it belongs
                for i in (0..*nargs).rev() {
                    let v = stack.pop().unwrap_or(Value::N);
                    if let Some(slot) = slots.get_mut(base + i) {
                        *slot = v;
                    }
                }
                returns.push(pc + 1);
                pc = *target;
                continue;
            }
            Op::Ret => {
                // a function hands control back; the last return stops the
                // program
                if let Some(back) = returns.pop() {
                    pc = back;
                    continue;
                }
                break;
            }
        }
        pc += 1;
    }
    let _ = io::stdout().flush();
    hold_the_window();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_arithmetic_stays_integer() {
        assert_eq!(Arith::Add.apply(&Value::I(2), &Value::I(3)), Value::I(5));
        assert_eq!(Arith::Sub.apply(&Value::I(2), &Value::I(3)), Value::I(-1));
        assert_eq!(Arith::Mul.apply(&Value::I(4), &Value::I(3)), Value::I(12));
        assert_eq!(
            Arith::FloorDiv.apply(&Value::I(7), &Value::I(3)),
            Value::I(2)
        );
        assert_eq!(Arith::Mod.apply(&Value::I(7), &Value::I(3)), Value::I(1));
    }

    #[test]
    fn mixing_int_and_float_falls_back_to_float() {
        assert_eq!(
            Arith::Mul.apply(&Value::I(2), &Value::F(1.5)),
            Value::F(3.0)
        );
        assert_eq!(
            Arith::Add.apply(&Value::F(1.5), &Value::I(2)),
            Value::F(3.5)
        );
    }

    #[test]
    fn division_rounds_down_the_way_python_does() {
        assert_eq!(
            Arith::FloorDiv.apply(&Value::I(7), &Value::I(3)),
            Value::I(2)
        );
        assert_eq!(
            Arith::FloorDiv.apply(&Value::I(-7), &Value::I(2)),
            Value::I(-4)
        );
        assert_eq!(
            Arith::FloorDiv.apply(&Value::I(7), &Value::I(-2)),
            Value::I(-4)
        );
        assert_eq!(Arith::Mod.apply(&Value::I(7), &Value::I(-2)), Value::I(-1));
        assert_eq!(Arith::Mod.apply(&Value::I(-7), &Value::I(2)), Value::I(1));
    }

    #[test]
    fn comparisons_work_across_types() {
        assert!(Cmp::Lt.test(&Value::I(1), &Value::I(2)));
        assert!(!Cmp::Lt.test(&Value::I(2), &Value::I(1)));
        assert!(Cmp::Gt.test(&Value::F(2.5), &Value::F(1.5)));
        assert!(Cmp::Eq.test(&Value::I(3), &Value::F(3.0)));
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
            convert_input("  2.25  ", HoleType::Float),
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
    fn a_bad_type_table_is_rejected() {
        let dir = std::env::temp_dir().join("tapehole_type_table_bad_test");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("types.txt");
        std::fs::write(&file, "0 banana\n").unwrap();
        assert!(load_type_table(file.to_str().unwrap()).is_err());
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_tape_becomes_a_list_of_instructions() {
        let tape = "SLOTS 2\nC i 5\nSTORED 0\nLOADD 0\nCMP <\nJMPF 7\nP\nRET\n";
        let prog = parse_tape(tape).unwrap();
        assert_eq!(prog.len(), 8);
        assert!(matches!(prog[0], Op::Slots(2)));
        assert!(matches!(prog[1], Op::Const(Value::I(5))));
        // the jump points at the instruction, not at a line of text
        assert!(matches!(prog[5], Op::JmpFalse(6)));
    }

    #[test]
    fn a_fused_instruction_is_parsed() {
        let tape = "SLOTS 2\nSLOTOP + 1 1 0\nCONSTOP + 1 1 5\nCMP2 < 1 0\nRET\n";
        let prog = parse_tape(tape).unwrap();
        assert!(matches!(prog[1], Op::SlotOp(Arith::Add, 1, 1, 0)));
        assert!(matches!(prog[2], Op::ConstOp(Arith::Add, 1, 1, 5)));
        assert!(matches!(prog[3], Op::Cmp2(Cmp::Lt, 1, 0)));
    }

    #[test]
    fn a_fused_expression_is_parsed() {
        let tape = "SLOTS 2\nOP2 + 1 0\nOP1C + 0 5\nRET\n";
        let prog = parse_tape(tape).unwrap();
        assert!(matches!(prog[1], Op::Op2(Arith::Add, 1, 0)));
        assert!(matches!(prog[2], Op::Op1c(Arith::Add, 0, 5)));
    }

    #[test]
    fn the_new_instructions_are_parsed() {
        let tape = "SLOTS 2
NOT
DUP 1
TOBOOL
FORMAT
CONCAT 3
CONTAINS
CALLFN abs 1
METHOD upper 0
RET
";
        let prog = parse_tape(tape).unwrap();
        assert!(matches!(prog[1], Op::Not));
        assert!(matches!(prog[2], Op::Dup(1)));
        assert!(matches!(prog[3], Op::ToBool));
        assert!(matches!(prog[4], Op::Format));
        assert!(matches!(prog[5], Op::Concat(3)));
        assert!(matches!(prog[6], Op::Contains));
        assert!(matches!(prog[7], Op::CallFn(ref n, 1) if n == "abs"));
        assert!(matches!(prog[8], Op::Method(ref n, 0) if n == "upper"));
    }

    #[test]
    fn a_text_can_be_added_to_a_text() {
        let a = Value::S(Rc::from("ab"));
        let b = Value::S(Rc::from("cd"));
        assert_eq!(Arith::Add.apply(&a, &b), Value::S(Rc::from("abcd")));
    }

    #[test]
    fn the_engine_knows_a_few_functions() {
        assert_eq!(call_fn("abs", &[Value::I(-3)]).unwrap(), Value::I(3));
        assert_eq!(call_fn("round", &[Value::F(2.5)]).unwrap(), Value::I(2));
        assert_eq!(call_fn("round", &[Value::F(3.5)]).unwrap(), Value::I(4));
        assert_eq!(call_fn("bool", &[Value::I(0)]).unwrap(), Value::B(false));
        assert_eq!(
            call_fn("type", &[Value::I(1)]).unwrap(),
            Value::S(Rc::from("<class 'int'>"))
        );
    }

    #[test]
    fn the_engine_knows_a_few_methods() {
        let text = Value::S(Rc::from(" Bob "));
        assert_eq!(
            call_method("upper", &text, &[]).unwrap(),
            Value::S(Rc::from(" BOB "))
        );
        assert_eq!(
            call_method("strip", &text, &[]).unwrap(),
            Value::S(Rc::from("Bob"))
        );
        assert_eq!(
            call_method(
                "split",
                &Value::S(Rc::from("a,b")),
                &[Value::S(Rc::from(","))]
            )
            .unwrap(),
            Value::L(Rc::new(RefCell::new(vec![
                Value::S(Rc::from("a")),
                Value::S(Rc::from("b"))
            ])))
        );
    }

    #[test]
    fn a_list_can_be_looked_in() {
        let list = Value::L(Rc::new(RefCell::new(vec![Value::I(1), Value::I(2)])));
        assert!(holds(&list, &Value::I(2)));
        assert!(!holds(&list, &Value::I(3)));
        assert!(holds(
            &Value::S(Rc::from("banana")),
            &Value::S(Rc::from("an"))
        ));
    }

    #[test]
    fn the_short_instructions_are_parsed() {
        let tape = "SLOTS 2\nMOVE 1 0\nSET 1 5\nPRINTD 2\nJMPF2 < 1 0 7\nJMPT2 < 1 0 6\nRET\n";
        let prog = parse_tape(tape).unwrap();
        assert!(matches!(prog[1], Op::Move(1, 0)));
        assert!(matches!(prog[2], Op::Set(1, 5)));
        assert!(matches!(prog[3], Op::PrintD(2)));
        // the jumps point at instructions, not at lines of text
        assert!(matches!(prog[4], Op::JmpFalse2(Cmp::Lt, 1, 0, 6)));
        assert!(matches!(prog[5], Op::JmpTrue2(Cmp::Lt, 1, 0, 5)));
    }

    #[test]
    fn an_instruction_can_carry_a_jump() {
        let tape = "SLOTS 2\nSLOTOPJ + 1 0 1 8\nCONSTOPJ + 1 0 5 8\nMOVEJ 1 0 8\nSETJ 1 5 8\nSTOREDJ 1 8\nOP1CCMP % == 0 2 0\nRET\n";
        let prog = parse_tape(tape).unwrap();
        assert!(matches!(prog[1], Op::SlotOpJ(Arith::Add, 1, 0, 1, 7)));
        assert!(matches!(prog[2], Op::ConstOpJ(Arith::Add, 1, 0, 5, 7)));
        assert!(matches!(prog[3], Op::MoveJ(1, 0, 7)));
        assert!(matches!(prog[4], Op::SetJ(1, 5, 7)));
        assert!(matches!(prog[5], Op::StoreSlotJ(1, 7)));
        assert!(matches!(prog[6], Op::Op1cCmp(Arith::Mod, Cmp::Eq, 0, 2, 0)));
    }

    #[test]
    fn a_tape_that_names_a_slot_that_is_not_there_is_rejected() {
        // The engine used to quietly treat a missing slot as nothing, and
        // the program carried on with a wrong answer. Better to say so.
        let tape = "SLOTS 2\nSLOTOP + 1 1 5\nRET\n";
        assert!(parse_tape(tape).is_err());
        let tape = "SLOTS 2\nRET\n";
        assert!(parse_tape(tape).is_ok());
    }

    #[test]
    fn a_tape_with_nonsense_in_it_is_rejected() {
        assert!(parse_tape("SLOTS x\n").is_err());
        assert!(parse_tape("FLY 3\n").is_err());
        assert!(parse_tape("JMP 99\n").is_err());
    }

    #[test]
    fn a_jump_needs_a_yes_or_no_value() {
        assert!(truthy(&Value::B(true)));
        assert!(!truthy(&Value::B(false)));
        // a whole number that is not zero is true
        assert!(truthy(&Value::I(1)));
        assert!(!truthy(&Value::I(0)));
        // an empty text is not true
        assert!(!truthy(&Value::S(Rc::from(""))));
        assert!(truthy(&Value::S(Rc::from("x"))));
        // and nothing is not true
        assert!(!truthy(&Value::N));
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
    fn the_list_instructions_are_parsed() {
        let tape = "SLOTS 1\nLIST 3\nSUBSCR\nSTORESUBSCR\nLEN\nAPPEND\nRET\n";
        let prog = parse_tape(tape).unwrap();
        assert!(matches!(prog[1], Op::List(3)));
        assert!(matches!(prog[2], Op::Subscr));
        assert!(matches!(prog[3], Op::StoreSubscr));
        assert!(matches!(prog[4], Op::Len));
        assert!(matches!(prog[5], Op::Append));
    }

    #[test]
    fn a_list_prints_the_way_python_prints_it() {
        let l: List = Rc::new(RefCell::new(vec![Value::I(1), Value::I(2), Value::I(3)]));
        assert_eq!(fmt_value(&Value::L(l)), "[1, 2, 3]");
    }

    #[test]
    fn a_list_of_text_prints_the_text_the_way_python_writes_it() {
        let l: List = Rc::new(RefCell::new(vec![
            Value::S("a".into()),
            Value::S("b".into()),
        ]));
        assert_eq!(fmt_value(&Value::L(l)), "['a', 'b']");
    }

    #[test]
    fn a_list_is_changed_in_place() {
        let l: List = Rc::new(RefCell::new(vec![Value::I(1)]));
        let same = l.clone();
        add_to(&Value::L(l), Value::I(2));
        assert_eq!(same.borrow().len(), 2);
        assert_eq!(same.borrow()[1], Value::I(2));
    }

    #[test]
    fn an_item_is_taken_from_a_list() {
        let l: List = Rc::new(RefCell::new(vec![Value::I(7), Value::I(8)]));
        assert_eq!(item_of(&Value::L(l.clone()), &Value::I(0)), Value::I(7));
        assert_eq!(item_of(&Value::L(l.clone()), &Value::I(1)), Value::I(8));
        // a place counts from the end when it is negative
        assert_eq!(item_of(&Value::L(l), &Value::I(-1)), Value::I(8));
    }

    #[test]
    fn an_item_is_written_into_a_list() {
        let l: List = Rc::new(RefCell::new(vec![Value::I(1), Value::I(2)]));
        put_item(&Value::L(l.clone()), &Value::I(0), Value::I(9));
        assert_eq!(l.borrow()[0], Value::I(9));
        assert_eq!(l.borrow()[1], Value::I(2));
    }

    #[test]
    fn the_length_of_a_list_is_counted() {
        let l: List = Rc::new(RefCell::new(vec![Value::I(1), Value::I(2)]));
        assert_eq!(length_of(&Value::L(l)), 2);
    }

    #[test]
    fn an_iterator_walks_over_a_list() {
        let l: List = Rc::new(RefCell::new(vec![Value::I(1), Value::I(2)]));
        let mut it = ListIter {
            list: l.clone(),
            pos: 0,
        };
        assert_eq!(it.take_next(), Some(Value::I(1)));
        assert_eq!(it.take_next(), Some(Value::I(2)));
        assert_eq!(it.take_next(), None);
    }

    #[test]
    fn an_iterator_sees_a_list_that_grows() {
        let l: List = Rc::new(RefCell::new(vec![Value::I(1)]));
        let mut it = ListIter {
            list: l.clone(),
            pos: 0,
        };
        assert_eq!(it.take_next(), Some(Value::I(1)));
        l.borrow_mut().push(Value::I(2));
        assert_eq!(it.take_next(), Some(Value::I(2)));
    }

    #[test]
    fn a_place_in_a_list_counts_from_the_end_when_it_is_negative() {
        assert_eq!(spot(-1, 4), 3);
        assert_eq!(spot(-4, 4), 0);
        assert_eq!(spot(-5, 4), -1);
        assert_eq!(spot(2, 4), 2);
    }
}
