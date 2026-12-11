<div align="center">

# tapehole

**把一个正在跑的 Python 程序，变成一个独立的原生可执行文件 —— 输入的地方留着口子，还带类型检查。**

[English](README.md) · [中文](README.zh-CN.md)

[![CI](https://github.com/jincheng3870682453-hash/tapehole/actions/workflows/ci.yml/badge.svg)](https://github.com/jincheng3870682453-hash/tapehole/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/引擎-Rust-000000.svg)](engine/)
[![Python](https://img.shields.io/badge/录制器-Python-3776AB.svg)](tapehole/recorder.py)
[![Platforms](https://img.shields.io/badge/平台-Windows%20%7C%20Linux%20%7C%20macOS-lightgrey.svg)](https://github.com/jincheng3870682453-hash/tapehole/actions/workflows/ci.yml)

</div>

---

## 要解决的问题

你有一个 Python 程序，它能跑。现在你想交给别人用：

- 别人电脑里没装 Python
- 别人不想碰源码
- 你不想发一个 40 MB、里面塞了一整个解释器的包

```bash
pyinstaller --onefile your_tool.py   # 40 MB，带着 CPython
nuitka your_tool.py                  # 20 MB，还是调 CPython 的 API
```

两个都要**源码**，而且都拖着整个 Python 运行时。

## 思路

**别翻译程序"说了什么"，直接录下它"做了什么"。**

跑一遍程序。录制器在旁边看着每一条指令，把发生过的事写下来。程序问人要东西的地方，
它**不把答案写死**，而是留一个**洞（hole）**；凡是依赖这个答案的东西，都存进"格子"，
而不是冻成常量。

然后把这份录制塞进一个精简的 Rust 引擎。产出的可执行文件：

- 程序就装在它自己身体里 —— **不需要 Python 运行时，也不需要旁边的 .txt 文件**
- 还是在原来那个地方问人
- 而且**会检查人敲进去的东西是什么类型**，合格才继续

```
$ ./tapehole
name = zoe
n = 6
rate = 2.5
hello zoe
total = 30.0
```

换个输入就换个答案，**还是同一个 EXE**：

| 输入 | 输出 |
|---|---|
| `bob / 3 / 1.5` | `total = 9.0` |
| `amy / 7 / 2.25` | `total = 31.5` |
| `李雷 / 4 / 10.0` | `total = 80.0` |

## 它是怎么跑起来的

```
   target.py                     tape.txt                    tapehole.exe
   ┌──────────────┐              ┌──────────────┐             ┌──────────────┐
   │  input("n") │──录制──▶     │ INPUT int    │──内嵌──▶    │ Rust 引擎    │
   │              │              │ STORED 0     │             │      │       │
   │  n = int(..) │              │ LOADD 0      │             │  ┌───▼────┐  │
   │              │              │              │             │  │  挡板   │  │
   └──────────────┘              └──────────────┘             │  │  验类型 │  │
                                    洞                        │  └───┬────┘  │
                                                                 │      ▼       │
                                                                 │  带类型的值 │
                                                                 └──────────────┘
```

1. **录制**（`tapehole/recorder.py`）—— 用 `sys.monitoring` 盯着程序跑。
   来自人类的值存进编号格子，不烤成常量。每个洞记下原程序想要的类型。
2. **内嵌**（`engine/build.rs`）—— 用 `include_str!` 把录制结果编译进二进制，
   所以 EXE 自己就能站住。
3. **回放**（`engine/src/main.rs`）—— Rust 引擎执行录制内容。每遇到 `INPUT` 读一行，
   交给挡板验类型，然后压入一个**带类型的值**。类型不对，挡板直接拦下，退出码 2。

### 录制下来的东西

tape 就是纯文本。下面是 `examples/demo.py` 的真实片段：

```
SLOTS 5
C s 6e616d65203d20     <- "name = "
INPUT                  <- 洞：在这里问人
STORED 0               <- 把人敲的东西放进 0 号格子
C s 6e203d20           <- "n = "
INPUT
TOINT                  <- 洞：这里必须是整数
STORED 1
...
LOADD 2                <- 从格子里取回来
OP *
```

`LOADD` 就是全部的诀窍。tape 里写的不是常量 `4`，而是"0 号格子"，
所以同一个 EXE 明天也能被喂 `7`。

## 快速上手

需要 Python 3.12+ 和 Rust 工具链。

```bash
git clone https://github.com/jincheng3870682453-hash/tapehole
cd tapehole

# 录制 examples/demo.py 并编译成独立可执行文件
python scripts/build.py --target examples/demo.py --inputs examples/demo.inputs.json

# 跑起来
./dist/tapehole            # Windows: dist\tapehole.exe
```

inputs 文件里放的是**录制那一次**用的样例值：

```json
["bob", "3", "1.5"]
```

它们只是录制时的样板，**不限制**做出来的 EXE 能接受什么。

## 洞前面的挡板

每个输入洞都有类型。录制器记下原程序打算转成什么类型，引擎在原生代码里先验类型，
通过了才让程序继续：

```
$ ./dist/tapehole --show-types
hole 0: str
hole 1: int
hole 2: float
```

```
$ ./dist/tapehole
name = zoe
n = 6
rate = abc
[interceptor] not a valid decimal number: "abc" (this hole wants a float)
[interceptor] blocked here, the program did not continue
$ echo $?
2
```

Python 在这儿会甩一长串 traceback。EXE 只打两行，然后干干净净地停掉，退出码 `2`。

### 改类型不用重新录

洞的类型不一定要烤死。一个小文本文件就能改它——所以同一个 EXE 递给别人，
可以现场告诉它"这次要收什么"：

```
# types.txt
1 float
```

```
$ ./dist/tapehole --types types.txt
name = zoe
n = 2.5
rate = 1.5
hello zoe
total = 7.5
```

不用重录，不用重新编译。同一个二进制，换一个洞的类型。

## 实测数据

数字来自本仓库自己的 CI：

| | |
|---|---|
| EXE 大小 | **不到 200 KB** |
| 二进制里 `python` / `PYTHONHOME` / `libpython` | **0 次** |
| 输出与原程序对比 | **字节级完全一致**（含换行符和 UTF-8 中文） |
| PATH 只留 `C:\Windows\System32` | **照常运行** |
| 在别的工作目录运行 | **照常运行** |
| 非法输入 | 拦下，退出码 `2` |

换行符跟着平台走，跟 Python 自己的 `print` 一个规矩：Windows 用 CRLF，
Linux 和 macOS 用 LF。所以在任何平台上，EXE 的输出都跟原程序**字节级一致**，
不只是在某一个操作系统上。

## 局限

用之前请先读完这一节。

**1. 控制流被冻住了。** 循环跑几次、`if` 走哪边，是录制那一次定死的。
如果输入会决定控制流，换个输入就会算错：

```python
n = int(input("n = "))
total = 0
k = 0
while k < n:      # 录制时喂的是 n=3 -> 循环被摊开成 3 遍
    total = total + k
    k = k + 1
```

用 `n=3` 录的 EXE，你喂 `5` 它还是只加三次。这是第一版最大的短板，
也是 tape 必须长出真正的跳转结构、才能应付任意输入的原因。

**2. 支持的操作有限。** 加减乘除、比较、取模、`print`、`input`、`int()`、
`float()`、局部变量、`while` 循环、`if`/`else`。别的（列表、字典、函数调用、
`for` 循环）会让录制器**明确报错停下**，而不是默默算错。

**3. 一次只录一个函数。** 用 `--func` 指定。

## 相关工作

机制不新，**组合是新的**。

- **偏求值**（Ershov 1971、Futamura 1971、Jones/Sestoft/Søndergaard 1985）——
  "把已知的部分提前算掉，剩下的留成残差程序"。tape 就是一个残差程序。
- **Tracing JIT**（PyPy）—— 录路径、烤死控制流、动态值装箱、运行时 guard。
- **`torch.jit.trace`**（PyTorch）—— 上面第 1 条局限跟它一模一样，原因也一样。
- **PyInstaller / Nuitka / Cython** —— 能把 Python 变成 EXE，但都要源码，而且带着解释器。

**在我们能找到的范围内，四件事同时成立的事，目前没人做**：不要源码、
不要 Python 运行时、输入处留着口子、边界上做类型检查。

零件都有，**新的是这个组合**。如果你知道已经有人做了，麻烦开个 issue 提一下——
我们宁愿学到，也不想错过。

## 许可证

MIT —— 见 [LICENSE](LICENSE)。

## 参与贡献

欢迎提 issue 和 PR。本地跑完整检查：

```bash
python scripts/test_e2e.py
```
