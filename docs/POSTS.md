# Short posts

The long form lives in [LAUNCH.md](LAUNCH.md). This file is the quick ones:
the posts that fit a timeline, and the descriptions that go with a video.

Repository: https://github.com/jincheng3870682453-hash/tapehole
Clip: `docs/media/demo.mp4` (13 s), `docs/media/demo.gif`, `docs/media/demo.png`

---

## X

### One post

```text
tapehole turns a running Python program into a standalone binary.

No source needed, no Python runtime inside (~260 KB). The input points stay
open, with a type check in front of them.

https://github.com/jincheng3870682453-hash/tapehole
```

### A thread

```text
1/ I wanted to hand a small Python tool to someone who does not have Python
installed. PyInstaller is 40 MB, Nuitka is 20 MB, and both of them want the
source code.

2/ So tapehole takes another route. It runs your program once and records
what it did, jumps included. Where the program asked for input, the recording
leaves a hole instead of the answer.

3/ Everything that depends on that answer lives in a slot, not a constant.
So one recording handles different input, and how many times a loop runs is
decided while the program runs, not baked into the file.

4/ The recording is compiled into a Rust engine and embedded with
include_str!. What you get is one ~260 KB binary. It asks where the original
asked, and it refuses input of the wrong type with exit code 2.

5/ Still missing: dictionaries, classes, exceptions, comprehensions. The
recorder stops with an error there instead of quietly producing something
wrong.

https://github.com/jincheng3870682453-hash/tapehole
```

### With the clip attached

```text
tapehole: record a running Python program, compile the recording into one
~260 KB binary.

The input points stay open, and a type check sits in front of them.

https://github.com/jincheng3870682453-hash/tapehole
```

---

## Bluesky

300 characters at most.

```text
tapehole turns a running Python program into a standalone binary. No source,
no Python runtime inside (~260 KB). Input points stay open, with a type check
in front of them. https://github.com/jincheng3870682453-hash/tapehole
```

---

## Mastodon

```text
tapehole turns a running Python program into a standalone binary.

It runs your program once and records what it did, jumps included. Where the
program asked for input, the recording leaves a hole instead of the answer,
and the values that depend on that answer live in slots rather than
constants. One recording, many answers.

The recording is compiled into a small Rust engine and embedded in the
binary. No source code, no Python runtime, about 260 KB, and a type check in
front of every input point.

https://github.com/jincheng3870682453-hash/tapehole
```

---

## 微博

```text
把一个正在跑的 Python 程序变成一个独立的 exe。

做法不是翻译源码，是录下来它跑过什么：跳转结构也录。程序向人要输入的地方，
录下来的是"洞"而不是答案；依赖这个答案的值放在槽位里，所以同一个录制
换输入照样算对。循环跑几次、if 走哪边，是运行时决定的，不是烤死在文件里。

结果是一个 260 KB 左右的二进制，不带 Python，不带源码，输入的地方照旧要人
填，填错类型直接挡住。

https://github.com/jincheng3870682453-hash/tapehole
```

---

## 知乎

标题：

```text
有没有一种办法，把 Python 程序变成一个不依赖 Python 的 exe？
```

开头：

```text
有，但主流的两条路都要源码：PyInstaller 把整个 CPython 塞进去（40 MB），
Nuitka 链接 CPython API（20 MB）。

tapehole 走的是第三条：录下来。程序跑一遍，录制器用 sys.monitoring 看着它，
把跑过的每条指令和跳转结构写下来。程序向人要输入的地方，录下来的是"洞"，
不是当时的答案；由这个答案推出来的值放在槽位里，所以录一次能应付不同的
输入。循环写一遍，跳转记在带子里，跑几遍是运行的时候定的。

录下来的带子编译进一个 Rust 引擎，用 include_str! 塞进二进制，产物 260 KB
左右，没有源码也没有 Python 运行时。

还差：字典、类、异常、推导式。这些地方录制器会直接报错停下，而不是给一个
看起来能跑其实不对的结果。

https://github.com/jincheng3870682453-hash/tapehole
```

---

## YouTube

Title:

```text
Turn a running Python program into a standalone executable - tapehole
```

Description:

```text
PyInstaller is 40 MB and Nuitka is 20 MB, and both of them want your source
code. This is another way: run the program once, record what it did, and
compile the recording into one small binary.

The recorder watches the program with sys.monitoring and writes down every
instruction it ran, jumps included. Where the program asked a human for
something, the recording leaves a hole instead of the answer. Values that
depend on that answer live in slots rather than constants, so the same
recording still works when someone types something different, and how many
times a loop runs is decided while the program runs.

The recording is compiled into a Rust engine and embedded into the binary
with include_str!. What comes out is about 260 KB, with no source code and no
Python runtime beside it. It asks for input where the original asked, and it
checks the type before letting the program continue:

    $ ./tapehole
    name = zoe
    n = 6
    rate = abc
    [interceptor] not a valid decimal number: "abc" (this hole wants a float)
    [interceptor] blocked here, the program did not continue
    $ echo $?
    2

The output is byte-identical to the original program, line endings and UTF-8
included. CI checks that on Windows, Linux and macOS.

Still missing: dictionaries, classes, exceptions, comprehensions. The
recorder stops with an error on those rather than producing something wrong.

Source and instructions: https://github.com/jincheng3870682453-hash/tapehole

#python #rust #programming
```

Tags:

```text
python, rust, programming, cli, compiler, partial-evaluation
```

---

## Bilibili

标题：

```text
把一个正在跑的 Python 程序变成独立 exe：不带源码，也不带 Python
```

简介：

```text
PyInstaller 打包出来 40 MB，Nuitka 20 MB，而且都要你的源码。

这个办法不一样：跑一遍，录下来，编译成一个二进制。

录制器用 sys.monitoring 看着程序跑，把跑过的每条指令和跳转结构都写下来。
程序向人要输入的地方，录下来的是"洞"而不是当时的答案；依赖这个答案的值
放在槽位里，所以录一次能应付不同输入。循环跑几遍、if 走哪边，是运行时
决定的，不是烤死在文件里。

录下来的带子编译进一个 Rust 引擎，用 include_str! 塞进二进制，产物
260 KB 左右：没有源码，没有 Python 运行时。程序在原来要输入的地方照旧要
输入，类型不对会被挡住并以退出码 2 结束。

输出和原 Python 程序逐字节一致，CI 在 Windows、Linux、macOS 上都验过。

还差：字典、类、异常、推导式，这些地方录制器直接报错停下。

源码和用法：https://github.com/jincheng3870682453-hash/tapehole
```

标签：

```text
Python, Rust, 编程, 工具, 开源
```

---

## 选题角度

每个平台说不一样的话，别把同一段话复制过去。

- Hacker News：讲方法。partial evaluation 是什么、为什么控制流最难、录制和
  翻译的区别。第一个评论就写清楚还差什么。
- Reddit：讲动机。为什么要把工具给一个没装 Python 的同事。r/rust 那版先讲
  引擎，r/Python 那版先讲录制。
- X：讲一个反直觉的点。40 MB 变 260 KB，而且输入还能改。
- 微博、知乎、B 站：讲场景。别人拿去能干什么。
- 视频：讲过程。从"PyInstaller 太大"开始，中间是录制，最后是那个被挡住的
  输入。


---

## 掘金

标题：

```text
把一个正在跑的 Python 程序变成独立 exe：录下来，而不是翻译源码
```

正文：

```text
手里有个 Python 脚本，要交给一个没装 Python 的同事。PyInstaller 打包是 40 MB，
Nuitka 是 20 MB，而且都要你的源码。

这个项目的路子不一样：跑一遍，录下来，编译成二进制。

录制器用 sys.monitoring 看着程序跑，把跑过的每条指令和跳转结构都写下来。
程序向人要输入的地方，录下来的是"洞"而不是当时的答案；由这个答案推出来的值
放进槽位，所以录一次，换输入照样算对。循环跑几遍、if 走哪边，是运行时定的，
不是烤死在文件里。函数和递归也一起录，列表也行。

录下来的带子编译进一个 Rust 引擎（无依赖，include_str! 塞进二进制），产物
260 KB 左右：没有源码，没有 Python 运行时。程序在原来要输入的地方照旧要
输入，类型不对会被挡住，退出码 2。

输出和原 Python 程序逐字节一致，CI 在 Windows、Linux、macOS 上都验过。

还差：字典、类、异常、推导式，这些地方录制器直接报错停下，而不是给一个看
着能跑其实不对的结果。

源码和用法：https://github.com/jincheng3870682453-hash/tapehole
带解说的视频：https://github.com/jincheng3870682453-hash/tapehole/releases/tag/v0.1.0
```

标签：`Python` `Rust` `编程` `工具`

---

## 思否

标题：

```text
有没有一种办法，把 Python 程序变成不依赖 Python 的 exe？
```

正文：

```text
有，但主流的两条路都要源码：PyInstaller 把整个 CPython 塞进去，Nuitka 链接
CPython API。

还有第三条：录下来。

程序跑一遍，录制器用 sys.monitoring 看着它，把跑过的每条指令和跳转结构写
下来。程序向人要输入的地方，录下来的是"洞"，不是当时的答案；由这个答案
推出来的值放在槽位里，所以录一次能应付不同的输入。循环写一遍，跳转记在
带子里，跑几遍是运行的时候定的。

录下来的带子编译进一个 Rust 引擎，用 include_str! 塞进二进制，产物 260 KB
左右，不带源码也不带 Python 运行时。

输出和原 Python 程序逐字节一致。

还差：字典、类、异常、推导式。这些地方录制器会直接报错停下。

https://github.com/jincheng3870682453-hash/tapehole
```

---

## 腾讯云开发者社区

标题：

```text
Python 打包成 exe 的另一条路：录一个正在跑的程序
```

正文：

```text
一、背景

把 Python 交付给别人，主流做法是 PyInstaller 或 Nuitka。前者 40 MB 起步，
后者 20 MB 起，而且都要源码。

有些场景下这两条都不合适：源码不方便交、运行环境不能带，但逻辑已经定了、
只有参数是变的。

二、做法

tapehole 走的是"录制"这条路。程序跑一遍，录制器用 sys.monitoring 看着它，
把跑过的每条指令、包括跳转结构，一起写下来成为一条"带子"。

程序向人索要输入的位置，带子上留的是 INPUT 洞，不是当时的答案。由这个
答案推导出来的值放在槽位（slot）里，所以同一份录制可以应付不同的输入。
循环体只写一遍，跳转目标记在带子上，因此循环跑几次、if 走哪个分支，都是
运行期决定的。

带子随后编译进一个 Rust 引擎，通过 include_str! 嵌入可执行文件。

三、结果

单个二进制，260 KB 左右，不含源码、不含 Python 运行时。程序在原处询问输入，
并对输入做类型检查，类型不符则以退出码 2 终止：

    $ ./tapehole
    name = zoe
    n = 6
    rate = abc
    [interceptor] not a valid decimal number: "abc" (this hole wants a float)
    [interceptor] blocked here, the program did not continue
    $ echo $?
    2

输出与原 Python 程序逐字节一致（含换行符与 UTF-8），CI 覆盖 Windows、
Linux、macOS。

四、当前边界

已支持：算术与比较、print/input/int/float/range/len、局部变量、while、
对 range 或列表的 for、列表字面量与下标读写、append、if/else、程序自身的
函数（含递归）。

未支持：字典、类、异常处理、推导式、切片、跨文件函数调用，以及通用元组值
（常量折叠后仅用于查找的元组除外）。这些情况录制器会明确报错停止，不会给出
看似正确实则错误的结果。

五、参考资料

源码与说明：https://github.com/jincheng3870682453-hash/tapehole
带解说的演示视频：https://github.com/jincheng3870682453-hash/tapehole/releases/tag/v0.1.0
```

标签：`Python` `Rust` `打包` `开源`

---

## dev.to

Title:

```text
Turn a running Python program into a standalone executable
```

Body:

```text
PyInstaller gives you a forty megabyte executable. Nuitka gives you twenty.
Both of them want your source code.

This is another way: run the program once, record what it did, and compile the
recording into one small binary.

The recorder watches the program with sys.monitoring and writes down every
instruction it ran, jumps included. Where the program asked a human for
something, the recording leaves a hole instead of the answer. Values that
depend on that answer live in slots rather than constants, so the same
recording still works when someone types something different, and how many
times a loop runs is decided while the program runs.

The recording is compiled into a Rust engine and embedded into the binary with
include_str!. What comes out is about 260 KB, with no source code and no
Python runtime beside it. It asks for input where the original asked, and it
checks the type before letting the program continue:

    $ ./tapehole
    name = zoe
    n = 6
    rate = abc
    [interceptor] not a valid decimal number: "abc" (this hole wants a float)
    [interceptor] blocked here, the program did not continue
    $ echo $?
    2

The output is byte-identical to the original Python program, line endings and
UTF-8 included. CI checks that on Windows, Linux and macOS.

Functions of the program's own come along too, recursion included, and so do
lists: a literal, a place in it, len(), append(), and a for loop over one.

What is still missing is dictionaries, classes, exceptions and comprehensions.
The recorder stops with an error on those, rather than quietly producing
something wrong.

Source and instructions: https://github.com/jincheng3870682453-hash/tapehole

A narrated clip is attached to the first release:
https://github.com/jincheng3870682453-hash/tapehole/releases/tag/v0.1.0
```

Tags:

```text
python, rust, programming, cli, compiler, partial-evaluation
```
