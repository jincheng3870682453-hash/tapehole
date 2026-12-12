# tapehole - 会留洞的磁带

<div align="center">

<pre>
  +-----------------------------------------+
  |  o | o | o | o | o | o | o | o | o | o  |
  +-----------------------------------------+
  |                  ( o )                  |
  +-----------------------------------------+
                   tapehole                  
</pre>

[English](README.md) | [中文](README.zh-CN.md)

[![CI](https://github.com/jincheng3870682453-hash/tapehole/actions/workflows/ci.yml/badge.svg)](https://github.com/jincheng3870682453-hash/tapehole/actions/workflows/ci.yml)
[![Release](https://img.shields.io/badge/release-v0.1.0-4D6BFE)](https://github.com/jincheng3870682453-hash/tapehole/releases/tag/v0.1.0)
[![License](https://img.shields.io/badge/License-MIT-4D6BFE)](LICENSE)
[![Engine](https://img.shields.io/badge/引擎-Rust-4D6BFE)](engine/)
[![Recorder](https://img.shields.io/badge/录制器-Python-4D6BFE)](tapehole/recorder.py)
[![Platforms](https://img.shields.io/badge/平台-Windows%20%7C%20Linux%20%7C%20macOS-4D6BFE)](https://github.com/jincheng3870682453-hash/tapehole/actions/workflows/ci.yml)

</div>

---

## 它是什么

短答案：一个 Python 编译器。你给它一个 Python 程序，它还你一个可执行文件，扔到没装 Python 的机器上照样跑。

Python 是解释型语言，所以上面那句话得掰开说才说得通。

**Python 是怎么跑的。** 你有一个 `tool.py`，你运行它。CPython 打开文件，一段一段读，然后一条指令一条指令地执行。没有提前翻译这一步。源码就躺在硬盘上，每次运行都重新干一遍同样的活。

**编译器是怎么跑的。** 你有一个 `tool.c`，编译器读一遍，写出 `tool.exe`，操作系统自己就能启动它。Python 里最接近编译器的两个东西是 PyInstaller 和 Nuitka，而它们真正发出去的东西是"一份 Python 加上你的程序"。所以那个文件有 20 到 40 MB。

**tapehole 干的是什么。** 它让你的程序跑一遍，旁边放一个录制器看着，把跑过的指令和中间的跳转写下来。你的程序向人要东西的地方，录制结果里留的是洞，不是答案。然后录制结果被编译进一个 Rust 引擎，最后就剩一个文件。

所以运行结果不需要源码，也不需要 Python。但它不是源码到机器码的编译器。它编译的是行为：程序做过什么，不是程序写了什么。这就是这个东西的全部边界，说白了也就这一句。它适合那些形状不会变、但答案会随输入变化的程序。

| | PyInstaller / Nuitka | tapehole |
|---|---|---|
| 需要你的源码 | 要 | 不要 |
| 里面塞了一份 Python | 是 | 否 |
| 做出来多大 | 20 到 40 MB | 约 260 KB |
| 还会问人 | 会 | 会，还查类型 |
| 没装 Python 的机器上能跑 | 能 | 能 |
| 逻辑改了还能用 | 能 | 不能 |

---

## 它干了什么

它让你的程序跑一遍，把干过的事记下来。脚本向人要东西的地方，录制结果留的是洞而不是答案；依赖这个答案的值放进格子里，所以同一个二进制文件，别人填了不一样的东西，它照样能用。

它还在原来那个地方问人：

```
$ ./tapehole
name = zoe
n = 6
rate = 2.5
hello zoe
total = 30.0
```

类型不对就拦下来，不甩 traceback：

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

![编译出来的 exe 问人输入，然后挡住一个不对的数](docs/media/demo.gif)

---

## 循环跟着答案走

第一版会把控制流冻在录制那一刻。循环被摊开成一遍一遍，所以用 `n=3` 录的程序，你后来喂 `5`，它还是只加三个数。

现在 tape 里留着跳转。循环体只写一遍，录制结果写清楚往哪跳，所以跑几遍、走哪条分支，是程序跑起来才算的。

```python
n = int(input("n = "))
total = 0
k = 0
while k < n:
    total = total + k
    k = k + 1
print("out =", total)
```

| 输入 | 输出 |
|---|---|
| `3` | `out = 3` |
| `7` | `out = 21` |
| `25` | `out = 300` |

同一个 exe，同一次录制。循环跑得更久，tape 也不会变大。

---

## 函数和列表也带得走

程序调自己写的函数，也能录。函数在 tape 里占自己的一段格子，调用那条指令写清楚要去哪个函数。

```python
def fact(n):
    if n <= 1:
        return 1
    return n * fact(n - 1)


def run():
    n = int(input("n = "))
    print("fact", fact(n))
    return 0
```

```
$ ./dist/tapehole
n = 10
fact 3628800
```

自己调自己也行。引擎记着该回到哪儿去，调用一层压一层，返回一层弹一层。

列表也行。字面量、取下标、`len()`、`append()`，还有遍历列表的 `for`：

```python
prices = [10, 20, 30]
prices[0] = prices[0] + n
prices.append(n)
for p in prices:
    total = total + p
```

人写的那些词也能录。带变量的 f-string、`not`、`and`、`or`、二选一的条件、
字符串的方法、列表的方法、几个内置函数，还有在字符串或列表里找东西：

```python
name = input("name = ")
print(f"hello {name}")
print(name.upper())
print("long enough" if len(name) > 3 else "short")
print(abs(-n), max(1, 2), sorted([3, 1, 2]))
print("a" in name)
```

---

## 试一下

需要 Python 3.12+ 和 Rust 工具链。

```bash
git clone https://github.com/jincheng3870682453-hash/tapehole
cd tapehole

python -m tapehole build examples/demo.py      # 编译出 exe
python -m tapehole run examples/demo.py        # 录一遍，就地跑起来
./dist/tapehole                                # Windows: dist\tapehole.exe
```

录制那一次用的样例值放在程序旁边，`demo.py` 就配 `demo.inputs.json`：

```json
["bob", "3", "1.5"]
```

它不限制做出来的 exe 能接受什么。样例值放别处的话，传 `--inputs`。

---

## 扔掉了什么

录制器读字节码，只把真干活的指令写下来。`analyze` 能看出差多少：

```
$ python -m tapehole analyze examples/demo.py
demo.py  (run)

  the program is 262 bytes of bytecode
    67 instructions
    128 bytes of inline cache the interpreter never looks at

  the recording ran 67 of them, 148 times over
    66 did something
    1 did nothing at all   (RESUME 1)

  the tape that comes out is 35 instructions
    129 bytes and instructions were thrown away on the way
```

`RESUME` 这种什么都不干的指令是给解释器用的，进不了 tape；夹在指令中间的 inline cache 跟着一块扔。

没走过的分支会留在 tape 里，换个答案可能就走到那儿了。

---

## 里面是什么

录制结果是个纯文本文件，值得打开看看。下面是 `examples/demo.py` 真实录出的完整 tape，共 35 条指令：

```
SLOTS 5
C s 6e616d65203d20
INPUT
STORED 0
C s 6e203d20
INPUT int
STORED 1
C s 72617465203d20
INPUT float
STORED 2
C f 0.0
STORED 3
SET 4 0
JMPF2C < 4 5 24
OP1CCMP % == 4 2 0
JMPF 31
LOADD 3
OP2 * 4 2
LOADD 1
OP *
OP +
STOREDJ 3 23
INCRJMPC < 4 1 5 15 24
C s 68656c6c6f
LOADD 0
PRINTD 2
C s 746f74616c203d
LOADD 3
PRINTD 2
RET
LOADD 3
OP2 * 4 2
LOADD 1
OP *
OP -
STOREDJ 3 23
```

输入洞和跳转让同一个二进制能接受不同答案。`LOADD 0` 从 0 号格子读名字，而不是把录制时的样例名字写死；`INPUT int` 给 `n` 留下一个会查类型的洞。跳转保留循环和另一条分支，所以不同的数字会得到不同的结果。

录制器还会把该合的合起来。`JMPF2C` 把循环计数和 5 比较，循环结束就跳走；`OP1CCMP` 用一条指令算出 `k % 2 == 0`；`STOREDJ` 存下新的总数并带着跳转到下一轮检查；`INCRJMPC` 则负责加一，再判断要不要继续循环。

干活的是三个文件：

- `tapehole/recorder.py` 让程序跑一遍，用 `sys.monitoring` 盯着，把它的跳转结构写下来。来自人的值放进编号格子。
- `engine/build.rs` 用 `include_str!` 把录制结果编进二进制，所以旁边不用再放文件。
- `engine/src/main.rs` 是引擎，用程序计数器走录制内容。每遇到 `INPUT` 读一行、验类型，不合就退出码 2 停掉。

---

## 类型以后再改

洞的类型不一定要烤死，一个小文本文件就能改：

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

不用重录，不用重新编译。`./dist/tapehole --show-types` 能看现在每个洞收什么。

---

## 有多快

做出来的 exe 不会比原来的慢，通常还更快：它 1 毫秒就起来了，不用等解释器热身。

| 负载 | Python | tapehole | |
|---|---|---|---|
| 小脚本 | 0.043 秒 | 0.007 秒 | 快 5.9 倍 |
| 紧循环，2000 万轮 | 0.737 秒 | 0.176 秒 | 快 4.2 倍 |
| for 循环，2000 万轮 | 0.515 秒 | 0.149 秒 | 快 3.5 倍 |

```bash
python scripts/bench.py
```

可以在你机器上跑一遍。

上面那个循环，一轮就两条指令：一条做加法，一条加一并决定要不要再来一轮。两条都不碰栈。

---

## 现在到什么程度

数字来自本仓库自己的 CI：

| | |
|---|---|
| EXE 大小 | 约 260 KB |
| 二进制里 `python`、`PYTHONHOME`、`libpython`、`site-packages` | 0 |
| 输出和原程序比 | 字节级一致，含换行符和 UTF-8 中文 |
| 在别的工作目录运行 | 可以 |
| PATH 只留 `C:\Windows\System32` | 可以 |
| 非法输入 | 拦下，退出码 `2` |
| 循环次数和分支跟着答案走 | 是 |
| 程序自己写的函数 | 录得进去，递归也行 |
| 列表 | 录得进去，`len`、`append`、下标、`for` 都有 |
| `and`、`or`、`not`、二选一的条件 | 录得进去 |
| f-string | 录得进去 |
| 字符串和列表的方法 | 录得进去，文档里列的那些 |
| `in` | 录得进去，字符串和列表都行 |
| 比原程序快多少 | 3 倍到 6 倍 |
| 循环跑更多次时 tape 的大小 | 不变 |

换行符跟平台走，跟 Python 自己的 `print` 一个规矩：Windows 用 CRLF，Linux 和 macOS 用 LF。所以在任何平台上输出都对得上，不只是在某一个系统上。

---

## 还不行的地方

字典、类、异常处理，还有列表推导式、切片，以及调用另一个文件里的函数。这些录制器会报错停下，而不是默默算错。

元组只拆一半：程序只是往里看看的时候，编译器会把常量列表折成元组，录制器就把它拆回列表。真正当值用的元组，录制器还是报错停下。

条件不可能变的分支，比如 `if 3 > 5`，tape 里只写它唯一可能走的那条。条件是死的，答案也不会变。

某个分支要用录制器翻译不了的代码，而样例那一次从没走过，tape 会给它标一个 `UNREC`。真走到那儿，程序带着一句说明停下。

---

## 相关的旧东西

零件都是旧的。底下的理论是偏求值（Ershov 1971）：把已知的部分算掉，剩下的留成残差程序。PyPy 的 tracing JIT 干的是类似的事，它把控制流烤死了。`torch.jit.trace` 冻控制流的原因和这个项目以前一样。

组合是我没找到现成的东西：不要源码、不要 Python 运行时、输入处留着口子、边界上做类型检查。你要是知道已经有人做了，麻烦开个 issue。

---

## 许可证

MIT，见 [LICENSE](LICENSE)。

## 参与

欢迎提 issue 和 PR。完整检查：

```bash
python scripts/test_e2e.py
```
